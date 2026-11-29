//! The MotionPlay window: app state, page routing, theme and backdrop, and the
//! actions the pages call (launch, add, edit, remove).
//!
//! The UI thread only draws and reacts. Anything slow (starting a game, file
//! dialogs, decoding cover art, reading exe icons) runs on background threads
//! and reports back over channels, so the window never freezes. Nothing
//! repaints while idle.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{channel, Receiver, Sender};

use eframe::egui::{self, vec2, Color32, Key, Margin, Stroke, Ui};
use motion_theme::Theme;
use motion_ui::anim;
use motion_ui::style::{self, mix, Palette};
use raw_window_handle::{HasWindowHandle, RawWindowHandle};

use crate::artwork::Artwork;
use crate::db::Db;
use crate::game::Game;
use crate::launch::{self, LaunchEvent};
use crate::providers::{self, manual::ManualLaunch};
use crate::settings::{Animations, Settings, Sort};
use crate::ui::{self, editor::Editor, overlay::Overlays};

pub const SIDEBAR_WIDTH: f32 = 232.0;
/// New page: fade in while drifting up into place.
pub const PAGE_SECS: f64 = 0.28;
const THEME_FADE_SECS: f64 = 0.35;
/// How long a launched game shows "Starting…" if MotionPlay can't follow its process.
const STARTING_SECS: f64 = 6.0;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Route {
    Library,
    /// One game's page.
    Game(i64),
    Stats,
    Settings,
}

/// Which games the Library page shows.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum LibView {
    All,
    Favourites,
    Collection(i64),
}

pub struct PlayApp {
    pub settings: Settings,
    pub themes: Vec<Theme>,
    /// The palette being drawn (mid-crossfade while the theme changes).
    pub pal: Palette,
    target_pal: Palette,
    fade_from: Option<(Palette, f64)>,
    pub reduced: bool,
    hwnd: isize,
    ctx: egui::Context,
    /// Mica is on (Windows 11 22H2+, Transparency effects on, setting on).
    pub glass: bool,

    pub db: Db,
    pub games: Vec<Game>,
    pub art: Artwork,
    pub brand: egui::TextureHandle,
    /// Gradient backgrounds for games without cover art, by game id.
    tiles: HashMap<i64, egui::TextureHandle>,
    tiles_dark: bool,

    pub route: Route,
    pub route_since: f64,
    /// When the library grid first appeared (its cards cascade in from here).
    pub library_since: Option<f64>,
    pub search: String,
    pub focus_search: bool,
    /// The card picked with the keyboard (or last clicked).
    pub selected: Option<i64>,
    /// Scroll the selected card into view on the next frame.
    pub reveal_selected: bool,
    /// How many cards fit in a row (for arrow-key moves), from the last frame.
    pub grid_cols: usize,

    pub editor: Option<Editor>,
    pub overlay: Overlays,

    launch_tx: Sender<LaunchEvent>,
    launch_rx: Receiver<LaunchEvent>,
    /// Games launched and not yet confirmed started, and when.
    pub starting: HashMap<i64, f64>,
    /// Games whose process MotionPlay is following.
    /// ...and since when (seconds since 1970).
    pub running: HashMap<i64, i64>,

    /// Changes to the shared suite.toml (from any Motion app).
    suite_rx: Receiver<motion_theme::suite::Suite>,
    /// Automated UI checks (test copies only).
    pub test: crate::testhook::TestHook,

    /// A store scan in progress.
    scan_rx: Option<Receiver<Vec<crate::scan::ProviderScan>>>,
    /// When the last scan started (UI clock), and whether one has finished.
    last_scan: f64,
    pub scanned_once: bool,
    /// What each store reported last time (shown in Settings).
    pub store_status: Vec<StoreStatus>,
    /// Whether the window had focus last frame (a rescan runs when you come back).
    was_focused: bool,
    /// Looks up details and artwork in the background.
    pub fetcher: crate::metadata::Fetcher,
    /// Settings' "Add a game folder" dialog, while open.
    pub folder_pick: Option<Receiver<Option<PathBuf>>>,
    /// Scan again once the running scan finishes (its settings changed meanwhile).
    pub rescan_after: bool,
    /// All games, favourites, or one collection.
    pub lib_view: LibView,
    /// Your collections (with how many games each holds).
    pub collections: Vec<crate::db::Collection>,
    /// The game page's recent sessions: (game, sessions), loaded when the page opens.
    pub page_sessions: Option<(i64, Vec<crate::db::Session>)>,

    /// The tray icon (None if Windows wouldn't make one: then closing quits).
    pub tray: Option<crate::tray::Tray>,
    /// Commands from a second launch or MotionLaunch.
    pipe_rx: Option<Receiver<crate::commands::Command>>,
    /// Commands from this launch's command line, run on the first frame.
    pending: Vec<crate::commands::Command>,
    /// Started in the background: hide after this many frames (eframe shows the window first).
    hide_frames: u8,
    /// Big Picture mode, while open.
    pub big: Option<crate::bigpicture::BigPicture>,
    /// Controller input (None if controllers can't be read on this PC).
    pad_rx: Option<Receiver<crate::gamepad::Pad>>,
    /// Discord Rich Presence, when switched on.
    pub discord: Option<crate::discord::Discord>,
}

/// How this copy was started.
pub struct Startup {
    pub background: bool,
    pub commands: Vec<crate::commands::Command>,
}

/// Look again for details or artwork that weren't found, after this long.
const RETRY_LOOKUP_SECS: i64 = 14 * 86_400;

/// One store's state, for Settings.
#[derive(Clone, Debug)]
pub struct StoreStatus {
    pub name: &'static str,
    pub availability: providers::Availability,
    pub installed: usize,
    pub owned: usize,
    pub problem: Option<String>,
}

/// Rescan when the window comes back into focus, at most this often.
const RESCAN_ON_FOCUS_SECS: f64 = 90.0;

