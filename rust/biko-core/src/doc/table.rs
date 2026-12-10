//! GFM tables edited as a grid. `parse` reads a table into cells, each with
//! the markdown a cell editor shows and the runs a grid draws; `edit` turns a
//! change to the grid into the fewest text changes it can, so what others
//! type into the table's other rows and cells still merges.
//!
//! A table's source is its lines, from the start of the first, without the
//! newline after the last. Positions are UTF-16 offsets into it, except in
//! `move_table` and `block_starts`, which take the whole note.

use super::md::Edit;
use super::text::{TextChange, utf16_len, utf16_to_byte};
use pulldown_cmark::{Event, Options, Parser, Tag, TagEnd};
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Align {
    Left,
    Center,
    Right,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Table {
    /// One per column.
    pub align: Vec<Option<Align>>,
    /// The header first. Every row has a cell per column, as GFM reads it: a
    /// short row is filled out with empty cells, a long one's extra cells
    /// are dropped.
    pub rows: Vec<Vec<Cell>>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Cell {
    /// The cell's markdown with `\|` unescaped: what a cell editor shows and
    /// `Op::SetCell` takes.
    pub text: String,
    /// Where that markdown is in the source. A cell its row lacks is at the
    /// row's end.
    pub from: usize,
    pub to: usize,
    /// What the cell shows: inline markup applied, its markers dropped.
    pub runs: Vec<Run>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize)]
pub struct Run {
    pub text: String,
    /// Where the run's text starts in the cell's `text`, past any marker, so
    /// a click can put the caret where it landed.
    pub at: usize,
    #[serde(skip_serializing_if = "is_false")]
    pub strong: bool,
    #[serde(skip_serializing_if = "is_false")]
    pub emphasis: bool,
    #[serde(skip_serializing_if = "is_false")]
    pub strike: bool,
    #[serde(skip_serializing_if = "is_false")]
    pub code: bool,
    #[serde(skip_serializing_if = "is_false")]
    pub link: bool,
}

fn is_false(b: &bool) -> bool {
    !*b
}

/// A change to the grid. Rows count from the header, 0; a move's `to` is
/// where the row or column ends up.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "op", rename_all = "camelCase")]
pub enum Op {
    SetCell { row: usize, col: usize, text: String },
    InsertRow { at: usize },
    DeleteRow { row: usize },
    MoveRow { from: usize, to: usize },
    InsertColumn { at: usize },
    DeleteColumn { col: usize },
    MoveColumn { from: usize, to: usize },
    Align { col: usize, align: Option<Align> },
}

const OPTIONS: Options =
    Options::ENABLE_TABLES.union(Options::ENABLE_TASKLISTS).union(Options::ENABLE_STRIKETHROUGH);

// ---------------------------------------------------------------- rows

/// A row's line split at its unescaped pipes. Byte offsets into the source.
#[derive(Clone, Debug)]
struct Row {
    /// Leading whitespace, the pipe that opens the row, the cells' text
    /// between pipes (padding included), the pipe that closes it, and
    /// trailing whitespace.
    indent: String,
    lead: bool,
    segs: Vec<String>,
    trail: bool,
    tail: String,
    /// Each seg's byte offset in the source.
    seg_at: Vec<usize>,
}

fn is_ws(b: u8) -> bool {
    matches!(b, b' ' | b'\t' | b'\r')
}

fn split_row(src: &str, start: usize, end: usize) -> Row {
    let b = src.as_bytes();
    let mut i = start;
    while i < end && is_ws(b[i]) {
        i += 1;
    }
    let indent = src[start..i].to_string();
    let mut e = end;
    while e > i && is_ws(b[e - 1]) {
        e -= 1;
    }
    let tail = src[e..end].to_string();
    let lead = i < e && b[i] == b'|';
    if lead {
        i += 1;
    }
    let mut segs = Vec::new();
    let mut seg_at = Vec::new();
    let mut from = i;
    let mut trail = false;
    while i < e {
        if b[i] == b'\\' && i + 1 < e && b[i + 1] == b'|' {
            i += 2;
            continue;
        }
        if b[i] == b'|' {
            segs.push(src[from..i].to_string());
            seg_at.push(from);
            from = i + 1;
            if from == e {
                trail = true;
            }
        }
        i += 1;
    }
    if !trail && (from < e || segs.is_empty()) {
        segs.push(src[from..e].to_string());
        seg_at.push(from);
    }
    Row { indent, lead, segs, trail, tail, seg_at }
}

impl Row {
    fn render(&self) -> String {
        let mut lead = self.lead;
        let mut trail = self.trail;
        // A blank first or last cell needs its outer pipe, or it isn't a cell;
        // and a lone cell needs one to make the line a row at all.
        if self.segs.first().is_some_and(|s| s.trim().is_empty()) || self.segs.len() == 1 {
            lead = true;
        }
        if self.segs.last().is_some_and(|s| s.trim().is_empty()) || self.segs.len() == 1 {
            trail = true;
        }
        let mut out = self.indent.clone();
        if lead {
            out.push('|');
        }
        let n = self.segs.len();
        for (i, s) in self.segs.iter().enumerate() {
            // A cell that loses its pipe's padding still needs a space before
            // the next pipe if it ends in a backslash.
            out.push_str(s);
            if (i + 1 < n || trail) && s.ends_with('\\') {
                out.push(' ');
            }
            if i + 1 < n {
                out.push('|');
            }
        }
        if trail {
            out.push('|');
        }
        out.push_str(&self.tail);
        out
    }

    /// Filled out to `n` cells with blanks as wide as `widths`.
    fn pad_to(&mut self, n: usize, widths: &[usize]) {
        if self.segs.len() < n
            && !self.trail
            && let Some(last) = self.segs.last_mut()
            && !last.ends_with([' ', '\t'])
        {
            last.push(' ');
        }
        while self.segs.len() < n {
            let w = widths.get(self.segs.len()).copied().unwrap_or(3);
            self.segs.push(" ".repeat(w.max(2)));
        }
    }
}

fn trim(s: &str) -> (usize, usize) {
    let b = s.as_bytes();
    let mut a = 0;
    while a < b.len() && is_ws(b[a]) {
        a += 1;
    }
    let mut z = b.len();
    while z > a && is_ws(b[z - 1]) {
        z -= 1;
    }
    (a, z)
}

fn unescape(s: &str) -> String {
    s.replace("\\|", "|")
}

/// What a cell's markdown becomes in the source: one line, its pipes escaped.
fn escape(text: &str) -> String {
    let one_line: String =
        text.chars().map(|c| if c == '\n' || c == '\r' { ' ' } else { c }).collect();
    one_line.trim().replace('|', "\\|")
}

/// A cell's text between pipes with new content, keeping its padding where
/// the content leaves room, so a table whose pipes line up keeps them lined
/// up while it can.
fn with_content(seg: &str, content: &str) -> String {
    let (a, z) = trim(seg);
    if seg.trim().is_empty() {
        let pad = seg.chars().count().saturating_sub(1 + content.chars().count()).max(1);
        return format!(" {content}{}", " ".repeat(pad));
    }
    let lead = &seg[..a];
    let trail = &seg[z..];
    if trail.is_empty() {
        return if lead.is_empty() && content.is_empty() {
            " ".into()
        } else {
            format!("{lead}{content}")
        };
    }
    let room = seg[a..].chars().count();
    let pad = room.saturating_sub(content.chars().count()).max(1);
    format!("{lead}{content}{}", " ".repeat(pad))
}

fn delimiter(align: Option<Align>, width: usize) -> String {
    let need = match align {
        None => 1,
        Some(Align::Left | Align::Right) => 2,
        Some(Align::Center) => 3,
    };
    let w = width.max(need);
    match align {
        None => "-".repeat(w),
        Some(Align::Left) => format!(":{}", "-".repeat(w - 1)),
        Some(Align::Right) => format!("{}:", "-".repeat(w - 1)),
        Some(Align::Center) => format!(":{}:", "-".repeat(w - 2)),
    }
}

// ---------------------------------------------------------------- parse

struct Lines {
    /// Byte ranges of the table's lines, without their newlines.
    lines: Vec<(usize, usize)>,
    align: Vec<Option<Align>>,
}

fn lines(src: &str) -> Option<Lines> {
    let mut parser = Parser::new_ext(src, OPTIONS).into_offset_iter();
    let (Event::Start(Tag::Table(aligns)), range) = parser.next()? else {
        return None;
    };
    let align = aligns
        .iter()
        .map(|a| match a {
            pulldown_cmark::Alignment::None => None,
            pulldown_cmark::Alignment::Left => Some(Align::Left),
            pulldown_cmark::Alignment::Center => Some(Align::Center),
            pulldown_cmark::Alignment::Right => Some(Align::Right),
        })
        .collect();
    let mut lines = Vec::new();
    let mut at = 0;
    while at < range.end.min(src.len()) {
        let end = src[at..].find('\n').map_or(src.len(), |i| at + i);
        lines.push((at, end));
        at = end + 1;
    }
    (lines.len() >= 2).then_some(Lines { lines, align })
}

/// The table in `src`, or None if it doesn't start with one.
pub fn parse(src: &str) -> Option<Table> {
    let Lines { lines, align } = lines(src)?;
    let n = align.len();
    let u = |b: usize| utf16_len(&src[..b]);
    let mut rows: Vec<Vec<Cell>> = Vec::new();
    for (i, &(start, end)) in lines.iter().enumerate() {
        if i == 1 {
            continue;
        }
        let row = split_row(src, start, end);
        let row_end = start + row.indent.len() + {
            let r = &src[start + row.indent.len()..end];
            r.trim_end().len()
        };
        let cells = (0..n)
            .map(|j| match (row.segs.get(j), row.seg_at.get(j)) {
                (Some(seg), Some(&at)) => {
                    let (a, z) = trim(seg);
                    Cell {
                        text: unescape(&seg[a..z]),
                        from: u(at + a),
                        to: u(at + z),
                        runs: Vec::new(),
                    }
                }
                _ => {
                    Cell { text: String::new(), from: u(row_end), to: u(row_end), runs: Vec::new() }
                }
            })
            .collect();
        rows.push(cells);
    }
    runs(src, &mut rows);
    Some(Table { align, rows })
}

/// Fills in each cell's runs from pulldown-cmark's reading of the table.
fn runs(src: &str, rows: &mut [Vec<Cell>]) {
    #[derive(Default, Clone, Copy)]
    struct Style {
        strong: u8,
        emphasis: u8,
        strike: u8,
        link: u8,
    }
    let mut style = Style::default();
    let mut row: Option<usize> = None;
    let mut col = 0;
    let mut cell_from = 0;
    let push = |rows: &mut [Vec<Cell>],
                row: Option<usize>,
                col: usize,
                text: &str,
                at: usize,
                s: Style,
                code: bool| {
        let Some(cell) = row.and_then(|r| rows.get_mut(r)).and_then(|r| r.get_mut(col)) else {
            return;
        };
        if text.is_empty() {
            return;
        }
        let run = Run {
            text: text.to_string(),
            at,
            strong: s.strong > 0,
            emphasis: s.emphasis > 0,
            strike: s.strike > 0,
            code,
            link: s.link > 0,
        };
        match cell.runs.last_mut() {
            Some(last)
                if !code
                    && !last.code
                    && (last.strong, last.emphasis, last.strike, last.link)
                        == (run.strong, run.emphasis, run.strike, run.link) =>
            {
                last.text.push_str(&run.text);
            }
            _ => cell.runs.push(run),
        }
    };
    // Where a byte of the source falls in its cell's text, which has no
    // backslash before a pipe. A text event can start at the pipe itself.
    let at = |cell_from: usize, b: usize| {
        let b = b.max(cell_from).min(src.len());
        let s = &src[cell_from..b];
        let escaped = s.matches("\\|").count()
            + usize::from(s.ends_with('\\') && src.as_bytes().get(b) == Some(&b'|'));
        utf16_len(s) - escaped
    };
    for (ev, r) in Parser::new_ext(src, OPTIONS).into_offset_iter() {
        match ev {
            Event::Start(Tag::TableHead) => row = Some(0),
            Event::Start(Tag::TableRow) => row = Some(row.map_or(0, |r| r + 1)),
            Event::End(TagEnd::Table) => break,
            Event::Start(Tag::TableCell) => {
                style = Style::default();
                let seg = &src[r.clone()];
                cell_from = r.start + trim(seg).0;
            }
            Event::End(TagEnd::TableCell) => col += 1,
            Event::End(TagEnd::TableHead | TagEnd::TableRow) => col = 0,
            Event::Start(Tag::Strong) => style.strong += 1,
            Event::End(TagEnd::Strong) => style.strong -= 1,
            Event::Start(Tag::Emphasis) => style.emphasis += 1,
            Event::End(TagEnd::Emphasis) => style.emphasis -= 1,
            Event::Start(Tag::Strikethrough) => style.strike += 1,
            Event::End(TagEnd::Strikethrough) => style.strike -= 1,
            Event::Start(Tag::Link { .. }) => style.link += 1,
            Event::End(TagEnd::Link) => style.link -= 1,
            Event::Text(t) => push(rows, row, col, &t, at(cell_from, r.start), style, false),
            Event::Code(t) => push(rows, row, col, &t, at(cell_from, r.start), style, true),
            // Raw HTML shows as the text it is.
            Event::Html(t) | Event::InlineHtml(t) => {
                push(rows, row, col, &t, at(cell_from, r.start), style, false)
            }
            Event::SoftBreak | Event::HardBreak => {
                push(rows, row, col, " ", at(cell_from, r.start), style, false)
            }
            _ => {}
        }
    }
}

// ---------------------------------------------------------------- edit

/// The text changes that make `op`, or None if it can't apply: a row or
/// column out of range, or one that would leave no header or no column.
pub fn edit(src: &str, op: &Op) -> Option<Vec<TextChange>> {
    let Lines { lines, align } = lines(src)?;
    let n = align.len();
    let rows = lines.len() - 1;
    let line = |i: usize| split_row(src, lines[i].0, lines[i].1);
    let text = |i: usize| src[lines[i].0..lines[i].1].to_string();
    let delim = line(1);
    let widths: Vec<usize> = delim.segs.iter().map(|s| s.chars().count()).collect();
    // A row's line: the header is line 0, the delimiter line 1.
    let li = |r: usize| if r == 0 { 0 } else { r + 1 };
    // A row's line made the header's: exactly a cell per column.
    let header_from = |i: usize| {
        let mut r = line(i);
        if r.segs.len() == n {
            return text(i);
        }
        r.pad_to(n, &widths);
        r.segs.truncate(n);
        r.render()
    };
    let blank_row = || {
        let h = line(0);
        Row {
            indent: h.indent.clone(),
            lead: true,
            segs: widths.iter().map(|&w| " ".repeat(w.max(2))).collect(),
            trail: true,
            tail: String::new(),
            seg_at: Vec::new(),
        }
        .render()
    };
    let mut out: Vec<String> = (0..lines.len()).map(text).collect();
    match *op {
        Op::SetCell { row, col, ref text } => {
            if row >= rows || col >= n {
                return None;
            }
            let mut r = line(li(row));
            r.pad_to(col + 1, &widths);
            r.segs[col] = with_content(&r.segs[col], &escape(text));
            out[li(row)] = r.render();
        }
        Op::InsertRow { at } => {
            if at > rows {
                return None;
            }
            if at == 0 {
                out[0] = blank_row();
                out.insert(2, text(0));
            } else {
                out.insert(li(at), blank_row());
            }
        }
        Op::DeleteRow { row } => {
            if row >= rows || rows < 2 {
                return None;
            }
            if row == 0 {
                out[0] = header_from(2);
                out.remove(2);
            } else {
                out.remove(li(row));
            }
        }
        Op::MoveRow { from, to } => {
            if from >= rows || to >= rows {
                return None;
            }
            let mut order: Vec<usize> = (0..rows).collect();
            let r = order.remove(from);
            order.insert(to, r);
            out = Vec::with_capacity(lines.len());
            out.push(if order[0] == 0 { text(0) } else { header_from(li(order[0])) });
            out.push(text(1));
            out.extend(order[1..].iter().map(|&r| text(li(r))));
        }
        Op::InsertColumn { at } => {
            if at > n {
                return None;
            }
            for (i, o) in out.iter_mut().enumerate() {
                let mut r = line(i);
                let seg = match i {
                    1 => " --- ".to_string(),
                    _ => "     ".to_string(),
                };
                if i <= 1 {
                    r.pad_to(at, &widths);
                } else if r.segs.len() <= at {
                    continue;
                }
                r.segs.insert(at, seg);
                *o = r.render();
            }
        }
        Op::DeleteColumn { col } => {
            if col >= n || n < 2 {
                return None;
            }
            for (i, o) in out.iter_mut().enumerate() {
                let mut r = line(i);
                if r.segs.len() <= col {
                    continue;
                }
                r.segs.remove(col);
                // A row left with no cell would be a blank line, ending the table.
                if r.segs.is_empty() {
                    r.segs.push(" ".into());
                }
                *o = r.render();
            }
        }
        Op::MoveColumn { from, to } => {
            if from >= n || to >= n {
                return None;
            }
            if from == to {
                return Some(Vec::new());
            }
            for (i, o) in out.iter_mut().enumerate() {
                let mut r = line(i);
                if r.segs.len() <= from.min(to) {
                    continue;
                }
                r.pad_to(from.max(to) + 1, &widths);
                let s = r.segs.remove(from);
                r.segs.insert(to, s);
                *o = r.render();
            }
        }
        Op::Align { col, align } => {
            if col >= n {
                return None;
            }
            let mut r = delim;
            let seg = &r.segs[col];
            let (a, z) = trim(seg);
            let core = delimiter(align, z - a);
            r.segs[col] = format!("{}{core}{}", &seg[..a], &seg[z..]);
            out[1] = r.render();
        }
    }
    Some(diff(src, &lines, &out))
}

/// The changes that turn the source's lines into `new`: whole lines added
/// and removed where the two differ in count, and within a line only the
/// characters that changed.
fn diff(src: &str, old: &[(usize, usize)], new: &[String]) -> Vec<TextChange> {
    let (n, m) = (old.len(), new.len());
    let o: Vec<&str> = old.iter().map(|&(a, z)| &src[a..z]).collect();
    // The longest common run of lines, by dynamic programming: tables are small.
    let mut lcs = vec![vec![0u32; m + 1]; n + 1];
    for i in (0..n).rev() {
        for j in (0..m).rev() {
            lcs[i][j] = if o[i] == new[j] {
                lcs[i + 1][j + 1] + 1
            } else {
                lcs[i + 1][j].max(lcs[i][j + 1])
            };
        }
    }
    let u = |b: usize| utf16_len(&src[..b]);
    let mut out = Vec::new();
    let hunk = |i0: usize, i1: usize, j0: usize, j1: usize, out: &mut Vec<TextChange>| {
        if i1 - i0 == j1 - j0 {
            for k in 0..(i1 - i0) {
                if let Some(c) = within(src, old[i0 + k], &new[j0 + k]) {
                    out.push(c);
                }
            }
        } else if i1 > i0 && j1 > j0 {
            out.push(TextChange {
                from: u(old[i0].0),
                to: u(old[i1 - 1].1),
                insert: new[j0..j1].join("\n"),
            });
        } else if i1 > i0 {
            let (from, to) =
                if i1 < n { (old[i0].0, old[i1].0) } else { (old[i0 - 1].1, old[i1 - 1].1) };
            out.push(TextChange { from: u(from), to: u(to), insert: String::new() });
        } else if j1 > j0 {
            let joined = new[j0..j1].join("\n");
            if i0 < n {
                out.push(TextChange::insert(u(old[i0].0), format!("{joined}\n")));
            } else {
                out.push(TextChange::insert(u(old[n - 1].1), format!("\n{joined}")));
            }
        }
    };
    let (mut i, mut j, mut i0, mut j0) = (0, 0, 0, 0);
    while i < n || j < m {
        if i < n && j < m && o[i] == new[j] && lcs[i][j] == lcs[i + 1][j + 1] + 1 {
            hunk(i0, i, j0, j, &mut out);
            i += 1;
            j += 1;
            i0 = i;
            j0 = j;
        } else if j < m && (i == n || lcs[i][j + 1] >= lcs[i + 1][j]) {
            j += 1;
        } else {
            i += 1;
        }
    }
    hunk(i0, n, j0, m, &mut out);
    out
}

/// One line's change, less what it shares at either end.
fn within(src: &str, (a, z): (usize, usize), new: &str) -> Option<TextChange> {
    let old = &src[a..z];
    if old == new {
        return None;
    }
    let pre: usize =
        old.chars().zip(new.chars()).take_while(|(x, y)| x == y).map(|(c, _)| c.len_utf8()).sum();
    let suf: usize = old[pre..]
        .chars()
        .rev()
        .zip(new[pre..].chars().rev())
        .take_while(|(x, y)| x == y)
        .map(|(c, _)| c.len_utf8())
        .sum();
    let suf = suf.min(old.len() - pre).min(new.len() - pre);
    Some(TextChange {
        from: utf16_len(&src[..a + pre]),
        to: utf16_len(&src[..z - suf]),
        insert: new[pre..new.len() - suf].to_string(),
    })
}

// ---------------------------------------------------------------- moving

fn blank(line: &str) -> bool {
    line.trim().is_empty()
}

/// Moves the table at `from..to` in `text` (its lines, as `Table` sources
/// are) to `target`, a line's start or the end of the text, with a blank
/// line either side of it and none left doubled where it was. None if the
/// table would stay where it is. The edit's caret is the table's new start.
pub fn move_table(text: &str, from: usize, to: usize, target: usize) -> Option<Edit> {
    let a = utf16_to_byte(text, from);
    let a = text[..a].rfind('\n').map_or(0, |i| i + 1);
    let b = utf16_to_byte(text, to);
    let b = text[b..].find('\n').map_or(text.len(), |i| b + i);
    let t = utf16_to_byte(text, target);
    let line_start = t == 0 || text.as_bytes()[t - 1] == b'\n';
    if !(line_start || t == text.len()) {
        return None;
    }
    let table = &text[a..b];
    // What goes: the table's lines, and a blank line it leaves doubled.
    let (ra, rb) = if b < text.len() {
        let mut rb = b + 1;
        let next_end = text[rb..].find('\n').map_or(text.len(), |i| rb + i);
        let prev_blank =
            a == 0 || blank(&text[text[..a - 1].rfind('\n').map_or(0, |i| i + 1)..a - 1]);
        if prev_blank && next_end < text.len() && blank(&text[rb..next_end]) {
            rb = next_end + 1;
        }
        (a, rb)
    } else {
        (text[..a].trim_end_matches(['\n', '\r', ' ', '\t']).len(), b)
    };
    if (ra..=rb).contains(&t) {
        return None;
    }
    let prev_blank = t == 0 || {
        let pe = t - 1;
        let ps = text[..pe].rfind('\n').map_or(0, |i| i + 1);
        line_start && blank(&text[ps..pe])
    };
    let (before, after) = if t == text.len() && !line_start {
        ("\n\n", "")
    } else {
        let next_end = text[t..].find('\n').map_or(text.len(), |i| t + i);
        let after = if t == text.len() {
            ""
        } else if blank(&text[t..next_end]) {
            "\n"
        } else {
            "\n\n"
        };
        (if prev_blank { "" } else { "\n" }, after)
    };
    let u = |b: usize| utf16_len(&text[..b]);
    let remove = TextChange { from: u(ra), to: u(rb), insert: String::new() };
    let insert = TextChange::insert(u(t), format!("{before}{table}{after}"));
    let (changes, start) = if t < ra {
        (vec![insert, remove], u(t) + before.len())
    } else {
        (vec![remove, insert], u(t) - (u(rb) - u(ra)) + before.len())
    };
    Some(Edit { changes, anchor: start, head: start })
}

/// Where a moved table may go: the start of each top-level block's first
/// line, and the end of the text. UTF-16.
pub fn block_starts(text: &str) -> Vec<usize> {
    let mut out = Vec::new();
    let mut depth = 0usize;
    for (ev, r) in Parser::new_ext(text, OPTIONS).into_offset_iter() {
        match ev {
            Event::Start(_) => {
                if depth == 0 {
                    let s = text[..r.start].rfind('\n').map_or(0, |i| i + 1);
                    out.push(utf16_len(&text[..s]));
                }
                depth += 1;
            }
            Event::End(_) => depth -= 1,
            Event::Rule | Event::Html(_) if depth == 0 => {
                let s = text[..r.start].rfind('\n').map_or(0, |i| i + 1);
                out.push(utf16_len(&text[..s]));
            }
            _ => {}
        }
    }
    out.push(utf16_len(text));
    out.dedup();
    out
}

#[cfg(test)]
mod tests {
    use super::super::text::apply_changes;
    use super::*;

    fn run(src: &str, op: Op) -> String {
        apply_changes(src, &edit(src, &op).expect("applies"))
    }

    fn texts(t: &Table) -> Vec<Vec<&str>> {
        t.rows.iter().map(|r| r.iter().map(|c| c.text.as_str()).collect()).collect()
    }

    fn shown(t: &Table) -> Vec<Vec<String>> {
        t.rows
            .iter()
            .map(|r| r.iter().map(|c| c.runs.iter().map(|r| r.text.as_str()).collect()).collect())
            .collect()
    }

    const T: &str = "| Name | Age |\n| ---- | --- |\n| Ann  | 30  |\n| Bob  | 4   |";

    #[test]
    fn parses_cells_and_alignment() {
        let src = "| Day | Hours | Focus |   \n| - | :-: | -: |\n| Mon–Fri | 2h **main** | Main: `code` \\| pipes |\n| Sat |";
        let t = parse(src).unwrap();
        assert_eq!(t.align, vec![None, Some(Align::Center), Some(Align::Right)]);
        assert_eq!(
            texts(&t),
            vec![
                vec!["Day", "Hours", "Focus"],
                vec!["Mon–Fri", "2h **main**", "Main: `code` | pipes"],
                vec!["Sat", "", ""],
            ]
        );
        assert_eq!(
            shown(&t),
            vec![
                vec!["Day", "Hours", "Focus"],
                vec!["Mon–Fri", "2h main", "Main: code | pipes"],
                vec!["Sat", "", ""],
            ]
        );
        let main = &t.rows[1][1].runs;
        assert_eq!(main.len(), 2);
        assert!(!main[0].strong && main[1].strong);
        assert_eq!(main[1].at, 5, "`main` starts past its **");
        // UTF-16 positions, and a missing cell at the row's end.
        let c = &t.rows[1][0];
        assert_eq!(utf16_len(&src[..utf16_to_byte(src, c.to)]), c.to);
        assert_eq!(&src[utf16_to_byte(src, c.from)..utf16_to_byte(src, c.to)], "Mon–Fri");
        let end = utf16_len(src);
        assert_eq!((t.rows[2][2].from, t.rows[2][2].to), (end, end));
        assert_eq!((t.rows[2][1].from, t.rows[2][1].to), (end, end));
    }

    #[test]
    fn runs_carry_inline_styles() {
        let t = parse("| a |\n| - |\n| *em* ~~s~~ [l](https://x) <b> |").unwrap();
        let r = &t.rows[1][0].runs;
        assert!(r[0].emphasis && r[0].text == "em");
        assert!(r.iter().any(|r| r.strike && r.text == "s"));
        assert!(r.iter().any(|r| r.link && r.text == "l"));
        assert!(r.iter().any(|r| r.text.contains("<b>")), "raw HTML stays text");
        assert!(parse("just text").is_none());
        assert!(parse("| a |\n| b |").is_none());
    }

    #[test]
    fn cells_match_pulldown() {
        // Our split must agree with pulldown-cmark's, or a grid edit would
        // land in the wrong cell.
        for src in [
            T,
            "a | b\n- | -\n1 | 2",
            "| `x|y` | 2 |\n| - | - | - |\n| a \\\\| b | c |",
            "|a|b|\n|-|-|\n|1|2|3|\n|only|",
            "  | x | y |\n  |---|---|\n  | 1 |",
        ] {
            let t = parse(src).unwrap();
            let mut got = Vec::new();
            for (ev, r) in Parser::new_ext(src, OPTIONS).into_offset_iter() {
                if let Event::Start(Tag::TableCell) = ev {
                    let seg = &src[r.clone()];
                    let (a, z) = trim(seg);
                    got.push(unescape(&seg[a..z]));
                }
            }
            let ours: Vec<String> = t.rows.iter().flatten().map(|c| c.text.clone()).collect();
            assert_eq!(ours, got, "{src:?}");
        }
    }

    #[test]
    fn sets_a_cell_keeping_its_padding() {
        assert_eq!(
            run(T, Op::SetCell { row: 1, col: 0, text: "Al".into() }),
            "| Name | Age |\n| ---- | --- |\n| Al   | 30  |\n| Bob  | 4   |"
        );
        assert_eq!(
            run(T, Op::SetCell { row: 2, col: 1, text: "**old** | odd".into() }),
            "| Name | Age |\n| ---- | --- |\n| Ann  | 30  |\n| Bob  | **old** \\| odd |"
        );
        // Only the cell's own characters change.
        let c = edit(T, &Op::SetCell { row: 0, col: 1, text: "Years".into() }).unwrap();
        assert_eq!(c, vec![TextChange { from: 9, to: 12, insert: "Years".into() }]);
        assert_eq!(
            run(T, Op::SetCell { row: 1, col: 1, text: "a\nb".into() }).lines().nth(2),
            Some("| Ann  | a b |")
        );
        assert_eq!(
            run("|a|b|\n|-|-|\n|1|2|", Op::SetCell { row: 1, col: 0, text: "x\\".into() }),
            "|a|b|\n|-|-|\n|x\\ |2|"
        );
    }

    #[test]
    fn sets_a_cell_its_row_lacks() {
        let src = "| a | b | c |\n| --- | --- | --- |\n| 1 |";
        assert_eq!(
            run(src, Op::SetCell { row: 1, col: 2, text: "z".into() }),
            "| a | b | c |\n| --- | --- | --- |\n| 1 |     | z   |"
        );
        let src = "a | b\n- | -\n1";
        let out = run(src, Op::SetCell { row: 1, col: 1, text: "2".into() });
        assert_eq!(texts(&parse(&out).unwrap())[1], vec!["1", "2"]);
        // An emptied first cell keeps its place.
        let out = run(src, Op::SetCell { row: 1, col: 0, text: String::new() });
        assert_eq!(texts(&parse(&out).unwrap())[1], vec!["", ""]);
        assert!(edit(src, &Op::SetCell { row: 2, col: 0, text: "x".into() }).is_none());
    }

    #[test]
    fn inserts_and_deletes_rows() {
        assert_eq!(
            run(T, Op::InsertRow { at: 1 }),
            "| Name | Age |\n| ---- | --- |\n|      |     |\n| Ann  | 30  |\n| Bob  | 4   |"
        );
        assert_eq!(run(T, Op::InsertRow { at: 3 }), format!("{T}\n|      |     |"));
        let top = run(T, Op::InsertRow { at: 0 });
        assert_eq!(
            texts(&parse(&top).unwrap()),
            vec![vec!["", ""], vec!["Name", "Age"], vec!["Ann", "30"], vec!["Bob", "4"]]
        );
        assert_eq!(
            run(T, Op::DeleteRow { row: 2 }),
            "| Name | Age |\n| ---- | --- |\n| Ann  | 30  |"
        );
        assert_eq!(
            run(T, Op::DeleteRow { row: 1 }),
            "| Name | Age |\n| ---- | --- |\n| Bob  | 4   |"
        );
        // The header goes: the first row takes its place, as many cells wide.
        let src = "| a | b |\n| - | - |\n| 1 |\n| 2 | 3 |";
        let out = run(src, Op::DeleteRow { row: 0 });
        assert_eq!(texts(&parse(&out).unwrap()), vec![vec!["1", ""], vec!["2", "3"]]);
        assert!(edit("| a |\n| - |", &Op::DeleteRow { row: 0 }).is_none());
        // Removing a row is removing its line, not rewriting the rest.
        let c = edit(T, &Op::DeleteRow { row: 1 }).unwrap();
        assert_eq!(c.len(), 1);
        assert_eq!(c[0].insert, "");
    }

    #[test]
    fn moves_rows() {
        assert_eq!(
            run(T, Op::MoveRow { from: 2, to: 1 }),
            "| Name | Age |\n| ---- | --- |\n| Bob  | 4   |\n| Ann  | 30  |"
        );
        let c = edit(T, &Op::MoveRow { from: 2, to: 1 }).unwrap();
        assert_eq!(c.len(), 2, "one line out, one in: {c:?}");
        let out = run(T, Op::MoveRow { from: 2, to: 0 });
        assert_eq!(
            texts(&parse(&out).unwrap()),
            vec![vec!["Bob", "4"], vec!["Name", "Age"], vec!["Ann", "30"]]
        );
        let out = run(T, Op::MoveRow { from: 0, to: 2 });
        assert_eq!(
            texts(&parse(&out).unwrap()),
            vec![vec!["Ann", "30"], vec!["Bob", "4"], vec!["Name", "Age"]]
        );
        assert!(run(T, Op::MoveRow { from: 1, to: 1 }) == T);
    }

    #[test]
    fn inserts_deletes_and_moves_columns() {
        let out = run(T, Op::InsertColumn { at: 1 });
        assert_eq!(
            out,
            "| Name |     | Age |\n| ---- | --- | --- |\n| Ann  |     | 30  |\n| Bob  |     | 4   |"
        );
        let out = run(T, Op::InsertColumn { at: 2 });
        assert_eq!(texts(&parse(&out).unwrap())[1], vec!["Ann", "30", ""]);
        assert_eq!(run(T, Op::DeleteColumn { col: 0 }), "| Age |\n| --- |\n| 30  |\n| 4   |");
        assert_eq!(run(T, Op::DeleteColumn { col: 1 }), "| Name |\n| ---- |\n| Ann  |\n| Bob  |");
        assert!(edit("| a |\n| - |", &Op::DeleteColumn { col: 0 }).is_none());
        assert_eq!(
            run(T, Op::MoveColumn { from: 1, to: 0 }),
            "| Age | Name |\n| --- | ---- |\n| 30  | Ann  |\n| 4   | Bob  |"
        );
        // A short row's cell moves too, with blanks where its row had none.
        let src = "| a | b | c |\n| - | - | - |\n| 1 |";
        let out = run(src, Op::MoveColumn { from: 0, to: 2 });
        assert_eq!(texts(&parse(&out).unwrap()), vec![vec!["b", "c", "a"], vec!["", "", "1"]]);
        // Without outer pipes, a column on its own gets them.
        let out = run("a | b\n- | -\n1 | 2", Op::DeleteColumn { col: 1 });
        assert_eq!(texts(&parse(&out).unwrap()), vec![vec!["a"], vec!["1"]]);
    }

    #[test]
    fn aligns_columns() {
        let out = run(T, Op::Align { col: 1, align: Some(Align::Center) });
        assert_eq!(out.lines().nth(1), Some("| ---- | :-: |"));
        let out = run(&out, Op::Align { col: 1, align: Some(Align::Right) });
        assert_eq!(out.lines().nth(1), Some("| ---- | --: |"));
        let out = run(&out, Op::Align { col: 1, align: None });
        assert_eq!(out.lines().nth(1), Some("| ---- | --- |"));
        assert_eq!(
            parse(&run("|a|\n|-|", Op::Align { col: 0, align: Some(Align::Center) }))
                .unwrap()
                .align,
            vec![Some(Align::Center)]
        );
    }

    #[test]
    fn every_edit_leaves_a_table() {
        let srcs = [T, "a | b\n- | -\n1 | 2\n3", "|a|b|c|\n|:-|:-:|-:|\n|1|2|3|4|\n|x|"];
        for src in srcs {
            let t = parse(src).unwrap();
            let (rows, cols) = (t.rows.len(), t.align.len());
            let mut ops = vec![];
            for r in 0..=rows {
                ops.push(Op::InsertRow { at: r });
                ops.push(Op::DeleteRow { row: r });
                for c in 0..cols {
                    ops.push(Op::SetCell { row: r, col: c, text: "new **x** | y".into() });
                }
                for to in 0..rows {
                    ops.push(Op::MoveRow { from: r, to });
                }
            }
            for c in 0..=cols {
                ops.push(Op::InsertColumn { at: c });
                ops.push(Op::DeleteColumn { col: c });
                ops.push(Op::Align { col: c, align: Some(Align::Right) });
                for to in 0..cols {
                    ops.push(Op::MoveColumn { from: c, to });
                }
            }
            for op in ops {
                let Some(changes) = edit(src, &op) else { continue };
                let out = apply_changes(src, &changes);
                let t2 = parse(&out).unwrap_or_else(|| panic!("{op:?} on {src:?} gave {out:?}"));
                let want_rows = match op {
                    Op::InsertRow { .. } => rows + 1,
                    Op::DeleteRow { .. } => rows - 1,
                    _ => rows,
                };
                let want_cols = match op {
                    Op::InsertColumn { .. } => cols + 1,
                    Op::DeleteColumn { .. } => cols - 1,
                    _ => cols,
                };
                assert_eq!(
                    (t2.rows.len(), t2.align.len()),
                    (want_rows, want_cols),
                    "{op:?} on {src:?} gave {out:?}"
                );
                if let Op::SetCell { row, col, .. } = op {
                    assert_eq!(t2.rows[row][col].text, "new **x** | y", "{out:?}");
                }
            }
        }
    }

    #[test]
    fn moves_a_table() {
        let text = "# Title\n\nIntro.\n\n| a |\n| - |\n| 1 |\n\nAfter.\n";
        let from = text.find("| a").unwrap();
        let to = text.find("| 1 |").unwrap() + 5;
        let starts = block_starts(text);
        assert_eq!(starts, vec![0, 9, from, text.find("After").unwrap(), text.len()]);
        let e = move_table(text, from, to, 9).unwrap();
        let out = apply_changes(text, &e.changes);
        assert_eq!(out, "# Title\n\n| a |\n| - |\n| 1 |\n\nIntro.\n\nAfter.\n");
        assert_eq!(&out[e.anchor..e.anchor + 5], "| a |");
        let e = move_table(text, from, to, text.len()).unwrap();
        let out = apply_changes(text, &e.changes);
        assert_eq!(out, "# Title\n\nIntro.\n\nAfter.\n\n| a |\n| - |\n| 1 |");
        assert_eq!(&out[e.anchor..e.anchor + 5], "| a |");
        let e = move_table(text, from, to, 0).unwrap();
        let out = apply_changes(text, &e.changes);
        assert_eq!(out, "| a |\n| - |\n| 1 |\n\n# Title\n\nIntro.\n\nAfter.\n");
        assert_eq!(e.anchor, 0);
        // Where it is, or right after it: nothing to do.
        assert!(move_table(text, from, to, from).is_none());
        assert!(move_table(text, from, to, text.find("After").unwrap()).is_none());
        // A table at the end leaves the text ending where the text before it did.
        let text = "Intro.\n\n| a |\n| - |";
        let e = move_table(text, 8, utf16_len(text), 0).unwrap();
        assert_eq!(apply_changes(text, &e.changes), "| a |\n| - |\n\nIntro.");
    }
}
