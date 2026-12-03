// Binds one MarkdownTextView to one note in the engine: local edits go to
// `applyLocal`, remote changes come back as NoteChanged batches, and undo only
// undoes this device's own edits (PLAN §12.6).

import AppKit
import BikoCore
import UniformTypeIdentifiers

/// A heading in the open note, for the outline beside it (PLAN §13.2).
public struct Heading: Equatable, Identifiable, Sendable {
    public var title: String
    public var level: Int
    /// Where the heading starts (UTF-16).
    public var location: Int
    public var id: Int { location }
}

@MainActor
public final class EditorController: NSObject, NSTextViewDelegate, @preconcurrency NSTextLayoutManagerDelegate {
    public let host: BikoHost
    public let space: String
    public let note: String
    public let textView: MarkdownTextView
    public private(set) var mode: ViewMode
    public var canWrite: Bool { didSet { textView.isEditable = canWrite } }

    private var undoStack = OwnUndo()
    private var pending: [TextChange] = []
    private var applyingRemote = false
    private var undoing = false
    private var hidden: [NSRange] = []
    private var listener: UUID?
    private var themeObserver: NSObjectProtocol?
    /// The authors last shown, to colour again in a new theme.
    private var lastAuthors: [LineAuthor]?
    private var images: [String: NSImage] = [:]
    private var loading: Set<String> = []
    private var restyleQueued = false
    /// Whether the note has a table, and the width its grids were measured at.
    private var tables: (any: Bool, width: CGFloat?) = (false, nil)
    private var peers: [String: PresenceInfo] = [:]
    private let overlay = PeersOverlay()

    /// The note's headings, whenever they change.
    public var onOutline: (([Heading]) -> Void)?
    /// The heading whose section is at the top of the view.
    public var onCurrentHeading: ((Int?) -> Void)?
    /// The note's text after every change, local or remote (for the outline
    /// and word count, which come from biko-core).
    public var onText: ((String) -> Void)?
    /// Where the top of the view is in the text, as it scrolls.
    public var onTop: ((Int) -> Void)?
    /// Every edit typed here (not remote ones): the margins go quiet.
    public var onLocalEdit: (() -> Void)?
    /// The other pane of split view: what's typed in either is applied to the
    /// other as well, so the two never differ.
    public weak var peer: EditorController?
    /// Whether this controller opens and closes the note in the engine. The
    /// raw pane of split view leaves that to the main one.
    private let ownsNote: Bool
    public private(set) var outline: [Heading] = []

    public var canUndo: Bool { undoStack.canUndo }
    public var canRedo: Bool { undoStack.canRedo }

    public init(host: BikoHost, space: String, note: String, mode: ViewMode, canWrite: Bool, ownsNote: Bool = true) {
        self.host = host
        self.space = space
        self.note = note
        self.mode = mode
        self.canWrite = canWrite
        self.ownsNote = ownsNote
        textView = MarkdownTextView.make()
        super.init()
        textView.controller = self
        textView.delegate = self
        textView.textLayoutManager?.delegate = self
        textView.allowsUndo = false
        textView.isRichText = false
        textView.importsGraphics = false
        textView.isAutomaticQuoteSubstitutionEnabled = false
        textView.isAutomaticDashSubstitutionEnabled = false
        textView.isAutomaticTextReplacementEnabled = false
        textView.isAutomaticSpellingCorrectionEnabled = false
        textView.smartInsertDeleteEnabled = false
        textView.isEditable = canWrite
        textView.drawsBackground = false
        textView.textContainerInset = NSSize(width: 0, height: 16)
        paintChrome()
        overlay.textView = textView
        overlay.mode = mode
        overlay.titleHint = ownsNote
        overlay.frame = textView.bounds
        overlay.autoresizingMask = [.width, .height]
        textView.addSubview(overlay)
        textView.registerForDraggedTypes([.fileURL, .png, .tiff])
        textView.setAccessibilityIdentifier("editor")
        themeObserver = NotificationCenter.default.addObserver(forName: Appearance.didChange, object: nil, queue: .main) { [weak self] note in
            let animated = note.userInfo?["animated"] as? Bool ?? false
            MainActor.assumeIsolated { self?.themeChanged(animated: animated) }
        }
        open()
    }

    /// The caret and the selection, in the theme's accent.
    private func paintChrome() {
        textView.insertionPointColor = Console.accent
        textView.selectedTextAttributes = [.backgroundColor: Console.accent.withAlphaComponent(0.24)]
    }

