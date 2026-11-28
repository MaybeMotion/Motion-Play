//! Ubisoft Connect.
//!
//! * The launcher: `HKLM\SOFTWARE\WOW6432Node\Ubisoft\Launcher\InstallDir` (+ `upc.exe`).
//! * Installed games: sub-keys of `...\Ubisoft\Launcher\Installs` (the key's
//!   name is the game's id), each with `InstallDir`. The name comes from
//!   Windows' installed-programs entry "Uplay Install <id>".
//! * Launch / install / uninstall go through Ubisoft Connect:
//!   `uplay://launch/<id>/0`, `uplay://install/<id>`, `uplay://uninstall/<id>`.

use std::path::PathBuf;

use super::{Availability, Caps, DetectedGame, LaunchPlan, LibraryProvider, ScanCtx};
use crate::game::Game;
use crate::registry::{self, Hive};

pub const ID: &str = "ubisoft";
const LAUNCHER_KEY: &str = "SOFTWARE\\WOW6432Node\\Ubisoft\\Launcher";

pub struct Ubisoft;

fn launcher_dir() -> Option<PathBuf> {
    registry::get_string(Hive::LocalMachine, LAUNCHER_KEY, "InstallDir").map(PathBuf::from).filter(|p| p.join("upc.exe").is_file())
}

impl LibraryProvider for Ubisoft {
    fn id(&self) -> &'static str {
        ID
    }

    fn display_name(&self) -> &'static str {
        "Ubisoft Connect"
    }

    fn capabilities(&self) -> Caps {
        Caps { install: true, uninstall: true, ..Default::default() }
    }

    fn availability(&self) -> Availability {
        if launcher_dir().is_some() {
            Availability::Ready
        } else {
            Availability::NotInstalled
        }
    }

    fn scan_installed(&self, _ctx: &ScanCtx) -> Result<Vec<DetectedGame>, String> {
        let installs = format!("{LAUNCHER_KEY}\\Installs");
        let ids = registry::subkeys(Hive::LocalMachine, &installs);
        if ids.is_empty() {
            return Ok(Vec::new());
        }
        let programs = registry::installed_programs();
        let mut games = Vec::new();
        for id in ids {
            let Some(dir) = registry::get_string(Hive::LocalMachine, &format!("{installs}\\{id}"), "InstallDir") else { continue };
            let dir = PathBuf::from(dir.replace('/', "\\"));
            let entry = programs.iter().find(|p| p.key.eq_ignore_ascii_case(&format!("Uplay Install {id}")));
            let name = entry
                .map(|p| p.display_name.clone())
                .filter(|n| !n.trim().is_empty())
                .or_else(|| dir.file_name().map(|n| n.to_string_lossy().into_owned()))
                .unwrap_or_default();
            if name.trim().is_empty() {
                continue;
            }
            let exe = entry.map(|p| registry::icon_path(&p.display_icon)).filter(|e| e.to_lowercase().ends_with(".exe"));
            games.push(DetectedGame {
                provider_game_id: id.clone(),
                name: name.trim().to_string(),
                installed: dir.is_dir(),
                install_dir: Some(dir),
                launch: serde_json::json!({ "id": id, "exe": exe }),
                ..Default::default()
            });
        }
        Ok(games)
    }

    fn launch(&self, game: &Game) -> Result<LaunchPlan, String> {
        if launcher_dir().is_none() {
            return Err("Ubisoft Connect isn't installed on this PC, so its games can't be started.".into());
        }
        Ok(LaunchPlan::Shell { target: format!("uplay://launch/{}/0", game.provider_game_id), args: String::new(), cwd: None })
    }

    fn install(&self, game: &Game) -> Result<(), String> {
        super::open_link(&format!("uplay://install/{}", game.provider_game_id))
    }

    fn uninstall(&self, game: &Game) -> Result<(), String> {
        super::open_link(&format!("uplay://uninstall/{}", game.provider_game_id))
    }
}
