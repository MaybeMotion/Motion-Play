//! Games you add yourself: any .exe, .bat, shortcut (.lnk / .url) or link
//! (`steam://…`, `com.epicgames.launcher://…`, a web page), with your own
//! launch options and start-in folder. This covers everything that isn't in a
//! store: DRM-free installers, itch.io downloads, emulators, RuneLite, the
//! Minecraft launcher, a folder of games copied from another PC...

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU32, Ordering};

use serde::{Deserialize, Serialize};

use super::{LaunchPlan, LibraryProvider};
use crate::game::{Game, NewGame};

pub const ID: &str = "manual";

pub struct Manual;

/// What a manual game's `launch_json` holds.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct ManualLaunch {
    /// A file path or a link.
    pub target: String,
    /// Launch options, passed exactly as typed.
    pub args: String,
    /// Start-in folder. Empty = the folder the game's file is in.
    pub cwd: String,
}

impl ManualLaunch {
    pub fn from_game(game: &Game) -> Self {
        serde_json::from_value(game.launch.clone()).unwrap_or_default()
    }

    pub fn to_json(&self) -> serde_json::Value {
        serde_json::to_value(self).unwrap_or(serde_json::Value::Null)
    }
}

impl LibraryProvider for Manual {
    fn id(&self) -> &'static str {
        ID
    }

    fn display_name(&self) -> &'static str {
        "Added by you"
    }

    fn launch(&self, game: &Game) -> Result<LaunchPlan, String> {
        plan(&ManualLaunch::from_game(game))
    }

    fn icon_file(&self, game: &Game) -> Option<PathBuf> {
        let l = ManualLaunch::from_game(game);
        let t = l.target.trim().trim_matches('"');
        (!t.is_empty() && !is_link(t)).then(|| PathBuf::from(t))
    }
}

/// Turns what the user typed into a launch plan, checking the file still exists.
pub fn plan(l: &ManualLaunch) -> Result<LaunchPlan, String> {
    let target = l.target.trim().trim_matches('"').to_string();
    if target.is_empty() {
        return Err("This game has nothing to launch yet. Edit it and choose its file.".into());
    }
    let cwd = (!l.cwd.trim().is_empty()).then(|| PathBuf::from(l.cwd.trim().trim_matches('"')));
    let args = l.args.trim().to_string();
    if is_link(&target) {
        return Ok(LaunchPlan::Shell { target, args, cwd });
    }
    let path = PathBuf::from(&target);
    if !path.exists() {
        return Err(format!("Can't find {target}. It may have been moved or deleted: edit the game to point at its new place."));
    }
    if let Some(dir) = &cwd {
        if !dir.is_dir() {
            return Err(format!("The start-in folder {} doesn't exist any more.", dir.display()));
        }
    }
    let ext = path.extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default();
    Ok(match ext.as_str() {
        "exe" => LaunchPlan::Exe { path, args, cwd },
        "bat" | "cmd" => LaunchPlan::Script { path, args, cwd },
        _ => LaunchPlan::Shell { target, args, cwd },
    })
}

/// True for `steam://…`, `https://…`, `shell:AppsFolder\…` and other links;
/// false for `C:\…` and `\\server\…` paths.
pub fn is_link(target: &str) -> bool {
    let Some((scheme, _)) = target.split_once(':') else { return false };
    scheme.len() > 1 && scheme.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '+' | '-' | '.'))
}

/// A new manual game for a file or link.
pub fn new_game(name: &str, launch: &ManualLaunch) -> NewGame {
    let install_dir = (!is_link(&launch.target))
        .then(|| Path::new(launch.target.trim()).parent().map(|p| p.to_string_lossy().into_owned()))
        .flatten();
    NewGame {
        provider: ID.to_string(),
        provider_game_id: unique_id(),
        name: name.trim().to_string(),
        installed: true,
        install_dir,
        launch: launch.to_json(),
    }
}

