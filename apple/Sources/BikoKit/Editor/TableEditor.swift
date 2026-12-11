// Editing a table's grid in the rendered view, as the web's GridView does. A
// click edits a cell in place, in a field over it that shows the cell's
// markdown. What's typed goes into the note as it's typed, so it syncs and
// undoes like any edit, but the columns keep their widths until the cell is
// left. Handles beside the rows and columns (TableChrome) add, remove, align
// and drag them; the corner's drags the table. biko-core makes every change.

import AppKit
import BikoCore

@MainActor
final class TableEditor: NSObject, NSTextViewDelegate {
    private unowned let controller: EditorController
    private var textView: MarkdownTextView { controller.textView }
    let chrome = TableChrome()
    private var field: CellField?
    /// The cell being edited: where its row's line starts in the note, kept
    /// through every change, and its column.
    private(set) var editing: (line: Int, col: Int)?
    /// Its table's columns when editing began.
    private var frozen: [CGFloat]?
    /// Tables showing their source, by where they start, kept through every change.
    private(set) var revealed: Set<Int> = []
    /// The tables drawn as grids, kept through changes until the next restyle.
    private(set) var grids: [Range<Int>] = []
    /// Writing what's typed in a cell: the note's caret moves, but no one moved it.
    private(set) var writing = false
    /// Moving between cells, or a menu or drag under way: the field losing
    /// the keyboard isn't the end of editing.
    private var busy = false

    init(controller: EditorController) {
        self.controller = controller
        super.init()
        chrome.editor = self
    }

    var isEditing: Bool { editing != nil }

    // ------------------------------------------------------------ positions

    /// Keeps positions in the note through changes to it (ascending, in the
    /// coordinates of the text before them).
    func map(_ changes: [TextChange]) {
        guard !changes.isEmpty else { return }
        if let e = editing { editing = (mapPos(e.line, changes), e.col) }
        grids = grids.map { g in
            let from = mapPos(g.lowerBound, changes)
            return from..<max(from, mapPos(g.upperBound, changes, after: false))
        }
        // Text typed at a shown table's start is its header's.
        revealed = Set(revealed.map { mapPos($0, changes, after: false) })
        chrome.map { mapPos($0, changes) }
    }

    /// Where a table that starts at `from` is now, and its source.
    func table(at from: Int) -> (from: Int, to: Int, source: String)? {
        let text = textView.string as NSString
        guard let s = Styler.spans(text as String).first(where: { $0.kind == "table" && lineStart(text, $0.from) == from }) else { return nil }
        return (from, s.to, text.substring(with: NSRange(location: from, length: s.to - from)))
    }

    /// The table with a line starting at `line`, and the row that line is (-1 for the delimiter row).
    private func table(holding line: Int) -> (from: Int, to: Int, row: Int)? {
        let text = textView.string as NSString
        guard let s = Styler.spans(text as String).first(where: { $0.kind == "table" && lineStart(text, $0.from) <= line && line <= $0.to }) else { return nil }
        let from = lineStart(text, s.from)
        let n = text.substring(with: NSRange(location: from, length: line - from)).filter { $0 == "\n" }.count
        return (from, s.to, n == 0 ? 0 : n - 1)
    }

    private func lineOf(row: Int, in from: Int) -> Int {
        let text = textView.string as NSString
        var pos = from
        for _ in 0..<(row == 0 ? 0 : row + 1) {
            pos = NSMaxRange(text.lineRange(for: NSRange(location: pos, length: 0)))
        }
        return pos
    }

    /// The grid drawn for the table at `from`, and its top-left in the text view.
    func grid(at from: Int) -> (grid: TableGrid, origin: CGPoint)? {
        textView.tableGrid(at: from)
    }

    // ------------------------------------------------------------ restyling

    /// What the next restyle needs to know.
    func context() -> TableContext {
        var c = TableContext()
        c.revealed = revealed
        if let e = editing, let t = table(holding: e.line), t.row >= 0 {
            c.editing = (t.from, GridCell(row: t.row, col: e.col), frozen)
        }
        return c
    }

    func didRestyle(_ styled: Styled) {
        // A grid come or gone (a table moved, or undone) can leave what
        // follows laid out as it was.
        if let from = Set(styled.grids).symmetricDifference(grids).map(\.lowerBound).min() {
            textView.invalidateLayout(from: from)
        }
        grids = styled.grids
        revealed = styled.revealed
        let len = (textView.string as NSString).length
        (textView.textLayoutManager as? ColumnLayoutManager)?.gridEnds = Set(grids.map(\.upperBound).filter { $0 == len })
        guard let e = editing else {
            chrome.refresh()
            return
        }
        guard let t = table(holding: e.line), t.row >= 0, grids.contains(where: { $0.lowerBound == t.from }),
              let (grid, origin) = grid(at: t.from), grid.model.rows.indices.contains(t.row),
              grid.model.align.indices.contains(e.col)
        else {
            finish(focus: field?.window?.firstResponder === field)
            return
        }
        let cell = grid.model.rows[t.row][e.col]
        if let field {
            // What someone else (or undo) put in the cell replaces what it shows.
            if kept(field.string) != cell.text { set(field, cell.text, header: t.row == 0, align: grid.align[e.col], caret: (cell.text as NSString).length) }
            place(field, grid: grid, origin: origin, cell: GridCell(row: t.row, col: e.col))
        }
        chrome.refresh()
    }

