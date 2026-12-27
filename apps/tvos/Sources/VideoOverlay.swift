import UIKit
@preconcurrency import AVFoundation
import CoreText

private struct GiliGiliOverlayMotion {
    private var state = [Double](repeating: 0, count: 6)
    private var sampledAt = 0.0
    private var anchored = false

    mutating func reset() { anchored = false }

    mutating func project(timestamp: Double, positionMs: Int64, speed: Float) -> Double {
        let sampleAt = anchored ? max(timestamp, sampledAt) : timestamp
        let active = anchored
        let ageMs = active ? (sampleAt - sampledAt) * 1000.0 : 0.0
        let at = active ? min(state[2], state[0] + ageMs * state[1]) : Double(positionMs)
        if active && state[4] == Double(speed) && (ageMs < 50.0 || Double(positionMs) <= state[3]) {
            return at
        }
        let status = state.withUnsafeMutableBufferPointer {
            giligili_next_motion(ageMs, positionMs, speed, active ? 1 : 0, $0.baseAddress, $0.count)
        }
        if status < 0 {
            reset()
            return Double(positionMs)
        }
        if status > 0 {
            anchored = true
            sampledAt = sampleAt
            return state[0]
        }
        return at
    }
}

private struct GiliGiliVideoViewport: Equatable, Sendable {
    let rect: CGRect
    let transform: CGAffineTransform
}

@MainActor
final class GiliGiliVideoOverlay: UIView {
    private struct WeakMpv {
        weak var value: MpvPlayback?
    }

    private enum ClockSource {
        case detached
        case avPlayer(player: AVPlayer, observations: [NSKeyValueObservation], notifications: [NSObjectProtocol])
        case mpv(WeakMpv)
    }

    private enum RenderSchedule {
        case idle
        case displayLink(CADisplayLink)
        case boundary(player: AVPlayer, observer: Any, time: Double, revision: Int)
    }

    private enum LayoutState {
        case empty
        case preparing(Task<Void, Never>)
        case ready(layout: GiliGiliOverlayLayout, subjectChanges: [Int: [Double]], maskTask: Task<Void, Never>?)
        case disposed
    }

    private let preparation = GiliGiliOverlayPreparation()
    private var motion = GiliGiliOverlayMotion()
    private var layoutState: LayoutState = .empty
    private var clockSource: ClockSource = .detached
    private var renderSchedule: RenderSchedule = .idle
    private var subjectKey: Int64 = 0
    private var viewport = GiliGiliVideoViewport(rect: CGRect(x: 0, y: 0, width: 1, height: 1), transform: .identity)
    private var generation = 0
    private var lastJSON = ""
    private var preparedSize = CGSize.zero
    private var preparedScale: CGFloat = 0
    private var sessionID: Int64 = -1
    private var active = true
    private var danmakuEnabled = true
    private var subtitlesEnabled = true
    private lazy var displayTarget = GiliGiliOverlayDisplayTarget(self)
    private var boundaryRevision = 0
    private var nextChange = Double.infinity
    private var lastPosition = 0.0
    private var visible: [Int: GiliGiliOverlayGlyphLayer] = [:]
    private var advancedVisible: [Int: GiliGiliOverlayGlyphLayer] = [:]
    private var advancedBatch: [Double] = []
    private var advancedAnimating = false
    private var moving: [GiliGiliOverlayComment] = []
    private var subtitle: GiliGiliOverlayGlyphLayer?
    private var subtitleIndex: Int?
    private var placement = "bottom"
    private var customPosition: CGFloat?
    private var draggable = false
    private struct CaptionHit: Equatable {
        let id: Int64
        let rect: CGRect
        let start: CGFloat
        let travel: CGFloat
    }
    private var lastHit: CaptionHit?
    var captionBounds: (([String: Any]) -> Void)?
    private var controlsTop: CGFloat = 0
    private var controlsBottom: CGFloat = 0

    private var isDisposed: Bool {
        switch layoutState {
        case .disposed: return true
        case .empty, .preparing, .ready: return false
        }
    }

    private var playing: Bool {
        switch clockSource {
        case .detached: return false
        case .avPlayer(let player, _, _): return player.timeControlStatus == .playing
        case .mpv(let ref): return ref.value?.playing ?? false
        }
    }

    var isAnimating: Bool {
        switch renderSchedule {
        case .displayLink: return true
        case .idle, .boundary: return false
        }
    }

    var visibleLayerCount: Int { visible.count + advancedVisible.count + (subtitle == nil ? 0 : 1) }

    override init(frame: CGRect) {
        super.init(frame: frame)
        isUserInteractionEnabled = false
        isAccessibilityElement = false
        accessibilityElementsHidden = true
        clipsToBounds = true
        backgroundColor = .clear
    }
    required init?(coder: NSCoder) { nil }

    deinit {
        switch layoutState {
        case .empty, .disposed:
            break
        case .preparing(let task):
            task.cancel()
        case .ready(_, _, let maskTask):
            maskTask?.cancel()
        }
        switch renderSchedule {
        case .idle:
            break
        case .displayLink(let link):
            link.invalidate()
        case .boundary(let player, let observer, _, _):
            player.removeTimeObserver(observer)
        }
        switch clockSource {
        case .detached, .mpv:
            break
        case .avPlayer(_, _, let notifications):
            for observer in notifications { NotificationCenter.default.removeObserver(observer) }
        }
    }

    func setTimeline(_ json: String) {
        guard !isDisposed, json != lastJSON else { return }
        lastJSON = json.utf8.count <= 2 * 1024 * 1024 ? json : ""
        prepare()
    }

    func setViewport(_ rect: CGRect, transform: CGAffineTransform) {
        let next = GiliGiliVideoViewport(rect: rect, transform: transform)
        guard !isDisposed, viewport != next else { return }
        viewport = next
        guard subjectKey != 0 else { return }
        switch layoutState {
        case .ready(let layout, _, let maskTask):
            maskTask?.cancel()
            layoutState = .ready(layout: layout, subjectChanges: [:], maskTask: nil)
            if preparedSize == bounds.size { updateSubjects() }
        case .empty, .preparing, .disposed:
            break
        }
    }

    func setSubjects(_ key: Int64) {
        guard !isDisposed, subjectKey != key else { return }
        subjectKey = key
        switch layoutState {
        case .ready(let layout, let existingChanges, let maskTask):
            maskTask?.cancel()
            if key == 0 {
                layoutState = .ready(layout: layout, subjectChanges: [:], maskTask: nil)
                refresh()
            } else {
                layoutState = .ready(layout: layout, subjectChanges: existingChanges, maskTask: nil)
                updateSubjects()
            }
        case .empty, .preparing, .disposed:
            break
        }
    }

