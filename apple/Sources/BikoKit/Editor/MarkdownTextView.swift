import AppKit
import BikoCore
import SwiftUI
import UniformTypeIdentifiers

/// Fills behind code, rounded only at the corners where the code starts or ends.
func fillCode(_ rect: CGRect, _ radii: RectangleCornerRadii, in ctx: CGContext) {
    ctx.saveGState()
    ctx.setFillColor(Console.codeFill.cgColor)
    ctx.addPath(UnevenRoundedRectangle(cornerRadii: radii, style: .circular).path(in: rect).cgPath)
    ctx.fillPath()
    ctx.restoreGState()
}

/// Fills behind a stretch of inline code on one line, as tall as the web's: the
/// font's height and a point either side. `starts` and `ends` say whether the
/// code does here, or wraps.
func fillInlineCode(from x0: CGFloat, to x1: CGFloat, baseline: CGFloat, font: NSFont, starts: Bool, ends: Bool, in ctx: CGContext) {
    guard x1 > x0 else { return }
    let rect = CGRect(x: x0, y: baseline - font.ascender - 1, width: x1 - x0, height: font.ascender - font.descender + 2)
    let l: CGFloat = starts ? 4 : 0, r: CGFloat = ends ? 4 : 0
    fillCode(rect, .init(topLeading: l, bottomLeading: l, bottomTrailing: r, topTrailing: r), in: ctx)
}

/// A code block's language, as it's drawn at the end of its first line.
func codeLabel(_ lang: String) -> NSAttributedString {
    NSAttributedString(string: lang.uppercased(), attributes: [.font: Console.mono(10.5), .kern: 0.6, .foregroundColor: Console.muted])
}

/// A file attachment's card, as the web's `.cm-md-file`: its extension on an
/// icon, its name, and its size or how its upload is going.
enum FileCard {
    static let height: CGFloat = 48
    /// From the bottom of its line to its top.
    static let gap: CGFloat = 6
    /// The room it takes below its line, a gap either side, as the web's block.
    static let below: CGFloat = gap + height + 8

    static func meta(_ info: AttachmentInfo?) -> String {
        guard let info else { return "Not synced yet" }
        return info.uploading ? "Uploading…" : size(info.size)
    }

    /// As the web's `humanSize`.
    static func size(_ n: UInt64) -> String {
        if n < 1024 { return "\(n) B" }
        let units = ["KB", "MB", "GB", "TB"]
        var v = Double(n) / 1024
        var i = 0
        while v >= 1024, i < units.count - 1 {
            v /= 1024
            i += 1
        }
        return v < 10 ? String(format: "%.1f %@", v, units[i]) : "\(Int(v.rounded())) \(units[i])"
    }

    /// As the web's: up to four characters after the name's last dot.
    static func ext(_ name: String) -> String {
        let e = String(name.components(separatedBy: ".").last?.prefix(4) ?? "").uppercased()
        return e.isEmpty ? "FILE" : e
    }

    private static var nameFont: NSFont { Console.sans(13) }
    private static var metaFont: NSFont { Console.mono(11) }

    static func width(name: String, meta: String, max limit: CGFloat) -> CGFloat {
        let text = max((name as NSString).size(withAttributes: [.font: nameFont]).width, (meta as NSString).size(withAttributes: [.font: metaFont]).width)
        return min(7 + 30 + 12 + ceil(text) + 15, limit)
    }

    static func draw(name: String, meta: String, in card: CGRect) {
        NSGraphicsContext.saveGraphicsState()
        defer { NSGraphicsContext.restoreGraphicsState() }
        let border = NSBezierPath(roundedRect: card.insetBy(dx: 0.5, dy: 0.5), xRadius: 8, yRadius: 8)
        Console.pop.setFill()
        border.fill()
        Console.control.setStroke()
        border.lineWidth = 1
        border.stroke()
        let icon = CGRect(x: card.minX + 7, y: card.minY + 7, width: 30, height: 34)
        Console.press.setFill()
        NSBezierPath(roundedRect: icon, xRadius: 4, yRadius: 4).fill()
        let label = NSAttributedString(string: ext(name), attributes: [.font: Console.mono(9, weight: 600), .foregroundColor: Console.ink2])
        let size = label.size()
        label.draw(at: CGPoint(x: icon.midX - size.width / 2, y: icon.midY - size.height / 2))
        let cut = NSMutableParagraphStyle()
        cut.lineBreakMode = .byTruncatingTail
        let x = icon.maxX + 12, width = max(0, card.maxX - 15 - x)
        let lines = [(name, nameFont, Console.ink), (meta, metaFont, Console.muted)]
        // Each line 1.3 times its font, as the web's.
        var y = card.midY - lines.reduce(0) { $0 + $1.1.pointSize * 1.3 } / 2
        for (text, font, color) in lines {
            let h = font.pointSize * 1.3
            NSAttributedString(string: text, attributes: [.font: font, .foregroundColor: color, .paragraphStyle: cut])
                .draw(with: CGRect(x: x, y: y + (h - (font.ascender - font.descender)) / 2, width: width, height: h), options: [.usesLineFragmentOrigin, .truncatesLastVisibleLine])
            y += h
        }
    }
}

