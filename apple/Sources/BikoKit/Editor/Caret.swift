import Foundation

/// A move whose kind decides where its caret lands; others go by the way
/// they went.
enum CaretMotion {
    case vertical, lineStart
}

/// Where the caret may stop in the rendered view (spec/markdown.md): never
/// inside a hidden marker, and on a line's markers only at the line's start,
/// at its text, and between two of a marker's characters. Hidden markers
/// take no room, so the positions around them share one place on screen, and
/// TextKit picks among them by rounding.
struct CaretStops {
    var hidden: [NSRange] = []
    var textStarts: [Int: Int] = [:]

    /// Where a caret moved from `old` to `pos` goes instead. Up and Down never
    /// leave it on a line's markers; a move to the line's start stops at the
    /// text if it was past it, so a second press still reaches the start.
    func place(_ pos: Int, from old: Int, motion: CaretMotion?, in text: NSString) -> Int {
        var line = 0, contentsEnd = 0
        text.getLineStart(&line, end: nil, contentsEnd: &contentsEnd, for: NSRange(location: min(pos, text.length), length: 0))
        if let start = textStarts[line], pos < start {
            switch motion {
            case .vertical: return start
            case .lineStart where old > start && old <= contentsEnd: return start
            default: break
            }
            let space = { (i: Int) in [9, 32].contains(text.character(at: i)) }
            let stop = { (p: Int) in p <= line || p >= start || (!space(p - 1) && !space(p)) }
            var p = pos
            let step = pos >= old ? 1 : -1
            while !stop(p) { p += step }
            return p
        }
        for h in hidden where pos > h.location && pos < NSMaxRange(h) {
            return pos >= old ? NSMaxRange(h) : h.location
        }
        return pos
    }
}
