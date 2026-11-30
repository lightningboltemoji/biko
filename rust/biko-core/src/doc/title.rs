//! Note titles (PLAN §7.5).
//!
//! If the first non-blank line is an ATX level-1 heading, its text with inline
//! markdown stripped is the title. Otherwise the node's `name` is. If both are
//! empty, the title is "Untitled".

use super::text::{TextChange, utf16_len};

pub const UNTITLED: &str = "Untitled";

/// The leading level-1 heading of a note, if it has one.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Heading {
    /// The title text, inline markdown stripped.
    pub title: String,
    /// UTF-16 range of the heading's raw content (after `# `, before any closing `#`s).
    pub content_from: usize,
    pub content_to: usize,
}

/// Finds the leading `# heading`. Only the first non-blank line counts.
pub fn leading_heading(text: &str) -> Option<Heading> {
    let mut offset16 = 0usize;
    for line in text.split_inclusive('\n') {
        let body = line.trim_end_matches(['\n', '\r']);
        if body.trim().is_empty() {
            offset16 += utf16_len(line);
            continue;
        }
        return parse_h1(body).map(|(start, end)| {
            let raw = &body[start..end];
            Heading {
                title: strip_inline(raw).trim().to_string(),
                content_from: offset16 + utf16_len(&body[..start]),
                content_to: offset16 + utf16_len(&body[..end]),
            }
        });
    }
    None
}

/// Byte range of an ATX H1's content within a line, per CommonMark §4.2.
fn parse_h1(line: &str) -> Option<(usize, usize)> {
    let indent = line.len() - line.trim_start_matches(' ').len();
    if indent > 3 {
        return None;
    }
    let rest = &line[indent..];
    if !rest.starts_with('#') || rest.starts_with("##") {
        return None;
    }
    let after = &rest[1..];
    if !(after.is_empty() || after.starts_with(' ') || after.starts_with('\t')) {
        return None;
    }
    let content_start = indent + 1 + (after.len() - after.trim_start_matches([' ', '\t']).len());
    let mut end = line.trim_end_matches([' ', '\t']).len().max(content_start);
    // An optional closing sequence of #s, preceded by a space (or the whole content).
    let trimmed = &line[content_start..end];
    let without_hashes = trimmed.trim_end_matches('#');
    if without_hashes.len() < trimmed.len()
        && (without_hashes.is_empty() || without_hashes.ends_with([' ', '\t']))
    {
        end = content_start + without_hashes.trim_end_matches([' ', '\t']).len();
    }
    Some((content_start, end.max(content_start)))
}

/// The displayed title.
pub fn title(heading: Option<&str>, name: &str) -> String {
    match heading.map(str::trim) {
        Some(h) if !h.is_empty() => h.to_string(),
        _ if !name.trim().is_empty() => name.trim().to_string(),
        _ => UNTITLED.to_string(),
    }
}

/// A rename from the sidebar. With a leading heading, the edit to the body that
/// retitles it; without, `None`, and the caller sets `name` instead.
pub fn rename_change(text: &str, new_title: &str) -> Option<TextChange> {
    let h = leading_heading(text)?;
    Some(TextChange {
        from: h.content_from,
        to: h.content_to,
        insert: escape_inline(new_title.trim()),
    })
}

/// Escapes characters that would otherwise start inline markup, so that
/// `strip_inline(escape_inline(s)) == s`.
pub fn escape_inline(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for ch in s.chars() {
        if matches!(ch, '\\' | '*' | '_' | '`' | '[' | ']' | '<' | '>' | '~' | '!') {
            out.push('\\');
        }
        out.push(ch);
    }
    // A trailing run of #s would be read as a closing sequence.
    if out.ends_with('#') {
        let n = out.len() - out.trim_end_matches('#').len();
        out.truncate(out.len() - n);
        for _ in 0..n {
            out.push_str("\\#");
        }
    }
    out
}

/// Removes inline markdown from heading text: emphasis and strikethrough
/// delimiters, code span backticks, link and image syntax (keeping the text),
/// autolink brackets and backslash escapes. Raw HTML is left as literal text.
pub fn strip_inline(s: &str) -> String {
    let chars: Vec<char> = s.chars().collect();
    let mut out = String::with_capacity(s.len());
    strip_into(&chars, &mut out);
    out
}

fn strip_into(c: &[char], out: &mut String) {
    let mut i = 0;
    while i < c.len() {
        let ch = c[i];
        match ch {
            '\\' if i + 1 < c.len() && c[i + 1].is_ascii_punctuation() => {
                out.push(c[i + 1]);
                i += 2;
            }
            '`' => {
                let run = run_len(c, i, '`');
                if let Some(close) = find_backtick_close(c, i + run, run) {
                    let mut inner: String = c[i + run..close].iter().collect();
                    if inner.len() >= 2 && inner.starts_with(' ') && inner.ends_with(' ') {
                        inner = inner[1..inner.len() - 1].to_string();
                    }
                    out.push_str(&inner);
                    i = close + run;
                } else {
                    for _ in 0..run {
                        out.push('`');
                    }
                    i += run;
                }
            }
            '!' if c.get(i + 1) == Some(&'[') => {
                if let Some((text_end, next)) = link_at(c, i + 1) {
                    strip_into(&c[i + 2..text_end], out);
                    i = next;
                } else {
                    out.push('!');
                    i += 1;
                }
            }
            '[' => {
                if let Some((text_end, next)) = link_at(c, i) {
                    strip_into(&c[i + 1..text_end], out);
                    i = next;
                } else {
                    out.push('[');
                    i += 1;
                }
            }
            '<' => {
                // Autolink <scheme:...> or <user@host>.
                if let Some(close) = c[i + 1..].iter().position(|&x| x == '>') {
                    let inner: String = c[i + 1..i + 1 + close].iter().collect();
                    if is_autolink(&inner) {
                        out.push_str(&inner);
                        i += close + 2;
                        continue;
                    }
                }
                out.push('<');
                i += 1;
            }
            '*' => {
                i += run_len(c, i, '*');
            }
            '~' if c.get(i + 1) == Some(&'~') => {
                i += run_len(c, i, '~');
            }
            '_' => {
                let run = run_len(c, i, '_');
                let before = i.checked_sub(1).map(|j| c[j]);
                let after = c.get(i + run).copied();
                let intraword = before.is_some_and(char::is_alphanumeric)
                    && after.is_some_and(char::is_alphanumeric);
                if intraword {
                    for _ in 0..run {
                        out.push('_');
                    }
                }
                i += run;
            }
            _ => {
                out.push(ch);
                i += 1;
            }
        }
    }
}

