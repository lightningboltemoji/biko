// The share extension: saves shared text or a link into bikō as a new note.
// It's sandboxed and holds no keys, so it hands the content to the app with
// a biko://new URL; the app seals and syncs it.

import AppKit
import os

private let log = Logger(subsystem: "zip.tanner.biko", category: "share")

final class ShareViewController: NSViewController {
    override func loadView() {
        let label = NSTextField(labelWithString: "Saving to bikō…")
        label.alignment = .center
        let v = NSView(frame: NSRect(x: 0, y: 0, width: 260, height: 70))
        label.frame = v.bounds.insetBy(dx: 10, dy: 24)
        v.addSubview(label)
        view = v
    }

    override func viewDidAppear() {
        super.viewDidAppear()
        log.info("share: appeared")
        Task { await collect() }
    }

    private func collect() async {
        var parts: [String] = []
        let items = extensionContext?.inputItems as? [NSExtensionItem] ?? []
        log.info("share: \(items.count) items, \(items.map { $0.attachments?.count ?? 0 }) attachments")
        for item in items {
            if let title = item.attributedTitle?.string, !title.isEmpty { parts.append("# \(title)") }
            if let text = item.attributedContentText?.string, !text.isEmpty { parts.append(text) }
            for p in item.attachments ?? [] {
                log.info("share: types \(p.registeredTypeIdentifiers)")
                if p.hasItemConformingToTypeIdentifier("public.url") {
                    // A URL arrives as a URL or as its data representation.
                    let value = try? await p.loadItem(forTypeIdentifier: "public.url")
                    if let url = (value as? URL) ?? (value as? Data).flatMap({ URL(dataRepresentation: $0, relativeTo: nil) }) {
                        parts.append("<\(url.absoluteString)>")
                    }
                } else if p.hasItemConformingToTypeIdentifier("public.plain-text") {
                    let value = try? await p.loadItem(forTypeIdentifier: "public.plain-text")
                    if let text = (value as? String) ?? (value as? Data).flatMap({ String(data: $0, encoding: .utf8) }) {
                        parts.append(text)
                    }
                }
            }
        }
        let body = parts.joined(separator: "\n\n")
        var comps = URLComponents()
        comps.scheme = "biko"
        comps.host = "new"
        comps.queryItems = [URLQueryItem(name: "text", value: body)]
        if !body.isEmpty, let url = comps.url {
            let opened = NSWorkspace.shared.open(url)
            log.info("share: \(body.count) characters, opened \(opened)")
        }
        extensionContext?.completeRequest(returningItems: nil)
    }
}
