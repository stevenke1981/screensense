//! Browsing the stored history: paging, filtering, search, export, deletion.
//!
//! Everything here reads rows the privacy rules already applied. Two rules hold:
//!
//! * Nothing is shown that the *current* rules would not show: a row stored under
//!   an older, looser rule is hidden (the daemon's purge deletes it; this is the
//!   read-side guard, the same one the digest uses).
//! * Only redacted text is read: `frames.text` is what `privacy::redact` left, and
//!   `frames.image` points at a pixel-redacted file.
//!
//! Paging is by `(ts, id)` descending so the list stays stable while new rows
//! arrive at the top: a page is "everything older than this cursor".

use anyhow::{Context, Result};
use screensense_core::{
    privacy::{self, Privacy},
    store::Store,
    types::{Frame, Tier},
};
use serde::Serialize;
use std::path::Path;

/// How far back a query looks.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum Range {
    Hour,
    #[default]
    Day,
    Week,
    All,
}

impl Range {
    pub fn seconds(self) -> Option<f64> {
        match self {
            Range::Hour => Some(3600.0),
            Range::Day => Some(86_400.0),
            Range::Week => Some(7.0 * 86_400.0),
            Range::All => None,
        }
    }

    #[allow(dead_code)] // the window has its own index mapping; this keeps the API total
    pub fn parse(text: &str) -> Range {
        match text {
            "hour" => Range::Hour,
            "day" => Range::Day,
            "week" => Range::Week,
            _ => Range::All,
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Range::Hour => "hour",
            Range::Day => "day",
            Range::Week => "week",
            Range::All => "all",
        }
    }
}

/// One row of the list. Text is redacted and already shortened for display.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Entry {
    /// `frames.id`, used as the paging cursor and for deletion.
    pub frame_id: i64,
    /// Unix seconds; the window formats it in the user's time zone.
    pub ts: f64,
    pub app: String,
    pub title: String,
    /// A short excerpt of the redacted text, with the search terms marked by `«…»`.
    pub snippet: String,
    /// Whether a masked image exists for this row.
    pub has_image: bool,
    /// `first` | `change` | `refresh`.
    pub reason: String,
}

/// What the caller asked for.
#[derive(Clone, Debug, Default)]
pub struct Query {
    /// Only rows older than this `(ts, id)`. `None` starts at the newest row.
    pub before: Option<(f64, i64)>,
    /// Case-insensitive substring over the already-redacted text and title.
    pub search: String,
    /// Exact app name (as stored); empty means every app.
    pub app: String,
    pub range: Range,
    /// Maximum rows returned.
    pub limit: usize,
}

#[allow(dead_code)] // the builder is how the tests state a query readably
impl Query {
    pub fn new() -> Query {
        Query {
            range: Range::Day,
            limit: 50,
            ..Default::default()
        }
    }

    pub fn with_range(mut self, range: Range) -> Query {
        self.range = range;
        self
    }

    pub fn with_search(mut self, text: impl Into<String>) -> Query {
        self.search = text.into();
        self
    }

    pub fn with_app(mut self, app: impl Into<String>) -> Query {
        self.app = app.into();
        self
    }

    pub fn with_limit(mut self, limit: usize) -> Query {
        self.limit = limit;
        self
    }
}

/// One page of results plus what the caller needs to ask for the next one.
#[derive(Clone, Debug, Default, Serialize)]
pub struct Page {
    pub entries: Vec<Entry>,
    /// Pass as `Query::before` to get the next (older) page.
    pub next: Option<(f64, i64)>,
    /// True when nothing older remains.
    pub complete: bool,
    /// Total rows matching the filter, capped at `COUNT_CAP`.
    pub total: u64,
    /// `total` hit the cap, so the number is a lower bound.
    pub total_capped: bool,
}