final class BlockFragment: NSTextLayoutFragment {
    let info: BlockInfo
    let image: () -> NSImage?
    let attachment: () -> AttachmentInfo?

    init(textElement: NSTextElement, range: NSTextRange?, info: BlockInfo, image: @escaping () -> NSImage?, attachment: @escaping () -> AttachmentInfo?) {
        self.info = info
        self.image = image
        self.attachment = attachment
        super.init(textElement: textElement, range: range)
    }

    required init?(coder: NSCoder) { fatalError("unused") }

    /// The fragment for a paragraph: one of these if it has something to draw
    /// besides its text. `image` finds an image by its URL, and `attachment`
    /// what a file card says.
    static func make(for element: NSTextElement, image: @escaping (String) -> NSImage?, attachment: @escaping (String) -> AttachmentInfo? = { _ in nil }) -> NSTextLayoutFragment {
        if let text = (element as? NSTextParagraph)?.attributedString, text.length > 0 {
            var info = text.attribute(.bikoBlock, at: 0, effectiveRange: nil) as? BlockInfo
            for key in [NSAttributedString.Key.bikoCode, .bikoLabel] where info == nil {
                text.enumerateAttribute(key, in: NSRange(location: 0, length: text.length)) { on, _, stop in
                    if on as? Bool == true { info = BlockInfo(); stop.pointee = true }
                }
            }
            if let info {
                let url = info.image?.url, file = info.file?.url
                return BlockFragment(textElement: element, range: element.elementRange, info: info, image: { url.flatMap(image) }, attachment: { file.flatMap(attachment) })
            }
        }
        return NSTextLayoutFragment(textElement: element, range: element.elementRange)
    }

    static let imageHeight: CGFloat = 210

    /// Clicks in here (from the fragment origin) hit the checkbox: the
    /// marker's column, a little either side.
    var checkboxHits: ClosedRange<CGFloat> { (markX - 4)...(textX - 2) }

    private var firstLine: CGRect {
        textLineFragments.first?.typographicBounds ?? CGRect(x: 0, y: 0, width: 10, height: 20)
    }

    /// Where a table's grid has its top-left, in the text container.
    var tableOrigin: CGPoint {
        CGPoint(x: Console.hang + column.padding, y: layoutFragmentFrame.minY + firstLine.minY)
    }

    /// The x of a character in the first line, from the fragment origin.
    private func x(at index: Int) -> CGFloat {
        guard let line = textLineFragments.first else { return info.indent }
        let len = line.characterRange.length
        let loc = line.locationForCharacter(at: line.characterRange.location + min(index, max(0, len)))
        return line.typographicBounds.minX + loc.x
    }

    private var textX: CGFloat { x(at: info.textStart) }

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

