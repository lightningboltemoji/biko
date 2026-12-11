// A GFM table in the rendered view: a grid drawn in place of its source,
// which stays a grid while TableEditor edits it, as the web's GridView does.
// The Styler reserves its height on the table's first line and hides the
// source; that line's BlockFragment draws the grid. biko-core reads the
// table: each cell's markdown, and the runs it shows.

import AppKit
import BikoCore

public struct TableRun: Codable, Equatable, Sendable {
    public var text: String
    public var at: Int
    public var strong: Bool?
    public var emphasis: Bool?
    public var strike: Bool?
    public var code: Bool?
    public var link: Bool?
}

public struct TableCell: Codable, Equatable, Sendable {
    /// Its markdown, as a cell editor shows it.
    public var text: String
    /// Where that markdown is in the table's source (UTF-16).
    public var from: Int
    public var to: Int
    public var runs: [TableRun]
}

public struct TableModel: Codable, Equatable, Sendable {
    public var align: [String?]
    /// The header first; every row has a cell per column.
    public var rows: [[TableCell]]

    /// The table in `source` (its lines, from the first's start), as biko-core reads it.
    public static func parse(_ source: String) -> TableModel? {
        mdTable(source: source).flatMap { decodeJSON(TableModel.self, $0) }
    }
}

public struct TableGrid: Equatable {
    public var model: TableModel
    public var align: [NSTextAlignment]
    /// The cell being edited: its editor draws it, and its markdown sizes its row.
    public var editing: GridCell?
    /// The width it was measured at, its columns' widths and its rows' heights there.
    public var width: CGFloat
    public var columns: [CGFloat] = []
    public var heights: [CGFloat] = []

    public var height: CGFloat { heights.reduce(0, +) + 2 * Self.margin }

    /// What each cell shows, by row.
    public var shown: [[String]] { model.rows.map { $0.map { $0.runs.map(\.text).joined() } } }

    // As `.cm-md-table` in styles.css.
    static let margin: CGFloat = 4
    static let gap: CGFloat = 16
    static let padding: (header: (top: CGFloat, bottom: CGFloat), body: (top: CGFloat, bottom: CGFloat)) = ((6, 8), (8, 8))
    static func font(header: Bool, strong: Bool = false, emphasis: Bool = false, code: Bool = false) -> NSFont {
        if header { return Console.mono(11, weight: strong ? 600 : 500) }
        if code { return Console.mono(12.5) }
        return Console.sans(13.5, weight: strong ? 600 : 400, italic: emphasis)
    }
    static let cellLine: CGFloat = 13.5 * 1.4

    /// The table in `text[from..<to]`, measured at `width`, or nil if it
    /// isn't one this can draw: one inside a quote or a list keeps its source.
    /// While a cell is edited its columns keep the widths in `frozen`.
    public init?(text: NSString, from: Int, to: Int, width: CGFloat, editing: GridCell? = nil, frozen: [CGFloat]? = nil) {
        let start = text.lineRange(for: NSRange(location: from, length: 0)).location
        guard start == from || text.substring(with: NSRange(location: start, length: from - start)).allSatisfy({ $0 == " " }),
              let model = TableModel.parse(text.substring(with: NSRange(location: start, length: max(0, to - start))))
        else { return nil }
        self.model = model
        align = model.align.map { a in
            switch a {
            case "center": .center
            case "right": .right
            default: .left
            }
        }
        self.editing = editing.flatMap { model.rows.indices.contains($0.row) && model.align.indices.contains($0.col) ? $0 : nil }
        self.width = width
        (columns, heights) = layout(width, frozen: frozen)
    }

