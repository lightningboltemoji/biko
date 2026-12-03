// A GFM table in the rendered view: a grid drawn in place of its source while
// no selection touches it (spec/markdown.md §4), as the web's TableWidget and
// `.cm-md-table` draw it. The Styler reserves its height on the table's first
// line and hides the source; that line's BlockFragment draws the grid.

import AppKit

public struct TableGrid: Equatable {
    /// Cells by row, the header first, inline markdown removed. Every row has
    /// the header's number of cells, as GFM reads it.
    public var rows: [[String]]
    public var align: [NSTextAlignment]
    /// The width it was measured at, its columns' widths and its rows' heights there.
    public var width: CGFloat
    public var columns: [CGFloat] = []
    public var heights: [CGFloat] = []

    /// How tall it is at `width`, with its margin above and below.
    public var height: CGFloat { heights.reduce(0, +) + 2 * Self.margin }

    // As `.cm-md-table` in styles.css.
    static let margin: CGFloat = 4
    static let gap: CGFloat = 16
    static let padding: (header: (top: CGFloat, bottom: CGFloat), body: (top: CGFloat, bottom: CGFloat)) = ((6, 8), (8, 8))
    static var headerFont: NSFont { Console.mono(11, weight: 500) }
    static var cellFont: NSFont { Console.sans(13.5) }
    static let cellLine: CGFloat = 13.5 * 1.4

    /// The table in `text[from..<to]`, measured at `width`, or nil if it
    /// isn't one this can draw: one inside a quote or a list keeps its source.
    public init?(text: NSString, from: Int, to: Int, width: CGFloat) {
        let start = text.lineRange(for: NSRange(location: from, length: 0)).location
        guard start == from || text.substring(with: NSRange(location: start, length: from - start)).allSatisfy({ $0 == " " }) else { return nil }
        var lines: [String] = []
        text.substring(with: NSRange(location: start, length: max(0, to - start))).enumerateLines { line, _ in lines.append(line) }
        guard lines.count >= 2 else { return nil }
        let header = Self.cells(lines[0])
        let n = header.count
        align = Self.cells(lines[1]).map { c in
            switch (c.hasPrefix(":"), c.hasSuffix(":")) {
            case (true, true): .center
            case (false, true): .right
            default: .left
            }
        }
        align += Array(repeating: .left, count: max(0, n - align.count))
        rows = ([header] + lines.dropFirst(2).map(Self.cells)).map { row in
            (0..<n).map { $0 < row.count ? Self.stripInline(row[$0]) : "" }
        }
        self.width = width
        (columns, heights) = layout(width)
    }

    /// A row's cells: split on unescaped pipes, less the outer ones.
    static func cells(_ line: String) -> [String] {
        var t = Substring(line.trimmingCharacters(in: .whitespaces))
        if t.hasPrefix("|") { t = t.dropFirst() }
        if t.hasSuffix("|") && !t.hasSuffix("\\|") { t = t.dropLast() }
        var out: [String] = []
        var cur = ""
        var i = t.startIndex
        while i < t.endIndex {
            let c = t[i]
            let next = t.index(after: i)
            if c == "\\", next < t.endIndex, t[next] == "|" {
                cur.append("|")
                i = t.index(after: next)
                continue
            }
            if c == "|" {
                out.append(cur.trimmingCharacters(in: .whitespaces))
                cur = ""
            } else {
                cur.append(c)
            }
            i = next
        }
        out.append(cur.trimmingCharacters(in: .whitespaces))
        return out
    }

