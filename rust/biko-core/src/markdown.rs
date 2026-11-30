//! Markdown constructs with their source ranges, for the Mac editor's styling
//! (spec/markdown.md §5). The web editor finds the same spans with Lezer; both
//! are checked against `spec/fixtures/markdown.json`.

use crate::doc::text::utf16_len;
use pulldown_cmark::{CodeBlockKind, Event, HeadingLevel, LinkType, Options, Parser, Tag, TagEnd};
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize, Hash)]
#[serde(rename_all = "lowercase")]
pub enum SpanKind {
    Heading,
    Emphasis,
    Strong,
    Strikethrough,
    Code,
    Link,
    Image,
    Autolink,
    Bullet,
    Ordered,
    Task,
    Quote,
    Codeblock,
    Rule,
    Table,
}

/// One construct. Offsets are UTF-16 code units.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Span {
    pub kind: SpanKind,
    pub from: usize,
    pub to: usize,
    pub marks: Vec<(usize, usize)>,
    #[serde(skip_serializing_if = "Option::is_none", default)]
    pub level: Option<u8>,
    #[serde(skip_serializing_if = "Option::is_none", default)]
    pub url: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none", default)]
    pub checked: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none", default)]
    pub lang: Option<String>,
}

impl Span {
    fn new(kind: SpanKind, from: usize, to: usize, marks: Vec<(usize, usize)>) -> Span {
        Span { kind, from, to, marks, level: None, url: None, checked: None, lang: None }
    }
}

/// Converts byte offsets to UTF-16 quickly for increasing positions.
struct Utf16Map<'a> {
    text: &'a str,
}

impl Utf16Map<'_> {
    fn at(&self, byte: usize) -> usize {
        utf16_len(&self.text[..byte.min(self.text.len())])
    }
}

/// Trims trailing newlines (and spaces) from a byte range.
fn trim_end(text: &str, from: usize, mut to: usize) -> usize {
    while to > from && matches!(text.as_bytes()[to - 1], b'\n' | b'\r' | b' ' | b'\t') {
        to -= 1;
    }
    to
}

fn line_end(text: &str, at: usize) -> usize {
    text[at..].find('\n').map_or(text.len(), |i| at + i)
}

fn run(text: &str, at: usize, ch: u8) -> usize {
    text.as_bytes()[at..].iter().take_while(|&&b| b == ch).count()
}

