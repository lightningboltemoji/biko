//! Markdown editing helpers both editors use, so Enter, Tab, ⌘B and friends
//! behave identically on the web and the Mac (PLAN §12.5).
//!
//! Every function takes the whole text and UTF-16 offsets and returns the
//! changes to apply plus where the selection goes, or `None` to fall back to
//! the editor's default behaviour.

use super::text::{TextChange, apply_changes, map_pos, utf16_len, utf16_to_byte};
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Edit {
    pub changes: Vec<TextChange>,
    pub anchor: usize,
    pub head: usize,
}

/// A parsed list or quote prefix at the start of a line.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Prefix {
    /// Leading spaces.
    indent: String,
    /// `>` markers (with their spaces), for quotes; may precede a list marker.
    quote: String,
    kind: Marker,
    /// Byte length of the whole prefix, including the space after the marker.
    len: usize,
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum Marker {
    None,
    Bullet(char),
    Ordered { n: u64, delim: char },
}

impl Prefix {
    fn is_task(line: &str, p: &Prefix) -> bool {
        matches!(p.kind, Marker::Bullet(_) | Marker::Ordered { .. })
            && task_box(&line[p.len..]).is_some()
    }

    /// The prefix for the next line.
    fn continued(&self, task: bool) -> String {
        let mut s = format!("{}{}", self.indent, self.quote);
        match self.kind {
            Marker::None => {}
            Marker::Bullet(c) => {
                s.push(c);
                s.push(' ');
            }
            Marker::Ordered { n, delim } => {
                s.push_str(&format!("{}{delim} ", n + 1));
            }
        }
        if task {
            s.push_str("[ ] ");
        }
        s
    }
}

fn parse_prefix(line: &str) -> Option<Prefix> {
    let indent_len = line.len() - line.trim_start_matches(' ').len();
    let mut i = indent_len;
    let b = line.as_bytes();
    let mut quote = String::new();
    while i < b.len() && b[i] == b'>' {
        quote.push('>');
        i += 1;
        if i < b.len() && b[i] == b' ' {
            quote.push(' ');
            i += 1;
        }
    }
    let rest = &line[i..];
    let rb = rest.as_bytes();
    // Bullet
    if let Some(&c) = rb.first()
        && matches!(c, b'-' | b'*' | b'+')
        && (rb.len() == 1 || rb[1] == b' ')
        && !is_rule(rest)
    {
        let len = i + 1 + usize::from(rb.len() > 1);
        return Some(Prefix {
            indent: line[..indent_len].to_string(),
            quote,
            kind: Marker::Bullet(c as char),
            len,
        });
    }
    // Ordered
    let digits = rb.iter().take_while(|c| c.is_ascii_digit()).count();
    if (1..=9).contains(&digits)
        && rb.get(digits).is_some_and(|&d| d == b'.' || d == b')')
        && (rb.len() == digits + 1 || rb[digits + 1] == b' ')
    {
        let n = rest[..digits].parse().ok()?;
        let delim = rb[digits] as char;
        let len = i + digits + 1 + usize::from(rb.len() > digits + 1);
        return Some(Prefix {
            indent: line[..indent_len].to_string(),
            quote,
            kind: Marker::Ordered { n, delim },
            len,
        });
    }
    if !quote.is_empty() {
        return Some(Prefix {
            indent: line[..indent_len].to_string(),
            quote,
            kind: Marker::None,
            len: i,
        });
    }
    None
}

fn is_rule(s: &str) -> bool {
    let t: String = s.chars().filter(|c| !c.is_whitespace()).collect();
    t.len() >= 3 && (t.chars().all(|c| c == '-') || t.chars().all(|c| c == '*'))
}

/// `[ ] ` or `[x] ` at the start of `s`: returns the byte length and whether checked.
fn task_box(s: &str) -> Option<(usize, bool)> {
    let b = s.as_bytes();
    if b.len() >= 3 && b[0] == b'[' && b[2] == b']' && matches!(b[1], b' ' | b'x' | b'X') {
        let len = if b.len() > 3 && b[3] == b' ' { 4 } else { 3 };
        if len == 3 && b.len() > 3 {
            return None;
        }
        return Some((len, b[1] != b' '));
    }
    None
}

/// The line containing UTF-16 offset `pos`: (byte start, byte end excluding the newline).
fn line_at(text: &str, pos16: usize) -> (usize, usize) {
    let pos = utf16_to_byte(text, pos16);
    let start = text[..pos].rfind('\n').map_or(0, |i| i + 1);
    let end = text[pos..].find('\n').map_or(text.len(), |i| pos + i);
    (start, end)
}

fn u16(text: &str, byte: usize) -> usize {
    utf16_len(&text[..byte])
}