    // Updating coverage must never recreate text or stop an active clock.
    private func updateSubjects() {
        guard case .ready(let layout, let existingChanges, let existingMask) = layoutState, subjectKey > 0 else { return }
        existingMask?.cancel()
        let key = subjectKey
        let crop = viewport
        let token = generation
        let size = preparedSize
        let preparation = preparation
        let task = Task { @MainActor [weak self] in
            let changes = await preparation.occlusions(layout, size: size, key: key, crop: crop)
            guard !Task.isCancelled, let self,
                  case .ready(let currentLayout, _, _) = self.layoutState,
                  self.generation == token, self.subjectKey == key, self.viewport == crop else { return }
            self.layoutState = .ready(layout: currentLayout, subjectChanges: changes, maskTask: nil)
            self.refresh()
        }
        layoutState = .ready(layout: layout, subjectChanges: existingChanges, maskTask: task)
    }

    func setSessionID(_ id: Int64) {
        guard sessionID != id else { return }
        sessionID = id
        refresh()
    }

    func setCaptionLayout(position: String, top: CGFloat, bottom: CGFloat, custom: CGFloat?, draggable: Bool) {
        placement = position
        self.draggable = draggable
        customPosition = custom.flatMap { (0...1).contains($0) ? $0 : nil }
        controlsTop = max(0, min(1, top))
        controlsBottom = max(0, min(1, bottom))
        if case .ready = layoutState { refresh() }
    }

    func setEnabled(danmaku: Bool, subtitles: Bool) {
        guard danmakuEnabled != danmaku || subtitlesEnabled != subtitles else { return }
        danmakuEnabled = danmaku
        subtitlesEnabled = subtitles
        refresh()
    }

    func setActive(_ value: Bool) {
        guard active != value else { return }
        active = value
        refresh()
    }

    func attach(_ next: AVPlayer?, mpv: MpvPlayback? = nil) {
        switch clockSource {
        case .detached:
            if next == nil && mpv == nil { return }
        case .avPlayer(let current, _, _):
            if mpv == nil && current === next { return }
        case .mpv(let ref):
            if next == nil && ref.value === mpv { return }
        }
        cancelSchedule()
        motion.reset()
        switch clockSource {
        case .detached, .mpv:
            break
        case .avPlayer(_, _, let notifications):
            for observer in notifications { NotificationCenter.default.removeObserver(observer) }
        }
        if let mpv {
            clockSource = .mpv(WeakMpv(value: mpv))
        } else if let next {
            var observations: [NSKeyValueObservation] = []
            var notifications: [NSObjectProtocol] = []
            observations.append(next.observe(\.timeControlStatus, options: [.new]) { [weak self] _, _ in
                Task { @MainActor in self?.refresh() }
            })
            observations.append(next.observe(\.rate, options: [.new]) { [weak self] _, _ in
                Task { @MainActor in self?.refresh() }
            })
            if let item = next.currentItem {
                notifications.append(NotificationCenter.default.addObserver(forName: .AVPlayerItemTimeJumped, object: item, queue: .main) { [weak self] _ in
                    Task { @MainActor in self?.refresh() }
                })
            }
            clockSource = .avPlayer(player: next, observations: observations, notifications: notifications)
        } else {
            clockSource = .detached
        }
        refresh()
    }

    func dispose() {
        guard !isDisposed else { return }
        attach(nil)
        generation += 1
        cancelLayoutTasks()
        layoutState = .disposed
        lastJSON = ""
        advancedBatch = []
        clearLayers()
        let preparation = preparation
        Task { await preparation.clear() }
    }

    override func layoutSubviews() {
        super.layoutSubviews()
        let scale = max(1, min(2, traitCollection.displayScale))
        if preparedSize != bounds.size || preparedScale != scale { prepare() }
    }

    override func didMoveToWindow() { super.didMoveToWindow(); refresh() }

    private func cancelLayoutTasks() {
        switch layoutState {
        case .empty, .disposed:
            break
        case .preparing(let task):
            task.cancel()
        case .ready(_, _, let maskTask):
            maskTask?.cancel()
        }
    }

    private func prepare() {
        guard !isDisposed else { return }
        generation += 1
        let token = generation
        let key = subjectKey
        let crop = viewport
        cancelLayoutTasks()
        preparedSize = bounds.size
        preparedScale = max(1, min(2, traitCollection.displayScale))
        guard !lastJSON.isEmpty, bounds.width > 0, bounds.height > 0 else {
            layoutState = .empty
            advancedBatch = []
            clearLayers()
            cancelSchedule()
            return
        }
        let json = lastJSON
        let size = bounds.size
        let preparation = preparation
        let task = Task { @MainActor [weak self] in
            do {
                let result = try await preparation.prepare(json, size: size)
                let changes = await preparation.occlusions(result, size: size, key: key, crop: crop)
                try Task.checkCancellation()
                guard let self, case .preparing = self.layoutState, self.generation == token else { return }
                let matched = self.subjectKey == key && self.viewport == crop
                self.layoutState = .ready(layout: result, subjectChanges: matched ? changes : [:], maskTask: nil)
                self.advancedBatch = result.advancedBatch
                self.clearLayers()
                self.refresh()
                if !matched { self.updateSubjects() }
            } catch {
                guard let self, case .preparing = self.layoutState, self.generation == token else { return }
                self.layoutState = .empty
                self.advancedBatch = []
                self.clearLayers()
                self.cancelSchedule()
            }
        }
        layoutState = .preparing(task)
    }

    private func eligible() -> Bool {
        guard active, window != nil, sessionID >= 0,
              case .ready(let layout, _, _) = layoutState,
              layout.id == sessionID else { return false }
        var ancestor: UIView? = self
        while let view = ancestor {
            if view.isHidden || view.alpha <= 0 { return false }
            ancestor = view.superview
        }
        return true
    }

    private func position(timestamp: Double = CACurrentMediaTime()) -> Double {
        switch clockSource {
        case .detached:
            motion.reset()
            return 0
        case .avPlayer(let player, _, _):
            let time = player.currentTime().seconds * 1000
            return time.isFinite ? max(0, time) : 0
        case .mpv(let ref):
            guard let mpv = ref.value else {
                motion.reset()
                return 0
            }
            guard mpv.playing else {
                motion.reset()
                return Double(mpv.position)
            }
            return motion.project(timestamp: timestamp, positionMs: mpv.reportedPosition, speed: mpv.speed)
        }
    }

    func clockChanged() {
        guard case .mpv(let ref) = clockSource, let mpv = ref.value else { return }
        if !mpv.playing {
            motion.reset()
            refresh()
            return
        }
        let reported = Double(mpv.reportedPosition)
        if reported < lastPosition - 100 {
            motion.reset()
            refresh()
            return
        }
        let now = position()
        if ((!moving.isEmpty || advancedAnimating) && !isAnimating) || now < lastPosition || now >= nextChange { refresh() }
    }

