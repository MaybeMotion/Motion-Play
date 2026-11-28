//! The "Add a game" / "Edit game" dialog, in three tabs:
//!
//! * **General** – name, the file or link that starts it, launch options,
//!   start-in folder, and the cover.
//! * **Details** – description, developer, publisher, release date, genres.
//!   What's found online shows as grey hints; whatever you type wins and is
//!   kept when details are refreshed. Clear a box to go back to the found text.
//! * **Artwork** – cover, banner, logo and icon: your own file, or one picked
//!   from SteamGridDB (with your key).
//!
//! It scales in softly over a dimmed library, and accepts files dragged onto
//! it (a picture becomes the artwork shown, a game file becomes what it launches).

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::mpsc::Receiver;

use eframe::egui::{self, pos2, vec2, Align2, Color32, CornerRadius, Id, Key, Order, Rect, Sense, Shadow, Stroke, StrokeKind, Ui};
use motion_ui::anim;
use motion_ui::style::{mix, regular, semibold};

use super::{action_button, button_width, image_cover, image_fit, text_area, text_field, Glyph, Kind};
use crate::app::{PlayApp, SIDEBAR_WIDTH};
use crate::artwork::Art;
use crate::filedialog::{self, Pick};
use crate::game::{ArtKind, Details, Game};
use crate::metadata::sources::ArtOption;
use crate::metadata::{Done, GameRef};
use crate::providers::manual::{self, ManualLaunch};

const OPEN_SECS: f64 = 0.28;
const CLOSE_SECS: f64 = 0.2;
const IMAGE_EXTS: [&str; 5] = ["png", "jpg", "jpeg", "webp", "ico"];
const TABS: [&str; 3] = ["General", "Details", "Artwork"];
const DETAIL_FIELDS: [&str; 5] = ["description", "developer", "publisher", "release_date", "genres"];

#[derive(Clone, Debug, PartialEq)]
pub enum CoverChoice {
    Keep,
    New(PathBuf),
    Remove,
}

/// SteamGridDB's choices for one kind of artwork.
enum Options {
    Loading,
    Ready(Vec<ArtOption>),
    Failed(String),
}

pub struct Editor {
    /// None while adding a new game.
    pub game_id: Option<i64>,
    pub provider: String,
    provider_game_id: String,
    pub name: String,
    /// The name was filled in from the file (so picking another file updates it).
    name_auto: bool,
    pub target: String,
    pub args: String,
    pub cwd: String,
    /// What to do with each kind of artwork on Save.
    pub art: HashMap<ArtKind, CoverChoice>,
    /// The artwork the game has now (when editing).
    current_art: HashMap<ArtKind, PathBuf>,
    /// The detail boxes, in `DETAIL_FIELDS` order, and what was found online.
    details: [String; 5],
    fetched: Details,
    tab: usize,
    art_kind: ArtKind,
    options: HashMap<ArtKind, Options>,
    /// The online picture being downloaded, and the one picked per kind.
    downloading: Option<(ArtKind, String)>,
    picked_url: HashMap<ArtKind, String>,
    error: Option<String>,
    since: f64,
    /// When it started closing, and whether it was saved.
    closing: Option<(f64, bool)>,
    picking: Option<(Pick, ArtKind, Receiver<Option<PathBuf>>)>,
    focus_first: bool,
    /// The preview's gradient, and the name it was made for.
    tile: Option<(String, egui::TextureHandle)>,
}

impl Editor {
    fn blank(now: f64) -> Self {
        Self {
            game_id: None,
            provider: manual::ID.to_string(),
            provider_game_id: String::new(),
            name: String::new(),
            name_auto: true,
            target: String::new(),
            args: String::new(),
            cwd: String::new(),
            art: HashMap::new(),
            current_art: HashMap::new(),
            details: Default::default(),
            fetched: Details::default(),
            tab: 0,
            art_kind: ArtKind::Cover,
            options: HashMap::new(),
            downloading: None,
            picked_url: HashMap::new(),
            error: None,
            since: now,
            closing: None,
            picking: None,
            focus_first: true,
            tile: None,
        }
    }

    pub fn new_game(target: Option<&Path>, now: f64) -> Self {
        let mut ed = Self::blank(now);
        if let Some(t) = target {
            ed.set_target(t);
        }
        ed
    }