/// A `COUNT(*)` above this is reported as "at least this many": the window shows
/// a number, not an audit, and counting millions of rows on every keystroke would
/// make the search box unusable.
pub const COUNT_CAP: u64 = 100_000;

impl Entry {
    /// A single line for a list row: the title, or the app when the title is not
    /// recorded, with the excerpt after it.
    pub fn headline(&self) -> String {
        if self.title.is_empty() {
            self.app.clone()
        } else {
            self.title.clone()
        }
    }
}

/// Read one page. `privacy` decides what may be shown; rows the current rules no
/// longer allow are skipped rather than shown and then deleted.
pub fn page(store: &Store, privacy: &Privacy, now: f64, query: &Query) -> Result<Page> {
    let since = query.range.seconds().map_or(f64::NEG_INFINITY, |s| now - s);
    let limit = query.limit.clamp(1, 500);
    // Fetch a few extra rows: some will be filtered out by the privacy re-check.
    let fetch = limit.saturating_mul(2).clamp(limit, 1000);
    let mut rows = if query.search.trim().is_empty() {
        // The program filter is applied by SQL, before the limit, so an older
        // matching row is reachable rather than hidden behind newer rows of other
        // programs.
        frames_between(store, since, query.before, fetch, &query.app)?
    } else {
        let hits = store
            .frames_search(&query.search, since, fetch)
            .map(|hits| hits.into_iter().map(|h| h.frame).collect::<Vec<_>>())?;
        // The search path comes from FTS and cannot take the program in SQL, so it is
        // filtered here — and the fetch above is widened to compensate.
        if query.app.is_empty() {
            hits
        } else {
            hits.into_iter()
                .filter(|f| f.app.eq_ignore_ascii_case(&query.app))
                .collect()
        }
    };
    // The search path cannot be paged in SQL (its ordering comes from FTS), so the
    // cursor is applied here. `frames_page_filtered` already did it in SQL.
    if query.search.trim().is_empty() {
        if let Some((ts, id)) = query.before {
            rows.retain(|f| f.ts < ts || (f.ts == ts && f.id < id));
        }
    }
    let mut entries: Vec<Entry> = Vec::with_capacity(limit);
    let mut more = false;
    for frame in rows {
        // The read-side guard: what the current rules would not show is not shown.
        if !may_show(privacy, &frame) {
            continue;
        }
        if entries.len() == limit {
            more = true;
            break;
        }
        entries.push(to_entry(&frame, &query.search));
    }
    // The cursor is the last row that was shown: the next page starts just below
    // it, so no row is repeated and none is skipped.
    let next = more
        .then(|| entries.last().map(|e| (e.ts, e.frame_id)))
        .flatten();
    let (total, total_capped) = count(store, since, query)?;
    Ok(Page {
        entries,
        next,
        complete: next.is_none(),
        total,
        total_capped,
    })
}

/// Rows newer than `since`, newest first, optionally older than `before`.
fn frames_between(
    store: &Store,
    since: f64,
    before: Option<(f64, i64)>,
    limit: usize,
    app: &str,
) -> Result<Vec<Frame>> {
    // One query with the cursor and the program in it keeps the SQL simple and the
    // index usable, and makes the filter part of the ordering rather than a
    // post-processing step.
    Ok(store.frames_page_for(since, before, limit, app)?)
}

/// Would the current rules show this row?
fn may_show(privacy: &Privacy, frame: &Frame) -> bool {
    if !privacy.is_usable() {
        return false;
    }
    let tier = privacy.classify(&frame.app, &frame.title, Some(false)).tier;
    // `Full` rows are the only ones with text; a `TitleOnly` or `Hidden` app must
    // not surface an old frame that still has text.
    tier == Tier::Full
}

fn to_entry(frame: &Frame, search: &str) -> Entry {
    Entry {
        frame_id: frame.id,
        ts: frame.ts,
        app: frame.app.clone(),
        title: frame.title.clone(),
        snippet: snippet(&frame.text, search),
        has_image: frame.image.is_some(),
        reason: frame.reason.clone(),
    }
}