impl PlayApp {
    pub fn new(cc: &eframe::CreationContext<'_>, startup: Startup) -> Self {
        let ctx = cc.egui_ctx.clone();
        let mut hwnd = 0;
        if let Ok(handle) = cc.window_handle() {
            if let RawWindowHandle::Win32(h) = handle.as_raw() {
                hwnd = h.hwnd.get();
            }
        }
        crate::window::set_hwnd(hwnd);
        style::install_fonts(&ctx);

        let mut settings = Settings::load();
        let (themes, _) = motion_theme::load_themes();
        // Follow the suite's theme (chosen in MotionHub or another Motion app).
        if settings.follow_suite {
            if let Some(suite) = motion_theme::suite::load() {
                if let Some(theme) = suite.theme.filter(|t| themes.iter().any(|x| &x.id == t)) {
                    settings.theme = theme;
                }
                if let Some(a) = suite.animations.as_deref().and_then(Animations::parse) {
                    settings.animations = a;
                }
            }
        }
        let pal = Palette::from_theme(motion_theme::find(&themes, &settings.theme));
        let (db, db_problem) = Db::open();
        let games = db.load_games();
        let (launch_tx, launch_rx) = channel();

        let mut app = Self {
            reduced: settings.reduced_motion(),
            settings,
            themes,
            target_pal: pal.clone(),
            pal,
            fade_from: None,
            hwnd,
            ctx: ctx.clone(),
            glass: false,
            db,
            games,
            art: Artwork::new(&ctx),
            brand: crate::brand::texture(&ctx),
            tiles: HashMap::new(),
            tiles_dark: true,
            route: Route::Library,
            route_since: 0.0,
            library_since: None,
            search: String::new(),
            focus_search: false,
            selected: None,
            reveal_selected: false,
            grid_cols: 1,
            editor: None,
            overlay: Overlays::default(),
            launch_tx,
            launch_rx,
            starting: HashMap::new(),
            running: HashMap::new(),
            suite_rx: {
                let (tx, rx) = channel();
                let wake = ctx.clone();
                motion_theme::suite::watch(move |s| {
                    let _ = tx.send(s);
                    wake.request_repaint();
                });
                rx
            },
            test: Default::default(),
            scan_rx: None,
            last_scan: 0.0,
            scanned_once: false,
            store_status: Vec::new(),
            was_focused: true,
            fetcher: crate::metadata::Fetcher::new(&ctx, crate::metadata::Keys::default()),
            folder_pick: None,
            rescan_after: false,
            lib_view: LibView::All,
            collections: Vec::new(),
            page_sessions: None,
            // Test copies never make a tray icon or listen on the pipe (they'd
            // get in the way of your own MotionPlay).
            tray: if crate::test_offscreen() { None } else { crate::tray::Tray::create(&ctx) },
            pipe_rx: (!crate::test_offscreen()).then(|| crate::window::listen(&ctx)),
            pending: startup.commands,
            hide_frames: if startup.background { 2 } else { 0 },
            big: None,
            pad_rx: None,
            discord: None,
        };
        app.pad_rx = crate::gamepad::start(&ctx);
        app.restart_discord();
        if app.settings.start_big_picture && !startup.background {
            app.pending.push(crate::commands::Command::BigPicture);
        }
        app.collections = app.db.collections();
        app.fetcher.set_keys(app.keys());
        if let Some(problem) = db_problem {
            app.toast(problem, 0.0);
        }
        app.test_seed();
        app.apply_theme(&ctx);
        app.start_scan(0.0);
        app.queue_missing();
        app
    }

    // ------------------------------------------------------------ details + artwork

    pub fn keys(&self) -> crate::metadata::Keys {
        crate::metadata::Keys {
            steamgriddb: self.settings.steamgriddb_key.clone(),
            igdb_id: self.settings.igdb_client_id.clone(),
            igdb_secret: self.settings.igdb_client_secret.clone(),
        }
    }

    /// Keys changed in Settings: hand them to the workers and look again.
    pub fn keys_changed(&mut self) {
        self.fetcher.set_keys(self.keys());
        self.db.reset_fetch_times();
        self.reload_games();
        self.queue_missing();
    }

    /// Looks everything up again (your own edits and artwork stay).
    pub fn refresh_all(&mut self, now: f64) {
        self.db.reset_fetch_times();
        self.reload_games();
        let before = self.fetcher.pending();
        self.queue_missing_with(true);
        let n = self.fetcher.pending() - before;
        self.toast(format!("Looking up details and artwork for {n} game{}…", if n == 1 { "" } else { "s" }), now);
    }

    pub fn game_ref(game: &Game) -> crate::metadata::GameRef {
        crate::metadata::GameRef {
            id: game.id,
            provider: game.provider.clone(),
            provider_game_id: game.provider_game_id.clone(),
            name: game.name.clone(),
        }
    }

    /// Queues lookups for games missing details or artwork.
    pub fn queue_missing(&mut self) {
        self.queue_missing_with(false);
    }

    fn queue_missing_with(&mut self, everything: bool) {
        if !(self.settings.auto_fetch || everything) || std::env::var_os("MOTIONPLAY_NO_FETCH").is_some() {
            return;
        }
        let now = crate::paths::now_secs();
        let sgdb = self.fetcher.has_sgdb_key();
        let mut jobs = Vec::new();
        for g in &self.games {
            let meta = match g.meta_fetched_at {
                None | Some(0) => true,
                // Looked before and found nothing: try again now and then.
                Some(t) => g.details.description.is_empty() && g.details.developer.is_empty() && now - t > RETRY_LOOKUP_SECS,
            };
            let art_due = g.art_checked_at.is_none_or(|t| now - t > RETRY_LOOKUP_SECS);
            let art: Vec<crate::game::ArtKind> = if art_due {
                crate::game::ArtKind::ALL
                    .into_iter()
                    .filter(|k| *k != crate::game::ArtKind::Icon || sgdb)
                    .filter(|k| !g.art(*k).is_some_and(|f| crate::paths::resolve(f).is_file()))
                    .collect()
            } else {
                Vec::new()
            };
            jobs.push((Self::game_ref(g), meta, art));
        }
        for (g, meta, art) in jobs {
            self.fetcher.fill(g, meta, art);
        }
    }

    fn poll_fetcher(&mut self) {
        let results = self.fetcher.poll();
        if results.is_empty() {
            return;
        }
        let mut changed = false;
        for done in results {
            match done {
                crate::metadata::Done::Filled { game_id, meta, art, art_checked } => {
                    match meta {
                        crate::metadata::MetaResult::Found(f) => {
                            let _ = self.db.save_metadata(game_id, &f);
                        }
                        crate::metadata::MetaResult::NotFound => self.db.mark_no_metadata(game_id),
                        crate::metadata::MetaResult::Skipped | crate::metadata::MetaResult::Failed => {}
                    }
                    for (kind, path, source) in art {
                        let _ = self.db.set_found_art(game_id, kind, &crate::paths::to_stored(&path), source);
                    }
                    if art_checked {
                        self.db.mark_art_checked(game_id);
                    }
                    changed = true;
                }
                other => {
                    if let Some(ed) = &mut self.editor {
                        ed.take_fetch_result(other);
                    }
                }
            }
        }
        if changed {
            self.reload_games();
        }
    }

    // ------------------------------------------------------------ store scans