    private func refresh() {
        guard eligible(), case .ready(let layout, let subjectChanges, _) = layoutState else {
            cancelSchedule()
            clearLayers()
            return
        }
        switch clockSource {
        case .detached:
            cancelSchedule()
            clearLayers()
            return
        case .avPlayer:
            break
        case .mpv(let ref):
            guard ref.value != nil else { cancelSchedule(); clearLayers(); return }
        }
        let now = position()
        lastPosition = now
        nextChange = .infinity
        var cue: GiliGiliOverlayCue?
        var cueIndex: Int?
        if subtitlesEnabled {
            for (index, candidate) in layout.subtitles.enumerated() {
                if candidate.start > now { nextChange = min(nextChange, candidate.start); break }
                if candidate.end <= now { continue }
                nextChange = min(nextChange, candidate.end)
                if cue == nil { cue = candidate; cueIndex = index }
            }
        }
        CATransaction.begin()
        CATransaction.setDisableActions(true)
        var subtitleFrame = CGRect.null
        let stageHeight = superview?.bounds.height ?? frame.maxY
        let upper = max(0, controlsTop * stageHeight - frame.minY)
        let lower = max(0, controlsBottom * stageHeight - (stageHeight - frame.maxY))
        if let cue {
            let height = cue.glyph.height
            let y: CGFloat
            if let customPosition {
                y = layout.captionMargin + max(0, bounds.height - height - 2 * layout.captionMargin) * customPosition
            } else {
                switch placement {
                case "top": y = bounds.height * 0.05 + layout.captionMargin
                case "raised": y = bounds.height * 0.78 - height - layout.captionMargin
                default: y = bounds.height - max(20, bounds.height * 0.05) - height - layout.captionMargin
                }
            }
            subtitleFrame = CGRect(x: (bounds.width - cue.glyph.width) / 2,
                                   y: max(0, min(bounds.height - lower - height, max(y, upper))),
                                   width: cue.glyph.width, height: height)
            if subtitleIndex != cueIndex {
                subtitle?.removeFromSuperlayer()
                let layer = GiliGiliOverlayGlyphLayer(cue.glyph, subtitle: true, scale: preparedScale)
                layer.zPosition = 10_000
                self.layer.addSublayer(layer)
                subtitle = layer
                subtitleIndex = cueIndex
            }
            subtitle?.frame = subtitleFrame
        } else {
            subtitle?.removeFromSuperlayer()
            subtitle = nil
            subtitleIndex = nil
        }
        publishCaption(subtitleFrame, margin: layout.captionMargin)
        var keep: Set<Int> = []
        moving.removeAll(keepingCapacity: true)
        var bytes = 0.0
        if danmakuEnabled {
            for comment in layout.comments {
                if comment.start > now { nextChange = min(nextChange, comment.start); break }
                if comment.end <= now { continue }
                nextChange = min(nextChange, comment.end)
                let frame = comment.frame(now: now)
                if frame.minY < upper || frame.maxY > bounds.height - lower { continue }
                // Reserve the whole lane. A moving glyph can cross the
                // subtitle between refreshes without a new boundary event.
                if !subtitleFrame.isNull && frame.minY < subtitleFrame.maxY && frame.maxY > subtitleFrame.minY { continue }
                let cost = Double(comment.glyph.width * comment.glyph.height * preparedScale * preparedScale * 4)
                guard keep.count < 64, bytes + cost <= 16 * 1024 * 1024 else { continue }
                bytes += cost
                keep.insert(comment.id)
                let layer: GiliGiliOverlayGlyphLayer
                if let existing = visible[comment.id] { layer = existing }
                else {
                    layer = GiliGiliOverlayGlyphLayer(comment.glyph, subtitle: false, scale: preparedScale)
                    self.layer.insertSublayer(layer, below: subtitle)
                    visible[comment.id] = layer
                }
                var hidden = false
                if let changes = subjectChanges[comment.id] {
                    for change in changes {
                        if change > now { nextChange = min(nextChange, change); break }
                        hidden.toggle()
                    }
                }
                layer.opacity = hidden ? 0 : layout.opacity
                if !hidden {
                    layer.frame = frame
                    if comment.velocity != 0 { moving.append(comment) }
                }
            }
        }
        for id in Array(visible.keys) where !keep.contains(id) { visible.removeValue(forKey: id)?.removeFromSuperlayer() }
        updateAdvanced(layout: layout, now: now, updateBoundary: true)
        CATransaction.commit()
        schedule(playing: playing)
    }

    private func updateAdvanced(layout: GiliGiliOverlayLayout, now: Double, updateBoundary: Bool) {
        advancedAnimating = false
        guard danmakuEnabled, !layout.advanced.isEmpty, !advancedBatch.isEmpty else {
            for layer in advancedVisible.values { layer.removeFromSuperlayer() }
            advancedVisible.removeAll(keepingCapacity: false)
            return
        }
        advancedBatch[1] = now
        let valid = advancedBatch.withUnsafeMutableBufferPointer { giligili_plan_comments($0.baseAddress, $0.count) }
        guard valid != 0 else { return }
        var keep: Set<Int> = []
        var bytes = 0.0
        for (index, item) in layout.advanced.enumerated() {
            let offset = 6 + index * 26
            let change = advancedBatch[offset + 25]
            if updateBoundary && change >= 0 {
                nextChange = min(nextChange, change)
            }
            guard advancedBatch[offset + 20] != 0 else { continue }
            let cost = Double(item.glyph.width * item.glyph.height * preparedScale * preparedScale * 4)
            guard keep.count < 64, bytes + cost <= 16 * 1024 * 1024 else { continue }
            bytes += cost
            keep.insert(index)
            let layer: GiliGiliOverlayGlyphLayer
            if let existing = advancedVisible[index] {
                layer = existing
            } else {
                layer = GiliGiliOverlayGlyphLayer(item.glyph, subtitle: false, scale: preparedScale)
                layer.anchorPoint = CGPoint(x: item.glyph.insetX / max(1, item.glyph.width),
                                            y: item.glyph.insetY / max(1, item.glyph.height))
                layer.zPosition = CGFloat(index + 1)
                let transform = CGAffineTransform.identity
                    .rotated(by: item.rotateZ * .pi / 180)
                    .scaledBy(x: item.horizontalScale, y: 1)
                layer.transform = CATransform3DMakeAffineTransform(transform)
                self.layer.insertSublayer(layer, below: subtitle)
                advancedVisible[index] = layer
            }
            layer.position = CGPoint(x: CGFloat(advancedBatch[offset + 21]), y: CGFloat(advancedBatch[offset + 22]))
            layer.opacity = Float(advancedBatch[offset + 23])
            if advancedBatch[offset + 24] != 0 { advancedAnimating = true }
        }
        for id in Array(advancedVisible.keys) where !keep.contains(id) {
            advancedVisible.removeValue(forKey: id)?.removeFromSuperlayer()
        }
    }

