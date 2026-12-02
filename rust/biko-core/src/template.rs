//! New-note templates set on a folder or a workspace: a title and a body with
//! placeholders in braces, filled in when a note is made (decisions/biko.md
//! §2.3). Both apps expand them here, so a note made on the Mac and one made
//! on the web read the same.
//!
//! Placeholders:
//!
//! - `{date}` 2026-11-26, `{time}` 14:05, `{weekday}` Thursday
//! - `{folder}` and `{workspace}`: their names
//! - `{cursor}`: where the caret starts (the end of the note otherwise)
//! - Date formats in Moment's tokens, alone or together: `{YYYY}-{MM}-{DD}`,
//!   `{YYYY-MM-DD}`, `{dddd, MMMM Do}`, or spelled out as `{date:WW}`. See
//!   [`TOKENS`]. Text in square brackets inside a format is kept as written.
//!
//! Anything else in braces is left alone, so markdown that happens to use
//! braces survives. [`guide`] is what a template editor shows of all this, so
//! both apps explain exactly what's understood here.

use serde::{Deserialize, Serialize};

/// A note to start from: its title (the leading `# ` heading) and its body.
#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
pub struct NoteTemplate {
    pub title: String,
    pub body: String,
}

impl NoteTemplate {
    /// Whether the template would make an ordinary empty note.
    pub fn is_blank(&self) -> bool {
        self.title.trim().is_empty() && self.body.trim().is_empty()
    }
}

/// What a template is filled in with.
#[derive(Clone, Debug, Default)]
pub struct TemplateContext {
    /// Milliseconds since the Unix epoch.
    pub now: i64,
    /// The device's offset from UTC, in minutes east (UTC+1 is 60).
    pub offset_minutes: i32,
    pub folder: String,
    pub workspace: String,
}

/// A note's text made from a template, and where its caret starts.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct NewNoteText {
    pub text: String,
    /// The caret, in UTF-16 code units (CodeMirror's and NSString's offsets).
    pub cursor: usize,
}

/// The date tokens a format understands, by what they stand for.
pub const TOKENS: &[(&str, &[&str])] = &[
    ("Year", &["YYYY", "YY"]),
    ("Quarter", &["Q"]),
    ("Month", &["MMMM", "MMM", "MM", "M"]),
    ("Day", &["DD", "D", "Do"]),
    ("Weekday", &["dddd", "ddd"]),
    ("ISO week", &["WW", "W"]),
    ("Hour, 24-hour", &["HH", "H"]),
    ("Hour, 12-hour", &["hh", "h"]),
    ("Minutes", &["mm"]),
    ("AM or PM", &["A", "a"]),
];

/// The placeholders a template editor offers as buttons, and what each stands for.
pub const PLACEHOLDERS: &[(&str, &str)] = &[
    ("{date}", "Today's date"),
    ("{time}", "The time"),
    ("{weekday}", "Today's weekday"),
    ("{folder}", "The folder's name"),
    ("{workspace}", "The workspace's name"),
    ("{cursor}", "Where the caret starts"),
];

/// Tokens together in one pair of braces, as examples.
const FORMATS: &[&str] = &["{YYYY-MM-DD}", "{dddd, MMMM Do}", "{[Week] W, YYYY}"];

/// Something to type, and what it makes right now.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct Sample {
    /// A format, `{YYYY-MM-DD}`, or a token alone, `YYYY`.
    pub text: String,
    pub example: String,
}

/// A placeholder, as its button explains it.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct Placeholder {
    pub text: String,
    pub meaning: String,
    /// What it makes right now; empty for `{cursor}`.
    pub example: String,
}

/// The date tokens for one thing: the month's, say.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct TokenGroup {
    pub meaning: String,
    pub tokens: Vec<Sample>,
}

/// What a template editor shows of the syntax, each with what it makes now.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct TemplateGuide {
    /// Offered as buttons.
    pub placeholders: Vec<Placeholder>,
    /// Tokens together in one pair of braces, with text kept as written.
    pub formats: Vec<Sample>,
    /// Every date token, for a table of them.
    pub tokens: Vec<TokenGroup>,
}

