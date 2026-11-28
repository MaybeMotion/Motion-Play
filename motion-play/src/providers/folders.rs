//! Game folders: point MotionPlay at folders that hold games (e.g. `D:\Games`)
//! and every game folder inside becomes a library entry, with no store needed.
//! Handy for DRM-free downloads, itch.io games, games copied from another PC
//! and anything else that's just a folder with an .exe.
//!
//! For each folder directly inside a game folder, the main .exe is picked:
//! installers, uninstallers, crash reporters and redistributables are ignored;
//! an exe named like its folder wins; shallower and bigger exes come next.
//! Games found here launch straight from that exe. If the pick is wrong,
//! edit the game (it behaves like one you added yourself) or hide it.

use std::path::{Path, PathBuf};

use super::manual::{self, ManualLaunch};
use super::{Availability, Caps, DetectedGame, LaunchPlan, LibraryProvider, ScanCtx};
use crate::game::Game;

pub const ID: &str = "folders";

pub struct Folders;

/// Exes that are never the game itself.
fn is_not_a_game(stem: &str) -> bool {
    const BAD: [&str; 22] = [
        "unins", "uninst", "setup", "install", "redist", "vcredist", "vc_redist", "dxsetup", "dxwebsetup", "dotnet", "crash",
        "report", "helper", "updater", "update", "patch", "config", "cefprocess", "webhelper", "touchup", "cleanup", "quicksfv",
    ];
    let s = stem.to_lowercase();
    BAD.iter().any(|b| s.contains(b)) || s.starts_with("ue4prereq") || s == "ue4editor" || s.ends_with("server")
}

/// Sub-folders that never hold the game's own exe.
fn skip_dir(name: &str) -> bool {
    let n = name.to_lowercase();
    matches!(
        n.as_str(),
        "_commonredist" | "redist" | "redistributables" | "directx" | "support" | "__installer" | "engine" | "prereqs" | "dotnet" | "vcredist" | "easyanticheat" | "battleye"
    ) || n.starts_with("_")
}

fn squash(s: &str) -> String {
    s.chars().filter(|c| c.is_alphanumeric()).flat_map(|c| c.to_lowercase()).collect()
}

/// The most likely main exe inside a game's folder.
pub fn main_exe(game_dir: &Path) -> Option<PathBuf> {
    let folder = squash(&game_dir.file_name()?.to_string_lossy());
    let mut best: Option<(i64, PathBuf)> = None;
    let mut stack = vec![(game_dir.to_path_buf(), 0usize)];
    let mut seen = 0;
    while let Some((dir, depth)) = stack.pop() {
        let Ok(entries) = std::fs::read_dir(&dir) else { continue };
        for e in entries.flatten() {
            seen += 1;
            if seen > 5000 {
                break; // a huge folder: don't spend ages in it
            }
            let p = e.path();
            let name = e.file_name().to_string_lossy().into_owned();
            let Ok(ft) = e.file_type() else { continue };
            if ft.is_dir() {
                if depth < 3 && !skip_dir(&name) {
                    stack.push((p, depth + 1));
                }
                continue;
            }
            if !name.to_lowercase().ends_with(".exe") {
                continue;
            }
            let stem = p.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
            if is_not_a_game(&stem) {
                continue;
            }
            let s = squash(&stem);
            let size = e.metadata().map(|m| m.len()).unwrap_or(0);
            let mut score: i64 = 0;
            if s == folder {
                score += 100;
            } else if s.len() >= 3 && (folder.contains(&s) || s.contains(&folder)) {
                score += 60;
            }
            if s.contains("launcher") {
                score -= 25;
            }
            if s.contains("shipping") {
                score += 30; // Unreal games' real exe
            }
            score -= depth as i64 * 12;
            score += ((size.max(1) as f64).log2() * 2.0) as i64;
            if best.as_ref().is_none_or(|(b, _)| score > *b) {
                best = Some((score, p));
            }
        }
    }
    best.map(|(_, p)| p)
}

