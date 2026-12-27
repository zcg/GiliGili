import UIKit
import UniformTypeIdentifiers

@objc(GiliGiliShareViewController)
final class GiliGiliShareViewController: UIViewController {
    private var handled = false

    override func viewDidLoad() {
        super.viewDidLoad()
        view.backgroundColor = .clear
    }

    override func viewDidAppear(_ animated: Bool) {
        super.viewDidAppear(animated)
        guard !handled else { return }
        handled = true
        Task { @MainActor in
            await processShare()
        }
    }

    private func processShare() async {
        guard let items = extensionContext?.inputItems as? [NSExtensionItem] else {
            finish()
            return
        }
        let providers = items.compactMap(\.attachments).flatMap { $0 }
        if let url = await extractURL(from: providers), let target = makeHandoffURL(host: "open", name: "url", value: url.absoluteString) {
            openHostURL(target)
            return
        }
        if let text = await extractText(from: providers), let target = makeHandoffURL(host: "share", name: "text", value: text) {
            openHostURL(target)
            return
        }
        finish()
    }

    private func extractURL(from providers: [NSItemProvider]) async -> URL? {
        let typeId = UTType.url.identifier
        for provider in providers where provider.hasItemConformingToTypeIdentifier(typeId) {
            if let item = await loadItem(from: provider, typeIdentifier: typeId) {
                if let url = item as? URL, isWebURL(url) { return url }
                if let text = item as? String, let url = URL(string: text.trimmingCharacters(in: .whitespacesAndNewlines)), isWebURL(url) {
                    return url
                }
            }
        }
        return nil
    }

    private func extractText(from providers: [NSItemProvider]) async -> String? {
        let typeId = UTType.plainText.identifier
        for provider in providers where provider.hasItemConformingToTypeIdentifier(typeId) {
            if let item = await loadItem(from: provider, typeIdentifier: typeId) {
                let raw: String?
                if let text = item as? String {
                    raw = text
                } else if let data = item as? Data {
                    raw = String(data: data, encoding: .utf8)
                } else {
                    raw = nil
                }
                if let trimmed = raw?.trimmingCharacters(in: .whitespacesAndNewlines), !trimmed.isEmpty {
                    return String(trimmed.prefix(4096))
                }
            }
        }
        return nil
    }

    private func loadItem(from provider: NSItemProvider, typeIdentifier: String) async -> NSSecureCoding? {
        await withCheckedContinuation { continuation in
            provider.loadItem(forTypeIdentifier: typeIdentifier, options: nil) { item, _ in
                continuation.resume(returning: item)
            }
        }
    }

    private func isWebURL(_ url: URL) -> Bool {
        guard let scheme = url.scheme?.lowercased(), scheme == "https" || scheme == "http" else { return false }
        return url.host != nil
    }

    private func makeHandoffURL(host: String, name: String, value: String) -> URL? {
        var components = URLComponents()
        components.scheme = "giligili"
        components.host = host
        components.queryItems = [URLQueryItem(name: name, value: value)]
        return components.url
    }

    private func openHostURL(_ url: URL) {
        var responder: UIResponder? = self
        let selector = NSSelectorFromString("openURL:options:completionHandler:")
        while let current = responder {
            if current.responds(to: selector) {
                typealias OpenIMP = @convention(c) (AnyObject, Selector, NSURL, NSDictionary, ((Bool) -> Void)?) -> Void
                let method = current.method(for: selector)
                let call = unsafeBitCast(method, to: OpenIMP.self)
                call(current, selector, url as NSURL, NSDictionary()) { [weak self] _ in
                    DispatchQueue.main.async {
                        self?.finish()
                    }
                }
                return
            }
            responder = current.next
        }
        extensionContext?.open(url) { [weak self] _ in
            DispatchQueue.main.async {
                self?.finish()
            }
        }
    }

    private func finish() {
        extensionContext?.completeRequest(returningItems: nil)
    }
}