    /// A new theme: the text is styled again in its colours, crossfading
    /// from the old ones as the rest of the window eases.
    private func themeChanged(animated: Bool) {
        if animated, !Console.reduceMotion, let scroll = textView.enclosingScrollView {
            scroll.wantsLayer = true
            let fade = CATransition()
            fade.type = .fade
            fade.duration = 0.3
            fade.timingFunction = CAMediaTimingFunction(name: .easeInEaseOut)
            scroll.layer?.add(fade, forKey: "theme")
        }
        paintChrome()
        restyle()
        if let authors = lastAuthors { showAuthors(authors) }
        overlay.needsDisplay = true
        textView.needsDisplay = true
    }

    private func open() {
        let text = ownsNote
            ? (try? host.call { try $0.openNote(spaceId: space, note: note) }) ?? ""
            : (try? host.engine.noteText(spaceId: space, note: note)) ?? ""
        applyingRemote = true
        textView.string = text
        applyingRemote = false
        restyle()
        listener = host.listen { [weak self] ev in
            guard let self else { return }
            switch ev {
            case let .noteChanged(space, note, batches) where space == self.space && note == self.note:
                self.applyRemote(batches)
            case let .presence(p) where p.space == self.space && p.note == self.note:
                if p.selection != nil { self.peers[p.account] = p } else { self.peers[p.account] = nil }
                self.drawPeers()
            case .uploadState, .treeChanged:
                self.images = self.images.filter { _ in true }
            default:
                break
            }
        }
    }

    /// Call when the note goes away.
    public func close() {
        if let listener { host.unlisten(listener) }
        listener = nil
        if let themeObserver { NotificationCenter.default.removeObserver(themeObserver) }
        themeObserver = nil
        if ownsNote { try? host.call { try $0.closeNote(spaceId: space, note: note) } }
    }

    public func setMode(_ m: ViewMode) {
        guard m != mode else { return }
        mode = m
        overlay.mode = m
        restyle()
    }

    /// Authors in the raw view: per line, the colour of whoever last wrote it,
    /// or nil to take them away.
    public func showAuthors(_ lines: [LineAuthor]?) {
        lastAuthors = lines
        overlay.authors = (lines ?? []).map { $0.account.map { Console.color(for: $0, me: overlay.me) } }
    }

    /// The signed-in account, so your presence elsewhere wears your colour.
    public func setMe(_ account: String?) {
        overlay.me = account
    }

    // ------------------------------------------------------------ styling

    private func scheduleRestyle() {
        guard !restyleQueued else { return }
        restyleQueued = true
        DispatchQueue.main.async { [weak self] in
            guard let self else { return }
            self.restyleQueued = false
            self.restyle()
        }
    }

    /// The editor took or left the keyboard: markers show only while it has
    /// it (PLAN §12.3).
    public func focusChanged() { scheduleRestyle() }

    /// The text view's frame or insets changed: a table's grid follows the
    /// column's width.
    func widthMayHaveChanged() {
        if tables.any, textView.tableWidth != tables.width { scheduleRestyle() }
    }

    public func restyle() {
        guard let storage = textView.textStorage else { return }
        let text = storage.string as NSString
        // Markers reveal only while the note is being edited: an unfocused page
        // (read from the margins, or under Browse) stays clean.
        let live = textView.window?.firstResponder === textView
        let selection = live ? textView.selectedRanges.map(\.rangeValue) : []
        let spans = Styler.spans(storage.string)
        tables = (spans.contains { $0.kind == "table" }, textView.tableWidth)
        let styled = Styler.style(text: text, spans: spans, selection: selection, mode: mode, tableWidth: tables.width)
        hidden = styled.hidden
        applyingRemote = true
        styled.apply(to: storage)
        applyingRemote = false
        let font = mode == .raw ? Console.mono(Console.rawSize) : Console.sans(Console.body)
        let line = mode == .raw ? Console.rawLine : Console.line
        textView.typingAttributes = [
            .font: font,
            .foregroundColor: Palette.text,
            .paragraphStyle: paragraph(line: line, font: font),
            .baselineOffset: baseline(font, line: line),
        ]
        publishOutline(text: text)
        onText?(storage.string)
        drawPeers()
    }

