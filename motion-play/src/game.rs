//! A game in the library, as the UI sees it.

/// One row of the `games` table, plus its chosen cover.
#[derive(Clone, Debug)]
#[allow(dead_code)] // provider_game_id and installed are used by the store providers from Stage 2
pub struct Game {
    pub id: i64,
    /// Which provider found it: "manual", later "steam", "epic", ...
    pub provider: String,
    /// The provider's own id for the game (Steam app id, Epic app name, ...).
    pub provider_game_id: String,
    pub name: String,
    /// Lower-case name without "The"/"A" in front, for A-Z sorting.
    pub sort_name: String,
    pub installed: bool,
    pub install_dir: Option<String>,
    /// How the provider launches it (its own format, stored as JSON).
    pub launch: serde_json::Value,
    pub favourite: bool,
    pub hidden: bool,
    /// Seconds since 1970.
    pub added_at: i64,
    pub last_played: Option<i64>,
    /// Cover image, stored relative to the data folder (see `paths::resolve`).
    pub cover: Option<String>,
}

/// What's needed to add a game.
#[derive(Clone, Debug)]
pub struct NewGame {
    pub provider: String,
    pub provider_game_id: String,
    pub name: String,
    pub installed: bool,
    pub install_dir: Option<String>,
    pub launch: serde_json::Value,
}

/// "The Witcher 3" → "witcher 3", so sorting ignores leading articles and case.
pub fn sort_name(name: &str) -> String {
    let lower = name.trim().to_lowercase();
    for article in ["the ", "a ", "an "] {
        if let Some(rest) = lower.strip_prefix(article) {
            if !rest.trim().is_empty() {
                return rest.trim().to_string();
            }
        }
    }
    lower
}

/// "5 min ago", "Yesterday", "12 Mar 2026"...
pub fn ago(then: i64, now: i64) -> String {
    let secs = (now - then).max(0);
    match secs {
        0..=59 => "Just now".to_string(),
        60..=3599 => format!("{} min ago", secs / 60),
        3600..=86_399 => {
            let h = secs / 3600;
            format!("{h} hour{} ago", if h == 1 { "" } else { "s" })
        }
        86_400..=172_799 => "Yesterday".to_string(),
        172_800..=2_591_999 => format!("{} days ago", secs / 86_400),
        _ => date(then),
    }
}

/// A date like "12 Mar 2026" from seconds since 1970 (UTC).
pub fn date(secs: i64) -> String {
    const MONTHS: [&str; 12] = ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"];
    // Days since 1970 → civil date (Howard Hinnant's algorithm).
    let z = secs.div_euclid(86_400) + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = yoe + era * 400 + if month <= 2 { 1 } else { 0 };
    format!("{day} {} {year}", MONTHS[(month - 1) as usize])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sorting_names() {
        assert_eq!(sort_name("The Witcher 3"), "witcher 3");
        assert_eq!(sort_name("A Plague Tale"), "plague tale");
        assert_eq!(sort_name("The"), "the");
        assert_eq!(sort_name("  Celeste "), "celeste");
    }

    #[test]
    fn dates_and_ago() {
        assert_eq!(date(0), "1 Jan 1970");
        assert_eq!(date(1_772_323_200), "1 Mar 2026");
        let now = 1_772_323_200;
        assert_eq!(ago(now - 10, now), "Just now");
        assert_eq!(ago(now - 600, now), "10 min ago");
        assert_eq!(ago(now - 3600, now), "1 hour ago");
        assert_eq!(ago(now - 90_000, now), "Yesterday");
        assert_eq!(ago(now - 5 * 86_400, now), "5 days ago");
    }
}