    /// A file attachment's card, from the fragment origin: below the line,
    /// and below its image if it has one.
    var fileCard: (url: String, rect: CGRect)? {
        guard let file = info.file else { return nil }
        let c = column
        let name = attachment()?.name ?? file.label
        let y = firstLine.maxY + (info.image != nil ? 220 : 0) + FileCard.gap
        let width = FileCard.width(name: name, meta: FileCard.meta(attachment()), max: c.width - 2 * c.padding)
        return (file.url, CGRect(x: c.x + c.padding, y: y, width: width, height: FileCard.height))
    }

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
        if let card = fileCard?.rect {
            r = r.union(CGRect(x: c.x, y: 0, width: c.width, height: card.maxY + 1))
        }
        return r
    }

    /// The first line's baseline, from the fragment origin: its glyphs sit in
    /// the middle of a fixed line (see `paragraph(line:font:)`).
    private var baseline: CGFloat {
        if info.code != nil { return firstLine.minY + centredBaseline(Console.mono(Console.codeSize), line: Console.codeLine) }
        return firstLine.minY + centredBaseline(Console.sans(Console.body), line: Console.line)
    }

    private func drawInlineCode(at point: CGPoint, in ctx: CGContext) {
        let font = Console.mono(Console.codeSize)
        let edge = column.x + column.width - column.padding
        for line in textLineFragments {
            let text = line.attributedString
            let string = text.string as NSString
            text.enumerateAttribute(.bikoCode, in: line.characterRange) { on, r, _ in
                guard on as? Bool == true else { return }
                var all = NSRange()
                _ = text.attribute(.bikoCode, at: r.location, longestEffectiveRange: &all, in: NSRange(location: 0, length: text.length))
                // Code can also go on from the line of source before, or into the next.
                let starts = r.location == all.location && (r.location > 0 || string.character(at: 0) == 96)
                let last = NSMaxRange(r) - 1
                let newline = string.character(at: last) == 10
                let ends = last + 1 == NSMaxRange(all) && !newline
                let x = { (i: Int) in line.typographicBounds.minX + line.locationForCharacter(at: i).x }
                // Beside a kerned character its location is halfway into the
                // kerning, so a hidden backtick's is added by hand.
                let padded = ends && text.attribute(.bikoHidden, at: last, effectiveRange: nil) != nil
                let end = padded ? x(last) + Console.codePad : x(newline ? last : last + 1)
                let raised = text.attribute(.baselineOffset, at: r.location, effectiveRange: nil) as? CGFloat ?? 0
                fillInlineCode(
                    from: point.x + x(r.location), to: point.x + min(end, edge),
                    baseline: point.y + line.typographicBounds.minY + line.glyphOrigin.y - raised, font: font,
                    starts: starts, ends: ends, in: ctx
                )
            }
        }
    }

    /// The box an image that isn't loaded has its alt text in, as tall as the
    /// web's and within its line.
    private func drawLabels(at point: CGPoint, in ctx: CGContext) {
        let font = Console.mono(12)
        for line in textLineFragments {
            let text = line.attributedString
            text.enumerateAttribute(.bikoLabel, in: line.characterRange) { on, r, _ in
                guard on as? Bool == true, r.length > 0 else { return }
                let x = { (i: Int) in line.typographicBounds.minX + line.locationForCharacter(at: i).x }
                // Beside a kerned character its location is halfway into the
                // kerning, so the padding after the last is added by hand.
                let last = NSMaxRange(r) - 1
                let raised = text.attribute(.baselineOffset, at: r.location, effectiveRange: nil) as? CGFloat ?? 0
                let baseline = point.y + line.typographicBounds.minY + line.glyphOrigin.y - raised
                let rect = CGRect(x: point.x + x(r.location), y: baseline - font.ascender - 3, width: x(last) + Console.labelPad - x(r.location), height: font.ascender - font.descender + 6)
                ctx.saveGState()
                ctx.setStrokeColor(Console.control.cgColor)
                ctx.setLineWidth(1)
                ctx.setLineDash(phase: 0, lengths: [3, 3])
                ctx.addPath(CGPath(roundedRect: rect.insetBy(dx: 0.5, dy: 0.5), cornerWidth: 6, cornerHeight: 6, transform: nil))
                ctx.strokePath()
                ctx.restoreGState()
            }
        }
    }

    override func draw(at point: CGPoint, in ctx: CGContext) {
        let line = firstLine
        let c = column
        let base = point.y + baseline
        let mid = base - Console.sans(Console.body).xHeight / 2
        if let code = info.code {
            let box = ctx.convertToDeviceSpace(CGRect(x: point.x + c.x + c.padding, y: point.y, width: c.width - 2 * c.padding, height: layoutFragmentFrame.height))
            // To whole pixels: where two lines' boxes shared one, a hairline would show.
            let y0 = box.minY.rounded(), y1 = box.maxY.rounded()
            let rect = ctx.convertToUserSpace(CGRect(x: box.minX, y: y0, width: box.width, height: y1 - y0))
            let top: CGFloat = code.first ? 6 : 0, bottom: CGFloat = code.last ? 6 : 0
            // Square beside a quote's bar.
            fillCode(rect, .init(topLeading: info.quote ? 0 : top, bottomLeading: info.quote ? 0 : bottom, bottomTrailing: bottom, topTrailing: top), in: ctx)
        }
        drawInlineCode(at: point, in: ctx)
        drawLabels(at: point, in: ctx)
        super.draw(at: point, in: ctx)
        if info.quote {
            NSGraphicsContext.saveGraphicsState()
            Console.control.setFill()
            NSBezierPath(rect: CGRect(x: point.x + c.x + c.padding, y: point.y, width: 2, height: layoutFragmentFrame.height)).fill()
            NSGraphicsContext.restoreGraphicsState()
        }
        if let lang = info.lang {
            let label = codeLabel(lang)
            let font = Console.mono(10.5)
            let size = label.size()
            label.draw(at: CGPoint(x: point.x + c.x + c.width - c.padding - Console.codeInset - size.width, y: base - font.ascender - 0.5))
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
        if let card = fileCard?.rect {
            let a = attachment()
            FileCard.draw(name: a?.name ?? info.file?.label ?? "", meta: FileCard.meta(a), in: card.offsetBy(dx: point.x, dy: point.y))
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

/// Draws over the text and takes no clicks: collaborators' carets, and also
/// the raw view's gutter and the hint on an empty title line.
final class PeersOverlay: NSView {
    weak var textView: MarkdownTextView?
    var peers: [PresenceInfo] = [] { didSet { needsDisplay = true } }
    /// Off for split view's raw pane, which mirrors the main one.
    var titleHint = true { didSet { needsDisplay = true } }
    var mode = ViewMode.rendered { didSet { needsDisplay = true } }
    var authors: [NSColor?] = [] { didSet { needsDisplay = true } }
    var me: String?
    /// A caret in the accent, for a view that takes no keyboard.
    var caret: Int? { didSet { needsDisplay = true } }

    override var isFlipped: Bool { true }
    override func hitTest(_ point: NSPoint) -> NSView? { nil }

    /// Where a caret is drawn: as the text view draws its own.
    private func shown(_ tv: MarkdownTextView, at offset: Int) -> CGRect? {
        guard let rect = tv.caretRect(at: offset) else { return nil }
        return (tv.textLayoutManager as? ColumnLayoutManager)?.caret(rect, at: offset) ?? rect
    }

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

    private func drawTitleHint(_ tv: MarkdownTextView) {
        guard titleHint, let storage = tv.textStorage else { return }
        let text = storage.string as NSString
        var end = NSMaxRange(text.lineRange(for: NSRange(location: 0, length: 0)))
        if end > 0, text.character(at: end - 1) == 10 { end -= 1 }
        guard end >= 2, text.substring(to: end).range(of: #"^#[ \t]+$"#, options: .regularExpression) != nil,
              let rect = tv.caretRect(at: end) else { return }
        // The title's own type: the line's characters are all markers, maybe hidden.
        let (font, kern, line) = Styler.headingType(1, mode)
        let hint = NSAttributedString(string: "Untitled", attributes: [
            .font: font, .kern: kern, .foregroundColor: Console.faint,
        ])
        let origin = tv.textContainerOrigin
        hint.draw(at: CGPoint(x: origin.x + rect.minX, y: origin.y + rect.minY + centredBaseline(font, line: line) - font.ascender))
    }

    override func draw(_ dirtyRect: NSRect) {
        guard let tv = textView, let tlm = tv.textLayoutManager else { return }
        if mode == .raw { drawGutter(tv, tlm, dirtyRect) }
        drawTitleHint(tv)
        let origin = tv.textContainerOrigin
        let len = (tv.string as NSString).length
        if let caret, let rect = shown(tv, at: min(caret, len)) {
            Console.accent.setFill()
            NSBezierPath(rect: caretBar(rect, origin)).fill()
        }
        for p in peers {
            guard let sel = p.selection, sel.count == 2,
                  let rect = shown(tv, at: min(sel[1], len)) else { continue }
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

/// Keeps a selection's highlight in the text column, as the web's
/// selection.ts draws it. The container reaches `Console.hang` past the column
/// on both sides, for markers that hang and the raw view's line numbers, and
/// TextKit fills a selected line out to the container's edges: over the
/// numbers. Only revealed markers that hang left of the column (a heading's
/// #s, a task's "- [ ]") are highlighted out there.
final class ColumnLayoutManager: NSTextLayoutManager {
    override func enumerateTextSegments(in textRange: NSTextRange, type: NSTextLayoutManager.SegmentType, options: NSTextLayoutManager.SegmentOptions = [], using block: (NSTextRange?, CGRect, CGFloat, NSTextContainer) -> Bool) {
        guard type == .selection else {
            super.enumerateTextSegments(in: textRange, type: type, options: options, using: block)
            return
        }
        if textRange.isEmpty {
            let at = offset(textRange.location)
            super.enumerateTextSegments(in: textRange, type: type, options: options) { range, rect, baseline, container in
                block(range, caret(rect, at: at), baseline, container)
            }
            return
        }
        // The text view asks for no ranges, so this goes by where segments are.
        var row = CGRect.null
        super.enumerateTextSegments(in: textRange, type: type, options: options) { range, rect, baseline, container in
            // A zero-width segment is a position, not a highlight, and stays as it is.
            guard rect.width > 0 else { return block(range, rect, baseline, container) }
            let left = Console.hang + container.lineFragmentPadding
            let right = container.size.width - left
            let line = self.line(atY: rect.maxY - 0.5)
            var from = rect.minX
            if rect.maxX > right {
                if row.minY == rect.minY {
                    // The rest of a line, past its newline, starts after any
                    // kerning before that (a shown ">" has some).
                    from = min(from, row.maxX)
                } else if row.isNull, self.startsParagraph(textRange.location) {
                    from = min(from, left)
                }
            }
            row = row.minY == rect.minY ? row.union(rect) : rect
            // To whole points: where two lines' highlights shared a pixel, a
            // hairline would show.
            let y0 = rect.minY.rounded(), y1 = rect.maxY.rounded()
            if let line, line.start < left {
                let x0 = max(from, line.start), x1 = min(rect.maxX, left), top = max(y0, line.top.rounded())
                if x1 > x0, y1 > top, !block(range, CGRect(x: x0, y: top, width: x1 - x0, height: y1 - top), baseline, container) { return false }
            }
            let x0 = max(from, left), x1 = min(rect.maxX, right)
            guard x1 > x0, y1 > y0 else { return true }
            return block(range, CGRect(x: x0, y: y0, width: x1 - x0, height: y1 - y0), baseline, container)
        }
    }

    private func offset(_ location: NSTextLocation) -> Int {
        guard let tcm = textContentManager else { return 0 }
        return tcm.offset(from: tcm.documentRange.location, to: location)
    }

    private func startsParagraph(_ location: NSTextLocation) -> Bool {
        guard let tcm = textContentManager, let text = (tcm as? NSTextContentStorage)?.textStorage?.string as NSString? else { return false }
        let at = tcm.offset(from: tcm.documentRange.location, to: location)
        return at == 0 || (at <= text.length && text.character(at: at - 1) == 10)
    }

    /// Where grids end the note (TableEditor keeps it).
    var gridEnds: Set<Int> = []

    /// The caret at `offset`, from TextKit's `rect`. On the end of a note
    /// that ends with a table, it stands below the grid, on the line what's
    /// typed will start.
    func caret(_ rect: CGRect, at offset: Int) -> CGRect {
        guard gridEnds.contains(offset) else { return rect }
        return CGRect(x: Console.hang + (textContainer?.lineFragmentPadding ?? 5), y: rect.minY + 6, width: max(rect.width, 2), height: Console.line)
    }

    /// The line of text at `y`: where its first character is, and its top,
    /// below the space a heading leaves above it. None for a table: its source
    /// is hidden, and isn't where the grid is.
    private func line(atY y: CGFloat) -> (start: CGFloat, top: CGFloat)? {
        guard let frag = textLayoutFragment(for: CGPoint(x: 0, y: y)), (frag as? BlockFragment)?.info.table == nil else { return nil }
        let origin = frag.layoutFragmentFrame.origin
        for line in frag.textLineFragments {
            let b = line.typographicBounds.offsetBy(dx: origin.x, dy: origin.y)
            if y >= b.minY, y < b.maxY {
                return (b.minX + line.locationForCharacter(at: line.characterRange.location).x, b.minY)
            }
        }
        return nil
    }
}

public final class MarkdownTextView: NSTextView {
    weak var controller: EditorController?
    public var focusWhenShown = true
    /// The link a click showed, until it's opened or goes.
    var peek: LinkPeek?
    /// The content storage, which nothing else keeps: its layout manager holds
    /// it weakly.
    private var content: NSTextContentStorage?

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

    public var tableWidth: CGFloat? {
        guard let c = textContainer, c.size.width.isFinite, c.size.width > 2 * Console.hang else { return nil }
        return c.size.width - 2 * Console.hang - 2 * c.lineFragmentPadding
    }

    public override func setFrameSize(_ newSize: NSSize) {
        super.setFrameSize(newSize)
        controller?.tableEditor.chrome.frame = bounds
        controller?.widthMayHaveChanged()
        peek?.place()
    }

    public override var textContainerInset: NSSize {
        didSet { controller?.widthMayHaveChanged() }
    }

    public override func becomeFirstResponder() -> Bool {
        let ok = super.becomeFirstResponder()
        if ok { controller?.focusChanged() }
        return ok
    }

    public override func resignFirstResponder() -> Bool {
        let ok = super.resignFirstResponder()
        if ok {
            controller?.focusChanged()
            peek?.dismiss()
        }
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
        // Typed at a grid's edge, where the note starts or ends with it, text
        // gets its own paragraph rather than joining the header or last row.
        if !typed.isEmpty, !hasMarkedText(), replacementRange.location == NSNotFound, sel.length == 0,
           let g = controller?.tableEditor.edge(sel.location) {
            let end = sel.location == g.upperBound
            let insert = end ? "\n\n" + typed : typed + "\n\n"
            let caret = sel.location + (end ? (insert as NSString).length : (typed as NSString).length)
            controller?.applyEdit([TextChange(from: sel.location, to: sel.location, insert: insert)], select: NSRange(location: caret, length: 0))
            return
        }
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

    /// The move under way, while it changes the selection.
    private(set) var motion: CaretMotion?
    /// A run of Up and Down: the x it keeps to, in the text container, and
    /// where it last left the caret. TextKit loses its own x over a short
    /// line, and once a caret it placed is moved, as one on a line's markers is.
    private var column: (x: CGFloat, at: Int)?

    private func move(_ motion: CaretMotion, _ step: () -> Void) {
        self.motion = motion
        defer {
            self.motion = nil
            controller?.moved()
        }
        step()
    }

    /// TextKit picks the line; the caret goes to the run's x on it, then past
    /// the line's markers if that's on them.
    private func vertical(down: Bool, _ step: () -> Void) {
        let old = selectedRange()
        guard old.length == 0, let from = caretRect(at: old.location, upstream: selectionAffinity == .upstream) else {
            move(.vertical, step)
            return
        }
        let x = column.flatMap { $0.at == old.location ? $0.x : nil } ?? from.minX
        move(.vertical) {
            step()
            let sel = selectedRange()
            guard sel.length == 0 else { return }
            // Up and Down go into a table's cells, rather than past its source.
            if let tables = controller?.tableEditor, let from = tables.crossed(from: old.location, to: sel.location, down: down) {
                setSelectedRange(old)
                tables.enter(from, down ? .top : .bottom, x: textContainerOrigin.x + x)
                return
            }
            var pos = sel.location
            // At the end of a wrapped line, TextKit's position also starts the
            // next: the line it went to is the nearer one past where it was.
            let lines = [caretRect(at: pos), caretRect(at: pos, upstream: true)].compactMap { $0?.midY }
                .filter { down ? $0 > from.maxY : $0 < from.minY }
            // With none, it stayed on its line, going to the document's start or end.
            if let y = down ? lines.min() : lines.max() {
                pos = characterIndexForInsertion(at: NSPoint(x: textContainerOrigin.x + x, y: textContainerOrigin.y + y))
                // Past the end of a wrapped line is the next one's start.
                if let at = caretRect(at: pos), at.minY > y { pos -= 1 }
            }
            pos = controller?.caret(pos, from: old.location, motion: .vertical) ?? pos
            if pos != sel.location { setSelectedRange(NSRange(location: pos, length: 0)) }
            column = (x, pos)
        }
    }

    public override func setSelectedRanges(_ ranges: [NSValue], affinity: NSSelectionAffinity, stillSelecting: Bool) {
        if motion != .vertical { column = nil }
        super.setSelectedRanges(ranges, affinity: affinity, stillSelecting: stillSelecting)
    }

    /// A caret's rect at a position, in the text container. At the end of a
    /// wrapped line the position also starts the next; `upstream` asks for
    /// the end.
    func caretRect(at offset: Int, upstream: Bool = false) -> CGRect? {
        let text = string as NSString
        let back = upstream && offset > 0 && offset <= text.length && text.character(at: offset - 1) != 10
        guard let tlm = textLayoutManager, let tcm = tlm.textContentManager,
              let loc = tcm.location(tcm.documentRange.location, offsetBy: back ? offset - 1 : offset),
              let end = tcm.location(loc, offsetBy: back ? 1 : 0),
              let range = NSTextRange(location: loc, end: end) else { return nil }
        tlm.ensureLayout(for: range)
        var caret: CGRect?
        tlm.enumerateTextSegments(in: range, type: .standard, options: [.rangeNotRequired]) { _, rect, _, _ in
            caret = back ? CGRect(x: rect.maxX, y: rect.minY, width: 0, height: rect.height) : rect
            return false
        }
        return caret
    }

    public override func moveRight(_ sender: Any?) {
        let sel = selectedRange()
        if sel.length == 0, let tables = controller?.tableEditor, let from = tables.beside(sel.location, forward: true) {
            tables.enter(from, .first)
            return
        }
        super.moveRight(sender)
    }

    public override func moveLeft(_ sender: Any?) {
        let sel = selectedRange()
        if sel.length == 0, let tables = controller?.tableEditor, let from = tables.beside(sel.location, forward: false) {
            tables.enter(from, .last)
            return
        }
        super.moveLeft(sender)
    }

    /// Joining the line after a table to its last row (or the one before to
    /// its header) would rewrite the table: the keys go into it instead.
    private func joinsTable(forward: Bool) -> Bool {
        let sel = selectedRange()
        guard sel.length == 0, let tables = controller?.tableEditor, let from = tables.beside(sel.location, forward: forward) else { return false }
        let text = string as NSString
        let line = text.substring(with: text.lineRange(for: NSRange(location: sel.location, length: 0)))
        // A blank line beside the table goes as it would anywhere; on its edge, nothing does.
        guard tables.edge(sel.location) != nil || !line.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty else { return false }
        tables.enter(from, forward ? .first : .last)
        return true
    }

    public override func deleteBackward(_ sender: Any?) {
        if !joinsTable(forward: false) { super.deleteBackward(sender) }
    }

    public override func deleteForward(_ sender: Any?) {
        if !joinsTable(forward: true) { super.deleteForward(sender) }
    }

    /// The grid of the table starting at `from`, and its top-left in the view.
    func tableGrid(at from: Int) -> (TableGrid, CGPoint)? {
        guard let tlm = textLayoutManager, let tcm = tlm.textContentManager,
              let loc = tcm.location(tcm.documentRange.location, offsetBy: from) else { return nil }
        tlm.ensureLayout(for: NSTextRange(location: loc))
        guard let frag = tlm.textLayoutFragment(for: loc) as? BlockFragment, let grid = frag.info.table else { return nil }
        let o = frag.tableOrigin
        return (grid, CGPoint(x: o.x + textContainerOrigin.x, y: o.y + textContainerOrigin.y))
    }

    /// The grid beside a point in the view, across the page's width: the
    /// table's start, its grid and its top-left. With `reach`, the strips
    /// above and below the grid where its handles are count too.
    func tableGrid(under point: NSPoint, reach: CGFloat = 0) -> (Int, TableGrid, CGPoint)? {
        guard let tlm = textLayoutManager, let tcm = tlm.textContentManager else { return nil }
        let y = point.y - textContainerOrigin.y
        for dy: CGFloat in reach > 0 ? [0, 16, -16] : [0] {
            guard let frag = tlm.textLayoutFragment(for: CGPoint(x: Console.hang + 20, y: y + dy)) as? BlockFragment,
                  let grid = frag.info.table else { continue }
            let o = frag.tableOrigin
            let top = o.y + (dy == 0 ? 0 : -16), bottom = o.y + grid.height + (dy == 0 ? 0 : 16)
            guard y >= top, y < bottom else { continue }
            if reach > 0, point.x - textContainerOrigin.x < o.x - reach || point.x - textContainerOrigin.x > o.x + grid.width + reach { return nil }
            let from = tcm.offset(from: tcm.documentRange.location, to: frag.rangeInElement.location)
            return (from, grid, CGPoint(x: o.x + textContainerOrigin.x, y: o.y + textContainerOrigin.y))
        }
        return nil
    }

    func invalidateLayout(from offset: Int) {
        guard let tlm = textLayoutManager, let tcm = tlm.textContentManager,
              let loc = tcm.location(tcm.documentRange.location, offsetBy: min(offset, (string as NSString).length)),
              let range = NSTextRange(location: loc, end: tcm.documentRange.endLocation) else { return }
        tlm.invalidateLayout(for: range)
        tlm.textViewportLayoutController.layoutViewport()
        needsDisplay = true
    }

    /// The top of the line at `offset` in the view, or the bottom of the
    /// last line for the end of the note.
    func lineTop(at offset: Int, end: Bool) -> CGFloat? {
        guard let tlm = textLayoutManager, let tcm = tlm.textContentManager else { return nil }
        let len = (string as NSString).length
        let at = end ? max(0, len - 1) : min(offset, max(0, len - 1))
        guard let loc = tcm.location(tcm.documentRange.location, offsetBy: at) else { return nil }
        tlm.ensureLayout(for: NSTextRange(location: loc))
        guard let frag = tlm.textLayoutFragment(for: loc) else { return nil }
        return textContainerOrigin.y + (end ? frag.layoutFragmentFrame.maxY : frag.layoutFragmentFrame.minY)
    }

    public override func moveUp(_ sender: Any?) { vertical(down: false) { super.moveUp(sender) } }
    public override func moveDown(_ sender: Any?) { vertical(down: true) { super.moveDown(sender) } }
    public override func pageUp(_ sender: Any?) { vertical(down: false) { super.pageUp(sender) } }
    public override func pageDown(_ sender: Any?) { vertical(down: true) { super.pageDown(sender) } }
    public override func moveToBeginningOfLine(_ sender: Any?) { move(.lineStart) { super.moveToBeginningOfLine(sender) } }
    public override func moveToLeftEndOfLine(_ sender: Any?) { move(.lineStart) { super.moveToLeftEndOfLine(sender) } }
    public override func moveToBeginningOfParagraph(_ sender: Any?) { move(.lineStart) { super.moveToBeginningOfParagraph(sender) } }
    public override func moveToBeginningOfLineAndModifySelection(_ sender: Any?) {
        move(.lineStart) { super.moveToBeginningOfLineAndModifySelection(sender) }
    }
    public override func moveToLeftEndOfLineAndModifySelection(_ sender: Any?) {
        move(.lineStart) { super.moveToLeftEndOfLineAndModifySelection(sender) }
    }
    public override func moveToBeginningOfParagraphAndModifySelection(_ sender: Any?) {
        move(.lineStart) { super.moveToBeginningOfParagraphAndModifySelection(sender) }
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
        // ⌘K is Go to, so a link is ⇧⌘K.
        if mods == [.command, .shift], event.charactersIgnoringModifiers?.lowercased() == "k" {
            insertLink(nil)
            return true
        }
        return super.performKeyEquivalent(with: event)
    }

    public override func mouseDown(with event: NSEvent) {
        let point = convert(event.locationInWindow, from: nil)
        if controller?.tableEditor.mouseDown(at: point) == true { return }
        let containerPoint = CGPoint(x: point.x - textContainerOrigin.x, y: point.y - textContainerOrigin.y)
        if let card = fileCard(at: containerPoint) {
            controller?.openLink(card)
            return
        }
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
        // One click puts the caret in a link and peeks at it; a second opens
        // it. A double-click's second click counts even if the first revealed
        // the link's [ and moved it out from under the pointer.
        let hit = link(at: point)
        if let peek, hit == peek.link || (event.clickCount > 1 && hypot(point.x - peek.point.x, point.y - peek.point.y) < 6) {
            peek.open()
            return
        }
        peek?.dismiss()
        super.mouseDown(with: event)
        if let hit, selectedRange().length == 0 {
            let label = controller?.linkLabel(hit.url) ?? hit.url
            let peek = LinkPeek(link: hit, label: label, at: point, in: self)
            self.peek = peek
            peek.show()
        }
    }

    public override func mouseMoved(with event: NSEvent) {
        // NSTextView sets its I-beam on every move, even over a subview.
        let point = convert(event.locationInWindow, from: nil)
        if let peek, peek.covers(point) {
            NSCursor.pointingHand.set()
        } else if fileCard(at: CGPoint(x: point.x - textContainerOrigin.x, y: point.y - textContainerOrigin.y)) != nil {
            NSCursor.pointingHand.set()
        } else if controller?.tableEditor.chrome.part(at: point) != nil {
            NSCursor.arrow.set()
        } else {
            super.mouseMoved(with: event)
        }
    }

    /// The file card at a point in the text container, by its attachment's URL.
    func fileCard(at p: CGPoint) -> String? {
        guard let frag = textLayoutManager?.textLayoutFragment(for: p) as? BlockFragment, let card = frag.fileCard else { return nil }
        let origin = frag.layoutFragmentFrame.origin
        return card.rect.offsetBy(dx: origin.x, dy: origin.y).contains(p) ? card.url : nil
    }

    /// The shown link drawn under a point in the view. Not from
    /// `characterIndexForInsertion`, the nearest caret position: past the end
    /// of a line, or below the last one, that's beside a link ending there.
    func link(at point: NSPoint) -> TextLink? {
        guard let storage = textStorage, let tlm = textLayoutManager, let tcm = tlm.textContentManager else { return nil }
        let p = CGPoint(x: point.x - textContainerOrigin.x, y: point.y - textContainerOrigin.y)
        guard let frag = tlm.textLayoutFragment(for: p) else { return nil }
        let origin = frag.layoutFragmentFrame.origin
        guard let line = frag.textLineFragments.first(where: {
            $0.typographicBounds.offsetBy(dx: origin.x, dy: origin.y).contains(p)
        }) else { return nil }
        let x = p.x - origin.x - line.typographicBounds.minX
        let r = line.characterRange
        guard let i = (r.location..<NSMaxRange(r)).first(where: {
            let a = line.locationForCharacter(at: $0).x, b = line.locationForCharacter(at: $0 + 1).x
            return min(a, b) <= x && x < max(a, b)
        }) else { return nil }
        let at = tcm.offset(from: tcm.documentRange.location, to: frag.rangeInElement.location) + i
        guard at < storage.length, storage.attribute(.bikoHidden, at: at, effectiveRange: nil) == nil else { return nil }
        var range = NSRange()
        guard let url = storage.attribute(.bikoURL, at: at, longestEffectiveRange: &range, in: NSRange(location: 0, length: storage.length)) as? String else { return nil }
        return TextLink(url: url, range: range)
    }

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