    private func publishOutline(text: NSString) {
        let marks = Styler.spans(text as String).filter { $0.kind == "heading" }
        let headings: [Heading] = marks.map { s in
            var from = s.from, to = s.to
            for m in s.marks where m.count == 2 {
                if m[0] == from { from = m[1] }
                if m[1] == to { to = m[0] }
            }
            let title = text.substring(with: NSRange(location: from, length: max(0, to - from)))
                .trimmingCharacters(in: .whitespacesAndNewlines)
            return Heading(title: title.isEmpty ? "Untitled" : title, level: s.level ?? 1, location: s.from)
        }
        if headings != outline {
            outline = headings
            onOutline?(headings)
        }
    }

    /// The top of a heading's line, in the text view.
    private func top(of location: Int) -> CGFloat? {
        guard let tlm = textView.textLayoutManager, let tcm = tlm.textContentManager,
              let loc = tcm.location(tcm.documentRange.location, offsetBy: min(location, (textView.string as NSString).length)) else { return nil }
        tlm.ensureLayout(for: NSTextRange(location: loc))
        guard let frag = tlm.textLayoutFragment(for: loc) else { return nil }
        return frag.layoutFragmentFrame.minY + textView.textContainerOrigin.y
    }

    /// Scrolls so the heading sits near the top, and puts the caret after it.
    public func scroll(toHeadingAt location: Int) {
        guard let y = top(of: location), let clip = textView.enclosingScrollView?.contentView else { return }
        let target = NSPoint(x: clip.bounds.minX, y: max(0, y - 72))
        if Console.reduceMotion {
            clip.scroll(to: target)
        } else {
            NSAnimationContext.runAnimationGroup { ctx in
                ctx.duration = 0.35
                ctx.allowsImplicitAnimation = true
                clip.animator().setBoundsOrigin(target)
            }
        }
        textView.enclosingScrollView?.reflectScrolledClipView(clip)
        let end = (textView.string as NSString).lineRange(for: NSRange(location: location, length: 0))
        textView.setSelectedRange(NSRange(location: max(end.location, NSMaxRange(end) - 1), length: 0))
        textView.window?.makeFirstResponder(textView)
    }

    /// The text position at the top of the visible text (UTF-16).
    public func topLocation() -> Int {
        guard let clip = textView.enclosingScrollView?.contentView, let tlm = textView.textLayoutManager,
              let tcm = tlm.textContentManager else { return 0 }
        let y = clip.bounds.minY + 80 - textView.textContainerOrigin.y
        guard let frag = tlm.textLayoutFragment(for: CGPoint(x: 0, y: max(0, y))) else { return 0 }
        return tcm.offset(from: tcm.documentRange.location, to: frag.rangeInElement.location)
    }

    /// Scrolls so `location` is in view (following someone), without moving
    /// the caret or taking the keyboard.
    public func reveal(location: Int) {
        guard let y = top(of: location), let clip = textView.enclosingScrollView?.contentView else { return }
        let visible = clip.bounds
        guard y < visible.minY + 60 || y > visible.maxY - 80 else { return }
        let target = NSPoint(x: visible.minX, y: max(0, y - visible.height / 3))
        if Console.reduceMotion {
            clip.scroll(to: target)
        } else {
            NSAnimationContext.runAnimationGroup { ctx in
                ctx.duration = 0.3
                ctx.allowsImplicitAnimation = true
                clip.animator().setBoundsOrigin(target)
            }
        }
        textView.enclosingScrollView?.reflectScrolledClipView(clip)
    }

    /// Scrolls so the line holding `location` is at the top of the view, as
    /// in the other pane of split view.
    public func alignTop(to location: Int) {
        guard let y = top(of: location), let clip = textView.enclosingScrollView?.contentView else { return }
        let target = NSPoint(x: clip.bounds.minX, y: max(0, y - 80))
        guard abs(target.y - clip.bounds.minY) > 1 else { return }
        clip.scroll(to: target)
        textView.enclosingScrollView?.reflectScrolledClipView(clip)
    }

    /// Scroll position as a fraction of what can scroll (Focus's progress line).
    public func scrollFraction() -> CGFloat {
        guard let scroll = textView.enclosingScrollView else { return 0 }
        let max = textView.frame.height - scroll.contentView.bounds.height
        return max > 0 ? min(1, scroll.contentView.bounds.minY / max) : 1
    }

    /// Reports which heading's section is at the top of the visible text.
    public func updateCurrentHeading() {
        onTop?(topLocation())
        guard let clip = textView.enclosingScrollView?.contentView else { return }
        let line = clip.bounds.minY + 120
        var current: Int?
        for h in outline {
            guard let y = top(of: h.location) else { continue }
            if y <= line { current = h.location } else { break }
        }
        onCurrentHeading?(current ?? outline.first?.location)
    }