    pub fn edit(game: &Game, fetched: Details, now: f64) -> Self {
        let l = ManualLaunch::from_game(game);
        let mut ed = Self::blank(now);
        ed.game_id = Some(game.id);
        ed.provider = game.provider.clone();
        ed.provider_game_id = game.provider_game_id.clone();
        ed.name = game.name.clone();
        ed.name_auto = false;
        ed.target = l.target;
        ed.args = l.args;
        ed.cwd = l.cwd;
        for kind in ArtKind::ALL {
            if let Some(f) = game.art(kind) {
                ed.current_art.insert(kind, crate::paths::resolve(f));
            }
        }
        // Boxes start with the details as shown (found online, with your edits on
        // top), so editing is just changing the text. What was found stays as
        // the hint, so an emptied box shows what it goes back to.
        for (i, (_, text)) in game.details.fields().into_iter().enumerate() {
            ed.details[i] = text;
        }
        ed.fetched = fetched;
        ed
    }

    /// Test hook: "2.1" = Artwork tab, second kind.
    pub fn test_tab(&mut self, spec: f32) {
        self.tab = (spec.trunc() as usize).min(2);
        let kind = ((spec.fract() * 10.0).round() as usize).min(3);
        self.art_kind = ArtKind::ALL[kind];
    }

    fn is_manual(&self) -> bool {
        self.provider == manual::ID
    }

    pub fn launch(&self) -> ManualLaunch {
        ManualLaunch {
            target: self.target.trim().trim_matches('"').to_string(),
            args: self.args.trim().to_string(),
            cwd: self.cwd.trim().trim_matches('"').to_string(),
        }
    }

    pub fn install_dir(&self) -> Option<String> {
        let t = self.launch().target;
        (!manual::is_link(&t)).then(|| Path::new(&t).parent().map(|p| p.to_string_lossy().into_owned())).flatten()
    }

    /// (field, what's typed, what was found) for each detail.
    pub fn detail_edits(&self) -> Vec<(&'static str, String, String)> {
        let found = self.fetched.fields();
        DETAIL_FIELDS.iter().enumerate().map(|(i, f)| (*f, self.details[i].clone(), found[i].1.clone())).collect()
    }

    fn game_ref(&self) -> GameRef {
        GameRef {
            id: self.game_id.unwrap_or(-1),
            provider: self.provider.clone(),
            provider_game_id: self.provider_game_id.clone(),
            name: self.name.trim().to_string(),
        }
    }

    fn set_target(&mut self, path: &Path) {
        self.target = path.display().to_string();
        if self.name_auto || self.name.trim().is_empty() {
            self.name = manual::suggest_name(&self.target);
            self.name_auto = true;
            self.options.clear(); // a new name may find other artwork
        }
        self.error = None;
    }

    /// A file dropped onto the dialog.
    pub fn take_dropped(&mut self, path: &Path) {
        let ext = path.extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default();
        if IMAGE_EXTS.contains(&ext.as_str()) {
            let kind = if self.tab == 2 { self.art_kind } else { ArtKind::Cover };
            self.art.insert(kind, CoverChoice::New(path.to_path_buf()));
            self.picked_url.remove(&kind);
        } else if path.is_file() && self.is_manual() {
            self.set_target(path);
        }
    }

    /// Picker answers from the fetcher.
    pub fn take_fetch_result(&mut self, done: Done) {
        let mine = self.game_id.unwrap_or(-1);
        match done {
            Done::Options { game_id, kind, result } if game_id == mine => {
                self.options.insert(
                    kind,
                    match result {
                        Ok(list) => Options::Ready(list),
                        Err(e) => Options::Failed(e),
                    },
                );
            }
            Done::Downloaded { game_id, kind, result } if game_id == mine => {
                let Some((k, url)) = self.downloading.take() else { return };
                match result {
                    Ok(path) if k == kind => {
                        self.art.insert(kind, CoverChoice::New(path));
                        self.picked_url.insert(kind, url);
                    }
                    Ok(_) => {}
                    Err(e) => self.error = Some(e),
                }
            }
            _ => {}
        }
    }

    /// The picture to preview for a kind: a newly picked one, or the current one.
    fn preview(&self, kind: ArtKind) -> Option<PathBuf> {
        match self.art.get(&kind).unwrap_or(&CoverChoice::Keep) {
            CoverChoice::New(p) => Some(p.clone()),
            CoverChoice::Keep => self.current_art.get(&kind).cloned(),
            CoverChoice::Remove => None,
        }
    }

    /// Checks what was typed; returns the problem to show.
    fn validate(&self) -> Result<(), String> {
        if self.name.trim().is_empty() {
            return Err("Give the game a name.".into());
        }
        if !self.is_manual() {
            return Ok(());
        }
        let l = self.launch();
        if l.target.is_empty() {
            return Err("Choose the game's .exe or shortcut, or paste a link.".into());
        }
        if !manual::is_link(&l.target) && !Path::new(&l.target).exists() {
            return Err(format!("Can't find {}.", l.target));
        }
        if !l.cwd.is_empty() && !Path::new(&l.cwd).is_dir() {
            return Err("The start-in folder doesn't exist.".into());
        }
        Ok(())
    }
}

