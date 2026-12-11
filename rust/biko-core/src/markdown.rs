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
    Url,
    Bullet,
    Ordered,
    Task,
    Quote,
    Codeblock,
    Rule,
    Table,
}

/// Offsets are UTF-16 code units.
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

/// The UTF-16 offset of every byte offset, through the end of the text.
struct Utf16Map(Vec<u32>);

impl Utf16Map {
    fn new(text: &str) -> Utf16Map {
        let mut at = Vec::with_capacity(text.len() + 1);
        let mut u = 0;
        for ch in text.chars() {
            at.extend(std::iter::repeat_n(u, ch.len_utf8()));
            u += ch.len_utf16() as u32;
        }
        at.push(u);
        Utf16Map(at)
    }

    fn at(&self, byte: usize) -> usize {
        self.0[byte.min(self.0.len() - 1)] as usize
    }
}

fn trim_end(text: &str, from: usize, mut to: usize) -> usize {
    while to > from && matches!(text.as_bytes()[to - 1], b'\n' | b'\r' | b' ' | b'\t') {
        to -= 1;
    }
    to
}

fn line_end(text: &str, at: usize) -> usize {
    text[at..].find('\n').map_or(text.len(), |i| at + i)
}

/// Past a line's marks for `depth` quotes, and the space after each.
fn past_quotes(text: &str, mut at: usize, depth: usize) -> usize {
    let b = text.as_bytes();
    for _ in 0..depth {
        let mark = at + run(text, at, b' ');
        if b.get(mark) != Some(&b'>') {
            break;
        }
        at = mark + 1 + usize::from(b.get(mark + 1) == Some(&b' '));
    }
    at
}

fn run(text: &str, at: usize, ch: u8) -> usize {
    text.as_bytes()[at..].iter().take_while(|&&b| b == ch).count()
}

// ---------------------------------------------------------------- bare URLs
//
// GFM's extended autolinks, found as Lezer's GFM extension finds them (the
// web editor's parser), since pulldown-cmark doesn't: `www.`, `http://` and
// `https://` URLs, `mailto:` and `xmpp:` addresses, and bare email addresses.

/// JavaScript's `\w`: ASCII letters, digits and `_`.
fn is_word(b: u8) -> bool {
    b.is_ascii_alphanumeric() || b == b'_'
}

fn label_end(b: &[u8], at: usize, end: usize) -> usize {
    let mut i = at;
    while i < end && (is_word(b[i]) || b[i] == b'-') {
        i += 1;
    }
    i
}

/// Where a URL's host and path end, from just past `www.` or the scheme, or
/// None: `[\w-]+(\.[\w-]+)+(:\d+)?(\/[^\s<]*)?`, its last two host labels
/// free of `_`, less trailing punctuation.
fn url_end(text: &str, from: usize, end: usize) -> Option<usize> {
    let b = text.as_bytes();
    let first = label_end(b, from, end);
    if first == from {
        return None;
    }
    // The labels, each start kept, so the last two can be checked.
    let mut starts = vec![from];
    let mut i = first;
    while i < end && b[i] == b'.' {
        let e = label_end(b, i + 1, end);
        if e == i + 1 {
            break;
        }
        starts.push(i + 1);
        i = e;
    }
    if starts.len() < 2 {
        return None;
    }
    if text[starts[starts.len() - 2]..i].contains('_') {
        return None;
    }
    if i < end && b[i] == b':' && i + 1 < end && b[i + 1].is_ascii_digit() {
        i += 1;
        while i < end && b[i].is_ascii_digit() {
            i += 1;
        }
    }
    if i < end && b[i] == b'/' {
        i = text[i..end]
            .char_indices()
            .find(|&(_, c)| c.is_whitespace() || c == '<')
            .map_or(end, |(o, _)| i + o);
    }
    let count = |a: usize, z: usize, ch: u8| b[a..z].iter().filter(|&&x| x == ch).count();
    let mut e = i;
    while e > from {
        let last = b[e - 1];
        if b"?!.,:*_~".contains(&last)
            || (last == b')' && count(from, e, b')') > count(from, e, b'('))
        {
            e -= 1;
        } else if last == b';' {
            // A trailing entity reference, like `&amp;`, isn't part of it.
            let Some(amp) = text[from..e].rfind('&') else { break };
            let name = &text[from + amp + 1..e - 1];
            let entity = if let Some(n) = name.strip_prefix("#x") {
                !n.is_empty() && n.bytes().all(|c| c.is_ascii_digit() || (b'a'..=b'f').contains(&c))
            } else if let Some(n) = name.strip_prefix('#') {
                !n.is_empty() && n.bytes().all(|c| c.is_ascii_digit())
            } else {
                !name.is_empty() && name.bytes().all(is_word)
            };
            if !entity {
                break;
            }
            e = from + amp;
        } else {
            break;
        }
    }
    Some(e)
}