/// Every game in one game folder.
pub fn scan_folder(root: &Path) -> Vec<DetectedGame> {
    let Ok(entries) = std::fs::read_dir(root) else { return Vec::new() };
    let mut out = Vec::new();
    for e in entries.flatten() {
        let dir = e.path();
        if !dir.is_dir() {
            continue;
        }
        let name = e.file_name().to_string_lossy().into_owned();
        if name.starts_with('.') || name.starts_with('$') || skip_dir(&name) {
            continue;
        }
        let Some(exe) = main_exe(&dir) else { continue };
        let launch = ManualLaunch { target: exe.to_string_lossy().into_owned(), ..Default::default() };
        out.push(DetectedGame {
            provider_game_id: exe.to_string_lossy().to_lowercase(),
            name: tidy(&name),
            installed: true,
            install_dir: Some(dir),
            launch: launch.to_json(),
            ..Default::default()
        });
    }
    out
}

/// "hollow_knight" → "hollow knight"; names with real spaces stay as they are.
fn tidy(name: &str) -> String {
    if name.contains(' ') {
        name.trim().to_string()
    } else {
        name.replace(['_', '.'], " ").trim().to_string()
    }
}

impl LibraryProvider for Folders {
    fn id(&self) -> &'static str {
        ID
    }

    fn display_name(&self) -> &'static str {
        "Game folders"
    }

    fn capabilities(&self) -> Caps {
        Caps::default()
    }

    fn availability(&self) -> Availability {
        Availability::Ready
    }

    fn scan_installed(&self, ctx: &ScanCtx) -> Result<Vec<DetectedGame>, String> {
        let mut games: Vec<DetectedGame> = Vec::new();
        for root in &ctx.game_folders {
            // A folder on a drive that's unplugged right now: report, don't wipe its games.
            if !root.is_dir() {
                return Err(format!("Can't reach {} (is the drive connected?)", root.display()));
            }
            for g in scan_folder(root) {
                if !games.iter().any(|x| x.provider_game_id == g.provider_game_id) {
                    games.push(g);
                }
            }
        }
        Ok(games)
    }

    fn launch(&self, game: &Game) -> Result<LaunchPlan, String> {
        manual::plan(&ManualLaunch::from_game(game))
    }

    fn icon_file(&self, game: &Game) -> Option<PathBuf> {
        let t = ManualLaunch::from_game(game).target;
        (!t.is_empty()).then(|| PathBuf::from(t))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn touch(p: &Path, bytes: usize) {
        std::fs::create_dir_all(p.parent().unwrap()).unwrap();
        std::fs::write(p, vec![0u8; bytes]).unwrap();
    }

    #[test]
    fn picks_the_main_exe() {
        let root = std::env::temp_dir().join(format!("motionplay-folders-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        // Named like its folder, beside an uninstaller and a crash handler.
        touch(&root.join("Hollow Knight\\hollow_knight.exe"), 1000);
        touch(&root.join("Hollow Knight\\unins000.exe"), 5000);
        touch(&root.join("Hollow Knight\\UnityCrashHandler64.exe"), 9000);
        // Unreal: a small bootstrap at the top and the real game deeper down.
        touch(&root.join("Grounded\\Grounded.exe"), 200);
        touch(&root.join("Grounded\\Maine\\Binaries\\Win64\\Maine-Win64-Shipping.exe"), 90_000);
        touch(&root.join("Grounded\\Engine\\Binaries\\Win64\\CrashReportClient.exe"), 90_000);
        // Redistributables only: not a game.
        touch(&root.join("_CommonRedist\\vcredist_x64.exe"), 500);
        touch(&root.join("Tools\\setup.exe"), 500);

        assert_eq!(main_exe(&root.join("Hollow Knight")), Some(root.join("Hollow Knight\\hollow_knight.exe")));
        assert_eq!(main_exe(&root.join("Grounded")), Some(root.join("Grounded\\Grounded.exe")));
        let found = scan_folder(&root);
        let names: Vec<&str> = found.iter().map(|g| g.name.as_str()).collect();
        assert_eq!(found.len(), 2, "{names:?}");
        assert!(names.contains(&"Hollow Knight") && names.contains(&"Grounded"));

        let ctx = ScanCtx { game_folders: vec![root.join("missing")], ..Default::default() };
        assert!(Folders.scan_installed(&ctx).is_err());
        let _ = std::fs::remove_dir_all(root);
    }
}
