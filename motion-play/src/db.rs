//! The library database: `%APPDATA%\Motion\MotionPlay\library.db` (SQLite).
//!
//! The whole library is read into memory at start-up (hundreds of games is
//! well under a megabyte), and every change is written straight through, so
//! nothing is lost if MotionPlay is closed suddenly.
//!
//! The schema grows by numbered migrations (`PRAGMA user_version`). Version 1
//! has the games and their artwork; later stages add metadata, your own edits
//! (`overrides`), play sessions and collections, without touching what's here.

use rusqlite::{params, Connection, OptionalExtension};

use crate::game::{sort_name, ArtKind, Details, Game, NewGame};
use crate::paths;
use crate::providers::DetectedGame;

const MIGRATIONS: &[&str] = &[
    // 1: games + artwork + a small key/value table for providers' own state.
    "
    CREATE TABLE games (
        id               INTEGER PRIMARY KEY,
        provider         TEXT    NOT NULL,
        provider_game_id TEXT    NOT NULL,
        name             TEXT    NOT NULL,
        sort_name        TEXT    NOT NULL,
        installed        INTEGER NOT NULL DEFAULT 1,
        install_dir      TEXT,
        install_size     INTEGER,
        launch_json      TEXT    NOT NULL DEFAULT '{}',
        favourite        INTEGER NOT NULL DEFAULT 0,
        hidden           INTEGER NOT NULL DEFAULT 0,
        missing          INTEGER NOT NULL DEFAULT 0,
        added_at         INTEGER NOT NULL,
        last_seen_at     INTEGER NOT NULL,
        last_played      INTEGER,
        UNIQUE (provider, provider_game_id)
    );
    CREATE TABLE artwork (
        game_id     INTEGER NOT NULL REFERENCES games(id) ON DELETE CASCADE,
        kind        TEXT    NOT NULL,          -- cover, hero, logo, icon
        source      TEXT    NOT NULL,          -- user, steamgriddb, steam, ...
        file        TEXT    NOT NULL,          -- relative to the data folder
        user_locked INTEGER NOT NULL DEFAULT 0,
        PRIMARY KEY (game_id, kind)
    );
    CREATE TABLE kv (
        key   TEXT PRIMARY KEY,
        value TEXT NOT NULL
    );
    ",
    // 2: play time the stores already know about (Steam), in seconds.
    "
    ALTER TABLE games ADD COLUMN imported_playtime_s INTEGER;
    ",
    // 3: fetched details, genres, and your own edits (which always win).
    "
    CREATE TABLE metadata (
        game_id        INTEGER PRIMARY KEY REFERENCES games(id) ON DELETE CASCADE,
        description    TEXT NOT NULL DEFAULT '',
        developer      TEXT NOT NULL DEFAULT '',
        publisher      TEXT NOT NULL DEFAULT '',
        release_date   TEXT NOT NULL DEFAULT '',
        source         TEXT NOT NULL,          -- steam, igdb, none (looked, found nothing)
        source_id      TEXT,
        fetched_at     INTEGER NOT NULL,
        art_checked_at INTEGER
    );
    CREATE TABLE genres (
        id   INTEGER PRIMARY KEY,
        name TEXT NOT NULL UNIQUE COLLATE NOCASE
    );
    CREATE TABLE game_genres (
        game_id  INTEGER NOT NULL REFERENCES games(id) ON DELETE CASCADE,
        genre_id INTEGER NOT NULL REFERENCES genres(id),
        PRIMARY KEY (game_id, genre_id)
    );
    CREATE TABLE overrides (
        game_id INTEGER NOT NULL REFERENCES games(id) ON DELETE CASCADE,
        field   TEXT    NOT NULL,
        value   TEXT    NOT NULL,
        PRIMARY KEY (game_id, field)
    );
    ",
    // 4: play sessions, and your collections.
    "
    CREATE TABLE sessions (
        id         INTEGER PRIMARY KEY,
        game_id    INTEGER NOT NULL REFERENCES games(id) ON DELETE CASCADE,
        started_at INTEGER NOT NULL,
        ended_at   INTEGER NOT NULL,
        duration_s INTEGER NOT NULL
    );
    CREATE INDEX sessions_game ON sessions(game_id);
    CREATE INDEX sessions_started ON sessions(started_at);
    CREATE TABLE collections (
        id         INTEGER PRIMARY KEY,
        name       TEXT    NOT NULL,
        sort_order INTEGER NOT NULL DEFAULT 0,
        created_at INTEGER NOT NULL
    );
    CREATE TABLE collection_games (
        collection_id INTEGER NOT NULL REFERENCES collections(id) ON DELETE CASCADE,
        game_id       INTEGER NOT NULL REFERENCES games(id) ON DELETE CASCADE,
        added_at      INTEGER NOT NULL,
        PRIMARY KEY (collection_id, game_id)
    );
    ",
];

