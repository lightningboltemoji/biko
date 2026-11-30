//! Export a space as markdown files plus `attachments/`, zipped; import a
//! folder of markdown (Obsidian vaults, Bear exports) (PLAN stage 2).

use std::collections::{HashMap, HashSet};

/// A file name safe on every common filesystem.
pub fn sanitize(name: &str) -> String {
    let mut s: String = name
        .chars()
        .map(|c| match c {
            '/' | '\\' | ':' | '*' | '?' | '"' | '<' | '>' | '|' => '-',
            c if c.is_control() => ' ',
            c => c,
        })
        .collect();
    s = s.trim().trim_matches('.').trim().to_string();
    if s.chars().count() > 120 {
        s = s.chars().take(120).collect::<String>().trim_end().to_string();
    }
    if s.is_empty() { "Untitled".into() } else { s }
}

/// Picks `base.ext`, `base 2.ext`, … not yet in `used` (case-insensitively).
pub fn dedupe(used: &mut HashSet<String>, base: &str, ext: &str) -> String {
    let mut n = 1;
    loop {
        let name = if n == 1 { format!("{base}{ext}") } else { format!("{base} {n}{ext}") };
        if used.insert(name.to_lowercase()) {
            return name;
        }
        n += 1;
    }
}

/// Percent-encodes a path for a markdown link target.
pub fn link_path(p: &str) -> String {
    let mut out = String::new();
    for b in p.bytes() {
        match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' | b'/' => {
                out.push(b as char)
            }
            _ => out.push_str(&format!("%{b:02X}")),
        }
    }
    out
}

