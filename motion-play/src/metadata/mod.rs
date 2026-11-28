//! Looking up details and artwork, in the background.
//!
//! Two worker threads: one works through the library at a gentle pace (Steam's
//! store asks for no more than about 200 lookups per 5 minutes, so one game a
//! second-ish), the other answers you straight away (the artwork picker).
//! Results come back over a channel; the UI thread saves them. Everything is
//! saved locally, so the library looks the same offline. If the network is
//! down, nothing is marked as "looked for": it's simply tried again later.

pub mod sources;

use std::collections::HashSet;
use std::path::PathBuf;
use std::sync::mpsc::{channel, Receiver, Sender};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use eframe::egui;

use crate::db::Fetched;
use crate::game::ArtKind;
use crate::net::NetError;
use sources::{ArtOption, IgdbToken};

/// Pause between games in the background queue.
const PACE: Duration = Duration::from_millis(1300);

/// Your keys, shared with the workers (updated when you change them in Settings).
#[derive(Clone, Default)]
pub struct Keys {
    pub steamgriddb: String,
    pub igdb_id: String,
    pub igdb_secret: String,
}

/// Which game a job is about.
#[derive(Clone, Debug)]
pub struct GameRef {
    pub id: i64,
    pub provider: String,
    pub provider_game_id: String,
    pub name: String,
}

impl GameRef {
    fn steam_id(&self) -> Option<u32> {
        (self.provider == crate::providers::steam::ID).then(|| self.provider_game_id.parse().ok()).flatten()
    }
}

enum Job {
    /// Fill in what's missing: details, and these kinds of artwork.
    Fill { game: GameRef, meta: bool, art: Vec<ArtKind> },
    /// SteamGridDB's choices for one kind (the picker).
    Options { game: GameRef, kind: ArtKind },
    /// Download one picture chosen in the picker.
    Download { game_id: i64, kind: ArtKind, url: String },
}

pub enum MetaResult {
    Found(Fetched),
    NotFound,
    /// Not asked for this time.
    Skipped,
    /// Couldn't be checked (offline); try again later.
    Failed,
}

pub enum Done {
    Filled {
        game_id: i64,
        meta: MetaResult,
        /// Artwork found: kind, file, where it came from.
        art: Vec<(ArtKind, PathBuf, &'static str)>,
        /// True unless the network was down while looking.
        art_checked: bool,
    },
    Options { game_id: i64, kind: ArtKind, result: Result<Vec<ArtOption>, String> },
    Downloaded { game_id: i64, kind: ArtKind, result: Result<PathBuf, String> },
}

pub struct Fetcher {
    bulk: Sender<Job>,
    now: Sender<Job>,
    done: Receiver<Done>,
    keys: Arc<Mutex<Keys>>,
    /// Games waiting in (or being worked on by) the background queue.
    queued: HashSet<i64>,
    /// How many were queued in this batch (for "12 of 40").
    pub batch_total: usize,
}

impl Fetcher {
    pub fn new(ctx: &egui::Context, keys: Keys) -> Self {
        let keys = Arc::new(Mutex::new(keys));
        let (done_tx, done_rx) = channel();
        let (bulk_tx, bulk_rx) = channel::<Job>();
        let (now_tx, now_rx) = channel::<Job>();
        for (rx, paced) in [(bulk_rx, true), (now_rx, false)] {
            let keys = keys.clone();
            let done_tx = done_tx.clone();
            let ctx = ctx.clone();
            std::thread::spawn(move || {
                let mut igdb = IgdbToken::default();
                while let Ok(job) = rx.recv() {
                    let k = keys.lock().map(|k| k.clone()).unwrap_or_default();
                    let done = run(job, &k, &mut igdb);
                    if done_tx.send(done).is_err() {
                        return;
                    }
                    ctx.request_repaint();
                    if paced {
                        std::thread::sleep(PACE);
                    }
                }
            });
        }
        Self { bulk: bulk_tx, now: now_tx, done: done_rx, keys, queued: HashSet::new(), batch_total: 0 }
    }

