//! Epic Games.
//!
//! * Installed games: the Epic Games Launcher writes one JSON manifest per
//!   install to `<AppDataPath>\Manifests\*.item`, where AppDataPath comes from
//!   `HKLM\SOFTWARE\WOW6432Node\Epic Games\EpicGamesLauncher` (normally
//!   `C:\ProgramData\Epic\EpicGamesLauncher\Data\`).
//! * Each manifest has DisplayName, AppName, CatalogNamespace, CatalogItemId,
//!   InstallLocation, LaunchExecutable and InstallSize. DLC and engine
//!   installs are skipped (MainGameAppName differs, or no "games" category).
//! * Launching goes through the launcher (so sign-in, cloud saves and
//!   overlays work): `com.epicgames.launcher://apps/<namespace>%3A<catalog id>%3A<app name>?action=launch&silent=true`.
//! * Epic has no public API for owned games; that needs signing in to Epic,
//!   which is the optional Heroic-style stage we'll discuss before building.

use std::path::{Path, PathBuf};

use serde::Deserialize;

use super::{Availability, Caps, DetectedGame, LaunchPlan, LibraryProvider, ScanCtx};
use crate::game::Game;
use crate::registry::{self, Hive};

pub const ID: &str = "epic";

pub struct Epic;

/// The fields MotionPlay reads from a `.item` manifest.
#[derive(Debug, Default, Deserialize)]
#[serde(default, rename_all = "PascalCase")]
struct Item {
    display_name: String,
    app_name: String,
    catalog_namespace: String,
    catalog_item_id: String,
    install_location: String,
    launch_executable: String,
    install_size: u64,
    main_game_app_name: String,
    app_categories: Vec<String>,
    #[serde(rename = "bIsIncompleteInstall")]
    incomplete: bool,
}

/// `...\EpicGamesLauncher\Data\Manifests`, if the launcher is installed.
fn manifests_dir() -> Option<PathBuf> {
    let from_registry = registry::get_string(Hive::LocalMachine, "SOFTWARE\\WOW6432Node\\Epic Games\\EpicGamesLauncher", "AppDataPath")
        .map(|p| PathBuf::from(p).join("Manifests"));
    let default = PathBuf::from("C:\\ProgramData\\Epic\\EpicGamesLauncher\\Data\\Manifests");
    from_registry.into_iter().chain(std::iter::once(default)).find(|p| p.is_dir())
}

fn read_item(path: &Path) -> Option<DetectedGame> {
    let bytes = std::fs::read(path).ok()?;
    let bytes = bytes.strip_prefix(&[0xEF, 0xBB, 0xBF]).unwrap_or(&bytes);
    let item: Item = serde_json::from_slice(bytes).ok()?;
    if item.app_name.is_empty() || item.display_name.trim().is_empty() {
        return None;
    }
    // DLC points at its main game; engine/plugin installs aren't games.
    if !item.main_game_app_name.is_empty() && item.main_game_app_name != item.app_name {
        return None;
    }
    if !item.app_categories.is_empty() && !item.app_categories.iter().any(|c| c.eq_ignore_ascii_case("games")) {
        return None;
    }
    let dir = PathBuf::from(&item.install_location);
    let exe = (!item.launch_executable.is_empty()).then(|| dir.join(&item.launch_executable));
    Some(DetectedGame {
        provider_game_id: item.app_name.clone(),
        name: item.display_name.trim().to_string(),
        installed: !item.incomplete && dir.is_dir(),
        install_size: (item.install_size > 0).then_some(item.install_size),
        install_dir: (!item.install_location.is_empty()).then_some(dir),
        launch: serde_json::json!({
            "app_name": item.app_name,
            "namespace": item.catalog_namespace,
            "catalog_item_id": item.catalog_item_id,
            "exe": exe.map(|e| e.to_string_lossy().into_owned()),
        }),
        ..Default::default()
    })
}

/// The launcher link that starts a game.
fn launch_uri(game: &Game) -> Result<String, String> {
    let get = |k: &str| game.launch.get(k).and_then(|v| v.as_str()).unwrap_or_default().to_string();
    let app = if get("app_name").is_empty() { game.provider_game_id.clone() } else { get("app_name") };
    if app.is_empty() {
        return Err(format!("{} has no Epic app name.", game.name));
    }
    let (ns, cat) = (get("namespace"), get("catalog_item_id"));
    let id = if ns.is_empty() || cat.is_empty() { app } else { format!("{ns}%3A{cat}%3A{app}") };
    Ok(format!("com.epicgames.launcher://apps/{id}?action=launch&silent=true"))
}

