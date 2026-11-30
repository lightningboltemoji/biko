//! Search over the decrypted notes held in memory, for Go to (PLAN §13.3).

use super::{Engine, SearchHit};
use crate::doc::index::{NodeKind, TreeItem};
use crate::doc::text::utf16_len;
use crate::ids::SpaceId;

/// Case-insensitive search of titles and bodies in one space. Every term must
/// appear; title matches rank first.
pub fn search_notes(
    items: &[(TreeItem, Vec<String>, String)],
    query: &str,
    limit: usize,
) -> Vec<SearchHit> {
    let terms: Vec<String> = query.split_whitespace().map(|t| t.to_lowercase()).collect();
    if terms.is_empty() {
        return Vec::new();
    }
    let mut hits = Vec::new();
    for (item, path, body) in items {
        let Some(note) = item.note else { continue };
        let title_l = item.title.to_lowercase();
        let body_l = body.to_lowercase();
        if !terms.iter().all(|t| title_l.contains(t.as_str()) || body_l.contains(t.as_str())) {
            continue;
        }
        let mut score = 0i64;
        for t in &terms {
            if title_l.starts_with(t.as_str()) {
                score += 100;
            } else if title_l.contains(t.as_str()) {
                score += 50;
            }
            score += body_l.matches(t.as_str()).count().min(20) as i64;
        }
        let (snippet, highlights) = snippet(body, &body_l, &terms);
        hits.push(SearchHit {
            note,
            node: item.id.clone(),
            title: item.title.clone(),
            path: path.clone(),
            snippet,
            highlights,
            score,
        });
    }
    hits.sort_by(|a, b| b.score.cmp(&a.score).then_with(|| a.title.cmp(&b.title)));
    hits.truncate(limit);
    hits
}

/// About 120 characters around the first match, on one line.
fn snippet(body: &str, body_l: &str, terms: &[String]) -> (String, Vec<(usize, usize)>) {
    // Lowercasing can change byte lengths; work in chars to stay aligned.
    let chars: Vec<char> = body.chars().collect();
    let lower: Vec<char> = body_l.chars().collect();
    if chars.len() != lower.len() {
        let s: String = body.chars().take(120).collect::<String>().replace('\n', " ");
        return (s, Vec::new());
    }
    let find = |t: &str| -> Option<usize> {
        let tc: Vec<char> = t.chars().collect();
        lower.windows(tc.len()).position(|w| w == tc.as_slice())
    };
    let first = terms.iter().filter_map(|t| find(t)).min().unwrap_or(0);
    let start = first.saturating_sub(40);
    let end = (start + 120).min(chars.len());
    let window: String = chars[start..end].iter().collect();
    let window = window.replace('\n', " ");
    let mut s = String::new();
    if start > 0 {
        s.push('…');
    }
    s.push_str(window.trim_start());
    if end < chars.len() {
        s.push('…');
    }
    let sl = s.to_lowercase();
    let mut highlights = Vec::new();
    if sl.len() == s.len() {
        for t in terms {
            let mut from = 0;
            while let Some(i) = sl[from..].find(t.as_str()) {
                let b = from + i;
                highlights.push((utf16_len(&s[..b]), utf16_len(&s[..b + t.len()])));
                from = b + t.len();
            }
        }
    }
    highlights.sort();
    (s, highlights)
}

/// Fuzzy subsequence score for quick open: every query char must appear in
/// order. Consecutive and word-start matches score higher.
pub fn fuzzy_score(query: &str, title: &str) -> Option<i64> {
    let q: Vec<char> = query.to_lowercase().chars().filter(|c| !c.is_whitespace()).collect();
    if q.is_empty() {
        return Some(0);
    }
    let t: Vec<char> = title.to_lowercase().chars().collect();
    let mut score = 0i64;
    let mut qi = 0;
    let mut prev: Option<usize> = None;
    for (i, c) in t.iter().enumerate() {
        if qi < q.len() && *c == q[qi] {
            score += 1;
            if prev == Some(i.wrapping_sub(1)) {
                score += 5;
            }
            if i == 0 || !t[i - 1].is_alphanumeric() {
                score += 8;
            }
            prev = Some(i);
            qi += 1;
        }
    }
    (qi == q.len()).then(|| score * 100 - t.len() as i64)
}

impl Engine {
    /// Full-text search in one space (live notes only).
    pub fn search(&self, space: &SpaceId, query: &str) -> Vec<SearchHit> {
        let Some(sp) = self.account.as_ref().and_then(|a| a.spaces.get(space)) else {
            return Vec::new();
        };
        let Some(ix) = sp.index() else { return Vec::new() };
        let items: Vec<(TreeItem, Vec<String>, String)> = ix
            .items()
            .into_iter()
            .filter(|i| i.kind == NodeKind::Note)
            .filter_map(|i| {
                let body = sp.note_doc(&i.note?).map(|n| n.text()).unwrap_or_default();
                let node = crate::doc::index::parse_node_id(&i.id).ok()?;
                Some((i, ix.breadcrumb(node), body))
            })
            .collect();
        search_notes(&items, query, 50)
    }

    /// Notes whose titles fuzzily match, best first (⌘P).
    pub fn quick_open(&self, space: &SpaceId, query: &str) -> Vec<TreeItem> {
        let mut scored: Vec<(i64, TreeItem)> = self
            .tree(space)
            .into_iter()
            .filter(|i| i.kind == NodeKind::Note)
            .filter_map(|i| fuzzy_score(query, &i.title).map(|s| (s, i)))
            .collect();
        if query.trim().is_empty() {
            scored.sort_by_key(|s| std::cmp::Reverse(s.1.updated_at));
        } else {
            scored.sort_by_key(|s| std::cmp::Reverse(s.0));
        }
        scored.into_iter().take(30).map(|(_, i)| i).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ids::LogId;

    fn item(title: &str, n: u8) -> TreeItem {
        TreeItem {
            id: format!("{n}@1"),
            parent: None,
            depth: 0,
            kind: NodeKind::Note,
            title: title.into(),
            name: title.into(),
            note: Some(LogId([n; 16])),
            has_children: false,
            created_at: 0,
            updated_at: 0,
            trashed_at: None,
            changed_at: 0,
            changed_by: None,
            changed_by_name: None,
            changed_by_me: false,
            unread: false,
        }
    }

    #[test]
    fn search_ranks_titles() {
        let items = vec![
            (item("Groceries", 1), vec![], "milk and eggs".to_string()),
            (item("Recipes", 2), vec![], "pancakes need milk, eggs and flour".to_string()),
            (item("Milk notes", 3), vec![], "nothing".to_string()),
        ];
        let hits = search_notes(&items, "milk", 10);
        assert_eq!(hits.len(), 3);
        assert_eq!(hits[0].title, "Milk notes");
        let hits = search_notes(&items, "milk flour", 10);
        assert_eq!(hits.len(), 1);
        assert_eq!(hits[0].title, "Recipes");
        assert!(!hits[0].highlights.is_empty());
    }

    #[test]
    fn fuzzy() {
        assert!(fuzzy_score("aps", "API sketch").is_some());
        assert!(fuzzy_score("xyz", "API sketch").is_none());
        assert!(fuzzy_score("as", "API sketch") > fuzzy_score("as", "Basic"));
    }
}