    pub fn is_scanning(&self) -> bool {
        self.scan_rx.is_some()
    }

    /// Looks for games in every store (in the background).
    pub fn start_scan(&mut self, now: f64) {
        if self.scan_rx.is_some() || std::env::var_os("MOTIONPLAY_NO_SCAN").is_some() {
            return;
        }
        providers::gog::USE_GALAXY.store(self.settings.gog_use_galaxy, std::sync::atomic::Ordering::Relaxed);
        let ctx = providers::ScanCtx {
            steam_api_key: self.settings.steam_api_key.clone(),
            steam_id: self.settings.steam_id.clone(),
            game_folders: self.settings.game_folders.iter().map(PathBuf::from).collect(),
            ..Default::default()
        };
        self.last_scan = now;
        self.scan_rx = Some(crate::scan::spawn(&self.ctx, ctx));
    }

    /// Adds a game folder chosen in Settings, and looks through it.
    fn poll_folder_pick(&mut self, now: f64) {
        let Some(rx) = &self.folder_pick else { return };
        let Ok(result) = rx.try_recv() else { return };
        self.folder_pick = None;
        let Some(dir) = result else { return };
        let text = dir.display().to_string();
        if self.settings.game_folders.iter().any(|f| f.eq_ignore_ascii_case(&text)) {
            self.toast("That folder is already in the list.", now);
            return;
        }
        let found = providers::folders::scan_folder(&dir).len();
        self.settings.game_folders.push(text);
        self.settings_changed(false);
        self.toast(
            match found {
                0 => "No games found in that folder (each game should be in a folder of its own inside it).".to_string(),
                1 => "Found 1 game in that folder.".to_string(),
                n => format!("Found {n} games in that folder."),
            },
            now,
        );
        self.scan_soon(now);
    }

    /// Scans now, or (if a scan with old settings is running) right after it.
    pub fn scan_soon(&mut self, now: f64) {
        if self.scan_rx.is_some() {
            self.rescan_after = true;
        } else {
            self.start_scan(now);
        }
    }

    fn poll_scan(&mut self, ctx: &egui::Context, now: f64) {
        self.poll_folder_pick(now);
        if self.rescan_after && self.scan_rx.is_none() {
            self.rescan_after = false;
            self.start_scan(now);
        }
        // Coming back to the window: look again (you may have installed something).
        let focused = ctx.input(|i| i.focused);
        if focused && !self.was_focused && now - self.last_scan > RESCAN_ON_FOCUS_SECS {
            self.start_scan(now);
        }
        self.was_focused = focused;

        let Some(rx) = &self.scan_rx else { return };
        let Ok(results) = rx.try_recv() else { return };
        self.scan_rx = None;
        let first = !self.scanned_once;
        self.scanned_once = true;
        let mut added = 0;
        let mut problems = Vec::new();
        self.store_status.clear();
        for r in results {
            let mut status = StoreStatus {
                name: r.name,
                availability: r.availability.clone(),
                installed: 0,
                owned: 0,
                problem: r.owned_problem.clone(),
            };
            // A game you added yourself isn't added again from a game folder.
            let mut r = r;
            if r.provider == providers::folders::ID {
                let mine: Vec<String> = self
                    .games
                    .iter()
                    .filter(|g| g.provider == providers::manual::ID)
                    .map(|g| ManualLaunch::from_game(g).target.trim().trim_matches('"').to_lowercase())
                    .collect();
                if let Ok(list) = &mut r.games {
                    list.retain(|g| !mine.contains(&g.provider_game_id));
                }
            }
            match &r.games {
                Ok(games) => {
                    status.installed = games.iter().filter(|g| g.installed).count();
                    status.owned = if r.owned_known { games.len() } else { 0 };
                    match self.db.sync_provider(r.provider, games, r.owned_known) {
                        Ok(rep) => added += rep.added,
                        Err(e) => problems.push(format!("{}: {e}", r.name)),
                    }
                }
                Err(e) => {
                    status.problem = Some(e.clone());
                    problems.push(format!("{}: {e}", r.name));
                }
            }
            if let Some(p) = &r.owned_problem {
                problems.push(p.clone());
            }
            self.store_status.push(status);
        }
        self.reload_games();
        self.queue_missing();
        if let Some(p) = problems.first() {
            self.toast(p.clone(), now);
        } else if added > 0 {
            let what = if added == 1 { "1 game".to_string() } else { format!("{added} games") };
            self.toast(if first { format!("Found {what} in your stores.") } else { format!("Found {what} more.") }, now);
        }
    }

    // ------------------------------------------------------------ theme + backdrop

    fn current_theme(&self) -> Theme {
        motion_theme::find(&self.themes, &self.settings.theme).clone()
    }

    /// Applies the chosen theme straight away (start-up, backdrop change).
    pub fn apply_theme(&mut self, ctx: &egui::Context) {
        let theme = self.current_theme();
        self.target_pal = Palette::from_theme(&theme);
        self.pal = self.target_pal.clone();
        self.fade_from = None;
        self.pal.apply_to(ctx);
        self.apply_backdrop();
    }

    /// Switches theme with a short crossfade. `share`: also tell the other Motion apps.
    pub fn set_theme(&mut self, id: String, ctx: &egui::Context, share: bool) {
        if id == self.settings.theme {
            return;
        }
        self.settings.theme = id;
        self.settings.save();
        if share && self.settings.follow_suite {
            self.write_suite();
        }
        let now = ctx.input(|i| i.time);
        self.fade_from = (!self.reduced).then(|| (self.pal.clone(), now));
        self.target_pal = Palette::from_theme(&self.current_theme());
        if self.fade_from.is_none() {
            self.pal = self.target_pal.clone();
            self.pal.apply_to(ctx);
        }
        self.apply_backdrop();
        ctx.request_repaint();
    }

    pub fn apply_backdrop(&mut self) {
        if self.hwnd == 0 {
            return;
        }
        let pal = &self.target_pal;
        // winit owns the window's light/dark flag (it would undo ours), so tell it too.
        let theme = if pal.dark { egui::SystemTheme::Dark } else { egui::SystemTheme::Light };
        self.ctx.send_viewport_cmd(egui::ViewportCommand::SetTheme(theme));
        // Mica only under dark themes: over Mica, Windows draws the title bar
        // dark whatever we ask, and colouring it ourselves switches Mica off,
        // so light themes get a clean solid window with a matching title bar.
        let want = self.settings.glass && pal.dark && motion_ui::winprefs::transparency_enabled();
        self.glass = motion_ui::win::set_mica(self.hwnd, want, pal.dark);
        if !self.glass {
            let bg = pal.background;
            let fg = pal.text;
            motion_ui::win::style_title_bar(self.hwnd, pal.dark, [bg.r(), bg.g(), bg.b()], [fg.r(), fg.g(), fg.b()]);
        }
    }