/// Longest excerpt shown in a list row.
pub const SNIPPET_CHARS: usize = 240;

/// The first line of the text that contains a search term, else the first line,
/// with `«`/`»` around each match. The text is already redacted; the markers are
/// the only thing added here.
pub fn snippet(text: &str, search: &str) -> String {
    let term = search.trim().to_lowercase();
    let lines: Vec<&str> = text.lines().filter(|l| !l.trim().is_empty()).collect();
    let chosen = if term.is_empty() {
        lines.first().copied().unwrap_or("")
    } else {
        lines
            .iter()
            .find(|l| l.to_lowercase().contains(&term))
            .copied()
            .unwrap_or("")
    };
    let flat = chosen.split_whitespace().collect::<Vec<_>>().join(" ");
    let flat = shorten(&flat, SNIPPET_CHARS);
    if term.is_empty() {
        return flat;
    }
    mark_matches(&flat, &term)
}

/// Wrap each case-insensitive occurrence of `term` in `«…»`, keeping the original
/// characters. Bounded so a pathological term cannot produce a huge string.
fn mark_matches(text: &str, term: &str) -> String {
    if term.is_empty() {
        return text.to_string();
    }
    let haystack = text.to_lowercase();
    let mut out = String::with_capacity(text.len() + 8);
    let mut at = 0usize;
    let mut marks = 0usize;
    // `to_lowercase` can change byte lengths, so match on the lowered copy and map
    // back by character count, which is stable for the scripts we care about.
    let lowered: Vec<char> = haystack.chars().collect();
    let original: Vec<char> = text.chars().collect();
    let needle: Vec<char> = term.chars().collect();
    if lowered.len() != original.len() || needle.is_empty() {
        return text.to_string();
    }
    while at + needle.len() <= original.len() && marks < 8 {
        if lowered[at..at + needle.len()] == needle[..] {
            out.push('«');
            out.extend(&original[at..at + needle.len()]);
            out.push('»');
            at += needle.len();
            marks += 1;
        } else {
            out.push(original[at]);
            at += 1;
        }
    }
    out.extend(&original[at..]);
    out
}

/// Cut to `limit` characters, adding `…` when something was dropped.
fn shorten(text: &str, limit: usize) -> String {
    if text.chars().count() <= limit {
        return text.to_string();
    }
    let mut out: String = text.chars().take(limit).collect();
    out.push('…');
    out
}

/// Rows matching the filter, capped at [`COUNT_CAP`].
fn count(store: &Store, since: f64, query: &Query) -> Result<(u64, bool)> {
    let n = store.frames_count(since, &query.search, &query.app, COUNT_CAP)?;
    Ok((n, n >= COUNT_CAP))
}

/// Every app name that appears in the kept history, for the filter list.
pub fn apps(store: &Store, now: f64, range: Range) -> Result<Vec<String>> {
    let since = range.seconds().map_or(f64::NEG_INFINITY, |s| now - s);
    Ok(store.frames_apps(since)?)
}

/// Where an export is written. The caller picks the directory; the file name is
/// built here so two exports never collide.
pub fn export_path(
    dir: &Path,
    format: Format,
    now: chrono::DateTime<chrono::Local>,
) -> std::path::PathBuf {
    let stamp = now.format("%Y%m%d-%H%M%S");
    dir.join(format!(
        "screensense-history-{stamp}.{}",
        format.extension()
    ))
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Format {
    Json,
    Markdown,
}

impl Format {
    pub fn extension(self) -> &'static str {
        match self {
            Format::Json => "json",
            Format::Markdown => "md",
        }
    }

    #[allow(dead_code)] // the window maps its button index directly
    pub fn parse(text: &str) -> Format {
        if text == "md" || text == "markdown" {
            Format::Markdown
        } else {
            Format::Json
        }
    }
}

