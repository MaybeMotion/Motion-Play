//! The left-hand sidebar: logo, pages, what's playing, and the Add game button.

use eframe::egui::{self, pos2, vec2, Align, Align2, Color32, CornerRadius, Layout, Rect, RichText, Sense, Ui};
use motion_ui::style::{mix, regular, semibold};

use super::{action_button, glyph, Glyph, Kind};
use crate::app::{PlayApp, Route};

const ITEMS: [(&str, Glyph); 2] = [("Library", Glyph::Grid), ("Settings", Glyph::Gear)];

impl PlayApp {
    pub fn sidebar(&mut self, ui: &mut Ui, now: f64) {
        let pal = self.pal.clone();
        ui.add_space(24.0);
        ui.horizontal(|ui| {
            ui.add_space(6.0);
            ui.add(egui::Image::new(&self.brand).fit_to_exact_size(vec2(34.0, 34.0)));
            ui.add_space(6.0);
            ui.vertical(|ui| {
                ui.add_space(1.0);
                ui.label(RichText::new("MotionPlay").font(semibold(16.5)).color(pal.text));
                ui.label(RichText::new("Motion suite").font(regular(12.0)).color(pal.faint));
            });
        });
        ui.add_space(28.0);

        // The highlight glides between pages.
        let active = match self.route {
            Route::Library => 0,
            Route::Settings => 1,
        };
        let item_h = 40.0;
        let top = ui.cursor().top();
        let width = ui.available_width();
        let y = ui.ctx().animate_value_with_time(egui::Id::unique("nav-pill"), active as f32, if self.reduced { 0.0 } else { 0.22 });
        let pill = Rect::from_min_size(pos2(ui.cursor().left(), top + y * (item_h + 4.0)), vec2(width, item_h));
        ui.painter().rect_filled(pill, CornerRadius::same(10), pal.selection);
        if !pal.bold_selection {
            let bar = Rect::from_center_size(pos2(pill.left() + 3.0, pill.center().y), vec2(3.0, 18.0));
            ui.painter().rect_filled(bar, CornerRadius::same(2), pal.accent);
        }

        let count = self.games.iter().filter(|g| !g.hidden).count();
        for (i, (label, g)) in ITEMS.iter().enumerate() {
            let rect = Rect::from_min_size(pos2(ui.cursor().left(), top + i as f32 * (item_h + 4.0)), vec2(width, item_h));
            let resp = ui
                .interact(rect, egui::Id::unique(("nav", i)), Sense::click())
                .on_hover_cursor(egui::CursorIcon::PointingHand);
            if resp.clicked() {
                self.go(if i == 0 { Route::Library } else { Route::Settings }, now);
            }
            let cover = (1.0 - (y - i as f32).abs()).clamp(0.0, 1.0);
            let hover = ui.ctx().animate_bool_with_time(resp.id, resp.hovered(), 0.12);
            if hover > 0.0 && cover < 1.0 {
                ui.painter().rect_filled(rect, CornerRadius::same(10), pal.text.gamma_multiply(0.04 * hover * (1.0 - cover)));
            }
            let fg = mix(mix(pal.muted, pal.text, hover), pal.selection_text, cover);
            glyph(ui.painter(), *g, pos2(rect.left() + 22.0, rect.center().y), 15.0, fg);
            ui.painter().text(pos2(rect.left() + 44.0, rect.center().y), Align2::LEFT_CENTER, *label, semibold(14.0), fg);
            if i == 0 && count > 0 {
                let muted = mix(mix(pal.faint, pal.muted, hover), pal.selection_muted, cover);
                ui.painter().text(pos2(rect.right() - 14.0, rect.center().y), Align2::RIGHT_CENTER, count.to_string(), regular(12.5), muted);
            }
        }
        ui.allocate_space(vec2(width, ITEMS.len() as f32 * (item_h + 4.0)));

        ui.add_space(18.0);
        let (b, _) = ui.allocate_exact_size(vec2(width, 40.0), Sense::hover());
        if action_button(ui, b, egui::Id::unique("sidebar-add"), "Add a game", Some(Glyph::Plus), Kind::Secondary, true, &pal)
            .on_hover_text("Ctrl+N, or drag a game's .exe onto the window")
            .clicked()
        {
            self.open_editor_new(None, now);
        }

        ui.with_layout(Layout::bottom_up(Align::Min), |ui| {
            ui.add_space(18.0);
            ui.label(RichText::new(format!("Version {}", crate::VERSION)).font(regular(11.5)).color(pal.faint));
            ui.add_space(8.0);
            self.now_playing(ui, now);
            self.fetch_progress(ui, now);
        });
    }

