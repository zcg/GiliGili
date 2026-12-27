import Foundation

/// One ISO BMFF track with a flat, front-loaded segment index. Byte offsets
/// are file-relative. No samples are decoded or repackaged in this process.
struct IndexedTrack: Sendable {
    struct Fragment: Sendable {
        let offset: Int64
        let length: Int64
        let ticks: Int64
    }

    static let probeSize = 65536
    let initialization: Data
    let timescale: Int64
    let first: Int64
    let fragments: [Fragment]
    let seconds: Double
    let target: Int
    let peak: Int
    let average: Int
    let videoRange: String?
    let codec: String?

    init(prefix: Data, length: Int64) throws {
        guard (1...Self.probeSize).contains(prefix.count), length >= prefix.count,
              length <= 1 << 40 else { throw GiliGiliMediaFailure.limit }
        var bytes = BoxReader(data: prefix)
        var movieEnd: Int?
        var indexEnd: Int?
        var fileType = false
        for _ in 0..<64 {
            let start = bytes.offset
            let size = try bytes.integer(4)
            let name = try bytes.integer(4)
            let extent = size == 1 ? try bytes.integer(8) : size
            guard extent >= bytes.offset - start, extent <= prefix.count - start else { throw GiliGiliMediaFailure.format }
            let end = start + Int(extent)
            switch name {
            case 0x66747970: // ftyp
                guard !fileType, start == 0 else { throw GiliGiliMediaFailure.format }
                fileType = true
            case 0x6d6f6f76: // moov
                guard fileType, movieEnd == nil else { throw GiliGiliMediaFailure.format }
                movieEnd = end
            case 0x73696478: // sidx
                indexEnd = end
            case 0x66726565, 0x736b6970: break // free, skip
            default: throw GiliGiliMediaFailure.format
            }
            if indexEnd != nil { break }
            bytes.offset = end
        }
        guard let movieEnd, let indexEnd, movieEnd < indexEnd else { throw GiliGiliMediaFailure.format }
        let version = try bytes.integer(1)
        guard version == 0 || version == 1 else { throw GiliGiliMediaFailure.format }
        _ = try bytes.integer(3) // flags
        _ = try bytes.integer(4) // reference ID
        let scale = try bytes.integer(4)
        guard scale > 0 else { throw GiliGiliMediaFailure.format }
        let timeWidth = version == 0 ? 4 : 8
        let presentation = try bytes.integer(timeWidth)
        let firstOffset = try bytes.integer(timeWidth)
        guard firstOffset <= length - Int64(indexEnd) else { throw GiliGiliMediaFailure.format }
        _ = try bytes.integer(2)
        let count = try bytes.integer(2)
        guard (1...4096).contains(count), bytes.offset + Int(count) * 12 == indexEnd else {
            throw GiliGiliMediaFailure.limit
        }
        var entries: [Fragment] = []
        entries.reserveCapacity(Int(count))
        var cursor = Int64(indexEnd) + firstOffset
        let mediaStart = cursor
        var total: Int64 = 0
        var longest: Int64 = 0
        var bitrate = 0.0
        for _ in 0..<count {
            let size = try bytes.integer(4)
            let ticks = try bytes.integer(4)
            _ = try bytes.integer(4) // SAP flags
            // A high reference_type bit designates another index. Following
            // nested tables and unbounded remote offsets isn't supported.
            guard size >= 8, size <= 64 * 1024 * 1024, size <= length - cursor,
                  ticks > 0, ticks <= 60 * scale else { throw GiliGiliMediaFailure.format }
            entries.append(Fragment(offset: cursor, length: size, ticks: ticks))
            total += ticks
            longest = max(longest, ticks)
            cursor += size
            bitrate = max(bitrate, Double(size * 8) * Double(scale) / Double(ticks))
        }
        let duration = Double(total) / Double(scale)
        guard duration >= 0.05, duration <= 48 * 3600, bitrate <= 2_000_000_000 else { throw GiliGiliMediaFailure.limit }
        initialization = Data(prefix.prefix(movieEnd))
        let probed = Self.probeSampleDescription(initialization)
        videoRange = probed.videoRange
        codec = probed.codec
        fragments = entries
        seconds = duration
        first = presentation
        timescale = scale
        target = Int((longest + scale - 1) / scale)
        peak = Int(ceil(bitrate))
        average = Int(ceil(Double((cursor - mediaStart) * 8) / duration))
    }

