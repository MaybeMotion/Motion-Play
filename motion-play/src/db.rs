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

use crate::game::{sort_name, Game, NewGame};
use crate::paths;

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
];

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

    /// Every game that isn't marked missing, with its cover.
    pub fn load_games(&self) -> Vec<Game> {
        let sql = "
            SELECT g.id, g.provider, g.provider_game_id, g.name, g.sort_name, g.installed,
                   g.install_dir, g.launch_json, g.favourite, g.hidden, g.added_at, g.last_played,
                   a.file
            FROM games g
            LEFT JOIN artwork a ON a.game_id = g.id AND a.kind = 'cover'
            WHERE g.missing = 0";
        let Ok(mut stmt) = self.conn.prepare(sql) else { return Vec::new() };
        let rows = stmt.query_map([], |r| {
            let launch: String = r.get(7)?;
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
                cover: r.get(12)?,
            })
        });
        match rows {
            Ok(rows) => rows.flatten().collect(),
            Err(_) => Vec::new(),
        }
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
    pub fn set_cover(&self, id: i64, file: Option<&str>) -> Result<(), String> {
        let r = match file {
            Some(f) => self.conn.execute(
                "INSERT INTO artwork (game_id, kind, source, file, user_locked) VALUES (?1, 'cover', 'user', ?2, 1)
                 ON CONFLICT (game_id, kind) DO UPDATE SET source = 'user', file = excluded.file, user_locked = 1",
                params![id, f],
            ),
            None => self.conn.execute("DELETE FROM artwork WHERE game_id = ?1 AND kind = 'cover'", params![id]),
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

    #[allow(dead_code)] // used by the store providers from Stage 2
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
