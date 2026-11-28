//! Things drawn above the pages: the "Remove from library?" dialog, toasts,
//! and the glow that appears while files are dragged over the window.

use eframe::egui::{self, pos2, vec2, Align2, Color32, CornerRadius, Id, Key, Order, Rect, Sense, Shadow, Stroke, StrokeKind, Ui};
use motion_ui::anim;
use motion_ui::style::{mix, regular, semibold};

use super::{action_button, button_width, glyph, Glyph, Kind};
use crate::app::{PlayApp, SIDEBAR_WIDTH};

const DIALOG_IN: f64 = 0.28;
const DIALOG_OUT: f64 = 0.2;
const TOAST_IN: f64 = 0.34;
const TOAST_HOLD: f64 = 3.4;
const TOAST_OUT: f64 = 0.3;

#[derive(Clone, Copy, PartialEq)]
pub enum ConfirmKind {
    RemoveGame(i64),
    DeleteCollection(i64),
}

#[derive(Clone)]
pub struct Confirm {
    pub kind: ConfirmKind,
    pub name: String,
    since: f64,
    /// When it started closing, and whether the red button was pressed.
    closing: Option<(f64, bool)>,
}

impl Confirm {
    pub fn new(game_id: i64, name: String, now: f64) -> Self {
        Self { kind: ConfirmKind::RemoveGame(game_id), name, since: now, closing: None }
    }

    pub fn delete_collection(id: i64, name: String, now: f64) -> Self {
        Self { kind: ConfirmKind::DeleteCollection(id), name, since: now, closing: None }
    }
}

/// What the name dialog is for.
#[derive(Clone, Copy, PartialEq)]
pub enum NameFor {
    /// A new collection (and a game to put in it, when made from a game's menu).
    NewCollection(Option<i64>),
    RenameCollection(i64),
}

/// A small dialog asking for one name.
pub struct NameDialog {
    pub what: NameFor,
    pub text: String,
    since: f64,
    closing: Option<(f64, bool)>,
    focus: bool,
}

impl NameDialog {
    pub fn new(what: NameFor, text: String, now: f64) -> Self {
        Self { what, text, since: now, closing: None, focus: true }
    }
}

#[derive(Default)]
pub struct Overlays {
    pub confirm: Option<Confirm>,
    pub name: Option<NameDialog>,
    pub toast: Option<(String, f64)>,
}

impl PlayApp {
    pub fn draw_overlays(&mut self, ctx: &egui::Context, now: f64) {
        self.draw_confirm(ctx, now);
        self.draw_name_dialog(ctx, now);
        self.draw_drop_hint(ctx);
        self.draw_toast(ctx, now);
    }

    pub fn ask_new_collection(&mut self, game: Option<i64>, now: f64) {
        self.overlay.name = Some(NameDialog::new(NameFor::NewCollection(game), String::new(), now));
    }

    pub fn ask_rename_collection(&mut self, id: i64, now: f64) {
        let name = self.collections.iter().find(|c| c.id == id).map(|c| c.name.clone()).unwrap_or_default();
        self.overlay.name = Some(NameDialog::new(NameFor::RenameCollection(id), name, now));
    }

    pub fn ask_delete_collection(&mut self, id: i64, now: f64) {
        let name = self.collections.iter().find(|c| c.id == id).map(|c| c.name.clone()).unwrap_or_default();
        self.overlay.confirm = Some(Confirm::delete_collection(id, name, now));
    }