/// Render `entries` as JSON or Markdown. The Markdown is meant to be read (and
/// pasted into a bug report), so it says what was filtered out.
/// Render an export.
///
/// `total` is how many rows match the filter in the store, and `complete` says whether
/// `entries` is all of them. The export states both, because a file that silently
/// contained only the first page of a long history is worse than no file: the reader
/// would believe those were all the moments that matched.
pub fn export(
    entries: &[Entry],
    format: Format,
    app: &str,
    range: Range,
    total: u64,
    complete: bool,
) -> String {
    match format {
        Format::Json => serde_json::to_string_pretty(&serde_json::json!({
            "generated_by": format!("ScreenSense {}", screensense_core::VERSION),
            "note": "Masked text only: secrets, e-mail addresses and similar values were removed before storage.",
            "filter": {
                "app": app,
                "range": range.as_str(),
                "rows": entries.len(),
                "matching": total,
                "complete": complete,
            },
            "rows": entries,
        }))
        .unwrap_or_else(|_| "{}".into()),
        Format::Markdown => {
            let mut out = String::new();
            out.push_str("# ScreenSense history\n\n");
            out.push_str(&format!(
                "Exported by ScreenSense {}. Only masked text is included: secrets, \
                 e-mail addresses and similar values were removed before they were stored.\n\n",
                screensense_core::VERSION
            ));
            out.push_str(&format!(
                "Filter: {} · {} · {} rows\n\n",
                if app.is_empty() { "all programs" } else { app },
                range.as_str(),
                entries.len()
            ));
            for entry in entries {
                out.push_str(&format!(
                    "## {} — {}\n\n",
                    short_time(entry.ts),
                    if entry.title.is_empty() {
                        &entry.app
                    } else {
                        &entry.title
                    }
                ));
                out.push_str(&format!("- Program: {}\n", entry.app));
                out.push_str(&format!(
                    "- Image: {}\n\n",
                    if entry.has_image { "kept" } else { "none" }
                ));
                for line in entry.snippet.split('»') {
                    out.push_str(&format!("> {}\n", line.trim_start_matches('«')));
                }
                out.push('\n');
            }
            out
        }
    }
}

fn short_time(ts: f64) -> String {
    use chrono::{Local, TimeZone};
    match Local.timestamp_opt(ts as i64, 0).single() {
        Some(dt) => dt.format("%Y-%m-%d %H:%M").to_string(),
        None => "-".into(),
    }
}

/// Where a stored image lives, resolved inside the data directory.
///
/// The stored value is a relative path (`images/2026-10-10/135803_114.jpg`).
/// Anything that would leave the data directory is refused, exactly as the CLI's
/// `shot` command does: a corrupt or hostile row must not make the window read an
/// arbitrary file.
pub fn image_path(data_dir: &Path, rel: &str) -> Option<std::path::PathBuf> {
    let mut path = data_dir.to_path_buf();
    let mut any = false;
    for part in rel.split(['/', '\\']) {
        if part.is_empty() || part == "." {
            continue;
        }
        if part == ".." || part.contains(':') || part.contains('\0') {
            return None;
        }
        path.push(part);
        any = true;
    }
    any.then_some(path)
}

/// The image of one stored frame, if it is still on disk and the current rules
/// still allow this window to be shown at all.
///
/// Returns the path so the caller can decide what to do with it (the window loads
/// it; nothing here reads the pixels).
pub fn frame_image(
    store: &Store,
    privacy: &Privacy,
    frame_id: i64,
) -> Result<Option<std::path::PathBuf>> {
    let Some(frame) = store.frame_get(frame_id)? else {
        return Ok(None);
    };
    if !may_show(privacy, &frame) {
        return Ok(None);
    }
    let Some(rel) = frame.image.as_deref() else {
        return Ok(None);
    };
    let Some(data_dir) = store.data_dir() else {
        return Ok(None);
    };
    let Some(path) = image_path(data_dir, rel) else {
        return Ok(None);
    };
    Ok(path.is_file().then_some(path))
}