    // ------------------------------------------------------------ editing

    enum Place { case at(Int), start, end, all }

    /// Starts editing a cell of the table at `from`.
    func start(_ from: Int, _ cell: GridCell, _ place: Place = .end) {
        guard controller.canWrite, controller.mode == .rendered else { return }
        busy = true
        defer { busy = false }
        // Leaving a cell sizes the columns to what it now holds.
        if editing != nil { finish(focus: false) }
        controller.restyle()
        guard let (grid, _) = grid(at: from), grid.model.rows.indices.contains(cell.row), grid.model.align.indices.contains(cell.col) else { return }
        controller.breakUndoGroup()
        frozen = grid.columns
        editing = (lineOf(row: cell.row, in: from), cell.col)
        // The note's own caret waits after the table, out of its source:
        // where typing goes once the grid is left.
        if let t = table(at: from) {
            let len = (textView.string as NSString).length
            let after = t.to < len ? t.to + 1 : t.to
            if textView.selectedRange() != NSRange(location: after, length: 0) {
                writing = true
                textView.setSelectedRange(NSRange(location: after, length: 0))
                writing = false
            }
        }
        let f = field ?? makeField()
        field = f
        if f.superview !== textView { textView.addSubview(f) }
        let text = grid.model.rows[cell.row][cell.col].text
        let len = (text as NSString).length
        let caret: NSRange = switch place {
        case let .at(i): NSRange(location: min(max(0, i), len), length: 0)
        case .start: NSRange(location: 0, length: 0)
        case .end: NSRange(location: len, length: 0)
        case .all: NSRange(location: 0, length: len)
        }
        set(f, text, header: cell.row == 0, align: grid.align[cell.col], caret: caret.location, length: caret.length)
        controller.restyle()
        textView.window?.makeFirstResponder(f)
        f.scrollToVisible(f.bounds)
    }

    /// Stops editing: the cell shows what it holds, and the columns size to it.
    func finish(focus: Bool) {
        guard editing != nil else { return }
        editing = nil
        frozen = nil
        let hadKeys = field?.window?.firstResponder === field
        busy = true
        field?.removeFromSuperview()
        busy = false
        controller.breakUndoGroup()
        controller.restyle()
        if focus || hadKeys { textView.window?.makeFirstResponder(textView) }
    }

    /// The cell being edited, as the grid has it now.
    private var current: (from: Int, to: Int, cell: GridCell, grid: TableGrid)? {
        guard let e = editing, let t = table(holding: e.line), t.row >= 0, let (grid, _) = grid(at: t.from) else { return nil }
        return (t.from, t.to, GridCell(row: t.row, col: e.col), grid)
    }

    func fieldResigned() {
        if busy || chrome.busy || field?.window?.firstResponder === field { return }
        finish(focus: false)
    }

    /// Out of the grid, the note's caret beside it. Going down from the end
    /// of a note that ends in the table, `create` starts a paragraph after it.
    func leave(down: Bool, create: Bool = false) {
        guard let c = current else { return }
        finish(focus: true)
        let len = (textView.string as NSString).length
        if !down {
            textView.setSelectedRange(NSRange(location: max(0, c.from - 1), length: 0))
        } else if c.to < len {
            textView.setSelectedRange(NSRange(location: c.to + 1, length: 0))
        } else if create {
            controller.applyEdit([TextChange(from: c.to, to: c.to, insert: "\n\n")], select: NSRange(location: c.to + 2, length: 0))
        } else {
            textView.setSelectedRange(NSRange(location: c.to, length: 0))
        }
        textView.scrollRangeToVisible(textView.selectedRange())
    }

    enum Entry { case top, bottom, first, last }

    /// In from the note: the first row going down, the last going up, in the column under `x`.
    func enter(_ from: Int, _ entry: Entry, x: CGFloat? = nil) {
        guard let (grid, origin) = grid(at: from) else { return }
        let row = entry == .top || entry == .first ? 0 : grid.model.rows.count - 1
        var col = entry == .last ? grid.model.align.count - 1 : 0
        if let x, entry == .top || entry == .bottom {
            col = grid.cell(at: CGPoint(x: min(max(0, x - origin.x), grid.width - 1), y: grid.rowRect(row).midY))?.col ?? 0
        }
        start(from, GridCell(row: row, col: col), entry == .top || entry == .first ? .start : .end)
    }

    /// Writes what the field holds into the note.
    private func write() {
        guard let f = field, let c = current else { return }
        let v = f.string
        if v.contains(where: \.isNewline) {
            let sel = f.selectedRange()
            set(f, v.replacingOccurrences(of: "\r\n", with: " ").replacingOccurrences(of: "\n", with: " ").replacingOccurrences(of: "\r", with: " "),
                header: c.cell.row == 0, align: c.grid.align[c.cell.col], caret: sel.location)
        }
        guard kept(f.string) != c.grid.model.rows[c.cell.row][c.cell.col].text else { return }
        writing = true
        controller.joinTyping = true
        apply(c.from, ["op": "setCell", "row": c.cell.row, "col": c.cell.col, "text": f.string])
        controller.joinTyping = false
        writing = false
        grow(f)
    }

