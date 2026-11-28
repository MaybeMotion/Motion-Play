//! Where MotionPlay keeps things.
//!
//! | What                         | Where                                            |
//! |------------------------------|--------------------------------------------------|
//! | Settings                     | `%APPDATA%\Motion\MotionPlay\settings.toml`      |
//! | Library database             | `%APPDATA%\Motion\MotionPlay\library.db`         |
//! | Artwork you picked / fetched | `%APPDATA%\Motion\MotionPlay\cache\art\<game>\`  |
//! | Shared themes (all apps)     | `%APPDATA%\Motion\themes\`                       |
//! | Shared look (all apps)       | `%APPDATA%\Motion\suite.toml`                    |
//!
//! `MOTIONPLAY_DATA_DIR` moves everything of MotionPlay's own somewhere else
//! (used for testing, so a test copy never touches the real library).

use std::path::{Path, PathBuf};

/// `%APPDATA%\Motion\MotionPlay`
pub fn data_dir() -> PathBuf {
    if let Some(dir) = std::env::var_os("MOTIONPLAY_DATA_DIR") {
        return PathBuf::from(dir);
    }
    let base = std::env::var_os("APPDATA").map(PathBuf::from).unwrap_or_else(|| PathBuf::from("."));
    base.join("Motion").join("MotionPlay")
}

pub fn settings_file() -> PathBuf {
    data_dir().join("settings.toml")
}

pub fn database_file() -> PathBuf {
    data_dir().join("library.db")
}

pub fn cache_dir() -> PathBuf {
    data_dir().join("cache")
}

/// Artwork for one game: `cache\art\<game id>\`.
pub fn art_dir(game_id: i64) -> PathBuf {
    cache_dir().join("art").join(game_id.to_string())
}

/// Turns a path stored in the database (relative to the data folder) into a full path.
pub fn resolve(stored: &str) -> PathBuf {
    let p = Path::new(stored);
    if p.is_absolute() {
        p.to_path_buf()
    } else {
        data_dir().join(p)
    }
}

/// The opposite of `resolve`: paths inside the data folder are stored relative
/// to it, so the whole folder can be moved or backed up.
pub fn to_stored(path: &Path) -> String {
    match path.strip_prefix(data_dir()) {
        Ok(rel) => rel.to_string_lossy().into_owned(),
        Err(_) => path.to_string_lossy().into_owned(),
    }
}

/// Writes a file so it's never left half-written: write a temporary copy, then swap it in.
pub fn write_atomic(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let tmp = path.with_extension("tmp");
    std::fs::write(&tmp, bytes)?;
    std::fs::rename(&tmp, path)
}

/// Seconds since 1970 (what the database stores for dates).
pub fn now_secs() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}
