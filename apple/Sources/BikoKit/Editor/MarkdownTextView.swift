// The Mac editor's text view (TextKit 2) and the layout fragment that draws
// what the rendered view shows in place of markdown: bullets, checkboxes,
// a quote's hanging mark, a code block's language in the margin, rules,
// images and tables (PLAN §12.6, §13.1). Collaborators' carets are drawn over
// the text with their names in a flag, and in the raw view line numbers and
// authors' strips sit in the gutter.

import AppKit
import BikoCore
import UniformTypeIdentifiers

/// Draws a paragraph's adornments around its text.
final class BlockFragment: NSTextLayoutFragment {
    let info: BlockInfo
    let image: () -> NSImage?

    init(textElement: NSTextElement, range: NSTextRange?, info: BlockInfo, image: @escaping () -> NSImage?) {
        self.info = info
        self.image = image
        super.init(textElement: textElement, range: range)
    }

    required init?(coder: NSCoder) { fatalError("unused") }

    static let imageHeight: CGFloat = 210

    /// Clicks in here (from the fragment origin) hit the checkbox: the
    /// marker's column, a little either side.
    var checkboxHits: ClosedRange<CGFloat> { (markX - 4)...(textX - 2) }

    private var firstLine: CGRect {
        textLineFragments.first?.typographicBounds ?? CGRect(x: 0, y: 0, width: 10, height: 20)
    }

    /// The x of a character in the first line, from the fragment origin.
    private func x(at index: Int) -> CGFloat {
        guard let line = textLineFragments.first else { return info.indent }
        let len = line.characterRange.length
        let loc = line.locationForCharacter(at: line.characterRange.location + min(index, max(0, len)))
        return line.typographicBounds.minX + loc.x
    }

    /// The x of the paragraph's first visible character.
    private var textX: CGFloat { x(at: info.textStart) }

    /// Where a list item's marker column starts: a column's width before the text.
    private var markX: CGFloat { textX - Console.listMark }

    /// The text column, from the fragment origin: a fragment's frame is only
    /// as wide as its text and starts at its indent.
    private var column: (x: CGFloat, width: CGFloat, padding: CGFloat) {
        let container = textLayoutManager?.textContainer
        let width = container?.size.width ?? Console.column + 2 * Console.hang
        let w = width.isFinite ? width : Console.column + 2 * Console.hang
        // The container reaches `Console.hang` past the column on both sides.
        return (-layoutFragmentFrame.minX + Console.hang, max(0, w - 2 * Console.hang), container?.lineFragmentPadding ?? 5)
    }

    /// How far into the left margin a fragment may draw (a quote's mark, a
    /// code block's language).
    static let marginReach: CGFloat = 140

    override var renderingSurfaceBounds: CGRect {
        var r = super.renderingSurfaceBounds
        let c = column
        r = r.union(CGRect(x: c.x, y: 0, width: c.width, height: layoutFragmentFrame.height))
        if info.quoteFirst || info.lang != nil {
            r = r.union(CGRect(x: c.x - Self.marginReach, y: -16, width: Self.marginReach, height: layoutFragmentFrame.height + 16))
        }
        if info.image != nil {
            r = r.union(CGRect(x: c.x, y: 0, width: c.width, height: firstLine.maxY + Self.imageHeight + 6))
        }
        return r
    }

    /// The first line's baseline, from the fragment origin: its glyphs sit in
    /// the middle of a fixed line (see `paragraph(line:font:)`).
    private var baseline: CGFloat {
        if info.code != nil { return firstLine.minY + centredBaseline(Console.mono(Console.codeSize), line: Console.codeLine) }
        return firstLine.minY + centredBaseline(Console.sans(Console.body), line: Console.line)
    }