    /// Applies a change to the grid. False if it couldn't.
    @discardableResult
    func apply(_ from: Int, _ op: [String: Any]) -> Bool {
        guard controller.canWrite, let t = table(at: from),
              let json = try? JSONSerialization.data(withJSONObject: op), let opJSON = String(data: json, encoding: .utf8),
              let out = mdTableEdit(source: t.source, op: opJSON), let changes = decodeJSON([TextChange].self, out)
        else { return false }
        if changes.isEmpty { return true }
        controller.applyEdit(changes.map { TextChange(from: $0.from + from, to: $0.to + from, insert: $0.insert) }, select: nil)
        return true
    }

    // ------------------------------------------------------------ the field

    private func makeField() -> CellField {
        let f = CellField(frame: .zero)
        f.editor = self
        f.delegate = self
        f.isRichText = false
        f.allowsUndo = false
        f.importsGraphics = false
        f.drawsBackground = false
        f.focusRingType = .none
        f.textContainerInset = .zero
        f.textContainer?.lineFragmentPadding = 0
        f.textContainer?.widthTracksTextView = true
        f.isHorizontallyResizable = false
        f.isVerticallyResizable = false
        f.isAutomaticQuoteSubstitutionEnabled = false
        f.isAutomaticDashSubstitutionEnabled = false
        f.isAutomaticTextReplacementEnabled = false
        f.isAutomaticSpellingCorrectionEnabled = false
        f.smartInsertDeleteEnabled = false
        f.insertionPointColor = Console.accent
        f.selectedTextAttributes = [.backgroundColor: Console.accent.withAlphaComponent(0.24)]
        f.setAccessibilityIdentifier("table-cell")
        return f
    }

    private func set(_ f: CellField, _ text: String, header: Bool, align: NSTextAlignment, caret: Int, length: Int = 0) {
        let attrs = TableGrid.editorAttributes(header: header, align: align)
        f.typingAttributes = attrs
        f.textStorage?.setAttributedString(NSAttributedString(string: text, attributes: attrs))
        let len = (text as NSString).length
        f.setSelectedRange(NSRange(location: min(caret, len), length: min(length, max(0, len - caret))))
    }

    private func place(_ f: CellField, grid: TableGrid, origin: CGPoint, cell: GridCell) {
        let r = grid.textRect(cell.row, cell.col).offsetBy(dx: origin.x, dy: origin.y)
        if f.frame.origin != r.origin || f.frame.width != r.width { f.frame = CGRect(origin: r.origin, size: CGSize(width: r.width, height: max(r.height, f.frame.height))) }
        grow(f, min: r.height)
    }

    /// As tall as what it holds, so it never clips while the row catches up.
    private func grow(_ f: CellField, min: CGFloat? = nil) {
        guard let storage = f.textStorage else { return }
        let h = ceil(storage.boundingRect(with: CGSize(width: max(1, f.frame.width), height: .greatestFiniteMagnitude), options: [.usesLineFragmentOrigin, .usesFontLeading]).height)
        let line = TableGrid.lineHeight(header: storage.length > 0 && (storage.attribute(.font, at: 0, effectiveRange: nil) as? NSFont)?.isFixedPitch == true)
        let want = Swift.max(h, line, min ?? f.frame.height)
        if abs(f.frame.height - want) > 0.5 { f.setFrameSize(CGSize(width: f.frame.width, height: want)) }
    }

    func textDidChange(_ notification: Notification) {
        write()
    }

    func textView(_ tv: NSTextView, doCommandBy selector: Selector) -> Bool {
        guard let f = field, tv === f, let c = current else { return false }
        let rows = c.grid.model.rows.count, cols = c.grid.model.align.count
        let (row, col) = (c.cell.row, c.cell.col)
        let sel = f.selectedRange()
        let len = (f.string as NSString).length
        let shift = NSApp.currentEvent?.modifierFlags.contains(.shift) == true
        switch selector {
        case #selector(NSResponder.insertTab(_:)):
            if col < cols - 1 { start(c.from, GridCell(row: row, col: col + 1), .all) }
            else if row < rows - 1 { start(c.from, GridCell(row: row + 1, col: 0), .all) }
            else { insertRow(c.from, at: rows, col: 0) }
        case #selector(NSResponder.insertBacktab(_:)):
            if col > 0 { start(c.from, GridCell(row: row, col: col - 1), .all) }
            else if row > 0 { start(c.from, GridCell(row: row - 1, col: cols - 1), .all) }
        case #selector(NSResponder.insertNewline(_:)):
            if shift { if row > 0 { start(c.from, GridCell(row: row - 1, col: col)) } else { leave(down: false) } }
            else if row < rows - 1 { start(c.from, GridCell(row: row + 1, col: col)) }
            else { leave(down: true, create: true) }
        case #selector(NSResponder.insertLineBreak(_:)), #selector(NSResponder.insertNewlineIgnoringFieldEditor(_:)):
            break
        case #selector(NSResponder.cancelOperation(_:)):
            leave(down: true)
        case #selector(NSResponder.moveUp(_:)):
            guard sel.length == 0, onEdgeLine(f, down: false) else { return false }
            if row > 0 { start(c.from, GridCell(row: row - 1, col: col), .end) } else { leave(down: false) }
        case #selector(NSResponder.moveDown(_:)):
            guard sel.length == 0, onEdgeLine(f, down: true) else { return false }
            if row < rows - 1 { start(c.from, GridCell(row: row + 1, col: col), .start) } else { leave(down: true) }
        case #selector(NSResponder.moveLeft(_:)):
            guard sel == NSRange(location: 0, length: 0) else { return false }
            if col > 0 { start(c.from, GridCell(row: row, col: col - 1), .end) }
            else if row > 0 { start(c.from, GridCell(row: row - 1, col: cols - 1), .end) }
            else { leave(down: false) }
        case #selector(NSResponder.moveRight(_:)):
            guard sel == NSRange(location: len, length: 0) else { return false }
            if col < cols - 1 { start(c.from, GridCell(row: row, col: col + 1), .start) }
            else if row < rows - 1 { start(c.from, GridCell(row: row + 1, col: 0), .start) }
            else { leave(down: true) }
        default:
            return false
        }
        return true
    }

