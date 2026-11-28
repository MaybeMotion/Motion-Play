//! Library providers: one per store or source of games.
//!
//! Every store (Steam, Epic, GOG, ...) is a module behind [`LibraryProvider`],
//! so adding a store never touches the rest of the app: write the module and
//! add it to [`all`]. Providers run on background threads (scans can read lots
//! of files or call web APIs) and must never panic on a missing or moved
//! install: they report it through [`Availability`] or an `Err` instead.
//!
//! Stage 1 has the manual provider (anything you add yourself). The stores
//! arrive in Stages 2 and 4.

pub mod manual;

use std::path::PathBuf;
use std::sync::atomic::AtomicBool;
use std::sync::Arc;

use crate::game::Game;

/// What a provider can do beyond finding and launching games.
#[derive(Clone, Copy, Debug, Default)]
#[allow(dead_code)] // filled in by the store providers from Stage 2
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
#[allow(dead_code)]
pub enum Availability {
    Ready,
    /// The store's client isn't installed (its games can't be found or launched).
    NotInstalled,
    /// Found but unusable right now, and why (e.g. "library file moved").
    Problem(String),
}

/// Passed to scans: lets the UI cancel a long scan.
#[allow(dead_code)]
pub struct ScanCtx {
    pub cancel: Arc<AtomicBool>,
}

/// A game a provider found.
#[derive(Clone, Debug)]
#[allow(dead_code)]
pub struct DetectedGame {
    pub provider_game_id: String,
    pub name: String,
    pub installed: bool,
    pub install_dir: Option<PathBuf>,
    pub install_size: Option<u64>,
    /// Provider-specific launch details, stored as the game's `launch_json`.
    pub launch: serde_json::Value,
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

pub trait LibraryProvider: Send + Sync {
    /// Short stable id stored with each game: "manual", "steam", "epic", ...
    fn id(&self) -> &'static str;
    /// Shown in the UI: "Steam", "Epic Games", ...
    fn display_name(&self) -> &'static str;

    #[allow(dead_code)]
    fn capabilities(&self) -> Caps {
        Caps::default()
    }

    #[allow(dead_code)]
    fn availability(&self) -> Availability {
        Availability::Ready
    }

    /// Installed games this provider can see.
    #[allow(dead_code)]
    fn scan_installed(&self, _ctx: &ScanCtx) -> Result<Vec<DetectedGame>, String> {
        Ok(Vec::new())
    }

    /// Games you own, installed or not (only where the store allows it).
    #[allow(dead_code)]
    fn list_owned(&self, _ctx: &ScanCtx) -> Result<Vec<DetectedGame>, String> {
        Ok(Vec::new())
    }

    /// How to start this game. Errors are shown to the user as they are.
    fn launch(&self, game: &Game) -> Result<LaunchPlan, String>;

    /// The game's page in the store, if it has one.
    #[allow(dead_code)]
    fn store_page(&self, _game: &Game) -> Option<String> {
        None
    }

    #[allow(dead_code)]
    fn install(&self, _game: &Game) -> Result<(), String> {
        Err(format!("{} can't install games from MotionPlay.", self.display_name()))
    }

    #[allow(dead_code)]
    fn uninstall(&self, _game: &Game) -> Result<(), String> {
        Err(format!("{} can't uninstall games from MotionPlay.", self.display_name()))
    }
}

/// Every provider MotionPlay knows about.
pub fn all() -> Vec<Box<dyn LibraryProvider>> {
    vec![Box::new(manual::Manual)]
}

/// The provider for a stored game (falls back to manual, which can launch anything).
pub fn find(id: &str) -> Box<dyn LibraryProvider> {
    all().into_iter().find(|p| p.id() == id).unwrap_or_else(|| Box::new(manual::Manual))
}
