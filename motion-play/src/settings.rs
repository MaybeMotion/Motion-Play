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
    /// Minimise MotionPlay when a game starts, so it uses next to nothing while you play.
    pub minimise_on_launch: bool,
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
}
