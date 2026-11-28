//! Xbox app / Microsoft Store / PC Game Pass.
//!
//! * Installed games: Windows' package list (`PackageManager`), keeping
//!   packages that have a `MicrosoftGame.config` (every game made with
//!   Microsoft's Game Development Kit, which is what the Xbox app installs).
//!   Older Store-only titles without that file aren't found; add them yourself.
//! * Name: the package's display name. The app id comes from its
//!   `AppxManifest.xml` (`<Application Id="…">`), the exe (for the icon) from
//!   `MicrosoftGame.config` (`<Executable Name="…">`).
//! * Launch: `shell:AppsFolder\<PackageFamilyName>!<AppId>`.
//! * Store page: `ms-windows-store://pdp/?PFN=<PackageFamilyName>`.
//!   Uninstall: Windows Settings › Apps.

use std::path::{Path, PathBuf};

use windows::core::HSTRING;
use windows::Management::Deployment::{PackageManager, PackageTypes};
use windows::Win32::System::Com::{CoInitializeEx, COINIT_MULTITHREADED};

use super::{Availability, Caps, DetectedGame, LaunchPlan, LibraryProvider, ScanCtx};
use crate::game::Game;

pub const ID: &str = "xbox";

pub struct Xbox;

/// The first `attr="value"` inside the first `<tag …>` in some XML.
fn xml_attr(xml: &str, tag: &str, attr: &str) -> Option<String> {
    let open = format!("<{tag}");
    let mut from = 0;
    while let Some(i) = xml[from..].find(&open) {
        let start = from + i;
        let after = &xml[start + open.len()..];
        // Make sure it's the whole tag name ("<Application" not "<Applications").
        if after.starts_with(|c: char| c.is_whitespace() || c == '>' || c == '/') {
            let end = after.find('>').unwrap_or(after.len());
            let tag_text = &after[..end];
            let key = format!("{attr}=\"");
            let mut search = 0;
            while let Some(j) = tag_text[search..].find(&key) {
                let k = search + j;
                // Must be a whole attribute name (preceded by whitespace).
                if k == 0 || tag_text[..k].ends_with(char::is_whitespace) {
                    let v = &tag_text[k + key.len()..];
                    return v.split('"').next().map(str::to_string);
                }
                search = k + key.len();
            }
        }
        from = start + open.len();
    }
    None
}

fn scan() -> Result<Vec<DetectedGame>, String> {
    unsafe {
        // WinRT on this (background) thread.
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
    }
    let pm = PackageManager::new().map_err(|e| format!("Couldn't read the installed apps list ({e})"))?;
    let packages = pm
        // An empty user id means the signed-in user (no administrator rights needed).
        .FindPackagesByUserSecurityIdWithPackageTypes(&HSTRING::new(), PackageTypes::Main)
        .map_err(|e| format!("Couldn't read the installed apps list ({e})"))?;
    let mut games = Vec::new();
    for pkg in packages {
        let Ok(path) = pkg.InstalledPath() else { continue };
        let dir = PathBuf::from(path.to_string());
        let Ok(config) = std::fs::read_to_string(dir.join("MicrosoftGame.config")) else { continue };
        let Ok(family) = pkg.Id().and_then(|id| id.FamilyName()) else { continue };
        let family = family.to_string();
        let manifest = std::fs::read_to_string(dir.join("AppxManifest.xml")).unwrap_or_default();
        let app_id = xml_attr(&manifest, "Application", "Id")
            .or_else(|| xml_attr(&config, "Executable", "Id"))
            .unwrap_or_else(|| "Game".to_string());
        let name = pkg
            .DisplayName()
            .map(|n| n.to_string())
            .ok()
            .filter(|n| !n.trim().is_empty() && !n.starts_with("ms-resource:"))
            .or_else(|| xml_attr(&config, "ShellVisuals", "DefaultDisplayName"))
            .unwrap_or_else(|| family.split('_').next().unwrap_or(&family).to_string());
        let exe = xml_attr(&config, "Executable", "Name").map(|e| dir.join(e)).filter(|e| e.is_file());
        games.push(DetectedGame {
            provider_game_id: family.clone(),
            name: name.trim().to_string(),
            installed: true,
            install_dir: Some(dir.clone()),
            launch: serde_json::json!({
                "aumid": format!("{family}!{app_id}"),
                "exe": exe.map(|e| e.to_string_lossy().into_owned()),
            }),
            ..Default::default()
        });
    }
    Ok(games)
}

impl LibraryProvider for Xbox {
    fn id(&self) -> &'static str {
        ID
    }

    fn display_name(&self) -> &'static str {
        "Xbox"
    }

    fn capabilities(&self) -> Caps {
        Caps { uninstall: true, store_page: true, ..Default::default() }
    }

    fn availability(&self) -> Availability {
        Availability::Ready // part of Windows
    }

    fn scan_installed(&self, _ctx: &ScanCtx) -> Result<Vec<DetectedGame>, String> {
        // Run on a thread of its own so its COM setup never affects the scan thread.
        std::thread::spawn(scan).join().unwrap_or_else(|_| Err("The installed apps list couldn't be read.".into()))
    }

    fn launch(&self, game: &Game) -> Result<LaunchPlan, String> {
        let aumid = game.launch.get("aumid").and_then(|a| a.as_str()).ok_or_else(|| format!("{} has no app id.", game.name))?;
        Ok(LaunchPlan::Shell { target: format!("shell:AppsFolder\\{aumid}"), args: String::new(), cwd: None })
    }

    fn store_page(&self, game: &Game) -> Option<String> {
        Some(format!("ms-windows-store://pdp/?PFN={}", game.provider_game_id))
    }

    fn uninstall(&self, _game: &Game) -> Result<(), String> {
        super::open_link("ms-settings:appsfeatures")
    }

    fn icon_file(&self, game: &Game) -> Option<PathBuf> {
        game.launch.get("exe").and_then(|v| v.as_str()).map(PathBuf::from).filter(|p| Path::new(p).is_file())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reading_attributes() {
        let manifest = r#"<Package><Applications><Application Id="App" Executable="GameLaunchHelper.exe"><x/></Application></Applications></Package>"#;
        assert_eq!(xml_attr(manifest, "Application", "Id").as_deref(), Some("App"));
        let config = r#"<Game><ExecutableList><Executable Name="Forza.exe" TargetDeviceFamily="PC" Id="Game" /></ExecutableList><ShellVisuals DefaultDisplayName="Forza Horizon" /></Game>"#;
        assert_eq!(xml_attr(config, "Executable", "Name").as_deref(), Some("Forza.exe"));
        assert_eq!(xml_attr(config, "Executable", "Id").as_deref(), Some("Game"));
        assert_eq!(xml_attr(config, "ShellVisuals", "DefaultDisplayName").as_deref(), Some("Forza Horizon"));
        assert_eq!(xml_attr(config, "Executable", "Missing"), None);
    }

    #[test]
    fn package_list_reads() {
        // Works on any Windows 10/11 PC (may simply find no games).
        assert!(scan().is_ok());
    }
}