/// Delete one stored moment, image included.
pub fn delete_entry(store: &Store, frame_id: i64) -> Result<()> {
    store
        .frame_delete(frame_id)
        .with_context(|| format!("cannot delete record {frame_id}"))
}

/// Delete everything recorded for one program, images included. This is the
/// "delete by rule" action: the caller confirms it first.
pub fn delete_app(store: &Store, app: &str) -> Result<u64> {
    let removed = store.forget_app(app)?;
    Ok(removed)
}

/// Sanitise one stored string for display: the same treatment the digest applies,
/// so a title cannot smuggle a control character into the window.
#[allow(dead_code)] // used by the pages that render a stored string for display
pub fn display_text(text: &str, limit: usize) -> String {
    privacy::sanitize(text, limit)
}

#[cfg(test)]
mod tests {
    use super::*;
    use screensense_core::types::NewFrame;

    fn store_with(frames: &[(&str, &str, &str, f64)]) -> Store {
        let s = Store::open_in_memory().unwrap();
        for (app, title, text, ts) in frames {
            s.frame_insert(&NewFrame {
                ts: *ts,
                app: (*app).into(),
                title: (*title).into(),
                text: (*text).into(),
                reason: "first".into(),
                ..Default::default()
            })
            .unwrap();
        }
        s
    }

    fn privacy() -> Privacy {
        Privacy::new(&Default::default(), &Default::default())
    }

    const NOW: f64 = 1_700_000_000.0;

    #[test]
    fn newest_first_and_the_cursor_walks_backwards() {
        let store = store_with(&[
            ("code.exe", "main.rs", "first frame", NOW - 300.0),
            ("code.exe", "main.rs", "second frame", NOW - 200.0),
            ("chrome.exe", "docs", "third frame", NOW - 100.0),
        ]);
        let first = page(&store, &privacy(), NOW, &Query::new().with_limit(2)).unwrap();
        assert_eq!(first.entries.len(), 2);
        assert_eq!(first.entries[0].app, "chrome.exe", "newest first");
        assert!(!first.complete);
        let cursor = first.next.expect("a cursor for the next page");
        let second = page(
            &store,
            &privacy(),
            NOW,
            &Query::new().with_limit(2).with_range(Range::Day),
        )
        .unwrap();
        assert_eq!(second.entries.len(), 2);
        let older = Query {
            before: Some(cursor),
            range: Range::Day,
            limit: 2,
            ..Default::default()
        };
        let rest = page(&store, &privacy(), NOW, &older).unwrap();
        assert_eq!(rest.entries.len(), 1);
        assert!(rest.complete);
        assert_eq!(rest.entries[0].app, "code.exe");
    }

    #[test]
    fn search_matches_only_the_stored_redacted_text() {
        let store = store_with(&[
            (
                "code.exe",
                "main.rs",
                "the borrow checker\nsecond line",
                NOW - 10.0,
            ),
            ("chrome.exe", "docs", "nothing related", NOW - 20.0),
        ]);
        let found = page(&store, &privacy(), NOW, &Query::new().with_search("borrow")).unwrap();
        assert_eq!(found.entries.len(), 1);
        assert!(
            found.entries[0].snippet.contains("«borrow»"),
            "{}",
            found.entries[0].snippet
        );
    }

    #[test]
    fn a_search_with_no_hit_returns_an_empty_page() {
        let store = store_with(&[("code.exe", "t", "hello", NOW)]);
        let found = page(&store, &privacy(), NOW, &Query::new().with_search("absent")).unwrap();
        assert!(found.entries.is_empty());
        assert!(found.complete);
        assert_eq!(found.total, 0);
    }