/// One of your collections.
#[derive(Clone, Debug, PartialEq)]
pub struct Collection {
    pub id: i64,
    pub name: String,
    /// Games in it (not counting missing ones).
    pub count: usize,
}

/// One play session.
#[derive(Clone, Debug, PartialEq)]
pub struct Session {
    pub game_id: i64,
    pub started_at: i64,
    pub duration_s: i64,
}

/// Details found online for a game.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Fetched {
    pub details: Details,
    /// Where they came from: "steam", "igdb".
    pub source: String,
    pub source_id: String,
}

/// What a store sync changed.
#[derive(Debug, Default, PartialEq)]
pub struct SyncReport {
    pub added: usize,
    pub removed: usize,
}

pub struct Db {
    conn: Connection,
}

impl Db {
    /// Opens (or creates) the library. If the file can't be used, MotionPlay
    /// still starts with an empty in-memory library and says why.
    pub fn open() -> (Self, Option<String>) {
        let path = paths::database_file();
        let opened = std::fs::create_dir_all(paths::data_dir())
            .map_err(|e| e.to_string())
            .and_then(|_| Connection::open(&path).map_err(|e| e.to_string()))
            .and_then(|conn| Self::prepare(conn, true));
        match opened {
            Ok(db) => (db, None),
            Err(why) => {
                let conn = Connection::open_in_memory().expect("in-memory database");
                let db = Self::prepare(conn, false).expect("in-memory schema");
                (db, Some(format!("Couldn't open the library ({why}). Changes won't be saved this time.")))
            }
        }
    }

    #[cfg(test)]
    pub fn in_memory() -> Self {
        Self::prepare(Connection::open_in_memory().unwrap(), false).unwrap()
    }

    fn prepare(conn: Connection, on_disk: bool) -> Result<Self, String> {
        let err = |e: rusqlite::Error| e.to_string();
        if on_disk {
            // WAL: writes never block reads, and a crash can't corrupt the file.
            conn.pragma_update(None, "journal_mode", "WAL").map_err(err)?;
            conn.pragma_update(None, "synchronous", "NORMAL").map_err(err)?;
        }
        conn.pragma_update(None, "foreign_keys", "ON").map_err(err)?;
        let db = Self { conn };
        db.migrate().map_err(err)?;
        Ok(db)
    }

    fn migrate(&self) -> rusqlite::Result<()> {
        let version: i64 = self.conn.pragma_query_value(None, "user_version", |r| r.get(0))?;
        for (i, sql) in MIGRATIONS.iter().enumerate().skip(version.max(0) as usize) {
            let tx = self.conn.unchecked_transaction()?;
            tx.execute_batch(sql)?;
            tx.pragma_update(None, "user_version", (i + 1) as i64)?;
            tx.commit()?;
        }
        Ok(())
    }