    override func draw(at point: CGPoint, in ctx: CGContext) {
        let line = firstLine
        let c = column
        let base = point.y + baseline
        // The middle of the text's x-height, where bullets and boxes centre.
        let mid = base - Console.sans(Console.body).xHeight / 2
        if let code = info.code {
            // Code sits on a panel, rounded at the block's ends.
            NSGraphicsContext.saveGraphicsState()
            Console.pop.setFill()
            let rect = CGRect(x: point.x + c.x, y: point.y, width: c.width, height: layoutFragmentFrame.height)
            let path = NSBezierPath(roundedRect: rect, xRadius: code.first || code.last ? 6 : 0, yRadius: code.first || code.last ? 6 : 0)
            path.fill()
            if !code.first { NSBezierPath(rect: CGRect(x: rect.minX, y: rect.minY, width: rect.width, height: min(8, rect.height))).fill() }
            if !code.last { NSBezierPath(rect: CGRect(x: rect.minX, y: rect.maxY - min(8, rect.height), width: rect.width, height: min(8, rect.height))).fill() }
            NSGraphicsContext.restoreGraphicsState()
        }
        super.draw(at: point, in: ctx)
        if info.quote {
            // A 2-point rule down the quote's left edge.
            NSGraphicsContext.saveGraphicsState()
            Console.control.setFill()
            NSBezierPath(rect: CGRect(x: point.x + c.x + c.padding, y: point.y, width: 2, height: layoutFragmentFrame.height)).fill()
            NSGraphicsContext.restoreGraphicsState()
        }
        if let lang = info.lang {
            // The language in small mono capitals, at the panel's right.
            let font = Console.mono(10.5)
            let label = NSAttributedString(string: lang.uppercased(), attributes: [
                .font: font, .kern: 0.6, .foregroundColor: Console.muted,
            ])
            let size = label.size()
            label.draw(at: CGPoint(x: point.x + c.x + c.width - 14 - size.width, y: base - font.ascender - 0.5))
        }
        if info.bullet {
            NSGraphicsContext.saveGraphicsState()
            Console.faint.setFill()
            NSBezierPath(ovalIn: CGRect(x: point.x + markX + 5, y: mid - 2.5, width: 5, height: 5)).fill()
            NSGraphicsContext.restoreGraphicsState()
        }
        if let checked = info.task {
            let box = CGRect(x: point.x + markX, y: mid - 7.5, width: 15, height: 15)
            NSGraphicsContext.saveGraphicsState()
            if checked {
                Console.accent.setFill()
                NSBezierPath(roundedRect: box, xRadius: 3, yRadius: 3).fill()
                let tick = NSBezierPath()
                tick.move(to: CGPoint(x: box.minX + 3.4, y: box.midY + 0.2))
                tick.line(to: CGPoint(x: box.minX + 6, y: box.midY + 2.8))
                tick.line(to: CGPoint(x: box.maxX - 3.2, y: box.midY - 3))
                tick.lineWidth = 1.6
                tick.lineCapStyle = .round
                tick.lineJoinStyle = .round
                Console.page.setStroke()
                tick.stroke()
            } else {
                let path = NSBezierPath(roundedRect: box.insetBy(dx: 0.75, dy: 0.75), xRadius: 3, yRadius: 3)
                Console.separator.setStroke()
                path.lineWidth = 1.5
                path.stroke()
            }
            NSGraphicsContext.restoreGraphicsState()
        }
        if info.rule {
            NSGraphicsContext.saveGraphicsState()
            Palette.rule.setFill()
            NSBezierPath(rect: CGRect(x: point.x + c.x + c.padding, y: point.y + line.midY, width: c.width - 2 * c.padding, height: 1)).fill()
            NSGraphicsContext.restoreGraphicsState()
        }
        if let table = info.table {
            table.draw(at: CGPoint(x: point.x + c.x + c.padding, y: point.y + line.minY), width: c.width - 2 * c.padding)
        }
        if let img = info.image {
            let area = CGRect(x: point.x + c.x + c.padding, y: point.y + line.maxY + 4, width: c.width - 2 * c.padding, height: Self.imageHeight)
            if let image = image() {
                let scale = min(area.width / max(image.size.width, 1), area.height / max(image.size.height, 1), 1)
                let size = CGSize(width: image.size.width * scale, height: image.size.height * scale)
                let rect = CGRect(x: area.minX, y: area.minY, width: size.width, height: size.height)
                image.draw(in: rect, from: .zero, operation: .sourceOver, fraction: 1, respectFlipped: true, hints: nil)
            } else {
                NSGraphicsContext.saveGraphicsState()
                Console.raise.setFill()
                NSBezierPath(roundedRect: CGRect(x: area.minX, y: area.minY, width: 160, height: 60), xRadius: 6, yRadius: 6).fill()
                let label = NSAttributedString(string: img.alt.isEmpty ? "Image" : img.alt, attributes: [.font: Console.mono(12), .foregroundColor: Console.muted])
                label.draw(at: CGPoint(x: area.minX + 10, y: area.minY + 22))
                NSGraphicsContext.restoreGraphicsState()
            }
        }
    }
}