    /// The note's lines settle in: a soft wipe down the page and a slight
    /// rise (PLAN §13.5). Nothing moves under Reduce Motion.
    public func settle() {
        guard !Console.reduceMotion, let scroll = textView.enclosingScrollView else { return }
        scroll.wantsLayer = true
        guard let layer = scroll.layer else { return }
        let h = max(scroll.bounds.height, 1)
        let mask = CAGradientLayer()
        mask.frame = scroll.bounds
        mask.colors = [NSColor.black.cgColor, NSColor.black.cgColor, NSColor.clear.cgColor, NSColor.clear.cgColor]
        // Flipped or not, the wipe runs down the page.
        let top: CGFloat = scroll.isFlipped ? 0 : 1
        mask.startPoint = CGPoint(x: 0.5, y: top)
        mask.endPoint = CGPoint(x: 0.5, y: 1 - top)
        let band = 220 / h
        mask.locations = [0, 1, 1 + band, 2].map { NSNumber(value: Double($0)) }
        layer.mask = mask
        let wipe = CABasicAnimation(keyPath: "locations")
        wipe.fromValue = [-band, 0, 0, 1].map { NSNumber(value: Double($0)) }
        wipe.toValue = [0, 1, 1 + band, 2].map { NSNumber(value: Double($0)) }
        // Even through the page, so lines arrive one after another.
        wipe.duration = 0.6
        wipe.timingFunction = CAMediaTimingFunction(controlPoints: 0.3, 0.2, 0.3, 1)
        CATransaction.begin()
        CATransaction.setCompletionBlock { [weak layer] in layer?.mask = nil }
        mask.add(wipe, forKey: "settle")
        let rise = CABasicAnimation(keyPath: "transform.translation.y")
        rise.fromValue = scroll.isFlipped ? 6 : -6
        rise.toValue = 0
        rise.duration = 0.5
        rise.timingFunction = CAMediaTimingFunction(controlPoints: 0.2, 0.7, 0.2, 1)
        layer.add(rise, forKey: "rise")
        CATransaction.commit()
    }

    public func textLayoutManager(_ m: NSTextLayoutManager, textLayoutFragmentFor location: NSTextLocation, in element: NSTextElement) -> NSTextLayoutFragment {
        if let p = element as? NSTextParagraph, p.attributedString.length > 0,
           let info = p.attributedString.attribute(.bikoBlock, at: 0, effectiveRange: nil) as? BlockInfo {
            let url = info.image?.url
            return BlockFragment(textElement: element, range: element.elementRange, info: info) { [weak self] in
                guard let self, let url else { return nil }
                return self.image(for: url)
            }
        }
        return NSTextLayoutFragment(textElement: element, range: element.elementRange)
    }

    private func image(for url: String) -> NSImage? {
        if let i = images[url] { return i }
        guard url.hasPrefix("attachment:"), !loading.contains(url) else { return nil }
        loading.insert(url)
        let id = String(url.dropFirst("attachment:".count))
        Task { @MainActor [weak self] in
            guard let self else { return }
            if let data = await self.host.attachment(self.space, id), let img = NSImage(data: data) {
                self.images[url] = img
                self.loading.remove(url)
                if let tlm = self.textView.textLayoutManager {
                    tlm.invalidateLayout(for: tlm.documentRange)
                }
                self.textView.needsDisplay = true
            }
        }
        return nil
    }

    private func drawPeers() {
        guard let tlm = textView.textLayoutManager, let tcm = tlm.textContentManager else { return }
        tlm.removeRenderingAttribute(.backgroundColor, for: tlm.documentRange)
        overlay.peers = Array(peers.values)
        overlay.frame = textView.bounds
        for p in peers.values {
            guard let sel = p.selection, sel.count == 2 else { continue }
            let a = min(sel[0], sel[1]), b = max(sel[0], sel[1])
            let len = (textView.string as NSString).length
            guard a <= len else { continue }
            let to = max(min(b, len), min(a + 1, len))
            guard let start = tcm.location(tcm.documentRange.location, offsetBy: a),
                  let end = tcm.location(tcm.documentRange.location, offsetBy: to),
                  let range = NSTextRange(location: start, end: end) else { continue }
            guard b > a else { continue }
            tlm.addRenderingAttribute(.backgroundColor, value: Console.color(for: p.account, me: overlay.me).withAlphaComponent(0.2), for: range)
        }
    }