pub fn percent_decode(s: &str) -> String {
    let b = s.as_bytes();
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'%'
            && i + 2 < b.len()
            && let Ok(v) = u8::from_str_radix(&s[i + 1..i + 3], 16)
        {
            out.push(v);
            i += 3;
            continue;
        }
        out.push(b[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

pub fn mime_for(name: &str) -> &'static str {
    let ext = name.rsplit_once('.').map(|(_, e)| e.to_ascii_lowercase()).unwrap_or_default();
    match ext.as_str() {
        "png" => "image/png",
        "jpg" | "jpeg" => "image/jpeg",
        "gif" => "image/gif",
        "webp" => "image/webp",
        "svg" => "image/svg+xml",
        "heic" => "image/heic",
        "avif" => "image/avif",
        "pdf" => "application/pdf",
        "txt" => "text/plain",
        "md" | "markdown" => "text/markdown",
        "csv" => "text/csv",
        "json" => "application/json",
        "zip" => "application/zip",
        "mp3" => "audio/mpeg",
        "m4a" => "audio/mp4",
        "wav" => "audio/wav",
        "mp4" => "video/mp4",
        "mov" => "video/quicktime",
        _ => "application/octet-stream",
    }
}

/// Width and height of a PNG, JPEG, GIF or WebP image, read from its header.
pub fn image_size(b: &[u8]) -> Option<(u32, u32)> {
    let be32 =
        |i: usize| -> Option<u32> { Some(u32::from_be_bytes(b.get(i..i + 4)?.try_into().ok()?)) };
    let be16 = |i: usize| -> Option<u32> {
        Some(u16::from_be_bytes(b.get(i..i + 2)?.try_into().ok()?) as u32)
    };
    let le16 = |i: usize| -> Option<u32> {
        Some(u16::from_le_bytes(b.get(i..i + 2)?.try_into().ok()?) as u32)
    };
    if b.starts_with(b"\x89PNG\r\n\x1a\n") {
        return Some((be32(16)?, be32(20)?));
    }
    if b.starts_with(b"GIF8") {
        return Some((le16(6)?, le16(8)?));
    }
    if b.len() > 30 && &b[0..4] == b"RIFF" && &b[8..12] == b"WEBP" {
        match &b[12..16] {
            b"VP8X" => {
                let w = 1 + (b[24] as u32 | (b[25] as u32) << 8 | (b[26] as u32) << 16);
                let h = 1 + (b[27] as u32 | (b[28] as u32) << 8 | (b[29] as u32) << 16);
                return Some((w, h));
            }
            b"VP8 " => return Some((le16(26)? & 0x3fff, le16(28)? & 0x3fff)),
            b"VP8L" => {
                let v = u32::from_le_bytes(b.get(21..25)?.try_into().ok()?);
                return Some((1 + (v & 0x3fff), 1 + ((v >> 14) & 0x3fff)));
            }
            _ => return None,
        }
    }
    if b.starts_with(&[0xff, 0xd8]) {
        let mut i = 2;
        while i + 9 < b.len() {
            if b[i] != 0xff {
                i += 1;
                continue;
            }
            let marker = b[i + 1];
            if matches!(marker, 0xc0..=0xc3 | 0xc5..=0xc7 | 0xc9..=0xcb | 0xcd..=0xcf) {
                return Some((be16(i + 7)?, be16(i + 5)?));
            }
            if marker == 0xd8 || marker == 0x01 || (0xd0..=0xd7).contains(&marker) {
                i += 2;
                continue;
            }
            i += 2 + be16(i + 2)? as usize;
        }
    }
    None
}

// ------------------------------------------------------------ zip

/// A minimal zip writer: stored entries, UTF-8 names, CRC-32.
pub struct ZipWriter {
    out: Vec<u8>,
    central: Vec<u8>,
    count: u16,
    dos_time: u16,
    dos_date: u16,
}

impl ZipWriter {
    /// `now_ms` stamps every entry (UTC).
    pub fn new(now_ms: i64) -> ZipWriter {
        let (dos_date, dos_time) = dos_datetime(now_ms);
        ZipWriter { out: Vec::new(), central: Vec::new(), count: 0, dos_time, dos_date }
    }

    pub fn add(&mut self, name: &str, data: &[u8]) {
        let crc = crc32fast::hash(data);
        let offset = self.out.len() as u32;
        let name_b = name.as_bytes();
        let len = data.len() as u32;
        // Local file header.
        self.out.extend_from_slice(&0x0403_4b50u32.to_le_bytes());
        self.out.extend_from_slice(&20u16.to_le_bytes()); // version needed
        self.out.extend_from_slice(&0x0800u16.to_le_bytes()); // UTF-8 names
        self.out.extend_from_slice(&0u16.to_le_bytes()); // stored
        self.out.extend_from_slice(&self.dos_time.to_le_bytes());
        self.out.extend_from_slice(&self.dos_date.to_le_bytes());
        self.out.extend_from_slice(&crc.to_le_bytes());
        self.out.extend_from_slice(&len.to_le_bytes());
        self.out.extend_from_slice(&len.to_le_bytes());
        self.out.extend_from_slice(&(name_b.len() as u16).to_le_bytes());
        self.out.extend_from_slice(&0u16.to_le_bytes());
        self.out.extend_from_slice(name_b);
        self.out.extend_from_slice(data);
        // Central directory record.
        let c = &mut self.central;
        c.extend_from_slice(&0x0201_4b50u32.to_le_bytes());
        c.extend_from_slice(&20u16.to_le_bytes()); // made by
        c.extend_from_slice(&20u16.to_le_bytes()); // needed
        c.extend_from_slice(&0x0800u16.to_le_bytes());
        c.extend_from_slice(&0u16.to_le_bytes());
        c.extend_from_slice(&self.dos_time.to_le_bytes());
        c.extend_from_slice(&self.dos_date.to_le_bytes());
        c.extend_from_slice(&crc.to_le_bytes());
        c.extend_from_slice(&len.to_le_bytes());
        c.extend_from_slice(&len.to_le_bytes());
        c.extend_from_slice(&(name_b.len() as u16).to_le_bytes());
        c.extend_from_slice(&[0; 2 + 2 + 2 + 2 + 4]); // extra, comment, disk, internal, external
        c.extend_from_slice(&offset.to_le_bytes());
        c.extend_from_slice(name_b);
        self.count += 1;
    }

    pub fn finish(mut self) -> Vec<u8> {
        let cd_offset = self.out.len() as u32;
        let cd_len = self.central.len() as u32;
        self.out.extend_from_slice(&self.central);
        self.out.extend_from_slice(&0x0605_4b50u32.to_le_bytes());
        self.out.extend_from_slice(&[0; 4]);
        self.out.extend_from_slice(&self.count.to_le_bytes());
        self.out.extend_from_slice(&self.count.to_le_bytes());
        self.out.extend_from_slice(&cd_len.to_le_bytes());
        self.out.extend_from_slice(&cd_offset.to_le_bytes());
        self.out.extend_from_slice(&0u16.to_le_bytes());
        self.out
    }
}

fn dos_datetime(ms: i64) -> (u16, u16) {
    let secs = ms.div_euclid(1000);
    let days = secs.div_euclid(86_400);
    let rem = secs.rem_euclid(86_400);
    // Civil date from days since 1970-01-01 (Howard Hinnant's algorithm).
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = if m <= 2 { y + 1 } else { y };
    let y = y.clamp(1980, 2107);
    let date = (((y - 1980) << 9) | (m << 5) | d) as u16;
    let time = (((rem / 3600) << 11) | (((rem % 3600) / 60) << 5) | ((rem % 60) / 2)) as u16;
    (date, time)
}

// ------------------------------------------------------------ import parsing

/// A note found in an import, before anything is created.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ImportNote {
    /// Folder path components, from the import root.
    pub folders: Vec<String>,
    /// File name without extension.
    pub name: String,
    pub text: String,
    /// The directory links resolve against, as a path into the import.
    pub base_dir: String,
}

/// Splits an import into notes and other files. Drops hidden files, strips a
/// single common root folder, and opens Bear `.textbundle`s.
pub fn plan_import(files: &[(String, Vec<u8>)]) -> (Vec<ImportNote>, HashMap<String, usize>) {
    let norm = |p: &str| -> String { p.trim_start_matches('/').replace('\\', "/") };
    let mut paths: Vec<(String, usize)> = files
        .iter()
        .enumerate()
        .map(|(i, (p, _))| (norm(p), i))
        .filter(|(p, _)| !p.split('/').any(|c| c.starts_with('.') || c == "__MACOSX"))
        .collect();
    // Strip one common root folder (a dropped vault or an exported space).
    let first: HashSet<&str> =
        paths.iter().map(|(p, _)| p.split('/').next().unwrap_or("")).collect();
    if first.len() == 1 && paths.iter().all(|(p, _)| p.contains('/')) {
        let root = first.into_iter().next().unwrap().to_string();
        if !root.ends_with(".textbundle") {
            for (p, _) in paths.iter_mut() {
                *p = p[root.len() + 1..].to_string();
            }
        }
    }
    let others: HashMap<String, usize> =
        paths.iter().filter(|(p, _)| !is_markdown(p)).map(|(p, i)| (p.clone(), *i)).collect();
    let mut notes = Vec::new();
    for (p, i) in &paths {
        if !is_markdown(p) {
            continue;
        }
        let parts: Vec<&str> = p.split('/').collect();
        let file = parts[parts.len() - 1];
        let mut folders: Vec<String> =
            parts[..parts.len() - 1].iter().map(|s| s.to_string()).collect();
        let base_dir = folders.join("/");
        let mut name = file.rsplit_once('.').map(|(n, _)| n).unwrap_or(file).to_string();
        // Bear: Note.textbundle/text.md → a note called "Note".
        if let Some(last) = folders.last()
            && let Some(stem) = last.strip_suffix(".textbundle")
        {
            name = stem.to_string();
            folders.pop();
        }
        let text = String::from_utf8_lossy(&files[*i].1).replace("\r\n", "\n");
        notes.push(ImportNote { folders, name, text, base_dir });
    }
    notes.sort_by(|a, b| (&a.folders, &a.name).cmp(&(&b.folders, &b.name)));
    (notes, others)
}

fn is_markdown(p: &str) -> bool {
    let l = p.to_ascii_lowercase();
    l.ends_with(".md") || l.ends_with(".markdown")
}

/// Resolves `rel` against `dir` (both import paths), handling `.` and `..`.
pub fn resolve_path(dir: &str, rel: &str) -> String {
    let mut parts: Vec<&str> = if rel.starts_with('/') {
        Vec::new()
    } else {
        dir.split('/').filter(|s| !s.is_empty()).collect()
    };
    for c in rel.split('/') {
        match c {
            "" | "." => {}
            ".." => {
                parts.pop();
            }
            c => parts.push(c),
        }
    }
    parts.join("/")
}

/// Rewrites a note's links to imported files. `find` maps a link target
/// (relative path, or a bare name for `![[wiki]]` embeds) to the replacement
/// URL, or `None` to leave the link alone.
pub fn rewrite_links(text: &str, mut find: impl FnMut(&str, bool) -> Option<String>) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while !rest.is_empty() {
        // Obsidian embeds: ![[file.png]] or ![[file.png|300]]
        if let Some(r) = rest.strip_prefix("![[")
            && let Some(end) = r.find("]]")
        {
            let inner = &r[..end];
            let target = inner.split('|').next().unwrap_or("").trim();
            if let Some(url) = find(target, true) {
                let alt = target.rsplit('/').next().unwrap_or(target);
                out.push_str(&format!("![{alt}]({url})"));
                rest = &r[end + 2..];
                continue;
            }
        }
        // Standard links and images: [text](target) or ![alt](target)
        if rest.starts_with("](") {
            let r = &rest[2..];
            if let Some(end) = r.find(')') {
                let raw = &r[..end];
                let (target, title) = match raw.split_once(" \"") {
                    Some((t, ti)) => (t, Some(ti)),
                    None => (raw, None),
                };
                let target = target.trim().trim_start_matches('<').trim_end_matches('>');
                let external = target.contains("://")
                    || target.starts_with("mailto:")
                    || target.starts_with("attachment:")
                    || target.starts_with('#');
                if !external
                    && !target.is_empty()
                    && let Some(url) = find(&percent_decode(target), false)
                {
                    out.push_str("](");
                    out.push_str(&url);
                    if let Some(t) = title {
                        out.push_str(" \"");
                        out.push_str(t);
                    }
                    out.push(')');
                    rest = &r[end + 1..];
                    continue;
                }
            }
        }
        let ch = rest.chars().next().unwrap();
        out.push(ch);
        rest = &rest[ch.len_utf8()..];
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names() {
        assert_eq!(sanitize("a/b: c?"), "a-b- c-");
        assert_eq!(sanitize("  ..  "), "Untitled");
        let mut used = HashSet::new();
        assert_eq!(dedupe(&mut used, "Note", ".md"), "Note.md");
        assert_eq!(dedupe(&mut used, "note", ".md"), "note 2.md");
        assert_eq!(link_path("attachments/my file.png"), "attachments/my%20file.png");
        assert_eq!(percent_decode("my%20file.png"), "my file.png");
    }

    #[test]
    fn zip_is_readable_shape() {
        let mut z = ZipWriter::new(1_700_000_000_000);
        z.add("a.md", b"hello");
        z.add("dir/é.md", b"");
        let b = z.finish();
        assert_eq!(&b[0..4], b"PK\x03\x04");
        assert_eq!(&b[b.len() - 22..b.len() - 18], b"PK\x05\x06");
        assert_eq!(u16::from_le_bytes([b[b.len() - 12], b[b.len() - 11]]), 2);
        let (d, _) = dos_datetime(1_700_000_000_000); // 2023-11-14
        assert_eq!(d >> 9, 43);
        assert_eq!((d >> 5) & 0xf, 11);
        assert_eq!(d & 0x1f, 14);
    }

    #[test]
    fn image_headers() {
        let mut png = b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR".to_vec();
        png.extend_from_slice(&640u32.to_be_bytes());
        png.extend_from_slice(&480u32.to_be_bytes());
        assert_eq!(image_size(&png), Some((640, 480)));
        let gif = b"GIF89a\x10\x00\x20\x00".to_vec();
        assert_eq!(image_size(&gif), Some((16, 32)));
    }

    #[test]
    fn plans_obsidian_and_bear() {
        let files = vec![
            ("Vault/.obsidian/app.json".to_string(), b"{}".to_vec()),
            ("Vault/Ideas.md".to_string(), b"# Ideas\n![[pic.png]]".to_vec()),
            ("Vault/Work/Plan.md".to_string(), b"see ![x](../img/a%20b.png)".to_vec()),
            ("Vault/img/a b.png".to_string(), vec![1]),
            ("Vault/pic.png".to_string(), vec![2]),
            ("Vault/Trip.textbundle/text.md".to_string(), b"![](assets/t.jpg)".to_vec()),
            ("Vault/Trip.textbundle/assets/t.jpg".to_string(), vec![3]),
        ];
        let (notes, others) = plan_import(&files);
        assert_eq!(notes.len(), 3);
        assert!(others.contains_key("img/a b.png"));
        assert!(!others.keys().any(|k| k.contains(".obsidian")));
        let trip = notes.iter().find(|n| n.name == "Trip").unwrap();
        assert!(trip.folders.is_empty());
        assert_eq!(resolve_path(&trip.base_dir, "assets/t.jpg"), "Trip.textbundle/assets/t.jpg");
        let plan = notes.iter().find(|n| n.name == "Plan").unwrap();
        assert_eq!(plan.folders, vec!["Work"]);
        let rewritten = rewrite_links(&plan.text, |t, _| {
            assert_eq!(resolve_path(&plan.base_dir, t), "img/a b.png");
            Some("attachment:X".into())
        });
        assert_eq!(rewritten, "see ![x](attachment:X)");
        let ideas = notes.iter().find(|n| n.name == "Ideas").unwrap();
        assert_eq!(
            rewrite_links(&ideas.text, |t, wiki| {
                assert!(wiki);
                assert_eq!(t, "pic.png");
                Some("attachment:Y".into())
            }),
            "# Ideas\n![pic.png](attachment:Y)"
        );
        assert_eq!(
            rewrite_links("[site](https://a.b)", |_, _| Some("no".into())),
            "[site](https://a.b)"
        );
    }
}