/// Enter in a list, task or quote continues it; Enter on an empty item ends it.
/// Applies only to an empty selection.
pub fn enter(text: &str, from: usize, to: usize) -> Option<Edit> {
    if from != to {
        return None;
    }
    let (ls, le) = line_at(text, from);
    let line = &text[ls..le];
    let p = parse_prefix(line)?;
    let cursor = utf16_to_byte(text, from);
    if cursor < ls + p.len {
        return None; // cursor inside the marker: plain newline
    }
    let task = Prefix::is_task(line, &p);
    let content_start = ls + p.len + if task { task_box(&line[p.len..]).unwrap().0 } else { 0 };
    let empty = text[content_start..le].trim().is_empty();
    if empty {
        // End the list: clear the marker. Inside a quote, step one level out.
        // At the top level, leave a blank line, so what's typed next starts a
        // new paragraph instead of continuing the list or quote lazily.
        let replacement = if !p.quote.is_empty() && p.kind != Marker::None {
            p.quote.clone()
        } else {
            "\n".to_string()
        };
        let c = TextChange { from: u16(text, ls), to: u16(text, le), insert: replacement.clone() };
        let caret = u16(text, ls) + utf16_len(&replacement);
        return Some(Edit { changes: vec![c], anchor: caret, head: caret });
    }
    let ins = format!("\n{}", p.continued(task));
    let caret = from + utf16_len(&ins);
    Some(Edit { changes: vec![TextChange::insert(from, ins)], anchor: caret, head: caret })
}

/// Tab / Shift-Tab on list lines: indent or outdent every selected list line.
pub fn indent(text: &str, from: usize, to: usize, outdent: bool) -> Option<Edit> {
    let (start, _) = line_at(text, from);
    let (_, end) = line_at(text, to);
    let mut changes = Vec::new();
    let mut offset = start;
    let mut prev_width: Option<usize> = None;
    // Width of the previous list item's marker, to nest under its content.
    if let Some(before) = text[..start].strip_suffix('\n') {
        let ps = before.rfind('\n').map_or(0, |i| i + 1);
        if let Some(p) = parse_prefix(&before[ps..])
            && p.kind != Marker::None
        {
            prev_width = Some(p.len - p.indent.len() - p.quote.len());
        }
    }
    for line in text[start..end].split('\n') {
        if let Some(p) = parse_prefix(line)
            && p.kind != Marker::None
        {
            let width = prev_width.unwrap_or(2).clamp(2, 4);
            let at = u16(text, offset);
            if outdent {
                let remove = p.indent.len().min(width);
                if remove > 0 {
                    changes.push(TextChange { from: at, to: at + remove, insert: String::new() });
                }
            } else {
                changes.push(TextChange::insert(at, " ".repeat(width)));
            }
        }
        offset += line.len() + 1;
    }
    if changes.is_empty() {
        return None;
    }
    Some(Edit { anchor: map_pos(from, &changes, 1), head: map_pos(to, &changes, 1), changes })
}

/// Toggles `[ ]` ↔ `[x]` on the task at UTF-16 offset `pos` (anywhere in its line).
pub fn toggle_task(text: &str, pos: usize) -> Option<TextChange> {
    let (ls, le) = line_at(text, pos);
    let line = &text[ls..le];
    let p = parse_prefix(line)?;
    let (_, checked) = task_box(&line[p.len..])?;
    let at = u16(text, ls + p.len + 1);
    Some(TextChange { from: at, to: at + 1, insert: if checked { " " } else { "x" }.into() })
}

/// ⌘B / ⌘I: wrap the selection in `marker`, or unwrap it if already wrapped.
/// With an empty selection, inserts a pair and puts the caret between.
pub fn toggle_wrap(text: &str, from: usize, to: usize, marker: &str) -> Edit {
    let m = utf16_len(marker);
    let ch = marker.chars().next().expect("non-empty marker");
    let a = utf16_to_byte(text, from);
    let b = utf16_to_byte(text, to);
    let sel = &text[a..b];
    // A run of marker characters matches `marker` alone, or as part of `***`
    // (bold and italic together). A `**` run never matches `*`.
    let matches = |run: usize| run == marker.len() || run == 3;

    // The selection includes the markers: strip them.
    let rs = sel.chars().take_while(|&c| c == ch).count();
    let re = sel.chars().rev().take_while(|&c| c == ch).count();
    if rs == re && matches(rs) && sel.len() > 2 * rs {
        let changes = vec![
            TextChange { from, to: from + m, insert: String::new() },
            TextChange { from: to - m, to, insert: String::new() },
        ];
        return Edit { changes, anchor: from, head: to - 2 * m };
    }
    // The markers sit just outside the selection: remove them.
    let rl = text[..a].chars().rev().take_while(|&c| c == ch).count();
    let rr = text[b..].chars().take_while(|&c| c == ch).count();
    if rl == rr && matches(rl) && !sel.is_empty() {
        let changes = vec![
            TextChange { from: from - m, to: from, insert: String::new() },
            TextChange { from: to, to: to + m, insert: String::new() },
        ];
        return Edit { changes, anchor: from - m, head: to - m };
    }
    let changes = vec![TextChange::insert(from, marker), TextChange::insert(to, marker)];
    Edit { changes, anchor: from + m, head: to + m }
}