    pub fn set_keys(&self, keys: Keys) {
        if let Ok(mut k) = self.keys.lock() {
            *k = keys;
        }
    }

    pub fn has_sgdb_key(&self) -> bool {
        self.keys.lock().map(|k| !k.steamgriddb.trim().is_empty()).unwrap_or(false)
    }

    /// Queues a game in the background (once).
    pub fn fill(&mut self, game: GameRef, meta: bool, art: Vec<ArtKind>) {
        if (!meta && art.is_empty()) || !self.queued.insert(game.id) {
            return;
        }
        if self.queued.len() == 1 {
            self.batch_total = 0;
        }
        self.batch_total += 1;
        let _ = self.bulk.send(Job::Fill { game, meta, art });
    }

    pub fn options(&self, game: GameRef, kind: ArtKind) {
        let _ = self.now.send(Job::Options { game, kind });
    }

    pub fn download(&self, game_id: i64, kind: ArtKind, url: String) {
        let _ = self.now.send(Job::Download { game_id, kind, url });
    }

    /// Games still waiting in the background queue.
    pub fn pending(&self) -> usize {
        self.queued.len()
    }

    pub fn poll(&mut self) -> Vec<Done> {
        let mut out = Vec::new();
        while let Ok(d) = self.done.try_recv() {
            if let Done::Filled { game_id, .. } = &d {
                self.queued.remove(game_id);
            }
            out.push(d);
        }
        out
    }
}

fn run(job: Job, keys: &Keys, igdb: &mut IgdbToken) -> Done {
    match job {
        Job::Fill { game, meta, art } => fill(&game, meta, &art, keys, igdb),
        Job::Options { game, kind } => {
            let result = if keys.steamgriddb.trim().is_empty() {
                Err("Add your SteamGridDB key in Settings to browse artwork.".to_string())
            } else {
                options(&game, kind, keys).map_err(|e| format!("SteamGridDB: {e}"))
            };
            Done::Options { game_id: game.id, kind, result }
        }
        Job::Download { game_id, kind, url } => {
            let dest = crate::paths::cache_dir().join("downloads").join(format!("{}.{}", hash(&url), extension(&url)));
            let result = if dest.is_file() {
                Ok(dest)
            } else {
                crate::net::download_image(&url, &dest).map(|_| dest).map_err(|e| format!("Couldn't download it: {e}"))
            };
            Done::Downloaded { game_id, kind, result }
        }
    }
}

fn options(game: &GameRef, kind: ArtKind, keys: &Keys) -> Result<Vec<ArtOption>, NetError> {
    let mut steam = game.steam_id();
    if steam.is_none() {
        steam = sources::steam_search(&game.name).unwrap_or(None);
    }
    match sources::sgdb_game(&keys.steamgriddb, steam, &game.name)? {
        Some(id) => {
            let mut list = sources::sgdb_options(&keys.steamgriddb, id, kind)?;
            list.truncate(40);
            Ok(list)
        }
        None => Ok(Vec::new()),
    }
}

/// Looks up what a game is missing.
fn fill(game: &GameRef, want_meta: bool, want_art: &[ArtKind], keys: &Keys, igdb: &mut IgdbToken) -> Done {
    // Set when the network was down: then nothing counts as "looked for".
    let mut offline = false;

    // A Steam id helps everything else: the store's own, or found by name.
    let mut steam = game.steam_id();
    if steam.is_none() && (want_meta || !want_art.is_empty()) {
        match sources::steam_search(&game.name) {
            Ok(id) => steam = id,
            Err(e) => offline |= is_offline(&e),
        }
    }

    // ---- details: Steam's store, else IGDB (for games not on Steam)
    let mut meta = MetaResult::Skipped;
    if want_meta {
        meta = MetaResult::NotFound;
        if let Some(id) = steam {
            match sources::steam_details(id) {
                Ok(Some(f)) => meta = MetaResult::Found(f),
                Ok(None) => {}
                Err(e) => offline |= is_offline(&e),
            }
        }
        let has_igdb = !keys.igdb_id.trim().is_empty() && !keys.igdb_secret.trim().is_empty();
        if matches!(meta, MetaResult::NotFound) && has_igdb {
            match sources::igdb_details(igdb, keys.igdb_id.trim(), keys.igdb_secret.trim(), &game.name) {
                Ok(Some(f)) => meta = MetaResult::Found(f),
                Ok(None) => {}
                Err(e) => offline |= is_offline(&e),
            }
        }
        if offline && matches!(meta, MetaResult::NotFound) {
            meta = MetaResult::Failed;
        }
    }

    // ---- artwork: Steam's own cache, then SteamGridDB, then Steam's image server
    let mut art = Vec::new();
    let mut sgdb_id: Option<Option<u64>> = None;
    let key = keys.steamgriddb.trim();
    for &kind in want_art {
        if let (Some(id), Some(steam_dir)) = (steam, crate::providers::steam::steam_dir()) {
            let names: &[&str] = match kind {
                ArtKind::Cover => &["library_600x900.jpg", "library_capsule.jpg"],
                ArtKind::Hero => &["library_hero.jpg"],
                ArtKind::Logo => &["logo.png"],
                ArtKind::Icon => &[],
            };
            if let Some(p) = crate::providers::steam::cached_art(&steam_dir, id, names) {
                art.push((kind, p, "steam"));
                continue;
            }
        }
        if !key.is_empty() {
            if sgdb_id.is_none() {
                sgdb_id = Some(match sources::sgdb_game(key, steam, &game.name) {
                    Ok(id) => id,
                    Err(e) => {
                        offline |= is_offline(&e);
                        None
                    }
                });
            }
            if let Some(Some(gid)) = sgdb_id {
                match sources::sgdb_options(key, gid, kind) {
                    Ok(list) => {
                        if let Some(best) = list.first() {
                            let dest = crate::paths::art_dir(game.id).join(format!("{}-sgdb-{}.{}", kind.key(), hash(&best.url), extension(&best.url)));
                            match crate::net::download_image(&best.url, &dest) {
                                Ok(()) => {
                                    art.push((kind, dest, "steamgriddb"));
                                    continue;
                                }
                                Err(e) => offline |= is_offline(&e),
                            }
                        }
                    }
                    Err(e) => offline |= is_offline(&e),
                }
            }
        }
        if let Some(url) = steam.and_then(|id| sources::steam_cdn(id, kind)) {
            let dest = crate::paths::art_dir(game.id).join(format!("{}-steam.{}", kind.key(), extension(&url)));
            match crate::net::download_image(&url, &dest) {
                Ok(()) => art.push((kind, dest, "steam")),
                Err(e) => offline |= is_offline(&e),
            }
        }
    }

    Done::Filled { game_id: game.id, meta, art, art_checked: !offline }
}

fn is_offline(e: &NetError) -> bool {
    matches!(e, NetError::Offline(_))
}

/// A short stable name for a URL's cached copy.
fn hash(s: &str) -> String {
    use std::hash::{Hash, Hasher};
    let mut h = std::collections::hash_map::DefaultHasher::new();
    s.hash(&mut h);
    format!("{:016x}", h.finish())
}

/// "png", "jpg", "webp" or "ico" from a URL (jpg if unsure).
fn extension(url: &str) -> &'static str {
    let lower = url.split(['?', '#']).next().unwrap_or(url).to_lowercase();
    for ext in ["png", "webp", "ico", "jpeg", "jpg"] {
        if lower.ends_with(&format!(".{ext}")) {
            return if ext == "jpeg" { "jpg" } else { ext };
        }
    }
    "jpg"
}

/// Turns a URL into its cache file name (for artwork.rs's thumbnails).
pub fn cache_name(url: &str) -> String {
    format!("{}.{}", hash(url), extension(url))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn file_names() {
        assert_eq!(extension("https://x/y/logo.PNG?v=2"), "png");
        assert_eq!(extension("https://x/y/a.jpeg"), "jpg");
        assert_eq!(extension("https://x/y/noext"), "jpg");
        assert_eq!(hash("a"), hash("a"));
        assert_ne!(hash("a"), hash("b"));
    }
}