/// The placeholders and date tokens, each filled in from `ctx`.
pub fn guide(ctx: &TemplateContext) -> TemplateGuide {
    let made = |typed: &str| expand(typed, ctx).replace(CURSOR, "");
    let sample = |text: &str, typed: &str| Sample { text: text.into(), example: made(typed) };
    TemplateGuide {
        placeholders: PLACEHOLDERS
            .iter()
            .map(|&(p, m)| Placeholder { text: p.into(), meaning: m.into(), example: made(p) })
            .collect(),
        formats: FORMATS.iter().map(|&f| sample(f, f)).collect(),
        tokens: TOKENS
            .iter()
            .map(|&(m, list)| TokenGroup {
                meaning: m.into(),
                tokens: list.iter().map(|&t| sample(t, &format!("{{{t}}}"))).collect(),
            })
            .collect(),
    }
}

const MONTHS: [&str; 12] = [
    "January",
    "February",
    "March",
    "April",
    "May",
    "June",
    "July",
    "August",
    "September",
    "October",
    "November",
    "December",
];
const WEEKDAYS: [&str; 7] =
    ["Sunday", "Monday", "Tuesday", "Wednesday", "Thursday", "Friday", "Saturday"];

/// A moment on the device's clock, broken into its fields.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Civil {
    year: i64,
    month: u32,
    day: u32,
    hour: u32,
    minute: u32,
    /// 0 is Sunday.
    weekday: u32,
    /// 1 is the first of January.
    ordinal: u32,
}

/// Days since 1970-01-01 to (year, month, day), proleptic Gregorian.
fn civil_from_days(days: i64) -> (i64, u32, u32) {
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let m = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
    let y = yoe + era * 400 + i64::from(m <= 2);
    (y, m, d)
}

fn days_from_civil(y: i64, m: u32, d: u32) -> i64 {
    let y = if m <= 2 { y - 1 } else { y };
    let era = y.div_euclid(400);
    let yoe = y.rem_euclid(400);
    let mp = i64::from((m + 9) % 12);
    let doy = (153 * mp + 2) / 5 + i64::from(d) - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe - 719_468
}

fn is_leap(y: i64) -> bool {
    (y.rem_euclid(4) == 0 && y.rem_euclid(100) != 0) || y.rem_euclid(400) == 0
}

impl Civil {
    fn at(now: i64, offset_minutes: i32) -> Civil {
        let ms = now + i64::from(offset_minutes) * 60_000;
        let days = ms.div_euclid(86_400_000);
        let in_day = ms.rem_euclid(86_400_000) / 1000;
        let (year, month, day) = civil_from_days(days);
        Civil {
            year,
            month,
            day,
            hour: (in_day / 3600) as u32,
            minute: (in_day / 60 % 60) as u32,
            weekday: (days + 4).rem_euclid(7) as u32,
            ordinal: (days - days_from_civil(year, 1, 1) + 1) as u32,
        }
    }

    /// The ISO 8601 week: weeks start on Monday, and week 1 holds the year's
    /// first Thursday.
    fn iso_week(&self) -> u32 {
        let iso_wd = if self.weekday == 0 { 7 } else { self.weekday } as i64;
        let week = (i64::from(self.ordinal) - iso_wd + 10) / 7;
        let weeks_in = |y: i64| {
            let jan1 = (days_from_civil(y, 1, 1) + 4).rem_euclid(7); // 0 Sunday
            if jan1 == 4 || (jan1 == 3 && is_leap(y)) { 53i64 } else { 52 }
        };
        if week < 1 {
            weeks_in(self.year - 1) as u32
        } else if week > weeks_in(self.year) {
            1
        } else {
            week as u32
        }
    }
}

fn ordinal_suffix(n: u32) -> &'static str {
    match (n % 10, n % 100) {
        (_, 11..=13) => "th",
        (1, _) => "st",
        (2, _) => "nd",
        (3, _) => "rd",
        _ => "th",
    }
}

