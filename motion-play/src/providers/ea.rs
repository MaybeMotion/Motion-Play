//! EA app.
//!
//! The EA app's own list of installed games is encrypted with a key made
//! from this PC's hardware, so it isn't read. Instead: every EA game has an
//! `__Installer\installerdata.xml` file in its folder, and an entry in Windows'
//! installed-programs list pointing at that folder. That finds EA games
//! whether they were installed by the EA app or by Origin.
//!
//! * The exe: installerdata.xml's first `<filePath>` under `<runtime>`, which
//!   looks like `[HKEY_LOCAL_MACHINE\SOFTWARE\Respawn\Titanfall2\Install Dir]Titanfall2.exe`;
//!   else the installed-programs entry's icon.
//! * Launch: the game's exe. EA games open the EA app themselves for sign-in.
//! * The EA app: `HKLM\SOFTWARE\Electronic Arts\EA Desktop\InstallLocation`.

use std::path::{Path, PathBuf};

use super::{Availability, Caps, DetectedGame, LaunchPlan, LibraryProvider, ScanCtx};
use crate::game::Game;
use crate::registry::{self, Hive};

pub const ID: &str = "ea";

pub struct Ea;

fn ea_app_installed() -> bool {
    registry::get_string(Hive::LocalMachine, "SOFTWARE\\Electronic Arts\\EA Desktop", "InstallLocation").is_some_and(|p| Path::new(&p).is_dir())
}

/// The exe named in installerdata.xml, inside the game's folder.
pub fn exe_from_installer_data(xml: &str, dir: &Path) -> Option<PathBuf> {
    // Look inside <runtime> first (the launcher entries), else anywhere.
    let runtime = xml.find("<runtime>").map(|i| &xml[i..]).unwrap_or(xml);
    let start = runtime.find("<filePath>")? + "<filePath>".len();
    let end = runtime[start..].find("</filePath>")? + start;
    let raw = runtime[start..end].trim();
    // "[HKEY_...\Install Dir]Titanfall2.exe" → the part after the bracket, in the game's folder.
    let rel = match raw.strip_prefix('[') {
        Some(r) => r.split_once(']').map(|(_, rel)| rel).unwrap_or(r),
        None => raw,
    };
    let rel = rel.trim().trim_start_matches(['\\', '/']);
    let p = Path::new(rel);
    Some(if p.is_absolute() { p.to_path_buf() } else { dir.join(p) })
}

impl LibraryProvider for Ea {
    fn id(&self) -> &'static str {
        ID
    }

    fn display_name(&self) -> &'static str {
        "EA app"
    }

    fn capabilities(&self) -> Caps {
        Caps::default()
    }

    fn availability(&self) -> Availability {
        if ea_app_installed() {
            Availability::Ready
        } else {
            Availability::NotInstalled
        }
    }

    fn scan_installed(&self, _ctx: &ScanCtx) -> Result<Vec<DetectedGame>, String> {
        let mut games: Vec<DetectedGame> = Vec::new();
        for p in registry::installed_programs() {
            if p.install_location.trim().is_empty() {
                continue;
            }
            let dir = PathBuf::from(p.install_location.trim().trim_matches('"'));
            let data = dir.join("__Installer").join("installerdata.xml");
            let Ok(xml) = std::fs::read_to_string(&data) else { continue };
            let exe = exe_from_installer_data(&xml, &dir)
                .filter(|e| e.is_file())
                .or_else(|| Some(PathBuf::from(registry::icon_path(&p.display_icon))).filter(|e| e.is_file()));
            let id = p.key.clone();
            if games.iter().any(|g| g.provider_game_id == id) {
                continue;
            }
            games.push(DetectedGame {
                provider_game_id: id,
                name: p.display_name.trim().to_string(),
                installed: dir.is_dir(),
                install_dir: Some(dir),
                launch: serde_json::json!({ "exe": exe.map(|e| e.to_string_lossy().into_owned()) }),
                ..Default::default()
            });
        }
        Ok(games)
    }

    fn launch(&self, game: &Game) -> Result<LaunchPlan, String> {
        let exe = PathBuf::from(game.launch.get("exe").and_then(|e| e.as_str()).unwrap_or_default());
        if !exe.is_file() {
            return Err(format!("Can't find {}'s game file. Repair it in the EA app.", game.name));
        }
        Ok(LaunchPlan::Exe { cwd: exe.parent().map(Path::to_path_buf), path: exe, args: String::new() })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn installer_data_paths() {
        let xml = r#"<DiPManifest><runtime><launcher><filePath>[HKEY_LOCAL_MACHINE\SOFTWARE\Respawn\Titanfall2\Install Dir]Titanfall2.exe</filePath></launcher></runtime></DiPManifest>"#;
        assert_eq!(exe_from_installer_data(xml, Path::new("D:\\Games\\Titanfall2")), Some(PathBuf::from("D:\\Games\\Titanfall2\\Titanfall2.exe")));
        let xml = "<x><runtime><launcher><filePath>bin\\game.exe</filePath></launcher></runtime></x>";
        assert_eq!(exe_from_installer_data(xml, Path::new("C:\\G")), Some(PathBuf::from("C:\\G\\bin\\game.exe")));
        assert_eq!(exe_from_installer_data("<x/>", Path::new("C:\\G")), None);
    }
}