    fn step_theme_fade(&mut self, ctx: &egui::Context, now: f64) {
        let Some((from, since)) = &self.fade_from else { return };
        let t = anim::ease_in_out_cubic(anim::progress(now, *since, THEME_FADE_SECS, false));
        self.pal = ui::blend(from, &self.target_pal, t);
        if t >= 1.0 {
            self.pal = self.target_pal.clone();
            self.fade_from = None;
        } else {
            ctx.request_repaint();
        }
        self.pal.apply_to(ctx);
    }

    /// Saves settings after a change on the Settings page.
    pub fn settings_changed(&mut self, share: bool) {
        self.reduced = self.settings.reduced_motion();
        self.settings.save();
        if share && self.settings.follow_suite {
            self.write_suite();
        }
    }

    /// Shares the theme and motion setting with the other Motion apps.
    pub fn write_suite(&self) {
        let current = motion_theme::suite::load().unwrap_or_default();
        let suite = motion_theme::suite::Suite {
            theme: Some(self.settings.theme.clone()),
            animations: Some(self.settings.animations.as_str().to_string()),
            written_by: Some(crate::APP_NAME.to_string()),
        };
        // Only write when something changed, so apps don't bounce changes back and forth.
        if current.theme != suite.theme || current.animations != suite.animations {
            let _ = motion_theme::suite::save(&suite);
        }
    }

    /// Another Motion app changed the shared look: follow it.
    fn follow_suite(&mut self, ctx: &egui::Context) {
        while let Ok(suite) = self.suite_rx.try_recv() {
            if !self.settings.follow_suite {
                continue;
            }
            if let Some(theme) = suite.theme.filter(|t| *t != self.settings.theme) {
                if self.themes.iter().any(|x| x.id == theme) {
                    self.set_theme(theme, ctx, false);
                }
            }
            if let Some(a) = suite.animations.as_deref().and_then(Animations::parse) {
                if a != self.settings.animations {
                    self.settings.animations = a;
                    self.settings_changed(false);
                }
            }
        }
    }

    /// Fill for the main area: solid, or slightly see-through over Mica.
    pub fn content_fill(&self) -> Color32 {
        if self.glass {
            self.pal.background.gamma_multiply(0.86)
        } else {
            self.pal.background
        }
    }

    pub fn sidebar_fill(&self) -> Color32 {
        if self.glass {
            mix(self.pal.background, self.pal.surface, 0.2).gamma_multiply(0.55)
        } else {
            mix(self.pal.background, self.pal.surface, 0.28)
        }
    }

    pub fn hwnd(&self) -> isize {
        self.hwnd
    }

    // ------------------------------------------------------------ library

    /// The games the grid shows: not hidden, matching the search, sorted.
    pub fn visible_games(&self) -> Vec<Game> {
        let words: Vec<String> = self.search.split_whitespace().map(|w| w.to_lowercase()).collect();
        let mut shown: Vec<Game> = self
            .games
            .iter()
            .filter(|g| !g.hidden)
            .filter(|g| match self.lib_view {
                LibView::All => true,
                LibView::Favourites => g.favourite,
                LibView::Collection(c) => g.collections.contains(&c),
            })
            .filter(|g| self.settings.store_filter.as_ref().is_none_or(|s| *s == g.provider))
            .filter(|g| !self.settings.installed_only || g.installed)
            .filter(|g| self.settings.genre_filter.as_ref().is_none_or(|want| g.details.genres.iter().any(|x| x.eq_ignore_ascii_case(want))))
            .filter(|g| {
                let name = g.name.to_lowercase();
                words.iter().all(|w| name.contains(w.as_str()))
            })
            .cloned()
            .collect();
        match self.settings.sort {
            Sort::Name => shown.sort_by(|a, b| a.sort_name.cmp(&b.sort_name)),
            Sort::RecentlyPlayed => shown.sort_by(|a, b| {
                b.last_played.unwrap_or(0).cmp(&a.last_played.unwrap_or(0)).then_with(|| a.sort_name.cmp(&b.sort_name))
            }),
            Sort::RecentlyAdded => shown.sort_by(|a, b| b.added_at.cmp(&a.added_at).then_with(|| b.id.cmp(&a.id))),
            Sort::MostPlayed => shown.sort_by(|a, b| b.total_playtime().cmp(&a.total_playtime()).then_with(|| a.sort_name.cmp(&b.sort_name))),
        }
        shown
    }

    /// Every genre in the library (for the genre filter), A–Z.
    pub fn genres(&self) -> Vec<String> {
        let mut out: Vec<String> = Vec::new();
        for g in self.games.iter().filter(|g| !g.hidden) {
            for genre in &g.details.genres {
                if !out.iter().any(|x| x.eq_ignore_ascii_case(genre)) {
                    out.push(genre.clone());
                }
            }
        }
        out.sort_by_key(|g| g.to_lowercase());
        out
    }

    pub fn game(&self, id: i64) -> Option<&Game> {
        self.games.iter().find(|g| g.id == id)
    }

    fn reload_games(&mut self) {
        self.games = self.db.load_games();
        self.collections = self.db.collections();
        if self.selected.is_some_and(|id| self.game(id).is_none()) {
            self.selected = None;
        }
        if let LibView::Collection(c) = self.lib_view {
            if !self.collections.iter().any(|x| x.id == c) {
                self.lib_view = LibView::All;
            }
        }
        if let Route::Game(id) = self.route {
            if self.game(id).is_none() {
                self.route = Route::Library;
            }
        }
        self.page_sessions = None; // reloaded by the game page when needed
    }

    /// For the test hook: reload after writing to the database directly.
    pub fn reload_for_tests(&mut self) {
        self.reload_games();
    }

    // ------------------------------------------------------------ game page, favourites, collections

    pub fn open_game(&mut self, id: i64, now: f64) {
        self.selected = Some(id);
        self.go(Route::Game(id), now);
    }

    /// The game page's latest sessions (loaded once per visit).
    pub fn recent_sessions(&mut self, id: i64) -> Vec<crate::db::Session> {
        if self.page_sessions.as_ref().is_none_or(|(g, _)| *g != id) {
            self.page_sessions = Some((id, self.db.sessions_for(id, 6)));
        }
        self.page_sessions.as_ref().map(|(_, s)| s.clone()).unwrap_or_default()
    }

    pub fn toggle_favourite(&mut self, id: i64) {
        let on = !self.game(id).is_some_and(|g| g.favourite);
        self.db.set_favourite(id, on);
        self.reload_games();
    }

