//! Steam.
//!
//! * Where Steam is: `HKCU\Software\Valve\Steam\SteamPath` (else the 32-bit
//!   HKLM key, else the default folder).
//! * Game libraries: `<Steam>\steamapps\libraryfolders.vdf` lists every
//!   library folder (one per drive); each installed game has
//!   `<library>\steamapps\appmanifest_<appid>.acf` and lives in
//!   `<library>\steamapps\common\<installdir>`.
//! * Covers: Steam keeps them at `<Steam>\appcache\librarycache\<appid>\library_600x900.jpg`
//!   (older Steam: `librarycache\<appid>_library_600x900.jpg`).
//! * Launch / install / uninstall go through Steam: `steam://rungameid/<id>`,
//!   `steam://install/<id>`, `steam://uninstall/<id>`.
//! * Owned (not installed) games, optional: the Steam Web API's
//!   `IPlayerService/GetOwnedGames` with your own key. Your profile's game
//!   details must be public for it to answer.

use std::path::{Path, PathBuf};

use super::vdf::{self, Vdf};
use super::{Availability, Caps, DetectedGame, LaunchPlan, LibraryProvider, ScanCtx};
use crate::game::Game;
use crate::registry::{self, Hive};

pub const ID: &str = "steam";

pub struct Steam;

/// Steam's own tools that aren't games.
fn is_tool(app_id: u32, name: &str) -> bool {
    const TOOL_IDS: [u32; 6] = [228980, 1070560, 1391110, 1628350, 1493710, 2180100];
    let lower = name.to_lowercase();
    TOOL_IDS.contains(&app_id)
        || lower.contains("redistributable")
        || lower.starts_with("proton ")
        || lower.starts_with("steam linux runtime")
        || lower.starts_with("steamworks ")
}

/// The Steam folder, if Steam is installed.
pub fn steam_dir() -> Option<PathBuf> {
    let candidates = [
        registry::get_string(Hive::CurrentUser, "Software\\Valve\\Steam", "SteamPath"),
        registry::get_string(Hive::LocalMachine, "SOFTWARE\\WOW6432Node\\Valve\\Steam", "InstallPath"),
        Some("C:\\Program Files (x86)\\Steam".to_string()),
    ];
    candidates
        .into_iter()
        .flatten()
        .map(|p| PathBuf::from(p.replace('/', "\\")))
        .find(|p| p.join("steamapps").is_dir())
}

/// Every library folder (the Steam folder itself first).
fn libraries(steam: &Path) -> Vec<PathBuf> {
    let mut out = vec![steam.to_path_buf()];
    let file = steam.join("steamapps").join("libraryfolders.vdf");
    if let Ok(text) = std::fs::read_to_string(file) {
        let v = vdf::parse(&text);
        if let Some(folders) = v.get("libraryfolders") {
            for (key, entry) in folders.entries() {
                if !key.chars().all(|c| c.is_ascii_digit()) {
                    continue; // "contentstatsid" and the like
                }
                // New format: an object with "path"; old format: the path itself.
                let path = match entry {
                    Vdf::Obj(_) => entry.str("path").map(str::to_string),
                    Vdf::Str(s) => Some(s.clone()),
                };
                if let Some(p) = path.map(PathBuf::from) {
                    if !out.iter().any(|o| same_path(o, &p)) {
                        out.push(p);
                    }
                }
            }
        }
    }
    out
}

fn same_path(a: &Path, b: &Path) -> bool {
    a.to_string_lossy().trim_end_matches('\\').eq_ignore_ascii_case(b.to_string_lossy().trim_end_matches('\\'))
}

/// Reads one appmanifest file.
fn read_manifest(path: &Path, library: &Path, steam: &Path) -> Option<DetectedGame> {
    let text = std::fs::read_to_string(path).ok()?;
    let v = vdf::parse(&text);
    let app = v.get("AppState")?;
    let id: u32 = app.str("appid")?.trim().parse().ok()?;
    let name = app.str("name").unwrap_or_default().trim().to_string();
    if name.is_empty() || is_tool(id, &name) {
        return None;
    }
    // StateFlags bit 4 = fully installed (updating games keep it too).
    let flags = app.num("StateFlags").unwrap_or(0);
    let install_dir = app.str("installdir").map(|d| library.join("steamapps").join("common").join(d));
    Some(DetectedGame {
        provider_game_id: id.to_string(),
        name,
        installed: flags & 4 != 0,
        install_dir,
        install_size: app.num("SizeOnDisk").map(|s| s.max(0) as u64),
        launch: serde_json::json!({ "appid": id }),
        last_played: app.num("LastPlayed").filter(|t| *t > 0),
        playtime_mins: None,
        cover: cover_for(steam, id),
    })
}