    private static func probeSampleDescription(_ data: Data) -> (videoRange: String?, codec: String?) {
        func readUInt32(_ offset: Int) -> UInt32? {
            guard offset >= 0, offset + 4 <= data.count else { return nil }
            let base = data.startIndex + offset
            return (UInt32(data[base]) << 24)
                | (UInt32(data[base + 1]) << 16)
                | (UInt32(data[base + 2]) << 8)
                | UInt32(data[base + 3])
        }
        func readUInt16(_ offset: Int) -> UInt16? {
            guard offset >= 0, offset + 2 <= data.count else { return nil }
            let base = data.startIndex + offset
            return (UInt16(data[base]) << 8) | UInt16(data[base + 1])
        }
        func findBox(_ type: UInt32, in range: Range<Int>) -> Range<Int>? {
            var cursor = range.lowerBound
            for _ in 0..<64 {
                guard cursor + 8 <= range.upperBound,
                      let rawSize = readUInt32(cursor),
                      let name = readUInt32(cursor + 4) else { return nil }
                let size: Int
                let headerSize: Int
                if rawSize == 0 {
                    size = range.upperBound - cursor
                    headerSize = 8
                } else if rawSize == 1 {
                    guard cursor + 16 <= range.upperBound,
                          let hi = readUInt32(cursor + 8),
                          let lo = readUInt32(cursor + 12),
                          hi == 0 else { return nil }
                    size = Int(lo)
                    headerSize = 16
                } else {
                    size = Int(rawSize)
                    headerSize = 8
                }
                guard size >= headerSize, cursor + size <= range.upperBound else { return nil }
                if name == type { return (cursor + headerSize)..<(cursor + size) }
                cursor += size
            }
            return nil
        }
        guard let moov = findBox(0x6d6f6f76, in: 0..<data.count),
              let trak = findBox(0x7472616b, in: moov),
              let mdia = findBox(0x6d646961, in: trak),
              let minf = findBox(0x6d696e66, in: mdia),
              let stbl = findBox(0x7374626c, in: minf),
              let stsd = findBox(0x73747364, in: stbl),
              stsd.count >= 16,
              let entrySize = readUInt32(stsd.lowerBound + 8),
              let format = readUInt32(stsd.lowerBound + 12),
              entrySize >= 8,
              stsd.lowerBound + 8 + Int(entrySize) <= stsd.upperBound else {
            return (nil, nil)
        }
        let entryStart = stsd.lowerBound + 8
        let entryEnd = entryStart + Int(entrySize)
        var detectedRange: String?
        var detectedCodec: String?
        switch format {
        case 0x6d703461:
            detectedCodec = "mp4a.40.2"
        case 0x61766331, 0x61766333, 0x68766331, 0x68657631, 0x64766831, 0x64766865, 0x61763031:
            let childStart = entryStart + 86
            if childStart < entryEnd {
                if let colr = findBox(0x636f6c72, in: childStart..<entryEnd),
                   colr.count >= 10,
                   readUInt32(colr.lowerBound) == 0x6e636c78,
                   let transfer = readUInt16(colr.lowerBound + 6) {
                    if transfer == 16 { detectedRange = "PQ" }
                    else if transfer == 18 { detectedRange = "HLG" }
                }
                if detectedRange == nil,
                   findBox(0x64766343, in: childStart..<entryEnd) != nil
                    || findBox(0x64767643, in: childStart..<entryEnd) != nil {
                    detectedRange = "PQ"
                }
                if (format == 0x61766331 || format == 0x61766333),
                   let avcC = findBox(0x61766343, in: childStart..<entryEnd),
                   avcC.count >= 4 {
                    let b1 = data[data.startIndex + avcC.lowerBound + 1]
                    let b2 = data[data.startIndex + avcC.lowerBound + 2]
                    let b3 = data[data.startIndex + avcC.lowerBound + 3]
                    let tag = format == 0x61766333 ? "avc3" : "avc1"
                    detectedCodec = String(format: "%@.%02X%02X%02X", tag, b1, b2, b3)
                } else if (format == 0x68766331 || format == 0x68657631),
                          let hvcC = findBox(0x68766343, in: childStart..<entryEnd),
                          hvcC.count >= 13 {
                    let base = data.startIndex + hvcC.lowerBound
                    let profileByte = data[base + 1]
                    let profileSpace = (profileByte >> 6) & 0x03
                    let tierFlag = (profileByte >> 5) & 0x01
                    let profileIDC = profileByte & 0x1f
                    let compatRaw = readUInt32(hvcC.lowerBound + 2) ?? 0
                    var compatReversed: UInt32 = 0
                    for bit in 0..<32 {
                        if (compatRaw & (1 << bit)) != 0 {
                            compatReversed |= 1 << (31 - bit)
                        }
                    }
                    let levelIDC = data[base + 12]
                    let spacePrefix = ["", "A", "B", "C"][Int(profileSpace)]
                    let tier = tierFlag == 0 ? "L" : "H"
                    let tag = format == 0x68657631 ? "hev1" : "hvc1"
                    var constraintBytes = [UInt8]()
                    for i in 0..<6 {
                        constraintBytes.append(data[base + 6 + i])
                    }
                    while constraintBytes.count > 1 && constraintBytes.last == 0 {
                        constraintBytes.removeLast()
                    }
                    let constraints = constraintBytes.map { String(format: "%X", $0) }.joined(separator: ".")
                    detectedCodec = "\(tag).\(spacePrefix)\(profileIDC).\(String(compatReversed, radix: 16, uppercase: true)).\(tier)\(levelIDC).\(constraints)"
                }
            }
        default:
            break
        }
        return (detectedRange, detectedCodec)
    }