    fileprivate func frameTick(timestamp: CFTimeInterval) {
        guard eligible(), playing, case .ready(let layout, _, _) = layoutState else { refresh(); return }
        let now = position(timestamp: timestamp)
        if now >= nextChange || now < lastPosition - 100 { refresh(); return }
        lastPosition = now
        let wasAnimating = advancedAnimating
        CATransaction.begin()
        CATransaction.setDisableActions(true)
        for comment in moving { visible[comment.id]?.frame = comment.frame(now: now) }
        if !layout.advanced.isEmpty {
            updateAdvanced(layout: layout, now: now, updateBoundary: false)
        }
        CATransaction.commit()
        if wasAnimating && !advancedAnimating && moving.isEmpty {
            refresh()
        }
    }

    private func schedule(playing: Bool) {
        guard playing else { cancelSchedule(); return }
        if !moving.isEmpty || advancedAnimating {
            switch renderSchedule {
            case .displayLink:
                return
            case .boundary(let player, let observer, _, _):
                player.removeTimeObserver(observer)
                boundaryRevision += 1
            case .idle:
                break
            }
            let link = CADisplayLink(target: displayTarget, selector: #selector(GiliGiliOverlayDisplayTarget.tick(_:)))
            let maxFps = Float(max(60, window?.windowScene?.screen.maximumFramesPerSecond ?? 60))
            link.preferredFrameRateRange = CAFrameRateRange(minimum: 30, maximum: maxFps, preferred: maxFps)
            link.add(to: .main, forMode: .common)
            renderSchedule = .displayLink(link)
        } else {
            if case .displayLink(let link) = renderSchedule {
                link.invalidate()
                renderSchedule = .idle
            }
            guard case .avPlayer(let player, _, _) = clockSource, nextChange.isFinite else {
                cancelSchedule()
                return
            }
            if case .boundary(let boundPlayer, _, let boundTime, _) = renderSchedule,
               boundPlayer === player && boundTime == nextChange {
                return
            }
            cancelSchedule()
            let revision = boundaryRevision
            let time = CMTime(seconds: nextChange / 1000, preferredTimescale: 60000)
            let observer = player.addBoundaryTimeObserver(forTimes: [NSValue(time: time)], queue: .main) { [weak self] in
                Task { @MainActor in
                    guard let self,
                          case .boundary(let activePlayer, let activeObserver, _, let activeRevision) = self.renderSchedule,
                          activeRevision == revision else { return }
                    activePlayer.removeTimeObserver(activeObserver)
                    self.renderSchedule = .idle
                    self.refresh()
                }
            }
            renderSchedule = .boundary(player: player, observer: observer, time: nextChange, revision: revision)
        }
    }

    private func cancelSchedule() {
        boundaryRevision += 1
        switch renderSchedule {
        case .idle:
            break
        case .displayLink(let link):
            link.invalidate()
        case .boundary(let player, let observer, _, _):
            player.removeTimeObserver(observer)
        }
        renderSchedule = .idle
    }

    private func publishCaption(_ glyph: CGRect, margin: CGFloat) {
        let travel = bounds.height - glyph.height - margin * 2
        guard draggable, !glyph.isNull, travel > 1, let stage = superview,
              stage.bounds.width > 0, stage.bounds.height > 0 else {
            if let hit = lastHit {
                lastHit = nil
                captionBounds?(["id": hit.id])
            }
            return
        }
        let rect = convert(glyph, to: stage).intersection(stage.bounds)
        guard !rect.isEmpty else {
            publishCaption(.null, margin: 0)
            return
        }
        let hit = CaptionHit(id: sessionID,
                             rect: rect.applying(CGAffineTransform(scaleX: 1 / stage.bounds.width, y: 1 / stage.bounds.height)),
                             start: max(0, min(1, (glyph.minY - margin) / travel)),
                             travel: travel / stage.bounds.height)
        guard hit != lastHit else { return }
        lastHit = hit
        captionBounds?(["id": hit.id, "rect": [hit.rect.minX, hit.rect.minY, hit.rect.maxX, hit.rect.maxY],
                        "start": hit.start, "travel": hit.travel])
    }

    private func clearLayers() {
        motion.reset()
        publishCaption(.null, margin: 0)
        for layer in visible.values { layer.removeFromSuperlayer() }
        visible.removeAll(keepingCapacity: false)
        for layer in advancedVisible.values { layer.removeFromSuperlayer() }
        advancedVisible.removeAll(keepingCapacity: false)
        advancedAnimating = false
        moving.removeAll(keepingCapacity: false)
        subtitle?.removeFromSuperlayer()
        subtitle = nil
        subtitleIndex = nil
    }
}

@MainActor
private final class GiliGiliOverlayDisplayTarget: NSObject {
    weak var overlay: GiliGiliVideoOverlay?
    init(_ overlay: GiliGiliVideoOverlay) { self.overlay = overlay }
    @objc func tick(_ link: CADisplayLink) { overlay?.frameTick(timestamp: link.timestamp) }
}

private struct GiliGiliOverlayTextLine {
    let line: CTLine
    let outline: CTLine
    let width: CGFloat
    let ascent: CGFloat
}

private struct GiliGiliOverlayGlyph {
    let lines: [GiliGiliOverlayTextLine]
    let width: CGFloat
    let height: CGFloat
    let lineHeight: CGFloat
    let insetX: CGFloat
    let insetY: CGFloat
    let textWidth: CGFloat
    let textHeight: CGFloat
    let backgroundOpacity: CGFloat
    let hasOutline: Bool
}

private struct GiliGiliOverlayAdvancedComment {
    let rotateZ: CGFloat
    let horizontalScale: CGFloat
    let glyph: GiliGiliOverlayGlyph
}

private struct GiliGiliOverlayComment {
    let id: Int
    let start: Double
    let end: Double
    let y: CGFloat
    let left: CGFloat
    let velocity: CGFloat
    let glyph: GiliGiliOverlayGlyph