    pub fn set_in_collection(&mut self, collection: i64, game: i64, on: bool) {
        self.db.set_in_collection(collection, game, on);
        self.reload_games();
    }

    /// Makes a collection (and puts a game in it, when one is given).
    pub fn create_collection(&mut self, name: &str, game: Option<i64>, now: f64) {
        match self.db.create_collection(name) {
            Ok(id) => {
                if let Some(g) = game {
                    self.db.set_in_collection(id, g, true);
                }
                self.reload_games();
                if game.is_none() {
                    self.lib_view = LibView::Collection(id);
                    self.go(Route::Library, now);
                }
                self.toast(format!("Made the collection “{}”.", name.trim()), now);
            }
            Err(e) => self.toast(format!("Couldn't make the collection: {e}"), now),
        }
    }

    pub fn rename_collection(&mut self, id: i64, name: &str, now: f64) {
        if let Err(e) = self.db.rename_collection(id, name) {
            self.toast(format!("Couldn't rename it: {e}"), now);
        }
        self.reload_games();
    }

    pub fn delete_collection(&mut self, id: i64, now: f64) {
        let name = self.collections.iter().find(|c| c.id == id).map(|c| c.name.clone()).unwrap_or_default();
        match self.db.delete_collection(id) {
            Ok(()) => self.toast(format!("Deleted “{name}”. Its games are still in your library."), now),
            Err(e) => self.toast(format!("Couldn't delete it: {e}"), now),
        }
        if self.lib_view == LibView::Collection(id) {
            self.lib_view = LibView::All;
        }
        self.reload_games();
    }

    /// Shows the library: all games, favourites, or a collection.
    pub fn show_library(&mut self, view: LibView, now: f64) {
        if self.lib_view != view {
            self.lib_view = view;
            self.library_since = Some(now); // cards cascade in again
            self.route_since = now;
        }
        self.go(Route::Library, now);
    }

    /// The gradient behind a cover-less game (rebuilt when switching light/dark).
    pub fn tile(&mut self, game: &Game) -> egui::TextureHandle {
        if self.tiles_dark != self.pal.dark {
            self.tiles.clear();
            self.tiles_dark = self.pal.dark;
        }
        let dark = self.pal.dark;
        let ctx = self.ctx.clone();
        self.tiles
            .entry(game.id)
            .or_insert_with(|| ctx.load_texture(format!("tile-{}", game.id), ui::gradient_tile(&game.name, dark), crate::artwork::texture_options()))
            .clone()
    }

    /// The file whose icon stands in for missing cover art.
    pub fn icon_file(game: &Game) -> Option<PathBuf> {
        providers::find(&game.provider).icon_file(game)
    }

    // ------------------------------------------------------------ launching

    pub fn is_starting(&self, id: i64) -> bool {
        self.starting.contains_key(&id)
    }

    pub fn is_running(&self, id: i64) -> bool {
        self.running.contains_key(&id)
    }

    /// Starts a game through its provider.
    pub fn play(&mut self, id: i64, now: f64) {
        let Some(game) = self.game(id).cloned() else { return };
        if self.is_starting(id) {
            return;
        }
        if self.is_running(id) {
            self.toast(format!("{} is already running.", game.name), now);
            return;
        }
        if !game.installed {
            self.install(id, now);
            return;
        }
        match providers::find(&game.provider).launch(&game) {
            Ok(plan) => {
                self.starting.insert(id, now);
                launch::start(&self.ctx, self.launch_tx.clone(), id, plan, Self::game_folder(&game));
            }
            Err(why) => self.toast(why, now),
        }
    }

    /// The folder the game's own process runs from (watched for play time).
    pub fn game_folder(game: &Game) -> Option<PathBuf> {
        if matches!(game.provider.as_str(), providers::manual::ID | providers::folders::ID) {
            let l = ManualLaunch::from_game(game);
            if !l.cwd.trim().is_empty() {
                return Some(PathBuf::from(l.cwd.trim()));
            }
            let t = PathBuf::from(l.target.trim().trim_matches('"'));
            let ext = t.extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default();
            // A shortcut's own folder (the Desktop, say) isn't the game's folder.
            return matches!(ext.as_str(), "exe" | "bat" | "cmd").then(|| t.parent().map(Path::to_path_buf)).flatten();
        }
        game.install_dir.as_deref().map(PathBuf::from).filter(|d| d.is_dir())
    }

    fn poll_launches(&mut self, ctx: &egui::Context, now: f64) {
        while let Ok(event) = self.launch_rx.try_recv() {
            match event {
                LaunchEvent::Started { game_id } => {
                    let when = crate::paths::now_secs();
                    self.db.set_last_played(game_id, when);
                    if let Some(g) = self.games.iter_mut().find(|g| g.id == game_id) {
                        g.last_played = Some(when);
                    }
                    // Step aside while you play: into the tray (or minimised without one).
                    if self.settings.minimise_on_launch && !crate::test_offscreen() {
                        if self.tray.is_some() {
                            crate::window::hide();
                        } else {
                            crate::window::minimise();
                        }
                    }
                }
                LaunchEvent::Playing { game_id, since } => {
                    self.starting.remove(&game_id);
                    self.running.insert(game_id, since);
                    if let (Some(d), Some(g)) = (&self.discord, self.game(game_id)) {
                        d.playing(&g.name, &crate::ui::game_page::store_label(&g.provider), since);
                    }
                }
                LaunchEvent::Failed { game_id, why } => {
                    self.starting.remove(&game_id);
                    self.toast(why, now);
                }
                LaunchEvent::Exited { game_id, session } => {
                    self.starting.remove(&game_id);
                    self.running.remove(&game_id);
                    if let Some(d) = &self.discord {
                        d.clear();
                    }
                    if let Some((start, end)) = session {
                        if self.db.add_session(game_id, start, end) {
                            let name = self.game(game_id).map(|g| g.name.clone()).unwrap_or_default();
                            self.reload_games();
                            self.toast(format!("You played {name} for {}.", crate::game::playtime_text(end - start)), now);
                        }
                    }
                }
            }
        }
        // Untracked launches stop saying "Starting…" after a few seconds.
        let before = self.starting.len();
        self.starting.retain(|_, since| now - *since < STARTING_SECS);
        if !self.starting.is_empty() {
            ctx.request_repaint_after(std::time::Duration::from_millis(500));
        } else if before > 0 {
            ctx.request_repaint();
        }
    }

    // ------------------------------------------------------------ add / edit / remove

    pub fn open_editor_new(&mut self, target: Option<&Path>, now: f64) {
        self.editor = Some(Editor::new_game(target, now));
    }