    private static let inline: [(NSRegularExpression, String)] = [
        (#"!\[([^\]]*)\]\([^)]*\)"#, "$1"),
        (#"\[([^\]]*)\]\([^)]*\)"#, "$1"),
        (#"(\*\*|__)(.+?)\1"#, "$2"),
        (#"(\*|_)(.+?)\1"#, "$2"),
        (#"~~(.+?)~~"#, "$1"),
        (#"`([^`]*)`"#, "$1"),
        (#"\\([\\`*_{}\[\]()#+\-.!|~])"#, "$1"),
    ].map { (try! NSRegularExpression(pattern: $0.0), $0.1) }

    /// Inline markdown removed, as the web's `stripInline` does it.
    static func stripInline(_ s: String) -> String {
        var out = s
        for (re, template) in inline {
            out = re.stringByReplacingMatches(in: out, range: NSRange(location: 0, length: (out as NSString).length), withTemplate: template)
        }
        return out.trimmingCharacters(in: .whitespaces)
    }

    /// A cell's text in its type: the header in small mono capitals.
    static func cell(_ s: String, header: Bool, align: NSTextAlignment) -> NSAttributedString {
        let font = header ? headerFont : cellFont
        let p = NSMutableParagraphStyle()
        p.alignment = align
        p.lineBreakMode = .byWordWrapping
        if !header { p.lineSpacing = max(0, cellLine - (font.ascender - font.descender + font.leading)) }
        return NSAttributedString(string: header ? s.uppercased() : s, attributes: [
            .font: font,
            .kern: header ? 0.06 * 11 : 0,
            .foregroundColor: header ? Console.muted : Console.bodyInk,
            .paragraphStyle: p,
        ])
    }

    private static let drawing: NSString.DrawingOptions = [.usesLineFragmentOrigin, .usesFontLeading]

    /// Columns as a table set `width: 100%` gets them: each as wide as its
    /// widest cell, any room left shared out in proportion; when that's too
    /// wide, each keeps its longest word and the rest of the room goes where
    /// the cells have most to wrap. Each column ends in a gap.
    func layout(_ width: CGFloat) -> (columns: [CGFloat], heights: [CGFloat]) {
        let n = align.count
        guard n > 0 else { return ([], []) }
        var most = [CGFloat](repeating: Self.gap, count: n)
        var least = most
        for (i, row) in rows.enumerated() {
            for (j, s) in row.enumerated() {
                let cell = Self.cell(s, header: i == 0, align: .left)
                most[j] = max(most[j], ceil(cell.size().width) + Self.gap)
                let words = s.split(whereSeparator: \.isWhitespace).map { Self.cell(String($0), header: i == 0, align: .left).size().width }
                least[j] = max(least[j], ceil(words.max() ?? 0) + Self.gap)
            }
        }
        let sumMost = most.reduce(0, +), sumLeast = least.reduce(0, +)
        let columns: [CGFloat]
        if sumMost <= width {
            columns = most.map { $0 + (width - sumMost) * $0 / sumMost }
        } else if sumLeast >= width {
            columns = least.map { $0 * width / sumLeast }
        } else {
            columns = zip(least, most).map { lo, hi in lo + (hi - lo) * (width - sumLeast) / (sumMost - sumLeast) }
        }
        let heights = rows.enumerated().map { i, row in
            let pad = i == 0 ? Self.padding.header : Self.padding.body
            let text = row.enumerated().map { j, s in
                ceil(Self.cell(s, header: i == 0, align: align[j])
                    .boundingRect(with: CGSize(width: max(1, columns[j] - Self.gap), height: .greatestFiniteMagnitude), options: Self.drawing).height)
            }.max() ?? 0
            return pad.top + text + pad.bottom + 1
        }
        return (columns, heights)
    }

    /// Draws the grid with its top-left at `origin`, in a flipped context.
    func draw(at origin: CGPoint, width: CGFloat) {
        // Measured at another width (a resize the restyle hasn't caught up with).
        let (columns, heights) = abs(width - self.width) < 0.5 ? (self.columns, self.heights) : layout(width)
        var y = origin.y + Self.margin
        for (i, row) in rows.enumerated() {
            let pad = i == 0 ? Self.padding.header : Self.padding.body
            var x = origin.x
            for (j, s) in row.enumerated() where j < columns.count {
                let rect = CGRect(x: x, y: y + pad.top, width: max(1, columns[j] - Self.gap), height: heights[i] - pad.top)
                Self.cell(s, header: i == 0, align: align[j]).draw(with: rect, options: Self.drawing)
                x += columns[j]
            }
            y += heights[i]
            (i == 0 ? Console.rule : Console.press).setFill()
            NSBezierPath(rect: CGRect(x: origin.x, y: y - 1, width: width, height: 1)).fill()
        }
    }
}
