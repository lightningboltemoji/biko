import AppKit
import BikoCore

/// Split view shows one of each.
public enum ViewMode: String, Sendable {
    case rendered, raw
}

extension NSAttributedString.Key {
    /// A `BlockInfo` on every character of a paragraph that gets an adornment.
    public static let bikoBlock = NSAttributedString.Key("bikoBlock")
    public static let bikoHidden = NSAttributedString.Key("bikoHidden")
    /// True on inline code, its backticks too: `BlockFragment` and `TableGrid`
    /// draw its background.
    static let bikoCode = NSAttributedString.Key("bikoCode")
    /// True on an image that isn't loaded, its hidden source too: `BlockFragment`
    /// draws the box its alt text sits in.
    static let bikoLabel = NSAttributedString.Key("bikoLabel")
    /// A link target bikō will open (http, https, mailto, attachment).
    public static let bikoURL = NSAttributedString.Key("bikoURL")
}

public final class BlockInfo: NSObject {
    public var bullet = false
    public var task: Bool?
    /// Where a task's marker starts, from the paragraph start.
    public var taskPos = 0
    public var quote = false
    public var quoteFirst = false
    public var code: (first: Bool, last: Bool)?
    public var lang: String?
    public var rule = false
    public var image: (url: String, alt: String)?
    /// An attachment that isn't an image, shown as a card below the line.
    public var file: (url: String, label: String)?
    public var indent: CGFloat = 0
    /// Where the paragraph's visible text starts, from the paragraph start (UTF-16).
    public var textStart = 0
    /// Where a quote's `>` sits, from the paragraph start.
    public var quoteAt = 0
    /// A list item's first line, nested this deep (0 at the top level): its
    /// text starts one marker column further in per level.
    public var listDepth: Int?
    /// How wide what shows before the text on the first line is (a revealed
    /// marker), so the text starts in the same place shown or hidden.
    public var lead: CGFloat = 0
    public var table: TableGrid?

    /// Equal by value, so a restyle leaves a paragraph that styles the same alone.
    public override func isEqual(_ object: Any?) -> Bool {
        guard let o = object as? BlockInfo else { return false }
        return bullet == o.bullet && task == o.task && taskPos == o.taskPos && quote == o.quote
            && quoteFirst == o.quoteFirst && code?.first == o.code?.first && code?.last == o.code?.last
            && lang == o.lang && rule == o.rule && image?.url == o.image?.url && image?.alt == o.image?.alt
            && file?.url == o.file?.url && file?.label == o.file?.label
            && indent == o.indent && textStart == o.textStart && quoteAt == o.quoteAt
            && listDepth == o.listDepth && lead == o.lead && table == o.table
    }

    public override var hash: Int { textStart &* 31 &+ taskPos }
}

public struct Fonts {
    public var body: CGFloat = Console.body
    public init() {}

    func text(_ size: CGFloat? = nil, weight: CGFloat = 400, italic: Bool = false) -> NSFont {
        Console.sans(size ?? body, weight: weight, italic: italic)
    }

    func monospace(_ size: CGFloat, weight: CGFloat = 400) -> NSFont {
        Console.mono(size, weight: weight)
    }
}

/// The editor's colours, read as the note is styled, so a restyle picks up a
/// new theme.
public enum Palette {
    public static var text: NSColor { Console.bodyInk }
    public static var head: NSColor { Console.head }
    public static var muted: NSColor { Console.muted }
    public static var marker: NSColor { Console.faint }
    public static var faint: NSColor { Console.muted }
    public static var accent: NSColor { Console.accent }
    public static var rule: NSColor { Console.rule }
    public static var link: NSColor { Console.token("accent", alpha: 0.55) }
}

/// A paragraph on a fixed line, its glyphs in the middle of the line as on
/// the web. TextKit 2 puts a fixed line's baseline the font's descent,
/// rounded to a whole point, above its bottom; a baseline offset lifts the
/// glyphs and takes as much off the bottom, but never past that baseline.
/// So the maximum is the line plus the rounded descent, and the offset
/// (`baseline(_:line:)`, never less than it) leaves the line exactly `line`
/// tall. With the descent unrounded, lines come out a fraction off.
func paragraph(line: CGFloat, font: NSFont? = nil, before: CGFloat = 0, after: CGFloat = 0, indent: CGFloat = 0) -> NSMutableParagraphStyle {
    let p = NSMutableParagraphStyle()
    let h = line + (font.map { (-$0.descender).rounded() } ?? 0)
    p.minimumLineHeight = h
    p.maximumLineHeight = h
    p.paragraphSpacingBefore = before
    p.paragraphSpacing = after
    // The container reaches `Console.hang` past the column on both sides.
    p.firstLineHeadIndent = Console.hang + indent
    p.headIndent = Console.hang + indent
    p.tailIndent = -Console.hang
    return p
}