    /// Whether the caret is on the first or last line the cell wraps to.
    private func onEdgeLine(_ f: CellField, down: Bool) -> Bool {
        let len = (f.string as NSString).length
        let at = f.selectedRange().location
        let caret = f.firstRect(forCharacterRange: NSRange(location: at, length: 0), actualRange: nil)
        let edge = f.firstRect(forCharacterRange: NSRange(location: down ? len : 0, length: 0), actualRange: nil)
        return abs(caret.midY - edge.midY) < 2
    }

    /// ⌘B and ⌘I in a cell, as in the note.
    func wrap(_ marker: String) {
        guard let f = field, let edit = decodeJSON(Edit.self, mdToggleWrap(text: f.string, from: UInt32(f.selectedRange().location), to: UInt32(NSMaxRange(f.selectedRange())), marker: marker)) else { return }
        var s = f.string as NSString
        for c in edit.changes.sorted(by: { $0.from > $1.from }) {
            s = s.replacingCharacters(in: NSRange(location: c.from, length: c.to - c.from), with: c.insert) as NSString
        }
        guard let cur = current else { return }
        let a = min(edit.anchor, edit.head), b = max(edit.anchor, edit.head)
        set(f, s as String, header: cur.cell.row == 0, align: cur.grid.align[cur.cell.col], caret: a, length: b - a)
        write()
    }

    func undo(redo: Bool) {
        if redo { controller.redo() } else { controller.undo() }
    }

    private func insertRow(_ from: Int, at: Int, col: Int) {
        busy = true
        defer { busy = false }
        finish(focus: false)
        if apply(from, ["op": "insertRow", "at": at]) { start(from, GridCell(row: at, col: col)) }
    }

    // ------------------------------------------------------------ the mouse

    /// A click in a grid: edits the cell under it. True if it was in one.
    func mouseDown(at point: NSPoint) -> Bool {
        guard controller.mode == .rendered, let (from, grid, origin) = textView.tableGrid(under: point) else { return false }
        let p = CGPoint(x: point.x - origin.x, y: point.y - origin.y)
        guard controller.canWrite, let cell = grid.cell(at: p) else { return true }
        let at = grid.offset(at: p, in: cell)
        start(from, cell, at.map { .at($0) } ?? .end)
        return true
    }

    /// The table, row and column under the pointer, for the handles.
    func hover(at point: NSPoint) {
        guard controller.mode == .rendered, controller.canWrite,
              let (from, grid, origin) = textView.tableGrid(under: point, reach: 24)
        else {
            chrome.unhover()
            return
        }
        let p = CGPoint(x: min(max(1, point.x - origin.x), grid.width - 1), y: point.y - origin.y)
        let cell = grid.cell(at: CGPoint(x: p.x, y: min(max(TableGrid.margin + 1, p.y), grid.height - TableGrid.margin - 1)))
        chrome.hover(from, cell)
    }

    /// The cell being edited, for the handles to show while the pointer's away.
    var editingCell: (from: Int, cell: GridCell)? {
        current.map { ($0.from, $0.cell) }
    }

    // ------------------------------------------------------------ menus