impl PlayApp {
    pub fn draw_editor(&mut self, ctx: &egui::Context, now: f64) {
        let Some(mut ed) = self.editor.take() else { return };
        let reduced = self.reduced;

        // A file dialog finished?
        if let Some((pick, kind, rx)) = &ed.picking {
            if let Ok(result) = rx.try_recv() {
                let (pick, kind) = (*pick, *kind);
                ed.picking = None;
                if let Some(path) = result {
                    match pick {
                        Pick::GameFile => ed.set_target(&path),
                        Pick::Image => {
                            ed.art.insert(kind, CoverChoice::New(path));
                            ed.picked_url.remove(&kind);
                        }
                        Pick::Folder | Pick::GameFolder => ed.cwd = path.display().to_string(),
                    }
                }
            } else {
                ctx.request_repaint_after(std::time::Duration::from_millis(100));
            }
        }

        let open_t = match ed.closing {
            Some((since, _)) => 1.0 - anim::progress(now, since, CLOSE_SECS, reduced),
            None => anim::progress(now, ed.since, OPEN_SECS, reduced),
        };
        if ed.closing.is_some() && open_t <= 0.0 {
            return; // fully closed: drop it
        }
        if open_t < 1.0 || ed.closing.is_some() || ed.downloading.is_some() {
            ctx.request_repaint();
        }

        let pal = self.pal.clone();
        let screen = ctx.content_rect();
        let e = anim::ease_out_cubic(open_t);
        let (mut cancel, mut save) = (false, false);
        let busy = ed.picking.is_some();
        let width = 720.0_f32.min(screen.width() - SIDEBAR_WIDTH - 40.0).max(560.0);
        let height = 600.0_f32.min(screen.height() - 40.0);
        let pad = 28.0;

        egui::Area::new(Id::unique("editor"))
            .order(Order::Foreground)
            .fade_in(false) // the dialog animates itself
            .fixed_pos(screen.min)
            .show(ctx, |ui: &mut Ui| {
                let backdrop = ui.interact(screen, Id::unique("editor-backdrop"), Sense::click());
                ui.painter().rect_filled(screen, CornerRadius::ZERO, Color32::from_black_alpha((150.0 * e) as u8));
                if backdrop.clicked() && !busy {
                    cancel = true;
                }
                ui.multiply_opacity(e);
                let scale = 0.95 + 0.05 * anim::ease_out_back(open_t);
                let centre = screen.center() + vec2(SIDEBAR_WIDTH / 2.0, 12.0 * (1.0 - e));
                let card = Rect::from_center_size(centre, vec2(width, height) * scale);
                ui.interact(card, Id::unique("editor-card"), Sense::click()); // clicks on the card don't close it
                let p = ui.painter().clone();
                p.add(Shadow { offset: [0, 18], blur: 50, spread: 0, color: pal.shadow }.as_shape(card, CornerRadius::same(18)));
                p.rect_filled(card, CornerRadius::same(18), mix(pal.background, pal.surface, 0.35));
                p.rect_stroke(card, CornerRadius::same(18), Stroke::new(1.0, pal.border), StrokeKind::Inside);

                let title = match ed.game_id {
                    None => "Add a game".to_string(),
                    Some(_) => format!("Edit {}", if ed.name.trim().is_empty() { "game" } else { ed.name.trim() }),
                };
                let tg = super::wrapped(ui, &title, semibold(21.0), pal.text, card.width() - pad * 2.0 - 300.0, 1);
                p.galley(pos2(card.left() + pad, card.top() + pad), tg, pal.text);

                // Tabs, top right.
                let tabs_rect = Rect::from_min_max(pos2(card.right() - pad - 320.0, card.top() + pad - 4.0), pos2(card.right() - pad, card.top() + pad + 34.0));
                ui.scope_builder(egui::UiBuilder::new().max_rect(tabs_rect).layout(egui::Layout::right_to_left(egui::Align::Center)), |ui| {
                    motion_ui::widgets::segmented(ui, &pal, "editor-tabs", &TABS, &mut ed.tab, reduced);
                });

                let body = Rect::from_min_max(pos2(card.left() + pad, card.top() + pad + 56.0), pos2(card.right() - pad, card.bottom() - pad - 56.0));
                // The new tab slides in a little.
                let tab_t = ui.ctx().animate_value_with_time(Id::unique("editor-tab-anim"), ed.tab as f32, if reduced { 0.0 } else { 0.22 });
                let drift = (tab_t - ed.tab as f32) * -18.0;
                let mut body_ui = ui.new_child(egui::UiBuilder::new().max_rect(body.translate(vec2(drift, 0.0))));
                body_ui.multiply_opacity(1.0 - (tab_t - ed.tab as f32).abs().min(1.0) * 0.8);
                match ed.tab {
                    0 => self.editor_general(&mut body_ui, &mut ed, body.translate(vec2(drift, 0.0)), open_t, now),
                    1 => self.editor_details(&mut body_ui, &mut ed, body.translate(vec2(drift, 0.0))),
                    _ => self.editor_artwork(&mut body_ui, &mut ed, body.translate(vec2(drift, 0.0)), now),
                }

                // ---- bottom: problem on the left, buttons on the right
                let by = card.bottom() - pad - 40.0;
                if let Some(err) = &ed.error {
                    let g = super::wrapped(ui, err, regular(12.5), pal.danger, card.width() - pad * 2.0 - 260.0, 2);
                    p.galley(pos2(card.left() + pad, by + 20.0 - g.size().y / 2.0), g, pal.danger);
                } else {
                    let tip = match ed.tab {
                        0 if ed.is_manual() && ed.game_id.is_none() => "Tip: drop a file here to use it",
                        1 => "Empty boxes use the details found online",
                        2 => "Tip: drop a picture here to use it",
                        _ => "",
                    };
                    p.text(pos2(card.left() + pad, by + 20.0), Align2::LEFT_CENTER, tip, regular(12.0), pal.faint);
                }
                let action = if ed.game_id.is_none() { "Add game" } else { "Save" };
                let sw = button_width(ui, action, false);
                let sb = Rect::from_min_size(pos2(card.right() - pad - sw, by), vec2(sw, 40.0));
                let can_save = !busy && ed.downloading.is_none();
                save |= action_button(ui, sb, Id::unique("ed-save"), action, None, Kind::Primary, can_save, &pal).clicked();
                let cw = button_width(ui, "Cancel", false);
                let cb = Rect::from_min_size(pos2(sb.left() - 10.0 - cw, by), vec2(cw, 40.0));
                cancel |= action_button(ui, cb, Id::unique("ed-cancel"), "Cancel", None, Kind::Ghost, true, &pal).clicked();
            });

        if ed.closing.is_none() && !busy {
            // Enter saves, except while typing a description (where it's a new line).
            let typing_multiline = ctx.memory(|m| m.has_focus(Id::unique("ed-description")));
            let (esc, enter) = ctx.input(|i| (i.key_pressed(Key::Escape), i.key_pressed(Key::Enter)));
            cancel |= esc;
            save |= enter && !typing_multiline && ed.downloading.is_none();
        }
        if ed.closing.is_none() {
            if save {
                match ed.validate().and_then(|_| self.save_editor(&ed, now)) {
                    Ok(()) => ed.closing = Some((now, true)),
                    Err(why) => ed.error = Some(why),
                }
            } else if cancel {
                ed.closing = Some((now, false));
            }
        }
        self.editor = Some(ed);
    }