/// All constructs in `text`, sorted by start then kind.
pub fn spans(text: &str) -> Vec<Span> {
    let opts = Options::ENABLE_TABLES | Options::ENABLE_TASKLISTS | Options::ENABLE_STRIKETHROUGH;
    let m = Utf16Map { text };
    let u = |b: usize| m.at(b);
    let events: Vec<(Event, std::ops::Range<usize>)> =
        Parser::new_ext(text, opts).into_offset_iter().collect();
    let mut out = Vec::new();
    let mut lists: Vec<bool> = Vec::new(); // ordered?
    for (i, (ev, r)) in events.iter().enumerate() {
        let (s, e) = (r.start, r.end);
        match ev {
            Event::Start(Tag::Heading { level, .. }) => {
                let lvl = match level {
                    HeadingLevel::H1 => 1,
                    HeadingLevel::H2 => 2,
                    HeadingLevel::H3 => 3,
                    HeadingLevel::H4 => 4,
                    HeadingLevel::H5 => 5,
                    HeadingLevel::H6 => 6,
                };
                let indent = run(text, s, b' ');
                if text.as_bytes().get(s + indent) != Some(&b'#') {
                    continue; // setext
                }
                let end = trim_end(text, s, line_end(text, s));
                let hashes = run(text, s + indent, b'#');
                let mut open_end = s + indent + hashes;
                while open_end < end && matches!(text.as_bytes()[open_end], b' ' | b'\t') {
                    open_end += 1;
                }
                let mut marks = vec![(u(s), u(open_end))];
                // A closing run of #s preceded by a space.
                let body = &text[open_end..end];
                let without = body.trim_end_matches('#');
                if without.len() < body.len()
                    && (without.is_empty() || without.ends_with([' ', '\t']))
                {
                    let close_start = open_end + without.trim_end_matches([' ', '\t']).len();
                    if close_start > open_end || without.is_empty() {
                        marks.push((u(close_start), u(end)));
                    }
                }
                let mut sp = Span::new(SpanKind::Heading, u(s), u(end), marks);
                sp.level = Some(lvl);
                out.push(sp);
            }
            Event::Start(Tag::Emphasis) => {
                out.push(Span::new(
                    SpanKind::Emphasis,
                    u(s),
                    u(e),
                    vec![(u(s), u(s + 1)), (u(e - 1), u(e))],
                ));
            }
            Event::Start(Tag::Strong) => {
                out.push(Span::new(
                    SpanKind::Strong,
                    u(s),
                    u(e),
                    vec![(u(s), u(s + 2)), (u(e - 2), u(e))],
                ));
            }
            Event::Start(Tag::Strikethrough) => {
                let n = run(text, s, b'~').min(2);
                out.push(Span::new(
                    SpanKind::Strikethrough,
                    u(s),
                    u(e),
                    vec![(u(s), u(s + n)), (u(e - n), u(e))],
                ));
            }
            Event::Code(_) => {
                let n = run(text, s, b'`');
                out.push(Span::new(
                    SpanKind::Code,
                    u(s),
                    u(e),
                    vec![(u(s), u(s + n)), (u(e - n), u(e))],
                ));
            }
            Event::Start(Tag::Link { link_type, dest_url, .. })
            | Event::Start(Tag::Image { link_type, dest_url, .. }) => {
                let image = matches!(ev, Event::Start(Tag::Image { .. }));
                let mut sp = if matches!(link_type, LinkType::Autolink | LinkType::Email) {
                    Span::new(
                        SpanKind::Autolink,
                        u(s),
                        u(e),
                        vec![(u(s), u(s + 1)), (u(e - 1), u(e))],
                    )
                } else {
                    let open = if image { 2 } else { 1 };
                    let close = text[s..e].rfind("](").map_or(e, |i| s + i);
                    let kind = if image { SpanKind::Image } else { SpanKind::Link };
                    Span::new(kind, u(s), u(e), vec![(u(s), u(s + open)), (u(close), u(e))])
                };
                sp.url = Some(dest_url.to_string());
                out.push(sp);
            }
            Event::Start(Tag::List(start)) => lists.push(start.is_some()),
            Event::End(TagEnd::List(_)) => {
                lists.pop();
            }
            Event::Start(Tag::Item) => {
                // A task marker before any text makes it a task.
                let checked = events[i + 1..]
                    .iter()
                    .take_while(|(ev, _)| !matches!(ev, Event::Text(_) | Event::End(TagEnd::Item)))
                    .find_map(|(ev, _)| match ev {
                        Event::TaskListMarker(c) => Some(*c),
                        _ => None,
                    });
                let end = trim_end(text, s, line_end(text, s));
                let marker_len = text[s..].bytes().take_while(|b| !b.is_ascii_whitespace()).count();
                let mut mark_end = s + marker_len;
                if text.as_bytes().get(mark_end) == Some(&b' ') {
                    mark_end += 1;
                }
                let kind = if checked.is_some() {
                    // Through the box and the space after it.
                    let close =
                        text[mark_end..end].find(']').map_or(mark_end, |i| mark_end + i + 1);
                    mark_end =
                        if text.as_bytes().get(close) == Some(&b' ') { close + 1 } else { close };
                    SpanKind::Task
                } else if lists.last() == Some(&true) {
                    SpanKind::Ordered
                } else {
                    SpanKind::Bullet
                };
                let mut sp = Span::new(kind, u(s), u(end), vec![(u(s), u(mark_end))]);
                sp.checked = checked;
                out.push(sp);
            }
            Event::Start(Tag::BlockQuote(_)) => {
                let end = trim_end(text, s, e);
                let mut marks = Vec::new();
                let mut at = s;
                while at < end {
                    let le = line_end(text, at).min(end);
                    let line = &text[at..le];
                    let indent = line.len() - line.trim_start().len();
                    if line[indent..].starts_with('>') {
                        let mut me = at + indent + 1;
                        if text.as_bytes().get(me) == Some(&b' ') {
                            me += 1;
                        }
                        marks.push((u(at + indent), u(me)));
                    }
                    at = le + 1;
                }
                out.push(Span::new(SpanKind::Quote, u(s), u(end), marks));
            }
            Event::Start(Tag::CodeBlock(CodeBlockKind::Fenced(lang))) => {
                let end = trim_end(text, s, e);
                let first_end = line_end(text, s).min(end);
                let last_start = text[..end].rfind('\n').map_or(s, |i| i + 1).max(s);
                let mut marks = vec![(u(s), u(first_end))];
                let last = text[last_start..end].trim();
                if last_start > s && (last.starts_with("```") || last.starts_with("~~~")) {
                    marks.push((u(last_start), u(end)));
                }
                let mut sp = Span::new(SpanKind::Codeblock, u(s), u(end), marks);
                sp.lang = Some(lang.to_string());
                out.push(sp);
            }
            Event::Rule => {
                let end = trim_end(text, s, e);
                out.push(Span::new(SpanKind::Rule, u(s), u(end), vec![(u(s), u(end))]));
            }
            Event::Start(Tag::Table(_)) => {
                let end = trim_end(text, s, e);
                out.push(Span::new(SpanKind::Table, u(s), u(end), Vec::new()));
            }
            _ => {}
        }
    }
    out.sort_by_key(|s| (s.from, s.kind));
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[derive(Deserialize)]
    struct Fixture {
        name: String,
        text: String,
        spans: Vec<Span>,
    }

    #[test]
    fn shared_fixtures() {
        let raw = include_str!("../../../spec/fixtures/markdown.json");
        let fixtures: Vec<Fixture> = serde_json::from_str(raw).unwrap();
        assert!(fixtures.len() > 20);
        for f in fixtures {
            let mut want = f.spans.clone();
            want.sort_by_key(|s| (s.from, s.kind));
            assert_eq!(spans(&f.text), want, "fixture {:?}", f.name);
        }
    }
}
