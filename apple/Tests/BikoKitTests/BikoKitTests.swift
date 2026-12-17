import AppKit
import Foundation
import XCTest
@testable import BikoKit

/// Lays a note out with the editor's own fragments.
private final class Fragments: NSObject, NSTextLayoutManagerDelegate {
    func textLayoutManager(_ m: NSTextLayoutManager, textLayoutFragmentFor location: NSTextLocation, in element: NSTextElement) -> NSTextLayoutFragment {
        BlockFragment.make(for: element) { _ in nil }
    }
}

final class MarkdownTests: XCTestCase {
    struct Fixture: Decodable {
        let name: String
        let text: String
        let spans: [Span]
    }

    func testSharedFixtures() throws {
        let url = URL(fileURLWithPath: #filePath)
            .deletingLastPathComponent().deletingLastPathComponent().deletingLastPathComponent().deletingLastPathComponent()
            .appendingPathComponent("spec/fixtures/markdown.json")
        let fixtures = try JSONDecoder().decode([Fixture].self, from: Data(contentsOf: url))
        XCTAssertGreaterThan(fixtures.count, 20)
        let order = ["heading", "emphasis", "strong", "strikethrough", "code", "link", "image", "autolink", "bullet", "ordered", "task", "quote", "codeblock", "rule", "table"]
        for f in fixtures {
            let want = f.spans.sorted { ($0.from, order.firstIndex(of: $0.kind) ?? 0) < ($1.from, order.firstIndex(of: $1.kind) ?? 0) }
            XCTAssertEqual(Styler.spans(f.text), want, f.name)
        }
    }

    func testRevealRule() {
        let text = "Some **bold** text" as NSString
        let spans = Styler.spans(text as String)
        // Caret far away: both ** runs hidden.
        let away = Styler.style(text: text, spans: spans, selection: [NSRange(location: 0, length: 0)], mode: .rendered)
        XCTAssertEqual(away.hidden, [NSRange(location: 5, length: 2), NSRange(location: 11, length: 2)])
        // Caret touching the closing marker's edge: markers show.
        let touching = Styler.style(text: text, spans: spans, selection: [NSRange(location: 13, length: 0)], mode: .rendered)
        XCTAssertTrue(touching.hidden.isEmpty)
        // Inside the word but not at an edge: hidden.
        let inside = Styler.style(text: text, spans: spans, selection: [NSRange(location: 9, length: 0)], mode: .rendered)
        XCTAssertEqual(inside.hidden.count, 2)
        XCTAssertTrue(Styler.style(text: text, spans: spans, selection: [], mode: .raw).hidden.isEmpty)
    }

    func testHeadingMarkerRevealsWhileCaretIsOnTheHeading() {
        let text = "## Title\n\nBody" as NSString
        let spans = Styler.spans(text as String)
        let at = { (pos: Int) in Styler.style(text: text, spans: spans, selection: [NSRange(location: pos, length: 0)], mode: .rendered) }
        // Anywhere on the heading, its #s show, at the heading's size.
        XCTAssertTrue(at(3).hidden.isEmpty)
        XCTAssertTrue(at(8).hidden.isEmpty)
        let mark = at(8).runs.last { $0.0 == NSRange(location: 0, length: 3) }
        XCTAssertEqual((mark?.1[.font] as? NSFont)?.pointSize, Console.headingSizes[2])
        // Off it, they hide.
        XCTAssertEqual(at(12).hidden, [NSRange(location: 0, length: 3)])
    }

    func testTextStartsPastLineMarkers() {
        let text = "# T\n\n- a\n  - b\n- [ ] c\n10. d\n> e\n> - f\n\n```\n- g\n```\n\nh" as NSString
        let starts = Styler.style(text: text, spans: Styler.spans(text as String), selection: [], mode: .rendered).textStarts
        let at = { (line: String) in text.range(of: line).location }
        XCTAssertEqual(starts[0], 2)
        XCTAssertEqual(starts[at("- a")], at("a\n"))
        XCTAssertEqual(starts[at("  - b")], at("b\n"))
        XCTAssertEqual(starts[at("- [ ] c")], at("c\n"))
        XCTAssertEqual(starts[at("10. d")], at("d\n"))
        XCTAssertEqual(starts[at("> e")], at("e\n"))
        XCTAssertEqual(starts[at("> - f")], at("f\n"))
        XCTAssertNil(starts[at("- g")], "inside code")
        XCTAssertNil(starts[at("h")])
    }

    func testCaretStopsOnLineMarkers() {
        func check(_ before: String, _ motion: CaretMotion?, _ to: String, _ want: String, line: UInt = #line) {
            let text = before.replacingOccurrences(of: "|", with: "") as NSString
            let old = (before as NSString).range(of: "|").location
            let pos = (to as NSString).range(of: "|").location
            let styled = Styler.style(text: text, spans: Styler.spans(text as String), selection: [NSRange(location: old, length: 0)], mode: .rendered)
            let stops = CaretStops(hidden: styled.hidden, textStarts: styled.textStarts)
            let got = stops.place(pos, from: old, motion: motion, in: text)
            XCTAssertEqual(text.replacingCharacters(in: NSRange(location: got, length: 0), with: "|"), want, line: line)
        }
        // Up and Down land on the text, wherever TextKit put them on the markers.
        check("- a\n- |b", .vertical, "|- a\n- b", "- |a\n- b")
        check("- a\n- |b", .vertical, "-| a\n- b", "- |a\n- b")
        check("> |a\n> b", .vertical, "> a\n|> b", "> a\n> |b")
        check("|p\n  - b", .vertical, "p\n|  - b", "p\n  - |b")
        // The start of the line stops at the text first.
        check("- a|b", .lineStart, "|- ab", "- |ab")
        check("- |ab", .lineStart, "|- ab", "|- ab")
        // Left and Right step over a marker's edges and its spaces.
        check("- |ab", nil, "-| ab", "|- ab")
        check("|- ab", nil, "-| ab", "- |ab")
        check("  - |ab", nil, "  -| ab", "|  - ab")
        check("- [ ] |ab", nil, "- [ ]| ab", "|- [ ] ab")
        check("10. |ab", nil, "10.| ab", "10|. ab")
        check("> |ab", nil, ">| ab", "|> ab")
        // Elsewhere, only hidden markers are stepped over.
        check("|x **b**", nil, "x *|*b**", "x **|b**")
        check("a\nb|c", .vertical, "a|\nbc", "a|\nbc")
    }

    /// Every prefix of a document is a state someone types through, and the
    /// end of the text is where line walks go wrong (an unclosed fence with
    /// no final newline can loop forever).
    func testStylesEveryPrefix() {
        let doc = "# T\n\n- a\n- [x] b\n\n> q\n\n```swift\nlet x = 1\n```\n\n---\n\n![i](attachment:x) and **b** `c`\n\n| a | b |\n|---|---|\n| 1 | 2 |\n"
        let ns = doc as NSString
        for n in 0...ns.length {
            let text = ns.substring(to: n) as NSString
            let spans = Styler.spans(text as String)
            for sel in [0, n] {
                for mode in [ViewMode.rendered, .raw] {
                    _ = Styler.style(text: text, spans: spans, selection: [NSRange(location: sel, length: 0)], mode: mode)
                }
            }
        }
        // An unclosed fence: the box runs from the fence, folded or shown, through the code.
        let open = "```\nlet x = 1" as NSString
        let blocks = { (sel: [NSRange]) in
            Styler.style(text: open, spans: Styler.spans(open as String), selection: sel, mode: .rendered)
                .runs.compactMap { $0.1[.bikoBlock] as? BlockInfo }
        }
        let hidden = blocks([])
        XCTAssertEqual(hidden.count, 2)
        XCTAssertTrue(hidden.first?.code ?? (false, false) == (true, false) && hidden.last?.code ?? (false, false) == (false, true))
        let shown = blocks([NSRange(location: 1, length: 0)])
        XCTAssertEqual(shown.count, 2)
        XCTAssertTrue(shown.allSatisfy { $0.code != nil })
    }

    func testListTextStaysPutWhenMarkersShow() {
        func textX(_ doc: String, caret: Int?, at index: Int) -> CGFloat {
            let storage = NSTextStorage(string: doc)
            let sel = caret.map { [NSRange(location: $0, length: 0)] } ?? []
            Styler.style(text: doc as NSString, spans: Styler.spans(doc), selection: sel, mode: .rendered).apply(to: storage)
            let lm = NSLayoutManager()
            let tc = NSTextContainer(size: CGSize(width: 2000, height: 10000))
            tc.lineFragmentPadding = 0
            lm.addTextContainer(tc)
            storage.addLayoutManager(lm)
            lm.ensureLayout(for: tc)
            let g = lm.glyphIndexForCharacter(at: index)
            return lm.lineFragmentRect(forGlyphAt: g, effectiveRange: nil).minX + lm.location(forGlyphAt: g).x
        }
        for doc in ["- milk", "* milk", "+ milk", "- [ ] milk", "- [x] milk", "1. milk", "10. milk", "-   milk"] {
            let i = (doc as NSString).range(of: "milk").location
            let hidden = textX(doc, caret: nil, at: i)
            XCTAssertEqual(hidden, Console.hang + Console.listMark, accuracy: 0.5, doc)
            XCTAssertEqual(textX(doc, caret: 0, at: i), hidden, accuracy: 0.5, "\(doc), marker shown")
            XCTAssertEqual(textX(doc, caret: i, at: i), hidden, accuracy: 0.5, "\(doc), caret at the text")
        }
        let nested = "- a\n  - b\n    1. c\n> - d"
        for (word, depth) in [("b", 2), ("c", 3)] {
            let i = (nested as NSString).range(of: word).location
            XCTAssertEqual(textX(nested, caret: nil, at: i), Console.hang + CGFloat(depth) * Console.listMark, accuracy: 0.5, word)
            XCTAssertEqual(textX(nested, caret: i, at: i), Console.hang + CGFloat(depth) * Console.listMark, accuracy: 0.5, word)
        }
        // In a quote, after the quote's own indent, and its ">" hangs too.
        let d = (nested as NSString).range(of: "d").location
        let quoted = textX(nested, caret: nil, at: d)
        XCTAssertEqual(textX(nested, caret: d - 4, at: d), quoted, accuracy: 0.5)
        // A heading's #s hang in a quote too.
        let heading = "> ## e"
        XCTAssertEqual(textX(heading, caret: 5, at: 5), textX(heading, caret: nil, at: 5), accuracy: 0.5, heading)
    }

    func testBareURLsAreLinks() {
        let text = "see https://example.com/a and www.loro.dev."
        let storage = NSTextStorage(string: text)
        Styler.style(text: text as NSString, spans: Styler.spans(text), selection: [], mode: .rendered).apply(to: storage)
        XCTAssertEqual(storage.attribute(.bikoURL, at: 6, effectiveRange: nil) as? String, "https://example.com/a")
        XCTAssertEqual(storage.attribute(.bikoURL, at: 34, effectiveRange: nil) as? String, "https://www.loro.dev")
        XCTAssertNil(storage.attribute(.bikoURL, at: 42, effectiveRange: nil))
    }

    /// A note that is nothing but a link keeps the body font.
    func testWholeTextRunAddsToTheBase() {
        let text = "<https://example.com>"
        let storage = NSTextStorage(string: text)
        Styler.style(text: text as NSString, spans: Styler.spans(text), selection: [], mode: .rendered).apply(to: storage)
        let font = storage.attribute(.font, at: 5, effectiveRange: nil) as? NSFont
        XCTAssertEqual(font?.pointSize, Console.body)
        XCTAssertNotNil(storage.attribute(.bikoURL, at: 5, effectiveRange: nil))
    }

    func testConsoleFonts() {
        let fonts = URL(fileURLWithPath: #filePath)
            .deletingLastPathComponent().deletingLastPathComponent().deletingLastPathComponent()
            .appendingPathComponent("Resources/Fonts")
        Console.registerFonts(in: fonts)
        XCTAssertTrue(Console.hasInter)
        let h1 = Console.sans(30, weight: 600)
        XCTAssertEqual(h1.familyName, "Inter Variable")
        let axes = CTFontCopyVariation(h1) as? [Int: Double] ?? [:]
        XCTAssertEqual(axes[0x7767_6874], 600)
        XCTAssertEqual(axes[0x6F70_737A], 30)
        XCTAssertTrue(Console.sans(15, italic: true).fontDescriptor.symbolicTraits.contains(.italic))
        XCTAssertEqual(Console.mono(13).familyName, "IBM Plex Mono")
        XCTAssertEqual(Console.mono(13, weight: 600).fontName, "IBMPlexMono-SmBld")
    }

    func testRawView() {
        let text = "# Title\n\nSome **bold**" as NSString
        let storage = NSTextStorage(string: text as String)
        Styler.style(text: text, spans: Styler.spans(text as String), selection: [], mode: .raw).apply(to: storage)
        let mono = { (at: Int) in storage.attribute(.font, at: at, effectiveRange: nil) as? NSFont }
        for at in [0, 3, 10, 16] {
            XCTAssertTrue(mono(at)?.fontDescriptor.symbolicTraits.contains(.monoSpace) == true, "at \(at)")
            XCTAssertEqual(mono(at)?.pointSize, Console.rawSize)
        }
        XCTAssertEqual(storage.attribute(.foregroundColor, at: 0, effectiveRange: nil) as? NSColor, Palette.accent)
        XCTAssertEqual(storage.attribute(.foregroundColor, at: 3, effectiveRange: nil) as? NSColor, Palette.head)
        XCTAssertEqual(storage.attribute(.foregroundColor, at: 14, effectiveRange: nil) as? NSColor, Palette.marker)
    }

    func testOutlineAndWords() {
        let text = "# Plan\n\n## Goals\n\n- one\n\n### Detail\n"
        let items = decodeJSON([OutlineItem].self, noteOutline(text: text)) ?? []
        XCTAssertEqual(items.map(\.number), ["1", "1.1"])
        XCTAssertEqual(items.map(\.slug), ["goals", "detail"])
        XCTAssertEqual(wordCount(text: text), 4)
        XCTAssertEqual(headingSlug(title: "Day 2 · Strategy"), "day-2-strategy")
        XCTAssertEqual((decodeJSON([Template].self, noteTemplates()) ?? []).map(\.name), ["Meeting notes", "Plan", "Checklist"])
    }

    /// On a fixed clock: Thursday 26 November 2026, 14:05 at UTC+1.
    func testTemplateGuide() throws {
        let json = templateGuide(folder: "Diary", workspace: "Notes", nowMs: 1_795_698_300_000, offsetMinutes: 60)
        let g = try XCTUnwrap(decodeJSON(TemplateGuide.self, json))
        XCTAssertEqual(g.placeholders.map(\.text), ["{date}", "{time}", "{weekday}", "{folder}", "{workspace}", "{cursor}"])
        XCTAssertEqual(g.placeholders.first?.example, "2026-11-26")
        XCTAssertEqual(g.formats.first { $0.text == "{dddd, MMMM Do}" }?.example, "Thursday, November 26th")
        let month = try XCTUnwrap(g.tokens.first { $0.meaning == "Month" })
        XCTAssertEqual(month.tokens.map(\.example), ["November", "Nov", "11", "11"])
    }

    func testRestyleWritesOnlyWhatChanged() {
        var text = ""
        for i in 1...40 { text += "## Part \(i)\n\nSome **text** and a [link](https://example.com).\n\n- [ ] task \(i)\n\n" }
        let storage = NSTextStorage(string: text)
        let restyle = { Styler.style(text: storage.string as NSString, spans: Styler.spans(storage.string), selection: [], mode: .rendered).apply(to: storage) }
        restyle()
        var edited: [NSRange] = []
        let watch = NotificationCenter.default.addObserver(forName: NSTextStorage.didProcessEditingNotification, object: storage, queue: nil) { _ in
            edited.append(storage.editedRange)
        }
        defer { NotificationCenter.default.removeObserver(watch) }
        restyle()
        XCTAssertEqual(edited, [], "nothing changed")

        // Checking a task far down rewrites its line and nothing else.
        let box = (storage.string as NSString).range(of: "- [ ] task 30")
        storage.replaceCharacters(in: NSRange(location: box.location + 3, length: 1), with: "x")
        edited = []
        restyle()
        let line = (storage.string as NSString).lineRange(for: box)
        XCTAssertEqual(edited.count, 1)
        XCTAssertTrue(edited.allSatisfy { NSIntersectionRange($0, line) == $0 }, "\(edited) outside \(line)")

        // Typing near the top leaves the tasks below alone, though they've moved.
        let body = (storage.string as NSString).range(of: "Some").location
        storage.replaceCharacters(in: NSRange(location: body, length: 0), with: "And ")
        edited = []
        restyle()
        let para = (storage.string as NSString).lineRange(for: NSRange(location: body, length: 0))
        XCTAssertTrue(edited.allSatisfy { NSIntersectionRange($0, para) == $0 }, "\(edited) outside \(para)")
    }

    func testTableGrid() throws {
        let text = "| Day | Hours | Focus |   \n| - | :-: | -: |\n| Mon–Fri | 2h **main** | Main: `code` \\| pipes |\n| Sat |\n\nAfter.\n" as NSString
        let spans = Styler.spans(text as String)
        let table = try XCTUnwrap(spans.first { $0.kind == "table" })
        let grid = try XCTUnwrap(TableGrid(text: text, from: table.from, to: table.to, width: 600))
        XCTAssertEqual(grid.shown, [["Day", "Hours", "Focus"], ["Mon–Fri", "2h main", "Main: code | pipes"], ["Sat", "", ""]])
        XCTAssertEqual(grid.model.rows[1][2].text, "Main: `code` | pipes")
        XCTAssertEqual(grid.align, [.left, .center, .right])
        XCTAssertEqual(grid.columns.reduce(0, +), 600, accuracy: 0.5)
        XCTAssertEqual(grid.heights.count, 3)

        // A click lands by the text under it, and past the text nowhere.
        let cell = GridCell(row: 1, col: 1), box = grid.textRect(1, 1)
        let shown = TableGrid.cell(grid.model.rows[1][1], header: false, align: .center).size().width
        XCTAssertEqual(grid.offset(at: CGPoint(x: box.midX - shown / 2 + 1, y: box.minY + 8), in: cell), 0)
        XCTAssertEqual(grid.offset(at: CGPoint(x: box.midX + shown / 2 - 1, y: box.minY + 8), in: cell), grid.model.rows[1][1].runs[1].at + 4)
        XCTAssertNil(grid.offset(at: CGPoint(x: box.midX, y: box.maxY + 20), in: cell))

        // The grid hangs on the first line, which is as tall; the source hides.
        let storage = NSTextStorage(string: text as String)
        Styler.style(text: text, spans: spans, selection: [], mode: .rendered, tableWidth: 600).apply(to: storage)
        XCTAssertEqual((storage.attribute(.bikoBlock, at: 0, effectiveRange: nil) as? BlockInfo)?.table, grid)
        XCTAssertEqual((storage.attribute(.paragraphStyle, at: 0, effectiveRange: nil) as? NSParagraphStyle)?.minimumLineHeight, grid.height)
        XCTAssertEqual(storage.attribute(.bikoHidden, at: 2, effectiveRange: nil) as? Bool, true)
        let after = text.range(of: "After").location
        XCTAssertNil(storage.attribute(.bikoHidden, at: after, effectiveRange: nil))

        // A selection ending inside the table shows its source; one at its
        // edge, or a cell being edited, doesn't.
        let inside = Styler.style(text: text, spans: spans, selection: [NSRange(location: 3, length: 0)], mode: .rendered, tableWidth: 600)
        XCTAssertFalse(inside.runs.contains { ($0.1[.bikoBlock] as? BlockInfo)?.table != nil })
        XCTAssertEqual(inside.revealed, [0])
        let edge = Styler.style(text: text, spans: spans, selection: [NSRange(location: 0, length: 0)], mode: .rendered, tableWidth: 600)
        XCTAssertEqual(edge.grids, [0..<table.to])
        var editing = TableContext()
        editing.editing = (0, GridCell(row: 1, col: 1), grid.columns)
        let edited = Styler.style(text: text, spans: spans, selection: [], mode: .rendered, tableWidth: 600, tables: editing)
        let editedGrid = try XCTUnwrap(edited.runs.lazy.compactMap { ($0.1[.bikoBlock] as? BlockInfo)?.table }.first)
        XCTAssertEqual(editedGrid.editing, GridCell(row: 1, col: 1))
        XCTAssertEqual(editedGrid.columns, grid.columns, "its columns keep their widths")
        // Asked to show its source, it does while the selection touches it.
        var asked = TableContext()
        asked.revealed = [0]
        XCTAssertEqual(Styler.style(text: text, spans: spans, selection: [NSRange(location: 0, length: 0)], mode: .rendered, tableWidth: 600, tables: asked).revealed, [0])
        XCTAssertTrue(Styler.style(text: text, spans: spans, selection: [NSRange(location: text.length, length: 0)], mode: .rendered, tableWidth: 600, tables: asked).revealed.isEmpty)

        let quoted = "> | a | b |\n> | - | - |\n> | 1 | 2 |" as NSString
        let t = try XCTUnwrap(Styler.spans(quoted as String).first { $0.kind == "table" })
        XCTAssertNil(TableGrid(text: quoted, from: t.from, to: t.to, width: 600))
    }

    func testInlineCodePadding() throws {
        func styled(_ doc: String, caret: Int? = nil) -> NSTextStorage {
            let storage = NSTextStorage(string: doc)
            let sel = caret.map { [NSRange(location: $0, length: 0)] } ?? []
            Styler.style(text: doc as NSString, spans: Styler.spans(doc), selection: sel, mode: .rendered, tableWidth: 600).apply(to: storage)
            return storage
        }
        func kern(_ s: NSTextStorage, _ i: Int) -> CGFloat { s.attribute(.kern, at: i, effectiveRange: nil) as? CGFloat ?? 0 }

        // Hidden, the outer backticks make the room; shown, they are it.
        let doc = "a ``b`` c"
        let hidden = styled(doc), shown = styled(doc, caret: 3)
        XCTAssertEqual((0..<9).map { kern(hidden, $0) }, [0, 0, 4, 0, 0, 0, 4, 0, 0])
        XCTAssertEqual((0..<9).map { kern(shown, $0) }, [CGFloat](repeating: 0, count: 9))
        for s in [hidden, shown] {
            var r = NSRange()
            XCTAssertEqual(s.attribute(.bikoCode, at: 2, longestEffectiveRange: &r, in: NSRange(location: 0, length: s.length)) as? Bool, true)
            XCTAssertEqual(r, NSRange(location: 2, length: 5))
        }

        // The source under a grid draws no background.
        let table = "| h |\n| - |\n| `a` |\n"
        let source = styled(table)
        XCTAssertEqual(source.attribute(.bikoCode, at: (table as NSString).range(of: "`a`").location, effectiveRange: nil) as? Bool, false)

        // A cell fits on one line at the width it measures.
        for text in ["`code`", "a `code`", "`code` b", "`a` `b`"] {
            let src = "| h |\n| - |\n| \(text) |\n" as NSString
            let grid = try XCTUnwrap(TableGrid(text: src, from: 0, to: src.length, width: 600))
            let cell = TableGrid.cell(grid.model.rows[1][0], header: false, align: .left)
            let box = cell.boundingRect(with: CGSize(width: ceil(TableGrid.width(cell)), height: 1000), options: [.usesLineFragmentOrigin, .usesFontLeading])
            XCTAssertLessThan(box.height, 1.5 * TableGrid.cellLine, text)
        }
    }

    /// Selected all through, a note is one column with no gaps, overlaps or
    /// split pixels. The container reaches past it on both sides, where the raw
    /// view numbers its lines; only markers that hang there are highlighted.
    @MainActor
    func testSelectionStaysInTheColumn() throws {
        let tv = MarkdownTextView.make()
        let fragments = Fragments()
        tv.textLayoutManager?.delegate = fragments
        tv.frame = NSRect(x: 0, y: 0, width: 900, height: 600)
        tv.string = "# Title\n\nA paragraph long enough to wrap across the column and onto a second line, and then some more words after that.\n\n- one\n\n## Two\n\n> a\n>\n> b\n\n| h |\n| - |\n| c |\n\n```\ncode\n```\n\nNext.\n"
        let all = NSRange(location: 0, length: (tv.string as NSString).length)
        // The text view asks without ranges.
        for (mode, options): (ViewMode, NSTextLayoutManager.SegmentOptions) in [(.raw, []), (.rendered, []), (.rendered, .rangeNotRequired)] {
            Styler.style(text: tv.string as NSString, spans: Styler.spans(tv.string), selection: [all], mode: mode, tableWidth: tv.tableWidth).apply(to: try XCTUnwrap(tv.textStorage))
            let tlm = try XCTUnwrap(tv.textLayoutManager)
            tlm.invalidateLayout(for: tlm.documentRange)
            tlm.ensureLayout(for: tlm.documentRange)
            let container = try XCTUnwrap(tv.textContainer)
            let left = Console.hang + container.lineFragmentPadding, right = container.size.width - left
            var column: [CGRect] = [], hanging: [CGRect] = []
            tlm.enumerateTextSegments(in: tlm.documentRange, type: .selection, options: options) { _, rect, _, _ in
                if rect.maxX <= left { hanging.append(rect) } else { column.append(rect) }
                return true
            }
            XCTAssertEqual(hanging.count, mode == .raw ? 0 : 2, "the headings' #s, \(mode)")
            for r in hanging { XCTAssertLessThan(r.height, 40, "no taller than its line, \(mode)") }
            var y: CGFloat = 0, x = left
            for r in column {
                if r.minY != y {
                    XCTAssertEqual(x, right, "a line is highlighted to its end, \(mode) \(r)")
                    y = r.minY
                    x = left
                }
                XCTAssertEqual(r.minX, x, "\(mode) \(r)")
                XCTAssertEqual(r.maxY, r.maxY.rounded(), "\(mode) \(r)")
                x = r.maxX
            }
            let rows = Set(column.map(\.minY)).sorted()
            XCTAssertEqual(Array(rows.dropFirst()), Array(Set(column.map(\.maxY)).sorted().dropLast()), "each row starts where one ends, \(mode)")
        }
    }

    /// Indented code is a block like a fenced one, its first line's indent as
    /// wide as the others'.
    func testIndentedCodeIsABlock() throws {
        for (doc, first, last) in [("a\n\n    one\n    two\n\nb", 3, 11), ("> a\n>\n>     one\n>     two", 6, 16)] {
            let storage = NSTextStorage(string: doc)
            Styler.style(text: doc as NSString, spans: Styler.spans(doc), selection: [], mode: .rendered).apply(to: storage)
            let code = { (at: Int) in (storage.attribute(.bikoBlock, at: at, effectiveRange: nil) as? BlockInfo)?.code }
            XCTAssertEqual(code(first)?.first, true, doc)
            XCTAssertEqual(code(last)?.last, true, doc)
            for word in ["one", "two"] {
                let start = (doc as NSString).range(of: word).location
                for at in (start - 4)..<(start + 3) {
                    XCTAssertEqual(storage.attribute(.font, at: at, effectiveRange: nil) as? NSFont, Console.mono(Console.codeSize), "\(doc) \(at)")
                }
                guard doc.hasPrefix(">") else { continue }
                let mark = storage.attribute(.font, at: start - 6, effectiveRange: nil) as? NSFont
                XCTAssertLessThan(mark?.pointSize ?? 99, 1, "the quote's hidden mark takes no room, \(word)")
            }
        }
    }

    /// A quote's fences are hidden, and are only the box's padding, as any others are.
    func testFencesInAQuoteFold() throws {
        let doc = "> a\n>\n> ```js\n> x\n> ```\n\nb" as NSString
        let storage = NSTextStorage(string: doc as String)
        Styler.style(text: doc, spans: Styler.spans(doc as String), selection: [], mode: .rendered).apply(to: storage)
        let height = { (at: Int) in (storage.attribute(.paragraphStyle, at: at, effectiveRange: nil) as? NSParagraphStyle)?.maximumLineHeight ?? 0 }
        let open = doc.range(of: "```js").location, close = doc.range(of: "```", options: .backwards).location
        for at in [open, close] {
            XCTAssertNotNil(storage.attribute(.bikoHidden, at: at, effectiveRange: nil))
            XCTAssertEqual(height(at), Console.codePadding)
            XCTAssertEqual((storage.attribute(.bikoBlock, at: at, effectiveRange: nil) as? BlockInfo)?.quote, true, "its bar goes on")
        }
        XCTAssertGreaterThan(height(doc.range(of: "x").location), 20)
        let code = { (at: Int) in (storage.attribute(.bikoBlock, at: at, effectiveRange: nil) as? BlockInfo)?.code }
        XCTAssertTrue(code(open)?.first == true && code(close)?.last == true, "the box runs fence to fence")
    }

    /// Each line is laid out exactly as tall as it's set, its text in the
    /// middle, where the adornments drawn beside it expect it.
    @MainActor
    func testLinesAreAsTallAsTheyAreSet() throws {
        let fonts = URL(fileURLWithPath: #filePath)
            .deletingLastPathComponent().deletingLastPathComponent().deletingLastPathComponent()
            .appendingPathComponent("Resources/Fonts")
        Console.registerFonts(in: fonts)
        let tv = MarkdownTextView.make()
        let fragments = Fragments()
        tv.textLayoutManager?.delegate = fragments
        tv.frame = NSRect(x: 0, y: 0, width: 900, height: 600)
        let storage = try XCTUnwrap(tv.textStorage)
        let tlm = try XCTUnwrap(tv.textLayoutManager)
        tv.string = "# Title\n\nBody text.\n\n## Two\n\n```\ncode\n```\n\n- item\n\nLast."
        func lines(_ mode: ViewMode) -> [(text: String, height: CGFloat, baseline: CGFloat)] {
            Styler.style(text: storage.string as NSString, spans: Styler.spans(storage.string), selection: [], mode: mode).apply(to: storage)
            tlm.invalidateLayout(for: tlm.documentRange)
            var out: [(String, CGFloat, CGFloat)] = []
            tlm.enumerateTextLayoutFragments(from: tlm.documentRange.location, options: [.ensuresLayout]) { frag in
                for line in frag.textLineFragments {
                    let r = line.characterRange
                    let raised = line.attributedString.attribute(.baselineOffset, at: r.location, effectiveRange: nil) as? CGFloat ?? 0
                    out.append(((line.attributedString.string as NSString).substring(with: r), line.typographicBounds.height, line.glyphOrigin.y - raised))
                }
                return true
            }
            return out
        }
        let rendered = lines(.rendered)
        let height = { (text: String) in rendered.first { $0.text == text }?.height }
        XCTAssertEqual(height("# Title\n"), Console.headingLines[1])
        XCTAssertEqual(height("## Two\n"), Console.headingLines[2])
        XCTAssertEqual(height("code\n"), Console.codeLine)
        for text in ["Body text.\n", "- item\n", "Last."] {
            let line = try XCTUnwrap(rendered.first { $0.text == text }, text)
            XCTAssertEqual(line.height, Console.line, text)
            XCTAssertEqual(line.baseline, centredBaseline(Console.sans(Console.body), line: Console.line), accuracy: 0.01, text)
        }
        XCTAssertEqual(rendered.filter { $0.text == "\n" }.map(\.height), Array(repeating: Console.line, count: 5))
        for line in lines(.raw) {
            XCTAssertEqual(line.height, Console.rawLine, line.text)
        }
    }

    /// A code block is its lines and a padding above and below, fenced or
    /// indented: fences fold away, and the language sits on the first line,
    /// which wraps short of it.
    @MainActor
    func testCodeBlocksAreOneShape() throws {
        let tv = MarkdownTextView.make()
        let fragments = Fragments()
        tv.textLayoutManager?.delegate = fragments
        tv.frame = NSRect(x: 0, y: 0, width: 900, height: 600)
        let storage = try XCTUnwrap(tv.textStorage)
        let tlm = try XCTUnwrap(tv.textLayoutManager)
        tv.string = "a\n\n```js\none\ntwo\n```\n\nb\n\n    one\n    two\n\nc"
        Styler.style(text: storage.string as NSString, spans: Styler.spans(storage.string), selection: [], mode: .rendered).apply(to: storage)
        tlm.invalidateLayout(for: tlm.documentRange)
        var boxes: [CGRect] = []
        tlm.enumerateTextLayoutFragments(from: tlm.documentRange.location, options: [.ensuresLayout]) { frag in
            guard let code = (frag as? BlockFragment)?.info.code else { return true }
            if code.first { boxes.append(frag.layoutFragmentFrame) } else { boxes[boxes.count - 1] = boxes[boxes.count - 1].union(frag.layoutFragmentFrame) }
            return true
        }
        XCTAssertEqual(boxes.map(\.height), [2 * Console.codePadding + 2 * Console.codeLine, 2 * Console.codePadding + 2 * Console.codeLine])
        let first = try XCTUnwrap(storage.attribute(.paragraphStyle, at: (storage.string as NSString).range(of: "one").location, effectiveRange: nil) as? NSParagraphStyle)
        let second = try XCTUnwrap(storage.attribute(.paragraphStyle, at: (storage.string as NSString).range(of: "two").location, effectiveRange: nil) as? NSParagraphStyle)
        XCTAssertEqual(second.tailIndent - first.tailIndent, codeLabel("js").size().width + Console.codeInset, accuracy: 0.01)
    }

    /// A blank line is a line like any other: the caret on one is as tall as
    /// it, Up and Down step a whole line through a run of them, and typing on
    /// one, or on the empty line that ends a note, moves nothing.
    @MainActor
    func testBlankLinesAreLines() throws {
        let tv = MarkdownTextView.make()
        tv.frame = NSRect(x: 0, y: 0, width: 900, height: 600)
        let storage = try XCTUnwrap(tv.textStorage)
        let tlm = try XCTUnwrap(tv.textLayoutManager)
        let tcm = try XCTUnwrap(tlm.textContentManager)
        func restyle() {
            Styler.style(text: storage.string as NSString, spans: Styler.spans(storage.string), selection: tv.selectedRanges.map(\.rangeValue), mode: .rendered).apply(to: storage)
            tv.typingAttributes = Styler.typingAttributes(mode: .rendered)
            tlm.invalidateLayout(for: tlm.documentRange)
        }
        func caret(at offset: Int) throws -> CGRect {
            let at = try XCTUnwrap(tcm.location(tcm.documentRange.location, offsetBy: offset))
            var out = CGRect.null
            tlm.enumerateTextSegments(in: NSTextRange(location: at), type: .selection, options: []) { _, rect, _, _ in
                out = rect
                return false
            }
            return out
        }
        func selection(_ from: Int, _ to: Int) throws -> [CGRect] {
            let a = try XCTUnwrap(tcm.location(tcm.documentRange.location, offsetBy: from))
            let b = try XCTUnwrap(tcm.location(tcm.documentRange.location, offsetBy: to))
            var out: [CGRect] = []
            tlm.enumerateTextSegments(in: try XCTUnwrap(NSTextRange(location: a, end: b)), type: .selection, options: [.rangeNotRequired]) { _, rect, _, _ in
                if rect.width > 0 { out.append(rect) }
                return true
            }
            return out
        }

        // Enter three times after a line of text.
        tv.string = "hello\n\n\n"
        tv.setSelectedRange(NSRange(location: 8, length: 0))
        restyle()
        let carets = try [0, 6, 7, 8].map(caret)
        for (above, below) in zip(carets, carets.dropFirst()) {
            XCTAssertEqual(below.height, Console.line, accuracy: 0.5)
            XCTAssertEqual(below.minY - above.minY, Console.line, accuracy: 0.5, "a whole line down")
        }

        // A double-click on a blank line selects it, as tall as its caret.
        let alone = try selection(6, 7)
        XCTAssertEqual(alone.count, 1)
        XCTAssertEqual(alone.first?.minY ?? 0, carets[1].minY, accuracy: 0.5)
        XCTAssertEqual(alone.first?.height ?? 0, Console.line, accuracy: 1)

        for (doc, at) in [("Para one.\n\nPara two.", 10), ("Para one.\n\n", 11), ("- one\n\n", 7)] {
            tv.string = doc
            tv.setSelectedRange(NSRange(location: at, length: 0))
            restyle()
            let before = try caret(at: at), last = try caret(at: (doc as NSString).length)
            tv.insertText("x", replacementRange: NSRange(location: NSNotFound, length: 0))
            restyle()
            let after = try caret(at: at + 1)
            XCTAssertEqual(after.minY, before.minY, accuracy: 0.5, doc)
            XCTAssertEqual(after.height, before.height, accuracy: 0.5, doc)
            XCTAssertEqual(try caret(at: (doc as NSString).length + 1).minY, last.minY, accuracy: 0.5, "\(doc): the note's end stays put")
        }
    }

    /// Down and Up through every kind of block move only the caret: each step
    /// goes a line further, the caret fits the line it's on, and whatever
    /// shows as it passes (markers, fences, a rule, an attachment's source,
    /// the markers that are all an empty line has) moves nothing else.
    /// Tables are left out: Up and Down go into their cells (TableEditor).
    @MainActor
    func testWalkingANoteMovesOnlyTheCaret() throws {
        let fonts = URL(fileURLWithPath: #filePath)
            .deletingLastPathComponent().deletingLastPathComponent().deletingLastPathComponent()
            .appendingPathComponent("Resources/Fonts")
        Console.registerFonts(in: fonts)
        let tv = MarkdownTextView.make()
        tv.focusWhenShown = false
        let fragments = Fragments()
        tv.textLayoutManager?.delegate = fragments
        // In a scroll view, as in the app: without one, Down goes to the end.
        let scroll = NSScrollView(frame: NSRect(x: 0, y: 0, width: 900, height: 1200))
        scroll.documentView = tv
        tv.frame = scroll.bounds
        let window = NSWindow(contentRect: scroll.frame, styleMask: [.titled], backing: .buffered, defer: false)
        window.contentView = scroll
        window.makeFirstResponder(tv)
        let storage = try XCTUnwrap(tv.textStorage)
        let tlm = try XCTUnwrap(tv.textLayoutManager)
        let tcm = try XCTUnwrap(tlm.textContentManager)
        tv.string = [
            "# Title", "", "Para with **bold** and `code` and a [link](https://example.com).", "", "## Two", "",
            "- one", "- two", "  - nested", "- [ ] task", "- ", "", "> a quote", ">", "> goes on", "", "##", "",
            "```js", "let x = 1", "```", "", "    indented", "", "---", "", "after", "",
            "![pic](attachment:AAAAAAAAAAAAAAAAAAAAAA)", "", "![alt](https://example.com/x.png)", "",
            "[file.pdf](attachment:BBBBBBBBBBBBBBBBBBBBBB)", "", "",
        ].joined(separator: "\n") + "last"
        // As the editor does once a move has placed its caret.
        func restyle() {
            Styler.style(text: storage.string as NSString, spans: Styler.spans(storage.string), selection: tv.selectedRanges.map(\.rangeValue), mode: .rendered).apply(to: storage)
            tlm.ensureLayout(for: tlm.documentRange)
            tlm.textViewportLayoutController.layoutViewport()
        }
        func caret(at offset: Int) throws -> CGRect {
            let at = try XCTUnwrap(tcm.location(tcm.documentRange.location, offsetBy: offset))
            var out = CGRect.null
            tlm.enumerateTextSegments(in: NSTextRange(location: at), type: .selection, options: []) { _, rect, _, _ in
                out = rect
                return false
            }
            return out
        }
        func line(at y: CGFloat) -> CGRect? {
            guard let frag = tlm.textLayoutFragment(for: CGPoint(x: Console.hang + 10, y: y)) else { return nil }
            let origin = frag.layoutFragmentFrame.origin
            return frag.textLineFragments.map { $0.typographicBounds.offsetBy(dx: origin.x, dy: origin.y) }.first { $0.minY <= y && y < $0.maxY }
        }
        tv.setSelectedRange(NSRange(location: 0, length: 0))
        restyle()
        let end = try caret(at: storage.length).minY
        let text = storage.string as NSString
        let lineOf = { (at: Int) in text.substring(to: at).filter { $0 == "\n" }.count }
        for down in [true, false] {
            var last = try caret(at: tv.selectedRange().location)
            var steps = 0
            while true {
                let from = lineOf(tv.selectedRange().location)
                if down { tv.moveDown(nil) } else { tv.moveUp(nil) }
                restyle()
                let at = tv.selectedRange().location
                // On the first or last line, it goes to the line's end.
                guard lineOf(at) != from else { break }
                steps += 1
                let here = try caret(at: at)
                let where_ = "\(down ? "down" : "up") to \(at)"
                XCTAssertEqual(try caret(at: storage.length).minY, end, accuracy: 0.5, "nothing moves, \(where_)")
                XCTAssertTrue(down ? here.minY > last.minY : here.minY < last.minY, "a line further, \(where_)")
                let box = try XCTUnwrap(line(at: here.midY), where_)
                XCTAssertTrue(here.minY >= box.minY - 0.5 && here.maxY <= box.maxY + 0.5, "the caret fits its line, \(where_)")
                last = here
            }
            XCTAssertEqual(steps, 34, "every line, \(down ? "down" : "up")")
        }

        // A click past an empty item lands after its marker, where typing fills it.
        let empty = text.range(of: "\n- \n").location + 1
        let click = tlm.textSelectionNavigation.textSelections(
            interactingAt: CGPoint(x: Console.hang + 300, y: try caret(at: empty).midY), inContainerAt: tlm.documentRange.location,
            anchors: [], modifiers: [], selecting: false, bounds: .zero)
        let landed = try XCTUnwrap(click.first?.textRanges.first?.location)
        XCTAssertEqual(tcm.offset(from: tcm.documentRange.location, to: landed), empty + 2)
    }

    /// A click beside a link, or below one that ends the note, isn't on it.
    @MainActor
    func testOnlyALinksOwnTextOpensIt() throws {
        let tv = MarkdownTextView.make()
        tv.frame = NSRect(x: 0, y: 0, width: 900, height: 600)
        tv.string = "# Title\n\nSee [the docs](https://example.com) first.\n\nhttps://example.org"
        Styler.style(text: tv.string as NSString, spans: Styler.spans(tv.string), selection: [], mode: .rendered).apply(to: try XCTUnwrap(tv.textStorage))
        let tlm = try XCTUnwrap(tv.textLayoutManager)
        let tcm = try XCTUnwrap(tlm.textContentManager)
        tlm.ensureLayout(for: tlm.documentRange)
        func rect(of word: String) throws -> CGRect {
            let r = (tv.string as NSString).range(of: word)
            let a = try XCTUnwrap(tcm.location(tcm.documentRange.location, offsetBy: r.location))
            let range = try XCTUnwrap(NSTextRange(location: a, end: tcm.location(a, offsetBy: r.length)))
            var out = CGRect.null
            tlm.enumerateTextSegments(in: range, type: .standard, options: []) { _, rect, _, _ in
                out = out.union(rect)
                return true
            }
            return out.offsetBy(dx: tv.textContainerOrigin.x, dy: tv.textContainerOrigin.y)
        }
        let title = try rect(of: "Title"), docs = try rect(of: "the docs"), bare = try rect(of: "https://example.org")
        XCTAssertNil(tv.link(at: CGPoint(x: title.midX, y: title.midY)))
        XCTAssertEqual(tv.link(at: CGPoint(x: docs.midX, y: docs.midY))?.url, "https://example.com")
        XCTAssertNil(tv.link(at: CGPoint(x: docs.maxX + 4, y: docs.midY)))
        XCTAssertEqual(tv.link(at: CGPoint(x: bare.minX + 1, y: bare.midY))?.url, "https://example.org")
        XCTAssertEqual(tv.link(at: CGPoint(x: bare.maxX - 1, y: bare.midY))?.url, "https://example.org")
        XCTAssertNil(tv.link(at: CGPoint(x: bare.maxX + 40, y: bare.midY)), "past the end of the line")
        XCTAssertNil(tv.link(at: CGPoint(x: bare.midX, y: bare.maxY + 100)), "below the last line")
    }

    func testSharedHelpers() {
        let e = decodeJSON(Edit.self, mdEnter(text: "- milk", from: 6, to: 6) ?? "")
        XCTAssertEqual(e?.changes, [TextChange(from: 6, to: 6, insert: "\n- ")])
        XCTAssertEqual(noteTitle(text: "# **Groceries**\nmilk"), "Groceries")
    }
}

final class UndoTests: XCTestCase {
    func testUndoOnlyOwnEditsAcrossRemoteChanges() {
        var text = "hello" as NSString
        var u = OwnUndo()
        let mine = TextChange(from: 5, to: 5, insert: " world")
        u.record(mine, in: text)
        text = "hello world"
        let remote = [TextChange(from: 0, to: 0, insert: ">> ")]
        u.mapRemote(remote)
        text = ">> hello world"
        let steps = u.undo()!
        XCTAssertEqual(steps, [TextChange(from: 8, to: 14, insert: "")])
        var s = text as String
        for c in steps {
            s = (s as NSString).replacingCharacters(in: NSRange(location: c.from, length: c.to - c.from), with: c.insert)
        }
        XCTAssertEqual(s, ">> hello")
        XCTAssertEqual(u.redo(), [TextChange(from: 8, to: 8, insert: " world")])
    }

    func testTypingGroups() {
        var u = OwnUndo()
        let t0 = Date()
        u.record(TextChange(from: 0, to: 0, insert: "a"), in: "", now: t0)
        u.record(TextChange(from: 1, to: 1, insert: "b"), in: "a", now: t0.addingTimeInterval(0.2))
        u.record(TextChange(from: 2, to: 2, insert: "c"), in: "ab", now: t0.addingTimeInterval(5))
        XCTAssertEqual(u.undo()?.count, 1)
        XCTAssertEqual(u.undo()?.count, 2)
        XCTAssertNil(u.undo())
    }

    /// A table moved is two changes, one with newlines; a cell's typing may
    /// shift its padding. Each undoes as one step.
    func testEditsAndCellTypingUndoWhole() {
        var u = OwnUndo()
        let t0 = Date()
        u.record(TextChange(from: 0, to: 0, insert: "x"), in: "", now: t0)
        u.beginEdit()
        u.record(TextChange(from: 20, to: 20, insert: "\n| a |\n| - |"), in: ("x" + String(repeating: " ", count: 30)) as NSString, now: t0)
        u.record(TextChange(from: 2, to: 10, insert: ""), in: ("x" + String(repeating: " ", count: 40)) as NSString, now: t0)
        u.endEdit()
        XCTAssertEqual(u.undo()?.count, 2)
        XCTAssertEqual(u.undo()?.count, 1)
        u.joinTyping = true
        u.record(TextChange(from: 2, to: 3, insert: "r"), in: "| new |", now: t0)
        u.record(TextChange(from: 7, to: 7, insert: "o"), in: "| nrw    |", now: t0.addingTimeInterval(0.1))
        XCTAssertEqual(u.undo()?.count, 2)
    }
}

final class EventTests: XCTestCase {
    func testParsesEngineEvents() {
        guard case .auth(.unlocked(let id, let name)) = EngineEvent.parse(#"{"Auth":{"Unlocked":{"account_id":"abc","username":"alice"}}}"#) else {
            return XCTFail("auth")
        }
        XCTAssertEqual(id, "abc")
        XCTAssertEqual(name, "alice")
        guard case .noteChanged(_, _, let batches) = EngineEvent.parse(#"{"NoteChanged":{"space":"s","note":"n","batches":[[{"from":0,"to":1,"insert":"x"}]]}}"#) else {
            return XCTFail("note")
        }
        XCTAssertEqual(batches, [[TextChange(from: 0, to: 1, insert: "x")]])
        guard case .opDone(7, let r) = EngineEvent.parse(#"{"OpDone":{"op":7,"result":{"Error":{"code":"login_failed","message":"Wrong"}}}}"#) else {
            return XCTFail("op")
        }
        XCTAssertThrowsError(try r.check())
        if case .spacesChanged = EngineEvent.parse(#""SpacesChanged""#) {} else { XCTFail("spaces") }
    }
}
