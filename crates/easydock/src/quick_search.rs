//! Local search ranking for EasyDock's Start & Search menu: installed apps, Windows settings,
//! browser bookmarks, calculator expressions, and web search, with learned per-query boosts.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant, SystemTime};

#[cfg(test)]
use gpui_kit::{Pixels, Point, px};
use serde::{Deserialize, Serialize};

use crate::settings::WebSearch;
use crate::t;

const FILE_NAME_MATCH: i32 = 60;
const RUN_COMMAND: i32 = 990;
const MAX_APPS: usize = 4;
pub(crate) const DEFAULT_FILE_RESULT_LIMIT: usize = 7;
const MAX_BOOKMARKS: usize = 3;
#[cfg(test)]
const DRAG_THRESHOLD_PX: f32 = 8.0;
const APPS_STALE: Duration = Duration::from_secs(300);
// ---------------------------------------------------------------------------------------------
// Sources

static APPS: Mutex<Option<(Instant, Arc<Vec<rf_win::apps::App>>)>> = Mutex::new(None);
/// One enumeration at a time (each keystroke's search would start its own).
static LISTING: Mutex<()> = Mutex::new(());

/// Reads "All apps" from the shell. In the dock process this runs on the one shell thread that pumps messages: a worker thread that
/// asks the shell becomes an apartment that never pumps, and several of those asking at once hang the shell (see `rf_win::sta::call`).
/// The main app has always asked from its own worker threads and keeps doing so.
fn read_apps() -> anyhow::Result<Vec<rf_win::apps::App>> {
    if crate::background::DOCK_PROCESS.load(std::sync::atomic::Ordering::Relaxed) {
        let limit = Duration::from_secs(20);
        return rf_win::sta::call(limit, rf_win::apps::list).unwrap_or_else(|| anyhow::bail!("the shell did not list the apps in {limit:?}"));
    }
    rf_win::apps::list()
}

/// "All apps" if it has been read already (stale or not); never waits for the shell.
pub(crate) fn apps_if_read() -> Option<Arc<Vec<rf_win::apps::App>>> {
    APPS.lock().ok()?.as_ref().map(|(_, l)| l.clone())
}