    // ------------------------------------------------------------ General

    fn editor_general(&mut self, ui: &mut Ui, ed: &mut Editor, body: Rect, open_t: f32, now: f64) {
        let pal = self.pal.clone();
        let reduced = self.reduced;
        let busy = ed.picking.is_some();
        let p = ui.painter().clone();

        // ---- cover on the left
        let cover = Rect::from_min_size(body.min, vec2(150.0, 225.0));
        self.art_preview(ui, ed, ArtKind::Cover, cover, now);
        let by = cover.bottom() + 12.0;
        let has_cover = ed.preview(ArtKind::Cover).is_some();
        let w = if has_cover { (cover.width() - 8.0) / 2.0 + 14.0 } else { cover.width() };
        let b = Rect::from_min_size(pos2(cover.left(), by), vec2(w, 34.0));
        let label = if has_cover { "Change" } else { "Choose cover" };
        if action_button(ui, b, Id::unique("ed-cover"), label, Some(Glyph::Image), Kind::Secondary, !busy, &pal).clicked() {
            // Change goes to the Artwork tab (your own file or an online one).
            ed.tab = 2;
            ed.art_kind = ArtKind::Cover;
        }
        if has_cover {
            let rb = Rect::from_min_max(pos2(b.right() + 8.0, by), pos2(cover.right(), by + 34.0));
            if action_button(ui, rb, Id::unique("ed-cover-remove"), "Remove", None, Kind::Ghost, !busy, &pal).clicked() {
                remove_art(ed, ArtKind::Cover);
            }
        }

        // ---- fields on the right
        let fx = cover.right() + 26.0;
        let fw = body.right() - fx;
        let mut y = body.top();
        let label = |p: &egui::Painter, y: f32, text: &str| {
            p.text(pos2(fx, y), Align2::LEFT_TOP, text, semibold(12.0), pal.muted);
        };

        label(&p, y, "Name");
        y += 20.0;
        let r = text_field(ui, &pal, Rect::from_min_size(pos2(fx, y), vec2(fw, 38.0)), Id::unique("ed-name"), &mut ed.name, "e.g. Hollow Knight", None, reduced);
        if r.changed() {
            ed.name_auto = false;
            ed.error = None;
            ed.options.clear();
        }
        if ed.focus_first && open_t > 0.5 {
            ed.focus_first = false;
            r.request_focus();
        }
        y += 54.0;

        if !ed.is_manual() {
            let note = "This game's store starts it, so only its name, details and artwork can be changed here.";
            let g = super::wrapped(ui, note, regular(12.5), pal.faint, fw, 3);
            p.galley(pos2(fx, y), g, pal.faint);
            return;
        }

        let bw = 92.0;
        label(&p, y, "Game file or link");
        y += 20.0;
        let r = text_field(
            ui,
            &pal,
            Rect::from_min_size(pos2(fx, y), vec2(fw - bw - 8.0, 38.0)),
            Id::unique("ed-target"),
            &mut ed.target,
            ".exe, shortcut, or steam://…",
            None,
            reduced,
        );
        if r.changed() {
            ed.error = None;
            if ed.name_auto {
                ed.name = manual::suggest_name(&ed.target);
            }
        }
        let b = Rect::from_min_size(pos2(fx + fw - bw, y), vec2(bw, 38.0));
        if action_button(ui, b, Id::unique("ed-browse"), "Browse", None, Kind::Secondary, !busy, &pal).clicked() {
            ed.picking = Some((Pick::GameFile, ArtKind::Cover, filedialog::open(self.hwnd(), Pick::GameFile)));
        }
        y += 54.0;

        label(&p, y, "Launch options (optional)");
        y += 20.0;
        text_field(ui, &pal, Rect::from_min_size(pos2(fx, y), vec2(fw, 38.0)), Id::unique("ed-args"), &mut ed.args, "e.g. -windowed -nointro", None, reduced);
        y += 54.0;

        label(&p, y, "Start in (optional)");
        y += 20.0;
        text_field(ui, &pal, Rect::from_min_size(pos2(fx, y), vec2(fw - bw - 8.0, 38.0)), Id::unique("ed-cwd"), &mut ed.cwd, "The game's own folder", None, reduced);
        let b = Rect::from_min_size(pos2(fx + fw - bw, y), vec2(bw, 38.0));
        if action_button(ui, b, Id::unique("ed-browse-cwd"), "Browse", None, Kind::Secondary, !busy, &pal).clicked() {
            ed.picking = Some((Pick::Folder, ArtKind::Cover, filedialog::open(self.hwnd(), Pick::Folder)));
        }
    }