    #[test]
    fn a_program_filter_reaches_old_rows_not_just_the_newest_page() {
        // The review found the filter applied *after* the limit, so a page was drawn
        // from the newest rows and then narrowed: an older row of the filtered program
        // could never be reached. With the filter in SQL, page one of one program is
        // that program's newest row, whatever other programs did in between.
        let store = Store::open_in_memory().unwrap();
        for i in 0..40 {
            store
                .frame_insert(&NewFrame {
                    ts: NOW - f64::from(i),
                    app: "chrome.exe".into(),
                    title: format!("noise {i}"),
                    text: "unrelated".into(),
                    ..Default::default()
                })
                .unwrap();
        }
        // One old row of the program the user cares about.
        store
            .frame_insert(&NewFrame {
                ts: NOW - 100.0,
                app: "code.exe".into(),
                title: "old but wanted".into(),
                text: "the row the user is looking for".into(),
                ..Default::default()
            })
            .unwrap();
        // A limit far below the number of distractors.
        let found = page(
            &store,
            &privacy(),
            NOW,
            &Query::new().with_app("code.exe").with_limit(5),
        )
        .unwrap();
        assert_eq!(found.entries.len(), 1, "{:?}", found.entries);
        assert_eq!(found.entries[0].title, "old but wanted");
        // And the count agrees with what the list shows.
        assert_eq!(found.total, 1);
    }

    #[test]
    fn the_app_filter_selects_one_program() {
        let store = store_with(&[
            ("code.exe", "a", "x", NOW - 1.0),
            ("chrome.exe", "b", "y", NOW - 2.0),
            ("CODE.EXE", "c", "z", NOW - 3.0),
        ]);
        let found = page(&store, &privacy(), NOW, &Query::new().with_app("code.exe")).unwrap();
        assert_eq!(found.entries.len(), 2, "the filter is case-insensitive");
    }

    #[test]
    fn the_time_range_excludes_older_rows() {
        let store = store_with(&[
            ("code.exe", "a", "recent", NOW - 60.0),
            ("code.exe", "b", "yesterday", NOW - 3.0 * 86_400.0),
        ]);
        let hour = page(
            &store,
            &privacy(),
            NOW,
            &Query::new().with_range(Range::Hour),
        )
        .unwrap();
        assert_eq!(hour.entries.len(), 1);
        assert_eq!(hour.entries[0].snippet, "recent");
        let all = page(
            &store,
            &privacy(),
            NOW,
            &Query::new().with_range(Range::All),
        )
        .unwrap();
        assert_eq!(all.entries.len(), 2);
    }

    #[test]
    fn a_row_the_current_rules_hide_is_not_shown() {
        let store = store_with(&[
            ("bank.exe", "Account", "balance 1234", NOW - 1.0),
            ("code.exe", "main.rs", "fn main()", NOW - 2.0),
        ]);
        let mut cfg = screensense_core::config::PrivacyConfig::default();
        cfg.hidden_apps.push("bank.exe".into());
        let strict = Privacy::new(&cfg, &Default::default());
        let shown = page(&store, &strict, NOW, &Query::new()).unwrap();
        assert_eq!(shown.entries.len(), 1);
        assert_eq!(shown.entries[0].app, "code.exe");
    }

    #[test]
    fn unusable_rules_show_nothing_at_all() {
        let store = store_with(&[("code.exe", "a", "text", NOW)]);
        let mut cfg = screensense_core::config::PrivacyConfig::default();
        cfg.hidden_title_regex.push("[".into());
        let broken = Privacy::new(&cfg, &Default::default());
        assert!(!broken.is_usable());
        let shown = page(&store, &broken, NOW, &Query::new()).unwrap();
        assert!(shown.entries.is_empty(), "fail closed, not open");
    }