impl LibraryProvider for Epic {
    fn id(&self) -> &'static str {
        ID
    }

    fn display_name(&self) -> &'static str {
        "Epic Games"
    }

    fn capabilities(&self) -> Caps {
        Caps::default()
    }

    fn availability(&self) -> Availability {
        match manifests_dir() {
            Some(_) => Availability::Ready,
            None => Availability::NotInstalled,
        }
    }

    fn scan_installed(&self, _ctx: &ScanCtx) -> Result<Vec<DetectedGame>, String> {
        let Some(dir) = manifests_dir() else { return Ok(Vec::new()) };
        let entries = std::fs::read_dir(&dir).map_err(|e| format!("Couldn't read Epic's game list: {e}"))?;
        let mut games: Vec<DetectedGame> = Vec::new();
        for e in entries.flatten() {
            let p = e.path();
            if p.extension().is_some_and(|x| x.eq_ignore_ascii_case("item")) {
                if let Some(g) = read_item(&p) {
                    if !games.iter().any(|x| x.provider_game_id == g.provider_game_id) {
                        games.push(g);
                    }
                }
            }
        }
        Ok(games)
    }

    fn launch(&self, game: &Game) -> Result<LaunchPlan, String> {
        if manifests_dir().is_none() {
            return Err("The Epic Games Launcher isn't installed on this PC, so its games can't be started.".into());
        }
        Ok(LaunchPlan::Shell { target: launch_uri(game)?, args: String::new(), cwd: None })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn game_with(launch: serde_json::Value) -> Game {
        Game {
            id: 1,
            provider: ID.into(),
            provider_game_id: "Turaco".into(),
            name: "Test".into(),
            sort_name: "test".into(),
            installed: true,
            install_dir: None,
            launch,
            favourite: false,
            hidden: false,
            added_at: 0,
            last_played: None,
            cover: None,
            hero: None,
            logo: None,
            icon: None,
            details: Default::default(),
            overrides: Default::default(),
            meta_fetched_at: None,
            art_checked_at: None,
            install_size: None,
            imported_playtime_s: 0,
            playtime_s: 0,
            play_count: 0,
            collections: Vec::new(),
        }
    }

    #[test]
    fn launch_links() {
        let g = game_with(serde_json::json!({ "app_name": "Fortnite", "namespace": "fn", "catalog_item_id": "4fe75bbc5a674f4f9b356b5c90567da5" }));
        assert_eq!(
            launch_uri(&g).unwrap(),
            "com.epicgames.launcher://apps/fn%3A4fe75bbc5a674f4f9b356b5c90567da5%3AFortnite?action=launch&silent=true"
        );
        let g = game_with(serde_json::json!({}));
        assert_eq!(launch_uri(&g).unwrap(), "com.epicgames.launcher://apps/Turaco?action=launch&silent=true");
    }

    #[test]
    fn manifests() {
        let dir = std::env::temp_dir().join(format!("motionplay-epic-test-{}", std::process::id()));
        let game_dir = dir.join("Turaco");
        std::fs::create_dir_all(&game_dir).unwrap();
        let item = |extra: &str| {
            format!(
                "{{ \"DisplayName\": \"Turaco Game\", \"AppName\": \"Turaco\", \"CatalogNamespace\": \"ns\", \"CatalogItemId\": \"cat\", \"InstallLocation\": \"{}\", \"LaunchExecutable\": \"Bin/Game.exe\", \"InstallSize\": 1234, \"AppCategories\": [\"public\", \"games\", \"applications\"] {extra} }}",
                game_dir.display().to_string().replace('\\', "\\\\")
            )
        };
        let f = dir.join("a.item");
        std::fs::write(&f, item("")).unwrap();
        let g = read_item(&f).unwrap();
        assert_eq!(g.name, "Turaco Game");
        assert!(g.installed);
        assert_eq!(g.install_size, Some(1234));
        assert_eq!(g.launch["namespace"], "ns");
        assert!(g.launch["exe"].as_str().unwrap().ends_with("Game.exe"));

        std::fs::write(&f, item(", \"MainGameAppName\": \"Other\"")).unwrap();
        assert!(read_item(&f).is_none(), "DLC is skipped");
        std::fs::write(&f, "not json").unwrap();
        assert!(read_item(&f).is_none());
        let _ = std::fs::remove_dir_all(dir);
    }
}
