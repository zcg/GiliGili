import Foundation
#if os(tvOS)
import AVFoundation
import AVKit
import CoreMedia
import UIKit
#elseif canImport(UIKit)
import AVFoundation
import UIKit
#endif

struct DisplayContentSpec: Equatable, Sendable {
    enum DynamicRange: String, Equatable, Sendable {
        case sdr
        case pq
        case hlg
        case dolbyVision
    }

    let refreshRate: Float
    let dynamicRange: DynamicRange?
    let width: Int32
    let height: Int32

    var isActionable: Bool {
        refreshRate > 0 || dynamicRange != nil
    }

    static func validRefreshRate(_ raw: Double?) -> Float {
        guard let raw, raw.isFinite, raw >= 12, raw <= 240 else { return 0 }
        return Float(raw)
    }

    static func parseDynamicRange(_ raw: String?) -> DynamicRange? {
        guard let raw else { return nil }
        switch raw.lowercased() {
        case "sdr": return .sdr
        case "pq", "hdr10": return .pq
        case "hlg": return .hlg
        case "dv", "dolbyvision", "dolby_vision": return .dolbyVision
        default: return nil
        }
    }

    static func parse(facts: [String: Any]) -> DisplayContentSpec? {
        let fps: Double?
        if let number = facts["sourceFps"] as? NSNumber, CFGetTypeID(number) != CFBooleanGetTypeID() {
            fps = number.doubleValue
        } else {
            fps = nil
        }
        let refreshRate = validRefreshRate(fps)
        let dynamicRange = parseDynamicRange(facts["range"] as? String)
        var width: Int32 = 0
        var height: Int32 = 0
        let dims = (facts["size"] as? [Int]) ?? (facts["size"] as? [NSNumber])?.map(\.intValue)
        if let dims, dims.count == 2 {
            let w = dims[0]
            let h = dims[1]
            if w > 0 && w <= 16384 && h > 0 && h <= 16384 {
                width = Int32(w)
                height = Int32(h)
            }
        }
        let spec = DisplayContentSpec(
            refreshRate: refreshRate,
            dynamicRange: dynamicRange,
            width: width,
            height: height
        )
        return spec.isActionable ? spec : nil
    }
}

@MainActor
final class DisplayMatchCoordinator<WindowKey: Hashable, Payload: Equatable> {
    private struct Entry {
        let ownerId: ObjectIdentifier
        weak var owner: AnyObject?
        let payload: Payload
    }

    private let applyHandler: (WindowKey, Payload?) -> Void
    private var entries: [WindowKey: Entry] = [:]
    private var ownerWindows: [ObjectIdentifier: WindowKey] = [:]

    init(apply: @escaping (WindowKey, Payload?) -> Void) {
        applyHandler = apply
    }

    func apply(owner: AnyObject, window: WindowKey, payload: Payload) {
        pruneDeadOwners()
        let ownerId = ObjectIdentifier(owner)
        if let previousWindow = ownerWindows[ownerId], previousWindow != window {
            if let existing = entries[previousWindow], existing.ownerId == ownerId {
                entries.removeValue(forKey: previousWindow)
                applyHandler(previousWindow, nil)
            }
            ownerWindows.removeValue(forKey: ownerId)
        }
        if let existing = entries[window], existing.ownerId == ownerId, existing.payload == payload {
            return
        }
        entries[window] = Entry(ownerId: ownerId, owner: owner, payload: payload)
        ownerWindows[ownerId] = window
        applyHandler(window, payload)
    }

    func clear(owner: AnyObject) {
        clear(ownerId: ObjectIdentifier(owner))
    }

    func clear(ownerId: ObjectIdentifier) {
        pruneDeadOwners()
        guard let window = ownerWindows.removeValue(forKey: ownerId) else { return }
        guard let existing = entries[window], existing.ownerId == ownerId else { return }
        entries.removeValue(forKey: window)
        applyHandler(window, nil)
    }

    func activePayload(for window: WindowKey) -> Payload? {
        pruneDeadOwners()
        return entries[window]?.payload
    }

    private func pruneDeadOwners() {
        var deadWindows: [WindowKey] = []
        for (window, entry) in entries where entry.owner == nil {
            deadWindows.append(window)
            ownerWindows.removeValue(forKey: entry.ownerId)
        }
        for window in deadWindows {
            entries.removeValue(forKey: window)
            applyHandler(window, nil)
        }
    }
}

#if os(tvOS)
@MainActor
final class GiliGiliDisplayMatch {
    private struct WindowBox: Hashable {
        let id: ObjectIdentifier
        weak var window: UIWindow?

        init(_ window: UIWindow) {
            self.id = ObjectIdentifier(window)
            self.window = window
        }

        static func == (lhs: WindowBox, rhs: WindowBox) -> Bool {
            lhs.id == rhs.id
        }

        func hash(into hasher: inout Hasher) {
            hasher.combine(id)
        }
    }

    private enum AppliedPayload: Equatable {
        case mpv(DisplayContentSpec)
        case asset(AVDisplayCriteria)