    fn draw_name_dialog(&mut self, ctx: &egui::Context, now: f64) {
        let Some(mut d) = self.overlay.name.take() else { return };
        let reduced = self.reduced;
        let open_t = match d.closing {
            Some((since, _)) => 1.0 - anim::progress(now, since, DIALOG_OUT, reduced),
            None => anim::progress(now, d.since, DIALOG_IN, reduced),
        };
        if let Some((_, ok)) = d.closing {
            if open_t <= 0.0 {
                if ok {
                    match d.what {
                        NameFor::NewCollection(game) => self.create_collection(&d.text, game, now),
                        NameFor::RenameCollection(id) => self.rename_collection(id, &d.text, now),
                    }
                }
                return;
            }
        }
        if open_t < 1.0 || d.closing.is_some() {
            ctx.request_repaint();
        }
        let pal = self.pal.clone();
        let screen = ctx.content_rect();
        let e = anim::ease_out_cubic(open_t);
        let (width, height, pad) = (440.0, 214.0, 28.0);
        let (title, action) = match d.what {
            NameFor::NewCollection(_) => ("New collection", "Create"),
            NameFor::RenameCollection(_) => ("Rename collection", "Rename"),
        };
        let (mut cancel, mut ok) = (false, false);
        egui::Area::new(Id::unique("name-dialog"))
            .order(Order::Foreground)
            .fade_in(false)
            .fixed_pos(screen.min)
            .show(ctx, |ui: &mut Ui| {
                let backdrop = ui.interact(screen, Id::unique("name-backdrop"), Sense::click());
                ui.painter().rect_filled(screen, CornerRadius::ZERO, Color32::from_black_alpha((150.0 * e) as u8));
                cancel |= backdrop.clicked();
                ui.multiply_opacity(e);
                let scale = 0.95 + 0.05 * anim::ease_out_back(open_t);
                let card = Rect::from_center_size(screen.center() + vec2(SIDEBAR_WIDTH / 2.0, 12.0 * (1.0 - e)), vec2(width, height) * scale);
                ui.interact(card, Id::unique("name-card"), Sense::click());
                let p = ui.painter().clone();
                p.add(Shadow { offset: [0, 18], blur: 50, spread: 0, color: pal.shadow }.as_shape(card, CornerRadius::same(18)));
                p.rect_filled(card, CornerRadius::same(18), mix(pal.background, pal.surface, 0.35));
                p.rect_stroke(card, CornerRadius::same(18), Stroke::new(1.0, pal.border), StrokeKind::Inside);
                p.text(pos2(card.left() + pad, card.top() + pad), Align2::LEFT_TOP, title, semibold(21.0), pal.text);
                let field = Rect::from_min_size(pos2(card.left() + pad, card.top() + pad + 44.0), vec2(card.width() - pad * 2.0, 40.0));
                let r = super::text_field(ui, &pal, field, Id::unique("name-field"), &mut d.text, "e.g. Co-op with friends", None, reduced);
                if d.focus && open_t > 0.5 {
                    d.focus = false;
                    r.request_focus();
                }
                let by = card.bottom() - pad - 40.0;
                let aw = button_width(ui, action, false);
                let ab = Rect::from_min_size(pos2(card.right() - pad - aw, by), vec2(aw, 40.0));
                ok |= action_button(ui, ab, Id::unique("name-ok"), action, None, Kind::Primary, !d.text.trim().is_empty(), &pal).clicked();
                let cw = button_width(ui, "Cancel", false);
                let cb = Rect::from_min_size(pos2(ab.left() - 10.0 - cw, by), vec2(cw, 40.0));
                cancel |= action_button(ui, cb, Id::unique("name-cancel"), "Cancel", None, Kind::Ghost, true, &pal).clicked();
            });
        if d.closing.is_none() {
            let (esc, enter) = ctx.input(|i| (i.key_pressed(Key::Escape), i.key_pressed(Key::Enter)));
            if (ok || enter) && !d.text.trim().is_empty() {
                d.closing = Some((now, true));
            } else if cancel || esc {
                d.closing = Some((now, false));
            }
        }
        self.overlay.name = Some(d);
    }