    // ------------------------------------------------------------ Details

    fn editor_details(&mut self, ui: &mut Ui, ed: &mut Editor, body: Rect) {
        let pal = self.pal.clone();
        let reduced = self.reduced;
        let p = ui.painter().clone();
        let found = ed.fetched.fields();
        let hint = |i: usize, fallback: &str| -> String {
            let f = found[i].1.trim();
            if f.is_empty() { fallback.to_string() } else { f.to_string() }
        };
        let label = |p: &egui::Painter, x: f32, y: f32, text: &str| {
            p.text(pos2(x, y), Align2::LEFT_TOP, text, semibold(12.0), pal.muted);
        };
        let (x, w) = (body.left(), body.width());
        let half = (w - 16.0) / 2.0;
        let mut y = body.top();

        label(&p, x, y, "Description");
        y += 20.0;
        let desc_h = (body.height() - 20.0 - 2.0 * (20.0 + 38.0 + 16.0) - 16.0).clamp(80.0, 200.0);
        let desc_hint = hint(0, "What the game is about");
        text_area(ui, &pal, Rect::from_min_size(pos2(x, y), vec2(w, desc_h)), Id::unique("ed-description"), &mut ed.details[0], &desc_hint, reduced);
        y += desc_h + 16.0;

        for (row, (a, b)) in [((1, "Developer"), (2, "Publisher")), ((3, "Release date"), (4, "Genres"))].into_iter().enumerate() {
            label(&p, x, y, a.1);
            label(&p, x + half + 16.0, y, b.1);
            y += 20.0;
            let ha = hint(a.0, if row == 0 { "Who made it" } else { "e.g. 2024-03-15" });
            let hb = hint(b.0, if row == 0 { "Who published it" } else { "e.g. Action, Indie" });
            text_field(ui, &pal, Rect::from_min_size(pos2(x, y), vec2(half, 38.0)), Id::unique(("ed-detail", a.0)), &mut ed.details[a.0], &ha, None, reduced);
            text_field(ui, &pal, Rect::from_min_size(pos2(x + half + 16.0, y), vec2(half, 38.0)), Id::unique(("ed-detail", b.0)), &mut ed.details[b.0], &hb, None, reduced);
            y += 38.0 + 16.0;
        }
    }

