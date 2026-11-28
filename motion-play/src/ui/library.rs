//! The Library page: a header with search and sorting, then a grid of covers.
//!
//! Only cards on screen are drawn (and only they ask for artwork), so the page
//! stays smooth with hundreds of games. Cards cascade in when the page first
//! appears, lift and glow on hover, and show a Play button.

use eframe::egui::{
    self, pos2, vec2, Align2, Color32, CornerRadius, Id, Key, Rect, RichText, Sense, Shadow, Stroke, StrokeKind, Ui,
    UiBuilder,
};
use motion_ui::anim;
use motion_ui::style::{mix, regular, semibold};

use super::{action_button, badge, button_width, glyph, image_cover, image_fit, text_field, wrapped, wrapped_centred, Glyph, Kind};
use crate::app::PlayApp;
use crate::artwork::Art;
use crate::game::{ago, Game};
use crate::settings::Sort;

const GAP: f32 = 22.0;
/// Space under each cover for the name and a detail line.
const CAPTION_H: f32 = 50.0;
const SORTS: [(&str, Sort); 3] = [("A–Z", Sort::Name), ("Recently played", Sort::RecentlyPlayed), ("Recently added", Sort::RecentlyAdded)];

impl PlayApp {
    pub fn library_page(&mut self, ui: &mut Ui, now: f64) {
        let pal = self.pal.clone();
        let shown = self.visible_games();
        let listed: Vec<&Game> = self.games.iter().filter(|g| !g.hidden).collect();
        let total = listed.len();
        let installed = listed.iter().filter(|g| g.installed).count();
        let stores: Vec<String> = listed.iter().map(|g| g.provider.clone()).collect();

        // ---- header: title on the left, search on the right
        let width = ui.available_width();
        let (header, _) = ui.allocate_exact_size(vec2(width, 62.0), Sense::hover());
        ui.painter().text(header.left_top(), Align2::LEFT_TOP, "Library", semibold(28.0), pal.text);
        let mut subtitle = match total {
            0 => "Add your games to get started".to_string(),
            1 => "1 game".to_string(),
            n if installed == n => format!("{n} games"),
            n => format!("{n} games · {installed} installed"),
        };
        if self.is_scanning() {
            subtitle = if total == 0 { "Looking for your games…".to_string() } else { format!("{subtitle} · checking your stores…") };
        }
        let sub_pos = header.left_top() + vec2(0.0, 40.0);
        ui.painter().text(sub_pos, Align2::LEFT_TOP, &subtitle, regular(13.5), pal.muted);

        if total == 0 {
            if !(self.is_scanning() && !self.scanned_once) {
                self.empty_state(ui, now);
            }
            return;
        }

        let search_w = (width * 0.36).clamp(220.0, 340.0);
        let search_rect = Rect::from_min_size(pos2(header.right() - search_w, header.top() + 8.0), vec2(search_w, 40.0));
        self.search_field(ui, search_rect, &shown, now);
        ui.add_space(18.0);

        self.filter_row(ui, &stores);
        ui.add_space(22.0);

        if shown.is_empty() {
            ui.add_space(40.0);
            ui.vertical_centered(|ui| {
                let text = if self.search.trim().is_empty() {
                    "No games here with these filters.".to_string()
                } else {
                    format!("No games match “{}”.", self.search.trim())
                };
                ui.label(RichText::new(text).font(semibold(16.0)).color(pal.muted));
            });
            return;
        }

        // ---- grid: as many columns as fit, cards stretched to fill the row
        let base_w = self.settings.cover_size.width();
        let width = ui.available_width();
        let cols = (((width + GAP) / (base_w + GAP)).floor() as usize).max(1);
        let card_w = ((width - GAP * (cols as f32 - 1.0)) / cols as f32).min(base_w * 1.3);
        let cover_h = (card_w * 1.5).round();
        let card_h = cover_h + CAPTION_H;
        self.grid_cols = cols;
        let rows = shown.len().div_ceil(cols);
        let (grid, _) = ui.allocate_exact_size(vec2(width, rows as f32 * (card_h + GAP) - GAP), Sense::hover());
        for (i, game) in shown.iter().enumerate() {
            let (r, c) = (i / cols, i % cols);
            let rect = Rect::from_min_size(grid.min + vec2(c as f32 * (card_w + GAP), r as f32 * (card_h + GAP)), vec2(card_w, card_h));
            if self.reveal_selected && self.selected == Some(game.id) {
                ui.scroll_to_rect(rect.expand(12.0), None);
                self.reveal_selected = false;
            }
            if ui.is_rect_visible(rect.expand(40.0)) {
                self.game_card(ui, rect, cover_h, i, game, now);
            }
        }
        self.reveal_selected = false;
    }

