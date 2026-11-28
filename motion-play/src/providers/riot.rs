//! Riot Games (League of Legends, VALORANT, Legends of Runeterra, 2XKO).
//!
//! * The Riot Client: `C:\ProgramData\Riot Games\RiotClientInstalls.json`,
//!   value `rc_default` (`...\Riot Client\RiotClientServices.exe`).
//! * Installed games: `C:\ProgramData\Riot Games\Metadata\<product>.<patchline>\`
//!   holds `<product>.<patchline>.product_settings.yaml` with
//!   `product_install_full_path`, and the game's icon (`.ico`). Products that
//!   only have a lockfile there aren't installed.
//! * Launch: `RiotClientServices.exe --launch-product=<product> --launch-patchline=<patchline>`;
//!   uninstall: `--uninstall-product=… --uninstall-patchline=…`.

use std::path::{Path, PathBuf};

use super::{Availability, Caps, DetectedGame, LaunchPlan, LibraryProvider, ScanCtx};
use crate::game::Game;

pub const ID: &str = "riot";

pub struct Riot;

fn riot_data() -> PathBuf {
    let base = std::env::var_os("ProgramData").map(PathBuf::from).unwrap_or_else(|| PathBuf::from("C:\\ProgramData"));
    base.join("Riot Games")
}

/// RiotClientServices.exe, if installed.
fn client() -> Option<PathBuf> {
    let text = std::fs::read_to_string(riot_data().join("RiotClientInstalls.json")).ok()?;
    let json: serde_json::Value = serde_json::from_str(text.trim_start_matches('\u{feff}')).ok()?;
    ["rc_default", "rc_live"]
        .iter()
        .filter_map(|k| json.get(*k)?.as_str())
        .map(|p| PathBuf::from(p.replace('/', "\\")))
        .find(|p| p.is_file())
}

/// A readable name for a Riot product.
fn product_name(product: &str) -> Option<&'static str> {
    Some(match product {
        "league_of_legends" => "League of Legends",
        "valorant" => "VALORANT",
        "bacon" => "Legends of Runeterra",
        "lion" => "2XKO",
        _ => return None,
    })
}

/// `product_install_full_path: "C:/Riot Games/League of Legends"` → the path.
fn install_path(yaml: &str) -> Option<PathBuf> {
    yaml.lines().find_map(|l| {
        let v = l.trim().strip_prefix("product_install_full_path:")?;
        let v = v.trim().trim_matches('"').trim_matches('\'');
        (!v.is_empty()).then(|| PathBuf::from(v.replace('/', "\\")))
    })
}

fn read_product(dir: &Path) -> Option<DetectedGame> {
    let folder = dir.file_name()?.to_string_lossy().into_owned();
    let (product, patchline) = folder.rsplit_once('.')?;
    let name = product_name(product)?;
    let yaml = std::fs::read_to_string(dir.join(format!("{folder}.product_settings.yaml"))).ok()?;
    // Riot leaves settings behind for test servers you never installed: skip those.
    let path = install_path(&yaml).filter(|p| p.is_dir())?;
    let icon = dir.join(format!("{folder}.ico"));
    let display = if patchline == "live" { name.to_string() } else { format!("{name} ({})", patchline.to_uppercase()) };
    Some(DetectedGame {
        provider_game_id: folder.clone(),
        name: display,
        installed: path.is_dir(),
        install_dir: Some(path),
        launch: serde_json::json!({
            "product": product,
            "patchline": patchline,
            "exe": icon.is_file().then(|| icon.to_string_lossy().into_owned()),
        }),
        ..Default::default()
    })
}

fn product_args(game: &Game, verb: &str) -> Result<String, String> {
    let get = |k: &str| game.launch.get(k).and_then(|v| v.as_str()).unwrap_or_default().to_string();
    let (product, patchline) = (get("product"), get("patchline"));
    if product.is_empty() {
        return Err(format!("{} has no Riot product id.", game.name));
    }
    Ok(format!("--{verb}-product={product} --{verb}-patchline={}", if patchline.is_empty() { "live".into() } else { patchline }))
}

impl LibraryProvider for Riot {
    fn id(&self) -> &'static str {
        ID
    }

    fn display_name(&self) -> &'static str {
        "Riot Games"
    }

    fn capabilities(&self) -> Caps {
        Caps { uninstall: true, ..Default::default() }
    }

    fn availability(&self) -> Availability {
        if client().is_some() {
            Availability::Ready
        } else {
            Availability::NotInstalled
        }
    }

    fn scan_installed(&self, _ctx: &ScanCtx) -> Result<Vec<DetectedGame>, String> {
        let Ok(entries) = std::fs::read_dir(riot_data().join("Metadata")) else { return Ok(Vec::new()) };
        let mut games: Vec<DetectedGame> = entries.flatten().filter(|e| e.path().is_dir()).filter_map(|e| read_product(&e.path())).collect();
        games.sort_by(|a, b| a.name.cmp(&b.name));
        Ok(games)
    }

    fn launch(&self, game: &Game) -> Result<LaunchPlan, String> {
        let rc = client().ok_or("The Riot Client isn't installed on this PC, so Riot games can't be started.")?;
        Ok(LaunchPlan::Exe { args: product_args(game, "launch")?, cwd: rc.parent().map(Path::to_path_buf), path: rc })
    }

    fn uninstall(&self, game: &Game) -> Result<(), String> {
        let rc = client().ok_or("The Riot Client isn't installed.")?;
        crate::launch::run_detached(&rc, &product_args(game, "uninstall")?)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn products() {
        let dir = std::env::temp_dir().join(format!("motionplay-riot-test-{}", std::process::id()));
        let game_dir = dir.join("LoL");
        let meta = dir.join("league_of_legends.live");
        std::fs::create_dir_all(&meta).unwrap();
        std::fs::create_dir_all(&game_dir).unwrap();
        std::fs::write(
            meta.join("league_of_legends.live.product_settings.yaml"),
            format!("auto_patching_enabled_by_player: false\nproduct_install_full_path: \"{}\"\n", game_dir.display().to_string().replace('\\', "/")),
        )
        .unwrap();
        let g = read_product(&meta).unwrap();
        assert_eq!(g.name, "League of Legends");
        assert!(g.installed);
        assert_eq!(g.launch["product"], "league_of_legends");

        // Settings pointing at a folder that isn't there: not listed.
        let pbe = dir.join("league_of_legends.pbe");
        std::fs::create_dir_all(&pbe).unwrap();
        std::fs::write(pbe.join("league_of_legends.pbe.product_settings.yaml"), "product_install_full_path: \"Z:/Nope\"\n").unwrap();
        assert!(read_product(&pbe).is_none());

        // Only a lockfile: not installed, not listed.
        let val = dir.join("valorant.live");
        std::fs::create_dir_all(&val).unwrap();
        std::fs::write(val.join("valorant.live.lockfile"), "").unwrap();
        assert!(read_product(&val).is_none());
        assert!(read_product(&dir.join("Riot Client")).is_none());
        let _ = std::fs::remove_dir_all(dir);
    }
}