/// ⌘K: turn the selection into `[selection](url)` and select `url`.
pub fn wrap_link(text: &str, from: usize, to: usize) -> Edit {
    let a = utf16_to_byte(text, from);
    let b = utf16_to_byte(text, to);
    let sel = &text[a..b];
    let looks_like_url = sel.starts_with("http://") || sel.starts_with("https://");
    if looks_like_url {
        let ins = format!("[]({sel})");
        let changes = vec![TextChange { from, to, insert: ins }];
        return Edit { changes, anchor: from + 1, head: from + 1 };
    }
    let changes = vec![TextChange::insert(from, "["), TextChange::insert(to, "](url)")];
    let url_start = to + 3;
    Edit { changes, anchor: url_start, head: url_start + 3 }
}

/// Applies an edit to a string (for tests and the Mac editor's model checks).
pub fn apply(text: &str, e: &Edit) -> String {
    apply_changes(text, &e.changes)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// `|` marks the caret in both input and expected output.
    fn run_enter(input: &str) -> Option<String> {
        let at = utf16_len(&input[..input.find('|').unwrap()]);
        let text = input.replace('|', "");
        enter(&text, at, at).map(|e| {
            let mut out = apply(&text, &e);
            let b = utf16_to_byte(&out, e.head);
            out.insert(b, '|');
            out
        })
    }

    #[test]
    fn enter_continues_lists() {
        assert_eq!(run_enter("- milk|").as_deref(), Some("- milk\n- |"));
        assert_eq!(run_enter("  * a|").as_deref(), Some("  * a\n  * |"));
        assert_eq!(run_enter("9. nine|").as_deref(), Some("9. nine\n10. |"));
        assert_eq!(run_enter("1) one|").as_deref(), Some("1) one\n2) |"));
        assert_eq!(run_enter("- [x] done|").as_deref(), Some("- [x] done\n- [ ] |"));
        assert_eq!(run_enter("> quoted|").as_deref(), Some("> quoted\n> |"));
        assert_eq!(run_enter("> - in quote|").as_deref(), Some("> - in quote\n> - |"));
        assert_eq!(run_enter("- spl|it").as_deref(), Some("- spl\n- |it"));
    }

    #[test]
    fn enter_on_empty_item_ends_list() {
        assert_eq!(run_enter("- a\n- |").as_deref(), Some("- a\n\n|"));
        assert_eq!(run_enter("- a\n- [ ] |").as_deref(), Some("- a\n\n|"));
        assert_eq!(run_enter("> a\n> |").as_deref(), Some("> a\n\n|"));
        assert_eq!(run_enter("> - a\n> - |").as_deref(), Some("> - a\n> |"));
    }

    #[test]
    fn enter_ignores_non_lists() {
        assert_eq!(run_enter("plain|"), None);
        assert_eq!(run_enter("---|"), None);
        assert_eq!(run_enter("-not a list|"), None);
    }

    #[test]
    fn indent_and_outdent() {
        let t = "- a\n- b";
        let e = indent(t, 6, 6, false).unwrap();
        assert_eq!(apply(t, &e), "- a\n  - b");
        assert_eq!(e.head, 8);
        let t2 = apply(t, &e);
        let e2 = indent(&t2, 8, 8, true).unwrap();
        assert_eq!(apply(&t2, &e2), "- a\n- b");
        let t3 = "1. a\n2. b";
        assert_eq!(apply(t3, &indent(t3, 7, 7, false).unwrap()), "1. a\n   2. b");
        assert!(indent("plain", 0, 0, false).is_none());
    }

    #[test]
    fn tasks_toggle() {
        let t = "- [ ] buy milk";
        let c = toggle_task(t, 10).unwrap();
        assert_eq!(c.apply_to(t), "- [x] buy milk");
        assert_eq!(toggle_task(&c.apply_to(t), 0).unwrap().apply_to(&c.apply_to(t)), t);
        assert!(toggle_task("- plain", 3).is_none());
    }

    #[test]
    fn wrapping() {
        let t = "say hello now";
        let e = toggle_wrap(t, 4, 9, "**");
        assert_eq!(apply(t, &e), "say **hello** now");
        assert_eq!((e.anchor, e.head), (6, 11));
        let t2 = apply(t, &e);
        let e2 = toggle_wrap(&t2, 6, 11, "**");
        assert_eq!(apply(&t2, &e2), t);
        let e3 = toggle_wrap(&t2, 4, 13, "**");
        assert_eq!(apply(&t2, &e3), t);
        // Italic inside bold isn't mistaken for unwrapping.
        let e4 = toggle_wrap(&t2, 6, 11, "*");
        assert_eq!(apply(&t2, &e4), "say ***hello*** now");
        let empty = toggle_wrap("ab", 1, 1, "*");
        assert_eq!(apply("ab", &empty), "a**b");
        assert_eq!(empty.head, 2);
    }

    #[test]
    fn links() {
        let t = "see docs";
        let e = wrap_link(t, 4, 8);
        assert_eq!(apply(t, &e), "see [docs](url)");
        assert_eq!((e.anchor, e.head), (11, 14));
        let u = "https://x.y";
        assert_eq!(apply(u, &wrap_link(u, 0, 11)), "[](https://x.y)");
    }
}