    fn search_field(&mut self, ui: &mut Ui, rect: Rect, shown: &[Game], now: f64) {
        let pal = self.pal.clone();
        let id = Id::unique("library-search");
        let mut search = std::mem::take(&mut self.search);
        let resp = text_field(ui, &pal, rect, id, &mut search, "Search games   Ctrl+F", Some(Glyph::Search), self.reduced);
        self.search = search;
        if self.focus_search {
            self.focus_search = false;
            resp.request_focus();
        }
        if resp.changed() {
            // Typing picks the best match, so Enter plays it straight away.
            self.selected = shown.first().map(|g| g.id);
        }
        if resp.has_focus() && ui.input(|i| i.key_pressed(Key::Escape)) {
            self.search.clear();
        }
        // Enter in the search box plays the selected (or first) match.
        if resp.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter)) {
            let pick = self.selected.filter(|id| shown.iter().any(|g| g.id == *id)).or(shown.first().map(|g| g.id));
            if let Some(id) = pick {
                self.play(id, now);
            }
        }
        if !self.search.is_empty() {
            let c = pos2(rect.right() - 22.0, rect.center().y);
            let x = Rect::from_center_size(c, vec2(24.0, 24.0));
            let r = ui.interact(x, id.with("clear"), Sense::click()).on_hover_cursor(egui::CursorIcon::PointingHand);
            let h = ui.ctx().animate_bool_with_time(r.id, r.hovered(), 0.12);
            ui.painter().circle_filled(c, 10.0, pal.text.gamma_multiply(0.06 + 0.06 * h));
            glyph(ui.painter(), Glyph::Close, c, 9.0, mix(pal.muted, pal.text, h));
            if r.clicked() {
                self.search.clear();
            }
        }
    }

    /// Filters on the left (stores, installed only), sorting on the right.
    /// `providers`: the store of every listed game (stores with no games get no chip).
    fn filter_row(&mut self, ui: &mut Ui, providers: &[String]) {
        let (row, _) = ui.allocate_exact_size(vec2(ui.available_width(), 34.0), Sense::hover());

        // Stores: "All" plus each store that has games, in the usual order.
        let mut stores: Vec<(&'static str, &'static str)> = Vec::new();
        for p in crate::providers::all() {
            if providers.iter().any(|x| x == p.id()) {
                let label = if p.id() == crate::providers::manual::ID { "Added by you" } else { p.display_name() };
                stores.push((p.id(), label));
            }
        }
        if self.settings.store_filter.as_ref().is_some_and(|f| !stores.iter().any(|(id, _)| id == f)) {
            self.settings.store_filter = None;
        }
        let mut x = row.left();
        if stores.len() > 1 {
            let labels: Vec<String> = std::iter::once("All".to_string()).chain(stores.iter().map(|(_, l)| l.to_string())).collect();
            let selected = match &self.settings.store_filter {
                None => 0,
                Some(f) => stores.iter().position(|(id, _)| id == f).map_or(0, |i| i + 1),
            };
            let (clicked, w) = self.chips(ui, "stores", pos2(x, row.top()), &labels, Some(selected));
            if let Some(i) = clicked {
                self.settings.store_filter = if i == 0 { None } else { Some(stores[i - 1].0.to_string()) };
                self.settings.save();
            }
            x += w + 18.0;
        }
        // "Installed only" only matters when some games aren't installed.
        if self.games.iter().any(|g| !g.installed && !g.hidden) || self.settings.installed_only {
            let on = self.settings.installed_only;
            let (clicked, _) = self.chips(ui, "installed", pos2(x, row.top()), &["Installed only".to_string()], on.then_some(0));
            if clicked.is_some() {
                self.settings.installed_only = !on;
                self.settings.save();
            }
        }

        // Sorting, right-aligned.
        let labels: Vec<String> = SORTS.iter().map(|(l, _)| l.to_string()).collect();
        let w = self.chips_width(ui, &labels);
        let selected = SORTS.iter().position(|(_, s)| *s == self.settings.sort).unwrap_or(0);
        let (clicked, _) = self.chips(ui, "sort", pos2(row.right() - w, row.top()), &labels, Some(selected));
        if let Some(i) = clicked {
            self.settings.sort = SORTS[i].1;
            self.settings.save();
        }
    }

    fn chips_width(&self, ui: &Ui, labels: &[String]) -> f32 {
        let font = semibold(13.0);
        labels
            .iter()
            .map(|l| ui.fonts_mut(|f| f.layout_no_wrap(l.clone(), font.clone(), Color32::WHITE).size().x) + 30.0)
            .sum::<f32>()
            + 8.0 * (labels.len() as f32 - 1.0).max(0.0)
    }

    /// A row of pill chips at `origin`, with an accent highlight that slides
    /// to the chosen one (and fades away when none is chosen). Returns the
    /// clicked chip and the row's width.
    fn chips(&mut self, ui: &mut Ui, id: &str, origin: egui::Pos2, labels: &[String], selected: Option<usize>) -> (Option<usize>, f32) {
        let pal = self.pal.clone();
        let font = semibold(13.0);
        let mut rects = Vec::new();
        let mut x = origin.x;
        for l in labels {
            let w = ui.fonts_mut(|f| f.layout_no_wrap(l.clone(), font.clone(), Color32::WHITE).size().x) + 30.0;
            rects.push(Rect::from_min_size(pos2(x, origin.y), vec2(w, 34.0)));
            x += w + 8.0;
        }
        let secs = if self.reduced { 0.0 } else { 0.24 };
        let target = rects[selected.unwrap_or(0).min(rects.len() - 1)];
        let hl_x = ui.ctx().animate_value_with_time(Id::unique(("chips-x", id)), target.left(), secs);
        let hl_w = ui.ctx().animate_value_with_time(Id::unique(("chips-w", id)), target.width(), secs);
        let shown = ui.ctx().animate_bool_with_time(Id::unique(("chips-on", id)), selected.is_some(), if self.reduced { 0.0 } else { 0.2 });
        let hl = Rect::from_min_size(pos2(hl_x, origin.y), vec2(hl_w, 34.0));

        let mut clicked = None;
        for (i, rect) in rects.iter().enumerate() {
            let r = ui.interact(*rect, Id::unique(("chip", id, i)), Sense::click()).on_hover_cursor(egui::CursorIcon::PointingHand);
            if r.clicked() {
                clicked = Some(i);
            }
            let h = ui.ctx().animate_bool_with_time(r.id, r.hovered(), 0.12);
            ui.painter().rect_filled(*rect, CornerRadius::same(17), pal.text.gamma_multiply(0.03 + 0.04 * h));
            ui.painter().rect_stroke(*rect, CornerRadius::same(17), Stroke::new(1.0, pal.border), StrokeKind::Inside);
        }
        if shown > 0.0 {
            ui.painter().rect_filled(hl, CornerRadius::same(17), pal.accent.gamma_multiply(shown));
        }
        for (i, rect) in rects.iter().enumerate() {
            let cover = (1.0 - ((hl.center().x - rect.center().x) / rect.width()).abs()).clamp(0.0, 1.0) * shown;
            ui.painter().text(rect.center(), Align2::CENTER_CENTER, &labels[i], font.clone(), mix(pal.muted, pal.on_accent, cover));
        }
        // A click on the chosen chip changes nothing (except for on/off chips).
        let clicked = clicked.filter(|i| selected != Some(*i) || labels.len() == 1);
        (clicked, x - origin.x - 8.0)
    }

    fn game_card(&mut self, ui: &mut Ui, rect: Rect, cover_h: f32, index: usize, game: &Game, now: f64) {
        let pal = self.pal.clone();
        let reduced = self.reduced;

        // Cards cascade in, one after another, when the library first appears.
        let since = self.library_since.unwrap_or(now) + index.min(16) as f64 * 0.035;
        let appear = anim::ease_out_cubic(anim::progress(now, since, 0.45, reduced));
        if appear < 1.0 {
            ui.ctx().request_repaint();
        }

        let id = Id::unique(("game", game.id));
        let cover_rect = Rect::from_min_size(rect.min, vec2(rect.width(), cover_h));
        let resp = ui.interact(rect, id, Sense::click()).on_hover_cursor(egui::CursorIcon::PointingHand);
        let hovering = ui.rect_contains_pointer(rect) && appear > 0.9;
        let hover = ui.ctx().animate_bool_with_time(id, hovering, if reduced { 0.0 } else { 0.2 });
        let selected = self.selected == Some(game.id);
        let sel = ui.ctx().animate_bool_with_time(id.with("sel"), selected, if reduced { 0.0 } else { 0.18 });

        // Lift and grow a touch on hover; sink when pressed.
        let lift = -6.0 * hover + (1.0 - appear) * 24.0;
        let mut cover = cover_rect.translate(vec2(0.0, lift)).expand(3.0 * hover);
        if resp.is_pointer_button_down_on() {
            cover = cover.shrink(2.0);
        }

        let mut child = ui.new_child(UiBuilder::new().max_rect(rect.expand(12.0)));
        child.set_opacity(appear);
        let p = child.painter().clone();
        let radius = 12u8;
        let corner = CornerRadius::same(radius);

        p.add(
            Shadow {
                offset: [0, (6.0 + 8.0 * hover) as i8],
                blur: (16.0 + 22.0 * hover) as u8,
                spread: 0,
                color: pal.shadow.gamma_multiply(0.5 + 0.4 * hover),
            }
            .as_shape(cover, corner),
        );
        self.draw_cover(&p, &child, game, cover, radius, now);

        // Not installed: the cover sinks back into the page (it brightens on hover).
        if !game.installed {
            let veil = mix(pal.background, Color32::BLACK, 0.2).gamma_multiply(0.55 * (1.0 - 0.6 * hover));
            p.rect_filled(cover, corner, veil);
        }
        // A soft darkening on hover so the Play button stands out.
        if hover > 0.0 {
            p.rect_filled(cover, corner, Color32::from_black_alpha((70.0 * hover) as u8));
        }
        let ring = sel.max(hover * 0.55);
        if ring > 0.0 {
            p.rect_stroke(cover, corner, Stroke::new(2.0, pal.accent.gamma_multiply(ring)), StrokeKind::Outside);
        } else {
            p.rect_stroke(cover, corner, Stroke::new(1.0, Color32::from_white_alpha(14)), StrokeKind::Inside);
        }

        // Where the game comes from, top-left.
        let store = pos2(cover.left() + 18.0, cover.top() + 18.0);
        p.circle_filled(store, 12.0, Color32::from_black_alpha(140));
        glyph(&p, super::store_glyph(&game.provider), store, 10.5, Color32::WHITE);
        child.interact(Rect::from_center_size(store, vec2(24.0, 24.0)), id.with("store"), Sense::hover())
            .on_hover_text(crate::providers::find(&game.provider).display_name());

        // Playing / starting, top-right.
        if self.is_running(game.id) {
            badge(&p, &child, pos2(cover.right() - 10.0, cover.top() + 18.0), "Playing", pal.success);
        } else if self.is_starting(game.id) {
            badge(&p, &child, pos2(cover.right() - 10.0, cover.top() + 18.0), "Starting…", pal.accent);
        }

        // The Play button pops in on hover.
        let mut play_clicked = false;
        if hover > 0.01 {
            let pop = if reduced { hover } else { anim::ease_out_back(hover) };
            let c = cover.center();
            let r = 26.0 * (0.7 + 0.3 * pop);
            let pr = child
                .interact(Rect::from_center_size(c, vec2(56.0, 56.0)), id.with("play"), Sense::click())
                .on_hover_cursor(egui::CursorIcon::PointingHand);
            let ph = child.ctx().animate_bool_with_time(pr.id, pr.hovered(), 0.12);
            super::glow(&p, Rect::from_center_size(c, vec2(r * 2.0, r * 2.0)), r, pal.accent.gamma_multiply(0.55 * hover), 24.0);
            p.circle_filled(c, r * (1.0 + 0.06 * ph), mix(pal.accent, Color32::WHITE, 0.12 * ph).gamma_multiply(hover));
            let (g, size, tip) = if game.installed { (Glyph::Play, 15.0, "Play") } else { (Glyph::Download, 16.0, "Install") };
            glyph(&p, g, c, size * (0.7 + 0.3 * pop), pal.on_accent.gamma_multiply(hover));
            play_clicked = pr.on_hover_text(tip).clicked();
        }

        // Caption: name and when it was last played.
        let x = rect.left() + 2.0;
        let name_y = cover_rect.bottom() + 12.0;
        let name = wrapped(&child, &game.name, semibold(13.5), pal.text, rect.width() - 4.0, 1);
        p.galley(pos2(x, name_y), name, pal.text);
        let detail = match (game.installed, game.last_played) {
            (false, _) => "Not installed".to_string(),
            (true, Some(t)) => format!("Played {}", ago(t, crate::paths::now_secs()).to_lowercase()),
            (true, None) => "Not played yet".to_string(),
        };
        let detail = if detail.starts_with("Played just") { "Played just now".to_string() } else { detail };
        p.text(pos2(x, name_y + 21.0), Align2::LEFT_TOP, detail, regular(12.0), pal.faint);

        // Clicks: Play button or double-click plays; click selects; right-click menu.
        if play_clicked || resp.double_clicked() {
            self.selected = Some(game.id);
            self.play(game.id, now);
        } else if resp.clicked() {
            self.selected = Some(game.id);
        }
        let gid = game.id;
        let provider = crate::providers::find(&game.provider);
        let caps = provider.capabilities();
        let store_name = provider.display_name();
        let manual = game.provider == crate::providers::manual::ID;
        let has_folder = Self::icon_file(game).is_some() || game.install_dir.is_some();
        let mut action: Option<CardAction> = None;
        resp.context_menu(|ui| {
            ui.set_min_width(200.0);
            let mut item = |ui: &mut Ui, label: &str, a: CardAction| {
                if ui.button(label).clicked() {
                    action = Some(a);
                    ui.close();
                }
            };
            item(ui, if game.installed { "Play" } else { "Install" }, CardAction::Play);
            item(ui, "Edit…", CardAction::Edit);
            if game.installed && has_folder {
                item(ui, "Open file location", CardAction::Locate);
            }
            if caps.store_page {
                item(ui, &format!("Open in {store_name}"), CardAction::StorePage);
            }
            ui.separator();
            if game.installed && caps.uninstall {
                item(ui, &format!("Uninstall with {store_name}…"), CardAction::Uninstall);
            }
            item(ui, "Hide", CardAction::Hide);
            // Store games come back on the next scan, so they're hidden instead.
            if manual {
                item(ui, "Remove from library", CardAction::Remove);
            }
        });
        match action {
            Some(CardAction::Play) => self.play(gid, now),
            Some(CardAction::Edit) => self.open_editor_for(gid, now),
            Some(CardAction::Locate) => self.open_location(gid, now),
            Some(CardAction::StorePage) => self.open_store_page(gid, now),
            Some(CardAction::Uninstall) => self.uninstall(gid, now),
            Some(CardAction::Hide) => self.set_hidden(gid, true, now),
            Some(CardAction::Remove) => self.ask_remove(gid, now),
            None => {}
        }
    }

    /// The cover: its art (fading in once loaded), or until there is some, a
    /// colourful gradient with the game's own icon and name.
    pub fn draw_cover(&mut self, p: &egui::Painter, ui: &Ui, game: &Game, rect: Rect, radius: u8, now: f64) {
        let ppp = ui.ctx().pixels_per_point();
        let art = match &game.cover {
            Some(c) => self.art.image(&crate::paths::resolve(c), (rect.width() * ppp) as u32, (rect.height() * ppp) as u32),
            None => Art::Failed,
        };
        let art_t = match &art {
            Art::Ready(_, since) => {
                let t = anim::progress(now, *since, 0.35, self.reduced);
                if t < 1.0 {
                    ui.ctx().request_repaint();
                }
                anim::ease_out_cubic(t)
            }
            _ => 0.0,
        };
        if art_t < 1.0 {
            self.draw_placeholder(p, ui, game, rect, radius, now, 1.0);
        }
        if let Art::Ready(tex, _) = art {
            image_cover(p, tex.id(), tex.size_vec2(), rect, radius, Color32::WHITE.gamma_multiply(art_t));
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn draw_placeholder(&mut self, p: &egui::Painter, ui: &Ui, game: &Game, rect: Rect, radius: u8, now: f64, alpha: f32) {
        let tile = self.tile(game);
        image_cover(p, tile.id(), tile.size_vec2(), rect, radius, Color32::WHITE.gamma_multiply(alpha));
        // The game's own icon, if its file has one.
        let icon_side = (rect.width() * 0.42).min(96.0);
        let icon_rect = Rect::from_center_size(pos2(rect.center().x, rect.top() + rect.height() * 0.38), vec2(icon_side, icon_side));
        if let Some(file) = Self::icon_file(game) {
            let px = ((icon_side * ui.ctx().pixels_per_point()) as u32).clamp(48, 256);
            let size = if px > 128 { 256 } else { 128 };
            if let Art::Ready(tex, since) = self.art.icon(&file, size) {
                let t = anim::progress(now, since, 0.3, self.reduced);
                if t < 1.0 {
                    ui.ctx().request_repaint();
                }
                super::glow(p, icon_rect.shrink(icon_side * 0.18), 18.0, Color32::from_black_alpha((60.0 * t * alpha) as u8), 30.0);
                image_fit(p, tex.id(), tex.size_vec2(), icon_rect, Color32::WHITE.gamma_multiply(anim::ease_out_cubic(t) * alpha));
            }
        }
        // The name, near the bottom.
        let g = wrapped_centred(ui, &game.name, semibold((rect.width() * 0.095).clamp(12.0, 18.0)), Color32::WHITE, rect.width() - 24.0, 3);
        // Centred text is laid out around x = 0, so it's placed by its centre.
        let pos = pos2(rect.center().x, rect.bottom() - 18.0 - g.size().y);
        p.galley(pos + vec2(0.0, 1.0), g.clone(), Color32::from_black_alpha((90.0 * alpha) as u8));
        p.galley(pos, g, Color32::WHITE.gamma_multiply(alpha));
    }

    /// No games yet: a friendly welcome with the ways to add one.
    fn empty_state(&mut self, ui: &mut Ui, now: f64) {
        let pal = self.pal.clone();
        ui.add_space(70.0);
        let width = ui.available_width();
        let (area, _) = ui.allocate_exact_size(vec2(width, 300.0), Sense::hover());
        let c = area.center_top() + vec2(0.0, 60.0);
        let p = ui.painter();
        // Three overlapping blank covers, gently fanned out.
        let breathe = if self.reduced { 0.0 } else { ((now * 1.3).sin() as f32) * 2.0 };
        if !self.reduced {
            ui.ctx().request_repaint_after(std::time::Duration::from_millis(33));
        }
        for (i, (dx, tint)) in [(-46.0, 0.10), (46.0, 0.10), (0.0, 0.18)].iter().enumerate() {
            let r = Rect::from_center_size(c + vec2(*dx, if i == 2 { -6.0 + breathe } else { 6.0 }), vec2(72.0, 108.0));
            p.add(Shadow { offset: [0, 8], blur: 24, spread: 0, color: pal.shadow.gamma_multiply(0.6) }.as_shape(r, CornerRadius::same(10)));
            p.rect_filled(r, CornerRadius::same(10), mix(mix(pal.background, pal.surface, 0.6), pal.accent, *tint));
            p.rect_stroke(r, CornerRadius::same(10), Stroke::new(1.0, pal.border), StrokeKind::Inside);
        }
        glyph(p, Glyph::Plus, c + vec2(0.0, -6.0 + breathe), 22.0, pal.accent);
        p.text(c + vec2(0.0, 90.0), Align2::CENTER_CENTER, "Your library is empty", semibold(20.0), pal.text);
        p.text(
            c + vec2(0.0, 118.0),
            Align2::CENTER_CENTER,
            "Add any game: an .exe, a shortcut or a store link. Or drag games onto this window.",
            regular(13.5),
            pal.muted,
        );
        p.text(
            c + vec2(0.0, 138.0),
            Align2::CENTER_CENTER,
            "Installed Steam and Epic games appear here by themselves.",
            regular(12.5),
            pal.faint,
        );
        let label = "Add a game";
        let bw = button_width(ui, label, true);
        let b = Rect::from_center_size(c + vec2(0.0, 184.0), vec2(bw, 42.0));
        if action_button(ui, b, Id::unique("empty-add"), label, Some(Glyph::Plus), Kind::Primary, true, &pal).clicked() {
            self.open_editor_new(None, now);
        }
    }

    /// Arrow keys move between cards, Enter plays, Delete removes, F2 edits.
    pub fn grid_keys(&mut self, ctx: &egui::Context, now: f64) {
        let typing = ctx.memory(|m| m.focused().is_some());
        if typing {
            return;
        }
        let shown = self.visible_games();
        if shown.is_empty() {
            return;
        }
        let (left, right, up, down, enter, del, edit, home, end) = ctx.input(|i| {
            (
                i.key_pressed(Key::ArrowLeft),
                i.key_pressed(Key::ArrowRight),
                i.key_pressed(Key::ArrowUp),
                i.key_pressed(Key::ArrowDown),
                i.key_pressed(Key::Enter),
                i.key_pressed(Key::Delete),
                i.key_pressed(Key::F2),
                i.key_pressed(Key::Home),
                i.key_pressed(Key::End),
            )
        });
        let cols = self.grid_cols.max(1) as isize;
        let current = self.selected.and_then(|id| shown.iter().position(|g| g.id == id));
        let step: Option<isize> = if left {
            Some(-1)
        } else if right {
            Some(1)
        } else if up {
            Some(-cols)
        } else if down {
            Some(cols)
        } else {
            None
        };
        let last = shown.len() as isize - 1;
        let target = match (current, step) {
            (None, Some(_)) => Some(0),
            (Some(i), Some(d)) => Some((i as isize + d).clamp(0, last)),
            _ if home => Some(0),
            _ if end => Some(last),
            _ => None,
        };
        if let Some(t) = target {
            self.selected = Some(shown[t as usize].id);
            self.reveal_selected = true;
            ctx.request_repaint();
        }
        if let Some(id) = self.selected.filter(|id| shown.iter().any(|g| g.id == *id)) {
            if enter {
                self.play(id, now);
            } else if del {
                self.ask_remove(id, now);
            } else if edit {
                self.open_editor_for(id, now);
            }
        }
    }
}

enum CardAction {
    Play,
    Edit,
    Locate,
    StorePage,
    Uninstall,
    Hide,
    Remove,
}
