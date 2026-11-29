//! The left-hand sidebar: logo, pages, what's playing, and the Add game button.

use eframe::egui::{self, pos2, vec2, Align, Align2, Color32, CornerRadius, Layout, Rect, RichText, Sense, Ui};
use motion_ui::style::{mix, regular, semibold};

use super::{action_button, glyph, Glyph, Kind};
use crate::app::{LibView, PlayApp, Route};

const ITEM_H: f32 = 38.0;
const ITEM_GAP: f32 = 3.0;
const HEADER_H: f32 = 34.0;

#[derive(Clone, Copy, PartialEq)]
enum Target {
    View(LibView),
    Stats,
    BigPicture,
    Settings,
}

enum Entry {
    Item { label: String, glyph: Glyph, target: Target, count: Option<usize> },
    Header(&'static str),
    /// "+ New collection".
    New,
}

impl Entry {
    fn item(label: &str, glyph: Glyph, target: Target, count: Option<usize>) -> Self {
        Entry::Item { label: label.to_string(), glyph, target, count }
    }

    fn height(&self) -> f32 {
        match self {
            Entry::Header(_) => HEADER_H,
            _ => ITEM_H + ITEM_GAP,
        }
    }
}

impl PlayApp {
    /// The navigation list with its gliding highlight.
    fn nav_list(&mut self, ui: &mut Ui, entries: &[Entry], active: Target, now: f64) {
        let pal = self.pal.clone();
        let width = ui.available_width();
        let top = ui.cursor().top();
        let left = ui.cursor().left();
        // Where each entry sits.
        let mut ys = Vec::new();
        let mut y = 0.0;
        for e in entries {
            ys.push(y);
            y += e.height();
        }
        let total_h = y;
        let (_area, _) = ui.allocate_exact_size(vec2(width, total_h), Sense::hover());

        let active_y = entries.iter().zip(&ys).find(|(e, _)| matches!(e, Entry::Item { target, .. } if *target == active)).map(|(_, y)| *y);
        if let Some(ay) = active_y {
            let py = ui.ctx().animate_value_with_time(egui::Id::unique("nav-pill"), ay, if self.reduced { 0.0 } else { 0.24 });
            let pill = Rect::from_min_size(pos2(left, top + py), vec2(width, ITEM_H));
            ui.painter().rect_filled(pill, CornerRadius::same(10), pal.selection);
            if !pal.bold_selection {
                let bar = Rect::from_center_size(pos2(pill.left() + 3.0, pill.center().y), vec2(3.0, 18.0));
                ui.painter().rect_filled(bar, CornerRadius::same(2), pal.accent);
            }
        }
        let pill_y = active_y.map(|ay| ui.ctx().animate_value_with_time(egui::Id::unique("nav-pill"), ay, if self.reduced { 0.0 } else { 0.24 }));

        for (i, (e, ey)) in entries.iter().zip(&ys).enumerate() {
            let rect = Rect::from_min_size(pos2(left, top + ey), vec2(width, ITEM_H));
            match e {
                Entry::Header(text) => {
                    ui.painter().text(pos2(left + 10.0, top + ey + HEADER_H - 10.0), Align2::LEFT_BOTTOM, text.to_uppercase(), semibold(11.0), pal.faint);
                }
                Entry::New => {
                    let resp = ui.interact(rect, egui::Id::unique("nav-new"), Sense::click()).on_hover_cursor(egui::CursorIcon::PointingHand);
                    let hover = ui.ctx().animate_bool_with_time(resp.id, resp.hovered(), 0.12);
                    if hover > 0.0 {
                        ui.painter().rect_filled(rect, CornerRadius::same(10), pal.text.gamma_multiply(0.04 * hover));
                    }
                    let fg = mix(pal.faint, pal.text, hover);
                    glyph(ui.painter(), Glyph::Plus, pos2(rect.left() + 22.0, rect.center().y), 13.0, fg);
                    ui.painter().text(pos2(rect.left() + 44.0, rect.center().y), Align2::LEFT_CENTER, "New collection", regular(13.5), fg);
                    if resp.clicked() {
                        self.ask_new_collection(None, now);
                    }
                }
                Entry::Item { label, glyph: g, target, count } => {
                    let resp = ui.interact(rect, egui::Id::unique(("nav", i)), Sense::click()).on_hover_cursor(egui::CursorIcon::PointingHand);
                    let cover = pill_y.map(|py| (1.0 - ((py - ey) / ITEM_H).abs()).clamp(0.0, 1.0)).unwrap_or(0.0);
                    let hover = ui.ctx().animate_bool_with_time(resp.id, resp.hovered(), 0.12);
                    if hover > 0.0 && cover < 1.0 {
                        ui.painter().rect_filled(rect, CornerRadius::same(10), pal.text.gamma_multiply(0.04 * hover * (1.0 - cover)));
                    }
                    let fg = mix(mix(pal.muted, pal.text, hover), pal.selection_text, cover);
                    if *g == Glyph::Heart {
                        super::game_page::heart(ui.painter(), pos2(rect.left() + 22.0, rect.center().y + 1.0), 7.0, fg, 0.0);
                    } else {
                        glyph(ui.painter(), *g, pos2(rect.left() + 22.0, rect.center().y), 15.0, fg);
                    }
                    let name = super::wrapped(ui, label, semibold(14.0), fg, width - 80.0, 1);
                    ui.painter().galley(pos2(rect.left() + 44.0, rect.center().y - name.size().y / 2.0), name, fg);
                    if let Some(n) = count.filter(|n| *n > 0) {
                        let muted = mix(mix(pal.faint, pal.muted, hover), pal.selection_muted, cover);
                        ui.painter().text(pos2(rect.right() - 14.0, rect.center().y), Align2::RIGHT_CENTER, n.to_string(), regular(12.5), muted);
                    }
                    if resp.clicked() {
                        match target {
                            Target::View(v) => self.show_library(*v, now),
                            Target::Stats => self.go(Route::Stats, now),
                            Target::BigPicture => {
                                let ctx = ui.ctx().clone();
                                self.open_big_picture(&ctx, now);
                            }
                            Target::Settings => self.go(Route::Settings, now),
                        }
                    }
                    // Collections: rename or delete from a right-click menu.
                    if let Target::View(LibView::Collection(cid)) = target {
                        let cid = *cid;
                        let mut pick = 0u8;
                        resp.context_menu(|ui| {
                            ui.set_min_width(170.0);
                            if ui.button("Rename…").clicked() {
                                pick = 1;
                                ui.close();
                            }
                            if ui.button("Delete collection").clicked() {
                                pick = 2;
                                ui.close();
                            }
                        });
                        match pick {
                            1 => self.ask_rename_collection(cid, now),
                            2 => self.ask_delete_collection(cid, now),
                            _ => {}
                        }
                    }
                }
            }
        }
    }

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
        ui.add_space(22.0);