/// Collaborators' cursors, each with its name on a flag above it, and in the
/// raw view the line numbers and, with authors on, a strip in the colour of
/// whoever last wrote each line. It sits over the text and takes no clicks.
/// Redrawn on every restyle, so it also says what an empty title line is for.
final class PeersOverlay: NSView {
    weak var textView: MarkdownTextView?
    var peers: [PresenceInfo] = [] { didSet { needsDisplay = true } }
    /// "Untitled" on an empty title line, as on the web; off for split view's
    /// raw pane, which mirrors the note.
    var titleHint = true { didSet { needsDisplay = true } }
    /// The editor's view: the raw one numbers its lines, and the title hint is in its type.
    var mode = ViewMode.rendered { didSet { needsDisplay = true } }
    /// Per line, the colour of whoever last wrote it (authors on).
    var authors: [NSColor?] = [] { didSet { needsDisplay = true } }
    /// Your own colour, for presence that's yours on another device.
    var me: String?
    /// A caret of your own, in the accent and with no name, for a view that
    /// takes no keyboard (a template's preview: where typing will start).
    var caret: Int? { didSet { needsDisplay = true } }

    override var isFlipped: Bool { true }
    override func hitTest(_ point: NSPoint) -> NSView? { nil }

    /// A caret's rect at a location (UTF-16), in the text container.
    private func caretRect(at offset: Int, _ tlm: NSTextLayoutManager, _ tcm: NSTextContentManager) -> CGRect? {
        guard let loc = tcm.location(tcm.documentRange.location, offsetBy: offset),
              let range = NSTextRange(location: loc, end: loc) else { return nil }
        tlm.ensureLayout(for: range)
        var caret: CGRect?
        tlm.enumerateTextSegments(in: range, type: .standard, options: [.rangeNotRequired]) { _, rect, _, _ in
            caret = rect
            return false
        }
        return caret
    }

    /// A caret's bar: a little shorter than its line.
    private func caretBar(_ rect: CGRect, _ origin: CGPoint) -> CGRect {
        CGRect(x: origin.x + rect.minX - 1, y: origin.y + rect.minY + 3, width: 2, height: max(rect.height - 6, 14))
    }

    private func drawGutter(_ tv: MarkdownTextView, _ tlm: NSTextLayoutManager, _ dirty: NSRect) {
        let origin = tv.textContainerOrigin
        let text = tv.string as NSString
        let font = Console.mono(11.5)
        let viewport = tlm.textViewportLayoutController.viewportRange ?? tlm.documentRange
        guard let tcm = tlm.textContentManager else { return }
        var line = 1
        var counted = 0
        tlm.enumerateTextLayoutFragments(from: viewport.location, options: [.ensuresLayout]) { frag in
            let frame = frag.layoutFragmentFrame
            if origin.y + frame.minY > dirty.maxY { return false }
            let start = tcm.offset(from: tcm.documentRange.location, to: frag.rangeInElement.location)
            // Lines before this one: count newlines since the last count.
            if start > counted {
                let r = NSRange(location: counted, length: min(start, text.length) - counted)
                line += text.substring(with: r).reduce(0) { $0 + ($1 == "\n" ? 1 : 0) }
                counted = start
            }
            let first = frag.textLineFragments.first?.typographicBounds ?? .zero
            let y = origin.y + frame.minY + first.minY
            let label = NSAttributedString(string: "\(line)", attributes: [.font: font, .foregroundColor: Console.faint])
            let size = label.size()
            label.draw(at: CGPoint(x: origin.x + Console.hang - 14 - size.width, y: y + (Console.rawLine - size.height) / 2))
            if line - 1 < authors.count, let color = authors[line - 1] {
                color.setFill()
                NSBezierPath(rect: CGRect(x: origin.x + 2, y: y, width: 2, height: frame.height - first.minY)).fill()
            }
            return true
        }
    }