    func playlist(name: String, media: String, target: Int) throws -> Data {
        guard name == "video" || name == "audio", (1...60).contains(target), media.utf8.count <= 80,
              !GiliGiliVideoSource.control(media), !media.contains(":"), !media.contains("?") else {
            throw GiliGiliMediaFailure.invalid
        }
        var body = """
        #EXTM3U
        #EXT-X-VERSION:7
        #EXT-X-PLAYLIST-TYPE:VOD
        #EXT-X-TARGETDURATION:\(target)
        #EXT-X-MEDIA-SEQUENCE:0
        #EXT-X-MAP:URI="\(name)-init.mp4"

        """
        for entry in fragments {
            let duration = (entry.ticks * 1_000_000 + timescale / 2) / timescale
            guard duration > 0 else { throw GiliGiliMediaFailure.format }
            let fraction = String(1_000_000 + duration % 1_000_000).dropFirst()
            body += "#EXTINF:\(duration / 1_000_000).\(fraction),\n"
            body += "#EXT-X-BYTERANGE:\(entry.length)@\(entry.offset)\n\(media)\n"
        }
        body += "#EXT-X-ENDLIST\n"
        guard body.utf8.count <= 512 * 1024 else { throw GiliGiliMediaFailure.limit }
        return Data(body.utf8)
    }
}