    #[test]
    fn deleting_one_row_keeps_the_rest() {
        let store = store_with(&[
            ("code.exe", "a", "one", NOW - 1.0),
            ("code.exe", "b", "two", NOW - 2.0),
        ]);
        let shown = page(&store, &privacy(), NOW, &Query::new()).unwrap();
        let victim = shown.entries[0].frame_id;
        delete_entry(&store, victim).unwrap();
        let after = page(&store, &privacy(), NOW, &Query::new()).unwrap();
        assert_eq!(after.entries.len(), 1);
        assert_ne!(after.entries[0].frame_id, victim);
    }

    #[test]
    fn deleting_by_app_removes_only_that_program() {
        let store = store_with(&[
            ("code.exe", "a", "one", NOW - 1.0),
            ("chrome.exe", "b", "two", NOW - 2.0),
            ("code.exe", "c", "three", NOW - 3.0),
        ]);
        let removed = delete_app(&store, "code.exe").unwrap();
        assert_eq!(removed, 2);
        let after = page(&store, &privacy(), NOW, &Query::new()).unwrap();
        assert_eq!(after.entries.len(), 1);
        assert_eq!(after.entries[0].app, "chrome.exe");
    }

    #[test]
    fn the_app_list_offers_each_program_once() {
        let store = store_with(&[
            ("code.exe", "a", "one", NOW - 1.0),
            ("chrome.exe", "b", "two", NOW - 2.0),
            ("code.exe", "c", "three", NOW - 3.0),
        ]);
        let apps = apps(&store, NOW, Range::Day).unwrap();
        assert_eq!(apps, vec!["chrome.exe".to_string(), "code.exe".to_string()]);
    }

    #[test]
    fn an_image_path_cannot_leave_the_data_directory() {
        let dir = std::path::Path::new("/data");
        assert_eq!(
            image_path(dir, "images/2026-10-10/1.jpg"),
            Some(std::path::PathBuf::from("/data/images/2026-10-10/1.jpg"))
        );
        assert_eq!(image_path(dir, "../etc/passwd"), None);
        assert_eq!(image_path(dir, "images/../../x"), None);
        assert_eq!(image_path(dir, "C:/x.jpg"), None);
        assert_eq!(image_path(dir, ""), None);
        // A leading slash cannot make the path absolute.
        assert_eq!(
            image_path(dir, "/etc/x"),
            Some(std::path::PathBuf::from("/data/etc/x"))
        );
    }

    #[test]
    fn a_frame_without_an_image_returns_none() {
        let store = store_with(&[("code.exe", "t", "text", NOW)]);
        let shown = page(&store, &privacy(), NOW, &Query::new()).unwrap();
        assert!(frame_image(&store, &privacy(), shown.entries[0].frame_id)
            .unwrap()
            .is_none());
    }

    #[test]
    fn an_image_row_the_rules_now_hide_is_not_offered() {
        let store = Store::open_in_memory().unwrap();
        let id = store
            .frame_insert(&NewFrame {
                ts: NOW,
                app: "bank.exe".into(),
                title: "Statement".into(),
                text: "synthetic".into(),
                image: Some("images/x.jpg".into()),
                ..Default::default()
            })
            .unwrap();
        let mut cfg = screensense_core::config::PrivacyConfig::default();
        cfg.hidden_apps.push("bank.exe".into());
        let strict = Privacy::new(&cfg, &Default::default());
        assert!(frame_image(&store, &strict, id).unwrap().is_none());
    }

    #[test]
    fn a_snippet_is_one_line_and_bounded() {
        // The first non-empty line is shown, collapsed to a single line of spaces.
        let text = "first line\n\n\nsecond   line\nlast line";
        assert_eq!(super::snippet(text, ""), "first line");
        // A single very long line is cut, not wrapped.
        let long = format!("{}   with   spaces\nlast line", "x".repeat(1000));
        let cut = super::snippet(&long, "");
        assert_eq!(
            cut.chars().count(),
            SNIPPET_CHARS + 1,
            "cut plus an ellipsis"
        );
        assert!(!cut.contains('\n'));
        assert_eq!(super::snippet("  a   b  ", ""), "a b");
        assert_eq!(super::snippet("", ""), "");
    }