/// "All apps": cached; a stale list is served while a fresh one is read. Blocks while the very first list is read (a second to
/// start with): not on the UI thread.
pub(crate) fn apps() -> Arc<Vec<rf_win::apps::App>> {
    let cached = APPS.lock().unwrap().clone();
    match cached {
        Some((at, list)) => {
            if at.elapsed() > APPS_STALE {
                *APPS.lock().unwrap() = Some((Instant::now(), list.clone()));
                std::thread::spawn(|| {
                    if let Ok(l) = read_apps() {
                        *APPS.lock().unwrap() = Some((Instant::now(), Arc::new(l)));
                    }
                });
            }
            list
        }
        None => {
            let _one = LISTING.lock().unwrap();
            if let Some((_, list)) = APPS.lock().unwrap().clone() {
                return list;
            }
            match read_apps() {
                Ok(l) if !l.is_empty() => {
                    let list = Arc::new(l);
                    *APPS.lock().unwrap() = Some((Instant::now(), list.clone()));
                    list
                }
                // not cached: the shell may not be ready yet, the next search asks again
                _ => Arc::new(Vec::new()),
            }
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct Bookmark {
    pub name: String,
    pub url: String,
}

/// Chrome's and Edge's bookmark files (every profile), with their change times: re-read only
/// when one changes.
static BOOKMARKS: Mutex<Option<(Vec<(PathBuf, Option<SystemTime>)>, Arc<Vec<Bookmark>>)>> = Mutex::new(None);

/// The browsers' profile list changes rarely: read at most every 30 s (not per keystroke).
fn bookmark_files() -> Vec<PathBuf> {
    static FILES: Mutex<Option<(Instant, Vec<PathBuf>)>> = Mutex::new(None);
    if let Some((at, f)) = FILES.lock().unwrap().as_ref() {
        if at.elapsed() < Duration::from_secs(30) {
            return f.clone();
        }
    }
    let f = find_bookmark_files();
    *FILES.lock().unwrap() = Some((Instant::now(), f.clone()));
    f
}

fn find_bookmark_files() -> Vec<PathBuf> {
    let Some(local) = dirs::data_local_dir() else { return Vec::new() };
    let mut out = Vec::new();
    for browser in ["Google\\Chrome", "Microsoft\\Edge"] {
        let root = local.join(browser).join("User Data");
        // the profiles the browser knows (Local State → profile.info_cache), else Default
        let profiles: Vec<String> = std::fs::read(root.join("Local State"))
            .ok()
            .and_then(|b| serde_json::from_slice::<serde_json::Value>(&b).ok())
            .and_then(|v| v.pointer("/profile/info_cache").and_then(|c| c.as_object()).map(|o| o.keys().cloned().collect()))
            .unwrap_or_else(|| vec!["Default".to_string()]);
        for p in profiles {
            let f = root.join(p).join("Bookmarks");
            if f.is_file() {
                out.push(f);
            }
        }
    }
    out
}

fn collect_urls(node: &serde_json::Value, out: &mut Vec<Bookmark>) {
    match node.get("type").and_then(|t| t.as_str()) {
        Some("url") => {
            let url = node.get("url").and_then(|u| u.as_str()).unwrap_or("");
            if url.starts_with("https://") || url.starts_with("http://") {
                let name = node.get("name").and_then(|n| n.as_str()).unwrap_or("").trim();
                out.push(Bookmark { name: if name.is_empty() { url.to_string() } else { name.to_string() }, url: url.to_string() });
            }
        }
        _ => {
            if let Some(children) = node.get("children").and_then(|c| c.as_array()) {
                for c in children {
                    collect_urls(c, out);
                }
            }
        }
    }
}

/// The bookmarks of one browser profile (`Bookmarks`, the browser's JSON).
pub fn parse_bookmarks(json: &[u8]) -> Vec<Bookmark> {
    let mut out = Vec::new();
    if let Ok(v) = serde_json::from_slice::<serde_json::Value>(json) {
        if let Some(roots) = v.get("roots").and_then(|r| r.as_object()) {
            for root in roots.values().filter(|r| r.is_object()) {
                collect_urls(root, &mut out);
            }
        }
    }
    out
}

fn bookmarks() -> Arc<Vec<Bookmark>> {
    let files: Vec<(PathBuf, Option<SystemTime>)> =
        bookmark_files().into_iter().map(|f| { let m = std::fs::metadata(&f).ok().and_then(|m| m.modified().ok()); (f, m) }).collect();
    if let Some((stamp, list)) = BOOKMARKS.lock().unwrap().as_ref() {
        if *stamp == files {
            return list.clone();
        }
    }
    let mut all = Vec::new();
    for (f, _) in &files {
        if let Ok(b) = std::fs::read(f) {
            all.extend(parse_bookmarks(&b));
        }
    }
    // the same page saved in two browsers or profiles shows once
    let mut seen = std::collections::HashSet::new();
    all.retain(|b| seen.insert(b.url.clone()));
    let list = Arc::new(all);
    *BOOKMARKS.lock().unwrap() = Some((files, list.clone()));
    list
}

// ---------------------------------------------------------------------------------------------
// What was opened, and how often (`quicksearch.json` next to settings.toml)

#[derive(Debug, Clone, Serialize, Deserialize)]
struct Use {
    count: u32,
    /// Seconds since 1970.
    last: u64,
    title: String,
    detail: String,
    target: Target,
}

#[derive(Default)]
struct Usage {
    map: HashMap<String, Use>,
    /// What was chosen for what was typed.
    picks: Picks,
    loaded: bool,
    /// The dates of the two files when they were read: a file that another rustyfiles process has written since is read again.
    stamps: [Option<SystemTime>; 2],
}

static USAGE: std::sync::LazyLock<Mutex<Usage>> = std::sync::LazyLock::new(|| Mutex::new(Usage::default()));

fn usage_path() -> Option<PathBuf> {
    crate::settings::app_dir().map(|d| d.join("quicksearch.json"))
}

fn now_secs() -> u64 {
    SystemTime::now().duration_since(SystemTime::UNIX_EPOCH).map_or(0, |d| d.as_secs())
}

/// Reads the use counts from the file again at the next search. The dock calls it when its panel opens: the main app writes the same
/// file, and a process that loaded it once would otherwise rank by what it saw at its own start.
pub(crate) fn reload_usage() {
    USAGE.lock().unwrap().loaded = false;
}

fn file_stamp(path: Option<PathBuf>) -> Option<SystemTime> {
    path.and_then(|p| std::fs::metadata(p).ok()).and_then(|m| m.modified().ok())
}

/// The use counts and the picks, read from their files when they were not read yet or when a file's date is not the one they were
/// read at: the dock and the main app are two processes that both write them (a choice made in the dock's Start must count in the
/// main app's file search at the next keystroke, not at the next start). Two looks at a file's date for every search.
fn with_store<R>(f: impl FnOnce(&mut Usage) -> R) -> R {
    let mut u = USAGE.lock().unwrap();
    let stamps = [file_stamp(usage_path()), file_stamp(picks_path())];
    if !u.loaded || u.stamps != stamps {
        u.loaded = true;
        u.stamps = stamps;
        u.map.clear();
        if let Some(text) = usage_path().and_then(|p| std::fs::read(p).ok()) {
            // entry by entry: one this version can't read does not cost the others
            let raw: HashMap<String, serde_json::Value> = serde_json::from_slice(&text).unwrap_or_default();
            u.map = raw.into_iter().filter_map(|(k, v)| serde_json::from_value(v).ok().map(|u| (k, u))).collect();
        }
        u.picks = picks_path().and_then(|p| std::fs::read(p).ok()).map(|text| parse_picks(&text)).unwrap_or_default();
    }
    f(&mut u)
}

fn with_usage<R>(f: impl FnOnce(&mut HashMap<String, Use>) -> R) -> R {
    with_store(|u| f(&mut u.map))
}

/// How much use lifts an item: grows with the count, fades over weeks without use.
fn boost(u: &Use) -> i32 {
    let days = now_secs().saturating_sub(u.last) as f64 / 86_400.0;
    let recency = 1.0 / (1.0 + days / 14.0);
    ((u.count as f64).ln_1p() * 60.0 * recency).min(240.0) as i32
}

/// The item was opened after `query` was typed: its use is counted ([`remember`]) and the choice is kept for those letters
/// ([`remember_pick`]).
pub(crate) fn remember_for(query: &str, item: &Item) {
    remember(item);
    remember_pick(query, &item.target);
}

pub(crate) fn remember(item: &Item) {
    // a typed web search or calculation is not something to offer again (and stays off the disk)
    if matches!(item.target, Target::Web { .. } | Target::Calc { .. }) {
        return;
    }
    let key = item.target.key();
    let snapshot = with_usage(|m| {
        let e = m.entry(key).or_insert_with(|| Use { count: 0, last: 0, title: item.title.clone(), detail: item.detail.clone(), target: item.target.clone() });
        e.count += 1;
        e.last = now_secs();
        e.title = item.title.clone();
        e.detail = item.detail.clone();
        // a long tail of one-off items is not worth keeping
        if m.len() > 600 {
            let mut v: Vec<(String, i32, u64)> = m.iter().map(|(k, u)| (k.clone(), boost(u), u.last)).collect();
            v.sort_by_key(|(_, b, last)| (*b, *last));
            for (k, _, _) in v.into_iter().take(m.len() - 500) {
                m.remove(&k);
            }
        }
        serde_json::to_vec(m).ok()
    });
    if let (Some(bytes), Some(path)) = (snapshot, usage_path()) {
        std::thread::spawn(move || {
            static WRITE: Mutex<()> = Mutex::new(());
            let _g = WRITE.lock().unwrap();
            let tmp = path.with_extension(format!("json.{}.tmp", std::process::id()));
            if std::fs::write(&tmp, bytes).is_ok() {
                let _ = std::fs::rename(&tmp, &path);
            }
        });
    }
}

// ---------------------------------------------------------------------------------------------
// What was chosen for what was typed (`quicksearch-picks.json` next to settings.toml)
//
// The use counts above say what is opened often. They do not say what the user MEANS by two letters: "ph" matches Phone Link by its
// first letters and Photoshop by a word, and the one the user opens after typing "ph" is the answer. So every choice made with a
// query in the box is kept under that query (folded, as the matching folds it), and at the next search:
// * an item chosen for these letters is lifted in its own section (`pick_points`, up to 800: above a better match by name), and
// * the item the picks speak for most becomes the first row, whatever its kind, under "En iyi eşleşme" (`merge_with`): Enter opens
//   what was opened the last times.
// A choice counts in full for the very letters it was made with, less for a shorter or a longer query that begins the same way
// (typed "pho" then, "ph" now), and fades over months without use. A web search is never kept (as its use is not): what was typed
// to be looked up on the web stays off the disk.

/// One choice: how often, and when last (seconds since 1970).
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub(crate) struct Pick {
    count: u32,
    last: u64,
}

/// Folded query -> the key of what was opened (`Target::key`) -> the choice.
pub(crate) type Picks = HashMap<String, HashMap<String, Pick>>;

/// How many typed queries are kept, and how many choices under each.
const MAX_PICK_QUERIES: usize = 400;
const MAX_PICKS_PER_QUERY: usize = 6;
/// A query is kept up to this many characters (a longer one is a sentence, not a habit).
const MAX_PICK_QUERY_CHARS: usize = 48;
/// What a choice is worth for a query that is not the one it was made with: the user typed more then (and less now), or less then.
const PICK_TYPED_MORE: f64 = 0.6;
const PICK_TYPED_LESS: f64 = 0.4;
/// A choice loses half its weight in this many days without being made again.
const PICK_HALF_DAYS: f64 = 60.0;
/// The weight from which an item is the best match: one choice for these very letters within about two months, or more than one
/// for letters that begin the same way.
const BEST_MIN: f64 = 0.5;

fn picks_path() -> Option<PathBuf> {
    crate::settings::app_dir().map(|d| d.join("quicksearch-picks.json"))
}

/// The picks file (a query whose entry this version cannot read does not cost the others).
pub(crate) fn parse_picks(json: &[u8]) -> Picks {
    let raw: HashMap<String, serde_json::Value> = serde_json::from_slice(json).unwrap_or_default();
    raw.into_iter().filter_map(|(q, v)| serde_json::from_value::<HashMap<String, Pick>>(v).ok().map(|m| (q, m))).filter(|(_, m)| !m.is_empty()).collect()
}

/// The query as the picks know it: folded like the matching folds it, without the spaces around it, not longer than a habit is.
pub(crate) fn pick_query(query: &str) -> String {
    fold(query.trim()).chars().take(MAX_PICK_QUERY_CHARS).collect()
}

/// Notes that `key` was opened after `query` was typed, at `now`. False when there is nothing to note (no query). Keeps the list
/// small: the weakest choice of a query goes when it has more than [`MAX_PICKS_PER_QUERY`], and the queries not chosen from for the
/// longest go when there are more than [`MAX_PICK_QUERIES`].
pub(crate) fn note_pick(picks: &mut Picks, query: &str, key: &str, now: u64) -> bool {
    let q = pick_query(query);
    if q.is_empty() {
        return false;
    }
    let chosen = picks.entry(q).or_default();
    let p = chosen.entry(key.to_string()).or_insert(Pick { count: 0, last: 0 });
    p.count = p.count.saturating_add(1);
    p.last = now;
    while chosen.len() > MAX_PICKS_PER_QUERY {
        let Some(weakest) = chosen.iter().filter(|(k, _)| k.as_str() != key).min_by_key(|(_, p)| (p.count, p.last)).map(|(k, _)| k.clone()) else { break };
        chosen.remove(&weakest);
    }
    if picks.len() > MAX_PICK_QUERIES {
        let mut by_age: Vec<(u64, String)> = picks.iter().map(|(q, m)| (m.values().map(|p| p.last).max().unwrap_or(0), q.clone())).collect();
        by_age.sort();
        for (_, q) in by_age.into_iter().take(picks.len() - MAX_PICK_QUERIES * 9 / 10) {
            picks.remove(&q);
        }
    }
    true
}

/// What the picks say for the folded query `q` at `now`: the key of each item that was chosen for these letters, or for letters that
/// begin the same way, and how much speaks for it. One pass over the picks for a search, not one for every candidate.
pub(crate) fn pick_weights(picks: &Picks, q: &str, now: u64) -> HashMap<String, f64> {
    let mut out: HashMap<String, f64> = HashMap::new();
    if q.is_empty() {
        return out;
    }
    for (typed, chosen) in picks {
        let closeness = if typed == q {
            1.0
        } else if typed.starts_with(q) {
            PICK_TYPED_MORE
        } else if q.starts_with(typed.as_str()) {
            PICK_TYPED_LESS
        } else {
            continue;
        };
        for (key, p) in chosen {
            let days = now.saturating_sub(p.last) as f64 / 86_400.0;
            *out.entry(key.clone()).or_default() += closeness * p.count as f64 * 0.5f64.powf(days / PICK_HALF_DAYS);
        }
    }
    out
}

/// What a weight lifts an item by in its own section: 277 for one fresh choice (more than the step from a match at a word's start to
/// a match at the name's start, so one choice is enough to put the chosen one first), up to 800.
pub(crate) fn pick_points(weight: f64) -> i32 {
    (weight.max(0.0).ln_1p() * 400.0).min(800.0) as i32
}

/// The key of the item that would be the best match for these weights, if any is: the heaviest from [`BEST_MIN`] on.
fn best_key(weights: &HashMap<String, f64>) -> Option<&String> {
    weights.iter().filter(|(_, w)| **w >= BEST_MIN).max_by(|a, b| a.1.partial_cmp(b.1).unwrap_or(std::cmp::Ordering::Equal).then_with(|| b.0.cmp(a.0))).map(|(k, _)| k)
}

/// What the picks say for a query as typed (read from the store).
fn weights_for(query: &str) -> HashMap<String, f64> {
    let q = pick_query(query);
    with_store(|u| pick_weights(&u.picks, &q, now_secs()))
}

/// Whether the item the picks speak for most, for this query, is a file or a folder: the dock's search gets its files a moment after
/// the rest, and Enter in that moment must wait for them (the first row is about to change).
pub(crate) fn best_is_a_file(query: &str) -> bool {
    best_key(&weights_for(query)).is_some_and(|k| k.starts_with("path:"))
}

/// Keeps the choice of `target` for the typed `query` (not a web search, not without a query). The use count is another matter
/// ([`remember`]).
pub(crate) fn remember_pick(query: &str, target: &Target) {
    if matches!(target, Target::Web { .. } | Target::Calc { .. }) {
        return;
    }
    let key = target.key();
    let snapshot = with_store(|u| note_pick(&mut u.picks, query, &key, now_secs()).then(|| serde_json::to_vec(&u.picks).ok()).flatten());
    if let (Some(bytes), Some(path)) = (snapshot, picks_path()) {
        std::thread::spawn(move || {
            static WRITE: Mutex<()> = Mutex::new(());
            let _g = WRITE.lock().unwrap();
            let tmp = path.with_extension(format!("json.{}.tmp", std::process::id()));
            if std::fs::write(&tmp, bytes).is_ok() {
                let _ = std::fs::rename(&tmp, &path);
            }
        });
    }
}

#[cfg(test)]
fn forget_in(map: &mut HashMap<String, Use>, picks: &mut Picks, key: Option<&str>) {
    match key {
        Some(k) => {
            map.remove(k);
            for choices in picks.values_mut() {
                choices.remove(k);
            }
            picks.retain(|_, choices| !choices.is_empty());
        }
        None => {
            map.clear();
            picks.clear();
        }
    }
}

// ---------------------------------------------------------------------------------------------
// Matching and ranking (pure)

/// Lower case without Turkish / accented letters' marks: "Şarkı" and "sarki" match.
pub fn fold(s: &str) -> String {
    s.chars()
        .flat_map(char::to_lowercase)
        .filter(|c| *c != '\u{307}')
        .map(|c| match c {
            'ş' => 's',
            'ğ' => 'g',
            'ü' | 'û' => 'u',
            'ö' => 'o',
            'ç' => 'c',
            'ı' | 'î' => 'i',
            'â' | 'á' | 'à' | 'ä' => 'a',
            'é' | 'è' | 'ê' | 'ë' => 'e',
            c => c,
        })
        .collect()
}

/// How well `name` matches the folded query `q`: whole name, start, start of a word, anywhere.
/// `None`: no match.
pub fn score(name: &str, q: &str) -> Option<i32> {
    score_with(name, q, false)
}

/// `score`, and for app names also the initials of their words ("vsc" → Visual Studio Code;
/// for page titles and file names that matched too much by chance).
pub(crate) fn score_with(name: &str, q: &str, initials: bool) -> Option<i32> {
    score_folded(&fold(name), q, initials)
}

/// [`score_with`] for a name that is folded already (a list of many names folds them once and compares at every keystroke).
pub(crate) fn score_folded(n: &str, q: &str, initials: bool) -> Option<i32> {
    if q.is_empty() {
        return Some(0);
    }
    let short = (40 - n.chars().count() as i32).max(0);
    if n == q {
        return Some(1000);
    }
    if n.starts_with(q) {
        return Some(800 + short);
    }
    let is_start = |i: usize| i == 0 || !n[..i].chars().last().is_some_and(char::is_alphanumeric);
    if let Some(i) = n.match_indices(q).map(|(i, _)| i).find(|&i| is_start(i)) {
        let _ = i;
        return Some(600 + short);
    }
    if let Some(i) = n.find(q) {
        return Some(400 - (i as i32).min(100) + short / 2);
    }
    if !initials {
        return None;
    }
    // initials: each query letter starts a word, in order
    let starts: Vec<char> = n.char_indices().filter(|(i, _)| is_start(*i)).map(|(_, c)| c).collect();
    let mut it = starts.iter();
    if q.chars().all(|qc| it.any(|&c| c == qc)) && q.chars().count() >= 2 {
        return Some(300 + short / 2);
    }
    None
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "lowercase")]
pub enum Target {
    App { id: String, name: String },
    Path { path: PathBuf, dir: bool },
    Url { url: String },
    Web { query: String },
    /// A page of Windows' Settings, a setting on one, or a Control Panel task or tool (`settings_rows.rs`): how it is opened, as
    /// `rf_win::settingscat::Launch` writes it, and its name.
    Setting { launch: String, name: String },
    /// The answer to a typed calculation (`calc.rs`): copied, never opened or remembered.
    Calc { result: String },
}

impl Target {
    pub(crate) fn key(&self) -> String {
        match self {
            Target::App { id, .. } => format!("app:{id}"),
            Target::Path { path, .. } => format!("path:{}", path.to_string_lossy().to_lowercase()),
            Target::Url { url } => format!("url:{url}"),
            Target::Web { query } => format!("web:{query}"),
            Target::Setting { launch, name } => format!("setting:{launch}:{}", name.to_lowercase()),
            Target::Calc { result } => format!("calc:{result}"),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Section {
    Recent,
    /// The answer to a typed calculation: above everything else, without a header.
    Calc,
    /// The one item the picks speak for most for this query (`merge_with`): first, whatever its kind.
    Best,
    Apps,
    /// Windows' settings and tools: before the files, as Windows' own search has them (seven files named like the query would push
    /// the page the user wants out of sight).
    Settings,
    Files,
    Bookmarks,
    Web,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Item {
    pub target: Target,
    pub title: String,
    pub detail: String,
    pub section: Section,
    pub score: i32,
}

pub(crate) fn web_url(engine: WebSearch, q: &str) -> String {
    let enc: String = q
        .bytes()
        .map(|b| match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => (b as char).to_string(),
            b' ' => "+".to_string(),
            _ => format!("%{b:02X}"),
        })
        .collect();
    match engine {
        WebSearch::Google => format!("https://www.google.com/search?q={enc}"),
        WebSearch::Bing => format!("https://www.bing.com/search?q={enc}"),
        WebSearch::DuckDuckGo => format!("https://duckduckgo.com/?q={enc}"),
        WebSearch::Yandex => format!("https://yandex.com/search/?text={enc}"),
    }
}

pub(crate) fn engine_name(engine: WebSearch) -> &'static str {
    match engine {
        WebSearch::Google => "Google",
        WebSearch::Bing => "Bing",
        WebSearch::DuckDuckGo => "DuckDuckGo",
        WebSearch::Yandex => "Yandex",
    }
}

pub(crate) fn file_name(p: &Path) -> String {
    p.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_else(|| p.to_string_lossy().into_owned())
}

/// Whether the app `id` is among the installed apps. An empty list (not read yet, or the read failed) keeps everything: nothing is
/// taken away on a guess.
#[cfg(test)]
fn still_installed(id: &str, installed: &[rf_win::apps::App]) -> bool {
    installed.is_empty() || installed.iter().any(|a| a.id.eq_ignore_ascii_case(id))
}

fn lifts(query: &str) -> (HashMap<String, Use>, impl Fn(&Target) -> i32) {
    let q = pick_query(query);
    let (used, weights) = with_store(|u| (u.map.clone(), pick_weights(&u.picks, &q, now_secs())));
    let counts = used.clone();
    (used, move |t: &Target| {
        let key = t.key();
        counts.get(&key).map_or(0, boost) + weights.get(&key).map_or(0, |w| pick_points(*w))
    })
}

/// The sources that need no file index and answer at once: installed apps, bookmarks (when asked for) and the web search, in that
/// order. The dock's search shows these on every keystroke and the files when they arrive. `query` must not be blank.
pub(crate) fn search_local(query: &str, engine: WebSearch, with_bookmarks: bool) -> Vec<Item> {
    let q = fold(query.trim());
    let (_, lift) = lifts(query);
    let mut items = Vec::new();
    // apps: by their display name, and by the file name of their program (`cmd` finds "Komut İstemi"; see `run_names.rs`). A match on
    // the program's name ranks a little below the same kind of match on the display name.
    let listed = apps();
    let mut a: Vec<Item> = listed
        .iter()
        .filter_map(|app| {
            let t = Target::App { id: app.id.clone(), name: app.name.clone() };
            let by_name = score_with(&app.name, &q, true);
            let by_file = crate::run_names::app_file_stem(&app.id).and_then(|stem| score(&stem, &q)).map(|s| s - FILE_NAME_MATCH);
            let s = by_name.max(by_file)?;
            Some(Item { score: s + lift(&t), title: app.name.clone(), detail: String::new(), section: Section::Apps, target: t })
        })
        .collect();
    // a run command, as Windows' search and the Run box have it: the query IS the name of a program (`dxdiag`, `regedit`,
    // `services.msc`). Not offered when an app in the list is that very program (the app's own row stands for it).
    if let Some(exe) = crate::run_names::resolve(query.trim()) {
        let wanted = crate::run_names::stem_of(query.trim());
        let an_app_is_it = listed.iter().any(|app| crate::run_names::app_file_stem(&app.id).is_some_and(|s| s == wanted));
        if !an_app_is_it {
            let folder = exe.parent().map(|d| d.display().to_string()).unwrap_or_default();
            let t = Target::Path { path: exe.clone(), dir: false };
            a.push(Item { score: RUN_COMMAND + lift(&t), title: file_name(&exe), detail: format!("{} · {folder}", t!("Komut")), section: Section::Apps, target: t });
        }
    }
    a.sort_by_key(|i| std::cmp::Reverse(i.score));
    items.extend(a.into_iter().take(MAX_APPS));
    // Windows' settings and tools, from Windows' own catalogue (read in the background the first time: no rows until it is there)
    items.extend(crate::settings_rows::find(&q, &lift));
    // bookmarks
    if with_bookmarks {
        let mut b: Vec<Item> = bookmarks()
            .iter()
            .filter_map(|bm| {
                let host = bm.url.split("://").nth(1).unwrap_or("").split('/').next().unwrap_or("").trim_start_matches("www.");
                let s = score(&bm.name, &q).or_else(|| score(host, &q).map(|s| s - 100))?;
                let t = Target::Url { url: bm.url.clone() };
                Some(Item { score: s + lift(&t), title: bm.name.clone(), detail: host.to_string(), section: Section::Bookmarks, target: t })
            })
            .collect();
        b.sort_by_key(|i| std::cmp::Reverse(i.score));
        items.extend(b.into_iter().take(MAX_BOOKMARKS));
    }
    // the web, always last
    items.push(Item {
        target: Target::Web { query: query.trim().to_string() },
        title: query.trim().to_string(),
        detail: engine_name(engine).to_string(),
        section: Section::Web,
        score: 0,
    });
    items
}

/// Puts the sources' answers in the order shown: the best match for the typed `query` first if the picks know one, then by section
/// (apps, settings, files, bookmarks, web), each section keeping its own ranking.
pub(crate) fn merge(query: &str, local: Vec<Item>, files: Vec<Item>) -> Vec<Item> {
    merge_with(&weights_for(query), local, files)
}

/// [`merge`] for weights that are known ([`pick_weights`]). The item the picks speak for most (from [`BEST_MIN`] on; never the web
/// search) leaves its section and becomes the first row, under "En iyi eşleşme".
pub(crate) fn merge_with(weights: &HashMap<String, f64>, local: Vec<Item>, files: Vec<Item>) -> Vec<Item> {
    let mut all = local;
    all.extend(files);
    let best = all
        .iter()
        .enumerate()
        .filter(|(_, i)| !matches!(i.target, Target::Web { .. }))
        .filter_map(|(ix, i)| weights.get(&i.target.key()).map(|w| (ix, *w, i.score)))
        .filter(|(_, w, _)| *w >= BEST_MIN)
        .max_by(|a, b| a.1.partial_cmp(&b.1).unwrap_or(std::cmp::Ordering::Equal).then(a.2.cmp(&b.2)).then(b.0.cmp(&a.0)))
        .map(|(ix, _, _)| ix);
    if let Some(ix) = best {
        all[ix].section = Section::Best;
    }
    all.sort_by_key(|i| i.section);
    all
}

#[cfg(test)]
/// Whether the search window stays after losing the foreground: it has it again (`front`, the window in front after the wait, is
/// itself). No window in front at all after the wait closes it too: a search without the keyboard is no use.
#[cfg(test)]
fn stays_open(me: isize, front: isize) -> bool {
    front == me && me != 0
}

#[cfg(test)]
fn drag_path(target: &Target) -> Option<PathBuf> {
    match target {
        // `rf_win::dnd::data_object` requires a parent folder, so drive roots (e.g. `C:\`) cannot be dragged as items.
        Target::Path { path, .. } if path.parent().is_some() => Some(path.clone()),
        _ => None,
    }
}

#[cfg(test)]
fn moved_past_drag_threshold(origin: Point<Pixels>, pos: Point<Pixels>) -> bool {
    (pos.x - origin.x).abs() + (pos.y - origin.y).abs() > px(DRAG_THRESHOLD_PX)
}

#[cfg(test)]
fn should_close_after_drag(effect: u32, me: isize, front: isize) -> bool {
    effect != 0 || !stays_open(me, front)
}

pub(crate) fn section_title(s: Section) -> &'static str {
    match s {
        Section::Recent => t!("Son kullanılanlar"),
        Section::Best => t!("En iyi eşleşme"),
        Section::Apps => t!("Uygulamalar"),
        Section::Files => t!("Dosyalar ve klasörler"),
        Section::Settings => t!("Ayarlar"),
        Section::Bookmarks => t!("Yer imleri"),
        Section::Web => t!("Web"),
        // (no header: see `render`)
        Section::Calc => "",
    }
}

#[cfg(test)]
mod tests {
    // (not `super::*`: gpui's own `test` attribute would come with it)
    use super::{Bookmark, WebSearch, fold, parse_bookmarks, score, score_with, web_url};

    #[test]
    fn forgetting_one_item_takes_its_use_and_its_choices_and_nothing_else() {
        use super::{Pick, Picks, Target, Use, forget_in};
        use std::collections::HashMap;
        let used = |id: &str| Use { count: 3, last: 1, title: id.into(), detail: String::new(), target: Target::App { id: id.into(), name: id.into() } };
        let mut map: HashMap<String, Use> = [("app:a".to_string(), used("a")), ("app:b".to_string(), used("b"))].into_iter().collect();
        let pick = Pick { count: 1, last: 1 };
        let mut picks: Picks = HashMap::new();
        picks.entry("ph".into()).or_default().insert("app:a".into(), pick);
        picks.entry("ph".into()).or_default().insert("app:b".into(), pick);
        picks.entry("x".into()).or_default().insert("app:a".into(), pick);
        forget_in(&mut map, &mut picks, Some("app:a"));
        assert!(!map.contains_key("app:a") && map.contains_key("app:b"));
        assert!(!picks.contains_key("x"), "a query left with no choice goes");
        assert_eq!(picks["ph"].keys().collect::<Vec<_>>(), ["app:b"]);
        forget_in(&mut map, &mut picks, None);
        assert!(map.is_empty() && picks.is_empty());
    }

    #[test]
    fn folding_and_scores() {
        assert_eq!(fold("Şarkılar İçin"), "sarkilar icin");
        // whole > start > word start > anywhere > initials
        let whole = score("Chrome", "chrome").unwrap();
        let start = score("Chrome Remote Desktop", "chrome").unwrap();
        let word = score("Google Chrome", "chrome").unwrap();
        let inside = score("Mychromeapp", "chrome").unwrap();
        let initials = score_with("Visual Studio Code", "vsc", true).unwrap();
        assert_eq!(score("Visual Studio Code", "vsc"), None);
        assert!(whole > start && start > word && word > inside && inside > initials, "{whole} {start} {word} {inside} {initials}");
        assert_eq!(score("Notepad", "xyz"), None);
        assert!(score("Şarkı listesi", "sarki").is_some());
    }

    #[test]
    fn bookmarks_from_browser_json() {
        let json = br#"{"checksum":"x","roots":{"bookmark_bar":{"type":"folder","name":"Bar","children":[
            {"type":"url","name":"GitHub","url":"https://github.com/"},
            {"type":"folder","name":"Dev","children":[{"type":"url","name":"","url":"https://docs.rs/"}]},
            {"type":"url","name":"Bookmarklet","url":"javascript:alert(1)"}]},
            "other":{"type":"folder","children":[]},"synced":{"type":"folder","children":[]}},"version":1}"#;
        let b = parse_bookmarks(json);
        assert_eq!(b, vec![Bookmark { name: "GitHub".into(), url: "https://github.com/".into() }, Bookmark { name: "https://docs.rs/".into(), url: "https://docs.rs/".into() }]);
    }

    #[test]
    fn web_search_urls() {
        assert_eq!(web_url(WebSearch::Google, "rust gpui"), "https://www.google.com/search?q=rust+gpui");
        assert_eq!(web_url(WebSearch::DuckDuckGo, "ç&="), "https://duckduckgo.com/?q=%C3%A7%26%3D");
    }
}