    func menu(_ kind: TableChrome.Kind, from: Int, index: Int) -> NSMenu {
        let menu = NSMenu()
        let grid = grid(at: from)?.grid
        let rows = grid?.model.rows.count ?? 0, cols = grid?.model.align.count ?? 0
        let editingAt = current?.cell
        func item(_ title: String, enabled: Bool = true, checked: Bool = false, _ run: @escaping () -> Void) {
            let i = ClosureMenuItem(title: title, run: run)
            i.isEnabled = enabled
            i.state = checked ? .on : .off
            menu.addItem(i)
        }
        let op = { (o: [String: Any], then: (() -> Void)?) in
            self.finish(focus: false)
            if self.apply(from, o) { then?() }
        }
        menu.autoenablesItems = false
        switch kind {
        case .row:
            item("Insert Row Above") { op(["op": "insertRow", "at": index]) { self.start(from, GridCell(row: index, col: editingAt?.col ?? 0)) } }
            item("Insert Row Below") { op(["op": "insertRow", "at": index + 1]) { self.start(from, GridCell(row: index + 1, col: editingAt?.col ?? 0)) } }
            menu.addItem(.separator())
            item("Delete Row", enabled: rows > 1) { op(["op": "deleteRow", "row": index], nil) }
        case .column:
            let a = grid?.model.align.indices.contains(index) == true ? grid?.model.align[index] : nil
            item("Insert Column Left") { op(["op": "insertColumn", "at": index]) { self.start(from, GridCell(row: editingAt?.row ?? 0, col: index)) } }
            item("Insert Column Right") { op(["op": "insertColumn", "at": index + 1]) { self.start(from, GridCell(row: editingAt?.row ?? 0, col: index + 1)) } }
            menu.addItem(.separator())
            // Left is how a column without alignment shows: this clears it.
            item("Align Left", checked: a == nil || a == "left") { op(["op": "align", "col": index, "align": NSNull()], nil) }
            item("Align Center", checked: a == "center") { op(["op": "align", "col": index, "align": "center"], nil) }
            item("Align Right", checked: a == "right") { op(["op": "align", "col": index, "align": "right"], nil) }
            menu.addItem(.separator())
            item("Delete Column", enabled: cols > 1) { op(["op": "deleteColumn", "col": index], nil) }
        case .table:
            item("Edit as Markdown") { self.showSource(from) }
            menu.addItem(.separator())
            item("Delete Table") { self.deleteTable(from) }
        }
        return menu
    }

    /// The table's markdown in place of the grid, the caret in the cell being
    /// edited, until the selection leaves it.
    func showSource(_ from: Int) {
        guard let t = table(at: from), let model = TableModel.parse(t.source) else { return }
        let cell = current.flatMap { model.rows[$0.cell.row][$0.cell.col] } ?? model.rows.first?.first
        finish(focus: true)
        revealed.insert(from)
        let at = min(from + max(1, cell?.to ?? 1), t.to)
        textView.setSelectedRange(NSRange(location: at, length: 0))
        textView.window?.makeFirstResponder(textView)
        controller.restyle()
        textView.scrollRangeToVisible(textView.selectedRange())
    }

    func deleteTable(_ from: Int) {
        guard controller.canWrite, let t = table(at: from) else { return }
        finish(focus: false)
        let text = textView.string as NSString
        // With the blank line after it, so what was either side stays a line apart.
        var to = t.to
        var start = t.from
        if to < text.length {
            let next = text.lineRange(for: NSRange(location: to + 1, length: 0))
            let blank = text.substring(with: next).trimmingCharacters(in: .whitespacesAndNewlines).isEmpty
            to = blank && NSMaxRange(next) < text.length ? NSMaxRange(next) : to + 1
        } else if start > 0 {
            start -= 1
        }
        controller.applyEdit([TextChange(from: start, to: to, insert: "")], select: NSRange(location: start, length: 0))
        textView.window?.makeFirstResponder(textView)
    }

    /// Where a dragged table may go: between top-level blocks, but not where it is.
    func dropTargets(for from: Int) -> [(at: Int, y: CGFloat)] {
        guard let t = table(at: from) else { return [] }
        let text = textView.string
        let len = (text as NSString).length
        return mdBlockStarts(text: text).map(Int.init).filter { $0 < t.from || $0 > t.to + 1 }.compactMap { at in
            guard let y = textView.lineTop(at: at, end: at >= len) else { return nil }
            return (at, y)
        }
    }

    /// Where the table starts once moved, or nil if it couldn't be.
    @discardableResult
    func moveTable(_ from: Int, to target: Int) -> Int? {
        guard controller.canWrite, let t = table(at: from),
              let json = mdTableMove(text: textView.string, from: UInt32(t.from), to: UInt32(t.to), target: UInt32(target)),
              let edit = decodeJSON(Edit.self, json) else { return nil }
        finish(focus: false)
        controller.applyEdit(edit.changes, select: nil)
        return edit.anchor
    }

    /// Where a caret on a grid's edge goes instead: to the line beside it.
    func offEdge(_ pos: Int) -> Int {
        let len = (textView.string as NSString).length
        for g in grids where !revealed.contains(g.lowerBound) {
            if pos == g.lowerBound && g.lowerBound > 0 { return g.lowerBound - 1 }
            if pos == g.upperBound && g.upperBound < len { return g.upperBound + 1 }
        }
        return pos
    }

    /// Where undo's caret goes if it lands in a grid: after it, where the
    /// note's caret waited while the grid was edited.
    func outside(_ pos: Int) -> Int {
        let len = (textView.string as NSString).length
        guard let g = grids.first(where: { pos > $0.lowerBound && pos <= $0.upperBound }) else { return pos }
        return g.upperBound < len ? g.upperBound + 1 : g.upperBound
    }

    func autoscroll(_ event: NSEvent) {
        textView.autoscroll(with: event)
    }

    /// The grid a caret at `pos`, moving `down` or up a line to `next`, would
    /// step into or over.
    func crossed(from pos: Int, to next: Int, down: Bool) -> Int? {
        // On a grid's edge, toward the grid is into it.
        if let g = grids.first(where: { pos == (down ? $0.lowerBound : $0.upperBound) }) { return g.lowerBound }
        if grids.contains(where: { pos >= $0.lowerBound && pos <= $0.upperBound }) { return nil }
        return down
            ? grids.first(where: { pos < $0.lowerBound && next >= $0.lowerBound })?.lowerBound
            : grids.last(where: { pos > $0.upperBound && next <= $0.upperBound })?.lowerBound
    }

