//! Text changes in UTF-16 code units, the unit CodeMirror and NSString share.

use serde::{Deserialize, Serialize};

/// Replace `from..to` with `insert`. In a list of changes, every position
/// refers to the document *before* any of them, and ranges are ascending and
/// don't overlap (CodeMirror's `ChangeSet` order).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct TextChange {
    pub from: usize,
    pub to: usize,
    pub insert: String,
}

impl TextChange {
    pub fn insert(at: usize, s: impl Into<String>) -> TextChange {
        TextChange { from: at, to: at, insert: s.into() }
    }

    pub fn apply_to(&self, s: &str) -> String {
        let mut out = s.to_string();
        splice_utf16(&mut out, self.from, self.to, &self.insert);
        out
    }
}

pub fn utf16_len(s: &str) -> usize {
    s.chars().map(char::len_utf16).sum()
}

/// Byte index of a UTF-16 offset, clamped to the end and floored to a char boundary.
pub fn utf16_to_byte(s: &str, pos: usize) -> usize {
    let mut acc = 0;
    for (i, ch) in s.char_indices() {
        if acc >= pos {
            return i;
        }
        acc += ch.len_utf16();
        if acc > pos {
            // Inside a surrogate pair: floor to the char start.
            return i;
        }
    }
    s.len()
}

pub fn byte_to_utf16(s: &str, byte: usize) -> usize {
    utf16_len(&s[..byte.min(s.len())])
}

pub fn splice_utf16(s: &mut String, from: usize, to: usize, insert: &str) {
    let a = utf16_to_byte(s, from);
    let b = utf16_to_byte(s, to.max(from));
    s.replace_range(a..b, insert);
}

/// Applies changes given in original-document coordinates.
pub fn apply_changes(s: &str, changes: &[TextChange]) -> String {
    let mut out = s.to_string();
    for c in changes.iter().rev() {
        splice_utf16(&mut out, c.from, c.to, &c.insert);
    }
    out
}

/// Maps a position through a list of changes (original coordinates).
/// `assoc < 0` keeps a position at an insertion point before it, `> 0` after.
pub fn map_pos(pos: usize, changes: &[TextChange], assoc: i8) -> usize {
    let mut delta: isize = 0;
    for c in changes {
        if c.from > pos || (c.from == pos && c.to == pos && assoc < 0) {
            break;
        }
        let ins = utf16_len(&c.insert) as isize;
        if pos < c.to {
            // Inside a replaced range: snap to the edge.
            return (c.from as isize + delta + if assoc > 0 { ins } else { 0 }) as usize;
        }
        delta += ins - (c.to - c.from) as isize;
    }
    (pos as isize + delta).max(0) as usize
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn utf16_offsets() {
        let s = "a🙂b";
        assert_eq!(utf16_len(s), 4);
        assert_eq!(utf16_to_byte(s, 1), 1);
        assert_eq!(utf16_to_byte(s, 3), 5);
        assert_eq!(utf16_to_byte(s, 2), 1); // mid-pair floors
        assert_eq!(utf16_to_byte(s, 99), 6);
    }

    #[test]
    fn changes_in_original_coordinates() {
        let s = "hello world";
        let ch = vec![
            TextChange::insert(0, ">> "),
            TextChange { from: 6, to: 11, insert: "there".into() },
        ];
        assert_eq!(apply_changes(s, &ch), ">> hello there");
        assert_eq!(map_pos(5, &ch, 1), 8);
        assert_eq!(map_pos(0, &ch, -1), 0);
        assert_eq!(map_pos(0, &ch, 1), 3);
        assert_eq!(map_pos(8, &ch, 1), 14);
    }
}