#[cfg(test)]
mod pick_tests {
    use std::collections::HashMap;
    use std::path::PathBuf;

    use super::{BEST_MIN, Item, MAX_PICK_QUERIES, MAX_PICKS_PER_QUERY, Pick, Picks, Section, Target, best_key, merge_with, note_pick, parse_picks, pick_points, pick_query, pick_weights, score_with};

    const DAY: u64 = 86_400;
    const NOW: u64 = 1_800_000_000;

    fn app(name: &str, score: i32) -> Item {
        Item { target: Target::App { id: format!("id-{name}"), name: name.into() }, title: name.into(), detail: String::new(), section: Section::Apps, score }
    }
    fn file(path: &str, score: i32) -> Item {
        Item { target: Target::Path { path: PathBuf::from(path), dir: false }, title: path.into(), detail: String::new(), section: Section::Files, score }
    }
    fn web(q: &str) -> Item {
        Item { target: Target::Web { query: q.into() }, title: q.into(), detail: String::new(), section: Section::Web, score: 0 }
    }

    #[test]
    fn a_choice_is_kept_under_the_letters_it_was_made_with_folded_like_the_matching() {
        let mut p = Picks::new();
        assert!(note_pick(&mut p, "  PH ", "app:photoshop", NOW));
        assert!(note_pick(&mut p, "ph", "app:photoshop", NOW + 5));
        assert!(note_pick(&mut p, "Şarkı", "path:c:\\sarki.mp3", NOW));
        assert!(!note_pick(&mut p, "   ", "app:x", NOW), "nothing typed: nothing to learn");
        assert_eq!(p.len(), 2);
        assert_eq!(p["ph"]["app:photoshop"], Pick { count: 2, last: NOW + 5 });
        assert!(p.contains_key("sarki"));
        assert_eq!(pick_query(&"x".repeat(200)).chars().count(), 48, "a sentence is not a habit");
    }

