//! UI-independent, bounded input memory. Records describe submissions, not success.
//! No PTY access, shell evaluation, keystroke capture, or terminal-output parsing.
use std::{
    collections::HashMap,
    path::Path,
    sync::atomic::{AtomicU64, Ordering},
    time::{SystemTime, UNIX_EPOCH},
};

pub const MAX_ENTRIES: usize = 5_000;
pub const MAX_TEXT_BYTES: usize = 64 * 1024;
pub const MAX_RETAINED_BYTES: usize = 16 * 1024 * 1024;
pub const MAX_RESULTS: usize = 80;
pub const MAX_QUERY_CHARS: usize = 512;

#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub enum InputKind {
    Posix,
    PowerShell,
    Application,
}

impl InputKind {
    pub fn label(self) -> &'static str {
        match self {
            Self::Posix => "POSIX shell",
            Self::PowerShell => "PowerShell",
            Self::Application => "Literal app text",
        }
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Entry {
    pub id: String,
    pub text: String,
    pub kind: InputKind,
    pub directory: Option<String>,
    pub submitted_ms: u64,
    /// A name distinguishes an explicitly saved memory from a historical occurrence.
    pub name: Option<String>,
    /// None is global. Directory scope uses path-component equality, not a prefix.
    pub scope: Option<String>,
}

impl Entry {
    pub fn submitted(text: String, kind: InputKind, directory: Option<String>) -> Self {
        static NEXT: AtomicU64 = AtomicU64::new(0);
        let time = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default();
        Self {
            id: format!(
                "{:x}-{:x}-{:x}",
                time.as_nanos(),
                std::process::id(),
                NEXT.fetch_add(1, Ordering::Relaxed)
            ),
            text,
            kind,
            directory,
            submitted_ms: time.as_millis().min(u128::from(u64::MAX)) as u64,
            name: None,
            scope: None,
        }
    }

    pub fn validate(&self) -> Result<(), String> {
        if self.id.is_empty()
            || self.id.len() > 100
            || !self.id.bytes().all(|b| b.is_ascii_hexdigit() || b == b'-')
        {
            return Err("Invalid input-memory identifier.".into());
        }
        if self.text.trim().is_empty() || self.text.len() > MAX_TEXT_BYTES {
            return Err("Input memory requires non-empty text no larger than 64 KiB.".into());
        }
        if self
            .name
            .as_ref()
            .is_some_and(|name| name.trim().is_empty() || name.len() > 200)
        {
            return Err("Memory names must contain 1–200 bytes.".into());
        }
        for directory in [&self.directory, &self.scope].into_iter().flatten() {
            if directory.is_empty() || directory.len() > 4096 || directory.contains('\0') {
                return Err("Invalid memory directory.".into());
            }
        }
        if self.name.is_none() && self.scope.is_some() {
            return Err("Only saved memories can have a scope.".into());
        }
        Ok(())
    }

    pub fn retained_bytes(&self) -> usize {
        self.id.len()
            + self.text.len()
            + self.name.as_ref().map_or(0, String::len)
            + self.directory.as_ref().map_or(0, String::len)
            + self.scope.as_ref().map_or(0, String::len)
            + 128
    }
}

#[derive(Clone, Debug)]
pub struct Hit {
    pub entry: Entry,
    /// Every retained occurrence remains addressable even when the result is grouped.
    pub occurrence_ids: Vec<String>,
    pub latest_ms: u64,
    pub local: bool,
    score: i64,
}

#[derive(Clone, Default)]
pub struct Library {
    entries: Vec<Entry>,
    bytes: usize,
}

impl Library {
    /// Make room for a recent submission without deleting named memories.
    /// Plan the entire eviction before changing the library so an oversized
    /// addition cannot evict useful entries and then fail anyway.
    pub(super) fn insert_recent(&mut self, entry: Entry) -> Result<Vec<String>, String> {
        entry.validate()?;
        if self.insert(entry.clone()).is_ok() {
            return Ok(Vec::new());
        }
        let mut candidates: Vec<_> = self
            .entries
            .iter()
            .filter(|old| old.name.is_none() && old.id != entry.id)
            .collect();
        candidates.sort_by_key(|old| old.submitted_ms);
        let mut bytes = self.bytes + entry.retained_bytes();
        let mut count = self.entries.len() + 1;
        let mut evict = Vec::new();
        for old in candidates {
            bytes -= old.retained_bytes();
            count -= 1;
            evict.push(old.id.clone());
            if count <= MAX_ENTRIES && bytes <= MAX_RETAINED_BYTES {
                for id in &evict {
                    self.remove(id);
                }
                self.insert(entry)?;
                return Ok(evict);
            }
        }
        Err("Saved memories leave too little room for this submission. Forget entries to retain more.".into())
    }

    pub fn entries(&self) -> &[Entry] {
        &self.entries
    }

    pub fn insert(&mut self, entry: Entry) -> Result<(), String> {
        entry.validate()?;
        let existing = self.entries.iter().position(|old| old.id == entry.id);
        let old_bytes = existing.map_or(0, |i| self.entries[i].retained_bytes());
        let bytes = self
            .bytes
            .saturating_sub(old_bytes)
            .saturating_add(entry.retained_bytes());
        if (existing.is_none() && self.entries.len() >= MAX_ENTRIES) || bytes > MAX_RETAINED_BYTES {
            return Err("Input memory reached its 5,000-entry / 16 MiB limit. Forget entries to retain more; terminal execution is unaffected.".into());
        }
        if let Some(index) = existing {
            self.entries[index] = entry;
        } else {
            self.entries.push(entry);
        }
        self.bytes = bytes;
        Ok(())
    }