    // ------------------------------------------------------------ local edits

    public func textView(_ tv: NSTextView, shouldChangeTextInRanges ranges: [NSValue], replacementStrings strings: [String]?) -> Bool {
        // The hidden ranges are the old text's until the restyle that follows:
        // a caret set in the meantime (an edit's own, as Tab's) mustn't be
        // stepped over characters that have moved.
        hidden = []
        if applyingRemote { return true }
        guard canWrite else { return false }
        let text = tv.string as NSString
        for (i, v) in ranges.enumerated() {
            let r = v.rangeValue
            let insert = strings?[i] ?? ""
            let c = TextChange(from: r.location, to: r.location + r.length, insert: insert)
            pending.append(c)
            if !undoing { undoStack.record(c, in: text) }
        }
        return true
    }

    public func textDidChange(_ notification: Notification) {
        if applyingRemote { return }
        let changes = pending
        pending = []
        guard !changes.isEmpty, let json = try? String(data: JSONEncoder().encode(changes), encoding: .utf8) else { return }
        do {
            try host.call { try $0.applyLocal(spaceId: space, note: note, changes: json) }
        } catch {
            host.toast = error.localizedDescription
        }
        peer?.applyMirrored(changes)
        onLocalEdit?()
        scheduleRestyle()
    }

    public func textViewDidChangeSelection(_ notification: Notification) {
        if applyingRemote { return }
        undoStack.breakGroup()
        let sel = textView.selectedRange()
        if ownsNote || textView.window?.firstResponder === textView {
            try? host.call { try $0.setPresence(spaceId: space, note: note, anchor: UInt32(sel.location), head: UInt32(sel.location + sel.length)) }
        }
        scheduleRestyle()
    }

    /// Hidden markers are atomic: the caret steps over them.
    public func textView(_ tv: NSTextView, willChangeSelectionFromCharacterRanges old: [NSValue], toCharacterRanges new: [NSValue]) -> [NSValue] {
        guard mode == .rendered, !hidden.isEmpty else { return new }
        let oldPos = old.first?.rangeValue.location ?? 0
        return new.map { v in
            var r = v.rangeValue
            guard r.length == 0 else { return v }
            for h in hidden where r.location > h.location && r.location < NSMaxRange(h) {
                r.location = r.location >= oldPos ? NSMaxRange(h) : h.location
            }
            return NSValue(range: r)
        }
    }

    /// What the other pane of split view typed: applied here as a remote edit
    /// is, so it isn't sent again.
    func applyMirrored(_ changes: [TextChange]) {
        applyRemote([changes])
    }

    /// Applies changes given in the coordinates of the text before them all
    /// (ascending, as biko-core returns them), as local edits.
    func applyEdit(_ changes: [TextChange], select: NSRange?) {
        guard canWrite, let storage = textView.textStorage else { return }
        for c in changes.sorted(by: { $0.from > $1.from }) {
            let r = NSRange(location: c.from, length: c.to - c.from)
            guard NSMaxRange(r) <= storage.length, textView.shouldChangeText(in: r, replacementString: c.insert) else { continue }
            storage.replaceCharacters(in: r, with: c.insert)
            textView.didChangeText()
        }
        if let select { textView.setSelectedRange(select) }
    }

    // ------------------------------------------------------------ commands

    private var selectionUTF16: (Int, Int) {
        let r = textView.selectedRange()
        return (r.location, r.location + r.length)
    }

    private func run(_ json: String?) -> Bool {
        guard let json, let edit = decodeJSON(Edit.self, json) else { return false }
        let a = min(edit.anchor, edit.head), b = max(edit.anchor, edit.head)
        applyEdit(edit.changes, select: NSRange(location: a, length: b - a))
        return true
    }

    func markdownEnter() -> Bool {
        let (a, b) = selectionUTF16
        return run(mdEnter(text: textView.string, from: UInt32(a), to: UInt32(b)))
    }

    func markdownIndent(outdent: Bool) -> Bool {
        let (a, b) = selectionUTF16
        return run(mdIndent(text: textView.string, from: UInt32(a), to: UInt32(b), outdent: outdent))
    }

    func wrap(_ marker: String) {
        let (a, b) = selectionUTF16
        _ = run(mdToggleWrap(text: textView.string, from: UInt32(a), to: UInt32(b), marker: marker))
    }

    func link() {
        let (a, b) = selectionUTF16
        _ = run(mdWrapLink(text: textView.string, from: UInt32(a), to: UInt32(b)))
    }

