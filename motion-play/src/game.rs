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
    /// Wide banner for the game page, its logo, and a square icon.
    pub hero: Option<String>,
    pub logo: Option<String>,
    pub icon: Option<String>,
    /// Description, developer and so on: fetched, with your own edits on top.
    pub details: Details,
    /// Your edits only (what `details` was changed to), by field name.
    pub overrides: std::collections::HashMap<String, String>,
    /// When details were last looked up (None = never).
    pub meta_fetched_at: Option<i64>,
    /// When missing artwork was last looked for (None = never).
    pub art_checked_at: Option<i64>,
    /// Bytes on disk, when the store says.
    pub install_size: Option<u64>,
    /// Play time the store knows about (Steam), in seconds.
    pub imported_playtime_s: i64,
    /// Play time MotionPlay tracked, in seconds, and how many sessions.
    pub playtime_s: i64,
    pub play_count: i64,
    /// The collections it's in.
    pub collections: Vec<i64>,
}

/// The four kinds of artwork a game can have.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ArtKind {
    Cover,
    Hero,
    Logo,
    Icon,
}

impl ArtKind {
    pub const ALL: [ArtKind; 4] = [ArtKind::Cover, ArtKind::Hero, ArtKind::Logo, ArtKind::Icon];

    /// Name stored in the database.
    pub fn key(self) -> &'static str {
        match self {
            ArtKind::Cover => "cover",
            ArtKind::Hero => "hero",
            ArtKind::Logo => "logo",
            ArtKind::Icon => "icon",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            ArtKind::Cover => "Cover",
            ArtKind::Hero => "Banner",
            ArtKind::Logo => "Logo",
            ArtKind::Icon => "Icon",
        }
    }
}

impl Game {
    /// Total play time in seconds. Steam's own total already includes time
    /// played through MotionPlay, so the larger of the two is used, not the sum.
    pub fn total_playtime(&self) -> i64 {
        self.playtime_s.max(self.imported_playtime_s)
    }

    pub fn art(&self, kind: ArtKind) -> Option<&String> {
        match kind {
            ArtKind::Cover => self.cover.as_ref(),
            ArtKind::Hero => self.hero.as_ref(),
            ArtKind::Logo => self.logo.as_ref(),
            ArtKind::Icon => self.icon.as_ref(),
        }
    }
}

/// Descriptive details about a game.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Details {
    pub description: String,
    pub developer: String,
    pub publisher: String,
    /// "2020-08-11" when the exact day is known, else whatever the source said.
    pub release_date: String,
    pub genres: Vec<String>,
}

impl Details {
    /// The fields that can be edited, as (name, text) pairs.
    pub fn fields(&self) -> [(&'static str, String); 5] {
        [
            ("description", self.description.clone()),
            ("developer", self.developer.clone()),
            ("publisher", self.publisher.clone()),
            ("release_date", self.release_date.clone()),
            ("genres", self.genres.join(", ")),
        ]
    }

    /// Puts your edit of one field on top.
    pub fn apply(&mut self, field: &str, value: &str) {
        match field {
            "description" => self.description = value.to_string(),
            "developer" => self.developer = value.to_string(),
            "publisher" => self.publisher = value.to_string(),
            "release_date" => self.release_date = value.to_string(),
            "genres" => self.genres = split_genres(value),
            _ => {}
        }
    }
}

/// 0 → "No time yet", 2700 → "45 min", 9000 → "2.5 hours", 360000 → "100 hours".
pub fn playtime_text(secs: i64) -> String {
    match secs {
        ..=59 => "No time yet".to_string(),
        60..=3599 => format!("{} min", secs / 60),
        3600..=35_999 => {
            let h = secs as f64 / 3600.0;
            if (h - h.round()).abs() < 0.05 {
                format!("{} hour{}", h.round(), if h.round() == 1.0 { "" } else { "s" })
            } else {
                format!("{h:.1} hours")
            }
        }
        _ => format!("{} hours", secs / 3600),
    }
}

/// 5_368_709_120 → "5.0 GB".
pub fn size_text(bytes: u64) -> String {
    let b = bytes as f64;
    if b >= 1024.0 * 1024.0 * 1024.0 {
        format!("{:.1} GB", b / (1024.0 * 1024.0 * 1024.0))
    } else if b >= 1024.0 * 1024.0 {
        format!("{:.0} MB", b / (1024.0 * 1024.0))
    } else {
        format!("{:.0} KB", (b / 1024.0).max(1.0))
    }
}

/// "Action, Indie ,  RPG" → ["Action", "Indie", "RPG"].
pub fn split_genres(text: &str) -> Vec<String> {
    text.split([',', ';']).map(|g| g.trim().to_string()).filter(|g| !g.is_empty()).collect()
}

/// Turns "11 Aug, 2020", "Aug 11, 2020" or "2020-08-11" into "2020-08-11".
/// Anything it can't read is kept as it was.
pub fn normalise_date(text: &str) -> String {
    const MONTHS: [&str; 12] = ["jan", "feb", "mar", "apr", "may", "jun", "jul", "aug", "sep", "oct", "nov", "dec"];
    let t = text.trim();
    let words: Vec<String> = t.replace(',', " ").split_whitespace().map(|w| w.to_lowercase()).collect();
    let month = |w: &str| MONTHS.iter().position(|m| w.starts_with(m)).map(|i| i + 1);
    let (mut day, mut mon, mut year) = (None, None, None);
    for w in &words {
        if let Some(m) = month(w) {
            mon = Some(m);
        } else if let Ok(n) = w.parse::<u32>() {
            if n > 31 {
                year = Some(n);
            } else {
                day = Some(n);
            }
        }
    }
    match (day, mon, year) {
        (Some(d), Some(m), Some(y)) => format!("{y:04}-{m:02}-{d:02}"),
        _ => t.to_string(),
    }
}

/// Seconds since 1970 → "2020-08-11".
pub fn iso_date(secs: i64) -> String {
    let z = secs.div_euclid(86_400) + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = yoe + era * 400 + if month <= 2 { 1 } else { 0 };
    format!("{year:04}-{month:02}-{day:02}")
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
    fn release_dates_and_genres() {
        assert_eq!(normalise_date("11 Aug, 2020"), "2020-08-11");
        assert_eq!(normalise_date("Aug 11, 2020"), "2020-08-11");
        assert_eq!(normalise_date("Coming soon"), "Coming soon");
        assert_eq!(normalise_date("Q3 2026"), "Q3 2026");
        assert_eq!(iso_date(1_597_104_000), "2020-08-11");
        assert_eq!(split_genres(" Action, Indie ;; RPG "), vec!["Action", "Indie", "RPG"]);
        let mut d = Details::default();
        d.apply("genres", "A, B");
        d.apply("developer", "Me");
        assert_eq!(d.genres, vec!["A", "B"]);
        assert_eq!(d.fields()[1].1, "Me");
    }

    #[test]
    fn time_and_size_text() {
        assert_eq!(playtime_text(10), "No time yet");
        assert_eq!(playtime_text(2700), "45 min");
        assert_eq!(playtime_text(3600), "1 hour");
        assert_eq!(playtime_text(9000), "2.5 hours");
        assert_eq!(playtime_text(360_000), "100 hours");
        assert_eq!(size_text(5_368_709_120), "5.0 GB");
        assert_eq!(size_text(3_145_728), "3 MB");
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
