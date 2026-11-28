//! The "Add a game" / "Edit game" dialog: name, the file or link that starts
//! it, launch options, start-in folder and a cover picture.
//!
//! It scales in softly over a dimmed library, and accepts files dragged onto
//! it (a picture becomes the cover, a game file becomes what it launches).

use std::path::{Path, PathBuf};
use std::sync::mpsc::Receiver;

use eframe::egui::{self, pos2, vec2, Align2, Color32, CornerRadius, Id, Key, Order, Rect, Sense, Shadow, Stroke, StrokeKind, Ui};
use motion_ui::anim;
use motion_ui::style::{mix, regular, semibold};

use super::{action_button, button_width, image_cover, text_field, Glyph, Kind};
use crate::app::{PlayApp, SIDEBAR_WIDTH};
use crate::artwork::Art;
use crate::filedialog::{self, Pick};
use crate::game::Game;
use crate::providers::manual::{self, ManualLaunch};

const OPEN_SECS: f64 = 0.28;
const CLOSE_SECS: f64 = 0.2;
const IMAGE_EXTS: [&str; 4] = ["png", "jpg", "jpeg", "webp"];

#[derive(Clone, Debug, PartialEq)]
pub enum CoverChoice {
    Keep,
    New(PathBuf),
    Remove,
}

pub struct Editor {
    /// None while adding a new game.
    pub game_id: Option<i64>,
    pub provider: String,
    pub name: String,
    /// The name was filled in from the file (so picking another file updates it).
    name_auto: bool,
    pub target: String,
    pub args: String,
    pub cwd: String,
    pub cover: CoverChoice,
    /// The cover the game has now (when editing).
    current_cover: Option<PathBuf>,
    error: Option<String>,
    since: f64,
    /// When it started closing, and whether it was saved.
    closing: Option<(f64, bool)>,
    picking: Option<(Pick, Receiver<Option<PathBuf>>)>,
    focus_first: bool,
    /// The preview's gradient, and the name it was made for.
    tile: Option<(String, egui::TextureHandle)>,
}

impl Editor {
    pub fn new_game(target: Option<&Path>, now: f64) -> Self {
        let mut ed = Self {
            game_id: None,
            provider: manual::ID.to_string(),
            name: String::new(),
            name_auto: true,
            target: String::new(),
            args: String::new(),
            cwd: String::new(),
            cover: CoverChoice::Keep,
            current_cover: None,
            error: None,
            since: now,
            closing: None,
            picking: None,
            focus_first: true,
            tile: None,
        };
        if let Some(t) = target {
            ed.set_target(t);
        }
        ed
    }