        func criteria() -> AVDisplayCriteria? {
            switch self {
            case .mpv(let spec):
                return GiliGiliDisplayMatch.makeCriteria(from: spec)
            case .asset(let criteria):
                return criteria
            }
        }
    }

    private static let coordinator = DisplayMatchCoordinator<WindowBox, AppliedPayload> { box, payload in
        guard let window = box.window else { return }
        let manager: AVDisplayManager = window.avDisplayManager
        manager.preferredDisplayCriteria = payload?.criteria()
    }

    private var activePayload: AppliedPayload?

    deinit {
        let ownerId = ObjectIdentifier(self)
        Task { @MainActor in
            GiliGiliDisplayMatch.coordinator.clear(ownerId: ownerId)
        }
    }

    static func activeSpec(in window: UIWindow) -> DisplayContentSpec? {
        guard case .mpv(let spec) = Self.coordinator.activePayload(for: WindowBox(window)) else { return nil }
        return spec
    }

    nonisolated static func makeCriteria(from spec: DisplayContentSpec) -> AVDisplayCriteria? {
        guard spec.isActionable else { return nil }
        let width = max(Int32(1), spec.width > 0 ? spec.width : 1920)
        let height = max(Int32(1), spec.height > 0 ? spec.height : 1080)
        let codecType: CMVideoCodecType
        let primaries: CFString
        let transfer: CFString
        let matrix: CFString
        switch spec.dynamicRange {
        case .pq, .dolbyVision:
            codecType = kCMVideoCodecType_HEVC
            primaries = kCMFormatDescriptionColorPrimaries_ITU_R_2020
            transfer = kCMFormatDescriptionTransferFunction_SMPTE_ST_2084_PQ
            matrix = kCMFormatDescriptionYCbCrMatrix_ITU_R_2020
        case .hlg:
            codecType = kCMVideoCodecType_HEVC
            primaries = kCMFormatDescriptionColorPrimaries_ITU_R_2020
            transfer = kCMFormatDescriptionTransferFunction_ITU_R_2100_HLG
            matrix = kCMFormatDescriptionYCbCrMatrix_ITU_R_2020
        case .sdr, nil:
            codecType = kCMVideoCodecType_H264
            primaries = kCMFormatDescriptionColorPrimaries_ITU_R_709_2
            transfer = kCMFormatDescriptionTransferFunction_ITU_R_709_2
            matrix = kCMFormatDescriptionYCbCrMatrix_ITU_R_709_2
        }
        let extensions: [CFString: Any] = [
            kCMFormatDescriptionExtension_ColorPrimaries: primaries,
            kCMFormatDescriptionExtension_TransferFunction: transfer,
            kCMFormatDescriptionExtension_YCbCrMatrix: matrix,
        ]
        var formatDescription: CMVideoFormatDescription?
        let status = CMVideoFormatDescriptionCreate(
            allocator: kCFAllocatorDefault,
            codecType: codecType,
            width: width,
            height: height,
            extensions: extensions as CFDictionary,
            formatDescriptionOut: &formatDescription
        )
        guard status == noErr, let formatDescription else { return nil }
        return AVDisplayCriteria(refreshRate: spec.refreshRate, formatDescription: formatDescription)
    }

    static func resolveCriteria(for asset: AVAsset) async -> AVDisplayCriteria? {
        if let preferred = try? await asset.load(.preferredDisplayCriteria) {
            return preferred
        }
        if let track = try? await asset.loadTracks(withMediaType: .video).first {
            let fps = (try? await track.load(.nominalFrameRate)) ?? 0
            let rate = DisplayContentSpec.validRefreshRate(Double(fps))
            if let descriptions = try? await track.load(.formatDescriptions),
               let description = descriptions.first {
                return AVDisplayCriteria(refreshRate: rate, formatDescription: description)
            }
        }
        return nil
    }

    func updateMpv(facts: [String: Any], in window: UIWindow?) {
        guard let spec = DisplayContentSpec.parse(facts: facts) else { return }
        apply(.mpv(spec), in: window)
    }

    func applyAssetCriteria(_ criteria: AVDisplayCriteria?, in window: UIWindow?) {
        guard let criteria else { return }
        apply(.asset(criteria), in: window)
    }

    func reattach(to window: UIWindow?) {
        guard let window else {
            clear()
            return
        }
        guard let payload = activePayload else { return }
        apply(payload, in: window)
    }

    func clear() {
        activePayload = nil
        Self.coordinator.clear(owner: self)
    }

    private func apply(_ payload: AppliedPayload, in window: UIWindow?) {
        activePayload = payload
        guard let window else { return }
        Self.coordinator.apply(owner: self, window: WindowBox(window), payload: payload)
    }
}
#elseif canImport(UIKit)
@MainActor
final class GiliGiliDisplayMatch {
    func updateMpv(facts: [String: Any], in window: UIWindow?) {}
    func reattach(to window: UIWindow?) {}
    func clear() {}
}
#endif