/// How far a font's glyphs rise to sit in the middle of a fixed line.
func baseline(_ font: NSFont, line: CGFloat) -> CGFloat {
    max(max(0, line - (font.ascender - font.descender)) / 2 - font.descender, (-font.descender).rounded())
}

/// Where the baseline falls in a fixed line, from its top.
public func centredBaseline(_ font: NSFont, line: CGFloat) -> CGFloat {
    max(0, line - (font.ascender - font.descender)) / 2 + font.ascender
}

/// How the Styler draws tables: the cell being edited, and its columns'
/// widths when editing began; and the tables showing their source.
public struct TableContext {
    public var editing: (from: Int, cell: GridCell, columns: [CGFloat]?)?
    public var revealed: Set<Int> = []
    public init() {}
}

public struct Styled {
    public var runs: [(NSRange, [NSAttributedString.Key: Any])] = []
    public var hidden: [NSRange] = []
    /// The tables drawn as grids, from their first line's start to their end.
    public var grids: [Range<Int>] = []
    /// The tables showing their source, by their first line's start.
    public var revealed: Set<Int> = []
    /// Where a line's text starts, past its indentation, quote marks, list or
    /// task marker, or heading #s, and the spaces after them; by the line's
    /// start. A line with none isn't here.
    public var textStarts: [Int: Int] = [:]

    /// The first run is the base and replaces whatever was there; the rest add
    /// to it, even one that covers the whole text (a note that is one link).
    ///
    /// Only paragraphs whose attributes change are written. Writing one throws
    /// its layout away, and TextKit 2 estimates the height of what it hasn't
    /// laid out again, so restyling the whole note on every edit would move
    /// the page under the reader.
    public func apply(to storage: NSTextStorage) {
        let styled = NSMutableAttributedString(string: storage.string)
        for (i, (range, attrs)) in runs.enumerated() where NSMaxRange(range) <= styled.length {
            if i == 0 {
                styled.setAttributes(attrs, range: range)
            } else {
                styled.addAttributes(attrs, range: range)
            }
        }
        let text = styled.string as NSString
        storage.beginEditing()
        var pos = 0
        while pos < text.length {
            let para = text.paragraphRange(for: NSRange(location: pos, length: 0))
            guard NSMaxRange(para) > pos else { break }
            if !storage.attributedSubstring(from: para).isEqual(to: styled.attributedSubstring(from: para)) {
                styled.enumerateAttributes(in: para) { attrs, r, _ in storage.setAttributes(attrs, range: r) }
            }
            pos = NSMaxRange(para)
        }
        storage.endEditing()
    }
}

public enum Styler {
    static let safeSchemes = ["http:", "https:", "mailto:", "attachment:"]

    public static func safeURL(_ s: String) -> String? {
        let t = s.trimmingCharacters(in: .whitespaces)
        return safeSchemes.contains { t.lowercased().hasPrefix($0) } ? t : nil
    }

    public static func spans(_ text: String) -> [Span] {
        decodeJSON([Span].self, markdownSpans(text: text)) ?? []
    }

    static func touches(_ sel: [NSRange], _ a: Int, _ b: Int) -> Bool {
        sel.contains { $0.location <= b && $0.location + $0.length >= a }
    }

    /// A heading's opening #s take the spaces after them to the line's end,
    /// as the web's do. The parser leaves them off an empty heading ("# ", as
    /// New note makes the title), where they'd sit in the column and the
    /// title would jump left once typing starts.
    static func hangingLead(_ s: Span, in text: NSString) -> Span {
        guard let i = s.marks.firstIndex(where: { $0.count == 2 && $0[0] == s.from }) else { return s }
        var end = s.marks[i][1]
        while end < text.length, [9, 32].contains(text.character(at: end)) { end += 1 }
        var out = s
        out.marks[i][1] = end
        out.to = max(s.to, end)
        return out
    }