    /// An empty title line ("# ", as New note makes it): "Untitled", faint,
    /// where the title's first letter will go, in the title's own type.
    private func drawTitleHint(_ tv: MarkdownTextView, _ tlm: NSTextLayoutManager, _ tcm: NSTextContentManager) {
        guard titleHint, let storage = tv.textStorage else { return }
        let text = storage.string as NSString
        var end = NSMaxRange(text.lineRange(for: NSRange(location: 0, length: 0)))
        if end > 0, text.character(at: end - 1) == 10 { end -= 1 }
        guard end >= 2, text.substring(to: end).range(of: #"^#[ \t]+$"#, options: .regularExpression) != nil,
              let rect = caretRect(at: end, tlm, tcm) else { return }
        // The title's own type: the line's characters are all markers, maybe hidden.
        let (font, kern, line) = Styler.headingType(1, mode)
        let hint = NSAttributedString(string: "Untitled", attributes: [
            .font: font, .kern: kern, .foregroundColor: Console.faint,
        ])
        let origin = tv.textContainerOrigin
        hint.draw(at: CGPoint(x: origin.x + rect.minX, y: origin.y + rect.minY + centredBaseline(font, line: line) - font.ascender))
    }

    override func draw(_ dirtyRect: NSRect) {
        guard let tv = textView, let tlm = tv.textLayoutManager, let tcm = tlm.textContentManager else { return }
        if mode == .raw { drawGutter(tv, tlm, dirtyRect) }
        drawTitleHint(tv, tlm, tcm)
        let origin = tv.textContainerOrigin
        let len = (tv.string as NSString).length
        if let caret, let rect = caretRect(at: min(caret, len), tlm, tcm) {
            Console.accent.setFill()
            NSBezierPath(rect: caretBar(rect, origin)).fill()
        }
        for p in peers {
            guard let sel = p.selection, sel.count == 2,
                  let rect = caretRect(at: min(sel[1], len), tlm, tcm) else { continue }
            let color = Console.color(for: p.account, me: me)
            color.setFill()
            let bar = caretBar(rect, origin)
            NSBezierPath(rect: bar).fill()
            let name = NSAttributedString(string: p.name, attributes: [.font: Console.mono(10, weight: 500), .foregroundColor: Console.page])
            let size = name.size()
            let flag = CGRect(x: bar.minX, y: bar.minY - 15, width: size.width + 10, height: 15)
            let path = NSBezierPath(roundedRect: flag, xRadius: 3, yRadius: 3)
            path.fill()
            NSBezierPath(rect: CGRect(x: flag.minX, y: flag.maxY - 3, width: 3, height: 3)).fill()
            name.draw(at: CGPoint(x: flag.minX + 5, y: flag.minY + (15 - size.height) / 2))
        }
    }
}

/// Keeps a selection's highlight in the text column. The container reaches
/// `Console.hang` past the column on both sides, for markers that hang and
/// the raw view's line numbers, and TextKit fills a selected line out to the
/// container's edges: over the numbers. Only a heading's revealed #s, which
/// hang left of the column, are highlighted out there.
final class ColumnLayoutManager: NSTextLayoutManager {
    override func enumerateTextSegments(in textRange: NSTextRange, type: NSTextLayoutManager.SegmentType, options: NSTextLayoutManager.SegmentOptions = [], using block: (NSTextRange?, CGRect, CGFloat, NSTextContainer) -> Bool) {
        guard type == .selection else {
            super.enumerateTextSegments(in: textRange, type: type, options: options, using: block)
            return
        }
        super.enumerateTextSegments(in: textRange, type: type, options: options) { range, rect, baseline, container in
            let lo = min(Console.hang, textStart(atY: rect.midY) ?? Console.hang)
            let hi = container.size.width - Console.hang
            let x0 = max(rect.minX, lo), x1 = min(rect.maxX, hi)
            // Wholly outside the column: nothing to draw. A zero-width
            // segment is a position, not a highlight, and stays as it is.
            guard x1 > x0 else { return rect.width > 0 ? true : block(range, rect, baseline, container) }
            return block(range, CGRect(x: x0, y: rect.minY, width: x1 - x0, height: rect.height), baseline, container)
        }
    }