    #[test]
    fn one_choice_puts_the_chosen_app_above_a_better_match_by_name() {
        // "ph": Phone Link begins with it, Photoshop only has a word that does
        let (phone, shop) = (score_with("Phone Link", "ph", true).unwrap(), score_with("Adobe Photoshop 2026", "ph", true).unwrap());
        assert!(phone > shop);
        let mut p = Picks::new();
        note_pick(&mut p, "ph", "app:shop", NOW);
        let w = pick_weights(&p, "ph", NOW);
        assert!(shop + pick_points(w["app:shop"]) > phone, "one choice is enough");
        assert_eq!(pick_points(0.0), 0);
        assert!(pick_points(1.0) >= 270);
        assert_eq!(pick_points(1_000.0), 800, "never more than a whole step of the matching and a half");
    }

    #[test]
    fn a_choice_counts_in_full_for_its_own_letters_less_for_shorter_or_longer_ones_and_not_for_others() {
        let mut p = Picks::new();
        note_pick(&mut p, "pho", "app:shop", NOW);
        let at = |q: &str| pick_weights(&p, q, NOW).get("app:shop").copied().unwrap_or(0.0);
        assert!((at("pho") - 1.0).abs() < 1e-9);
        assert!((at("ph") - 0.6).abs() < 1e-9, "typed more then, less now");
        assert!((at("p") - 0.6).abs() < 1e-9);
        assert!((at("photo") - 0.4).abs() < 1e-9, "typed less then, more now");
        assert_eq!(at("x"), 0.0);
        assert_eq!(at("hop"), 0.0, "not the same beginning");
        assert!(pick_weights(&p, "", NOW).is_empty(), "no query: nothing");
    }