    /// The grid just after a caret at the end of the line before it or on its
    /// start (`forward`), or just before one at the start of the line after
    /// it or on its end.
    func beside(_ pos: Int, forward: Bool) -> Int? {
        grids.first(where: { forward ? pos == $0.lowerBound - 1 || pos == $0.lowerBound : pos == $0.upperBound + 1 || pos == $0.upperBound })?.lowerBound
    }

    /// The grid a caret at `pos` sits on the edge of.
    func edge(_ pos: Int) -> Range<Int>? {
        grids.first { pos == $0.lowerBound || pos == $0.upperBound }
    }

    /// Before the grid goes for another view: the caret goes on in the cell's markdown.
    func modeWillChange() {
        guard let f = field, let c = current else { return }
        let hadKeys = f.window?.firstResponder === f
        let cell = c.grid.model.rows[c.cell.row][c.cell.col]
        let before = (f.string as NSString).substring(to: f.selectedRange().location).trimmingCharacters(in: .whitespaces)
        let at = c.from + min(cell.from + (before as NSString).length + before.filter { $0 == "|" }.count, cell.to)
        finish(focus: false)
        revealed.insert(c.from)
        textView.setSelectedRange(NSRange(location: at, length: 0))
        if hadKeys { textView.window?.makeFirstResponder(textView) }
    }
}

/// The text a cell keeps: one line, trimmed.
private func kept(_ s: String) -> String {
    s.replacingOccurrences(of: "\r\n", with: " ").replacingOccurrences(of: "\n", with: " ").replacingOccurrences(of: "\r", with: " ")
        .trimmingCharacters(in: .whitespaces)
}

private func lineStart(_ text: NSString, _ pos: Int) -> Int {
    text.lineRange(for: NSRange(location: min(pos, text.length), length: 0)).location
}

/// A position through changes (ascending, in the coordinates of the text
/// before them): after what's inserted where it is, or before it.
func mapPos(_ pos: Int, _ changes: [TextChange], after: Bool = true) -> Int {
    var delta = 0
    for c in changes {
        if c.from > pos || (c.from == pos && c.to == pos && !after) { break }
        let ins = (c.insert as NSString).length
        if c.from == pos && c.to == pos { delta += ins; continue }
        if pos < c.to { return c.from == pos ? pos + delta : c.from + delta + ins }
        delta += ins - (c.to - c.from)
    }
    return pos + delta
}

/// The field a cell is edited in.
final class CellField: NSTextView {
    weak var editor: TableEditor?

    override func resignFirstResponder() -> Bool {
        let ok = super.resignFirstResponder()
        if ok { DispatchQueue.main.async { [weak self] in self?.editor?.fieldResigned() } }
        return ok
    }

    @objc func undo(_ sender: Any?) { editor?.undo(redo: false) }
    @objc func redo(_ sender: Any?) { editor?.undo(redo: true) }
    @objc func toggleBold(_ sender: Any?) { editor?.wrap("**") }
    @objc func toggleItalic(_ sender: Any?) { editor?.wrap("*") }

    override func validateMenuItem(_ item: NSMenuItem) -> Bool {
        switch item.action {
        case #selector(undo(_:)), #selector(redo(_:)), #selector(toggleBold(_:)), #selector(toggleItalic(_:)): true
        default: super.validateMenuItem(item)
        }
    }

    override func performKeyEquivalent(with event: NSEvent) -> Bool {
        guard window?.firstResponder === self else { return super.performKeyEquivalent(with: event) }
        let mods = event.modifierFlags.intersection(.deviceIndependentFlagsMask)
        let key = event.charactersIgnoringModifiers?.lowercased()
        if mods == .command {
            switch key {
            case "z": undo(nil); return true
            case "b": toggleBold(nil); return true
            case "i": toggleItalic(nil); return true
            default: break
            }
        }
        if mods == [.command, .shift], key == "z" {
            redo(nil)
            return true
        }
        return super.performKeyEquivalent(with: event)
    }
}

/// A menu item that runs a closure.
final class ClosureMenuItem: NSMenuItem {
    private let run: () -> Void

    init(title: String, run: @escaping () -> Void) {
        self.run = run
        super.init(title: title, action: #selector(fire), keyEquivalent: "")
        target = self
    }

    required init(coder: NSCoder) { fatalError("unused") }

    @objc private func fire() { run() }
}

/// The handles beside a grid: one by the row and one over the column under
/// the pointer (or being edited), one at the corner for the table, and bars
/// below and to the right that add a row or column. Over the text view, it
/// takes only the clicks that land on them.
@MainActor
final class TableChrome: NSView {
    enum Kind { case row, column, table }

    weak var editor: TableEditor?
    private var table: Int?
    private var cell: GridCell?
    private var hideTimer: Timer?
    /// Under the pointer, for its tint.
    private var pointed: Part?
    /// A drag under way: what's lifted, and where it would land.
    private var lifted: (kind: Kind, index: Int)?
    private var drop: CGRect?
    private(set) var busy = false

    enum Part: Equatable { case handle(Kind), addRow, addColumn }

    override var isFlipped: Bool { true }