    /// Where the line at `y` starts its text, in the container.
    private func textStart(atY y: CGFloat) -> CGFloat? {
        guard let frag = textLayoutFragment(for: CGPoint(x: 0, y: y)) else { return nil }
        let origin = frag.layoutFragmentFrame.origin
        for line in frag.textLineFragments {
            let b = line.typographicBounds.offsetBy(dx: origin.x, dy: origin.y)
            if y >= b.minY, y < b.maxY {
                return b.minX + line.locationForCharacter(at: line.characterRange.location).x
            }
        }
        return nil
    }
}

/// The editor's text view. Keys and edits go through `EditorController`.
public final class MarkdownTextView: NSTextView {
    weak var controller: EditorController?
    /// A note just opened takes the keyboard once it is in a window.
    public var focusWhenShown = true
    /// The content storage, which nothing else keeps: its layout manager holds
    /// it weakly.
    private var content: NSTextContentStorage?

    /// A text view on TextKit 2, laid out by `ColumnLayoutManager`.
    public static func make() -> MarkdownTextView {
        let layout = ColumnLayoutManager()
        let content = NSTextContentStorage()
        content.addTextLayoutManager(layout)
        let container = NSTextContainer(size: NSSize(width: 0, height: CGFloat.greatestFiniteMagnitude))
        container.widthTracksTextView = true
        layout.textContainer = container
        let tv = MarkdownTextView(frame: .zero, textContainer: container)
        tv.content = content
        // As `init(usingTextLayoutManager:)` sets them.
        tv.isVerticallyResizable = true
        tv.maxSize = NSSize(width: 10_000_000, height: 10_000_000)
        return tv
    }

    /// What a table's grid fills: the text column less the line fragment
    /// padding on each side, or nil before the container has a width.
    public var tableWidth: CGFloat? {
        guard let c = textContainer, c.size.width.isFinite, c.size.width > 2 * Console.hang else { return nil }
        return c.size.width - 2 * Console.hang - 2 * c.lineFragmentPadding
    }

    /// A table's grid is measured at the column's width: a new width restyles.
    public override func setFrameSize(_ newSize: NSSize) {
        super.setFrameSize(newSize)
        controller?.widthMayHaveChanged()
    }

    public override var textContainerInset: NSSize {
        didSet { controller?.widthMayHaveChanged() }
    }

    /// Markers show only while the note has the keyboard (PLAN §12.3), so
    /// taking or leaving it restyles.
    public override func becomeFirstResponder() -> Bool {
        let ok = super.becomeFirstResponder()
        if ok { controller?.focusChanged() }
        return ok
    }

    public override func resignFirstResponder() -> Bool {
        let ok = super.resignFirstResponder()
        if ok { controller?.focusChanged() }
        return ok
    }

    public override func viewDidMoveToWindow() {
        super.viewDidMoveToWindow()
        guard focusWhenShown, let window else { return }
        focusWhenShown = false
        DispatchQueue.main.async { [weak self] in
            guard let self, self.window === window else { return }
            window.makeFirstResponder(self)
            if self.string.isEmpty { self.setSelectedRange(NSRange(location: 0, length: 0)) }
        }
    }

    /// The empty title line New note makes ("# ") gives way to a # typed on
    /// it, so "# Plan" typed out by hand is still "# Plan", and "##" makes an
    /// H2, as on the web.
    public override func insertText(_ string: Any, replacementRange: NSRange) {
        let typed = (string as? String) ?? (string as? NSAttributedString)?.string ?? ""
        let sel = selectedRange()
        if typed.hasPrefix("#"), !hasMarkedText(), replacementRange.location == NSNotFound, sel.length == 0 {
            let text = self.string as NSString
            var lineEnd = 0
            text.getLineStart(nil, end: nil, contentsEnd: &lineEnd, for: NSRange(location: 0, length: 0))
            if sel.location == lineEnd, text.substring(to: lineEnd).range(of: #"^#[ \t]+$"#, options: .regularExpression) != nil {
                super.insertText(string, replacementRange: NSRange(location: 0, length: lineEnd))
                return
            }
        }
        super.insertText(string, replacementRange: replacementRange)
    }

