#if os(iOS)
import AVFoundation
import CoreImage
import PhotosUI
import UIKit
import UniformTypeIdentifiers
import Vision

@_cdecl("giligili_scan_qr")
func scanQr(_ parent: UInt) {
    DispatchQueue.main.async {
        let controller = UIApplication.shared.connectedScenes
            .compactMap { $0 as? UIWindowScene }
            .flatMap { $0.windows }
            .compactMap { $0.rootViewController as? GiliGiliController }
            .first { $0.isViewLoaded && UInt(bitPattern: Unmanaged.passUnretained($0.view).toOpaque()) == parent }
        guard let controller, controller.presentedViewController == nil else {
            giligili_scan_qr_result(-1, nil, 0)
            return
        }
        let scanner = QrScannerViewController()
        scanner.modalPresentationStyle = .fullScreen
        controller.present(scanner, animated: true)
    }
}

final class QrScannerViewController: UIViewController,
    AVCaptureMetadataOutputObjectsDelegate,
    PHPickerViewControllerDelegate
{
    private let sessionQueue = DispatchQueue(label: "io.github.giligili.qr.camera")
    private let captureSession = AVCaptureSession()
    private var previewLayer: AVCaptureVideoPreviewLayer?
    private var captureDevice: AVCaptureDevice?
    private var sessionConfigured = false
    private var torchEnabled = false
    private var completed = false

    private let previewContainer = UIView()
    private let hintLabel = UILabel()
    private let torchButton = UIButton(type: .system)

    override var prefersStatusBarHidden: Bool { false }
    override var preferredStatusBarStyle: UIStatusBarStyle { .lightContent }

    override func viewDidLoad() {
        super.viewDidLoad()
        view.backgroundColor = .black
        buildLayout()
        prepareCamera()
    }

    override func viewDidLayoutSubviews() {
        super.viewDidLayoutSubviews()
        previewLayer?.frame = previewContainer.bounds
        updateVideoOrientation()
    }

    override func viewWillAppear(_ animated: Bool) {
        super.viewWillAppear(animated)
        sessionQueue.async { [weak self] in
            guard let self, self.sessionConfigured, !self.captureSession.isRunning else { return }
            self.captureSession.startRunning()
        }
    }

    override func viewWillDisappear(_ animated: Bool) {
        super.viewWillDisappear(animated)
        setTorch(false)
        sessionQueue.async { [weak self] in
            guard let self, self.captureSession.isRunning else { return }
            self.captureSession.stopRunning()
        }
    }

    deinit {
        deliverResult(status: 0, text: nil)
    }

    private func buildLayout() {
        previewContainer.translatesAutoresizingMaskIntoConstraints = false
        previewContainer.backgroundColor = .black
        view.addSubview(previewContainer)

        let reticle = UIView()
        reticle.translatesAutoresizingMaskIntoConstraints = false
        reticle.backgroundColor = .clear
        reticle.layer.cornerRadius = 12
        reticle.layer.borderWidth = 2
        reticle.layer.borderColor = UIColor(red: 0.984, green: 0.447, blue: 0.6, alpha: 0.88).cgColor
        reticle.isUserInteractionEnabled = false
        view.addSubview(reticle)

        hintLabel.translatesAutoresizingMaskIntoConstraints = false
        hintLabel.text = "对准登录二维码"
        hintLabel.textColor = UIColor(white: 0.96, alpha: 0.92)
        hintLabel.font = .systemFont(ofSize: 14, weight: .regular)
        hintLabel.textAlignment = .center
        hintLabel.numberOfLines = 0
        hintLabel.backgroundColor = UIColor(white: 0.08, alpha: 0.65)
        hintLabel.layer.cornerRadius = 14
        hintLabel.clipsToBounds = true
        view.addSubview(hintLabel)

        let topBar = UIView()
        topBar.translatesAutoresizingMaskIntoConstraints = false
        topBar.backgroundColor = UIColor(white: 0.05, alpha: 0.6)
        view.addSubview(topBar)

        let closeButton = makePillButton(title: "返回")
        closeButton.accessibilityIdentifier = "qr-scan-close"
        closeButton.addTarget(self, action: #selector(handleCancel), for: .touchUpInside)
        topBar.addSubview(closeButton)

        let titleLabel = UILabel()
        titleLabel.translatesAutoresizingMaskIntoConstraints = false
        titleLabel.text = "扫码授权"
        titleLabel.textColor = .white
        titleLabel.font = .systemFont(ofSize: 17, weight: .semibold)
        topBar.addSubview(titleLabel)

        let bottomBar = UIView()
        bottomBar.translatesAutoresizingMaskIntoConstraints = false
        bottomBar.backgroundColor = UIColor(white: 0.05, alpha: 0.65)
        view.addSubview(bottomBar)

        let albumButton = makePillButton(title: "相册")
        albumButton.accessibilityIdentifier = "qr-scan-album"
        albumButton.addTarget(self, action: #selector(handlePickAlbum), for: .touchUpInside)

        stylePillButton(torchButton, title: "手电筒")
        torchButton.accessibilityIdentifier = "qr-scan-torch"
        torchButton.isHidden = true
        torchButton.addTarget(self, action: #selector(handleToggleTorch), for: .touchUpInside)

        let pasteButton = makePillButton(title: "粘贴")
        pasteButton.accessibilityIdentifier = "qr-scan-paste"
        pasteButton.addTarget(self, action: #selector(handlePaste), for: .touchUpInside)

        let actions = UIStackView(arrangedSubviews: [albumButton, pasteButton, torchButton])
        actions.translatesAutoresizingMaskIntoConstraints = false
        actions.axis = .horizontal
        actions.spacing = 14
        actions.alignment = .center
        bottomBar.addSubview(actions)

        let safe = view.safeAreaLayoutGuide
        NSLayoutConstraint.activate([
            previewContainer.topAnchor.constraint(equalTo: view.topAnchor),
            previewContainer.bottomAnchor.constraint(equalTo: view.bottomAnchor),
            previewContainer.leadingAnchor.constraint(equalTo: view.leadingAnchor),
            previewContainer.trailingAnchor.constraint(equalTo: view.trailingAnchor),

            reticle.centerXAnchor.constraint(equalTo: view.centerXAnchor),
            reticle.centerYAnchor.constraint(equalTo: view.centerYAnchor, constant: -24),
            reticle.widthAnchor.constraint(equalToConstant: 248),
            reticle.heightAnchor.constraint(equalToConstant: 248),

            hintLabel.topAnchor.constraint(equalTo: reticle.bottomAnchor, constant: 20),
            hintLabel.centerXAnchor.constraint(equalTo: view.centerXAnchor),
            hintLabel.leadingAnchor.constraint(greaterThanOrEqualTo: safe.leadingAnchor, constant: 24),
            hintLabel.trailingAnchor.constraint(lessThanOrEqualTo: safe.trailingAnchor, constant: -24),
            hintLabel.heightAnchor.constraint(greaterThanOrEqualToConstant: 36),

            topBar.topAnchor.constraint(equalTo: view.topAnchor),
            topBar.leadingAnchor.constraint(equalTo: view.leadingAnchor),
            topBar.trailingAnchor.constraint(equalTo: view.trailingAnchor),

            closeButton.topAnchor.constraint(equalTo: safe.topAnchor, constant: 10),
            closeButton.leadingAnchor.constraint(equalTo: safe.leadingAnchor, constant: 16),
            closeButton.bottomAnchor.constraint(equalTo: topBar.bottomAnchor, constant: -10),

            titleLabel.centerYAnchor.constraint(equalTo: closeButton.centerYAnchor),
            titleLabel.leadingAnchor.constraint(equalTo: closeButton.trailingAnchor, constant: 12),
            titleLabel.trailingAnchor.constraint(lessThanOrEqualTo: safe.trailingAnchor, constant: -16),

            bottomBar.bottomAnchor.constraint(equalTo: view.bottomAnchor),
            bottomBar.leadingAnchor.constraint(equalTo: view.leadingAnchor),
            bottomBar.trailingAnchor.constraint(equalTo: view.trailingAnchor),

            actions.topAnchor.constraint(equalTo: bottomBar.topAnchor, constant: 16),
            actions.centerXAnchor.constraint(equalTo: bottomBar.centerXAnchor),
            actions.bottomAnchor.constraint(equalTo: safe.bottomAnchor, constant: -16),
        ])
    }

    private func makePillButton(title: String) -> UIButton {
        let button = UIButton(type: .system)
        stylePillButton(button, title: title)
        return button
    }

    private func stylePillButton(_ button: UIButton, title: String) {
        button.translatesAutoresizingMaskIntoConstraints = false
        var config = UIButton.Configuration.filled()
        config.title = title
        config.cornerStyle = .capsule
        config.contentInsets = NSDirectionalEdgeInsets(top: 10, leading: 18, bottom: 10, trailing: 18)
        config.baseForegroundColor = .white
        config.baseBackgroundColor = UIColor(white: 0.18, alpha: 0.85)
        button.configuration = config
    }

    private func prepareCamera() {
        guard AVCaptureDevice.default(for: .video) != nil else {
            hintLabel.text = "相机不可用，可从相册选择"
            return
        }
        switch AVCaptureDevice.authorizationStatus(for: .video) {
        case .authorized:
            configureCaptureSession()
        case .notDetermined:
            AVCaptureDevice.requestAccess(for: .video) { [weak self] granted in
                DispatchQueue.main.async {
                    guard let self else { return }
                    if granted {
                        self.configureCaptureSession()
                    } else {
                        self.hintLabel.text = "未开启相机权限，可从相册选择"
                    }
                }
            }
        default:
            hintLabel.text = "未开启相机权限，可从相册选择"
        }
    }

    private func configureCaptureSession() {
        sessionQueue.async { [weak self] in
            guard let self, !self.sessionConfigured else { return }
            guard let device = AVCaptureDevice.default(.builtInWideAngleCamera, for: .video, position: .back)
                ?? AVCaptureDevice.default(for: .video),
                let input = try? AVCaptureDeviceInput(device: device)
            else {
                DispatchQueue.main.async {
                    self.hintLabel.text = "相机不可用，可从相册选择"
                }
                return
            }
            self.captureSession.beginConfiguration()
            if self.captureSession.canAddInput(input) {
                self.captureSession.addInput(input)
            }
            let output = AVCaptureMetadataOutput()
            if self.captureSession.canAddOutput(output) {
                self.captureSession.addOutput(output)
                output.setMetadataObjectsDelegate(self, queue: DispatchQueue.main)
                if output.availableMetadataObjectTypes.contains(.qr) {
                    output.metadataObjectTypes = [.qr]
                }
            }
            self.captureSession.commitConfiguration()
            self.captureDevice = device
            self.sessionConfigured = true
            let hasTorch = device.hasTorch
            DispatchQueue.main.async {
                let layer = AVCaptureVideoPreviewLayer(session: self.captureSession)
                layer.videoGravity = .resizeAspectFill
                layer.frame = self.previewContainer.bounds
                self.previewContainer.layer.addSublayer(layer)
                self.previewLayer = layer
                self.updateVideoOrientation()
                self.torchButton.isHidden = !hasTorch
            }
            self.captureSession.startRunning()
        }
    }

    private func updateVideoOrientation() {
        guard let connection = previewLayer?.connection else { return }
        let angle: CGFloat = switch view.window?.windowScene?.interfaceOrientation {
        case .landscapeLeft: 180
        case .landscapeRight: 0
        case .portraitUpsideDown: 270
        default: 90
        }
        if connection.isVideoRotationAngleSupported(angle) {
            connection.videoRotationAngle = angle
        }
    }

    func metadataOutput(
        _ output: AVCaptureMetadataOutput,
        didOutput metadataObjects: [AVMetadataObject],
        from connection: AVCaptureConnection
    ) {
        guard !completed else { return }
        for item in metadataObjects {
            if let code = item as? AVMetadataMachineReadableCodeObject,
               code.type == .qr,
               let text = code.stringValue?.trimmingCharacters(in: .whitespacesAndNewlines),
               !text.isEmpty
            {
                finish(status: 1, text: text)
                return
            }
        }
    }

    @objc private func handlePaste() {
        finish(status: 2, text: nil)
    }

    @objc private func handleCancel() {
        finish(status: 0, text: nil)
    }

    @objc private func handleToggleTorch() {
        setTorch(!torchEnabled)
    }

    private func setTorch(_ enabled: Bool) {
        sessionQueue.async { [weak self] in
            guard let self, let device = self.captureDevice, device.hasTorch else { return }
            do {
                try device.lockForConfiguration()
                device.torchMode = enabled ? .on : .off
                device.unlockForConfiguration()
                DispatchQueue.main.async {
                    self.torchEnabled = enabled
                    var config = self.torchButton.configuration
                    config?.title = enabled ? "关闭手电" : "手电筒"
                    self.torchButton.configuration = config
                }
            } catch {}
        }
    }

    @objc private func handlePickAlbum() {
        var config = PHPickerConfiguration()
        config.filter = .images
        config.selectionLimit = 1
        let picker = PHPickerViewController(configuration: config)
        picker.delegate = self
        present(picker, animated: true)
    }

    func picker(_ picker: PHPickerViewController, didFinishPicking results: [PHPickerResult]) {
        picker.dismiss(animated: true)
        guard let provider = results.first?.itemProvider else { return }
        hintLabel.text = "正在识别…"
        if provider.hasItemConformingToTypeIdentifier(UTType.image.identifier) {
            provider.loadDataRepresentation(forTypeIdentifier: UTType.image.identifier) { [weak self] data, _ in
                let decoded = data.flatMap { Self.decodeQr(from: $0) }
                DispatchQueue.main.async {
                    guard let self else { return }
                    if let decoded, !decoded.isEmpty {
                        self.finish(status: 1, text: decoded)
                    } else {
                        self.hintLabel.text = "未识别到二维码，请换一张图片"
                    }
                }
            }
        } else if provider.canLoadObject(ofClass: UIImage.self) {
            provider.loadObject(ofClass: UIImage.self) { [weak self] object, _ in
                let decoded = (object as? UIImage).flatMap { $0.pngData() }.flatMap { Self.decodeQr(from: $0) }
                DispatchQueue.main.async {
                    guard let self else { return }
                    if let decoded, !decoded.isEmpty {
                        self.finish(status: 1, text: decoded)
                    } else {
                        self.hintLabel.text = "未识别到二维码，请换一张图片"
                    }
                }
            }
        }
    }

    private static func decodeQr(from data: Data) -> String? {
        guard !data.isEmpty, data.count <= 20 * 1024 * 1024 else { return nil }
        let request = VNDetectBarcodesRequest()
        request.symbologies = [.qr]
        let handler = VNImageRequestHandler(data: data, options: [:])
        if (try? handler.perform([request])) != nil,
           let payload = request.results?
            .compactMap({ $0.payloadStringValue?.trimmingCharacters(in: .whitespacesAndNewlines) })
            .first(where: { !$0.isEmpty })
        {
            return payload
        }
        guard let image = CIImage(data: data),
              let detector = CIDetector(
                  ofType: CIDetectorTypeQRCode,
                  context: nil,
                  options: [CIDetectorAccuracy: CIDetectorAccuracyHigh]
              )
        else {
            return nil
        }
        return detector.features(in: image)
            .compactMap { ($0 as? CIQRCodeFeature)?.messageString?.trimmingCharacters(in: .whitespacesAndNewlines) }
            .first(where: { !$0.isEmpty })
    }

    private func finish(status: Int32, text: String?) {
        guard !completed, !isBeingDismissed else { return }
        dismiss(animated: true) {
            self.deliverResult(status: status, text: text)
        }
    }

    private func deliverResult(status: Int32, text: String?) {
        guard !completed else { return }
        completed = true
        if status == 1, let text, let data = text.data(using: .utf8), !data.isEmpty {
            data.withUnsafeBytes { raw in
                let ptr = raw.bindMemory(to: UInt8.self).baseAddress
                giligili_scan_qr_result(1, ptr, data.count)
            }
        } else {
            giligili_scan_qr_result(status, nil, 0)
        }
    }
}
#endif