    pub fn edit(game: &Game, now: f64) -> Self {
        let l = ManualLaunch::from_game(game);
        Self {
            game_id: Some(game.id),
            provider: game.provider.clone(),
            name: game.name.clone(),
            name_auto: false,
            target: l.target,
            args: l.args,
            cwd: l.cwd,
            cover: CoverChoice::Keep,
            current_cover: game.cover.as_deref().map(crate::paths::resolve),
            error: None,
            since: now,
            closing: None,
            picking: None,
            focus_first: true,
            tile: None,
        }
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

    fn set_target(&mut self, path: &Path) {
        self.target = path.display().to_string();
        if self.name_auto || self.name.trim().is_empty() {
            self.name = manual::suggest_name(&self.target);
            self.name_auto = true;
        }
        self.error = None;
    }

    /// A file dropped onto the dialog.
    pub fn take_dropped(&mut self, path: &Path) {
        let ext = path.extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default();
        if IMAGE_EXTS.contains(&ext.as_str()) {
            self.cover = CoverChoice::New(path.to_path_buf());
        } else if path.is_file() && self.is_manual() {
            self.set_target(path);
        }
    }

    /// The picture to preview: a newly picked one, or the current cover.
    fn preview(&self) -> Option<PathBuf> {
        match &self.cover {
            CoverChoice::New(p) => Some(p.clone()),
            CoverChoice::Keep => self.current_cover.clone(),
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
        if let Some((pick, rx)) = &ed.picking {
            if let Ok(result) = rx.try_recv() {
                let pick = *pick;
                ed.picking = None;
                if let Some(path) = result {
                    match pick {
                        Pick::GameFile => ed.set_target(&path),
                        Pick::Image => ed.cover = CoverChoice::New(path),
                        Pick::Folder => ed.cwd = path.display().to_string(),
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
        if open_t < 1.0 || ed.closing.is_some() {
            ctx.request_repaint();
        }

        let pal = self.pal.clone();
        let screen = ctx.content_rect();
        let e = anim::ease_out_cubic(open_t);
        let (mut cancel, mut save) = (false, false);
        let busy = ed.picking.is_some();

        let width = 640.0;
        let height = if ed.is_manual() { 470.0 } else { 300.0 };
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
                let tg = super::wrapped(ui, &title, semibold(21.0), pal.text, card.width() - pad * 2.0, 1);
                p.galley(pos2(card.left() + pad, card.top() + pad), tg, pal.text);

                // ---- cover on the left
                let cover = Rect::from_min_size(pos2(card.left() + pad, card.top() + pad + 48.0), vec2(150.0, 225.0));
                self.editor_cover(ui, &mut ed, cover, now);

                // ---- fields on the right
                let fx = cover.right() + 26.0;
                let fw = card.right() - pad - fx;
                let mut y = cover.top();
                let label = |p: &egui::Painter, y: f32, text: &str| {
                    p.text(pos2(fx, y), Align2::LEFT_TOP, text, semibold(12.0), pal.muted);
                };

                label(&p, y, "Name");
                y += 20.0;
                let name_id = Id::unique("ed-name");
                let r = text_field(ui, &pal, Rect::from_min_size(pos2(fx, y), vec2(fw, 38.0)), name_id, &mut ed.name, "e.g. Hollow Knight", None, reduced);
                if r.changed() {
                    ed.name_auto = false;
                    ed.error = None;
                }
                if ed.focus_first && open_t > 0.5 {
                    ed.focus_first = false;
                    r.request_focus();
                }
                y += 54.0;

                if ed.is_manual() {
                    label(&p, y, "Game file or link");
                    y += 20.0;
                    let bw = 92.0;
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
                        ed.picking = Some((Pick::GameFile, filedialog::open(self.hwnd(), Pick::GameFile)));
                    }
                    y += 54.0;

                    label(&p, y, "Launch options (optional)");
                    y += 20.0;
                    text_field(ui, &pal, Rect::from_min_size(pos2(fx, y), vec2(fw, 38.0)), Id::unique("ed-args"), &mut ed.args, "e.g. -windowed -nointro", None, reduced);
                    y += 54.0;

                    label(&p, y, "Start in (optional)");
                    y += 20.0;
                    text_field(
                        ui,
                        &pal,
                        Rect::from_min_size(pos2(fx, y), vec2(fw - bw - 8.0, 38.0)),
                        Id::unique("ed-cwd"),
                        &mut ed.cwd,
                        "The game's own folder",
                        None,
                        reduced,
                    );
                    let b = Rect::from_min_size(pos2(fx + fw - bw, y), vec2(bw, 38.0));
                    if action_button(ui, b, Id::unique("ed-browse-cwd"), "Browse", None, Kind::Secondary, !busy, &pal).clicked() {
                        ed.picking = Some((Pick::Folder, filedialog::open(self.hwnd(), Pick::Folder)));
                    }
                } else {
                    let note = "This game's store launches it, so only its name and cover can be changed here.";
                    let g = super::wrapped(ui, note, regular(12.5), pal.faint, fw, 3);
                    p.galley(pos2(fx, y), g, pal.faint);
                }

                // ---- bottom: problem on the left, buttons on the right
                let by = card.bottom() - pad - 40.0;
                if let Some(err) = &ed.error {
                    let g = super::wrapped(ui, err, regular(12.5), pal.danger, card.width() - pad * 2.0 - 260.0, 2);
                    p.galley(pos2(card.left() + pad, by + 20.0 - g.size().y / 2.0), g, pal.danger);
                } else if ed.is_manual() && ed.game_id.is_none() {
                    p.text(pos2(card.left() + pad, by + 20.0), Align2::LEFT_CENTER, "Tip: drop a file here to use it", regular(12.0), pal.faint);
                }
                let action = if ed.game_id.is_none() { "Add game" } else { "Save" };
                let sw = button_width(ui, action, false);
                let sb = Rect::from_min_size(pos2(card.right() - pad - sw, by), vec2(sw, 40.0));
                save |= action_button(ui, sb, Id::unique("ed-save"), action, None, Kind::Primary, !busy, &pal).clicked();
                let cw = button_width(ui, "Cancel", false);
                let cb = Rect::from_min_size(pos2(sb.left() - 10.0 - cw, by), vec2(cw, 40.0));
                cancel |= action_button(ui, cb, Id::unique("ed-cancel"), "Cancel", None, Kind::Ghost, true, &pal).clicked();
            });

        if ed.closing.is_none() && !busy {
            let (esc, enter) = ctx.input(|i| (i.key_pressed(Key::Escape), i.key_pressed(Key::Enter)));
            cancel |= esc;
            save |= enter;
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

    /// The cover preview with Choose / Remove under it.
    fn editor_cover(&mut self, ui: &mut Ui, ed: &mut Editor, rect: Rect, now: f64) {
        let pal = self.pal.clone();
        let p = ui.painter().clone();
        let busy = ed.picking.is_some();
        let preview = ed.preview();
        let mut drawn = false;
        if let Some(path) = &preview {
            let ppp = ui.ctx().pixels_per_point();
            match self.art.image(path, (rect.width() * ppp) as u32, (rect.height() * ppp) as u32) {
                Art::Ready(tex, since) => {
                    let t = anim::ease_out_cubic(anim::progress(now, since, 0.3, self.reduced));
                    if t < 1.0 {
                        ui.ctx().request_repaint();
                    }
                    image_cover(&p, tex.id(), tex.size_vec2(), rect, 12, Color32::WHITE.gamma_multiply(t));
                    drawn = true;
                }
                Art::Loading => {
                    p.rect_filled(rect, CornerRadius::same(12), mix(pal.surface, pal.text, 0.05));
                    drawn = true;
                }
                Art::Failed => {
                    p.rect_filled(rect, CornerRadius::same(12), mix(pal.surface, pal.danger, 0.12));
                    p.text(rect.center(), Align2::CENTER_CENTER, "Can't read\nthis picture", regular(12.5), pal.danger);
                    drawn = true;
                }
            }
        }
        if !drawn {
            // What the card will look like without art.
            let preview_game = Game {
                id: ed.game_id.unwrap_or(-1),
                provider: ed.provider.clone(),
                provider_game_id: String::new(),
                name: if ed.name.trim().is_empty() { "Your game".to_string() } else { ed.name.trim().to_string() },
                sort_name: String::new(),
                installed: true,
                install_dir: None,
                launch: ed.launch().to_json(),
                favourite: false,
                hidden: false,
                added_at: 0,
                last_played: None,
                cover: None,
            };
            // A new gradient whenever the name changes, so the colour follows the name.
            let key = format!("{}|{}", preview_game.name, pal.dark);
            if ed.tile.as_ref().is_none_or(|(k, _)| *k != key) {
                let tex = ui.ctx().load_texture("editor-tile", super::gradient_tile(&preview_game.name, pal.dark), crate::artwork::texture_options());
                ed.tile = Some((key, tex));
            }
            let tile = ed.tile.as_ref().map(|(_, t)| t.clone()).expect("just made");
            image_cover(&p, tile.id(), tile.size_vec2(), rect, 12, Color32::WHITE);
            let g = super::wrapped_centred(ui, &preview_game.name, semibold(15.0), Color32::WHITE, rect.width() - 20.0, 3);
            p.galley(pos2(rect.center().x, rect.bottom() - 16.0 - g.size().y), g, Color32::WHITE);
            if let Some(file) = Self::icon_file(&preview_game) {
                if let Art::Ready(tex, _) = self.art.icon(&file, 128) {
                    let r = Rect::from_center_size(pos2(rect.center().x, rect.top() + rect.height() * 0.38), vec2(64.0, 64.0));
                    super::image_fit(&p, tex.id(), tex.size_vec2(), r, Color32::WHITE);
                }
            }
        }
        p.rect_stroke(rect, CornerRadius::same(12), Stroke::new(1.0, pal.border), StrokeKind::Inside);

        let by = rect.bottom() + 12.0;
        let has_cover = preview.is_some();
        let label = if has_cover { "Change" } else { "Choose cover" };
        let w = if has_cover { (rect.width() - 8.0) / 2.0 + 14.0 } else { rect.width() };
        let b = Rect::from_min_size(pos2(rect.left(), by), vec2(w, 34.0));
        if action_button(ui, b, Id::unique("ed-cover"), label, Some(Glyph::Image), Kind::Secondary, !busy, &pal).clicked() {
            ed.picking = Some((Pick::Image, filedialog::open(self.hwnd(), Pick::Image)));
        }
        if has_cover {
            let rb = Rect::from_min_max(pos2(b.right() + 8.0, by), pos2(rect.right(), by + 34.0));
            if action_button(ui, rb, Id::unique("ed-cover-remove"), "Remove", None, Kind::Ghost, !busy, &pal).clicked() {
                // Back to no cover: drop the one it has, or just forget the new pick.
                ed.cover = if ed.current_cover.is_some() { CoverChoice::Remove } else { CoverChoice::Keep };
            }
        }
    }
}