    #[test]
    fn choices_add_up_and_fade_without_use() {
        let mut p = Picks::new();
        for i in 0..3 {
            note_pick(&mut p, "ra", "path:c:\\rapor.xlsx", NOW + i);
        }
        let w = |now: u64| pick_weights(&p, "ra", now)["path:c:\\rapor.xlsx"];
        assert!((w(NOW + 2) - 3.0).abs() < 1e-3);
        assert!((w(NOW + 60 * DAY) - 1.5).abs() < 0.01, "half after two months");
        assert!(w(NOW + 120 * DAY) >= BEST_MIN, "three choices are remembered for a season");
        assert!(w(NOW + 365 * DAY) < BEST_MIN, "and not for ever");
    }

    #[test]
    fn the_item_the_picks_speak_for_most_becomes_the_first_row_whatever_its_kind() {
        let local = vec![app("Rapor Aracı", 840), app("Radyo", 830), web("ra")];
        let files = vec![file("C:\\rapor.xlsx", 700), file("C:\\raf.txt", 650)];
        // nothing learned: the sections in their order, as before
        let plain = merge_with(&HashMap::new(), local.clone(), files.clone());
        assert_eq!(plain.iter().map(|i| i.section).collect::<Vec<_>>(), [Section::Apps, Section::Apps, Section::Files, Section::Files, Section::Web]);
        // the file was opened for these letters: it is the first row, under a heading of its own, and the rest keeps its order
        let mut p = Picks::new();
        note_pick(&mut p, "ra", "path:c:\\rapor.xlsx", NOW);
        let got = merge_with(&pick_weights(&p, "ra", NOW), local.clone(), files.clone());
        assert_eq!((got[0].title.as_str(), got[0].section), ("C:\\rapor.xlsx", Section::Best));
        assert_eq!(got.iter().skip(1).map(|i| i.title.as_str()).collect::<Vec<_>>(), ["Rapor Aracı", "Radyo", "C:\\raf.txt", "ra"]);
        // an app chosen more often for the same letters is the best match instead; there is only ever one
        note_pick(&mut p, "ra", "app:id-Radyo", NOW);
        note_pick(&mut p, "ra", "app:id-Radyo", NOW);
        let got = merge_with(&pick_weights(&p, "ra", NOW), local.clone(), files.clone());
        assert_eq!((got[0].title.as_str(), got[0].section), ("Radyo", Section::Best));
        assert_eq!(got.iter().filter(|i| i.section == Section::Best).count(), 1);
        assert_eq!(got.len(), 5, "nothing is lost and nothing shown twice");
        // a weak hint is not a best match (one choice for a single letter, long ago), and what is not among the rows cannot be one
        let mut weak = Picks::new();
        note_pick(&mut weak, "r", "app:id-Radyo", NOW - 200 * DAY);
        assert!(merge_with(&pick_weights(&weak, "ra", NOW), local.clone(), files.clone()).iter().all(|i| i.section != Section::Best));
        let mut gone = Picks::new();
        note_pick(&mut gone, "ra", "app:id-Silinmiş", NOW);
        assert!(merge_with(&pick_weights(&gone, "ra", NOW), local, files).iter().all(|i| i.section != Section::Best));
    }

