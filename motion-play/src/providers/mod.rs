//! Library providers: one per store or source of games.
//!
//! Every store (Steam, Epic, GOG, ...) is a module behind [`LibraryProvider`],
//! so adding a store never touches the rest of the app: write the module and
//! add it to [`all`]. Providers run on background threads (scans can read lots
//! of files or call web APIs) and must never panic on a missing or moved
//! install: they report it through [`Availability`] or an `Err` instead.

pub mod battlenet;
pub mod ea;
pub mod epic;
pub mod folders;
pub mod gog;
pub mod manual;
pub mod riot;
pub mod steam;
pub mod ubisoft;
pub mod vdf;
pub mod xbox;

use std::path::PathBuf;
use std::sync::atomic::AtomicBool;
use std::sync::Arc;

use crate::game::Game;

/// What a provider can do beyond finding and launching games.
#[derive(Clone, Copy, Debug, Default)]
#[allow(dead_code)] // owned_library / install are read by the game page (Stage 5)
pub struct Caps {
    /// Can list games you own but haven't installed (e.g. Steam Web API).
    pub owned_library: bool,
    /// Can start an install (by handing over to the store's client).
    pub install: bool,
    /// Can uninstall through the store's client.
    pub uninstall: bool,
    /// Has a store page to open.
    pub store_page: bool,
}

/// Whether a provider's client is there to use.
#[derive(Clone, Debug, PartialEq)]
pub enum Availability {
    Ready,
    /// The store's client isn't installed (its games can't be found or launched).
    NotInstalled,
    /// Found but unusable right now, and why (e.g. "library file moved").
    #[allow(dead_code)] // for the Stage 4 stores
    Problem(String),
}

/// Passed to scans: settings they need, and a flag to cancel a long scan.
#[derive(Clone, Default)]
pub struct ScanCtx {
    #[allow(dead_code)] // checked by long scans (owned libraries, folder scans)
    pub cancel: Arc<AtomicBool>,
    pub steam_api_key: String,
    /// Steam account (SteamID64); empty = the account last signed in to Steam here.
    pub steam_id: String,
    /// Folders of games to look through (Settings › Stores › Game folders).
    pub game_folders: Vec<PathBuf>,
}

/// A game a provider found.
#[derive(Clone, Debug, Default)]
pub struct DetectedGame {
    pub provider_game_id: String,
    pub name: String,
    pub installed: bool,
    pub install_dir: Option<PathBuf>,
    pub install_size: Option<u64>,
    /// Provider-specific launch details, stored as the game's `launch_json`.
    pub launch: serde_json::Value,
    /// When the store says it was last played (seconds since 1970).
    pub last_played: Option<i64>,
    /// Total play time the store knows of, in minutes.
    pub playtime_mins: Option<i64>,
    /// Cover art the store already has on disk (used until you pick your own).
    pub cover: Option<PathBuf>,
}

/// How to start a game.
#[derive(Clone, Debug, PartialEq)]
pub enum LaunchPlan {
    /// Run an .exe directly (with UAC if it asks for administrator rights).
    Exe { path: PathBuf, args: String, cwd: Option<PathBuf> },
    /// A .bat/.cmd file, run without a console window.
    Script { path: PathBuf, args: String, cwd: Option<PathBuf> },
    /// Anything Windows can open: shortcuts (.lnk, .url), store URIs
    /// (`steam://rungameid/…`), web links, `shell:AppsFolder\…`.
    Shell { target: String, args: String, cwd: Option<PathBuf> },
}

/// Opens a store link (install, uninstall, store page) through Windows.
pub fn open_link(url: &str) -> Result<(), String> {
    crate::launch::open_detached(url)
}

pub trait LibraryProvider: Send + Sync {
    /// Short stable id stored with each game: "manual", "steam", "epic", ...
    fn id(&self) -> &'static str;
    /// Shown in the UI: "Steam", "Epic Games", ...
    fn display_name(&self) -> &'static str;

    fn capabilities(&self) -> Caps {
        Caps::default()
    }

    fn availability(&self) -> Availability {
        Availability::Ready
    }

    /// Installed games this provider can see.
    fn scan_installed(&self, _ctx: &ScanCtx) -> Result<Vec<DetectedGame>, String> {
        Ok(Vec::new())
    }

    /// Games you own, installed or not (only where the store allows it).
    /// `Ok(None)` means "not set up" (e.g. no API key), which isn't an error.
    fn list_owned(&self, _ctx: &ScanCtx) -> Result<Option<Vec<DetectedGame>>, String> {
        Ok(None)
    }

    /// How to start this game. Errors are shown to the user as they are.
    fn launch(&self, game: &Game) -> Result<LaunchPlan, String>;

    /// The game's page in the store, if it has one.
    fn store_page(&self, _game: &Game) -> Option<String> {
        None
    }

    /// Hands the install over to the store's client.
    fn install(&self, _game: &Game) -> Result<(), String> {
        Err(format!("{} can't install games from MotionPlay.", self.display_name()))
    }

    /// Hands the uninstall over to the store's client.
    fn uninstall(&self, _game: &Game) -> Result<(), String> {
        Err(format!("{} can't uninstall games from MotionPlay.", self.display_name()))
    }

    /// The .exe whose icon stands in for missing cover art, if known.
    fn icon_file(&self, game: &Game) -> Option<PathBuf> {
        game.launch.get("exe").and_then(|v| v.as_str()).map(PathBuf::from)
    }
}

/// Every provider MotionPlay knows about.
pub fn all() -> Vec<Box<dyn LibraryProvider>> {
    vec![
        Box::new(steam::Steam),
        Box::new(epic::Epic),
        Box::new(gog::Gog),
        Box::new(xbox::Xbox),
        Box::new(ea::Ea),
        Box::new(ubisoft::Ubisoft),
        Box::new(battlenet::BattleNet),
        Box::new(riot::Riot),
        Box::new(folders::Folders),
        Box::new(manual::Manual),
    ]
}

/// The provider for a stored game (falls back to manual, which can launch anything).
pub fn find(id: &str) -> Box<dyn LibraryProvider> {
    all().into_iter().find(|p| p.id() == id).unwrap_or_else(|| Box::new(manual::Manual))
}