    pub fn open_editor_for(&mut self, id: i64, now: f64) {
        if let Some(game) = self.game(id).cloned() {
            let fetched = self.db.fetched_details(id);
            self.editor = Some(Editor::edit(&game, fetched, now));
        }
    }

    /// Saves the editor's game. Returns an error to show in the dialog.
    pub fn save_editor(&mut self, ed: &Editor, now: f64) -> Result<(), String> {
        let launch = ed.launch();
        let name = ed.name.trim().to_string();
        let id = match ed.game_id {
            None => {
                let game = self.db.upsert_game(&providers::manual::new_game(&name, &launch))?;
                self.selected = Some(game.id);
                self.reveal_selected = true;
                self.toast(format!("Added {name} to your library."), now);
                game.id
            }
            Some(id) => {
                let mut game = self.game(id).cloned().ok_or("This game isn't in the library any more.")?;
                game.name = name.clone();
                if game.provider == providers::manual::ID {
                    game.launch = launch.to_json();
                    game.install_dir = ed.install_dir();
                }
                self.db.update_game(&game)?;
                game.id
            }
        };
        for (kind, choice) in &ed.art {
            match choice {
                ui::editor::CoverChoice::Keep => {}
                ui::editor::CoverChoice::Remove => self.replace_art(id, *kind, None)?,
                ui::editor::CoverChoice::New(path) => self.replace_art(id, *kind, Some(path))?,
            }
        }
        // Detail edits: a box left empty, or matching what was found, follows the fetched value.
        let edits: Vec<(&str, Option<String>)> = ed
            .detail_edits()
            .into_iter()
            .map(|(field, typed, fetched)| {
                let typed = typed.trim().to_string();
                let same = if field == "genres" {
                    crate::game::split_genres(&typed) == crate::game::split_genres(&fetched)
                } else {
                    typed == fetched.trim()
                };
                (field, (!typed.is_empty() && !same).then_some(typed))
            })
            .collect();
        self.db.set_overrides(id, &edits)?;
        self.reload_games();
        if ed.game_id.is_none() {
            self.queue_missing();
        }
        Ok(())
    }

    /// Copies a picture into MotionPlay's own folder as the game's artwork (so
    /// it keeps working if the original moves), or removes that artwork.
    pub fn replace_art(&mut self, id: i64, kind: crate::game::ArtKind, source: Option<&Path>) -> Result<(), String> {
        let old = self.game(id).and_then(|g| g.art(kind).cloned()).map(|c| crate::paths::resolve(&c));
        match source {
            Some(src) => {
                let ext = src.extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_else(|| "png".into());
                let dir = crate::paths::art_dir(id);
                std::fs::create_dir_all(&dir).map_err(|e| format!("Couldn't save the picture: {e}"))?;
                // A new name each time, so nothing shows a stale cached picture.
                let dest = dir.join(format!("{}-{}.{ext}", kind.key(), crate::paths::now_secs()));
                std::fs::copy(src, &dest).map_err(|e| format!("Couldn't copy the picture: {e}"))?;
                self.db.set_user_art(id, kind, Some(&crate::paths::to_stored(&dest)))?;
            }
            None => self.db.set_user_art(id, kind, None)?,
        }
        if let Some(old) = old {
            self.art.forget(&old);
            // Only ever delete pictures MotionPlay saved itself.
            if old.starts_with(crate::paths::art_dir(id)) {
                let _ = std::fs::remove_file(&old);
            }
        }
        Ok(())
    }

    pub fn ask_remove(&mut self, id: i64, now: f64) {
        if let Some(g) = self.game(id) {
            self.overlay.confirm = Some(ui::overlay::Confirm::new(id, g.name.clone(), now));
        }
    }

    /// Removes a game from the library. Its files are never touched.
    pub fn remove_game(&mut self, id: i64, now: f64) {
        let name = self.game(id).map(|g| g.name.clone()).unwrap_or_default();
        match self.db.delete_game(id) {
            Ok(()) => {
                let dir = crate::paths::art_dir(id);
                if dir.starts_with(crate::paths::cache_dir()) {
                    let _ = std::fs::remove_dir_all(dir);
                }
                self.tiles.remove(&id);
                self.reload_games();
                self.toast(format!("Removed {name} from your library."), now);
            }
            Err(e) => self.toast(format!("Couldn't remove {name}: {e}"), now),
        }
    }

    /// Opens the folder a game's file is in, with the file selected (or its
    /// install folder, for store games).
    pub fn open_location(&mut self, id: i64, now: f64) {
        let Some(game) = self.game(id).cloned() else { return };
        if let Some(path) = Self::icon_file(&game).filter(|p| p.exists()) {
            let _ = std::process::Command::new("explorer.exe").arg(format!("/select,{}", path.display())).spawn();
            return;
        }
        match game.install_dir.as_deref().map(PathBuf::from).filter(|d| d.is_dir()) {
            Some(dir) => {
                let _ = std::process::Command::new("explorer.exe").arg(&dir).spawn();
            }
            None => self.toast(format!("{} doesn't have a folder on this PC.", game.name), now),
        }
    }

    /// Hands an install to the game's store.
    pub fn install(&mut self, id: i64, now: f64) {
        let Some(game) = self.game(id).cloned() else { return };
        match providers::find(&game.provider).install(&game) {
            Ok(()) => self.toast(format!("Opening {} to install {}…", providers::find(&game.provider).display_name(), game.name), now),
            Err(e) => self.toast(e, now),
        }
    }

    /// Hands an uninstall to the game's store (which asks for confirmation itself).
    pub fn uninstall(&mut self, id: i64, now: f64) {
        let Some(game) = self.game(id).cloned() else { return };
        if let Err(e) = providers::find(&game.provider).uninstall(&game) {
            self.toast(e, now);
        }
    }

    pub fn open_store_page(&mut self, id: i64, now: f64) {
        let Some(game) = self.game(id).cloned() else { return };
        match providers::find(&game.provider).store_page(&game) {
            Some(url) => {
                if let Err(e) = providers::open_link(&url) {
                    self.toast(e, now);
                }
            }
            None => self.toast(format!("{} has no store page.", game.name), now),
        }
    }

    pub fn set_hidden(&mut self, id: i64, hidden: bool, now: f64) {
        let name = self.game(id).map(|g| g.name.clone()).unwrap_or_default();
        self.db.set_hidden(id, hidden);
        self.reload_games();
        if hidden {
            self.toast(format!("{name} is hidden. Bring it back in Settings › Library."), now);
        }
    }