    /// Every game that isn't marked missing, with its artwork, details and your edits.
    pub fn load_games(&self) -> Vec<Game> {
        let sql = "
            SELECT g.id, g.provider, g.provider_game_id, g.name, g.sort_name, g.installed,
                   g.install_dir, g.launch_json, g.favourite, g.hidden, g.added_at, g.last_played,
                   (SELECT file FROM artwork WHERE game_id = g.id AND kind = 'cover'),
                   (SELECT file FROM artwork WHERE game_id = g.id AND kind = 'hero'),
                   (SELECT file FROM artwork WHERE game_id = g.id AND kind = 'logo'),
                   (SELECT file FROM artwork WHERE game_id = g.id AND kind = 'icon'),
                   m.description, m.developer, m.publisher, m.release_date, m.fetched_at, m.art_checked_at,
                   (SELECT group_concat(n.name, '\u{1f}') FROM game_genres gg JOIN genres n ON n.id = gg.genre_id
                    WHERE gg.game_id = g.id),
                   g.install_size, g.imported_playtime_s,
                   (SELECT COALESCE(SUM(duration_s), 0) FROM sessions WHERE game_id = g.id),
                   (SELECT COUNT(*) FROM sessions WHERE game_id = g.id),
                   (SELECT group_concat(collection_id) FROM collection_games WHERE game_id = g.id)
            FROM games g
            LEFT JOIN metadata m ON m.game_id = g.id
            WHERE g.missing = 0";
        let Ok(mut stmt) = self.conn.prepare(sql) else { return Vec::new() };
        let rows = stmt.query_map([], |r| {
            let launch: String = r.get(7)?;
            let genres: Option<String> = r.get(22)?;
            Ok(Game {
                id: r.get(0)?,
                provider: r.get(1)?,
                provider_game_id: r.get(2)?,
                name: r.get(3)?,
                sort_name: r.get(4)?,
                installed: r.get::<_, i64>(5)? != 0,
                install_dir: r.get(6)?,
                launch: serde_json::from_str(&launch).unwrap_or(serde_json::Value::Null),
                favourite: r.get::<_, i64>(8)? != 0,
                hidden: r.get::<_, i64>(9)? != 0,
                added_at: r.get(10)?,
                last_played: r.get(11)?,
                cover: r.get::<_, Option<String>>(12)?.filter(|s| !s.is_empty()),
                hero: r.get::<_, Option<String>>(13)?.filter(|s| !s.is_empty()),
                logo: r.get::<_, Option<String>>(14)?.filter(|s| !s.is_empty()),
                icon: r.get::<_, Option<String>>(15)?.filter(|s| !s.is_empty()),
                details: Details {
                    description: r.get::<_, Option<String>>(16)?.unwrap_or_default(),
                    developer: r.get::<_, Option<String>>(17)?.unwrap_or_default(),
                    publisher: r.get::<_, Option<String>>(18)?.unwrap_or_default(),
                    release_date: r.get::<_, Option<String>>(19)?.unwrap_or_default(),
                    genres: genres.map(|g| g.split('\u{1f}').map(str::to_string).collect()).unwrap_or_default(),
                },
                overrides: Default::default(),
                meta_fetched_at: r.get(20)?,
                art_checked_at: r.get(21)?,
                install_size: r.get::<_, Option<i64>>(23)?.map(|s| s.max(0) as u64),
                imported_playtime_s: r.get::<_, Option<i64>>(24)?.unwrap_or(0),
                playtime_s: r.get(25)?,
                play_count: r.get(26)?,
                collections: r
                    .get::<_, Option<String>>(27)?
                    .map(|s| s.split(',').filter_map(|x| x.parse().ok()).collect())
                    .unwrap_or_default(),
            })
        });
        let mut games: Vec<Game> = match rows {
            Ok(rows) => rows.flatten().collect(),
            Err(_) => Vec::new(),
        };
        // Your edits go on top of what was fetched.
        if let Ok(mut stmt) = self.conn.prepare("SELECT game_id, field, value FROM overrides") {
            if let Ok(rows) = stmt.query_map([], |r| Ok((r.get::<_, i64>(0)?, r.get::<_, String>(1)?, r.get::<_, String>(2)?))) {
                let by_id: std::collections::HashMap<i64, usize> = games.iter().enumerate().map(|(i, g)| (g.id, i)).collect();
                for (id, field, value) in rows.flatten() {
                    if let Some(&i) = by_id.get(&id) {
                        games[i].details.apply(&field, &value);
                        games[i].overrides.insert(field, value);
                    }
                }
            }
        }
        for g in &mut games {
            g.details.genres.sort_by_key(|x| x.to_lowercase());
        }
        games
    }

    /// Saves details found online (your edits stay on top of them).
    pub fn save_metadata(&self, game_id: i64, f: &Fetched) -> Result<(), String> {
        let err = |e: rusqlite::Error| e.to_string();
        let tx = self.conn.unchecked_transaction().map_err(err)?;
        let d = &f.details;
        tx.execute(
            "INSERT INTO metadata (game_id, description, developer, publisher, release_date, source, source_id, fetched_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)
             ON CONFLICT (game_id) DO UPDATE SET description = excluded.description, developer = excluded.developer,
                publisher = excluded.publisher, release_date = excluded.release_date, source = excluded.source,
                source_id = excluded.source_id, fetched_at = excluded.fetched_at",
            params![game_id, d.description, d.developer, d.publisher, d.release_date, f.source, f.source_id, paths::now_secs()],
        )
        .map_err(err)?;
        tx.execute("DELETE FROM game_genres WHERE game_id = ?1", params![game_id]).map_err(err)?;
        for genre in &d.genres {
            tx.execute("INSERT INTO genres (name) VALUES (?1) ON CONFLICT (name) DO NOTHING", params![genre]).map_err(err)?;
            tx.execute(
                "INSERT OR IGNORE INTO game_genres (game_id, genre_id) SELECT ?1, id FROM genres WHERE name = ?2",
                params![game_id, genre],
            )
            .map_err(err)?;
        }
        tx.commit().map_err(err)
    }

    /// Notes that details were looked for and none were found (so it isn't
    /// asked again every start; a refresh still tries).
    pub fn mark_no_metadata(&self, game_id: i64) {
        let _ = self.conn.execute(
            "INSERT INTO metadata (game_id, source, fetched_at) VALUES (?1, 'none', ?2)
             ON CONFLICT (game_id) DO UPDATE SET fetched_at = excluded.fetched_at",
            params![game_id, paths::now_secs()],
        );
    }

    /// Notes that missing artwork was just looked for.
    pub fn mark_art_checked(&self, game_id: i64) {
        let now = paths::now_secs();
        let _ = self.conn.execute(
            "INSERT INTO metadata (game_id, source, fetched_at, art_checked_at) VALUES (?1, 'none', 0, ?2)
             ON CONFLICT (game_id) DO UPDATE SET art_checked_at = excluded.art_checked_at",
            params![game_id, now],
        );
    }