    fn draw_confirm(&mut self, ctx: &egui::Context, now: f64) {
        let Some(c) = self.overlay.confirm.clone() else { return };
        let reduced = self.reduced;
        let open_t = match c.closing {
            Some((since, _)) => 1.0 - anim::progress(now, since, DIALOG_OUT, reduced),
            None => anim::progress(now, c.since, DIALOG_IN, reduced),
        };
        if let Some((_, confirmed)) = c.closing {
            if open_t <= 0.0 {
                self.overlay.confirm = None;
                if confirmed {
                    match c.kind {
                        ConfirmKind::RemoveGame(id) => self.remove_game(id, now),
                        ConfirmKind::DeleteCollection(id) => self.delete_collection(id, now),
                    }
                }
                return;
            }
        }
        if open_t < 1.0 || c.closing.is_some() {
            ctx.request_repaint();
        }

        let pal = self.pal.clone();
        let screen = ctx.content_rect();
        let e = anim::ease_out_cubic(open_t);
        let (mut cancel, mut confirm) = (false, false);
        let width = 460.0;
        let pad = 28.0;
        let (title, body, action) = match c.kind {
            ConfirmKind::RemoveGame(_) => (
                format!("Remove {}?", c.name),
                "It's only removed from MotionPlay. The game's files stay exactly where they are, and you can add it again any time.",
                "Remove",
            ),
            ConfirmKind::DeleteCollection(_) => (
                format!("Delete “{}”?", c.name),
                "Only the collection goes. Its games stay in your library.",
                "Delete",
            ),
        };
        let body_g = ctx.fonts_mut(|f| {
            let mut job = egui::text::LayoutJob::simple(body.to_string(), regular(14.0), pal.muted, width - pad * 2.0);
            job.wrap.max_rows = 4;
            f.layout_job(job)
        });
        let height = pad + 40.0 + body_g.size().y + 28.0 + 40.0 + pad;

        egui::Area::new(Id::unique("confirm"))
            .order(Order::Foreground)
            .fade_in(false) // the dialog animates itself
            .fixed_pos(screen.min)
            .show(ctx, |ui: &mut Ui| {
                let backdrop = ui.interact(screen, Id::unique("confirm-backdrop"), Sense::click());
                ui.painter().rect_filled(screen, CornerRadius::ZERO, Color32::from_black_alpha((150.0 * e) as u8));
                if backdrop.clicked() {
                    cancel = true;
                }
                ui.multiply_opacity(e);
                let scale = 0.95 + 0.05 * anim::ease_out_back(open_t);
                let centre = screen.center() + vec2(SIDEBAR_WIDTH / 2.0, 12.0 * (1.0 - e));
                let card = Rect::from_center_size(centre, vec2(width, height) * scale);
                ui.interact(card, Id::unique("confirm-card"), Sense::click());
                let p = ui.painter().clone();
                p.add(Shadow { offset: [0, 18], blur: 50, spread: 0, color: pal.shadow }.as_shape(card, CornerRadius::same(18)));
                p.rect_filled(card, CornerRadius::same(18), mix(pal.background, pal.surface, 0.35));
                p.rect_stroke(card, CornerRadius::same(18), Stroke::new(1.0, pal.border), StrokeKind::Inside);

                let x = card.left() + pad;
                let title = super::wrapped(ui, &title, semibold(21.0), pal.text, width - pad * 2.0, 1);
                p.galley(pos2(x, card.top() + pad), title, pal.text);
                p.galley(pos2(x, card.top() + pad + 40.0), body_g, pal.muted);

                let by = card.bottom() - pad - 40.0;
                let rw = button_width(ui, action, false);
                let rb = Rect::from_min_size(pos2(card.right() - pad - rw, by), vec2(rw, 40.0));
                confirm = action_button(ui, rb, Id::unique("confirm-yes"), action, None, Kind::Danger, true, &pal).clicked();
                let cw = button_width(ui, "Cancel", false);
                let cb = Rect::from_min_size(pos2(rb.left() - 10.0 - cw, by), vec2(cw, 40.0));
                cancel |= action_button(ui, cb, Id::unique("confirm-no"), "Cancel", None, Kind::Ghost, true, &pal).clicked();
            });

        if c.closing.is_none() {
            let (esc, enter) = ctx.input(|i| (i.key_pressed(Key::Escape), i.key_pressed(Key::Enter)));
            if confirm || enter {
                self.overlay.confirm.as_mut().unwrap().closing = Some((now, true));
            } else if cancel || esc {
                self.overlay.confirm.as_mut().unwrap().closing = Some((now, false));
            }
        }
    }