    #[test]
    fn the_web_search_is_never_the_best_match() {
        let mut w = HashMap::new();
        w.insert("web:ra".to_string(), 9.0);
        let got = merge_with(&w, vec![app("Radyo", 830), web("ra")], Vec::new());
        assert!(got.iter().all(|i| i.section != Section::Best));
    }

    #[test]
    fn the_best_key_is_the_heaviest_from_the_threshold_on() {
        let mut w = HashMap::new();
        assert_eq!(best_key(&w), None);
        w.insert("app:a".to_string(), BEST_MIN - 0.01);
        assert_eq!(best_key(&w), None);
        w.insert("path:c:\\x".to_string(), 2.0);
        w.insert("app:b".to_string(), 1.0);
        assert_eq!(best_key(&w).map(String::as_str), Some("path:c:\\x"));
    }

    #[test]
    fn the_list_of_choices_stays_small() {
        let mut p = Picks::new();
        for i in 0..20u64 {
            note_pick(&mut p, "a", &format!("app:{i}"), NOW + i);
        }
        assert_eq!(p["a"].len(), MAX_PICKS_PER_QUERY);
        assert!(p["a"].contains_key("app:19"), "the newest choice stays");
        for i in 0..(MAX_PICK_QUERIES as u64 + 50) {
            note_pick(&mut p, &format!("q{i}"), "app:x", NOW + 100 + i);
        }
        assert!(p.len() <= MAX_PICK_QUERIES);
        assert!(p.contains_key(&format!("q{}", MAX_PICK_QUERIES + 49)), "the newest query stays");
        assert!(!p.contains_key("a"), "the oldest went");
    }