    /// While artwork and details are being looked up: a quiet line with a slim bar.
    fn fetch_progress(&mut self, ui: &mut Ui, now: f64) {
        let pending = self.fetcher.pending();
        let total = self.fetcher.batch_total.max(pending);
        let shown = ui.ctx().animate_bool_with_time(egui::Id::unique("fetch-progress"), pending > 0, if self.reduced { 0.0 } else { 0.3 });
        if shown <= 0.0 {
            return;
        }
        let pal = self.pal.clone();
        ui.add_space(6.0);
        let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 34.0), Sense::hover());
        let p = ui.painter();
        let done = total.saturating_sub(pending);
        let text = if pending > 0 { format!("Getting artwork · {done} of {total}") } else { "Artwork up to date".to_string() };
        p.text(pos2(rect.left() + 2.0, rect.top() + 8.0), Align2::LEFT_CENTER, text, regular(11.5), pal.muted.gamma_multiply(shown));
        let bar = Rect::from_min_size(pos2(rect.left() + 2.0, rect.top() + 22.0), vec2(rect.width() - 4.0, 4.0));
        p.rect_filled(bar, CornerRadius::same(2), pal.text.gamma_multiply(0.08 * shown));
        let target = if total == 0 { 1.0 } else { done as f32 / total as f32 };
        let v = ui.ctx().animate_value_with_time(egui::Id::unique("fetch-bar"), target, if self.reduced { 0.0 } else { 0.4 });
        let fill = Rect::from_min_size(bar.min, vec2((bar.width() * v).max(4.0), bar.height()));
        p.rect_filled(fill, CornerRadius::same(2), pal.accent.gamma_multiply(shown));
        if pending > 0 && !self.reduced {
            // A soft sheen gliding along the filled part.
            let t = (now * 0.8).fract() as f32;
            let x = fill.left() + t * fill.width();
            let clip = p.with_clip_rect(fill);
            super::glow(&clip, Rect::from_center_size(pos2(x, fill.center().y), vec2(14.0, 4.0)), 2.0, Color32::from_white_alpha(60), 10.0);
            ui.ctx().request_repaint_after(std::time::Duration::from_millis(33));
        }
    }

    /// While a game runs: its name with a gently pulsing dot.
    fn now_playing(&mut self, ui: &mut Ui, now: f64) {
        let pal = self.pal.clone();
        let playing: Vec<String> = self
            .games
            .iter()
            .filter(|g| self.running.contains(&g.id) || self.starting.contains_key(&g.id))
            .map(|g| g.name.clone())
            .collect();
        let Some(first) = playing.first() else { return };
        let starting = self.games.iter().any(|g| g.name == *first && self.starting.contains_key(&g.id));
        let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 50.0), Sense::hover());
        let p = ui.painter();
        p.rect_filled(rect, CornerRadius::same(10), mix(pal.surface, pal.text, 0.03).gamma_multiply(0.8));
        let dot = pos2(rect.left() + 16.0, rect.top() + 16.0);
        let color = if starting { pal.accent } else { pal.success };
        if !self.reduced && starting {
            let t = (now * 2.2).sin() as f32 * 0.5 + 0.5;
            p.circle_filled(dot, 4.0 + 3.0 * t, color.gamma_multiply(0.25 * (1.0 - t)));
            ui.ctx().request_repaint();
        }
        p.circle_filled(dot, 3.5, color);
        let label = if starting { "Starting" } else { "Playing" };
        p.text(pos2(rect.left() + 28.0, dot.y), Align2::LEFT_CENTER, label, semibold(11.5), color);
        let mut title = first.clone();
        if playing.len() > 1 {
            title = format!("{title} + {} more", playing.len() - 1);
        }
        let g = super::wrapped(ui, &title, semibold(13.0), pal.text, rect.width() - 28.0, 1);
        p.galley(pos2(rect.left() + 14.0, rect.top() + 26.0), g, pal.text);
    }
}
