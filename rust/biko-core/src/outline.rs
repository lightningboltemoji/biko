//! What the interface reads off a note's markdown, computed once here so the
//! web and the Mac agree: the outline with its numbers (1, 2, 2.1…), heading
//! anchors for links, word counts, one-line previews, and which sections a
//! change touched.

use crate::doc::text::utf16_len;
use crate::doc::title::{leading_heading, strip_inline};
use pulldown_cmark::{Event, Options, Parser, Tag, TagEnd};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;

fn options() -> Options {
    Options::ENABLE_TABLES | Options::ENABLE_TASKLISTS | Options::ENABLE_STRIKETHROUGH
}

/// One heading in a note's outline.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct OutlineItem {
    pub level: u8,
    /// "1", "2", "2.1": numbered by depth below the shallowest heading.
    pub number: String,
    pub title: String,
    /// The anchor a link to this heading carries, unique within the note.
    pub slug: String,
    /// UTF-16 offset of the heading line's start.
    pub from: usize,
    /// Zero-based line of the heading.
    pub line: u32,
}

struct RawHeading {
    level: u8,
    title: String,
    byte: usize,
}

fn raw_headings(text: &str) -> Vec<RawHeading> {
    let mut out = Vec::new();
    let mut current: Option<RawHeading> = None;
    for (ev, range) in Parser::new_ext(text, options()).into_offset_iter() {
        match ev {
            Event::Start(Tag::Heading { level, .. }) => {
                current = Some(RawHeading {
                    level: level as u8,
                    title: String::new(),
                    byte: range.start,
                });
            }
            Event::End(TagEnd::Heading(_)) => {
                if let Some(mut h) = current.take() {
                    h.title = h.title.split_whitespace().collect::<Vec<_>>().join(" ");
                    out.push(h);
                }
            }
            Event::Text(t) | Event::Code(t) | Event::InlineHtml(t) => {
                if let Some(h) = current.as_mut() {
                    h.title.push_str(&t);
                }
            }
            Event::SoftBreak | Event::HardBreak => {
                if let Some(h) = current.as_mut() {
                    h.title.push(' ');
                }
            }
            _ => {}
        }
    }
    out
}

/// A heading's anchor: lower case, letters and digits kept, every other run
/// of characters one hyphen. "Day 2 · Strategy" is `day-2-strategy`.
pub fn slug(title: &str) -> String {
    let mut out = String::new();
    let mut gap = false;
    for c in title.chars() {
        if c.is_alphanumeric() {
            if gap && !out.is_empty() {
                out.push('-');
            }
            gap = false;
            out.extend(c.to_lowercase());
        } else {
            gap = true;
        }
    }
    out
}

/// The note's headings in order, without its title (the leading `# heading`).
pub fn outline(text: &str) -> Vec<OutlineItem> {
    let mut heads = raw_headings(text);
    // The title heading is the note's name, not a section of it.
    if leading_heading(text).is_some() {
        let title_byte = text.len() - text.trim_start().len();
        if heads.first().is_some_and(|h| h.level == 1 && h.byte <= title_byte + 3) {
            heads.remove(0);
        }
    }
    let base = heads.iter().map(|h| h.level).min().unwrap_or(1);
    let mut counters: Vec<u32> = Vec::new();
    let mut prev_depth: Option<usize> = None;
    let mut slugs: Vec<String> = Vec::new();
    let mut out = Vec::new();
    let mut line = 0u32;
    let mut scanned = 0usize;
    for h in heads {
        // A jump of more than one level reads as one level deeper.
        let want = (h.level - base) as usize;
        let depth = match prev_depth {
            Some(p) => want.min(p + 1),
            None => 0,
        };
        prev_depth = Some(depth);
        counters.truncate(depth + 1);
        while counters.len() <= depth {
            counters.push(0);
        }
        counters[depth] += 1;
        let number = counters.iter().map(|n| n.to_string()).collect::<Vec<_>>().join(".");
        let mut s = slug(&h.title);
        if s.is_empty() {
            s = "section".into();
        }
        let mut unique = s.clone();
        let mut n = 1;
        while slugs.contains(&unique) {
            unique = format!("{s}-{n}");
            n += 1;
        }
        slugs.push(unique.clone());
        line += text[scanned..h.byte].matches('\n').count() as u32;
        scanned = h.byte;
        out.push(OutlineItem {
            level: h.level,
            number,
            title: h.title,
            slug: unique,
            from: utf16_len(&text[..h.byte]),
            line,
        });
    }
    out
}