    public override func insertNewline(_ sender: Any?) {
        if controller?.markdownEnter() == true { return }
        super.insertNewline(sender)
    }

    public override func insertTab(_ sender: Any?) {
        if controller?.markdownIndent(outdent: false) == true { return }
        super.insertTab(sender)
    }

    public override func insertBacktab(_ sender: Any?) {
        if controller?.markdownIndent(outdent: true) == true { return }
        super.insertBacktab(sender)
    }

    @objc public func undo(_ sender: Any?) { controller?.undo() }
    @objc public func redo(_ sender: Any?) { controller?.redo() }
    @objc public func toggleBold(_ sender: Any?) { controller?.wrap("**") }
    @objc public func toggleItalic(_ sender: Any?) { controller?.wrap("*") }
    @objc public func insertLink(_ sender: Any?) { controller?.link() }

    public override func validateMenuItem(_ item: NSMenuItem) -> Bool {
        switch item.action {
        case #selector(undo(_:)): return controller?.canUndo ?? false
        case #selector(redo(_:)): return controller?.canRedo ?? false
        case #selector(toggleBold(_:)), #selector(toggleItalic(_:)), #selector(insertLink(_:)): return isEditable
        default: return super.validateMenuItem(item)
        }
    }

    public override func performKeyEquivalent(with event: NSEvent) -> Bool {
        let mods = event.modifierFlags.intersection(.deviceIndependentFlagsMask)
        if mods == .command, let c = event.charactersIgnoringModifiers {
            switch c {
            case "b": toggleBold(nil); return true
            case "i": toggleItalic(nil); return true
            case "z": undo(nil); return true
            default: break
            }
        }
        if mods == [.command, .shift], event.charactersIgnoringModifiers?.lowercased() == "z" {
            redo(nil)
            return true
        }
        // ⌘K is Go to; a link is ⇧⌘K (decisions/biko.md §2.8).
        if mods == [.command, .shift], event.charactersIgnoringModifiers?.lowercased() == "k" {
            insertLink(nil)
            return true
        }
        return super.performKeyEquivalent(with: event)
    }

    public override func mouseDown(with event: NSEvent) {
        let point = convert(event.locationInWindow, from: nil)
        let containerPoint = CGPoint(x: point.x - textContainerOrigin.x, y: point.y - textContainerOrigin.y)
        if let tlm = textLayoutManager, let tcm = tlm.textContentManager,
           let frag = tlm.textLayoutFragment(for: containerPoint) as? BlockFragment,
           frag.info.task != nil {
            let x = containerPoint.x - frag.layoutFragmentFrame.minX
            if frag.checkboxHits.contains(x) {
                let start = tcm.offset(from: tcm.documentRange.location, to: frag.rangeInElement.location)
                controller?.toggleTask(at: start + frag.info.taskPos)
                return
            }
        }
        if !event.modifierFlags.contains(.option), let storage = textStorage, storage.length > 0 {
            let idx = characterIndexForInsertion(at: point)
            for i in [idx, max(0, idx - 1)] where i < storage.length {
                if let url = storage.attribute(.bikoURL, at: i, effectiveRange: nil) as? String,
                   storage.attribute(.bikoHidden, at: i, effectiveRange: nil) == nil {
                    controller?.openLink(url)
                    return
                }
            }
        }
        super.mouseDown(with: event)
    }

    // Files and images become attachments.

    public override var readablePasteboardTypes: [NSPasteboard.PasteboardType] {
        [.fileURL, .png, .tiff] + super.readablePasteboardTypes
    }

    public override func paste(_ sender: Any?) {
        if controller?.pasteAttachments(from: .general, at: selectedRange().location) == true { return }
        super.paste(sender)
    }

    public override func performDragOperation(_ sender: NSDraggingInfo) -> Bool {
        let point = convert(sender.draggingLocation, from: nil)
        let at = characterIndexForInsertion(at: point)
        if controller?.pasteAttachments(from: sender.draggingPasteboard, at: at) == true { return true }
        return super.performDragOperation(sender)
    }
}