/// Manual games have no store id, so each gets a unique one of its own.
fn unique_id() -> String {
    static COUNTER: AtomicU32 = AtomicU32::new(0);
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    format!("{nanos:x}-{:x}", COUNTER.fetch_add(1, Ordering::Relaxed))
}

/// A good name for a game from its file: "Hades.exe" → "Hades". Generic file
/// names use the game's folder instead, e.g.
/// `…\Hollow Knight\Binaries\Win64\Game-Win64-Shipping.exe` → "Hollow Knight".
pub fn suggest_name(target: &str) -> String {
    let target = target.trim().trim_matches('"');
    if is_link(target) {
        return String::new();
    }
    let path = Path::new(target);
    let stem = path.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
    let lower = stem.to_lowercase();
    const GENERIC: [&str; 12] = ["game", "launcher", "launch", "start", "play", "run", "main", "client", "app", "bin", "win64", "x64"];
    let generic = lower.contains("shipping") || lower.contains("win64") || GENERIC.contains(&lower.as_str());
    if !generic && !stem.is_empty() {
        return tidy(&stem);
    }
    const SKIP: [&str; 11] = ["bin", "binaries", "win64", "win32", "x64", "x86", "game", "windows", "windowsnoeditor", "release", "64"];
    for dir in path.ancestors().skip(1) {
        let Some(name) = dir.file_name().map(|n| n.to_string_lossy().into_owned()) else { break };
        if !SKIP.contains(&name.to_lowercase().as_str()) {
            return tidy(&name);
        }
    }
    tidy(&stem)
}

/// "hollow_knight" → "hollow knight"; leaves names with real spaces alone.
fn tidy(name: &str) -> String {
    let n = name.trim();
    if n.contains(' ') {
        n.to_string()
    } else {
        n.replace(['_', '.'], " ").trim().to_string()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn links_and_paths() {
        assert!(is_link("steam://rungameid/570"));
        assert!(is_link("com.epicgames.launcher://apps/Fortnite?action=launch"));
        assert!(is_link("https://example.com"));
        assert!(is_link("shell:AppsFolder\\Microsoft.MinecraftUWP_8wekyb3d8bbwe!App"));
        assert!(!is_link("C:\\Games\\Hades\\Hades.exe"));
        assert!(!is_link("\\\\nas\\games\\x.exe"));
        assert!(!is_link("Hades.exe"));
    }

    #[test]
    fn names_from_files() {
        assert_eq!(suggest_name("C:\\Games\\Hades\\Hades.exe"), "Hades");
        assert_eq!(suggest_name("D:\\Hollow Knight\\Binaries\\Win64\\Game-Win64-Shipping.exe"), "Hollow Knight");
        assert_eq!(suggest_name("C:\\Games\\Celeste\\launcher.exe"), "Celeste");
        assert_eq!(suggest_name("C:\\Games\\stardew_valley.exe"), "stardew valley");
        assert_eq!(suggest_name("C:\\Users\\me\\Desktop\\RuneLite.lnk"), "RuneLite");
        assert_eq!(suggest_name("steam://rungameid/570"), "");
    }

    #[test]
    fn plans() {
        let link = ManualLaunch { target: "steam://rungameid/570".into(), ..Default::default() };
        assert!(matches!(plan(&link), Ok(LaunchPlan::Shell { .. })));
        let missing = ManualLaunch { target: "C:\\definitely\\not\\here.exe".into(), ..Default::default() };
        assert!(plan(&missing).is_err());
        assert!(plan(&ManualLaunch::default()).is_err());
        let exe = std::env::current_exe().unwrap();
        let real = ManualLaunch { target: format!("\"{}\"", exe.display()), args: " -x ".into(), cwd: String::new() };
        match plan(&real) {
            Ok(LaunchPlan::Exe { path, args, cwd }) => {
                assert_eq!(path, exe);
                assert_eq!(args, "-x");
                assert_eq!(cwd, None);
            }
            other => panic!("{other:?}"),
        }
        let ids = (unique_id(), unique_id());
        assert_ne!(ids.0, ids.1);
    }
}