/// Where an email address starting at `from` ends, or None:
/// `[\w.+-]+@[\w-]+(\.[\w.-]+)+`, not ending in `_` or `-`, less a final `.`.
fn email_end(text: &str, from: usize, end: usize) -> Option<usize> {
    let b = text.as_bytes();
    let mut i = from;
    while i < end && (is_word(b[i]) || b".+-".contains(&b[i])) {
        i += 1;
    }
    if i == from || i >= end || b[i] != b'@' {
        return None;
    }
    let host = label_end(b, i + 1, end);
    if host == i + 1 || host >= end || b[host] != b'.' {
        return None;
    }
    let mut e = host;
    while e < end && (is_word(b[e]) || b".-".contains(&b[e])) {
        e += 1;
    }
    if e == host + 1 {
        return None;
    }
    match b[e - 1] {
        b'_' | b'-' => None,
        b'.' => Some(e - 1),
        _ => Some(e),
    }
}

/// A bare URL starting at `at` (and not inside a word): where it ends, and
/// its target. Lezer tries the prefixes in this order and stops at the first
/// that matches, whether or not the rest does.
fn bare_url_at(text: &str, at: usize, end: usize) -> Option<(usize, String)> {
    let rest = &text[at..end];
    let b = text.as_bytes();
    if rest.starts_with("www.") {
        let e = url_end(text, at + 4, end)?;
        return Some((e, format!("https://{}", &text[at..e])));
    }
    if let Some(n) = ["http://", "https://"].iter().find(|p| rest.starts_with(**p)) {
        let e = url_end(text, at + n.len(), end)?;
        return Some((e, text[at..e].to_string()));
    }
    // `[\w.+-]{1,100}@`: an email address.
    let local = b[at..end].iter().take_while(|&&c| is_word(c) || b".+-".contains(&c)).count();
    if (1..=100).contains(&local) && at + local < end && b[at + local] == b'@' {
        let e = email_end(text, at, end)?;
        return Some((e, format!("mailto:{}", &text[at..e])));
    }
    let n = ["mailto:", "xmpp:"].iter().find(|p| rest.starts_with(**p))?;
    let mut e = email_end(text, at + n.len(), end)?;
    if *n == "xmpp:" && e < end && b[e] == b'/' {
        let r = b[e + 1..end]
            .iter()
            .take_while(|c| c.is_ascii_alphanumeric() || b"@.".contains(c))
            .count();
        if r > 0 {
            e += 1 + r;
        }
    }
    Some((e, text[at..e].to_string()))
}

/// Bare URLs in a run of plain text, `[from, to)` in bytes.
fn bare_urls(text: &str, from: usize, to: usize, out: &mut Vec<(usize, usize, String)>) {
    let b = text.as_bytes();
    let mut at = from;
    while at < to {
        if (at == 0 || !is_word(b[at - 1]))
            && b[at].is_ascii()
            && let Some((end, href)) = bare_url_at(text, at, to)
        {
            out.push((at, end, href));
            at = end;
            continue;
        }
        at += text[at..].chars().next().map_or(1, char::len_utf8);
    }
}

/// A list item, for finding the empty ones pulldown-cmark doesn't.
struct Item {
    first_end: usize,
    end: usize,
    level: usize,
    /// Its content's column, from the start of its line.
    content: usize,
}