    override func updateTrackingAreas() {
        super.updateTrackingAreas()
        for a in trackingAreas { removeTrackingArea(a) }
        addTrackingArea(NSTrackingArea(rect: .zero, options: [.mouseMoved, .mouseEnteredAndExited, .activeInKeyWindow, .inVisibleRect], owner: self))
    }

    func map(_ f: (Int) -> Int) {
        table = table.map(f)
    }

    func hover(_ from: Int, _ cell: GridCell?) {
        hideTimer?.invalidate()
        hideTimer = nil
        if table != from || (cell != nil && self.cell != cell) {
            table = from
            if let cell { self.cell = cell }
            needsDisplay = true
        }
    }

    /// The pointer has a moment to reach a handle outside the grid.
    func unhover() {
        guard table != nil, hideTimer == nil, !busy else { return }
        hideTimer = Timer.scheduledTimer(withTimeInterval: 0.3, repeats: false) { [weak self] _ in
            MainActor.assumeIsolated {
                guard let self else { return }
                self.hideTimer = nil
                self.table = nil
                self.cell = nil
                self.pointed = nil
                self.needsDisplay = true
            }
        }
    }

    func refresh() {
        needsDisplay = true
    }

    /// The table the handles are for: the one pointed at, else the one being edited.
    private var shown: (from: Int, cell: GridCell?, grid: TableGrid, origin: CGPoint)? {
        let editing = editor?.editingCell
        guard let from = table ?? editing?.from, let (grid, origin) = editor?.grid(at: from) else { return nil }
        let cell = table != nil ? (cell ?? (editing?.from == from ? editing?.cell : nil)) : editing?.cell
        return (from, cell.flatMap { grid.model.rows.indices.contains($0.row) && grid.model.align.indices.contains($0.col) ? $0 : nil }, grid, origin)
    }

    private func rects() -> [(Part, CGRect)] {
        guard let s = shown else { return [] }
        let o = s.origin, g = s.grid
        let top = o.y + TableGrid.margin
        var out: [(Part, CGRect)] = [(.handle(.table), CGRect(x: o.x - 20, y: top - 14, width: 14, height: 12))]
        if let c = s.cell {
            let r = g.rowRect(c.row), col = g.columnRect(c.col)
            out.append((.handle(.row), CGRect(x: o.x - 20, y: o.y + r.minY, width: 14, height: r.height)))
            out.append((.handle(.column), CGRect(x: o.x + col.minX, y: top - 14, width: col.width, height: 12)))
        }
        if table != nil {
            out.append((.addRow, CGRect(x: o.x, y: o.y + g.height - TableGrid.margin, width: g.width, height: 14)))
            out.append((.addColumn, CGRect(x: o.x + g.width + 2, y: top, width: 14, height: g.heights.reduce(0, +))))
        }
        return out
    }

    override func hitTest(_ point: NSPoint) -> NSView? {
        let p = convert(point, from: superview)
        return rects().contains { $0.1.contains(p) } ? self : nil
    }

    func part(at point: NSPoint) -> Part? {
        rects().first { $0.1.contains(point) }?.0
    }

    override func mouseMoved(with event: NSEvent) {
        let p = convert(event.locationInWindow, from: nil)
        let part = part(at: p)
        if part != pointed {
            pointed = part
            needsDisplay = true
        }
        if part != nil {
            hideTimer?.invalidate()
            hideTimer = nil
        } else {
            editor?.hover(at: p)
        }
    }

    override func mouseExited(with event: NSEvent) {
        unhover()
    }

    override func cursorUpdate(with event: NSEvent) {
        NSCursor.arrow.set()
    }

    override func mouseDown(with event: NSEvent) {
        guard let editor, let s = shown, let part = part(at: convert(event.locationInWindow, from: nil)) else { return }
        switch part {
        case .addRow:
            editor.finish(focus: false)
            if editor.apply(s.from, ["op": "insertRow", "at": s.grid.model.rows.count]) { editor.start(s.from, GridCell(row: s.grid.model.rows.count, col: 0)) }
        case .addColumn:
            editor.finish(focus: false)
            if editor.apply(s.from, ["op": "insertColumn", "at": s.grid.model.align.count]) { editor.start(s.from, GridCell(row: 0, col: s.grid.model.align.count)) }
        case let .handle(kind):
            // The handles stay with this table and cell through a drag,
            // though the edit that was showing them ends.
            table = s.from
            cell = s.cell
            let index = kind == .row ? s.cell?.row ?? 0 : kind == .column ? s.cell?.col ?? 0 : 0
            track(kind, index: index, from: s.from, event: event)
        }
    }