    pub fn unhide_all(&mut self, now: f64) {
        let n = self.db.unhide_all();
        self.reload_games();
        self.toast(format!("{n} game{} shown again.", if n == 1 { " is" } else { "s are" }), now);
    }

    /// Several game files dropped at once: add them all.
    fn add_many(&mut self, files: &[PathBuf], now: f64) {
        let mut added = 0;
        for f in files {
            let launch = ManualLaunch { target: f.display().to_string(), ..Default::default() };
            let name = providers::manual::suggest_name(&launch.target);
            if let Ok(g) = self.db.upsert_game(&providers::manual::new_game(&name, &launch)) {
                added += 1;
                self.selected = Some(g.id);
            }
        }
        self.reload_games();
        self.reveal_selected = true;
        self.toast(format!("Added {added} game{} to your library.", if added == 1 { "" } else { "s" }), now);
    }

    /// Test copies only (MOTIONPLAY_TEST_OFFSCREEN): `MOTIONPLAY_TEST_ADD` adds
    /// games at start-up, as `target`, `target>cover picture` and/or `…|Name`, separated by `;`.
    fn test_seed(&mut self) {
        if !crate::test_offscreen() || !self.games.is_empty() {
            return;
        }
        let Some(list) = std::env::var_os("MOTIONPLAY_TEST_ADD") else { return };
        for entry in list.to_string_lossy().split(';').filter(|e| !e.trim().is_empty()) {
            let (entry, given_name) = entry.split_once('|').map_or((entry, None), |(e, n)| (e, Some(n.trim().to_string())));
            let (target, cover) = entry.split_once('>').map_or((entry, None), |(t, c)| (t, Some(c)));
            let launch = ManualLaunch { target: target.trim().to_string(), ..Default::default() };
            let mut name = given_name.unwrap_or_else(|| providers::manual::suggest_name(&launch.target));
            if name.is_empty() {
                name = launch.target.clone();
            }
            if let Ok(g) = self.db.upsert_game(&providers::manual::new_game(&name, &launch)) {
                if let Some(c) = cover {
                    let _ = self.replace_art(g.id, crate::game::ArtKind::Cover, Some(Path::new(c.trim())));
                }
            }
        }
        self.reload_games();
    }

    /// Files dragged in from Explorer.
    fn handle_drops(&mut self, ctx: &egui::Context, now: f64) {
        let dropped: Vec<PathBuf> = ctx.input(|i| i.raw.dropped_files.iter().map(|f| f.path().to_path_buf()).collect());
        if dropped.is_empty() {
            return;
        }
        // Into an open dialog: a picture becomes the cover, a game file the target.
        if let Some(ed) = &mut self.editor {
            for p in &dropped {
                ed.take_dropped(p);
            }
            return;
        }
        let files: Vec<PathBuf> = dropped.iter().filter(|p| p.is_file()).cloned().collect();
        match files.len() {
            0 => self.toast("Drop a game's .exe or shortcut here to add it.", now),
            1 => self.open_editor_new(Some(&files[0]), now),
            _ => self.add_many(&files, now),
        }
        self.go(Route::Library, now);
    }

    // ------------------------------------------------------------ tray, commands, controller, Discord

    /// Starts (or stops) Discord Rich Presence to match Settings.
    pub fn restart_discord(&mut self) {
        let id = self.settings.discord_app_id.trim().to_string();
        self.discord = (self.settings.discord_presence && !id.is_empty() && !crate::test_offscreen()).then(|| crate::discord::Discord::start(id));
    }

    /// Carries out a command from the command line, a second launch or MotionLaunch.
    fn run_command(&mut self, cmd: crate::commands::Command, ctx: &egui::Context, now: f64) {
        use crate::commands::Command;
        match cmd {
            Command::Show => crate::window::show(ctx),
            Command::Launch(name) => match crate::commands::find_game(&self.games, &name).map(|g| g.id) {
                Some(id) => self.play(id, now),
                None => {
                    crate::window::show(ctx);
                    self.toast(format!("No game called “{name}” in your library."), now);
                }
            },
            Command::OpenGame(name) => {
                crate::window::show(ctx);
                match crate::commands::find_game(&self.games, &name).map(|g| g.id) {
                    Some(id) => self.open_game(id, now),
                    None => self.toast(format!("No game called “{name}” in your library."), now),
                }
            }
            Command::BigPicture => {
                crate::window::show(ctx);
                self.open_big_picture(ctx, now);
            }
        }
    }

    /// The tray, commands, closing to the tray and starting hidden.
    fn tray_and_window(&mut self, ctx: &egui::Context, now: f64) {
        // Started in the background: eframe shows the window once; hide it.
        if self.hide_frames > 0 {
            self.hide_frames -= 1;
            if self.hide_frames == 0 {
                crate::window::hide();
            } else {
                ctx.request_repaint();
            }
        }
        for cmd in std::mem::take(&mut self.pending) {
            self.run_command(cmd, ctx, now);
        }
        let from_pipe: Vec<_> = self.pipe_rx.as_ref().map(|rx| rx.try_iter().collect()).unwrap_or_default();
        for cmd in from_pipe {
            self.run_command(cmd, ctx, now);
        }
        if let Some(tray) = &self.tray {
            let mut cmds = Vec::new();
            while let Some(c) = tray.next_command() {
                cmds.push(c);
            }
            for c in cmds {
                match c {
                    crate::tray::TrayCommand::Play(id) => self.play(id, now),
                    crate::tray::TrayCommand::BigPicture => self.open_big_picture(ctx, now),
                    crate::tray::TrayCommand::Settings => self.go(Route::Settings, now),
                    crate::tray::TrayCommand::Show | crate::tray::TrayCommand::Quit => {}
                }
            }
        }
        // Recently played games in the tray menu, and what's playing in its tooltip.
        let mut recent: Vec<&Game> = self.games.iter().filter(|g| !g.hidden && g.installed && g.last_played.is_some()).collect();
        recent.sort_by_key(|g| std::cmp::Reverse(g.last_played));
        let recent: Vec<(i64, String)> = recent.into_iter().take(crate::tray::RECENT).map(|g| (g.id, g.name.clone())).collect();
        let playing = self.running.keys().next().and_then(|id| self.game(*id)).map(|g| g.name.clone());
        if let Some(tray) = &mut self.tray {
            tray.set_recent(recent);
            tray.set_tooltip(&match playing {
                Some(name) => format!("MotionPlay: playing {name}"),
                None => "MotionPlay".to_string(),
            });
        }
        // Closing the window keeps MotionPlay in the tray.
        if ctx.input(|i| i.viewport().close_requested()) && self.settings.close_to_tray && self.tray.is_some() {
            ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
            if self.big.is_some() {
                self.big = None;
                ctx.send_viewport_cmd(egui::ViewportCommand::Fullscreen(false));
            }
            crate::window::hide();
        }
    }