    // ------------------------------------------------------------ Artwork

    fn editor_artwork(&mut self, ui: &mut Ui, ed: &mut Editor, body: Rect, now: f64) {
        let pal = self.pal.clone();
        let reduced = self.reduced;
        let busy = ed.picking.is_some();
        let p = ui.painter().clone();

        // Which kind: Cover / Banner / Logo / Icon.
        let labels: Vec<&str> = ArtKind::ALL.iter().map(|k| k.label()).collect();
        let mut i = ArtKind::ALL.iter().position(|k| *k == ed.art_kind).unwrap_or(0);
        let chooser = Rect::from_min_size(body.min, vec2(body.width(), 34.0));
        ui.scope_builder(egui::UiBuilder::new().max_rect(chooser), |ui| {
            if motion_ui::widgets::segmented(ui, &pal, "art-kind", &labels, &mut i, reduced) {
                ed.art_kind = ArtKind::ALL[i];
            }
        });
        let kind = ed.art_kind;

        // ---- left: what it is now, and your own file
        let col_w = 200.0;
        let top = body.top() + 52.0;
        let size = match kind {
            ArtKind::Cover => vec2(150.0, 225.0),
            ArtKind::Hero => vec2(col_w, col_w / 3.1),
            ArtKind::Logo => vec2(col_w, 90.0),
            ArtKind::Icon => vec2(110.0, 110.0),
        };
        let preview = Rect::from_min_size(pos2(body.left() + (col_w - size.x) / 2.0, top), size);
        self.art_preview(ui, ed, kind, preview, now);
        let mut by = preview.bottom() + 14.0;
        let b = Rect::from_min_size(pos2(body.left(), by), vec2(col_w, 34.0));
        if action_button(ui, b, Id::unique(("ed-art-file", kind.key())), "Choose a file…", Some(Glyph::Image), Kind::Secondary, !busy, &pal).clicked() {
            ed.picking = Some((Pick::Image, kind, filedialog::open(self.hwnd(), Pick::Image)));
        }
        by += 42.0;
        if ed.preview(kind).is_some() {
            let b = Rect::from_min_size(pos2(body.left(), by), vec2(col_w, 34.0));
            if action_button(ui, b, Id::unique(("ed-art-remove", kind.key())), "Remove", None, Kind::Ghost, !busy, &pal).clicked() {
                remove_art(ed, kind);
            }
        }

        // ---- right: SteamGridDB's choices
        let area = Rect::from_min_max(pos2(body.left() + col_w + 28.0, top), body.max);
        p.text(area.left_top(), Align2::LEFT_TOP, "From SteamGridDB", semibold(13.0), pal.text);
        let list_rect = Rect::from_min_max(area.min + vec2(0.0, 26.0), area.max);

        if !self.fetcher.has_sgdb_key() {
            let note = "Add your free SteamGridDB key in Settings › Artwork & details to browse covers, banners, logos and icons made by the community, for any game.";
            let g = super::wrapped(ui, note, regular(13.0), pal.muted, list_rect.width(), 4);
            p.galley(list_rect.min, g, pal.muted);
            return;
        }
        if ed.name.trim().is_empty() {
            p.text(list_rect.min, Align2::LEFT_TOP, "Give the game a name first.", regular(13.0), pal.muted);
            return;
        }
        if !ed.options.contains_key(&kind) {
            ed.options.insert(kind, Options::Loading);
            self.fetcher.options(ed.game_ref(), kind);
        }
        match ed.options.get(&kind) {
            Some(Options::Loading) | None => {
                let t = if reduced { 0.5 } else { ((now * 1.6).sin() * 0.5 + 0.5) as f32 };
                p.text(list_rect.min, Align2::LEFT_TOP, "Looking…", regular(13.0), mix(pal.faint, pal.muted, t));
                ui.ctx().request_repaint();
            }
            Some(Options::Failed(why)) => {
                let g = super::wrapped(ui, why, regular(13.0), pal.danger, list_rect.width(), 3);
                p.galley(list_rect.min, g, pal.danger);
            }
            Some(Options::Ready(list)) if list.is_empty() => {
                p.text(list_rect.min, Align2::LEFT_TOP, "SteamGridDB has none for this game.", regular(13.0), pal.muted);
            }
            Some(Options::Ready(list)) => {
                let list = list.clone();
                self.art_options(ui, ed, kind, &list, list_rect, now);
            }
        }
    }