    /// Artwork found online or in a store's cache. Never replaces artwork you chose.
    pub fn set_found_art(&self, game_id: i64, kind: ArtKind, file: &str, source: &str) -> Result<(), String> {
        self.conn
            .execute(
                "INSERT INTO artwork (game_id, kind, source, file, user_locked) VALUES (?1, ?2, ?3, ?4, 0)
                 ON CONFLICT (game_id, kind) DO UPDATE SET source = excluded.source, file = excluded.file
                 WHERE artwork.user_locked = 0",
                params![game_id, kind.key(), source, file],
            )
            .map(|_| ())
            .map_err(|e| e.to_string())
    }

    /// Your edits to a game's details: Some(text) sets one, None goes back to the fetched value.
    pub fn set_overrides(&self, game_id: i64, edits: &[(&str, Option<String>)]) -> Result<(), String> {
        for (field, value) in edits {
            let r = match value {
                Some(v) => self.conn.execute(
                    "INSERT INTO overrides (game_id, field, value) VALUES (?1, ?2, ?3)
                     ON CONFLICT (game_id, field) DO UPDATE SET value = excluded.value",
                    params![game_id, field, v],
                ),
                None => self.conn.execute("DELETE FROM overrides WHERE game_id = ?1 AND field = ?2", params![game_id, field]),
            };
            r.map_err(|e| e.to_string())?;
        }
        Ok(())
    }

    /// The details as fetched (without your edits), for the editor's hints.
    pub fn fetched_details(&self, game_id: i64) -> Details {
        let mut d = self
            .conn
            .query_row(
                "SELECT description, developer, publisher, release_date FROM metadata WHERE game_id = ?1",
                params![game_id],
                |r| Ok(Details { description: r.get(0)?, developer: r.get(1)?, publisher: r.get(2)?, release_date: r.get(3)?, genres: Vec::new() }),
            )
            .unwrap_or_default();
        if let Ok(mut stmt) = self.conn.prepare("SELECT n.name FROM game_genres gg JOIN genres n ON n.id = gg.genre_id WHERE gg.game_id = ?1 ORDER BY n.name") {
            if let Ok(rows) = stmt.query_map(params![game_id], |r| r.get::<_, String>(0)) {
                d.genres = rows.flatten().collect();
            }
        }
        d
    }

    /// Forgets when details and artwork were looked up, so they're fetched again.
    pub fn reset_fetch_times(&self) {
        let _ = self.conn.execute("UPDATE metadata SET fetched_at = 0, art_checked_at = NULL", []);
    }

