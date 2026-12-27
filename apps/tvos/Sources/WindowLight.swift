import UIKit

@MainActor
final class WindowLight {
    #if os(iOS)
    private static var owners: [ObjectIdentifier: WindowLight] = [:]
    private weak var screen: UIScreen?
    private var screenId: ObjectIdentifier?
    private weak var observedScreen: UIScreen?
    private var previous: CGFloat = 0
    private var applied: CGFloat = -1
    private var observer: NSObjectProtocol?
    private(set) var systemLight: Int = 0
    private let onSystemLightChanged: (Int) -> Void

    init(onSystemLightChanged: @escaping (Int) -> Void) {
        self.onSystemLightChanged = onSystemLightChanged
    }

    static func percent(from brightness: CGFloat) -> Int {
        guard brightness.isFinite && brightness >= 0 else { return 0 }
        return max(5, min(100, Int((brightness * 100).rounded())))
    }

    func attach(to target: UIScreen?) {
        if observedScreen === target {
            refreshSystemLight(from: target)
            return
        }
        if let observer {
            NotificationCenter.default.removeObserver(observer)
            self.observer = nil
        }
        observedScreen = target
        guard let target else { return }
        refreshSystemLight(from: target)
        observer = NotificationCenter.default.addObserver(
            forName: UIScreen.brightnessDidChangeNotification,
            object: target,
            queue: .main
        ) { [weak self, weak target] _ in
            Task { @MainActor in
                guard let self, let target else { return }
                self.handleExternalBrightnessChange(target)
            }
        }
    }

    func refreshSystemLight(from target: UIScreen?) {
        guard let target else { return }
        if let id = screenId, Self.owners[id] === self, abs(target.brightness - applied) < 0.015 {
            let level = Self.percent(from: previous)
            if level > 0 && level != systemLight {
                systemLight = level
                onSystemLightChanged(level)
            }
            return
        }
        let level = Self.percent(from: target.brightness)
        if level > 0 && level != systemLight {
            systemLight = level
            onSystemLightChanged(level)
        }
    }

    private func handleExternalBrightnessChange(_ target: UIScreen) {
        let current = target.brightness
        if let id = screenId, Self.owners[id] === self {
            if abs(current - applied) < 0.015 { return }
            previous = current
        }
        let level = Self.percent(from: current)
        if level > 0 && level != systemLight {
            systemLight = level
            onSystemLightChanged(level)
        }
    }

    func apply(screen target: UIScreen?, percent: Int) {
        guard let target, percent > 0 else {
            restore()
            return
        }
        let targetId = ObjectIdentifier(target)
        if let existingId = screenId, existingId != targetId {
            restore()
        }
        let currentBrightness = target.brightness
        if Self.owners[targetId] !== self {
            if let prior = Self.owners[targetId], abs(prior.applied - currentBrightness) < 0.015 {
                previous = prior.previous
            } else {
                previous = currentBrightness
            }
            Self.owners[targetId] = self
            screen = target
            screenId = targetId
        } else if abs(currentBrightness - applied) >= 0.015 {
            previous = currentBrightness
        }
        let clamped = max(5, min(100, percent))
        let nextValue = CGFloat(clamped) / 100.0
        applied = nextValue
        if abs(target.brightness - nextValue) >= 0.005 {
            target.brightness = nextValue
        }
    }

    func restore() {
        guard let id = screenId else { return }
        let target = screen
        screen = nil
        screenId = nil
        guard Self.owners[id] === self else {
            applied = -1
            return
        }
        Self.owners.removeValue(forKey: id)
        if let target, abs(target.brightness - applied) < 0.015 && abs(previous - applied) >= 0.005 {
            target.brightness = previous
        }
        applied = -1
        if let target {
            refreshSystemLight(from: target)
        }
    }

    func dispose() {
        restore()
        if let observer {
            NotificationCenter.default.removeObserver(observer)
            self.observer = nil
        }
        observedScreen = nil
    }
    #else
    private(set) var systemLight: Int = 0
    init(onSystemLightChanged: @escaping (Int) -> Void) { _ = onSystemLightChanged }
    func attach(to target: UIScreen?) { _ = target }
    func refreshSystemLight(from target: UIScreen?) { _ = target }
    func apply(screen target: UIScreen?, percent: Int) { _ = (target, percent) }
    func restore() {}
    func dispose() {}
    #endif
}