/// The value of one token, or `None` if `tok` isn't one.
fn token(tok: &str, c: &Civil) -> Option<String> {
    let h12 = if c.hour.is_multiple_of(12) { 12 } else { c.hour % 12 };
    Some(match tok {
        "YYYY" => format!("{:04}", c.year),
        "YY" => format!("{:02}", c.year.rem_euclid(100)),
        "Q" => ((c.month - 1) / 3 + 1).to_string(),
        "MMMM" => MONTHS[c.month as usize - 1].to_string(),
        "MMM" => MONTHS[c.month as usize - 1][..3].to_string(),
        "MM" => format!("{:02}", c.month),
        "M" => c.month.to_string(),
        "DD" => format!("{:02}", c.day),
        "D" => c.day.to_string(),
        "Do" => format!("{}{}", c.day, ordinal_suffix(c.day)),
        "dddd" => WEEKDAYS[c.weekday as usize].to_string(),
        "ddd" => WEEKDAYS[c.weekday as usize][..3].to_string(),
        "WW" => format!("{:02}", c.iso_week()),
        "W" => c.iso_week().to_string(),
        "HH" => format!("{:02}", c.hour),
        "H" => c.hour.to_string(),
        "hh" => format!("{h12:02}"),
        "h" => h12.to_string(),
        "mm" => format!("{:02}", c.minute),
        "A" => if c.hour < 12 { "AM" } else { "PM" }.to_string(),
        "a" => if c.hour < 12 { "am" } else { "pm" }.to_string(),
        _ => return None,
    })
}

/// Formats a date with Moment's tokens. With `strict`, a letter that isn't
/// part of a token makes it not a format (`None`), so `{note}` stays as
/// written; otherwise such letters are kept.
fn format_date(fmt: &str, c: &Civil, strict: bool) -> Option<String> {
    let mut out = String::new();
    let mut tokens = 0;
    let mut rest = fmt;
    'outer: while let Some(ch) = rest.chars().next() {
        if ch == '['
            && let Some(end) = rest.find(']')
        {
            out.push_str(&rest[1..end]);
            rest = &rest[end + 1..];
            continue;
        }
        if ch.is_ascii_alphabetic() {
            // The longest token that starts here.
            for len in (1..=4).rev() {
                if let Some(t) = rest.get(..len)
                    && let Some(v) = token(t, c)
                {
                    out.push_str(&v);
                    rest = &rest[len..];
                    tokens += 1;
                    continue 'outer;
                }
            }
            if strict {
                return None;
            }
        } else if strict && !matches!(ch, ' ' | '-' | '/' | '.' | ':' | ',' | '_' | '·' | '–') {
            return None;
        }
        out.push(ch);
        rest = &rest[ch.len_utf8()..];
    }
    (tokens > 0 || !strict).then_some(out)
}

/// Where `{cursor}` sits after expansion, as a marker no note contains.
const CURSOR: char = '\u{E000}';

/// Fills in a template string's placeholders.
pub fn expand(s: &str, ctx: &TemplateContext) -> String {
    let c = Civil::at(ctx.now, ctx.offset_minutes);
    let mut out = String::with_capacity(s.len());
    let mut rest = s;
    while let Some(open) = rest.find('{') {
        out.push_str(&rest[..open]);
        let after = &rest[open + 1..];
        let Some(close) = after.find(['}', '{', '\n']).filter(|&i| after[i..].starts_with('}'))
        else {
            out.push('{');
            rest = after;
            continue;
        };
        let inner = &after[..close];
        let value = match inner.trim() {
            "date" => format_date("YYYY-MM-DD", &c, false),
            "time" => format_date("HH:mm", &c, false),
            "weekday" => format_date("dddd", &c, false),
            "folder" => Some(ctx.folder.clone()),
            "workspace" => Some(ctx.workspace.clone()),
            "cursor" => Some(CURSOR.to_string()),
            t => match t.split_once(':') {
                Some(("date" | "time", fmt)) => format_date(fmt, &c, false),
                _ => format_date(inner, &c, true),
            },
        };
        match value {
            Some(v) => out.push_str(&v),
            None => {
                out.push('{');
                out.push_str(inner);
                out.push('}');
            }
        }
        rest = &after[close + 1..];
    }
    out.push_str(rest);
    out
}