    /// Controller input: Big Picture gets it all; elsewhere it works like the arrow keys.
    fn controller(&mut self, ctx: &egui::Context, now: f64) {
        use crate::gamepad::{Pad, LISTEN};
        let in_front = ctx.input(|i| i.focused) && crate::window::is_visible();
        LISTEN.store(in_front, std::sync::atomic::Ordering::Relaxed);
        let pads: Vec<Pad> = self.pad_rx.as_ref().map(|rx| rx.try_iter().collect()).unwrap_or_default();
        if self.big.is_some() {
            self.big_picture_input(ctx, &pads, now);
            return;
        }
        if ctx.input(|i| i.key_pressed(Key::F11)) && self.editor.is_none() {
            self.open_big_picture(ctx, now);
        }
        for p in pads {
            if p == Pad::BigPicture {
                if self.settings.controller_shortcut {
                    self.open_big_picture(ctx, now);
                }
                continue;
            }
            // Turn the rest into key presses, so the pages need nothing new.
            let key = match p {
                Pad::Up => Key::ArrowUp,
                Pad::Down => Key::ArrowDown,
                Pad::Left => Key::ArrowLeft,
                Pad::Right => Key::ArrowRight,
                Pad::Confirm => Key::Enter,
                Pad::Back => Key::Escape,
                Pad::Favourite => Key::F,
                Pad::BigPicture => continue,
            };
            ctx.input_mut(|i| {
                i.events.push(egui::Event::Key { key, physical_key: None, pressed: true, repeat: false, modifiers: Default::default() });
                i.keys_down.insert(key);
            });
            // Y favourites the selected game.
            if p == Pad::Favourite {
                if let Some(id) = self.selected {
                    self.toggle_favourite(id);
                }
            }
        }
    }

    // ------------------------------------------------------------ navigation

    pub fn go(&mut self, route: Route, now: f64) {
        if self.route != route {
            self.route = route;
            self.route_since = now;
        }
    }

    pub fn toast(&mut self, text: impl Into<String>, now: f64) {
        self.overlay.toast = Some((text.into(), now));
    }

    fn handle_keys(&mut self, ctx: &egui::Context, now: f64) {
        if self.big.is_some() || self.editor.is_some() || self.overlay.confirm.is_some() || self.overlay.name.is_some() {
            return; // dialogs handle their own keys
        }
        // Back: Esc, Alt+Left or the mouse's back button, from a game page.
        let back = ctx.input(|i| {
            (i.key_pressed(Key::Escape) && ctx.memory(|m| m.focused().is_none()))
                || (i.modifiers.alt && i.key_pressed(Key::ArrowLeft))
                || i.pointer.button_pressed(egui::PointerButton::Extra1)
        });
        if back && matches!(self.route, Route::Game(_)) {
            self.reveal_selected = true;
            self.go(Route::Library, now);
            return;
        }
        if let Route::Game(id) = self.route {
            if ctx.input(|i| i.key_pressed(Key::Enter)) && ctx.memory(|m| m.focused().is_none()) {
                self.play(id, now);
            }
        }
        let (find, add) = ctx.input(|i| (i.modifiers.command && i.key_pressed(Key::F), i.modifiers.command && i.key_pressed(Key::N)));
        if find {
            self.go(Route::Library, now);
            self.focus_search = true;
        }
        if add {
            self.open_editor_new(None, now);
        }
        if self.route == Route::Library {
            self.grid_keys(ctx, now);
        }
    }
}

impl eframe::App for PlayApp {
    fn clear_color(&self, _visuals: &egui::Visuals) -> [f32; 4] {
        if self.glass {
            [0.0; 4] // let Mica show through
        } else {
            self.pal.background.to_normalized_gamma_f32()
        }
    }

    fn ui(&mut self, ui: &mut Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        let now = ctx.input(|i| i.time);
        self.art.poll(&ctx);
        self.follow_suite(&ctx);
        self.step_theme_fade(&ctx, now);
        self.poll_launches(&ctx, now);
        self.poll_scan(&ctx, now);
        self.poll_fetcher();
        self.handle_drops(&ctx, now);
        self.tray_and_window(&ctx, now);
        self.controller(&ctx, now);
        self.handle_keys(&ctx, now);
        if self.library_since.is_none() {
            self.library_since = Some(now);
        }
        let pal = self.pal.clone();

        egui::Panel::left("nav")
            .exact_size(SIDEBAR_WIDTH)
            .resizable(false)
            .frame(egui::Frame::new().fill(self.sidebar_fill()).inner_margin(Margin::symmetric(14, 0)))
            .show(ui, |ui| {
                // Just a right-hand edge, not a full outline.
                let r = ui.max_rect().expand2(vec2(14.0, 0.0));
                ui.painter().vline(r.right() - 0.5, r.y_range(), Stroke::new(1.0, pal.border));
                self.sidebar(ui, now);
            });

        // The game page runs edge to edge (its banner fills the top); other pages have margins.
        let route = self.route;
        let margin = if matches!(route, Route::Game(_)) {
            Margin::ZERO
        } else {
            Margin { left: 40, right: 40, top: 30, bottom: 0 }
        };
        egui::CentralPanel::default()
            .frame(egui::Frame::new().fill(self.content_fill()).inner_margin(margin))
            .show(ui, |ui| {
                let t = anim::progress(now, self.route_since, PAGE_SECS, self.reduced);
                if t < 1.0 {
                    ctx.request_repaint();
                }
                let e = anim::ease_out_cubic(t);
                ui.set_opacity(e);
                let salt = match route {
                    Route::Library => format!("library-{:?}", self.lib_view),
                    Route::Game(id) => format!("game-{id}"),
                    Route::Stats => "stats".to_string(),
                    Route::Settings => "settings".to_string(),
                };
                egui::ScrollArea::vertical()
                    .id_salt(salt)
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                        if !matches!(route, Route::Game(_)) {
                            ui.add_space(14.0 * (1.0 - e));
                        }
                        match route {
                            Route::Library => self.library_page(ui, now),
                            Route::Game(id) => self.game_page(ui, id, now, e),
                            Route::Stats => self.stats_page(ui, now),
                            Route::Settings => self.settings_page(ui, now),
                        }
                        ui.add_space(36.0);
                    });
            });

        self.draw_editor(&ctx, now);
        self.draw_overlays(&ctx, now);
        self.draw_big_picture(&ctx, now);
        self.run_test_hook(&ctx, now);
    }
}