    /// A scrolling grid of online choices; clicking one downloads it.
    fn art_options(&mut self, ui: &mut Ui, ed: &mut Editor, kind: ArtKind, list: &[ArtOption], rect: Rect, now: f64) {
        let pal = self.pal.clone();
        let thumb = match kind {
            ArtKind::Cover => vec2(92.0, 138.0),
            ArtKind::Hero => vec2(200.0, 64.0),
            ArtKind::Logo => vec2(140.0, 70.0),
            ArtKind::Icon => vec2(72.0, 72.0),
        };
        let gap = 10.0;
        let cols = (((rect.width() + gap) / (thumb.x + gap)).floor() as usize).max(1);
        let rows = list.len().div_ceil(cols);
        let ppp = ui.ctx().pixels_per_point();
        let mut clicked: Option<String> = None;
        ui.scope_builder(egui::UiBuilder::new().max_rect(rect), |ui| {
            egui::ScrollArea::vertical()
                .id_salt(("art-options", kind.key()))
                .max_height(rect.height())
                .auto_shrink([false, false])
                .show(ui, |ui| {
                    let (grid, _) = ui.allocate_exact_size(vec2(rect.width() - 12.0, rows as f32 * (thumb.y + gap)), Sense::hover());
                    for (i, opt) in list.iter().enumerate() {
                        let r = Rect::from_min_size(grid.min + vec2((i % cols) as f32 * (thumb.x + gap), (i / cols) as f32 * (thumb.y + gap)), thumb);
                        if !ui.is_rect_visible(r) {
                            continue;
                        }
                        let id = Id::unique(("art-opt", kind.key(), i));
                        let resp = ui.interact(r, id, Sense::click()).on_hover_cursor(egui::CursorIcon::PointingHand);
                        let h = ui.ctx().animate_bool_with_time(id, resp.hovered(), 0.14);
                        let picked = ed.picked_url.get(&kind) == Some(&opt.url);
                        let loading = ed.downloading.as_ref().is_some_and(|(_, u)| *u == opt.url);
                        let r2 = r.expand(2.0 * h);
                        let p = ui.painter();
                        // Logos and icons sit on a soft chequer so see-through parts read clearly.
                        let back = if matches!(kind, ArtKind::Logo | ArtKind::Icon) { mix(pal.surface, Color32::BLACK, 0.35) } else { mix(pal.surface, pal.text, 0.05) };
                        p.rect_filled(r2, CornerRadius::same(8), back);
                        match self.art.remote(&opt.thumb, (thumb.x * ppp) as u32, (thumb.y * ppp) as u32) {
                            Art::Ready(tex, since) => {
                                let t = anim::ease_out_cubic(anim::progress(now, since, 0.3, self.reduced));
                                if t < 1.0 {
                                    ui.ctx().request_repaint();
                                }
                                let tint = Color32::WHITE.gamma_multiply(t);
                                if matches!(kind, ArtKind::Logo | ArtKind::Icon) {
                                    image_fit(p, tex.id(), tex.size_vec2(), r2.shrink(6.0), tint);
                                } else {
                                    image_cover(p, tex.id(), tex.size_vec2(), r2, 8, tint);
                                }
                            }
                            Art::Loading => {}
                            Art::Failed => {
                                p.text(r2.center(), Align2::CENTER_CENTER, "—", regular(13.0), pal.faint);
                            }
                        }
                        if loading {
                            p.rect_filled(r2, CornerRadius::same(8), Color32::from_black_alpha(120));
                            let a = (now * 5.0) as f32;
                            let c = r2.center();
                            for k in 0..3 {
                                let ang = a + k as f32 * 2.1;
                                p.circle_filled(c + vec2(ang.cos(), ang.sin()) * 9.0, 2.6, Color32::WHITE.gamma_multiply(0.5 + 0.5 * (k as f32 / 2.0)));
                            }
                        }
                        let ring = if picked { 1.0 } else { 0.6 * h };
                        if ring > 0.0 {
                            p.rect_stroke(r2, CornerRadius::same(8), Stroke::new(2.0, pal.accent.gamma_multiply(ring)), StrokeKind::Outside);
                        }
                        let resp = if opt.width > 0 { resp.on_hover_text(format!("{} × {}", opt.width, opt.height)) } else { resp };
                        if resp.clicked() && ed.downloading.is_none() {
                            clicked = Some(opt.url.clone());
                        }
                    }
                });
        });
        if let Some(url) = clicked {
            ed.downloading = Some((kind, url.clone()));
            ed.error = None;
            self.fetcher.download(ed.game_id.unwrap_or(-1), kind, url);
        }
    }

