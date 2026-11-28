//! Battle.net.
//!
//! * Battle.net's own list (`C:\ProgramData\Battle.net\Agent\product.db`) is a
//!   binary format, so games are found through Windows' installed-programs
//!   list instead: Blizzard's uninstall entries run Battle.net's uninstaller
//!   with `--uid=<product>`, and carry the game's name, folder and icon.
//! * The launcher: the "Battle.net" installed-programs entry's icon (its exe).
//! * Launch: `Battle.net.exe --exec="launch <code>"`, where the code comes from
//!   the product (e.g. prometheus → Pro for Overwatch). Unknown products are
//!   started from their own exe, which hands over to Battle.net.

use std::path::PathBuf;

use super::{Availability, Caps, DetectedGame, LaunchPlan, LibraryProvider, ScanCtx};
use crate::game::Game;
use crate::registry;

pub const ID: &str = "battlenet";

pub struct BattleNet;

/// Battle.net's launch code for a product uid.
pub fn launch_code(uid: &str) -> Option<&'static str> {
    Some(match uid.to_lowercase().as_str() {
        "s1" => "S1",
        "s2" => "S2",
        "wow" => "WoW",
        "wow_classic" => "WoW_wow_classic",
        "prometheus" => "Pro",
        "w3" => "W3",
        "hs_beta" => "WTCG",
        "heroes" => "Hero",
        "diablo3" => "D3",
        "fenris" => "Fen",
        "osi" => "OSI",
        "viper" => "VIPR",
        "odin" => "ODIN",
        "lazarus" => "LAZR",
        "zeus" => "ZEUS",
        "rtro" => "RTRO",
        "cb4" => "CB4",
        _ => return None,
    })
}

/// The `--uid=` value in an uninstall command.
fn uid_of(uninstall: &str) -> Option<String> {
    let rest = uninstall.split("--uid=").nth(1)?;
    let uid: String = rest.trim_start_matches('"').chars().take_while(|c| !c.is_whitespace() && *c != '"').collect();
    (!uid.is_empty()).then_some(uid)
}

fn launcher() -> Option<PathBuf> {
    let from_list = registry::installed_programs()
        .into_iter()
        .find(|p| p.key.eq_ignore_ascii_case("Battle.net"))
        .map(|p| PathBuf::from(registry::icon_path(&p.display_icon)));
    from_list
        .into_iter()
        .chain(std::iter::once(PathBuf::from("C:\\Program Files (x86)\\Battle.net\\Battle.net.exe")))
        .find(|p| p.is_file())
}

impl LibraryProvider for BattleNet {
    fn id(&self) -> &'static str {
        ID
    }

    fn display_name(&self) -> &'static str {
        "Battle.net"
    }

    fn capabilities(&self) -> Caps {
        Caps::default()
    }

    fn availability(&self) -> Availability {
        if launcher().is_some() {
            Availability::Ready
        } else {
            Availability::NotInstalled
        }
    }

    fn scan_installed(&self, _ctx: &ScanCtx) -> Result<Vec<DetectedGame>, String> {
        let mut games: Vec<DetectedGame> = Vec::new();
        for p in registry::installed_programs() {
            let lower = p.uninstall_string.to_lowercase();
            if !lower.contains("battle.net") {
                continue;
            }
            let Some(uid) = uid_of(&p.uninstall_string) else { continue };
            if matches!(uid.to_lowercase().as_str(), "battle.net" | "agent" | "bna") {
                continue;
            }
            let dir = PathBuf::from(&p.install_location);
            let exe = registry::icon_path(&p.display_icon);
            if games.iter().any(|g| g.provider_game_id == uid) {
                continue;
            }
            games.push(DetectedGame {
                provider_game_id: uid.clone(),
                name: p.display_name.trim().to_string(),
                installed: dir.is_dir() || PathBuf::from(&exe).is_file(),
                install_dir: (!p.install_location.is_empty()).then_some(dir),
                launch: serde_json::json!({ "uid": uid, "code": launch_code(&uid), "exe": exe }),
                ..Default::default()
            });
        }
        Ok(games)
    }

    fn launch(&self, game: &Game) -> Result<LaunchPlan, String> {
        let code = game.launch.get("code").and_then(|c| c.as_str()).map(str::to_string);
        match (launcher(), code) {
            (Some(bnet), Some(code)) => Ok(LaunchPlan::Exe {
                args: format!("--exec=\"launch {code}\""),
                cwd: bnet.parent().map(|p| p.to_path_buf()),
                path: bnet,
            }),
            _ => {
                let exe = PathBuf::from(game.launch.get("exe").and_then(|e| e.as_str()).unwrap_or_default());
                if exe.is_file() {
                    Ok(LaunchPlan::Exe { cwd: exe.parent().map(|p| p.to_path_buf()), path: exe, args: String::new() })
                } else {
                    Err(format!("Couldn't work out how to start {}. Start it from Battle.net.", game.name))
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn uids_and_codes() {
        let s = "\"C:\\ProgramData\\Battle.net\\Agent\\Blizzard Uninstaller.exe\" --lang=enUS --uid=prometheus --displayname=\"Overwatch\"";
        assert_eq!(uid_of(s).as_deref(), Some("prometheus"));
        assert_eq!(launch_code("prometheus"), Some("Pro"));
        assert_eq!(launch_code("Fenris"), Some("Fen"));
        assert_eq!(launch_code("mystery"), None);
        assert_eq!(uid_of("C:\\x.exe /S"), None);
    }
}