    /// A click opens the handle's menu; a drag moves what it's for.
    private func track(_ kind: Kind, index: Int, from: Int, event: NSEvent) {
        guard let editor, let window else { return }
        busy = true
        defer {
            busy = false
            lifted = nil
            drop = nil
            needsDisplay = true
        }
        let start = convert(event.locationInWindow, from: nil)
        var dragging = false
        var target: Int?
        let targets = kind == .table ? editor.dropTargets(for: from) : []
        while let ev = window.nextEvent(matching: [.leftMouseDragged, .leftMouseUp]) {
            if ev.type == .leftMouseUp { break }
            let p = convert(ev.locationInWindow, from: nil)
            if !dragging, hypot(p.x - start.x, p.y - start.y) > 4 {
                dragging = true
                editor.finish(focus: false)
                lifted = (kind, index)
                NSCursor.closedHand.push()
            }
            guard dragging else { continue }
            editor.autoscroll(ev)
            target = dropAt(p, kind: kind, index: index, from: from, targets: targets)
            needsDisplay = true
        }
        if dragging { NSCursor.pop() }
        guard dragging else {
            let r = rects().first { $0.0 == .handle(kind) }?.1 ?? CGRect(origin: start, size: .zero)
            editor.menu(kind, from: from, index: index).popUp(positioning: nil, at: CGPoint(x: r.minX, y: r.maxY + 4), in: self)
            pointed = nil
            needsDisplay = true
            return
        }
        guard let target else { return }
        // The handles go with what moved.
        switch kind {
        case .row:
            if editor.apply(from, ["op": "moveRow", "from": index, "to": target]), let c = cell { cell = GridCell(row: target, col: c.col) }
        case .column:
            if editor.apply(from, ["op": "moveColumn", "from": index, "to": target]), let c = cell { cell = GridCell(row: c.row, col: target) }
        case .table:
            if let at = editor.moveTable(from, to: target) { table = at }
        }
    }

    /// Where a drag at `p` would put what it lifted (a row or column's new
    /// index, or a place in the note), and the line that shows it.
    private func dropAt(_ p: CGPoint, kind: Kind, index: Int, from: Int, targets: [(at: Int, y: CGFloat)]) -> Int? {
        guard let (grid, o) = editor?.grid(at: from) else { return nil }
        switch kind {
        case .table:
            guard let best = targets.min(by: { abs($0.y - p.y) < abs($1.y - p.y) }) else { return nil }
            drop = CGRect(x: o.x, y: best.y - 1, width: grid.width, height: 2)
            return best.at
        case .row, .column:
            let n = kind == .row ? grid.model.rows.count : grid.model.align.count
            let edges = (0...n).map { i -> CGFloat in
                kind == .row ? o.y + (i < n ? grid.rowRect(i).minY : grid.rowRect(n - 1).maxY) : o.x + (i < n ? grid.columnRect(i).minX : grid.columnRect(n - 1).maxX)
            }
            let at = kind == .row ? p.y : p.x
            let best = edges.indices.min { abs(edges[$0] - at) < abs(edges[$1] - at) } ?? 0
            if best == index || best == index + 1 {
                drop = nil
                return nil
            }
            drop = kind == .row
                ? CGRect(x: o.x, y: edges[best] - 1, width: grid.width, height: 2)
                : CGRect(x: edges[best] - 1, y: o.y + TableGrid.margin, width: 2, height: grid.heights.reduce(0, +))
            return best > index ? best - 1 : best
        }
    }

    override func draw(_ dirtyRect: NSRect) {
        guard let s = shown else { return }
        let o = s.origin, g = s.grid
        if let lifted {
            // What's being dragged fades.
            let r: CGRect = switch lifted.kind {
            case .row: g.rowRect(lifted.index).offsetBy(dx: o.x, dy: o.y)
            case .column: g.columnRect(lifted.index).offsetBy(dx: o.x, dy: o.y)
            case .table: CGRect(x: o.x, y: o.y, width: g.width, height: g.height)
            }
            Console.page.withAlphaComponent(0.6).setFill()
            NSBezierPath(rect: r).fill()
        }
        if let drop {
            Console.accent.setFill()
            NSBezierPath(roundedRect: drop, xRadius: 1, yRadius: 1).fill()
        }
        guard lifted == nil else { return }
        for (part, r) in rects() {
            let on = part == pointed
            if on {
                Console.press.setFill()
                NSBezierPath(roundedRect: r, xRadius: 4, yRadius: 4).fill()
            }
            let ink = on ? Console.ink2 : Console.faint
            ink.setFill()
            ink.setStroke()
            switch part {
            case .handle(.table):
                let box = NSBezierPath(roundedRect: CGRect(x: r.midX - 4, y: r.midY - 4, width: 8, height: 8), xRadius: 2, yRadius: 2)
                box.lineWidth = 1.5
                box.stroke()
            case .handle(.row):
                dots(in: r, across: 2, down: 3)
            case .handle(.column):
                dots(in: r, across: 3, down: 2)
            case .addRow, .addColumn:
                let plus = NSBezierPath()
                plus.move(to: CGPoint(x: r.midX - 4, y: r.midY))
                plus.line(to: CGPoint(x: r.midX + 4, y: r.midY))
                plus.move(to: CGPoint(x: r.midX, y: r.midY - 4))
                plus.line(to: CGPoint(x: r.midX, y: r.midY + 4))
                plus.lineWidth = 1.2
                plus.stroke()
            }
        }
    }

    private func dots(in r: CGRect, across: Int, down: Int) {
        let step: CGFloat = 3.5
        let w = CGFloat(across - 1) * step, h = CGFloat(down - 1) * step
        for i in 0..<across {
            for j in 0..<down {
                let c = CGPoint(x: r.midX - w / 2 + CGFloat(i) * step, y: r.midY - h / 2 + CGFloat(j) * step)
                NSBezierPath(ovalIn: CGRect(x: c.x - 1, y: c.y - 1, width: 2, height: 2)).fill()
            }
        }
    }
}