    /// Draws one kind of artwork as it will be (or a placeholder).
    fn art_preview(&mut self, ui: &mut Ui, ed: &mut Editor, kind: ArtKind, rect: Rect, now: f64) {
        let pal = self.pal.clone();
        let p = ui.painter().clone();
        let fits = matches!(kind, ArtKind::Logo | ArtKind::Icon);
        if fits {
            p.rect_filled(rect, CornerRadius::same(12), mix(pal.surface, Color32::BLACK, 0.35));
        }
        let mut drawn = false;
        if let Some(path) = ed.preview(kind) {
            let ppp = ui.ctx().pixels_per_point();
            match self.art.image(&path, (rect.width() * ppp) as u32, (rect.height() * ppp) as u32) {
                Art::Ready(tex, since) => {
                    let t = anim::ease_out_cubic(anim::progress(now, since, 0.3, self.reduced));
                    if t < 1.0 {
                        ui.ctx().request_repaint();
                    }
                    if fits {
                        image_fit(&p, tex.id(), tex.size_vec2(), rect.shrink(10.0), Color32::WHITE.gamma_multiply(t));
                    } else {
                        image_cover(&p, tex.id(), tex.size_vec2(), rect, 12, Color32::WHITE.gamma_multiply(t));
                    }
                }
                Art::Loading => {
                    p.rect_filled(rect, CornerRadius::same(12), mix(pal.surface, pal.text, 0.05));
                }
                Art::Failed => {
                    p.rect_filled(rect, CornerRadius::same(12), mix(pal.surface, pal.danger, 0.12));
                    p.text(rect.center(), Align2::CENTER_CENTER, "Can't read\nthis picture", regular(12.5), pal.danger);
                }
            }
            drawn = true;
        }
        if !drawn && kind == ArtKind::Cover {
            // What the card will look like without art.
            let name = if ed.name.trim().is_empty() { "Your game".to_string() } else { ed.name.trim().to_string() };
            let key = format!("{name}|{}", pal.dark);
            if ed.tile.as_ref().is_none_or(|(k, _)| *k != key) {
                let tex = ui.ctx().load_texture("editor-tile", super::gradient_tile(&name, pal.dark), crate::artwork::texture_options());
                ed.tile = Some((key, tex));
            }
            if let Some((_, tile)) = &ed.tile {
                image_cover(&p, tile.id(), tile.size_vec2(), rect, 12, Color32::WHITE);
            }
            let g = super::wrapped_centred(ui, &name, semibold(15.0), Color32::WHITE, rect.width() - 20.0, 3);
            p.galley(pos2(rect.center().x, rect.bottom() - 16.0 - g.size().y), g, Color32::WHITE);
            if ed.is_manual() {
                let t = ed.launch().target;
                if !t.is_empty() && !manual::is_link(&t) {
                    if let Art::Ready(tex, _) = self.art.icon(Path::new(&t), 128) {
                        let r = Rect::from_center_size(pos2(rect.center().x, rect.top() + rect.height() * 0.38), vec2(64.0, 64.0));
                        image_fit(&p, tex.id(), tex.size_vec2(), r, Color32::WHITE);
                    }
                }
            }
        } else if !drawn {
            if !fits {
                p.rect_filled(rect, CornerRadius::same(12), mix(pal.surface, pal.text, 0.04));
            }
            p.text(rect.center(), Align2::CENTER_CENTER, format!("No {}", kind.label().to_lowercase()), regular(12.5), pal.faint);
        }
        p.rect_stroke(rect, CornerRadius::same(12), Stroke::new(1.0, pal.border), StrokeKind::Inside);
    }
}

/// Back to no artwork of this kind: drop the one it has, or forget a new pick.
fn remove_art(ed: &mut Editor, kind: ArtKind) {
    let choice = if ed.current_art.contains_key(&kind) { CoverChoice::Remove } else { CoverChoice::Keep };
    ed.art.insert(kind, choice);
    ed.picked_url.remove(&kind);
}
