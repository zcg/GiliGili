import CoreGraphics
import Foundation
import ImageIO

struct Job: Decodable {
  let code, file: String
  let region: [Int]?
  let previous: String?
  let before: [Int]?
  let cursor: Bool
}

struct Delta: Encodable {
  let pixels: Int
  let boxes: [[Int]]
}

struct Result: Encodable {
  let color: String?
  let ink: String?
  let delta: Delta?
}

struct Raster {
  let width, height: Int
  var pixels: [UInt32]

  init(_ file: String, _ region: [Int]?) throws {
    let url = URL(fileURLWithPath: file)
    guard let source = CGImageSourceCreateWithURL(url as CFURL, nil),
      var image = CGImageSourceCreateImageAtIndex(source, 0, nil)
    else {
      throw CocoaError(.fileReadCorruptFile, userInfo: [NSFilePathErrorKey: file])
    }
    if let r = region {
      guard let part = image.cropping(to: CGRect(x: r[0], y: r[1], width: r[2], height: r[3])),
        part.width == r[2], part.height == r[3]
      else { throw CocoaError(.fileReadCorruptFile) }
      image = part
    }
    let w = image.width
    let h = image.height
    width = w
    height = h
    pixels = [UInt32](repeating: 0, count: w * h)
    try pixels.withUnsafeMutableBytes { buffer in
      guard
        let canvas = CGContext(
          data: buffer.baseAddress, width: w, height: h, bitsPerComponent: 8,
          bytesPerRow: w * 4, space: CGColorSpace(name: CGColorSpace.sRGB)!,
          bitmapInfo: CGBitmapInfo.byteOrder32Little.rawValue
            | CGImageAlphaInfo.premultipliedFirst.rawValue)
      else { throw CocoaError(.fileReadCorruptFile) }
      canvas.draw(image, in: CGRect(x: 0, y: 0, width: w, height: h))
    }
  }

  func colors() -> (String?, String?) {
    var counts: [UInt32: Int] = [:]
    for pixel in pixels { counts[pixel, default: 0] += 1 }
    let top = counts.sorted { $0.value == $1.value ? $0.key < $1.key : $0.value > $1.value }
    guard let bg = top.first, bg.value * 5 >= pixels.count else { return (nil, nil) }
    let ink = top.first { distance($0.key, bg.key) >= 48 && $0.value >= 8 }
    func hex(_ c: UInt32) -> String { String(format: "#%06X", c & 0xffffff) }
    return (hex(bg.key), ink.map { hex($0.key) })
  }

  func changes(from old: Raster, ignoreCursor: Bool) -> Delta? {
    guard width == old.width, height == old.height else { return nil }
    let tile = 32
    var boxes: [[Int]] = []
    var changed = 0
    for y in stride(from: 0, to: height, by: tile) {
      for x in stride(from: 0, to: width, by: tile) {
        var left = width
        var top = height
        var right = 0
        var bottom = 0
        var count = 0
        for row in y..<min(y + tile, height) {
          let start = row * width
          for col in x..<min(x + tile, width) {
            let i = start + col
            if pixels[i] == old.pixels[i] || distance(pixels[i], old.pixels[i]) < 10 { continue }
            left = min(left, col)
            right = max(right, col)
            top = min(top, row)
            bottom = max(bottom, row)
            count += 1
          }
        }
        if count < 5 { continue }
        changed += count
        if let i = boxes.lastIndex(where: { b in
          b[0] <= right + 5 && b[2] + 5 >= left && b[1] <= bottom + 5 && b[3] + 5 >= top
        }) {
          let b = boxes[i]
          boxes[i] = [min(left, b[0]), min(top, b[1]), max(right, b[2]), max(bottom, b[3])]
        } else {
          boxes.append([left, top, right, bottom])
        }
      }
    }
    if changed < 12
      || (ignoreCursor && boxes.count == 1 && boxes[0][2] - boxes[0][0] <= 3
        && boxes[0][3] - boxes[0][1] < 64)
    {
      return nil
    }
    return Delta(
      pixels: changed,
      boxes: boxes.prefix(48).map { [$0[0], $0[1], $0[2] - $0[0] + 1, $0[3] - $0[1] + 1] })
  }
}

func distance(_ a: UInt32, _ b: UInt32) -> Int {
  let r = abs(Int((a >> 16) & 255) - Int((b >> 16) & 255))
  let g = abs(Int((a >> 8) & 255) - Int((b >> 8) & 255))
  let b = abs(Int(a & 255) - Int(b & 255))
  return max(r, g, b)
}

let jobs = try JSONDecoder().decode(
  [Job].self, from: FileHandle.standardInput.readDataToEndOfFile())
var results: [String: Result] = [:]
for job in jobs {
  try autoreleasepool {
    let image = try Raster(job.file, job.region)
    let colors = job.region == nil ? (nil, nil) : image.colors()
    let change = try job.previous.flatMap {
      image.changes(from: try Raster($0, job.before), ignoreCursor: job.cursor)
    }
    results[job.code] = Result(color: colors.0, ink: colors.1, delta: change)
  }
}
FileHandle.standardOutput.write(try JSONEncoder().encode(results))