    func frame(now: Double) -> CGRect {
        let x = left + CGFloat(now - start) * velocity
        return CGRect(x: x, y: y, width: glyph.width, height: glyph.height)
    }
}

private struct GiliGiliOverlayCue {
    let start: Double
    let end: Double
    let glyph: GiliGiliOverlayGlyph
}

private struct GiliGiliOverlayLayout: @unchecked Sendable {
    let id: Int64
    let opacity: Float
    let comments: [GiliGiliOverlayComment]
    let advanced: [GiliGiliOverlayAdvancedComment]
    let advancedBatch: [Double]
    let subtitles: [GiliGiliOverlayCue]
    let captionMargin: CGFloat
}

private actor GiliGiliOverlayPreparation {
    private struct Style: Decodable {
        let scale, weight, lineHeight, outline, area, opacity, scrollMs, fixedMs: Int
        let fixedSpeed, massive: Bool
    }

    private struct CaptionStyle: Decodable {
        let weight, outline, opacity, sideMargin, bottomMargin: Int
    }

    private struct Timeline: Decodable {
        let id: Int64
        let danmaku: [Comment]
        let subtitles: [Cue]
        let captionScale: Int
        let captionStyle: CaptionStyle?
        let style: Style?
        enum CodingKeys: CodingKey { case id, danmaku, subtitles, captionScale, captionStyle, style }
        init(from decoder: Decoder) throws {
            let values = try decoder.container(keyedBy: CodingKeys.self)
            id = try values.decode(Int64.self, forKey: .id)
            danmaku = Array(try values.decodeIfPresent([Comment].self, forKey: .danmaku)?.prefix(1056) ?? [])
            subtitles = Array(try values.decodeIfPresent([Cue].self, forKey: .subtitles)?.prefix(400) ?? [])
            style = try values.decodeIfPresent(Style.self, forKey: .style)
            captionScale = try values.decodeIfPresent(Int.self, forKey: .captionScale) ?? 100
            captionStyle = try values.decodeIfPresent(CaptionStyle.self, forKey: .captionStyle)
        }
    }
    private struct TrajectoryPayload: Decodable {
        let kind: String
        let fromX: Double?
        let fromXRel: Bool?
        let fromY: Double?
        let fromYRel: Bool?
        let toX: Double?
        let toXRel: Bool?
        let toY: Double?
        let toYRel: Bool?
        let points: [[Double]]?
    }
    private struct AdvancedPayload: Decodable {
        let durationMs: Int64
        let travelMs: Int64
        let delayMs: Int64
        let alphaStart: Double
        let alphaEnd: Double
        let easeIn: Bool
        let outline: Bool
        let rotateZ: Double
        let horizontalScale: Double
        let fontSize: Int
        let family: String?
        let layerSegment: Int64
        let layerOrder: Int
        let trajectory: TrajectoryPayload
    }
    private struct Comment: Decodable {
        let timeMs: Int64
        let text: String
        let mode: String
        let color: UInt32
        let own: Bool
        let advanced: AdvancedPayload?
        enum CodingKeys: CodingKey { case timeMs, text, mode, color, own, advanced }
        init(from decoder: Decoder) throws {
            let values = try decoder.container(keyedBy: CodingKeys.self)
            timeMs = max(0, try values.decode(Int64.self, forKey: .timeMs))
            mode = try values.decodeIfPresent(String.self, forKey: .mode) ?? "scroll"
            let rawText = String(try values.decode(String.self, forKey: .text).prefix(240))
            if mode == "advanced" {
                text = rawText.replacingOccurrences(of: "\r\n", with: "\n").replacingOccurrences(of: "\r", with: "\n")
            } else {
                text = rawText.replacingOccurrences(of: "\n", with: " ").replacingOccurrences(of: "\r", with: " ")
            }
            own = try values.decodeIfPresent(Bool.self, forKey: .own) ?? false
            color = try values.decodeIfPresent(UInt32.self, forKey: .color) ?? 0xffffff
            advanced = try values.decodeIfPresent(AdvancedPayload.self, forKey: .advanced)
        }
    }
    private struct Cue: Decodable {
        let startMs: Int64
        let endMs: Int64
        let text: String
    }
    private var cachedJSON = ""
    private var cachedTimeline: Timeline?

    func clear() { cachedJSON = ""; cachedTimeline = nil }

    // V4 in apps/mobile/overlay/src/subjects.rs transforms the visible rectangle into source coordinates.
    // Only the comments crossing the subject need a list of opacity changes.
    func occlusions(_ layout: GiliGiliOverlayLayout, size: CGSize, key: Int64, crop: GiliGiliVideoViewport) -> [Int: [Double]] {
        guard key > 0, !layout.comments.isEmpty, size.width > 0, size.height > 0, !Task.isCancelled else { return [:] }
        let header = 10
        var batch = [Double](repeating: 0, count: header + layout.comments.count * 32)
        batch[0] = 4
        batch[1] = Double(key)
        batch[2] = Double(crop.rect.minX)
        batch[3] = Double(crop.rect.minY)
        batch[4] = Double(crop.rect.width)
        batch[5] = Double(crop.rect.height)
        batch[6] = Double(crop.transform.a)
        batch[7] = Double(crop.transform.b)
        batch[8] = Double(crop.transform.c)
        batch[9] = Double(crop.transform.d)
        for (index, item) in layout.comments.enumerated() {
            let offset = header + 32 * index
            batch[offset] = item.start
            batch[offset + 1] = item.end
            batch[offset + 2] = Double(item.left / size.width)
            batch[offset + 3] = Double(item.velocity / size.width)
            batch[offset + 4] = Double(item.glyph.width / size.width)
            batch[offset + 5] = Double(item.y / size.height)
            batch[offset + 6] = Double((item.y + item.glyph.height) / size.height)
        }
        let valid = batch.withUnsafeMutableBufferPointer { giligili_plan_comments($0.baseAddress, $0.count) }
        guard valid != 0, !Task.isCancelled else { return [:] }
        var result: [Int: [Double]] = [:]
        for (index, item) in layout.comments.enumerated() {
            let offset = header + 32 * index
            let count = Int(batch[offset])
            if count > 0 { result[item.id] = Array(batch[(offset + 1)...(offset + count)]) }
        }
        return result
    }

    func prepare(_ json: String, size: CGSize) throws -> GiliGiliOverlayLayout {
        try Task.checkCancellation()
        let timeline: Timeline
        if json == cachedJSON, let cachedTimeline { timeline = cachedTimeline }
        else {
            let decoded = try JSONDecoder().decode(Timeline.self, from: Data(json.utf8))
            try Task.checkCancellation()
            cachedJSON = json
            cachedTimeline = decoded
            timeline = decoded
        }
        let style = timeline.style
        let base = max(22, min(36, size.height / 22))
        let fontSize = base * CGFloat(max(60, min(180, style?.scale ?? 100))) / 100
        let defaultFont = CTFontCreateUIFontForLanguage(.system, fontSize, nil)
            ?? CTFontCreateWithName("Helvetica" as CFString, fontSize, nil)
        let weight: UIFont.Weight
        switch style?.weight ?? 600 {
        case 0..<450: weight = .regular
        case 450..<550: weight = .medium
        case 550..<650: weight = .semibold
        default: weight = .bold
        }
        let traits = [kCTFontWeightTrait as String: weight.rawValue]
        let descriptor = CTFontDescriptorCreateWithAttributes([kCTFontTraitsAttribute as String: traits] as CFDictionary)
        let font = CTFontCreateCopyWithAttributes(defaultFont, fontSize, nil, descriptor)
        let scale = CGFloat(max(80, min(140, timeline.captionScale))) / 100
        let caption = timeline.captionStyle
        let weights: [UIFont.Weight] = [.ultraLight, .thin, .light, .regular, .medium, .semibold, .bold, .heavy, .black]
        let captionWeight = weights[max(1, min(9, (caption?.weight ?? 400) / 100)) - 1]
        let captionTraits = [kCTFontWeightTrait as String: captionWeight.rawValue]
        let captionDescriptor = CTFontDescriptorCreateWithAttributes([kCTFontTraitsAttribute as String: captionTraits] as CFDictionary)
        let subtitleFont = CTFontCreateCopyWithAttributes(defaultFont, base * 1.1 * scale, nil, captionDescriptor)
        let side = CGFloat(max(2, min(20, caption?.sideMargin ?? 5))) / 100
        let margin = size.height * CGFloat(max(0, min(15, caption?.bottomMargin ?? 0))) / 100
        let background = CGFloat(max(0, min(100, caption?.opacity ?? 70))) / 100
        let outline = 7.0 * Double(max(0, min(4, caption?.outline ?? 1)))
        var subtitles: [GiliGiliOverlayCue] = []
        for cue in timeline.subtitles.sorted(by: { $0.startMs < $1.startMs }) {
            try Task.checkCancellation()
            guard cue.endMs > max(0, cue.startMs), !cue.text.isEmpty else { continue }
            let glyph = makeGlyph(String(cue.text.prefix(1000)), font: subtitleFont, color: 0xffffff,
                                  width: size.width * (1 - 2 * side), multiline: true, stroke: outline, background: background)
            subtitles.append(GiliGiliOverlayCue(start: Double(max(0, cue.startMs)), end: Double(cue.endMs), glyph: glyph))
        }
        let comments = try prepareComments(timeline, font: font, size: size,
            captionHeight: subtitles.map(\.glyph.height).max().map { $0 + margin } ?? 0)
        let opacity = Float(max(0, min(100, style?.opacity ?? 100))) / 100
        let (advanced, advancedBatch) = try prepareAdvanced(timeline, size: size, opacity: opacity)
        return GiliGiliOverlayLayout(id: timeline.id, opacity: opacity, comments: comments, advanced: advanced,
                                    advancedBatch: advancedBatch, subtitles: subtitles, captionMargin: margin)
    }

    private func prepareComments(_ timeline: Timeline, font: CTFont, size: CGSize,
                                 captionHeight: CGFloat) throws -> [GiliGiliOverlayComment] {
        let style = timeline.style
        if timeline.danmaku.isEmpty || style?.opacity == 0 { return [] }
        let regular = timeline.danmaku.filter { $0.mode != "advanced" }.prefix(800)
        if regular.isEmpty { return [] }
        let fontSize = CTFontGetSize(font)
        let lane = fontSize * CGFloat(max(10, min(30, style?.lineHeight ?? 16))) / 10
        let area = size.height * CGFloat(max(10, min(100, style?.area ?? 50))) / 100
        let available = captionHeight == 0 ? size.height : size.height - captionHeight - max(20, size.height * 0.05)
        let stroke = 7.0 * Double(max(0, min(50, style?.outline ?? 15))) / 15
        // See apps/mobile/overlay for the one-batch-per-window placement contract.
        var batch: [Double] = [1, Double(size.width), Double(max(1, min(area, available))), Double(lane),
            Double(style?.scrollMs ?? 7000), Double(style?.fixedMs ?? 4000),
            style?.fixedSpeed == true ? 1 : 0, style?.massive == true ? 1 : 0]
        batch.reserveCapacity(8 + regular.count * 4)
        var measured: [(start: Double, glyph: GiliGiliOverlayGlyph)] = []
        let ordered = regular.enumerated().sorted {
            ($0.element.timeMs, $0.offset) < ($1.element.timeMs, $1.offset)
        }
        for (_, comment) in ordered {
            try Task.checkCancellation()
            guard !comment.text.isEmpty else { continue }
            let glyph = makeGlyph(comment.text, font: font, color: comment.color,
                                  width: size.width * 1.5, multiline: false, stroke: stroke)
            guard !glyph.lines.isEmpty else { continue }
            let mode: Double
            switch comment.mode {
            case "reverse": mode = 1
            case "top": mode = 2
            case "bottom": mode = 3
            default: mode = 0
            }
            batch[3] = max(batch[3], Double(glyph.height))
            batch.append(Double(comment.timeMs))
            batch.append(Double(glyph.width))
            batch.append(mode)
            batch.append(comment.own ? 1 : 0)
            measured.append((Double(comment.timeMs), glyph))
        }
        try Task.checkCancellation()
        let valid = batch.withUnsafeMutableBufferPointer { giligili_plan_comments($0.baseAddress, $0.count) }
        guard valid != 0 else { return [] }
        var comments: [GiliGiliOverlayComment] = []
        for (index, item) in measured.enumerated() {
            let i = 8 + index * 4
            guard batch[i + 1] >= 0 else { continue }
            comments.append(GiliGiliOverlayComment(id: index, start: item.start, end: item.start + batch[i + 3],
                y: CGFloat(batch[i + 1]), left: CGFloat(batch[i]), velocity: CGFloat(batch[i + 2]), glyph: item.glyph))
        }
        return comments
    }

    private func prepareAdvanced(_ timeline: Timeline, size: CGSize, opacity: Float) throws -> ([GiliGiliOverlayAdvancedComment], [Double]) {
        guard opacity > 0 else { return ([], []) }
        let candidates = timeline.danmaku.enumerated().compactMap { (index, comment) -> (Int, Comment, AdvancedPayload)? in
            guard comment.mode == "advanced", let adv = comment.advanced, !comment.text.isEmpty, adv.durationMs > 0 else { return nil }
            return (index, comment, adv)
        }.sorted { lhs, rhs in
            if lhs.2.layerSegment != rhs.2.layerSegment { return lhs.2.layerSegment < rhs.2.layerSegment }
            if lhs.2.layerOrder != rhs.2.layerOrder { return lhs.2.layerOrder < rhs.2.layerOrder }
            return lhs.0 < rhs.0
        }.prefix(256)
        if candidates.isEmpty { return ([], []) }
        let outlineFactor = Double(max(0, min(50, timeline.style?.outline ?? 15))) / 15
        var items: [GiliGiliOverlayAdvancedComment] = []
        var rows: [[Double]] = []
        var pathCoords: [Double] = []
        for (_, comment, adv) in candidates {
            try Task.checkCancellation()
            let fontSize = CGFloat(max(1, min(256, adv.fontSize)))
            let font = advancedFont(family: adv.family, size: fontSize)
            let stroke = adv.outline ? 7.0 * outlineFactor : 0.0
            let glyph = makeAdvancedGlyph(comment.text, font: font, color: comment.color, stroke: stroke)
            guard !glyph.lines.isEmpty else { continue }
            var row = [Double](repeating: 0, count: 26)
            row[0] = Double(comment.timeMs)
            row[1] = Double(max(1, min(60_000, adv.durationMs)))
            row[2] = Double(max(0, min(60_000, adv.delayMs)))
            row[3] = Double(max(0, min(60_000, adv.travelMs)))
            row[4] = adv.alphaStart.isFinite ? max(0, min(1, adv.alphaStart)) : 1
            row[5] = adv.alphaEnd.isFinite ? max(0, min(1, adv.alphaEnd)) : row[4]
            row[6] = adv.easeIn ? 1 : 0
            row[7] = Double(glyph.textWidth)
            row[8] = Double(glyph.textHeight)
            let rotateZ = adv.rotateZ.isFinite ? adv.rotateZ : 0
            let horizontalScale = adv.horizontalScale.isFinite ? adv.horizontalScale : 1
            row[9] = rotateZ
            row[10] = horizontalScale
            if adv.trajectory.kind == "path" {
                guard let points = adv.trajectory.points, !points.isEmpty else { continue }
                let offset = pathCoords.count
                var count = 0
                for pair in points where pathCoords.count / 2 < 4096 {
                    guard pair.count >= 2, pair[0].isFinite, pair[1].isFinite else { continue }
                    pathCoords.append(pair[0])
                    pathCoords.append(pair[1])
                    count += 1
                }
                guard count > 0 else { continue }
                row[11] = 1
                row[12] = Double(offset)
                row[13] = Double(count)
            } else {
                let fx = adv.trajectory.fromX.flatMap { $0.isFinite ? $0 : nil } ?? 0
                let fy = adv.trajectory.fromY.flatMap { $0.isFinite ? $0 : nil } ?? 0
                let tx = adv.trajectory.toX.flatMap { $0.isFinite ? $0 : nil } ?? fx
                let ty = adv.trajectory.toY.flatMap { $0.isFinite ? $0 : nil } ?? fy
                let fxRel = adv.trajectory.fromXRel ?? false
                let fyRel = adv.trajectory.fromYRel ?? false
                let txRel = adv.trajectory.toXRel ?? fxRel
                let tyRel = adv.trajectory.toYRel ?? fyRel
                row[11] = 0
                row[12] = fx
                row[13] = fxRel ? 1 : 0
                row[14] = fy
                row[15] = fyRel ? 1 : 0
                row[16] = tx
                row[17] = txRel ? 1 : 0
                row[18] = ty
                row[19] = tyRel ? 1 : 0
            }
            items.append(GiliGiliOverlayAdvancedComment(rotateZ: CGFloat(rotateZ), horizontalScale: CGFloat(horizontalScale), glyph: glyph))
            rows.append(row)
        }
        guard !rows.isEmpty else { return ([], []) }
        var batch: [Double] = [5, 0, Double(max(1, size.width)), Double(max(1, size.height)), Double(opacity), Double(rows.count)]
        batch.reserveCapacity(6 + rows.count * 26 + pathCoords.count)
        for row in rows { batch.append(contentsOf: row) }
        batch.append(contentsOf: pathCoords)
        return (items, batch)
    }

    private func advancedFont(family: String?, size: CGFloat) -> CTFont {
        let fallbackBase = CTFontCreateUIFontForLanguage(.system, size, nil)
            ?? CTFontCreateWithName("Helvetica" as CFString, size, nil)
        let boldTraits = [kCTFontWeightTrait as String: UIFont.Weight.bold.rawValue]
        let boldDescriptor = CTFontDescriptorCreateWithAttributes([kCTFontTraitsAttribute as String: boldTraits] as CFDictionary)
        let fallback = CTFontCreateCopyWithAttributes(fallbackBase, size, nil, boldDescriptor)
        guard let raw = family?.trimmingCharacters(in: .whitespacesAndNewlines), !raw.isEmpty else {
            return fallback
        }
        let candidates: [String]
        switch raw.lowercased() {
        case "simsun", "nsimsun", "宋体":
            candidates = ["Songti SC", "STSong", raw]
        case "fangsong", "仿宋":
            candidates = ["STFangsong", "Songti SC", raw]
        case "kaiti", "楷体":
            candidates = ["Kaiti SC", "STKaiti", raw]
        case "simhei", "黑体", "microsoft yahei", "microsoft yahei ui", "微软雅黑":
            candidates = ["PingFang SC", "Heiti SC", raw]
        case "monospace", "courier", "courier new", "consolas":
            candidates = ["Menlo", "Courier New", raw]
        default:
            candidates = [raw]
        }
        for name in candidates {
            let descriptor = CTFontDescriptorCreateWithAttributes([
                kCTFontFamilyNameAttribute as String: name,
                kCTFontTraitsAttribute as String: boldTraits,
            ] as CFDictionary)
            let matched = CTFontCreateWithFontDescriptor(descriptor, size, nil)
            let actual = CTFontCopyFamilyName(matched) as String
            if actual.caseInsensitiveCompare(name) == .orderedSame {
                return matched
            }
        }
        return fallback
    }

    private func makeAdvancedGlyph(_ text: String, font: CTFont, color: UInt32, stroke: Double) -> GiliGiliOverlayGlyph {
        let ink = CGColor(red: CGFloat((color >> 16) & 255) / 255, green: CGFloat((color >> 8) & 255) / 255,
                          blue: CGFloat(color & 255) / 255, alpha: 1)
        let attributes: [NSAttributedString.Key: Any] = [
            NSAttributedString.Key(kCTFontAttributeName as String): font,
            NSAttributedString.Key(kCTForegroundColorAttributeName as String): ink,
        ]
        let luminance = 299 * ((color >> 16) & 255) + 587 * ((color >> 8) & 255) + 114 * (color & 255)
        var contour = attributes
        contour[NSAttributedString.Key(kCTStrokeColorAttributeName as String)] = CGColor(gray: luminance < 72_000 ? 1 : 0, alpha: 0.96)
        contour[NSAttributedString.Key(kCTStrokeWidthAttributeName as String)] = stroke
        let fontSize = CTFontGetSize(font)
        let lineHeight = fontSize
        var result: [GiliGiliOverlayTextLine] = []
        for rawLine in text.split(separator: "\n", omittingEmptySubsequences: false).prefix(32) {
            let piece = String(rawLine)
            let line = CTLineCreateWithAttributedString(NSAttributedString(string: piece, attributes: attributes) as CFAttributedString)
            let outlineLine = CTLineCreateWithAttributedString(NSAttributedString(string: piece, attributes: contour) as CFAttributedString)
            var ascent: CGFloat = 0, descent: CGFloat = 0, leading: CGFloat = 0
            let measured = CGFloat(CTLineGetTypographicBounds(line, &ascent, &descent, &leading))
            let centeredAscent = (lineHeight + ascent - descent) / 2
            result.append(GiliGiliOverlayTextLine(line: line, outline: outlineLine, width: max(0, measured), ascent: centeredAscent))
        }
        let textWidth = max(1, result.map(\.width).max() ?? 1)
        let textHeight = lineHeight * CGFloat(max(1, result.count))
        let pad = ceil(fontSize * 0.25) + 4
        return GiliGiliOverlayGlyph(lines: result, width: ceil(textWidth + pad * 2),
                                    height: ceil(textHeight + pad * 2), lineHeight: lineHeight,
                                    insetX: pad, insetY: pad, textWidth: textWidth, textHeight: textHeight,
                                    backgroundOpacity: 0, hasOutline: stroke > 0)
    }

    private func makeGlyph(_ text: String, font: CTFont, color: UInt32, width: CGFloat,
                           multiline: Bool, stroke: Double = 7, background: CGFloat = 0) -> GiliGiliOverlayGlyph {
        let ink = CGColor(red: CGFloat((color >> 16) & 255) / 255, green: CGFloat((color >> 8) & 255) / 255,
                          blue: CGFloat(color & 255) / 255, alpha: 1)
        let attributes: [NSAttributedString.Key: Any] = [
            NSAttributedString.Key(kCTFontAttributeName as String): font,
            NSAttributedString.Key(kCTForegroundColorAttributeName as String): ink,
        ]
        let luminance = 299 * ((color >> 16) & 255) + 587 * ((color >> 8) & 255) + 114 * (color & 255)
        var contour = attributes
        contour[NSAttributedString.Key(kCTStrokeColorAttributeName as String)] = CGColor(gray: luminance < 72_000 ? 1 : 0, alpha: 0.96)
        contour[NSAttributedString.Key(kCTStrokeWidthAttributeName as String)] = stroke
        let outline = CTTypesetterCreateWithAttributedString(NSAttributedString(string: text, attributes: contour) as CFAttributedString)
        let attributed = NSAttributedString(string: text, attributes: attributes)
        let typesetter = CTTypesetterCreateWithAttributedString(attributed as CFAttributedString)
        var result: [GiliGiliOverlayTextLine] = []
        var offset = 0
        repeat {
            let count = multiline ? CTTypesetterSuggestLineBreak(typesetter, offset, Double(width)) : attributed.length
            if count <= 0 { break }
            func makeLine(_ setter: CTTypesetter, _ style: [NSAttributedString.Key: Any]) -> CTLine {
                let line = CTTypesetterCreateLine(setter, CFRange(location: offset, length: count))
                if multiline || CTLineGetTypographicBounds(line, nil, nil, nil) <= Double(width) { return line }
                let token = CTLineCreateWithAttributedString(NSAttributedString(string: "…", attributes: style) as CFAttributedString)
                return CTLineCreateTruncatedLine(line, Double(width), .end, token) ?? line
            }
            let line = makeLine(typesetter, attributes)
            var ascent: CGFloat = 0, descent: CGFloat = 0, leading: CGFloat = 0
            let measured = CGFloat(CTLineGetTypographicBounds(line, &ascent, &descent, &leading))
            result.append(GiliGiliOverlayTextLine(line: line, outline: makeLine(outline, contour), width: min(width, max(1, measured)), ascent: ascent))
            offset += count
        } while multiline && offset < attributed.length && result.count < 3
        let lineHeight = ceil(CTFontGetSize(font) * 1.35)
        let textWidth = result.map(\.width).max() ?? 1
        let textHeight = lineHeight * CGFloat(max(1, result.count))
        return GiliGiliOverlayGlyph(lines: result, width: ceil(textWidth + 16),
                               height: textHeight + 8, lineHeight: lineHeight,
                               insetX: 8, insetY: 4, textWidth: textWidth, textHeight: textHeight,
                               backgroundOpacity: background, hasOutline: stroke > 0)
    }
}

private final class GiliGiliOverlayGlyphLayer: CALayer {
    private let glyph: GiliGiliOverlayGlyph?
    private let subtitle: Bool