/// Steam's own cached cover for a game, if it has one on disk.
fn cover_for(steam: &Path, id: u32) -> Option<PathBuf> {
    cached_art(steam, id, &["library_600x900.jpg", "library_capsule.jpg"])
}

/// A picture from Steam's library cache. Steam has used three layouts:
/// `<id>\<file>`, a hashed subfolder `<id>\<hash>\<file>` (current), and
/// `<id>_<file>` (old). `names` are tried in order of preference.
pub fn cached_art(steam: &Path, id: u32, names: &[&str]) -> Option<PathBuf> {
    let cache = steam.join("appcache").join("librarycache");
    let dir = cache.join(id.to_string());
    for name in names {
        let direct = dir.join(name);
        if direct.is_file() {
            return Some(direct);
        }
        // The newest copy in a hashed subfolder.
        let hashed = std::fs::read_dir(&dir).ok().and_then(|entries| {
            entries
                .flatten()
                .map(|e| e.path().join(name))
                .filter_map(|p| std::fs::metadata(&p).and_then(|m| m.modified()).ok().map(|t| (t, p)))
                .max_by_key(|(t, _)| *t)
                .map(|(_, p)| p)
        });
        if hashed.is_some() {
            return hashed;
        }
        let old = cache.join(format!("{id}_{name}"));
        if old.is_file() {
            return Some(old);
        }
    }
    None
}

/// The SteamID64 of the account last signed in to Steam on this PC.
pub fn signed_in_account(steam: &Path) -> Option<String> {
    let text = std::fs::read_to_string(steam.join("config").join("loginusers.vdf")).ok()?;
    let v = vdf::parse(&text);
    let users = v.get("users")?.entries();
    users
        .iter()
        .find(|(_, u)| u.str("MostRecent") == Some("1"))
        .or(users.first())
        .map(|(id, _)| id.clone())
        .filter(|id| id.len() == 17 && id.chars().all(|c| c.is_ascii_digit()))
}

fn app_id(game: &Game) -> Result<u32, String> {
    game.launch
        .get("appid")
        .and_then(|v| v.as_u64())
        .map(|v| v as u32)
        .or_else(|| game.provider_game_id.parse().ok())
        .ok_or_else(|| format!("{} has no Steam app id.", game.name))
}