fn utf16_len(s: &str) -> usize {
    s.encode_utf16().count()
}

/// A new note's text: `# title`, a blank line and the body, placeholders
/// filled in. `title`, when given (Go to's "Create note “…”"), replaces the
/// template's. The caret starts on an empty title, else at `{cursor}`, else at
/// the end.
pub fn note_text(t: &NoteTemplate, title: Option<&str>, ctx: &TemplateContext) -> NewNoteText {
    let title = match title {
        Some(given) => given.trim().to_string(),
        None => expand(&t.title, ctx).replace(['\r', '\n'], " ").trim().to_string(),
    };
    let body = expand(&t.body, ctx);
    let body = body.trim_start_matches(['\r', '\n']).trim_end_matches(['\r', '\n']);
    let untitled = title.replace(CURSOR, "").trim().is_empty();
    let mut text = format!("# {}", if untitled { "" } else { &title });
    if !body.is_empty() {
        text.push_str("\n\n");
        text.push_str(body);
    } else if !untitled {
        // Somewhere to start writing under the title.
        text.push_str("\n\n");
    }
    let marked = text.find(CURSOR).map(|at| utf16_len(&text[..at]));
    let text: String = text.chars().filter(|&ch| ch != CURSOR).collect();
    let cursor = match marked {
        // An empty title is written first.
        _ if untitled => utf16_len("# "),
        Some(at) => at,
        None => utf16_len(&text),
    };
    NewNoteText { text, cursor }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Thursday 26 November 2026, 14:05 at UTC+1.
    fn ctx() -> TemplateContext {
        TemplateContext {
            now: 1_795_698_300_000,
            offset_minutes: 60,
            folder: "Diary".into(),
            workspace: "Notes".into(),
        }
    }

    #[test]
    fn civil_dates() {
        let c = Civil::at(ctx().now, ctx().offset_minutes);
        assert_eq!((c.year, c.month, c.day, c.hour, c.minute), (2026, 11, 26, 14, 5));
        assert_eq!(c.weekday, 4);
        assert_eq!(c.ordinal, 330);
        // Midnight in UTC is still the evening before at UTC−5.
        let c = Civil::at(1_767_225_600_000, -300); // 2026-01-01T00:00Z
        assert_eq!((c.year, c.month, c.day, c.hour), (2025, 12, 31, 19));
        assert_eq!(c.weekday, 3);
    }

    #[test]
    fn iso_weeks() {
        let week = |y, m, d| {
            let ms = days_from_civil(y, m, d) * 86_400_000;
            Civil::at(ms, 0).iso_week()
        };
        assert_eq!(week(2026, 11, 26), 48);
        assert_eq!(week(2026, 1, 1), 1); // a Thursday
        assert_eq!(week(2021, 1, 1), 53); // a Friday: the last week of 2020
        assert_eq!(week(2024, 12, 30), 1); // a Monday: the first week of 2025
        assert_eq!(week(2027, 1, 3), 53); // a Sunday: the last week of 2026
    }

    #[test]
    fn placeholders() {
        let c = ctx();
        assert_eq!(expand("# {YYYY}-{MM}-{DD}", &c), "# 2026-11-26");
        assert_eq!(expand("{YYYY-MM-DD}", &c), "2026-11-26");
        assert_eq!(expand("{date} {time}", &c), "2026-11-26 14:05");
        assert_eq!(expand("{dddd, MMMM Do}", &c), "Thursday, November 26th");
        assert_eq!(expand("{date:[Week] W, YYYY}", &c), "Week 48, 2026");
        assert_eq!(expand("{ddd} {D} {MMM} · {h}:{mm} {a}", &c), "Thu 26 Nov · 2:05 pm");
        assert_eq!(expand("Q{Q} {YY}", &c), "Q4 26");
        assert_eq!(expand("{folder} in {workspace}", &c), "Diary in Notes");
        // Not placeholders: left as written.
        assert_eq!(expand("{note} {} {x: 1} {unclosed", &c), "{note} {} {x: 1} {unclosed");
        assert_eq!(expand("`fn f() { 1 }`", &c), "`fn f() { 1 }`");
        assert_eq!(expand("{{YYYY}}", &c), "{2026}");
    }

    #[test]
    fn guide_samples() {
        let g = guide(&ctx());
        let placeholders: Vec<Sample> = g
            .placeholders
            .iter()
            .map(|p| Sample { text: p.text.clone(), example: p.example.clone() })
            .collect();
        let placeholders: Vec<&Sample> = placeholders.iter().collect();
        let tokens: Vec<&Sample> = g.tokens.iter().flat_map(|t| &t.tokens).collect();
        let made = |list: &[&Sample], text: &str| {
            list.iter().find(|e| e.text == text).map(|e| e.example.clone())
        };
        let formats: Vec<&Sample> = g.formats.iter().collect();
        assert_eq!(made(&placeholders, "{date}").as_deref(), Some("2026-11-26"));
        assert_eq!(made(&placeholders, "{folder}").as_deref(), Some("Diary"));
        assert_eq!(made(&placeholders, "{cursor}").as_deref(), Some(""));
        assert_eq!(made(&formats, "{[Week] W, YYYY}").as_deref(), Some("Week 48, 2026"));
        assert_eq!(made(&tokens, "Do").as_deref(), Some("26th"));
        assert_eq!(made(&tokens, "a").as_deref(), Some("pm"));
        // Every token `format_date` knows is listed, once.
        let listed: std::collections::HashSet<_> = tokens.iter().map(|e| e.text.as_str()).collect();
        assert_eq!((listed.len(), tokens.len()), (21, 21));
        // Everything listed is understood: nothing is left as written.
        for e in placeholders.iter().chain(&formats).chain(&tokens) {
            assert!(!e.example.contains(['{', '}']), "{} isn't understood", e.text);
            assert!(e.text == "{cursor}" || !e.example.is_empty(), "{} makes nothing", e.text);
        }
        assert_eq!(g.placeholders[0].meaning, "Today's date");
    }

    #[test]
    fn ordinals() {
        let s: Vec<_> = [1, 2, 3, 4, 11, 12, 13, 21, 22, 23, 31]
            .iter()
            .map(|&n| format!("{n}{}", ordinal_suffix(n)))
            .collect();
        assert_eq!(
            s,
            ["1st", "2nd", "3rd", "4th", "11th", "12th", "13th", "21st", "22nd", "23rd", "31st"]
        );
    }

    #[test]
    fn notes_from_templates() {
        let c = ctx();
        let t = |title: &str, body: &str| NoteTemplate { title: title.into(), body: body.into() };
        // A dated title: the caret under it.
        let n = note_text(&t("{YYYY}-{MM}-{DD}", ""), None, &c);
        assert_eq!(n.text, "# 2026-11-26\n\n");
        assert_eq!(n.cursor, n.text.len());
        // No title: the caret on the title line, the body below.
        let n = note_text(&t("", "## Notes\n\n- "), None, &c);
        assert_eq!(n.text, "# \n\n## Notes\n\n- ");
        assert_eq!(n.cursor, 2);
        // {cursor} marks the place.
        let n = note_text(&t("Standup {date}", "Yesterday: {cursor}\nToday: "), None, &c);
        assert_eq!(n.text, "# Standup 2026-11-26\n\nYesterday: \nToday: ");
        assert_eq!(n.cursor, "# Standup 2026-11-26\n\nYesterday: ".len());
        // A given title wins.
        let n = note_text(&t("{date}", "Body"), Some("Groceries"), &c);
        assert_eq!(n.text, "# Groceries\n\nBody");
        // Offsets are UTF-16.
        let n = note_text(&t("Café 🍰", ""), None, &c);
        assert_eq!(n.cursor, n.text.encode_utf16().count());
    }
}