fn run_len(c: &[char], i: usize, ch: char) -> usize {
    c[i..].iter().take_while(|&&x| x == ch).count()
}

fn find_backtick_close(c: &[char], from: usize, run: usize) -> Option<usize> {
    let mut j = from;
    while j < c.len() {
        if c[j] == '`' {
            let r = run_len(c, j, '`');
            if r == run {
                return Some(j);
            }
            j += r;
        } else {
            j += 1;
        }
    }
    None
}

/// At `[`, finds `[text](dest)` or `[text][ref]`. Returns the index of the
/// closing `]` and the index after the whole link.
fn link_at(c: &[char], open: usize) -> Option<(usize, usize)> {
    let mut depth = 0;
    let mut j = open;
    let close = loop {
        match c.get(j)? {
            '\\' => j += 1,
            '[' => depth += 1,
            ']' => {
                depth -= 1;
                if depth == 0 {
                    break j;
                }
            }
            _ => {}
        }
        j += 1;
    };
    match c.get(close + 1) {
        Some('(') => {
            let mut depth = 0;
            let mut k = close + 1;
            loop {
                match c.get(k)? {
                    '\\' => k += 1,
                    '(' => depth += 1,
                    ')' => {
                        depth -= 1;
                        if depth == 0 {
                            return Some((close, k + 1));
                        }
                    }
                    _ => {}
                }
                k += 1;
            }
        }
        Some('[') => {
            let end = c[close + 2..].iter().position(|&x| x == ']')?;
            Some((close, close + 2 + end + 1))
        }
        _ => None,
    }
}

fn is_autolink(s: &str) -> bool {
    if s.contains(char::is_whitespace) || s.is_empty() {
        return false;
    }
    if let Some((scheme, _)) = s.split_once(':') {
        return (2..=32).contains(&scheme.len())
            && scheme.chars().next().is_some_and(|c| c.is_ascii_alphabetic())
            && scheme.chars().all(|c| c.is_ascii_alphanumeric() || "+.-".contains(c));
    }
    s.contains('@') && !s.starts_with('@') && !s.ends_with('@')
}

#[cfg(test)]
mod tests {
    use super::*;

    fn t(text: &str) -> Option<String> {
        leading_heading(text).map(|h| h.title)
    }

    #[test]
    fn heading_rules() {
        assert_eq!(t("# Groceries\nmilk"), Some("Groceries".into()));
        assert_eq!(t("\n\n  # Spaced  \n"), Some("Spaced".into()));
        assert_eq!(t("# Closed ##"), Some("Closed".into()));
        assert_eq!(t("# C#"), Some("C#".into()));
        assert_eq!(t("#"), Some("".into()));
        assert_eq!(t("## Level two"), None);
        assert_eq!(t("#hashtag"), None);
        assert_eq!(t("    # code"), None);
        assert_eq!(t("Intro\n# Later"), None);
        assert_eq!(t(""), None);
    }

    #[test]
    fn strips_inline() {
        assert_eq!(strip_inline("**Bold** and *it*"), "Bold and it");
        assert_eq!(strip_inline("`code` ~~gone~~"), "code gone");
        assert_eq!(strip_inline("[Link](http://x.y) ![alt](attachment:A)"), "Link alt");
        assert_eq!(strip_inline("snake_case_name"), "snake_case_name");
        assert_eq!(strip_inline("_under_"), "under");
        assert_eq!(strip_inline(r"\*literal\*"), "*literal*");
        assert_eq!(strip_inline("<https://a.b> <b>raw</b>"), "https://a.b <b>raw</b>");
        assert_eq!(strip_inline("[ref][1] [plain"), "ref [plain");
    }

    #[test]
    fn title_fallbacks() {
        assert_eq!(title(Some("H"), "name"), "H");
        assert_eq!(title(Some("  "), "name"), "name");
        assert_eq!(title(None, ""), UNTITLED);
    }

    #[test]
    fn rename_roundtrips() {
        for new in ["Plain", "With *stars* and _under_", "C#", "a [b] `c` <d> ~e~ \\f !g", "##"] {
            let text = "\n# Old **title** ##\nbody";
            let c = rename_change(text, new).unwrap();
            let edited = c.apply_to(text);
            assert_eq!(t(&edited).as_deref(), Some(new.trim()), "{edited:?}");
            assert!(edited.ends_with("\nbody"));
        }
        assert_eq!(rename_change("no heading", "x"), None);
    }

    #[test]
    fn utf16_ranges() {
        let h = leading_heading("\n# 🙂 Café").unwrap();
        // "\n# " is 3 units; "🙂" is 2, " Café" is 5.
        assert_eq!((h.content_from, h.content_to), (3, 10));
        assert_eq!(h.title, "🙂 Café");
    }
}
