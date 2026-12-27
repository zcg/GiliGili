import AVFoundation
#if os(iOS)
import AVKit
#endif

@MainActor
final class PlayerPictureInPicture: NSObject {
    #if os(iOS)
    private var controller: AVPictureInPictureController?
    private var possibleObservation: NSKeyValueObservation?
    private var admissionTimeout: Task<Void, Never>?
    private var pendingCompletion: ((Bool) -> Void)?
    private var restoringUI = false
    private(set) var isActive = false
    private(set) var isStarting = false

    var onModeChanged: ((Bool) -> Void)?
    var onStopped: ((Bool) -> Void)?

    static var isSupported: Bool {
        AVPictureInPictureController.isPictureInPictureSupported()
    }

    func start(playerLayer: AVPlayerLayer, completion: @escaping (Bool) -> Void) {
        guard Self.isSupported else {
            completion(false)
            return
        }
        if let existing = controller, existing.playerLayer === playerLayer {
            if existing.isPictureInPictureActive {
                completion(true)
                return
            }
        } else {
            detachController()
            guard let created = AVPictureInPictureController(playerLayer: playerLayer) else {
                completion(false)
                return
            }
            created.delegate = self
            created.canStartPictureInPictureAutomaticallyFromInline = false
            controller = created
        }
        guard let activeController = controller else {
            completion(false)
            return
        }
        finishPending(false)
        pendingCompletion = completion
        isStarting = true
        restoringUI = false

        admissionTimeout?.cancel()
        admissionTimeout = Task { @MainActor [weak self] in
            try? await Task.sleep(nanoseconds: 3_500_000_000)
            guard let self, !Task.isCancelled else { return }
            if !self.isActive {
                self.isStarting = false
                self.possibleObservation = nil
                self.finishPending(false)
            }
        }

        if activeController.isPictureInPicturePossible {
            activeController.startPictureInPicture()
        } else {
            possibleObservation = activeController.observe(\.isPictureInPicturePossible, options: [.new]) { [weak self] pip, _ in
                let possible = pip.isPictureInPicturePossible
                Task { @MainActor in
                    guard let self, possible, self.isStarting, !self.isActive,
                          self.controller === pip else { return }
                    self.possibleObservation = nil
                    pip.startPictureInPicture()
                }
            }
        }
    }

    func stop() {
        admissionTimeout?.cancel()
        admissionTimeout = nil
        possibleObservation = nil
        isStarting = false
        finishPending(false)
        if let controller, controller.isPictureInPictureActive {
            controller.stopPictureInPicture()
        }
    }

    func invalidate() {
        admissionTimeout?.cancel()
        admissionTimeout = nil
        possibleObservation = nil
        isStarting = false
        finishPending(false)
        if let controller, controller.isPictureInPictureActive {
            controller.stopPictureInPicture()
        }
        let wasActive = isActive
        isActive = false
        detachController()
        if wasActive {
            onModeChanged?(false)
        }
    }

    private func detachController() {
        possibleObservation = nil
        controller?.delegate = nil
        controller = nil
    }

    private func finishPending(_ ok: Bool) {
        let done = pendingCompletion
        pendingCompletion = nil
        done?(ok)
    }

    private func handleWillStart() {
        admissionTimeout?.cancel()
        admissionTimeout = nil
        possibleObservation = nil
        isStarting = false
        let changed = !isActive
        isActive = true
        finishPending(true)
        if changed {
            onModeChanged?(true)
        }
    }

    private func handleDidStart() {
        admissionTimeout?.cancel()
        admissionTimeout = nil
        possibleObservation = nil
        isStarting = false
        let changed = !isActive
        isActive = true
        finishPending(true)
        if changed {
            onModeChanged?(true)
        }
    }

    private func handleFailedToStart() {
        admissionTimeout?.cancel()
        admissionTimeout = nil
        possibleObservation = nil
        isStarting = false
        let wasActive = isActive
        isActive = false
        finishPending(false)
        if wasActive {
            onModeChanged?(false)
        }
    }

    private func handleRestoreUI(completionHandler: @escaping (Bool) -> Void) {
        restoringUI = true
        completionHandler(true)
    }

    private func handleDidStop() {
        admissionTimeout?.cancel()
        admissionTimeout = nil
        possibleObservation = nil
        isStarting = false
        let wasActive = isActive
        let restored = restoringUI
        isActive = false
        restoringUI = false
        finishPending(false)
        if wasActive {
            onModeChanged?(false)
        }
        onStopped?(restored)
    }
    #else
    private(set) var isActive = false
    private(set) var isStarting = false
    var onModeChanged: ((Bool) -> Void)?
    var onStopped: ((Bool) -> Void)?
    static var isSupported: Bool { false }
    func start(playerLayer: AVPlayerLayer, completion: @escaping (Bool) -> Void) {
        _ = playerLayer
        completion(false)
    }
    func stop() {}
    func invalidate() {}
    #endif
}

#if os(iOS)
extension PlayerPictureInPicture: AVPictureInPictureControllerDelegate {
    nonisolated func pictureInPictureControllerWillStartPictureInPicture(
        _ pictureInPictureController: AVPictureInPictureController
    ) {
        Task { @MainActor [weak self] in
            self?.handleWillStart()
        }
    }

    nonisolated func pictureInPictureControllerDidStartPictureInPicture(
        _ pictureInPictureController: AVPictureInPictureController
    ) {
        Task { @MainActor [weak self] in
            self?.handleDidStart()
        }
    }

    nonisolated func pictureInPictureController(
        _ pictureInPictureController: AVPictureInPictureController,
        failedToStartPictureInPictureWithError error: Error
    ) {
        Task { @MainActor [weak self] in
            self?.handleFailedToStart()
        }
    }

    nonisolated func pictureInPictureController(
        _ pictureInPictureController: AVPictureInPictureController,
        restoreUserInterfaceForPictureInPictureStopWithCompletionHandler completionHandler: @escaping (Bool) -> Void
    ) {
        DispatchQueue.main.async { [weak self] in
            guard let self else {
                completionHandler(false)
                return
            }
            self.handleRestoreUI(completionHandler: completionHandler)
        }
    }

    nonisolated func pictureInPictureControllerDidStopPictureInPicture(
        _ pictureInPictureController: AVPictureInPictureController
    ) {
        Task { @MainActor [weak self] in
            self?.handleDidStop()
        }
    }
}
#endif