    /// A cell as it's drawn: its runs, styled, a header's in capitals.
    static func cell(_ c: TableCell, header: Bool, align: NSTextAlignment) -> NSAttributedString {
        let out = NSMutableAttributedString()
        var indent: CGFloat = 0
        for r in c.runs {
            var attrs: [NSAttributedString.Key: Any] = [
                .font: font(header: header, strong: r.strong == true, emphasis: r.emphasis == true, code: r.code == true),
                .kern: header ? 0.06 * 11 : 0,
                .foregroundColor: header ? Console.muted : (r.strong == true || r.code == true ? Console.head : Console.bodyInk),
            ]
            if r.strike == true {
                attrs[.strikethroughStyle] = NSUnderlineStyle.single.rawValue
                attrs[.foregroundColor] = Console.muted
            }
            if r.link == true {
                attrs[.underlineStyle] = NSUnderlineStyle.single.rawValue
                attrs[.underlineColor] = Palette.link
            }
            if r.code == true {
                attrs[.bikoCode] = true
                if out.length == 0 { indent = Console.codePad } else { pad(out) }
            }
            out.append(NSAttributedString(string: header ? r.text.uppercased() : r.text, attributes: attrs))
            if r.code == true { pad(out) }
        }
        let p = paragraph(header: header, align: align)
        p.firstLineHeadIndent = indent
        out.addAttribute(.paragraphStyle, value: p, range: NSRange(location: 0, length: out.length))
        return out
    }

    /// On one line, with the indent that size() leaves out.
    static func width(_ s: NSAttributedString) -> CGFloat {
        guard s.length > 0 else { return 0 }
        let p = s.attribute(.paragraphStyle, at: 0, effectiveRange: nil) as? NSParagraphStyle
        return s.size().width + (p?.firstLineHeadIndent ?? 0)
    }

    /// Room after the last character, for the edge of inline code's background.
    private static func pad(_ s: NSMutableAttributedString) {
        guard s.length > 0 else { return }
        let last = (s.string as NSString).rangeOfComposedCharacterSequence(at: s.length - 1)
        let kern = s.attribute(.kern, at: last.location, effectiveRange: nil) as? CGFloat ?? 0
        s.addAttribute(.kern, value: kern + Console.codePad, range: last)
    }

    /// A cell's markdown as its editor shows it: plain, in its face.
    public static func raw(_ text: String, header: Bool, align: NSTextAlignment) -> NSAttributedString {
        NSAttributedString(string: text, attributes: editorAttributes(header: header, align: align))
    }

    public static func editorAttributes(header: Bool, align: NSTextAlignment) -> [NSAttributedString.Key: Any] {
        [
            .font: font(header: header),
            .kern: header ? 0.06 * 11 : 0,
            .foregroundColor: Console.ink,
            .paragraphStyle: paragraph(header: header, align: align),
        ]
    }

    static func paragraph(header: Bool, align: NSTextAlignment) -> NSMutableParagraphStyle {
        let p = NSMutableParagraphStyle()
        p.alignment = align
        p.lineBreakMode = .byWordWrapping
        if !header {
            let f = font(header: false)
            p.lineSpacing = max(0, cellLine - (f.ascender - f.descender + f.leading))
        }
        return p
    }

    /// One line of a cell, so an empty one is as tall as a filled one.
    static func lineHeight(header: Bool) -> CGFloat {
        let f = font(header: header)
        return ceil(header ? f.ascender - f.descender + f.leading : cellLine)
    }

    private static let drawing: NSString.DrawingOptions = [.usesLineFragmentOrigin, .usesFontLeading]

    func content(_ i: Int, _ j: Int) -> NSAttributedString {
        let c = model.rows[i][j]
        if editing?.row == i && editing?.col == j { return Self.raw(c.text, header: i == 0, align: align[j]) }
        return Self.cell(c, header: i == 0, align: align[j])
    }