    #[test]
    fn a_picks_file_is_read_entry_by_entry_and_comes_back_as_it_was_written() {
        let mut p = Picks::new();
        note_pick(&mut p, "ph", "app:shop", NOW);
        assert_eq!(parse_picks(&serde_json::to_vec(&p).unwrap()), p);
        // an entry of another shape does not cost the others; rubbish is an empty list
        let mixed = br#"{"ph":{"app:shop":{"count":2,"last":5}},"x":"not a map","y":{"k":{"count":"many"}}}"#;
        let got = parse_picks(mixed);
        assert_eq!(got.len(), 1);
        assert_eq!(got["ph"]["app:shop"], Pick { count: 2, last: 5 });
        assert!(parse_picks(b"not json").is_empty());
    }

    #[test]
    fn only_file_and_folder_targets_can_be_dragged_out() {
        use super::{Target, drag_path};
        use std::path::PathBuf;
        let file = PathBuf::from(r"C:\docs\report.pdf");
        let dir = PathBuf::from(r"C:\docs");
        assert_eq!(drag_path(&Target::Path { path: file.clone(), dir: false }), Some(file));
        assert_eq!(drag_path(&Target::Path { path: dir.clone(), dir: true }), Some(dir));
        assert_eq!(drag_path(&Target::Path { path: PathBuf::from(r"C:\"), dir: true }), None);
        assert_eq!(drag_path(&Target::App { id: "app".into(), name: "App".into() }), None);
        assert_eq!(drag_path(&Target::Url { url: "https://example.com".into() }), None);
        assert_eq!(drag_path(&Target::Web { query: "rust".into() }), None);
        assert_eq!(drag_path(&Target::Setting { launch: "ms-settings:display".into(), name: "Display".into() }), None);
        assert_eq!(drag_path(&Target::Calc { result: "42".into() }), None);
    }

    #[test]
    fn drag_starts_only_past_the_threshold() {
        use super::moved_past_drag_threshold;
        use gpui_kit::{point, px};
        let origin = point(px(100.), px(200.));
        assert!(!moved_past_drag_threshold(origin, origin));
        assert!(!moved_past_drag_threshold(origin, point(px(108.), px(200.))));
        assert!(!moved_past_drag_threshold(origin, point(px(104.), px(204.))));
        assert!(moved_past_drag_threshold(origin, point(px(109.), px(200.))));
        assert!(moved_past_drag_threshold(origin, point(px(105.), px(204.))));
    }

    #[test]
    fn drag_completion_closes_on_drop_or_lost_focus() {
        use super::should_close_after_drag;
        assert!(should_close_after_drag(1, 42, 42), "dropped onto a target");
        assert!(!should_close_after_drag(0, 42, 42), "cancelled while quick search still has focus");
        assert!(should_close_after_drag(0, 42, 7), "cancelled after another window took focus");
        assert!(should_close_after_drag(0, 0, 0));
    }
}

#[cfg(test)]
mod installed_tests {
    #[test]
    fn the_search_stays_only_when_the_foreground_came_back_to_it() {
        assert!(super::stays_open(42, 42));
        assert!(!super::stays_open(42, 7), "another window took it");
        assert!(!super::stays_open(42, 0), "nobody has it after the wait");
        assert!(!super::stays_open(0, 0));
    }

    use super::still_installed;

    #[test]
    fn an_app_that_is_gone_is_not_offered_again() {
        let app = |id: &str| rf_win::apps::App { id: id.into(), name: String::new() };
        let list = vec![app(r"{6D809377-6AF0-444B-8957-A3773F02200E}\Image-Line\FL Studio 2026\FL64.exe")];
        assert!(!still_installed(r"{6D809377-6AF0-444B-8957-A3773F02200E}\Image-Line\FL Studio 2025\FL64.exe", &list));
        assert!(still_installed(r"{6d809377-6af0-444b-8957-a3773f02200e}\Image-Line\FL Studio 2026\FL64.exe", &list), "letters' case does not matter");
        assert!(still_installed("anything", &[]), "no list yet: nothing is taken away");
    }
}