struct IndexedVideo: Sendable {
    let files: [String:Data]
    let duration: Double
    init(video: IndexedTrack, videoIndex: Int, audio: IndexedTrack, audioIndex: Int,
         videoRange: String? = nil, codecs: String? = nil) throws {
        let videoStart = Double(video.first) / Double(video.timescale)
        let audioStart = Double(audio.first) / Double(audio.timescale)
        let startDifference = abs(videoStart - audioStart)
        guard (0..<4).contains(videoIndex), (0..<4).contains(audioIndex), startDifference < 0.5,
              abs(video.seconds - audio.seconds) < 0.5 else { throw GiliGiliMediaFailure.format }
        let target = max(video.target, audio.target)
        duration = min(video.seconds,audio.seconds)
        let resolvedRange = Self.normalizeRange(videoRange) ?? video.videoRange
        let resolvedCodecs = Self.normalizeCodecs(codecs) ?? Self.combineCodecs(video.codec, audio.codec)
        var streamInf = "BANDWIDTH=\(video.peak + audio.peak),AVERAGE-BANDWIDTH=\(video.average + audio.average),AUDIO=\"sound\",CLOSED-CAPTIONS=NONE"
        if let resolvedRange {
            streamInf += ",VIDEO-RANGE=\(resolvedRange)"
        }
        if let resolvedCodecs {
            streamInf += ",CODECS=\"\(resolvedCodecs)\""
        }
        let master = """
        #EXTM3U
        #EXT-X-VERSION:7
        #EXT-X-MEDIA:TYPE=AUDIO,GROUP-ID="sound",NAME="Audio",DEFAULT=YES,AUTOSELECT=YES,URI="audio.m3u8"
        #EXT-X-STREAM-INF:\(streamInf)
        video.m3u8

        """
        files = [
            "master.m3u8": Data(master.utf8),
            "video-init.mp4": video.initialization,
            "audio-init.mp4": audio.initialization,
            "video.m3u8": try video.playlist(name:"video",media:"../video/\(videoIndex).mp4",target:target),
            "audio.m3u8": try audio.playlist(name:"audio",media:"../audio/\(audioIndex).m4a",target:target)
        ]
    }

    private static func normalizeRange(_ raw: String?) -> String? {
        guard let raw else { return nil }
        switch raw.trimmingCharacters(in: .whitespacesAndNewlines).lowercased() {
        case "pq", "hdr10", "dv", "dolbyvision": return "PQ"
        case "hlg": return "HLG"
        case "sdr": return "SDR"
        default: return nil
        }
    }

    private static func normalizeCodecs(_ raw: String?) -> String? {
        guard let raw else { return nil }
        let trimmed = raw.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !trimmed.isEmpty, trimmed.utf8.count <= 128,
              !GiliGiliVideoSource.control(trimmed), !trimmed.contains("\"") else { return nil }
        return trimmed
    }

    private static func combineCodecs(_ video: String?, _ audio: String?) -> String? {
        let parts = [video, audio].compactMap { $0 }.filter { !$0.isEmpty }
        return parts.isEmpty ? nil : parts.joined(separator: ",")
    }
}

private struct BoxReader {
    let data: Data
    var offset = 0
    mutating func integer(_ width: Int) throws -> Int64 {
        guard width > 0, width <= 8, offset <= data.count - width else { throw GiliGiliMediaFailure.format }
        var n: UInt64 = 0
        for _ in 0..<width {
            n = (n << 8) | UInt64(data[data.startIndex + offset])
            offset += 1
        }
        guard n <= UInt64(Int64.max) else { throw GiliGiliMediaFailure.format }
        return Int64(n)
    }
}

/// Validate the bounds before returning an upstream range to the player.
struct FileBounds: Equatable {
    let first: Int64
    let last: Int64
    let length: Int64

    init?(_ contentRange: String) {
        guard contentRange.hasPrefix("bytes "), contentRange.utf8.count <= 80 else { return nil }
        let parts = contentRange.dropFirst(6).split(separator:"/",omittingEmptySubsequences:false)
        guard parts.count == 2, let length = Int64(parts[1]), length > 0 else { return nil }
        let span = parts[0].split(separator:"-",omittingEmptySubsequences:false)
        guard span.count == 2, let first = Int64(span[0]), let last = Int64(span[1]),
              first >= 0, last >= first, last < length else { return nil }
        self.first = first
        self.last = last
        self.length = length
    }
    func matches(_ requested: String) -> Bool {
        guard requested.hasPrefix("bytes=") else { return false }
        let span = requested.dropFirst(6).split(separator:"-",omittingEmptySubsequences:false)
        guard span.count == 2, Int64(span[0]) == first else { return false }
        if span[1].isEmpty { return true }
        guard let limit = Int64(span[1]), limit >= first else { return false }
        return last == min(length-1,limit)
    }
}