fn is_fence(line: &str) -> bool {
    let t = line.trim_start();
    t.starts_with("```") || t.starts_with("~~~")
}

fn is_table_rule(line: &str) -> bool {
    let t = line.trim();
    t.contains('-') && t.chars().all(|c| matches!(c, '|' | '-' | ':' | ' '))
}

/// Words in a note, the way a reader counts them: markers, fences and table
/// rules aren't words, and a word needs a letter or a digit.
pub fn word_count(text: &str) -> u32 {
    text.lines()
        .filter(|l| !is_fence(l) && !is_table_rule(l))
        .map(strip_block)
        .flat_map(str::split_whitespace)
        .filter(|w| w.chars().any(char::is_alphanumeric))
        .count() as u32
}

/// Removes a line's block markers: heading `#`s, quote `>`s, list bullets,
/// numbers and task boxes.
fn strip_block(line: &str) -> &str {
    let mut t = line.trim_start();
    loop {
        let before = t;
        t = t.trim_start_matches('>').trim_start();
        if let Some(r) =
            t.strip_prefix("- ").or_else(|| t.strip_prefix("* ")).or_else(|| t.strip_prefix("+ "))
        {
            t = r.trim_start();
        }
        let digits = t.chars().take_while(char::is_ascii_digit).count();
        if digits > 0 && (t[digits..].starts_with(". ") || t[digits..].starts_with(") ")) {
            t = t[digits + 2..].trim_start();
        }
        for b in ["[ ] ", "[x] ", "[X] "] {
            if let Some(r) = t.strip_prefix(b) {
                t = r;
            }
        }
        if t == before {
            break;
        }
    }
    let hashes = t.chars().take_while(|&c| c == '#').count();
    if hashes > 0 && hashes <= 6 && t[hashes..].starts_with([' ', '\t']) {
        t = t[hashes..].trim_start();
    }
    t
}

/// The note's first lines of prose after its title, without markdown, on one
/// line and at most `max` characters (an ellipsis marks a cut).
pub fn preview(text: &str, max: usize) -> String {
    let title_line =
        leading_heading(text).map(|_| text.lines().position(|l| !l.trim().is_empty()).unwrap_or(0));
    let mut out = String::new();
    let mut in_fence = false;
    for (i, line) in text.lines().enumerate() {
        if Some(i) == title_line {
            continue;
        }
        if is_fence(line) {
            in_fence = !in_fence;
            continue;
        }
        if in_fence || is_table_rule(line) {
            continue;
        }
        let s = strip_inline(strip_block(line)).trim().to_string();
        let s = s.trim_matches('|').trim().to_string();
        if s.is_empty() {
            continue;
        }
        if !out.is_empty() {
            out.push(' ');
        }
        out.push_str(&s);
        if out.chars().count() >= max {
            break;
        }
    }
    let out: String = out.split_whitespace().collect::<Vec<_>>().join(" ");
    if out.chars().count() > max {
        let cut: String = out.chars().take(max.saturating_sub(1)).collect();
        format!("{}…", cut.trim_end())
    } else {
        out
    }
}

// ------------------------------------------------------- changes by section

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum SectionChangeKind {
    Added,
    Changed,
    Removed,
}

