import Foundation

public struct OwnUndo {
    /// One edit: `from..<from+inserted.utf16.count` now holds `inserted`,
    /// where `removed` used to be.
    struct Step {
        var from: Int
        var removed: String
        var inserted: String
        var at: Date
    }

    /// Each group undoes as one step.
    private var undoStack: [[Step]] = []
    private var redoStack: [[Step]] = []
    private var lastAt = Date.distantPast
    public var groupInterval: TimeInterval = 1.0
    /// Typing that groups by time alone, as into a table's cell, where each
    /// keystroke may also move the cell's padding.
    public var joinTyping = false
    /// Between `beginEdit` and `endEdit`, what's recorded is one step:
    /// whether it has begun.
    private var edit: Bool?

    public init() {}

    public var canUndo: Bool { !undoStack.isEmpty }
    public var canRedo: Bool { !redoStack.isEmpty }

    /// Records a local edit made on `text` (before the change).
    public mutating func record(_ c: TextChange, in text: NSString, now: Date = Date()) {
        let removed = text.substring(with: NSRange(location: c.from, length: c.to - c.from))
        let step = Step(from: c.from, removed: removed, inserted: c.insert, at: now)
        let typingRun = now.timeIntervalSince(lastAt) < groupInterval && !c.insert.contains("\n")
        if let started = edit {
            if started, var group = undoStack.popLast() {
                group.append(step)
                undoStack.append(group)
            } else {
                undoStack.append([step])
            }
            edit = true
        } else if typingRun, var group = undoStack.popLast(), let last = group.last,
           joinTyping || last.from + (last.inserted as NSString).length == c.from || c.to == last.from + (last.inserted as NSString).length {
            group.append(step)
            undoStack.append(group)
        } else {
            undoStack.append([step])
        }
        lastAt = now
        redoStack.removeAll()
    }

    public mutating func breakGroup() {
        lastAt = .distantPast
    }

    /// An edit of several changes (a table moved, a word wrapped in `**`)
    /// undoes as one.
    public mutating func beginEdit() {
        edit = false
    }

    public mutating func endEdit() {
        edit = nil
        lastAt = .distantPast
    }

    /// Shifts recorded edits through a change someone else made.
    public mutating func mapRemote(_ changes: [TextChange]) {
        func map(_ pos: Int, _ assoc: Int) -> Int {
            var delta = 0
            for c in changes {
                if c.from > pos || (c.from == pos && c.to == pos && assoc < 0) { break }
                let ins = (c.insert as NSString).length
                if pos < c.to { return c.from + delta + (assoc > 0 ? ins : 0) }
                delta += ins - (c.to - c.from)
            }
            return pos + delta
        }
        func shift(_ stack: inout [[Step]]) {
            stack = stack.map { group in
                group.map { s in
                    var t = s
                    t.from = map(s.from, -1)
                    return t
                }
            }
        }
        shift(&undoStack)
        shift(&redoStack)
    }

    public mutating func undo() -> [TextChange]? {
        guard let group = undoStack.popLast() else { return nil }
        redoStack.append(group)
        lastAt = .distantPast
        return group.reversed().map { s in
            TextChange(from: s.from, to: s.from + (s.inserted as NSString).length, insert: s.removed)
        }
    }

    public mutating func redo() -> [TextChange]? {
        guard let group = redoStack.popLast() else { return nil }
        undoStack.append(group)
        lastAt = .distantPast
        return group.map { s in
            TextChange(from: s.from, to: s.from + (s.removed as NSString).length, insert: s.inserted)
        }
    }
}