impl LibraryProvider for Steam {
    fn id(&self) -> &'static str {
        ID
    }

    fn display_name(&self) -> &'static str {
        "Steam"
    }

    fn capabilities(&self) -> Caps {
        Caps { owned_library: true, install: true, uninstall: true, store_page: true }
    }

    fn availability(&self) -> Availability {
        match steam_dir() {
            Some(_) => Availability::Ready,
            None => Availability::NotInstalled,
        }
    }

    fn scan_installed(&self, _ctx: &ScanCtx) -> Result<Vec<DetectedGame>, String> {
        let Some(steam) = steam_dir() else { return Ok(Vec::new()) };
        let mut games: Vec<DetectedGame> = Vec::new();
        for lib in libraries(&steam) {
            // A library on a drive that's unplugged right now: skip it quietly.
            let Ok(entries) = std::fs::read_dir(lib.join("steamapps")) else { continue };
            for e in entries.flatten() {
                let name = e.file_name().to_string_lossy().to_lowercase();
                if !(name.starts_with("appmanifest_") && name.ends_with(".acf")) {
                    continue;
                }
                if let Some(g) = read_manifest(&e.path(), &lib, &steam) {
                    if !games.iter().any(|x| x.provider_game_id == g.provider_game_id) {
                        games.push(g);
                    }
                }
            }
        }
        Ok(games)
    }

    fn list_owned(&self, ctx: &ScanCtx) -> Result<Option<Vec<DetectedGame>>, String> {
        let key = ctx.steam_api_key.trim();
        if key.is_empty() {
            return Ok(None);
        }
        let steam = steam_dir();
        let account = match ctx.steam_id.trim() {
            "" => steam.as_deref().and_then(signed_in_account),
            id => Some(id.to_string()),
        };
        let Some(account) = account else {
            return Err("No Steam account found. Sign in to Steam once, or enter your SteamID64 in Settings.".into());
        };
        let url = format!(
            "https://api.steampowered.com/IPlayerService/GetOwnedGames/v1/?key={key}&steamid={account}&include_appinfo=1&include_played_free_games=1&format=json"
        );
        let json = crate::net::get_json(&url).map_err(|e| format!("Steam Web API: {e}"))?;
        let Some(list) = json.pointer("/response/games").and_then(|g| g.as_array()) else {
            // An empty reply usually means the profile's game details are private.
            return Err("Steam returned no games. Make sure your profile's game details are public.".into());
        };
        let mut games = Vec::new();
        for g in list {
            let Some(id) = g.get("appid").and_then(|v| v.as_u64()).map(|v| v as u32) else { continue };
            let name = g.get("name").and_then(|v| v.as_str()).unwrap_or_default().trim().to_string();
            if name.is_empty() || is_tool(id, &name) {
                continue;
            }
            games.push(DetectedGame {
                provider_game_id: id.to_string(),
                name,
                installed: false,
                launch: serde_json::json!({ "appid": id }),
                last_played: g.get("rtime_last_played").and_then(|v| v.as_i64()).filter(|t| *t > 0),
                playtime_mins: g.get("playtime_forever").and_then(|v| v.as_i64()),
                cover: steam.as_deref().and_then(|s| cover_for(s, id)),
                ..Default::default()
            });
        }
        Ok(Some(games))
    }

    fn launch(&self, game: &Game) -> Result<LaunchPlan, String> {
        if steam_dir().is_none() {
            return Err("Steam isn't installed on this PC, so its games can't be started.".into());
        }
        Ok(LaunchPlan::Shell { target: format!("steam://rungameid/{}", app_id(game)?), args: String::new(), cwd: None })
    }

    fn store_page(&self, game: &Game) -> Option<String> {
        app_id(game).ok().map(|id| format!("https://store.steampowered.com/app/{id}/"))
    }

    fn install(&self, game: &Game) -> Result<(), String> {
        super::open_link(&format!("steam://install/{}", app_id(game)?))
    }

    fn uninstall(&self, game: &Game) -> Result<(), String> {
        super::open_link(&format!("steam://uninstall/{}", app_id(game)?))
    }

    fn icon_file(&self, _game: &Game) -> Option<PathBuf> {
        None // Steam games use Steam's cover art instead
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn manifests_and_libraries() {
        let dir = std::env::temp_dir().join(format!("motionplay-steam-test-{}", std::process::id()));
        let apps = dir.join("steamapps");
        std::fs::create_dir_all(&apps).unwrap();
        std::fs::write(
            apps.join("libraryfolders.vdf"),
            format!("\"libraryfolders\" {{ \"0\" {{ \"path\" \"{}\" }} \"1\" {{ \"path\" \"E:\\\\Games\" }} }}", dir.display().to_string().replace('\\', "\\\\")),
        )
        .unwrap();
        let libs = libraries(&dir);
        assert_eq!(libs.len(), 2, "{libs:?}");
        assert_eq!(libs[1], PathBuf::from("E:\\Games"));

        let m = apps.join("appmanifest_632360.acf");
        std::fs::write(&m, "\"AppState\" { \"appid\" \"632360\" \"name\" \"Risk of Rain 2\" \"StateFlags\" \"4\" \"installdir\" \"Risk of Rain 2\" \"SizeOnDisk\" \"100\" \"LastPlayed\" \"1700000000\" }").unwrap();
        let g = read_manifest(&m, &dir, &dir).unwrap();
        assert_eq!(g.provider_game_id, "632360");
        assert!(g.installed);
        assert_eq!(g.install_dir, Some(dir.join("steamapps\\common\\Risk of Rain 2")));
        assert_eq!(g.last_played, Some(1_700_000_000));
        assert_eq!(g.launch["appid"], 632360);

        // Covers: the current hashed-folder layout.
        assert_eq!(cover_for(&dir, 632360), None);
        let hashed = dir.join("appcache\\librarycache\\632360\\3eeb99");
        std::fs::create_dir_all(&hashed).unwrap();
        std::fs::write(hashed.join("library_capsule.jpg"), b"x").unwrap();
        assert_eq!(cover_for(&dir, 632360), Some(hashed.join("library_capsule.jpg")));

        let redist = apps.join("appmanifest_228980.acf");
        std::fs::write(&redist, "\"AppState\" { \"appid\" \"228980\" \"name\" \"Steamworks Common Redistributables\" \"StateFlags\" \"4\" }").unwrap();
        assert!(read_manifest(&redist, &dir, &dir).is_none());
        let _ = std::fs::remove_dir_all(dir);
    }
}