    init(_ glyph: GiliGiliOverlayGlyph, subtitle: Bool, scale: CGFloat) {
        self.glyph = glyph
        self.subtitle = subtitle
        super.init()
        contentsScale = scale
        drawsAsynchronously = true
        bounds = CGRect(x: 0, y: 0, width: glyph.width, height: glyph.height)
        setNeedsDisplay()
    }
    override init(layer: Any) {
        let original = layer as? GiliGiliOverlayGlyphLayer
        glyph = original?.glyph
        subtitle = original?.subtitle ?? false
        super.init(layer: layer)
    }
    required init?(coder: NSCoder) { nil }

    override func draw(in context: CGContext) {
        guard let glyph else { return }
        context.setShouldAntialias(true)
        if subtitle {
            context.setFillColor(CGColor(gray: 0, alpha: glyph.backgroundOpacity))
            context.addPath(CGPath(roundedRect: bounds, cornerWidth: 5, cornerHeight: 5, transform: nil))
            context.fillPath()
        }
        context.textMatrix = .identity
        context.translateBy(x: 0, y: bounds.height)
        context.scaleBy(x: 1, y: -1)
        for (index, line) in glyph.lines.enumerated() {
            // A single negative stroke width overpaints narrow CJK stems.
            // Draw the contour first, then refill at the exact same baseline.
            let point = CGPoint(x: subtitle ? (glyph.width - line.width) / 2 : glyph.insetX,
                                y: bounds.height - glyph.insetY - line.ascent - CGFloat(index) * glyph.lineHeight)
            context.setLineJoin(.round)
            context.textPosition = point
            if glyph.hasOutline { CTLineDraw(line.outline, context) }
            context.textPosition = point
            CTLineDraw(line.line, context)
        }
    }
}
