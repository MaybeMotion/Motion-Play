//! MotionPlay's settings, kept in `%APPDATA%\Motion\MotionPlay\settings.toml`.
//! Unknown or missing values fall back to defaults, so the file can be edited
//! by hand and older files keep working as settings are added.

use serde::{Deserialize, Serialize};

use crate::paths;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Animations {
    /// Follow Windows' "Animation effects" setting.
    #[default]
    Auto,
    Full,
    Reduced,
}

impl Animations {
    pub fn as_str(self) -> &'static str {
        match self {
            Animations::Auto => "auto",
            Animations::Full => "full",
            Animations::Reduced => "reduced",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        match s {
            "auto" => Some(Animations::Auto),
            "full" => Some(Animations::Full),
            "reduced" => Some(Animations::Reduced),
            _ => None,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum CoverSize {
    Small,
    #[default]
    Medium,
    Large,
}

impl CoverSize {
    /// Card width in points (covers are 2:3, like store box art).
    pub fn width(self) -> f32 {
        match self {
            CoverSize::Small => 136.0,
            CoverSize::Medium => 168.0,
            CoverSize::Large => 212.0,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Sort {
    #[default]
    Name,
    RecentlyPlayed,
    MostPlayed,
    RecentlyAdded,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    /// Theme id, e.g. "midnight" (any theme in `%APPDATA%\Motion\themes` works too).
    pub theme: String,
    pub animations: Animations,
    /// Use Windows 11's Mica backdrop when Windows' Transparency effects are on.
    pub glass: bool,
    /// Follow the theme chosen in MotionHub (`%APPDATA%\Motion\suite.toml`),
    /// and share theme changes made here with the other Motion apps.
    pub follow_suite: bool,
    pub cover_size: CoverSize,
    pub sort: Sort,
    /// Minimise MotionPlay (to the tray) when a game starts, so it uses next to nothing while you play.
    pub minimise_on_launch: bool,
    /// Closing the window keeps MotionPlay in the tray (quick launch, play time).
    pub close_to_tray: bool,
    /// Open in Big Picture (full screen, controller friendly) when MotionPlay starts.
    pub start_big_picture: bool,
    /// Pressing a controller's View and Menu buttons together opens Big Picture
    /// (only while MotionPlay's window is in front, never during a game).
    pub controller_shortcut: bool,
    /// Show what you're playing on Discord (needs your own Discord application id).
    pub discord_presence: bool,
    pub discord_app_id: String,
    /// Your own Steam Web API key (shows games you own but haven't installed).
    /// Stored encrypted for your Windows account.
    #[serde(with = "crate::secrets::field")]
    pub steam_api_key: String,
    /// SteamID64 to list owned games for; empty = the account signed in to Steam here.
    pub steam_id: String,
    /// Folders of games (each folder inside one is a game), for games that aren't in a store.
    pub game_folders: Vec<String>,
    /// Start GOG games through GOG Galaxy (cloud saves, achievements) when it's installed.
    pub gog_use_galaxy: bool,
    /// Look up artwork and details online by themselves (results are cached, so this works offline afterwards).
    pub auto_fetch: bool,
    /// Your own SteamGridDB API key (covers, banners, logos and icons for any game). Stored encrypted.
    #[serde(with = "crate::secrets::field")]
    pub steamgriddb_key: String,
    /// Your own IGDB (Twitch developer) app, for details of games that aren't on Steam.
    pub igdb_client_id: String,
    #[serde(with = "crate::secrets::field")]
    pub igdb_client_secret: String,
    /// Library filter: only this store's games (None = every store).
    pub store_filter: Option<String>,
    /// Library filter: hide games that aren't installed.
    pub installed_only: bool,
    /// Library filter: only games of this genre.
    pub genre_filter: Option<String>,
    /// Show the library as a list instead of a grid of covers.
    pub list_view: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            theme: motion_theme::DEFAULT_THEME.to_string(),
            animations: Animations::Auto,
            glass: true,
            follow_suite: true,
            cover_size: CoverSize::Medium,
            sort: Sort::Name,
            minimise_on_launch: true,
            close_to_tray: true,
            start_big_picture: false,
            controller_shortcut: true,
            discord_presence: false,
            discord_app_id: String::new(),
            steam_api_key: String::new(),
            steam_id: String::new(),
            game_folders: Vec::new(),
            gog_use_galaxy: true,
            auto_fetch: true,
            steamgriddb_key: String::new(),
            igdb_client_id: String::new(),
            igdb_client_secret: String::new(),
            store_filter: None,
            installed_only: false,
            genre_filter: None,
            list_view: false,
        }
    }
}

impl Settings {
    pub fn load() -> Self {
        std::fs::read_to_string(paths::settings_file())
            .ok()
            .and_then(|text| toml::from_str(text.trim_start_matches('\u{feff}')).ok())
            .unwrap_or_default()
    }

    pub fn save(&self) {
        let Ok(body) = toml::to_string_pretty(self) else { return };
        let text = format!("# MotionPlay settings. Changes made in the app are saved here straight away.\n\n{body}");
        let _ = paths::write_atomic(&paths::settings_file(), text.as_bytes());
    }

    pub fn reduced_motion(&self) -> bool {
        match self.animations {
            Animations::Auto => !motion_ui::winprefs::animations_enabled(),
            Animations::Full => false,
            Animations::Reduced => true,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn missing_values_use_defaults() {
        let s: Settings = toml::from_str("theme = \"ember\"\nsort = \"recently_played\"").unwrap();
        assert_eq!(s.theme, "ember");
        assert_eq!(s.sort, Sort::RecentlyPlayed);
        assert_eq!(s.animations, Animations::Auto);
        assert!(s.follow_suite);
        let round: Settings = toml::from_str(&toml::to_string(&s).unwrap()).unwrap();
        assert_eq!(round.cover_size, CoverSize::Medium);
    }

    #[test]
    fn api_keys_are_stored_encrypted() {
        let s = Settings { steam_api_key: "MYKEY123".into(), ..Default::default() };
        let text = toml::to_string(&s).unwrap();
        assert!(!text.contains("MYKEY123"));
        assert!(text.contains("dpapi:"));
        let back: Settings = toml::from_str(&text).unwrap();
        assert_eq!(back.steam_api_key, "MYKEY123");
    }
}