    /// Columns as a table set `width: 100%` gets them: each as wide as its
    /// widest cell, any room left shared out in proportion; when that's too
    /// wide, each keeps its longest word and the rest of the room goes where
    /// the cells have most to wrap. Each column ends in a gap.
    func layout(_ width: CGFloat, frozen: [CGFloat]? = nil) -> (columns: [CGFloat], heights: [CGFloat]) {
        let n = align.count
        guard n > 0 else { return ([], []) }
        var columns: [CGFloat]
        if let frozen, frozen.count == n, frozen.reduce(0, +) > 0 {
            let sum = frozen.reduce(0, +)
            columns = frozen.map { $0 * width / sum }
        } else {
            var most = [CGFloat](repeating: Self.gap, count: n)
            var least = most
            for i in model.rows.indices {
                for j in 0..<n {
                    let cell = content(i, j)
                    most[j] = max(most[j], ceil(Self.width(cell)) + Self.gap)
                    var longest: CGFloat = 0
                    (cell.string as NSString).enumerateSubstrings(in: NSRange(location: 0, length: cell.length), options: .byWords) { _, r, _, _ in
                        longest = max(longest, Self.width(cell.attributedSubstring(from: r)))
                    }
                    least[j] = max(least[j], ceil(longest) + Self.gap)
                }
            }
            let sumMost = most.reduce(0, +), sumLeast = least.reduce(0, +)
            if sumMost <= width {
                columns = most.map { $0 + (width - sumMost) * $0 / sumMost }
            } else if sumLeast >= width {
                columns = least.map { $0 * width / sumLeast }
            } else {
                columns = zip(least, most).map { lo, hi in lo + (hi - lo) * (width - sumLeast) / (sumMost - sumLeast) }
            }
        }
        let heights = model.rows.indices.map { i in
            let pad = i == 0 ? Self.padding.header : Self.padding.body
            let text = (0..<n).map { j in
                ceil(content(i, j).boundingRect(with: CGSize(width: max(1, columns[j] - Self.gap), height: .greatestFiniteMagnitude), options: Self.drawing).height)
            }.max() ?? 0
            return pad.top + max(text, Self.lineHeight(header: i == 0)) + pad.bottom + 1
        }
        return (columns, heights)
    }

    /// Measured again at `width` if it was measured at another (a resize the
    /// restyle hasn't caught up with).
    func measured(_ width: CGFloat) -> (columns: [CGFloat], heights: [CGFloat]) {
        abs(width - self.width) < 0.5 ? (columns, heights) : layout(width, frozen: editing != nil ? columns : nil)
    }

    /// A row's band, from the grid's top-left.
    public func rowRect(_ i: Int) -> CGRect {
        let y = Self.margin + heights.prefix(i).reduce(0, +)
        return CGRect(x: 0, y: y, width: width, height: heights.indices.contains(i) ? heights[i] : 0)
    }

    /// A column's band, from the grid's top-left, its gap included.
    public func columnRect(_ j: Int) -> CGRect {
        CGRect(x: columns.prefix(j).reduce(0, +), y: Self.margin, width: columns.indices.contains(j) ? columns[j] : 0, height: heights.reduce(0, +))
    }

    /// Where a cell's text goes, from the grid's top-left.
    public func textRect(_ i: Int, _ j: Int) -> CGRect {
        let pad = i == 0 ? Self.padding.header : Self.padding.body
        let r = rowRect(i), c = columnRect(j)
        return CGRect(x: c.minX, y: r.minY + pad.top, width: max(1, c.width - Self.gap), height: max(1, r.height - pad.top - pad.bottom - 1))
    }

    /// The cell under a point from the grid's top-left.
    public func cell(at p: CGPoint) -> GridCell? {
        guard p.x >= 0, p.x < width, p.y >= Self.margin, p.y < height - Self.margin else { return nil }
        var y = Self.margin
        guard let i = heights.indices.first(where: { y += heights[$0]; return p.y < y }) else { return nil }
        var x: CGFloat = 0
        guard let j = columns.indices.first(where: { x += columns[$0]; return p.x < x }) else { return nil }
        return GridCell(row: i, col: j)
    }

    /// A cell's text laid out as drawing it does. The layout manager doesn't
    /// keep the storage.
    private static func laidOut(_ text: NSAttributedString, width: CGFloat) -> (NSTextStorage, NSLayoutManager, NSTextContainer) {
        let storage = NSTextStorage(attributedString: text)
        let layout = NSLayoutManager()
        let container = NSTextContainer(size: CGSize(width: width, height: .greatestFiniteMagnitude))
        container.lineFragmentPadding = 0
        layout.addTextContainer(container)
        storage.addLayoutManager(layout)
        // usedRect(for:) doesn't lay anything out itself.
        layout.ensureLayout(for: container)
        return (storage, layout, container)
    }