/// A section that a change touched, for "CHANGED IN 18:30".
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SectionChange {
    pub kind: SectionChangeKind,
    /// The section's outline number; empty for what comes before the first
    /// heading.
    pub number: String,
    pub title: String,
    pub slug: String,
    pub added: u32,
    pub removed: u32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum LineOp {
    Same,
    Added,
    Removed,
}

/// Encodes each line as one character, the same line always as the same one.
fn encode_lines<'a>(
    lines: &[&'a str],
    table: &mut HashMap<&'a str, char>,
    next: &mut u32,
) -> String {
    lines
        .iter()
        .map(|l| {
            *table.entry(l).or_insert_with(|| {
                let c = char::from_u32(*next).unwrap_or('\u{FFFD}');
                *next += 1;
                c
            })
        })
        .collect()
}

/// A line-level diff, as a sequence of (op, line index in its text). Blank
/// lines are left out: moving a paragraph break isn't a change worth counting.
fn line_diff(before: &str, after: &str) -> Vec<(LineOp, usize)> {
    // Each distinct line becomes one character in a private use plane, so a
    // character diff of the two encodings is a line diff.
    let b_lines: Vec<&str> = before.lines().collect();
    let a_lines: Vec<&str> = after.lines().collect();
    let mut table: HashMap<&str, char> = HashMap::new();
    let mut next: u32 = 0xF0000;
    let b_enc = encode_lines(&b_lines, &mut table, &mut next);
    let a_enc = encode_lines(&a_lines, &mut table, &mut next);
    let mut out = Vec::with_capacity(b_lines.len().max(a_lines.len()));
    let (mut bi, mut ai) = (0usize, 0usize);
    for chunk in dissimilar::diff(&b_enc, &a_enc) {
        match chunk {
            dissimilar::Chunk::Equal(s) => {
                for _ in s.chars() {
                    out.push((LineOp::Same, ai));
                    bi += 1;
                    ai += 1;
                }
            }
            dissimilar::Chunk::Insert(s) => {
                for _ in s.chars() {
                    if !a_lines[ai].trim().is_empty() {
                        out.push((LineOp::Added, ai));
                    }
                    ai += 1;
                }
            }
            dissimilar::Chunk::Delete(s) => {
                for _ in s.chars() {
                    if !b_lines[bi].trim().is_empty() {
                        out.push((LineOp::Removed, bi));
                    }
                    bi += 1;
                }
            }
        }
    }
    out
}

/// Lines added and removed between two texts, blank lines aside.
pub fn line_stats(before: &str, after: &str) -> (u32, u32) {
    let mut added = 0;
    let mut removed = 0;
    for (op, _) in line_diff(before, after) {
        match op {
            LineOp::Added => added += 1,
            LineOp::Removed => removed += 1,
            LineOp::Same => {}
        }
    }
    (added, removed)
}

/// The sections of `after` that differ from `before`, in order, with the
/// lines added and removed in each, followed by sections that went away.
pub fn changed_sections(before: &str, after: &str) -> Vec<SectionChange> {
    let after_outline = outline(after);
    let before_outline = outline(before);
    // The section a line belongs to: the last heading at or above it.
    let section_of = |ol: &[OutlineItem], line: usize| -> Option<usize> {
        ol.iter().rposition(|h| (h.line as usize) <= line)
    };
    let preamble_title = leading_heading(after)
        .map(|h| h.title)
        .unwrap_or_else(|| crate::doc::title::UNTITLED.to_string());
    let n = after_outline.len();
    // Index n stands for the preamble.
    let mut added = vec![0u32; n + 1];
    let mut removed = vec![0u32; n + 1];
    let mut heading_added = vec![false; n];
    let mut gone: Vec<usize> = Vec::new();
    let mut cursor = 0usize; // the current line in `after`
    for (op, idx) in line_diff(before, after) {
        match op {
            LineOp::Same => cursor = idx + 1,
            LineOp::Added => {
                cursor = idx + 1;
                let s = section_of(&after_outline, idx);
                match s {
                    Some(s) => {
                        added[s] += 1;
                        if after_outline[s].line as usize == idx {
                            heading_added[s] = true;
                        }
                    }
                    None => added[n] += 1,
                }
            }
            LineOp::Removed => {
                if let Some(b) = before_outline.iter().position(|h| h.line as usize == idx) {
                    gone.push(b);
                }
                match section_of(&after_outline, cursor.saturating_sub(1)) {
                    Some(s) if cursor > 0 => removed[s] += 1,
                    _ => removed[n] += 1,
                }
            }
        }
    }
    let mut out = Vec::new();
    if added[n] + removed[n] > 0 {
        out.push(SectionChange {
            kind: SectionChangeKind::Changed,
            number: String::new(),
            title: preamble_title,
            slug: String::new(),
            added: added[n],
            removed: removed[n],
        });
    }
    for (i, h) in after_outline.iter().enumerate() {
        if added[i] + removed[i] == 0 {
            continue;
        }
        out.push(SectionChange {
            kind: if heading_added[i] {
                SectionChangeKind::Added
            } else {
                SectionChangeKind::Changed
            },
            number: h.number.clone(),
            title: h.title.clone(),
            slug: h.slug.clone(),
            added: added[i],
            removed: removed[i],
        });
    }
    for b in gone {
        let h = &before_outline[b];
        // A heading that was only rewritten shows as its new section already.
        if after_outline.iter().any(|a| a.title == h.title) {
            continue;
        }
        out.push(SectionChange {
            kind: SectionChangeKind::Removed,
            number: h.number.clone(),
            title: h.title.clone(),
            slug: h.slug.clone(),
            added: 0,
            removed: 0,
        });
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    const NOTE: &str = "# Lisbon offsite\n\nThree days in March.\n\n## Goals\n\n- Agree on bets\n\n## Agenda\n\n### Day 1 · Arrive\n\nCheck in.\n\n### Day 2 · Strategy\n\nReview.\n\n## Logistics\n\n```\n# not a heading\n```\n";

    #[test]
    fn numbers_headings_below_the_title() {
        let ol = outline(NOTE);
        let got: Vec<(&str, &str, &str)> =
            ol.iter().map(|h| (h.number.as_str(), h.title.as_str(), h.slug.as_str())).collect();
        assert_eq!(
            got,
            vec![
                ("1", "Goals", "goals"),
                ("2", "Agenda", "agenda"),
                ("2.1", "Day 1 · Arrive", "day-1-arrive"),
                ("2.2", "Day 2 · Strategy", "day-2-strategy"),
                ("3", "Logistics", "logistics"),
            ]
        );
        assert_eq!(ol[0].line, 4);
        assert_eq!(ol[2].line, 10);
        assert_eq!(ol[0].from, NOTE.find("## Goals").unwrap());
    }

    #[test]
    fn outline_edge_cases() {
        // No title: the H1s are sections.
        let ol = outline("Intro\n\n# One\n\n# Two\n\n### Deep\n");
        let nums: Vec<&str> = ol.iter().map(|h| h.number.as_str()).collect();
        assert_eq!(nums, vec!["1", "2", "2.1"]);
        // Duplicate titles get unique anchors; inline markdown is stripped.
        let ol = outline("# T\n\n## **Notes**\n\n## Notes\n\n## `code` and [a link](x)\n");
        let slugs: Vec<&str> = ol.iter().map(|h| h.slug.as_str()).collect();
        assert_eq!(slugs, vec!["notes", "notes-1", "code-and-a-link"]);
        assert_eq!(ol[2].title, "code and a link");
        assert!(outline("").is_empty());
    }

    #[test]
    fn counts_words() {
        assert_eq!(word_count(""), 0);
        assert_eq!(word_count("# Title\n\n- [ ] Buy milk\n- [x] **Eggs**"), 4);
        assert_eq!(word_count("| A | B |\n| - | - |\n| one | two |"), 4);
        assert_eq!(word_count("```rust\nfn main() {}\n```"), 2);
        assert_eq!(word_count("café — naïve 42"), 3);
    }

    #[test]
    fn previews_skip_the_title_and_markers() {
        assert_eq!(
            preview(NOTE, 140),
            "Three days in March. Goals Agree on bets Agenda Day 1 · Arrive Check in. Day 2 · Strategy Review. Logistics"
        );
        assert_eq!(preview("# Only a title", 140), "");
        assert_eq!(preview("Plain **bold** and [link](u)", 140), "Plain bold and link");
        let long = "word ".repeat(100);
        let p = preview(&long, 20);
        assert!(p.ends_with('…') && p.chars().count() <= 20);
        assert_eq!(preview("> - [ ] quoted task", 140), "quoted task");
    }

    #[test]
    fn sections_a_change_touched() {
        let before = "# T\n\nIntro\n\n## Goals\n\n- a\n\n## Logistics\n\nold row\n";
        let after = "# T\n\nIntro\n\n## Goals\n\n- a\n- b\n\n## Logistics\n\nnew row\n\n## Open questions\n\n- [ ] q\n";
        let ch = changed_sections(before, after);
        let got: Vec<(SectionChangeKind, &str, u32, u32)> =
            ch.iter().map(|c| (c.kind, c.title.as_str(), c.added, c.removed)).collect();
        assert_eq!(
            got,
            vec![
                (SectionChangeKind::Changed, "Goals", 1, 0),
                (SectionChangeKind::Changed, "Logistics", 1, 1),
                (SectionChangeKind::Added, "Open questions", 2, 0),
            ]
        );
        assert_eq!(line_stats(before, after), (4, 1));
        // A section that went away.
        let ch = changed_sections(after, before);
        assert!(
            ch.iter().any(|c| c.kind == SectionChangeKind::Removed && c.title == "Open questions")
        );
        assert!(changed_sections(NOTE, NOTE).is_empty());
    }
}
