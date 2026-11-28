//! GOG (with or without GOG Galaxy).
//!
//! * Installed games: every sub-key of `HKLM\SOFTWARE\WOW6432Node\GOG.com\Games`
//!   is one game (the key's name is its GOG id), with `gameName`, `path`,
//!   `exe`, `launchParam` and `workingDir`. Standalone installers and Galaxy
//!   write the same keys. DLC has a non-empty `dependsOn` and is skipped.
//! * GOG Galaxy: `HKLM\SOFTWARE\WOW6432Node\GOG.com\GalaxyClient\paths\client`
//!   + `...\GalaxyClient\clientExecutable`.
//! * Launch: straight from the game's own exe (GOG games are DRM-free), or
//!   through Galaxy (cloud saves, achievements) with
//!   `GalaxyClient.exe /command=runGame /gameId=<id> /path="<folder>"`.
//! * Uninstall: the game's own uninstaller (`unins000.exe`, from GOG's installers).

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};

use super::{Availability, Caps, DetectedGame, LaunchPlan, LibraryProvider, ScanCtx};
use crate::game::Game;
use crate::registry::{self, Hive};

pub const ID: &str = "gog";
const GAMES_KEY: &str = "SOFTWARE\\WOW6432Node\\GOG.com\\Games";

/// Start games through GOG Galaxy when it's installed (Settings › Stores).
pub static USE_GALAXY: AtomicBool = AtomicBool::new(true);

pub struct Gog;

/// GOG Galaxy's exe, if installed.
pub fn galaxy_exe() -> Option<PathBuf> {
    let dir = registry::get_string(Hive::LocalMachine, "SOFTWARE\\WOW6432Node\\GOG.com\\GalaxyClient\\paths", "client")?;
    let exe = registry::get_string(Hive::LocalMachine, "SOFTWARE\\WOW6432Node\\GOG.com\\GalaxyClient", "clientExecutable")
        .unwrap_or_else(|| "GalaxyClient.exe".to_string());
    Some(PathBuf::from(dir).join(exe)).filter(|p| p.is_file())
}

fn str_of(game: &Game, key: &str) -> String {
    game.launch.get(key).and_then(|v| v.as_str()).unwrap_or_default().to_string()
}

impl LibraryProvider for Gog {
    fn id(&self) -> &'static str {
        ID
    }

    fn display_name(&self) -> &'static str {
        "GOG"
    }

    fn capabilities(&self) -> Caps {
        Caps { uninstall: true, store_page: galaxy_exe().is_some(), ..Default::default() }
    }

    fn availability(&self) -> Availability {
        if galaxy_exe().is_some() || !registry::subkeys(Hive::LocalMachine, GAMES_KEY).is_empty() {
            Availability::Ready
        } else {
            Availability::NotInstalled
        }
    }

    fn scan_installed(&self, _ctx: &ScanCtx) -> Result<Vec<DetectedGame>, String> {
        let mut games = Vec::new();
        for id in registry::subkeys(Hive::LocalMachine, GAMES_KEY) {
            let key = format!("{GAMES_KEY}\\{id}");
            let get = |v: &str| registry::get_string(Hive::LocalMachine, &key, v).unwrap_or_default();
            let name = get("gameName");
            if name.trim().is_empty() || !get("dependsOn").trim().is_empty() {
                continue;
            }
            let dir = PathBuf::from(get("path"));
            let exe = get("exe");
            games.push(DetectedGame {
                provider_game_id: id.clone(),
                name: name.trim().to_string(),
                installed: dir.is_dir(),
                install_dir: Some(dir.clone()),
                launch: serde_json::json!({
                    "exe": exe,
                    "args": get("launchParam"),
                    "cwd": get("workingDir"),
                    "path": dir.to_string_lossy(),
                }),
                ..Default::default()
            });
        }
        Ok(games)
    }

    fn launch(&self, game: &Game) -> Result<LaunchPlan, String> {
        let dir = str_of(game, "path");
        if USE_GALAXY.load(Ordering::Relaxed) {
            if let Some(galaxy) = galaxy_exe() {
                return Ok(LaunchPlan::Exe {
                    args: format!("/command=runGame /gameId={} /path=\"{}\"", game.provider_game_id, dir),
                    cwd: galaxy.parent().map(Path::to_path_buf),
                    path: galaxy,
                });
            }
        }
        let exe = PathBuf::from(str_of(game, "exe"));
        if !exe.is_file() {
            return Err(format!("Can't find {}'s game file. Reinstall it or repair it in GOG.", game.name));
        }
        let cwd = Some(str_of(game, "cwd")).filter(|c| !c.is_empty()).map(PathBuf::from);
        Ok(LaunchPlan::Exe { path: exe, args: str_of(game, "args"), cwd })
    }

    fn store_page(&self, game: &Game) -> Option<String> {
        galaxy_exe().map(|_| format!("goggalaxy://openGameView/{}", game.provider_game_id))
    }

    fn uninstall(&self, game: &Game) -> Result<(), String> {
        let uninstaller = Path::new(&str_of(game, "path")).join("unins000.exe");
        if !uninstaller.is_file() {
            return Err(format!("Couldn't find {}'s uninstaller. Uninstall it from GOG Galaxy or Windows Settings.", game.name));
        }
        super::open_link(&uninstaller.to_string_lossy())
    }
}