    /// Where in a cell's markdown a point lands, near enough: by the run it
    /// hits and how far into it. Nil past the text.
    public func offset(at p: CGPoint, in c: GridCell) -> Int? {
        let shown = Self.cell(model.rows[c.row][c.col], header: c.row == 0, align: align[c.col])
        let rect = textRect(c.row, c.col)
        let (storage, layout, container) = Self.laidOut(shown, width: rect.width)
        defer { withExtendedLifetime(storage) {} }
        var fraction: CGFloat = 0
        let local = CGPoint(x: p.x - rect.minX, y: p.y - rect.minY)
        let used = layout.usedRect(for: container)
        guard used.contains(CGPoint(x: min(max(local.x, used.minX), used.maxX - 0.5), y: local.y)) else { return nil }
        let i = layout.characterIndex(for: local, in: container, fractionOfDistanceBetweenInsertionPoints: &fraction)
        let at = i + (fraction > 0.5 ? 1 : 0)
        // Its run, and how far into it.
        var start = 0
        for r in model.rows[c.row][c.col].runs {
            let n = (r.text as NSString).length
            if at <= start + n { return r.at + (at - start) }
            start += n
        }
        return nil
    }

    private static func fillCode(behind text: NSAttributedString, in rect: CGRect, font: NSFont) {
        guard let ctx = NSGraphicsContext.current?.cgContext else { return }
        let (storage, layout, container) = laidOut(text, width: rect.width)
        storage.enumerateAttribute(.bikoCode, in: NSRange(location: 0, length: storage.length)) { on, r, _ in
            guard on as? Bool == true else { return }
            let code = layout.glyphRange(forCharacterRange: r, actualCharacterRange: nil)
            layout.enumerateLineFragments(forGlyphRange: code) { line, used, _, glyphs, _ in
                let part = NSIntersectionRange(code, glyphs)
                let starts = part.location == code.location, ends = NSMaxRange(part) == NSMaxRange(code)
                let first = layout.location(forGlyphAt: part.location)
                let end = NSMaxRange(part) < NSMaxRange(glyphs) ? line.minX + layout.location(forGlyphAt: NSMaxRange(part)).x : used.maxX
                fillInlineCode(
                    from: rect.minX + line.minX + first.x - (starts ? Console.codePad : 0), to: rect.minX + end,
                    baseline: rect.minY + line.minY + first.y, font: font, starts: starts, ends: ends, in: ctx
                )
            }
        }
    }

    /// Draws the grid with its top-left at `origin`, in a flipped context.
    func draw(at origin: CGPoint, width: CGFloat) {
        let (columns, heights) = measured(width)
        var y = origin.y + Self.margin
        var mark: CGRect?
        for i in model.rows.indices {
            let pad = i == 0 ? Self.padding.header : Self.padding.body
            var x = origin.x
            for j in model.rows[i].indices where j < columns.count {
                let rect = CGRect(x: x, y: y + pad.top, width: max(1, columns[j] - Self.gap), height: heights[i] - pad.top)
                // Its editor draws the cell being edited; a line in the accent marks it.
                if editing?.row == i && editing?.col == j {
                    mark = CGRect(x: x, y: y + heights[i] - 2, width: columns[j], height: 2)
                } else {
                    let text = Self.cell(model.rows[i][j], header: i == 0, align: align[j])
                    if model.rows[i][j].runs.contains(where: { $0.code == true }) {
                        Self.fillCode(behind: text, in: rect, font: Self.font(header: i == 0, code: true))
                    }
                    text.draw(with: rect, options: Self.drawing)
                }
                x += columns[j]
            }
            y += heights[i]
            (i == 0 ? Console.rule : Console.press).setFill()
            NSBezierPath(rect: CGRect(x: origin.x, y: y - 1, width: width, height: 1)).fill()
        }
        if let mark {
            Console.accent.setFill()
            NSBezierPath(rect: mark).fill()
        }
    }
}

public struct GridCell: Equatable, Hashable, Sendable {
    public var row: Int
    public var col: Int
    public init(row: Int, col: Int) {
        self.row = row
        self.col = col
    }
}