    pub fn remove(&mut self, id: &str) {
        self.entries.retain(|entry| entry.id != id);
        self.bytes = self.entries.iter().map(Entry::retained_bytes).sum();
    }

    pub fn search(
        &self,
        query: &str,
        directory: Option<&str>,
        now_ms: u64,
    ) -> Result<Vec<Hit>, String> {
        if query.chars().count() > MAX_QUERY_CHARS {
            return Err("Search is limited to 512 characters. Shorten the query; the original draft is unchanged.".into());
        }
        let words: Vec<_> = query.split_whitespace().map(str::to_lowercase).collect();
        let mut hits: Vec<Hit> = Vec::new();
        let mut groups = HashMap::new();
        for entry in &self.entries {
            if entry
                .scope
                .as_deref()
                .is_some_and(|scope| !same_directory(Some(scope), directory))
            {
                continue;
            }
            // Names are searched too, but shell dialect and cwd are filters/labels,
            // not extra fuzzy text that could produce surprising command matches.
            let quality = if words.is_empty() {
                0
            } else {
                let body = entry.text.to_lowercase();
                let name = entry.name.as_deref().unwrap_or_default().to_lowercase();
                let Some(quality) = words.iter().try_fold(0_i64, |sum, word| {
                    fuzzy_score(&body, word)
                        .max(fuzzy_score(&name, word))
                        .map(|score| sum + score)
                }) else {
                    continue;
                };
                quality
            };
            let local = same_directory(entry.directory.as_deref(), directory);
            let key = (entry.kind, entry.text.as_str());
            if entry.name.is_none() {
                if let Some(&index) = groups.get(&key) {
                    let hit: &mut Hit = &mut hits[index];
                    hit.occurrence_ids.push(entry.id.clone());
                    hit.local |= local;
                    if entry.submitted_ms > hit.latest_ms {
                        hit.latest_ms = entry.submitted_ms;
                        hit.entry = entry.clone();
                    }
                    continue;
                }
                groups.insert(key, hits.len());
            }
            hits.push(Hit {
                entry: entry.clone(),
                occurrence_ids: if entry.name.is_none() {
                    vec![entry.id.clone()]
                } else {
                    vec![]
                },
                latest_ms: entry.submitted_ms,
                local,
                score: quality,
            });
        }
        for hit in &mut hits {
            let age_hours = now_ms.saturating_sub(hit.latest_ms) / 3_600_000;
            let recency = 48_i64.saturating_sub(age_hours.min(48) as i64);
            let frequency = (hit.occurrence_ids.len().max(1).ilog2() as i64).min(10) * 6;
            hit.score += recency
                + frequency
                + if hit.local { 45 } else { 0 }
                + if hit.entry.name.is_some() { 70 } else { 0 };
        }
        hits.sort_by(|a, b| {
            if words.is_empty() {
                return a
                    .entry
                    .name
                    .is_some()
                    .cmp(&b.entry.name.is_some())
                    .then_with(|| b.latest_ms.cmp(&a.latest_ms));
            }
            b.score
                .cmp(&a.score)
                .then_with(|| b.latest_ms.cmp(&a.latest_ms))
                .then_with(|| a.entry.id.cmp(&b.entry.id))
        });
        hits.truncate(MAX_RESULTS);
        Ok(hits)
    }
}

fn same_directory(left: Option<&str>, right: Option<&str>) -> bool {
    matches!((left, right), (Some(left), Some(right)) if Path::new(left) == Path::new(right))
}

/// Unicode subsequence matching with contiguous and word-boundary bonuses.
/// Greedy O(text + query); bounded input makes a search predictable even for scripts.
fn fuzzy_score(text: &str, query: &str) -> Option<i64> {
    let mut wanted = query.chars().peekable();
    let mut score = 0;
    let mut consecutive = 0;
    let mut previous = ' ';
    for ch in text.chars() {
        if wanted.peek() == Some(&ch) {
            wanted.next();
            consecutive += 1;
            score += 12 + consecutive.min(8) * 3;
            if !previous.is_alphanumeric() {
                score += 12;
            }
            if wanted.peek().is_none() {
                return Some(score + if text.starts_with(query) { 60 } else { 0 });
            }
        } else {
            consecutive = 0;
        }
        previous = ch;
    }
    wanted.peek().is_none().then_some(score)
}

/// Display only: exact multiline/Unicode text is retained for insertion and copying.
pub fn summary(text: &str, limit: usize) -> String {
    let mut chars = text.chars();
    let mut result: String = chars
        .by_ref()
        .take(limit)
        .map(|c| {
            if c == '\n' || c == '\r' {
                '↵'
            } else if c.is_control() {
                ' '
            } else {
                c
            }
        })
        .collect();
    if chars.next().is_some() {
        result.push('…');
    }
    result
}

pub fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis()
        .min(u128::from(u64::MAX)) as u64
}

#[cfg(test)]
#[path = "../../tests/unit/reverse_search/model.rs"]
mod tests;