    /// Adds a game (or, if the provider already reported it, refreshes it)
    /// and returns it as stored.
    pub fn upsert_game(&self, g: &NewGame) -> Result<Game, String> {
        let now = paths::now_secs();
        self.conn
            .execute(
                "INSERT INTO games (provider, provider_game_id, name, sort_name, installed, install_dir,
                                    launch_json, added_at, last_seen_at)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?8)
                 ON CONFLICT (provider, provider_game_id) DO UPDATE SET
                    installed = excluded.installed,
                    install_dir = excluded.install_dir,
                    launch_json = excluded.launch_json,
                    last_seen_at = excluded.last_seen_at,
                    missing = 0",
                params![
                    g.provider,
                    g.provider_game_id,
                    g.name,
                    sort_name(&g.name),
                    g.installed as i64,
                    g.install_dir,
                    g.launch.to_string(),
                    now
                ],
            )
            .map_err(|e| e.to_string())?;
        let id: i64 = self
            .conn
            .query_row(
                "SELECT id FROM games WHERE provider = ?1 AND provider_game_id = ?2",
                params![g.provider, g.provider_game_id],
                |r| r.get(0),
            )
            .map_err(|e| e.to_string())?;
        self.game(id).ok_or_else(|| "the game vanished right after saving".to_string())
    }

    pub fn game(&self, id: i64) -> Option<Game> {
        self.load_games().into_iter().find(|g| g.id == id)
    }

    /// Saves the user-editable parts of a game (name, launch details, flags).
    pub fn update_game(&self, g: &Game) -> Result<(), String> {
        self.conn
            .execute(
                "UPDATE games SET name = ?2, sort_name = ?3, install_dir = ?4, launch_json = ?5,
                                  favourite = ?6, hidden = ?7
                 WHERE id = ?1",
                params![
                    g.id,
                    g.name,
                    sort_name(&g.name),
                    g.install_dir,
                    g.launch.to_string(),
                    g.favourite as i64,
                    g.hidden as i64
                ],
            )
            .map(|_| ())
            .map_err(|e| e.to_string())
    }

    pub fn set_last_played(&self, id: i64, when: i64) {
        let _ = self.conn.execute("UPDATE games SET last_played = ?2 WHERE id = ?1", params![id, when]);
    }

    /// Sets (or with None, clears) a game's cover. Covers you choose are
    /// "locked", so a later metadata refresh never replaces them.
    #[cfg(test)]
    pub fn set_cover(&self, id: i64, file: Option<&str>) -> Result<(), String> {
        self.set_user_art(id, ArtKind::Cover, file)
    }

    /// Artwork you chose (locked: refreshes never replace it). None removes it
    /// and stays removed (an empty locked row), until you pick something again.
    pub fn set_user_art(&self, id: i64, kind: ArtKind, file: Option<&str>) -> Result<(), String> {
        let r = match file {
            Some(f) => self.conn.execute(
                "INSERT INTO artwork (game_id, kind, source, file, user_locked) VALUES (?1, ?2, 'user', ?3, 1)
                 ON CONFLICT (game_id, kind) DO UPDATE SET source = 'user', file = excluded.file, user_locked = 1",
                params![id, kind.key(), f],
            ),
            None => self.conn.execute(
                "INSERT INTO artwork (game_id, kind, source, file, user_locked) VALUES (?1, ?2, 'user', '', 1)
                 ON CONFLICT (game_id, kind) DO UPDATE SET source = 'user', file = '', user_locked = 1",
                params![id, kind.key()],
            ),
        };
        r.map(|_| ()).map_err(|e| e.to_string())
    }

    /// Removes a game from the library (never its files on disk).
    pub fn delete_game(&self, id: i64) -> Result<(), String> {
        self.conn
            .execute("DELETE FROM games WHERE id = ?1", params![id])
            .map(|_| ())
            .map_err(|e| e.to_string())
    }

    // ------------------------------------------------------------ play sessions

    /// Records a play session (sessions shorter than 10 seconds aren't play).
    pub fn add_session(&self, game_id: i64, started_at: i64, ended_at: i64) -> bool {
        let secs = ended_at - started_at;
        if secs < 10 {
            return false;
        }
        self.conn
            .execute(
                "INSERT INTO sessions (game_id, started_at, ended_at, duration_s) VALUES (?1, ?2, ?3, ?4)",
                params![game_id, started_at, ended_at, secs],
            )
            .is_ok()
    }

    /// A game's latest sessions, newest first.
    pub fn sessions_for(&self, game_id: i64, limit: usize) -> Vec<Session> {
        self.sessions_where("WHERE game_id = ?1 ORDER BY started_at DESC LIMIT ?2", params![game_id, limit as i64])
    }

    /// Every session since a time (for the stats page).
    pub fn sessions_since(&self, since: i64) -> Vec<Session> {
        self.sessions_where("WHERE started_at >= ?1 ORDER BY started_at", params![since])
    }

    fn sessions_where(&self, clause: &str, p: &[&dyn rusqlite::ToSql]) -> Vec<Session> {
        let sql = format!("SELECT game_id, started_at, duration_s FROM sessions {clause}");
        let Ok(mut stmt) = self.conn.prepare(&sql) else { return Vec::new() };
        stmt.query_map(p, |r| Ok(Session { game_id: r.get(0)?, started_at: r.get(1)?, duration_s: r.get(2)? }))
            .map(|rows| rows.flatten().collect())
            .unwrap_or_default()
    }

    // ------------------------------------------------------------ favourites + collections

    pub fn set_favourite(&self, id: i64, on: bool) {
        let _ = self.conn.execute("UPDATE games SET favourite = ?2 WHERE id = ?1", params![id, on as i64]);
    }

    pub fn collections(&self) -> Vec<Collection> {
        let sql = "
            SELECT c.id, c.name,
                   (SELECT COUNT(*) FROM collection_games cg JOIN games g ON g.id = cg.game_id
                    WHERE cg.collection_id = c.id AND g.missing = 0 AND g.hidden = 0)
            FROM collections c ORDER BY c.sort_order, c.name COLLATE NOCASE";
        let Ok(mut stmt) = self.conn.prepare(sql) else { return Vec::new() };
        stmt.query_map([], |r| Ok(Collection { id: r.get(0)?, name: r.get(1)?, count: r.get::<_, i64>(2)? as usize }))
            .map(|rows| rows.flatten().collect())
            .unwrap_or_default()
    }

    pub fn create_collection(&self, name: &str) -> Result<i64, String> {
        self.conn
            .execute(
                "INSERT INTO collections (name, sort_order, created_at) VALUES (?1, (SELECT COALESCE(MAX(sort_order), 0) + 1 FROM collections), ?2)",
                params![name.trim(), paths::now_secs()],
            )
            .map_err(|e| e.to_string())?;
        Ok(self.conn.last_insert_rowid())
    }

    pub fn rename_collection(&self, id: i64, name: &str) -> Result<(), String> {
        self.conn
            .execute("UPDATE collections SET name = ?2 WHERE id = ?1", params![id, name.trim()])
            .map(|_| ())
            .map_err(|e| e.to_string())
    }

    /// Deletes a collection (its games stay in the library).
    pub fn delete_collection(&self, id: i64) -> Result<(), String> {
        self.conn.execute("DELETE FROM collections WHERE id = ?1", params![id]).map(|_| ()).map_err(|e| e.to_string())
    }

    pub fn set_in_collection(&self, collection: i64, game: i64, on: bool) {
        let _ = if on {
            self.conn.execute(
                "INSERT OR IGNORE INTO collection_games (collection_id, game_id, added_at) VALUES (?1, ?2, ?3)",
                params![collection, game, paths::now_secs()],
            )
        } else {
            self.conn.execute("DELETE FROM collection_games WHERE collection_id = ?1 AND game_id = ?2", params![collection, game])
        };
    }

    pub fn set_hidden(&self, id: i64, hidden: bool) {
        let _ = self.conn.execute("UPDATE games SET hidden = ?2 WHERE id = ?1", params![id, hidden as i64]);
    }

    /// Brings back every hidden game. Returns how many.
    pub fn unhide_all(&self) -> usize {
        self.conn.execute("UPDATE games SET hidden = 0 WHERE hidden = 1", []).unwrap_or(0)
    }

    /// Brings the library in line with what a store reports.
    ///
    /// * New games are added; known ones get their install state, folder,
    ///   size and launch details refreshed. Names you edited are kept.
    /// * The store's cover is used unless you picked your own.
    /// * "Last played" only ever moves forward.
    /// * Games the store no longer reports are marked missing (hidden from the
    ///   library but kept, with your edits, in case they come back). When the
    ///   owned list couldn't be fetched (`owned_known` false), games that were
    ///   only ever "owned, not installed" are left as they are.
    pub fn sync_provider(&self, provider: &str, found: &[DetectedGame], owned_known: bool) -> Result<SyncReport, String> {
        let err = |e: rusqlite::Error| e.to_string();
        let now = paths::now_secs();
        let tx = self.conn.unchecked_transaction().map_err(err)?;
        let mut report = SyncReport::default();

        // What's there now: store id → (row id, installed, missing).
        let mut existing: std::collections::HashMap<String, (i64, bool, bool)> = std::collections::HashMap::new();
        {
            let mut stmt = tx
                .prepare("SELECT provider_game_id, id, installed, missing FROM games WHERE provider = ?1")
                .map_err(err)?;
            let rows = stmt
                .query_map(params![provider], |r| Ok((r.get::<_, String>(0)?, (r.get(1)?, r.get::<_, i64>(2)? != 0, r.get::<_, i64>(3)? != 0))))
                .map_err(err)?;
            for row in rows.flatten() {
                existing.insert(row.0, row.1);
            }
        }

        for g in found {
            let dir = g.install_dir.as_ref().map(|d| d.to_string_lossy().into_owned());
            let size = g.install_size.map(|s| s as i64);
            let playtime = g.playtime_mins.map(|m| m * 60);
            let id = match existing.remove(&g.provider_game_id) {
                Some((id, _, _)) => {
                    tx.execute(
                        "UPDATE games SET installed = ?2, install_dir = COALESCE(?3, install_dir), install_size = COALESCE(?4, install_size),
                                          launch_json = ?5, last_seen_at = ?6, missing = 0,
                                          last_played = MAX(COALESCE(last_played, 0), COALESCE(?7, 0)),
                                          imported_playtime_s = COALESCE(?8, imported_playtime_s)
                         WHERE id = ?1",
                        params![id, g.installed as i64, dir, size, g.launch.to_string(), now, g.last_played, playtime],
                    )
                    .map_err(err)?;
                    tx.execute("UPDATE games SET last_played = NULL WHERE id = ?1 AND last_played = 0", params![id]).map_err(err)?;
                    id
                }
                None => {
                    tx.execute(
                        "INSERT INTO games (provider, provider_game_id, name, sort_name, installed, install_dir, install_size,
                                            launch_json, added_at, last_seen_at, last_played, imported_playtime_s)
                         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?9, ?10, ?11)",
                        params![
                            provider,
                            g.provider_game_id,
                            g.name,
                            sort_name(&g.name),
                            g.installed as i64,
                            dir,
                            size,
                            g.launch.to_string(),
                            now,
                            g.last_played,
                            playtime
                        ],
                    )
                    .map_err(err)?;
                    report.added += 1;
                    tx.last_insert_rowid()
                }
            };
            if let Some(cover) = &g.cover {
                tx.execute(
                    "INSERT INTO artwork (game_id, kind, source, file, user_locked) VALUES (?1, 'cover', ?2, ?3, 0)
                     ON CONFLICT (game_id, kind) DO UPDATE SET source = excluded.source, file = excluded.file
                     WHERE artwork.user_locked = 0",
                    params![id, provider, cover.to_string_lossy()],
                )
                .map_err(err)?;
            }
        }

        // Whatever is left wasn't reported this time.
        for (id, installed, missing) in existing.into_values() {
            if missing || (!owned_known && !installed) {
                continue;
            }
            tx.execute("UPDATE games SET missing = 1 WHERE id = ?1", params![id]).map_err(err)?;
            report.removed += 1;
        }
        tx.commit().map_err(err)?;
        Ok(report)
    }

    #[allow(dead_code)] // provider state, used from Stage 3
    pub fn kv_get(&self, key: &str) -> Option<String> {
        self.conn
            .query_row("SELECT value FROM kv WHERE key = ?1", params![key], |r| r.get(0))
            .optional()
            .ok()
            .flatten()
    }

    #[allow(dead_code)]
    pub fn kv_set(&self, key: &str, value: &str) {
        let _ = self.conn.execute(
            "INSERT INTO kv (key, value) VALUES (?1, ?2) ON CONFLICT (key) DO UPDATE SET value = excluded.value",
            params![key, value],
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn new_game(id: &str, name: &str) -> NewGame {
        NewGame {
            provider: "manual".into(),
            provider_game_id: id.into(),
            name: name.into(),
            installed: true,
            install_dir: None,
            launch: serde_json::json!({ "target": "C:\\Games\\x.exe" }),
        }
    }

    #[test]
    fn add_edit_cover_delete() {
        let db = Db::in_memory();
        let g = db.upsert_game(&new_game("a", "The Game")).unwrap();
        assert_eq!(g.sort_name, "game");
        assert_eq!(g.launch["target"], "C:\\Games\\x.exe");

        // The same provider id again updates instead of duplicating, and keeps the name.
        let again = db.upsert_game(&new_game("a", "Other name")).unwrap();
        assert_eq!(again.id, g.id);
        assert_eq!(again.name, "The Game");
        assert_eq!(db.load_games().len(), 1);

        let mut edited = again.clone();
        edited.name = "Renamed".into();
        edited.favourite = true;
        db.update_game(&edited).unwrap();
        db.set_cover(g.id, Some("cache\\art\\1\\cover.png")).unwrap();
        db.set_last_played(g.id, 42);
        let loaded = db.game(g.id).unwrap();
        assert_eq!(loaded.name, "Renamed");
        assert!(loaded.favourite);
        assert_eq!(loaded.cover.as_deref(), Some("cache\\art\\1\\cover.png"));
        assert_eq!(loaded.last_played, Some(42));

        db.set_cover(g.id, None).unwrap();
        assert_eq!(db.game(g.id).unwrap().cover, None);

        db.set_cover(g.id, Some("x.png")).unwrap();
        db.delete_game(g.id).unwrap();
        assert!(db.load_games().is_empty());
        // Artwork rows go with the game.
        let left: i64 = db.conn.query_row("SELECT COUNT(*) FROM artwork", [], |r| r.get(0)).unwrap();
        assert_eq!(left, 0);
    }

    #[test]
    fn store_sync() {
        let db = Db::in_memory();
        let found = |id: &str, installed: bool| DetectedGame {
            provider_game_id: id.into(),
            name: format!("Game {id}"),
            installed,
            last_played: Some(100),
            cover: Some(std::path::PathBuf::from(format!("C:\\steam\\{id}.jpg"))),
            ..Default::default()
        };
        let r = db.sync_provider("steam", &[found("1", true), found("2", false)], true).unwrap();
        assert_eq!(r, SyncReport { added: 2, removed: 0 });
        let g1 = db.load_games().into_iter().find(|g| g.provider_game_id == "1").unwrap();
        assert_eq!(g1.cover.as_deref(), Some("C:\\steam\\1.jpg"));
        assert_eq!(g1.last_played, Some(100));

        // Your edits survive a sync: name, chosen cover, later "last played".
        let mut edited = g1.clone();
        edited.name = "My name".into();
        db.update_game(&edited).unwrap();
        db.set_cover(g1.id, Some("mine.png")).unwrap();
        db.set_last_played(g1.id, 500);
        db.sync_provider("steam", &[found("1", true), found("2", false)], true).unwrap();
        let g1 = db.game(g1.id).unwrap();
        assert_eq!((g1.name.as_str(), g1.cover.as_deref(), g1.last_played), ("My name", Some("mine.png"), Some(500)));

        // Owned list unavailable: the owned-only game stays; uninstalled ones go missing.
        let r = db.sync_provider("steam", &[], false).unwrap();
        assert_eq!(r.removed, 1);
        assert_eq!(db.load_games().len(), 1);
        // It comes back (with its edits) when reported again.
        db.sync_provider("steam", &[found("1", true)], false).unwrap();
        assert_eq!(db.game(g1.id).unwrap().name, "My name");
        // Other providers aren't touched.
        db.upsert_game(&new_game("m", "Manual")).unwrap();
        db.sync_provider("steam", &[], true).unwrap();
        assert_eq!(db.load_games().len(), 1);
        assert_eq!(db.load_games()[0].provider, "manual");
    }

    #[test]
    fn details_edits_and_artwork() {
        let db = Db::in_memory();
        let g = db.upsert_game(&new_game("a", "Game")).unwrap();
        let fetched = Fetched {
            details: Details {
                description: "From Steam".into(),
                developer: "Dev".into(),
                genres: vec!["Indie".into(), "Action".into()],
                ..Default::default()
            },
            source: "steam".into(),
            source_id: "1".into(),
        };
        db.save_metadata(g.id, &fetched).unwrap();
        let loaded = db.game(g.id).unwrap();
        assert_eq!(loaded.details.description, "From Steam");
        assert_eq!(loaded.details.genres, vec!["Action", "Indie"]);
        assert!(loaded.meta_fetched_at.is_some());

        // Your edit wins, and survives a refresh.
        db.set_overrides(g.id, &[("developer", Some("Me".into())), ("genres", Some("RPG".into()))]).unwrap();
        db.save_metadata(g.id, &fetched).unwrap();
        let loaded = db.game(g.id).unwrap();
        assert_eq!(loaded.details.developer, "Me");
        assert_eq!(loaded.details.genres, vec!["RPG"]);
        assert_eq!(db.fetched_details(g.id).developer, "Dev");
        db.set_overrides(g.id, &[("developer", None)]).unwrap();
        assert_eq!(db.game(g.id).unwrap().details.developer, "Dev");

        // Found artwork fills gaps but never replaces (or brings back) what you chose.
        db.set_found_art(g.id, ArtKind::Hero, "hero.jpg", "steamgriddb").unwrap();
        assert_eq!(db.game(g.id).unwrap().hero.as_deref(), Some("hero.jpg"));
        db.set_user_art(g.id, ArtKind::Hero, None).unwrap();
        db.set_found_art(g.id, ArtKind::Hero, "other.jpg", "steamgriddb").unwrap();
        assert_eq!(db.game(g.id).unwrap().hero, None);
        db.set_user_art(g.id, ArtKind::Logo, Some("mine.png")).unwrap();
        db.set_found_art(g.id, ArtKind::Logo, "theirs.png", "steamgriddb").unwrap();
        assert_eq!(db.game(g.id).unwrap().logo.as_deref(), Some("mine.png"));

        db.mark_art_checked(g.id);
        assert!(db.game(g.id).unwrap().art_checked_at.is_some());
        db.reset_fetch_times();
        assert_eq!(db.game(g.id).unwrap().art_checked_at, None);
    }

    #[test]
    fn sessions_collections_favourites() {
        let db = Db::in_memory();
        let a = db.upsert_game(&new_game("a", "A")).unwrap();
        let b = db.upsert_game(&new_game("b", "B")).unwrap();
        assert!(!db.add_session(a.id, 100, 105), "under 10 s isn't play");
        assert!(db.add_session(a.id, 1000, 4600));
        assert!(db.add_session(a.id, 5000, 5600));
        let g = db.game(a.id).unwrap();
        assert_eq!((g.playtime_s, g.play_count), (4200, 2));
        assert_eq!(db.sessions_for(a.id, 1)[0].started_at, 5000);
        assert_eq!(db.sessions_since(4000).len(), 1);

        db.set_favourite(b.id, true);
        assert!(db.game(b.id).unwrap().favourite);

        let c = db.create_collection("  Co-op  ").unwrap();
        db.set_in_collection(c, a.id, true);
        db.set_in_collection(c, b.id, true);
        db.set_in_collection(c, b.id, true); // twice is fine
        assert_eq!(db.collections(), vec![Collection { id: c, name: "Co-op".into(), count: 2 }]);
        assert_eq!(db.game(a.id).unwrap().collections, vec![c]);
        db.set_in_collection(c, b.id, false);
        db.rename_collection(c, "Couch co-op").unwrap();
        assert_eq!(db.collections()[0].name, "Couch co-op");
        assert_eq!(db.collections()[0].count, 1);
        db.delete_collection(c).unwrap();
        assert!(db.collections().is_empty());
        assert!(db.game(a.id).unwrap().collections.is_empty(), "games stay, membership goes");
    }

    #[test]
    fn migrations_run_once() {
        let db = Db::in_memory();
        db.migrate().unwrap();
        let v: i64 = db.conn.pragma_query_value(None, "user_version", |r| r.get(0)).unwrap();
        assert_eq!(v, MIGRATIONS.len() as i64);
        db.kv_set("k", "1");
        db.kv_set("k", "2");
        assert_eq!(db.kv_get("k").as_deref(), Some("2"));
    }
}