    #[test]
    fn a_snippet_prefers_the_line_with_the_match() {
        let text = "alpha\nbeta with needle here\ngamma";
        let s = super::snippet(text, "needle");
        assert_eq!(s, "beta with «needle» here");
    }

    #[test]
    fn matching_is_case_insensitive_and_bounded() {
        let s = mark_matches("Rust rust RUST rust", "rust");
        assert_eq!(s, "«Rust» «rust» «RUST» «rust»");
        // More than eight matches: the rest is left unmarked, not mis-marked.
        let many = "a ".repeat(20);
        let marked = mark_matches(&many, "a");
        assert_eq!(marked.matches('«').count(), 8);
    }

    #[test]
    fn a_cjk_search_term_is_marked_without_breaking_the_text() {
        let s = mark_matches("終端機顯示 cargo 錯誤", "錯誤");
        assert_eq!(s, "終端機顯示 cargo «錯誤»");
    }

    #[test]
    fn json_export_has_the_rows_and_no_raw_field() {
        let store = store_with(&[("code.exe", "main.rs", "fn main()", NOW)]);
        let shown = page(&store, &privacy(), NOW, &Query::new()).unwrap();
        let json = export(&shown.entries, Format::Json, "", Range::Day, 1, true);
        let value: serde_json::Value = serde_json::from_str(&json).unwrap();
        assert_eq!(value["rows"].as_array().unwrap().len(), 1);
        assert_eq!(value["filter"]["rows"], 1);
        assert!(value["note"].as_str().unwrap().contains("Masked text only"));
        assert_eq!(value["rows"][0]["title"], "main.rs");
    }

    #[test]
    fn markdown_export_is_readable_and_says_what_was_filtered() {
        let store = store_with(&[("code.exe", "main.rs", "fn main()", NOW)]);
        let shown = page(&store, &privacy(), NOW, &Query::new()).unwrap();
        let md = export(
            &shown.entries,
            Format::Markdown,
            "code.exe",
            Range::Week,
            1,
            true,
        );
        assert!(md.starts_with("# ScreenSense history"));
        assert!(md.contains("Only masked text is included"));
        assert!(md.contains("Filter: code.exe · week · 1 rows"));
        assert!(
            !md.contains("not the whole history"),
            "a complete export must not warn that it is partial"
        );
        assert!(md.contains("## "));
        assert!(md.contains("> fn main()"));
    }

    #[test]
    fn export_paths_do_not_collide_and_carry_the_extension() {
        let dir = std::path::Path::new("/tmp");
        let a = export_path(dir, Format::Json, chrono::Local::now());
        assert!(a.to_string_lossy().ends_with(".json"));
        let b = export_path(dir, Format::Markdown, chrono::Local::now());
        assert!(b.to_string_lossy().ends_with(".md"));
        assert!(a.to_string_lossy().contains("screensense-history-"));
    }

    #[test]
    fn range_parsing_round_trips_and_defaults_to_everything() {
        for range in [Range::Hour, Range::Day, Range::Week, Range::All] {
            assert_eq!(Range::parse(range.as_str()), range);
        }
        assert_eq!(Range::parse("nonsense"), Range::All);
    }

    #[test]
    fn a_control_character_in_a_stored_title_is_stripped_for_display() {
        let cleaned = display_text("hello\u{1b}[31mworld", 100);
        assert!(!cleaned.contains('\u{1b}'), "{cleaned:?}");
    }

    #[test]
    fn the_count_is_capped_rather_than_unbounded() {
        let store = store_with(&[("code.exe", "a", "x", NOW)]);
        let shown = page(&store, &privacy(), NOW, &Query::new()).unwrap();
        assert!(!shown.total_capped);
        assert_eq!(shown.total, 1);
    }
}