/// Empty bullets nested under an item's text, as typing makes them (Return,
/// then Tab, gives "- a\n  - "). An empty item can't interrupt a paragraph in
/// CommonMark, so pulldown-cmark reads the line as text (or, for `-`, as a
/// setext underline), but Lezer takes it for an item one level in, and the
/// line should look like the item it's about to be.
fn items_being_typed(
    text: &str,
    items: &[Item],
    code: &[(usize, usize)],
    found: &[Span],
    u: &dyn Fn(usize) -> usize,
) -> Vec<Span> {
    let mut lines: std::collections::BTreeMap<usize, (usize, usize)> = Default::default();
    for item in items {
        let stop = item.end.min(text.len());
        let mut at = item.first_end;
        while at < stop {
            let Some(nl) = text[at..stop].find('\n') else { break };
            let start = at + nl + 1;
            let end = line_end(text, start);
            at = end;
            let line = &text[start..end];
            let indent = line.len() - line.trim_start_matches([' ', '\t']).len();
            let rest = line[indent..].trim_end_matches([' ', '\t']);
            if !matches!(rest, "-" | "*" | "+") || indent < item.content {
                continue;
            }
            let dash = start + indent;
            if code.iter().any(|&(a, z)| a <= dash && dash < z) {
                continue;
            }
            let level = item.level + 1;
            if lines.get(&dash).is_none_or(|&(l, _)| l < level) {
                lines.insert(dash, (level, end));
            }
        }
    }
    let mut out = Vec::new();
    for (dash, (level, end)) in lines {
        let from = u(dash);
        if found.iter().any(|s| s.from == from) {
            continue; // already an item
        }
        let mark =
            if dash + 1 < end && text.as_bytes()[dash + 1] == b' ' { dash + 2 } else { dash + 1 };
        let mut sp = Span::new(SpanKind::Bullet, from, from + 1, vec![(from, u(mark))]);
        sp.level = Some(level.min(u8::MAX as usize) as u8);
        out.push(sp);
    }
    out
}

/// All constructs in `text`, sorted by start then kind.
pub fn spans(text: &str) -> Vec<Span> {
    let opts = Options::ENABLE_TABLES | Options::ENABLE_TASKLISTS | Options::ENABLE_STRIKETHROUGH;
    let m = Utf16Map::new(text);
    let u = |b: usize| m.at(b);
    let events: Vec<(Event, std::ops::Range<usize>)> =
        Parser::new_ext(text, opts).into_offset_iter().collect();
    let mut out = Vec::new();
    let mut lists: Vec<bool> = Vec::new(); // ordered?
    // Plain text outside links, images and code blocks, merged where it
    // touches (pulldown-cmark splits it at characters like `_`), for bare URLs.
    let mut quiet = 0; // inside a link, an image or a code block
    let mut quotes = 0;
    let mut runs: Vec<(usize, usize)> = Vec::new();
    let mut items: Vec<Item> = Vec::new();
    let mut code: Vec<(usize, usize)> = Vec::new();
    for (i, (ev, r)) in events.iter().enumerate() {
        let (s, e) = (r.start, r.end);
        match ev {
            Event::Start(Tag::Link { .. } | Tag::Image { .. }) => quiet += 1,
            Event::Start(Tag::CodeBlock(_)) => {
                quiet += 1;
                code.push((s, e));
            }
            Event::End(TagEnd::Link | TagEnd::Image | TagEnd::CodeBlock) => quiet -= 1,
            Event::Start(Tag::BlockQuote(_)) => quotes += 1,
            Event::End(TagEnd::BlockQuote(_)) => quotes -= 1,
            Event::Text(_) if quiet == 0 => match runs.last_mut() {
                Some(last) if last.1 == s => last.1 = e,
                _ => runs.push((s, e)),
            },
            _ => {}
        }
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
                // An item indented less than its list's content starts at its
                // indentation: the marker is past it.
                let s = s + text.as_bytes()[s..]
                    .iter()
                    .take_while(|b| matches!(b, b' ' | b'\t'))
                    .count();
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
                sp.level = Some(lists.len().min(u8::MAX as usize) as u8);
                out.push(sp);
                let start = text[..s].rfind('\n').map_or(0, |n| n + 1);
                let content = if mark_end > s + marker_len { mark_end } else { mark_end + 1 };
                items.push(Item {
                    first_end: end,
                    end: e,
                    level: lists.len(),
                    content: content - start,
                });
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
                let last_start = past_quotes(text, last_start, quotes).min(end);
                let mut marks = vec![(u(s), u(first_end))];
                let last = text[last_start..end].trim();
                if last_start > s && (last.starts_with("```") || last.starts_with("~~~")) {
                    marks.push((u(last_start), u(end)));
                }
                let mut sp = Span::new(SpanKind::Codeblock, u(s), u(end), marks);
                sp.lang = Some(lang.to_string());
                out.push(sp);
            }
            Event::Start(Tag::CodeBlock(CodeBlockKind::Indented)) => {
                let end = trim_end(text, s, e);
                out.push(Span::new(SpanKind::Codeblock, u(s), u(end), Vec::new()));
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
    out.extend(items_being_typed(text, &items, &code, &out, &u));
    let mut urls = Vec::new();
    for (a, z) in runs {
        bare_urls(text, a, z, &mut urls);
    }
    for (a, z, href) in urls {
        let mut sp = Span::new(SpanKind::Url, u(a), u(z), Vec::new());
        sp.url = Some(href);
        out.push(sp);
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