        let (b, _) = ui.allocate_exact_size(vec2(ui.available_width(), 40.0), Sense::hover());
        if action_button(ui, b, egui::Id::unique("sidebar-add"), "Add a game", Some(Glyph::Plus), Kind::Secondary, true, &pal)
            .on_hover_text("Ctrl+N, or drag a game's .exe onto the window")
            .clicked()
        {
            self.open_editor_new(None, now);
        }
        ui.add_space(18.0);

        // Everything you can go to, in one list: the highlight glides between them all.
        let listed = |f: &dyn Fn(&crate::game::Game) -> bool| self.games.iter().filter(|g| !g.hidden && f(g)).count();
        let mut entries: Vec<Entry> = vec![
            Entry::item("Library", Glyph::Grid, Target::View(LibView::All), Some(listed(&|_| true))),
            Entry::item("Stats", Glyph::Chart, Target::Stats, None),
            Entry::item("Big Picture", Glyph::Controller, Target::BigPicture, None),
            Entry::item("Settings", Glyph::Gear, Target::Settings, None),
            Entry::Header("Collections"),
            Entry::item("Favourites", Glyph::Heart, Target::View(LibView::Favourites), Some(listed(&|g| g.favourite))),
        ];
        for c in &self.collections {
            entries.push(Entry::Item { label: c.name.clone(), glyph: Glyph::Stack, target: Target::View(LibView::Collection(c.id)), count: Some(c.count) });
        }
        entries.push(Entry::New);

        let active = match self.route {
            Route::Library | Route::Game(_) => Target::View(self.lib_view),
            Route::Stats => Target::Stats,
            Route::Settings => Target::Settings,
        };
        // Leave room at the bottom for what's playing and the version.
        let bottom_room = 150.0;
        let max_h = (ui.available_height() - bottom_room).max(120.0);
        egui::ScrollArea::vertical().id_salt("nav-scroll").max_height(max_h).auto_shrink([false, true]).show(ui, |ui| {
            self.nav_list(ui, &entries, active, now);
        });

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
            .filter(|g| self.running.contains_key(&g.id) || self.starting.contains_key(&g.id))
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