    /// While games are dragged over the window: an accent outline and a note.
    fn draw_drop_hint(&mut self, ctx: &egui::Context) {
        let hovering = ctx.input(|i| !i.raw.hovered_files.is_empty());
        let t = ctx.animate_bool_with_time(Id::unique("drop-hint"), hovering, if self.reduced { 0.0 } else { 0.18 });
        if t <= 0.0 {
            return;
        }
        let pal = self.pal.clone();
        let screen = ctx.content_rect();
        let text = if self.editor.is_some() { "Drop a picture for the cover, or the game's file" } else { "Drop to add to your library" };
        egui::Area::new(Id::unique("drop-area")).order(Order::Tooltip).fade_in(false).fixed_pos(screen.min).interactable(false).show(ctx, |ui: &mut Ui| {
            let p = ui.painter();
            let r = screen.shrink(10.0);
            p.rect_filled(screen, CornerRadius::ZERO, pal.accent.gamma_multiply(0.07 * t));
            p.rect_stroke(r, CornerRadius::same(16), Stroke::new(2.0, pal.accent.gamma_multiply(t)), StrokeKind::Inside);
            let pill_w = ui.fonts_mut(|f| f.layout_no_wrap(text.to_string(), semibold(14.0), Color32::WHITE).size().x) + 64.0;
            let pill = Rect::from_center_size(screen.center() + vec2(SIDEBAR_WIDTH / 2.0, 0.0), vec2(pill_w, 48.0));
            p.add(Shadow { offset: [0, 10], blur: 30, spread: 0, color: pal.shadow.gamma_multiply(t) }.as_shape(pill, CornerRadius::same(24)));
            p.rect_filled(pill, CornerRadius::same(24), pal.accent.gamma_multiply(t));
            glyph(p, Glyph::Plus, pos2(pill.left() + 26.0, pill.center().y), 14.0, pal.on_accent.gamma_multiply(t));
            p.text(pos2(pill.left() + 44.0, pill.center().y), Align2::LEFT_CENTER, text, semibold(14.0), pal.on_accent.gamma_multiply(t));
        });
    }

    /// A short message that slides up at the bottom, waits, then fades away.
    fn draw_toast(&mut self, ctx: &egui::Context, now: f64) {
        let Some((text, since)) = self.overlay.toast.clone() else { return };
        // A toast set before the first frame (e.g. a start-up problem) starts now.
        let since = if since <= 0.0 { now } else { since };
        self.overlay.toast = Some((text.clone(), since));
        let age = now - since;
        let total = TOAST_IN + TOAST_HOLD + TOAST_OUT;
        if age >= total {
            self.overlay.toast = None;
            return;
        }
        let t = if age < TOAST_IN {
            anim::ease_out_back(anim::progress(now, since, TOAST_IN, self.reduced))
        } else if age < TOAST_IN + TOAST_HOLD {
            1.0
        } else {
            1.0 - anim::ease_in_cubic(anim::progress(now, since + TOAST_IN + TOAST_HOLD, TOAST_OUT, self.reduced))
        };
        if age < TOAST_IN || age > TOAST_IN + TOAST_HOLD {
            ctx.request_repaint();
        } else {
            ctx.request_repaint_after(std::time::Duration::from_secs_f64(TOAST_IN + TOAST_HOLD - age + 0.01));
        }
        let pal = self.pal.clone();
        let screen = ctx.content_rect();
        egui::Area::new(Id::unique("toast")).order(Order::Tooltip).fade_in(false).fixed_pos(screen.min).interactable(false).show(ctx, |ui: &mut Ui| {
            let max_w = (screen.width() - SIDEBAR_WIDTH - 80.0).clamp(240.0, 620.0);
            let g = super::wrapped(ui, &text, regular(13.5), pal.text, max_w - 40.0, 3);
            let size = vec2(g.size().x + 40.0, g.size().y + 26.0);
            let centre = pos2(screen.center().x + SIDEBAR_WIDTH / 2.0, screen.bottom() - 40.0 - size.y / 2.0 + 24.0 * (1.0 - t));
            let r = Rect::from_center_size(centre, size);
            let alpha = t.clamp(0.0, 1.0);
            let p = ui.painter();
            p.add(Shadow { offset: [0, 10], blur: 30, spread: 0, color: pal.shadow.gamma_multiply(alpha) }.as_shape(r, CornerRadius::same(14)));
            p.rect_filled(r, CornerRadius::same(14), mix(mix(pal.background, pal.surface, 0.9), pal.text, 0.05).gamma_multiply(alpha));
            p.rect_stroke(r, CornerRadius::same(14), Stroke::new(1.0, pal.border.gamma_multiply(alpha)), StrokeKind::Inside);
            p.galley(pos2(r.left() + 20.0, r.top() + 13.0), g, pal.text.gamma_multiply(alpha));
        });
    }
}