    static func headingType(_ level: Int, _ mode: ViewMode, fonts: Fonts = Fonts()) -> (font: NSFont, kern: CGFloat, line: CGFloat) {
        if mode == .raw { return (fonts.monospace(Console.rawSize, weight: 600), 0, Console.rawLine) }
        let size = Console.headingSizes[level]
        return (fonts.text(size, weight: Console.headingWeights[level]), Console.headingTracking[level] * size, Console.headingLines[level])
    }

    /// What's typed takes until the restyle that follows: the body's style.
    /// TextKit 2 also lays out the empty line that ends a note by them.
    public static func typingAttributes(mode: ViewMode) -> [NSAttributedString.Key: Any] {
        let font = mode == .raw ? Console.mono(Console.rawSize) : Console.sans(Console.body)
        let line = mode == .raw ? Console.rawLine : Console.line
        return [
            .font: font,
            .foregroundColor: Palette.text,
            .paragraphStyle: paragraph(line: line, font: font),
            .baselineOffset: baseline(font, line: line),
        ]
    }

    /// `attachments` says what an attachment is, by its ID, so one that isn't
    /// an image shows as a file card.
    public static func style(text: NSString, spans: [Span], selection: [NSRange], mode: ViewMode, fonts: Fonts = Fonts(), tableWidth: CGFloat? = nil, tables: TableContext = TableContext(), attachments: (String) -> AttachmentInfo? = { _ in nil }) -> Styled {
        var out = Styled()
        let full = NSRange(location: 0, length: text.length)
        let bodyFont = fonts.text()
        out.runs.append((full, [
            .font: bodyFont,
            .foregroundColor: Palette.text,
            .paragraphStyle: paragraph(line: Console.line, font: bodyFont),
            .baselineOffset: baseline(bodyFont, line: Console.line),
        ]))
        let r = { (a: Int, b: Int) in NSRange(location: a, length: max(0, b - a)) }
        let add = { (a: Int, b: Int, attrs: [NSAttributedString.Key: Any]) in
            if b > a { out.runs.append((r(a, b), attrs)) }
        }

        // Inline styles take their size from the heading they sit in, and
        // emphasis inside strong text stays bold.
        let headings = spans.filter { $0.kind == "heading" }
        let strongs = spans.filter { $0.kind == "strong" }
        func level(at pos: Int) -> Int? {
            headings.first { $0.from <= pos && pos < $0.to }.map { min(max($0.level ?? 1, 1), 6) }
        }
        func size(at pos: Int) -> CGFloat { level(at: pos).map { Console.headingSizes[$0] } ?? fonts.body }
        func weight(at pos: Int, strong: Bool) -> CGFloat {
            let base = level(at: pos).map { Console.headingWeights[$0] } ?? 400
            return strong ? max(base, 650) : base
        }
        func inStrong(_ pos: Int) -> Bool { strongs.contains { $0.from <= pos && pos < $0.to } }
        func grey(_ a: Int, _ b: Int) {
            add(a, b, [.foregroundColor: Palette.marker, .font: fonts.monospace(13)])
        }
        /// A heading's lines, by their start: how they're set, for a heading
        /// in a quote or a list, whose block restyles its paragraph.
        var headingLines: [Int: (font: NSFont, line: CGFloat, before: CGFloat, after: CGFloat, lead: CGFloat)] = [:]
        /// While they show, a heading's markers hang in the gutter, so the
        /// title never moves.
        func headingStyle(_ s: Span, showMarks: Bool) {
            let level = min(max(s.level ?? 1, 1), 6)
            let size = Console.headingSizes[level]
            let (font, kern, line) = Styler.headingType(level, .rendered, fonts: fonts)
            let before = Console.headingBefore[level], after: CGFloat = level == 1 ? 6 : 2
            let p = paragraph(line: line, font: font, before: before, after: after)
            var leadWidth: CGFloat = 0
            if showMarks, let m = s.marks.first(where: { $0.count == 2 && $0[0] == s.from }) {
                leadWidth = NSAttributedString(string: text.substring(with: r(m[0], m[1])), attributes: [
                    .font: fonts.text(size, weight: 500),
                    .kern: kern,
                ]).size().width
                p.firstLineHeadIndent = max(0, Console.hang - leadWidth)
            }
            // The whole line, its newline too, so it has one font and one offset.
            let end = max(s.to, NSMaxRange(text.lineRange(for: NSRange(location: min(s.from, max(0, text.length - 1)), length: 0))))
            var pos = s.from
            while pos < min(end, text.length) {
                let l = text.lineRange(for: NSRange(location: pos, length: 0))
                guard NSMaxRange(l) > pos else { break }
                headingLines[l.location] = (font, line, before, after, pos == s.from ? leadWidth : 0)
                pos = NSMaxRange(l)
            }
            add(s.from, min(end, text.length), [
                .font: font,
                .kern: kern,
                .paragraphStyle: p,
                .baselineOffset: baseline(font, line: line),
                .foregroundColor: level >= 4 ? Console.ink2 : Palette.head,
            ])
            if showMarks {
                for m in s.marks where m.count == 2 {
                    add(m[0], m[1], [.font: fonts.text(size, weight: 500), .foregroundColor: Palette.marker])
                }
            }
        }
        func emphasis(_ s: Span) {
            add(s.from, s.to, [.font: fonts.text(size(at: s.from), weight: weight(at: s.from, strong: inStrong(s.from)), italic: true)])
        }
        func strong(_ s: Span) {
            add(s.from, s.to, [.font: fonts.text(size(at: s.from), weight: weight(at: s.from, strong: true)), .foregroundColor: Palette.head])
        }
        func code(_ s: Span) {
            add(s.from, s.to, [.font: fonts.monospace(Console.codeSize), .foregroundColor: Palette.head, .bikoCode: true])
        }
        func linkStyle(_ a: Int, _ b: Int, url: String?) {
            var attrs: [NSAttributedString.Key: Any] = [
                .foregroundColor: Console.ink,
                .underlineStyle: NSUnderlineStyle.single.rawValue,
                .underlineColor: Palette.link,
            ]
            if let u = url.flatMap(safeURL) { attrs[.bikoURL] = u; attrs[.cursor] = NSCursor.pointingHand }
            add(a, b, attrs)
        }
        let codeFont = fonts.monospace(Console.codeSize)
        let codePara = { (indent: CGFloat) in paragraph(line: Console.codeLine, font: codeFont, indent: indent) }

        if mode == .raw {
            let mono = fonts.monospace(Console.rawSize)
            let monoBold = fonts.monospace(Console.rawSize, weight: 600)
            out.runs[0] = (full, [
                .font: mono,
                .foregroundColor: Palette.text,
                .paragraphStyle: paragraph(line: Console.rawLine, font: mono),
                .baselineOffset: baseline(mono, line: Console.rawLine),
            ])
            for s in spans {
                switch s.kind {
                case "heading":
                    add(s.from, s.to, [.font: monoBold, .foregroundColor: Palette.head])
                    for m in s.marks where m.count == 2 { add(m[0], m[1], [.font: mono, .foregroundColor: Palette.accent]) }
                case "strong": add(s.from, s.to, [.font: monoBold, .foregroundColor: Palette.head])
                case "strikethrough": add(s.from, s.to, [.strikethroughStyle: NSUnderlineStyle.single.rawValue, .foregroundColor: Palette.muted])
                case "code": add(s.from, s.to, [.foregroundColor: Palette.head])
                case "quote": add(s.from, s.to, [.foregroundColor: Palette.muted])
                case "task" where s.checked == true: add(s.from, s.to, [.foregroundColor: Palette.faint])
                default: break
                }
            }
            for s in spans where s.kind != "heading" {
                for m in s.marks where m.count == 2 {
                    add(m[0], m[1], [.font: mono, .foregroundColor: Palette.marker])
                }
            }
            return out
        }

        var blocks: [Int: BlockInfo] = [:]
        func block(at pos: Int) -> BlockInfo {
            let start = text.lineRange(for: NSRange(location: min(pos, max(0, text.length - 1)), length: 0)).location
            if let b = blocks[start] { return b }
            let b = BlockInfo()
            blocks[start] = b
            return b
        }
        func lineStart(_ pos: Int) -> Int {
            text.lineRange(for: NSRange(location: min(pos, max(0, text.length - 1)), length: 0)).location
        }
        func markers(_ s: Span, faintOnly: Bool = false) {
            let ms = s.marks.filter { $0.count == 2 }
            if faintOnly || ms.contains(where: { touches(selection, $0[0], $0[1]) }) {
                // The markers' own colour loses its contrast on code's background.
                let onCode = s.kind == "code" || s.kind == "codeblock"
                for m in ms { add(m[0], m[1], [.foregroundColor: faintOnly || onCode ? Palette.muted : Palette.marker]) }
            } else {
                for m in ms { hide(m[0], m[1]) }
                // Hidden backticks are the padding inside the background;
                // shown, they take its place.
                if s.kind == "code", ms.count == 2 {
                    add(ms[0][0], ms[0][0] + 1, [.kern: Console.codePad])
                    add(ms[1][1] - 1, ms[1][1], [.kern: Console.codePad])
                }
            }
        }
        /// Keeps markers' width but draws nothing, so an adornment can sit on top.
        func clear(_ a: Int, _ b: Int, size: CGFloat? = nil) {
            guard b > a else { return }
            out.hidden.append(r(a, b))
            var attrs: [NSAttributedString.Key: Any] = [.foregroundColor: NSColor.clear, .bikoHidden: true]
            if let size { attrs[.font] = fonts.text(size) }
            out.runs.append((r(a, b), attrs))
        }
        /// What `hide` has shrunk and nothing has sized again.
        var shrunk = IndexSet()
        func hide(_ a: Int, _ b: Int) {
            guard b > a else { return }
            out.hidden.append(r(a, b))
            out.runs.append((r(a, b), [.font: NSFont.systemFont(ofSize: 0.01), .foregroundColor: NSColor.clear, .bikoHidden: true, .kern: 0]))
            shrunk.insert(integersIn: a..<b)
        }
        func textStart(_ line: Int, _ pos: Int) {
            out.textStarts[line] = max(out.textStarts[line] ?? line, pos)
        }
        func width(_ s: String, _ font: NSFont) -> CGFloat {
            (s as NSString).size(withAttributes: [.font: font]).width
        }
        /// A line of nothing but glyphs smaller than the body's is laid out
        /// taller (see `paragraph(line:font:)`): its first character keeps
        /// the body's size, unseen, kerned back by its width.
        func bodySized(_ at: Int, kern: CGFloat = 0) {
            add(at, at + 1, [.font: bodyFont, .kern: kern - width(text.substring(with: r(at, at + 1)), bodyFont)])
            shrunk.remove(at)
        }
        /// Where a line's quote marks end, so a list item inside a quote
        /// hides only its own indentation.
        var quoteEnds: [Int: Int] = [:]
        /// The lines of hidden fences, which in a quote still draw its bar.
        var folded: Set<Int> = []
        /// Every fence's line, which is its block's padding.
        var fenceLines: Set<Int> = []
        /// A list item's marker sits in a column `Console.listMark` wide and
        /// the source's indentation is hidden, so a revealed marker hangs left
        /// of the text and the text never moves.
        func listItem(_ s: Span) {
            guard let m = s.marks.first, m.count == 2 else { return }
            let start = lineStart(s.from)
            let lineEnd = NSMaxRange(text.lineRange(for: NSRange(location: start, length: 0)))
            let b = block(at: s.from)
            b.listDepth = max(0, (s.level ?? 1) - 1)
            let indentFrom = max(start, quoteEnds[start] ?? start)
            if indentFrom < m[0], text.substring(with: r(indentFrom, m[0])).allSatisfy({ $0 == " " || $0 == "\t" }) {
                hide(indentFrom, m[0])
            }
            var glyphs = m[1]
            while glyphs > m[0], text.character(at: glyphs - 1) == 32 { glyphs -= 1 }
            var end = m[1]
            while end < lineEnd, text.character(at: end) == 32 { end += 1 }
            b.textStart = end - start
            textStart(start, end)
            let shown = touches(selection, indentFrom, end)
            let mono = fonts.monospace(13)
            switch s.kind {
            case "task":
                if s.checked == true {
                    add(end, s.to, [.foregroundColor: Palette.faint, .strikethroughStyle: NSUnderlineStyle.single.rawValue, .strikethroughColor: Console.separator])
                }
                if shown {
                    let gap: CGFloat = 6
                    add(m[0], glyphs, [.foregroundColor: Palette.marker, .font: mono])
                    add(glyphs - 1, glyphs, [.kern: gap])
                    hide(glyphs, end)
                    b.lead += width(text.substring(with: r(m[0], glyphs)), mono) + gap
                } else {
                    hide(m[0], end)
                    b.task = s.checked ?? false
                    b.taskPos = m[0] - start
                }
            case "ordered":
                // The number ends a gap short of the text, and hangs left if wide.
                let gap: CGFloat = 6
                add(m[0], glyphs, [.foregroundColor: Palette.marker])
                add(glyphs - 1, glyphs, [.kern: gap])
                hide(glyphs, end)
                b.lead += width(text.substring(with: r(m[0], glyphs)), bodyFont) + gap
            default:
                if shown {
                    // The dash where the bullet's dot was.
                    let lead = Console.listMark - 4
                    let dash = width(text.substring(with: r(m[0], glyphs)), mono)
                    add(m[0], glyphs, [.foregroundColor: Palette.marker, .font: mono])
                    add(glyphs - 1, glyphs, [.kern: lead - dash])
                    hide(glyphs, end)
                    b.lead += lead
                } else {
                    hide(m[0], end)
                    b.bullet = true
                }
            }
        }

        for s in spans {
            switch s.kind {
            case "heading":
                let h = hangingLead(s, in: text)
                // Shown while the caret is anywhere on the heading, not only on its #s.
                let shown = touches(selection, h.from, h.to)
                if let lead = h.marks.first(where: { $0.count == 2 && $0[0] == h.from }) { textStart(lineStart(h.from), lead[1]) }
                headingStyle(h, showMarks: shown)
                if !shown { markers(h) }
            case "strong":
                strong(s)
                markers(s)
            case "emphasis":
                emphasis(s)
                markers(s)
            case "strikethrough":
                add(s.from, s.to, [.strikethroughStyle: NSUnderlineStyle.single.rawValue, .foregroundColor: Palette.muted])
                markers(s)
            case "code":
                code(s)
                markers(s)
            case "link", "autolink":
                // An attachment's card is below its line, whether its source
                // shows or not, so showing it moves nothing.
                if s.kind == "link", let url = s.url, url.hasPrefix("attachment:"), let m = s.marks.first, m.count == 2 {
                    block(at: s.from).file = (url, text.substring(with: r(m[1], s.marks.last?.first ?? s.to)))
                    if !touches(selection, s.from, s.to) {
                        hide(s.from, s.to)
                        continue
                    }
                }
                if let m = s.marks.first, m.count == 2 {
                    let textFrom = s.kind == "link" ? m[1] : s.from
                    let textTo = s.kind == "link" ? (s.marks.last?.first ?? s.to) : s.to
                    linkStyle(textFrom, textTo, url: s.url)
                }
                markers(s)
            case "url":
                linkStyle(s.from, s.to, url: s.url)
            case "image":
                let url = s.url ?? ""
                let alt = s.marks.count == 2 ? r(s.marks[0][1], s.marks[1][0]) : r(s.from, s.from)
                let shown = touches(selection, s.from, s.to)
                if url.hasPrefix("attachment:") {
                    // Drawn below its line whether its source shows or not, so
                    // showing it moves nothing.
                    let b = block(at: s.from)
                    if let info = attachments(String(url.dropFirst("attachment:".count))), !info.mime.hasPrefix("image/") {
                        b.file = (url, text.substring(with: alt))
                    } else {
                        b.image = (url, text.substring(with: alt))
                    }
                    if shown {
                        add(s.from, s.to, [.foregroundColor: Palette.muted])
                    } else {
                        hide(s.from, s.to)
                    }
                } else if shown {
                    add(s.from, s.to, [.foregroundColor: Palette.muted])
                } else {
                    // Only attachments load: any other shows its alt text, or
                    // its address, in a box that fits its line.
                    var label = alt
                    if label.length == 0, s.marks.count == 2 {
                        label = text.range(of: url, range: r(s.marks[1][0], s.marks[1][1]))
                    }
                    if label.location != NSNotFound, label.length > 0 {
                        hide(s.from, label.location)
                        hide(NSMaxRange(label), s.to)
                        add(label.location, NSMaxRange(label), [.font: fonts.monospace(12), .foregroundColor: Palette.muted])
                        add(s.from, s.to, [.bikoLabel: true])
                        // The box's padding, as hidden backticks pad inline code.
                        bodySized(s.from, kern: Console.labelPad)
                        add(s.to - 1, s.to, [.kern: Console.labelPad])
                    }
                }
            case "bullet", "ordered", "task":
                listItem(s)
            case "quote":
                add(s.from, s.to, [.foregroundColor: Palette.muted])
                for (i, m) in s.marks.enumerated() where m.count == 2 {
                    let b = block(at: m[0])
                    b.quote = true
                    b.quoteFirst = i == 0
                    b.indent = max(b.indent, 26)
                    b.quoteAt = m[0] - lineStart(m[0])
                    quoteEnds[lineStart(m[0])] = max(quoteEnds[lineStart(m[0])] ?? 0, m[1])
                    textStart(lineStart(m[0]), m[1])
                    if touches(selection, m[0], m[1]) {
                        // The ">" hangs left of the text, so the text stays put.
                        let gap: CGFloat = 5
                        add(m[0], m[0] + 1, [.foregroundColor: Palette.marker, .kern: gap])
                        hide(m[0] + 1, m[1])
                        b.lead += width(text.substring(with: r(m[0], m[0] + 1)), bodyFont) + gap
                    } else {
                        hide(m[0], m[1])
                    }
                }
            case "codeblock":
                let fences = s.marks.filter { $0.count == 2 }
                let revealed = fences.contains { touches(selection, $0[0], $0[1]) }
                let ownFences = Set(fences.map { lineStart($0[0]) })
                fenceLines.formUnion(ownFences)
                var lines: [Int] = []
                // Walk by position: at the very end of a string with no final
                // newline, lineRange returns the last line again, not an empty one.
                var pos = s.from
                while pos < min(s.to, text.length) {
                    let line = text.lineRange(for: NSRange(location: pos, length: 0))
                    let end = line.location + line.length
                    guard end > pos else { break }
                    // An indented block's span starts past its first line's
                    // indent, which is as wide as the other lines'. A quote's
                    // marks before the code keep their own style.
                    let marked = max(line.location, quoteEnds[line.location] ?? 0)
                    let indent = text.substring(with: r(marked, pos)).allSatisfy { $0 == " " || $0 == "\t" }
                    add(indent ? marked : pos, min(end, s.to), [
                        .font: codeFont, .foregroundColor: Palette.text, .baselineOffset: baseline(codeFont, line: Console.codeLine),
                    ])
                    lines.append(line.location)
                    pos = end
                }
                for (i, start) in lines.enumerated() {
                    let b = block(at: start)
                    b.code = (i == 0, i == lines.count - 1)
                    b.indent = max(b.indent, Console.codeInset)
                }
                // The language goes on the first line of code, or on its fence while that shows.
                if let lang = s.lang, !lang.isEmpty, let at = revealed ? lines.first : lines.first(where: { !ownFences.contains($0) }) {
                    block(at: at).lang = lang
                }
                markers(s)
                // A fence is the box's padding, shown or hidden, so showing
                // it moves nothing. Hidden, its marks keep their width,
                // unseen: on a line of nothing but 0.01pt glyphs, TextKit
                // puts the caret on the next line.
                if !revealed {
                    folded.formUnion(ownFences)
                    for start in ownFences {
                        out.runs.append((text.lineRange(for: NSRange(location: start, length: 0)), [.paragraphStyle: paragraph(line: Console.codePadding), .baselineOffset: 0]))
                    }
                    for m in fences {
                        add(m[0], m[1], [.font: codeFont])
                        shrunk.remove(integersIn: m[0]..<m[1])
                    }
                }
            case "rule":
                if !touches(selection, s.from, s.to) {
                    clear(s.from, s.to)
                    block(at: s.from).rule = true
                } else {
                    markers(s, faintOnly: true)
                }
            case "table":
                // The source shows for a selection that ends inside the
                // table, as find and undo leave one, and for as long as the
                // selection stays on a table asked to show it.
                let first = lineStart(s.from)
                let inside = selection.contains { r in [r.location, NSMaxRange(r)].contains { $0 > first && $0 < s.to } }
                let source = inside || (tables.revealed.contains(first) && touches(selection, first, s.to))
                let edit = tables.editing.flatMap { $0.from == first ? $0 : nil }
                if !source,
                   let grid = TableGrid(text: text, from: s.from, to: s.to, width: tableWidth ?? Console.column - 10, editing: edit?.cell, frozen: edit?.columns) {
                    // The grid on the first line, which is as tall; the rest
                    // of the source takes no room.
                    out.grids.append(first..<s.to)
                    block(at: first).table = grid
                    var pos = NSMaxRange(text.lineRange(for: NSRange(location: first, length: 0)))
                    while pos < s.to {
                        let line = text.lineRange(for: NSRange(location: pos, length: 0))
                        guard NSMaxRange(line) > pos else { break }
                        out.runs.append((line, [.paragraphStyle: paragraph(line: 0.5), .baselineOffset: 0]))
                        pos = NSMaxRange(line)
                    }
                } else {
                    if source { out.revealed.insert(first) }
                    add(s.from, s.to, [.font: codeFont, .paragraphStyle: codePara(0), .baselineOffset: baseline(codeFont, line: Console.codeLine)])
                }
            default:
                break
            }
        }

        // A line of nothing but hidden markers (an empty list item, quote
        // line or heading; an attachment's source) has no glyph to take back
        // the room `paragraph(line:font:)` leaves for its font's descent, so
        // its block sets it without. A glyph kept full-sized, as `bodySized`
        // does, would take a click past the line's end into its markers.
        var bare: Set<Int> = []
        var pos = 0
        while pos < text.length {
            let line = text.lineRange(for: NSRange(location: pos, length: 0))
            guard NSMaxRange(line) > pos else { break }
            var end = NSMaxRange(line)
            while end > line.location, [10, 13].contains(text.character(at: end - 1)) { end -= 1 }
            if end > line.location, shrunk.contains(integersIn: line.location..<end) {
                bare.insert(line.location)
                _ = block(at: line.location)
            }
            pos = NSMaxRange(line)
        }

        // A grid's source hides after everything else, so the styles of
        // what's in its cells don't show through.
        for g in out.grids {
            out.runs.append((r(g.lowerBound, g.upperBound), [
                .font: NSFont.systemFont(ofSize: 0.01), .foregroundColor: NSColor.clear, .bikoHidden: true, .kern: 0,
                .strikethroughStyle: 0, .underlineStyle: 0, .bikoCode: false,
            ]))
        }

        // In document order: a Dictionary's order changes from one launch to the next.
        for (start, b) in blocks.sorted(by: { $0.key < $1.key }) {
            let line = text.lineRange(for: NSRange(location: start, length: 0))
            let p: NSMutableParagraphStyle
            if folded.contains(start) {
                out.runs.append((line, [.bikoBlock: b]))
                continue
            }
            if let table = b.table {
                p = NSMutableParagraphStyle()
                p.minimumLineHeight = table.height
                p.maximumLineHeight = table.height
                out.runs.append((line, [.bikoBlock: b, .paragraphStyle: p, .baselineOffset: 0]))
                continue
            }
            if let code = b.code {
                let fence = fenceLines.contains(start)
                p = paragraph(line: Console.codeLine, font: codeFont, before: code.first && !fence ? Console.codePadding : 0, after: code.last && !fence ? Console.codePadding : 0, indent: b.indent)
                p.tailIndent -= Console.codeInset
                // The language sits at the end of the first line, which wraps short of it.
                if let lang = b.lang { p.tailIndent -= codeLabel(lang).size().width + Console.codeInset }
            } else if let h = headingLines[start] {
                p = paragraph(line: h.line, font: bare.contains(start) ? nil : h.font, before: h.before, after: h.after, indent: b.indent)
                b.lead += h.lead
            } else {
                p = paragraph(line: Console.line, font: bare.contains(start) ? nil : bodyFont, indent: b.indent)
            }
            // The text starts past the list's marker columns; what shows
            // before it on the first line hangs left of that.
            let textX = Console.hang + b.indent + (b.listDepth.map { CGFloat($0 + 1) * Console.listMark } ?? 0)
            p.headIndent = textX
            p.firstLineHeadIndent = textX - b.lead
            // Room below the source line for its image, or its file card.
            if b.image != nil { p.paragraphSpacing += 220 }
            if b.file != nil { p.paragraphSpacing += FileCard.below }
            out.runs.append((line, [.bikoBlock: b, .paragraphStyle: p]))
        }
        return out
    }
}