    func toggleTask(at pos: Int) {
        guard canWrite, let json = mdToggleTask(text: textView.string, pos: UInt32(pos)),
              let c = decodeJSON(TextChange.self, json) else { return }
        let sel = textView.selectedRange()
        applyEdit([c], select: sel)
    }

    func undo() {
        guard let steps = undoStack.undo() else { return }
        applySteps(steps)
    }

    func redo() {
        guard let steps = undoStack.redo() else { return }
        applySteps(steps)
    }

    /// Undo steps apply one after another, each in the text as it then is.
    private func applySteps(_ steps: [TextChange]) {
        undoing = true
        var caret = textView.selectedRange().location
        for s in steps {
            applyEdit([s], select: nil)
            caret = s.from + (s.insert as NSString).length
        }
        undoing = false
        textView.setSelectedRange(NSRange(location: caret, length: 0))
    }

    func openLink(_ url: String) {
        if url.hasPrefix("attachment:") {
            let id = String(url.dropFirst("attachment:".count))
            Task { @MainActor in
                guard let data = await host.attachment(space, id) else { return }
                let name = host.attachmentInfo(space, id)?.name ?? "attachment"
                let dir = FileManager.default.temporaryDirectory.appendingPathComponent("Biko", isDirectory: true)
                try? FileManager.default.createDirectory(at: dir, withIntermediateDirectories: true)
                let file = dir.appendingPathComponent(name)
                try? data.write(to: file)
                NSWorkspace.shared.open(file)
            }
        } else if let u = URL(string: url) {
            NSWorkspace.shared.open(u)
        }
    }

    /// Files and images on a pasteboard become attachments; returns whether any did.
    func pasteAttachments(from pb: NSPasteboard, at pos: Int) -> Bool {
        guard canWrite else { return false }
        var files: [(name: String, mime: String, data: Data)] = []
        if let urls = pb.readObjects(forClasses: [NSURL.self], options: [.urlReadingFileURLsOnly: true]) as? [URL], !urls.isEmpty {
            for u in urls {
                guard let data = try? Data(contentsOf: u) else { continue }
                let mime = UTType(filenameExtension: u.pathExtension)?.preferredMIMEType ?? "application/octet-stream"
                files.append((u.lastPathComponent, mime, data))
            }
        } else if let png = pb.data(forType: .png) {
            files.append(("Pasted image.png", "image/png", png))
        } else if let tiff = pb.data(forType: .tiff), let rep = NSBitmapImageRep(data: tiff), let png = rep.representation(using: .png, properties: [:]) {
            files.append(("Pasted image.png", "image/png", png))
        }
        guard !files.isEmpty else { return false }
        var inserts: [String] = []
        for f in files {
            do {
                let id = try host.call { try $0.addAttachment(spaceId: space, name: f.name, mime: f.mime, bytes: f.data, width: nil, height: nil) }
                let label = f.name.replacingOccurrences(of: "[", with: "").replacingOccurrences(of: "]", with: "")
                inserts.append(f.mime.hasPrefix("image/") ? "![\(label)](attachment:\(id))" : "[\(label)](attachment:\(id))")
            } catch {
                host.toast = error.localizedDescription
            }
        }
        guard !inserts.isEmpty else { return true }
        let text = inserts.joined(separator: "\n")
        applyEdit([TextChange(from: pos, to: pos, insert: text)], select: NSRange(location: pos + (text as NSString).length, length: 0))
        return true
    }

    // ------------------------------------------------------------ remote edits

    private func applyRemote(_ batches: [[TextChange]]) {
        guard let storage = textView.textStorage else { return }
        hidden = []
        applyingRemote = true
        for batch in batches {
            undoStack.mapRemote(batch)
            for c in batch.sorted(by: { $0.from > $1.from }) {
                let len = storage.length
                let r = NSRange(location: min(c.from, len), length: max(0, min(c.to, len) - min(c.from, len)))
                storage.replaceCharacters(in: r, with: c.insert)
            }
        }
        applyingRemote = false
        // Never drift from the engine.
        if let text = try? host.engine.noteText(spaceId: space, note: note), text != storage.string {
            applyingRemote = true
            let sel = textView.selectedRange()
            storage.replaceCharacters(in: NSRange(location: 0, length: storage.length), with: text)
            textView.setSelectedRange(NSRange(location: min(sel.location, (text as NSString).length), length: 0))
            applyingRemote = false
        }
        restyle()
    }
}
