//! Big Picture: a full-screen view for the sofa, driven by a controller
//! (or arrow keys, Enter and Esc, or the mouse).
//!
//! The selected game's banner fills the screen behind its logo and play
//! time; below sit shelves of covers: Continue playing, Favourites, your
//! collections and All games. Left/right moves along a shelf (gliding so the
//! chosen cover stays in place), up/down changes shelf, A plays (or installs),
//! Y favourites, B leaves. Everything eases in and out; the background
//! crossfades as you move.

use eframe::egui::{self, epaint::Mesh, pos2, vec2, Align2, Color32, CornerRadius, Id, Order, Rect, Sense, Shadow, Stroke, StrokeKind, Ui};
use motion_ui::anim::{self, Follow};
use motion_ui::style::{regular, semibold};

use crate::app::PlayApp;
use crate::artwork::Art;
use crate::game::{ago, playtime_text, Game};
use crate::gamepad::Pad;
use crate::ui::{image_cover, wrapped};

const OPEN_SECS: f64 = 0.45;
const CLOSE_SECS: f64 = 0.3;
const BG_FADE_SECS: f64 = 0.5;
const SIDE: f32 = 72.0;

pub struct BigPicture {
    since: f64,
    closing: Option<f64>,
    shelf: usize,
    /// The chosen cover on each shelf.
    cursor: Vec<usize>,
    /// Smooth sideways position of each shelf, and the vertical one.
    hscroll: Vec<Follow>,
    vscroll: Follow,
    /// The background now (game, since) and the one fading out.
    bg: Option<(i64, f64)>,
    prev_bg: Option<(i64, f64)>,
}

impl BigPicture {
    pub fn new(now: f64) -> Self {
        Self { since: now, closing: None, shelf: 0, cursor: Vec::new(), hscroll: Vec::new(), vscroll: Follow::default(), bg: None, prev_bg: None }
    }

    pub fn is_closing(&self) -> bool {
        self.closing.is_some()
    }
}

/// One row of covers.
struct Shelf {
    title: String,
    games: Vec<i64>,
}

impl PlayApp {
    pub fn open_big_picture(&mut self, ctx: &egui::Context, now: f64) {
        if self.big.as_ref().is_some_and(|b| !b.is_closing()) {
            return;
        }
        self.big = Some(BigPicture::new(now));
        // (Test copies stay off-screen: full screen could land them on your monitor.)
        if !crate::test_offscreen() {
            ctx.send_viewport_cmd(egui::ViewportCommand::Fullscreen(true));
        }
    }

    pub fn close_big_picture(&mut self, ctx: &egui::Context, now: f64) {
        if let Some(b) = &mut self.big {
            if b.closing.is_none() {
                b.closing = Some(now);
                if !crate::test_offscreen() {
                    ctx.send_viewport_cmd(egui::ViewportCommand::Fullscreen(false));
                }
            }
        }
    }

    fn shelves(&self) -> Vec<Shelf> {
        let visible: Vec<&Game> = self.games.iter().filter(|g| !g.hidden).collect();
        let mut out = Vec::new();
        let mut recent: Vec<&Game> = visible.iter().copied().filter(|g| g.last_played.is_some()).collect();
        recent.sort_by_key(|g| std::cmp::Reverse(g.last_played));
        recent.truncate(15);
        if !recent.is_empty() {
            out.push(Shelf { title: "Continue playing".into(), games: recent.iter().map(|g| g.id).collect() });
        }
        let mut favs: Vec<&Game> = visible.iter().copied().filter(|g| g.favourite).collect();
        favs.sort_by(|a, b| a.sort_name.cmp(&b.sort_name));
        if !favs.is_empty() {
            out.push(Shelf { title: "Favourites".into(), games: favs.iter().map(|g| g.id).collect() });
        }
        for c in &self.collections {
            let mut in_c: Vec<&Game> = visible.iter().copied().filter(|g| g.collections.contains(&c.id)).collect();
            in_c.sort_by(|a, b| a.sort_name.cmp(&b.sort_name));
            if !in_c.is_empty() {
                out.push(Shelf { title: c.name.clone(), games: in_c.iter().map(|g| g.id).collect() });
            }
        }
        let mut all: Vec<&Game> = visible.clone();
        all.sort_by(|a, b| b.installed.cmp(&a.installed).then_with(|| a.sort_name.cmp(&b.sort_name)));
        if !all.is_empty() {
            out.push(Shelf { title: "All games".into(), games: all.iter().map(|g| g.id).collect() });
        }
        out
    }

    /// Controller and keyboard input for Big Picture.
    pub fn big_picture_input(&mut self, ctx: &egui::Context, pads: &[Pad], now: f64) {
        let Some(big) = &self.big else { return };
        if big.closing.is_some() {
            return;
        }
        let mut moves: Vec<Pad> = pads.to_vec();
        ctx.input(|i| {
            for (k, p) in [
                (egui::Key::ArrowLeft, Pad::Left),
                (egui::Key::ArrowRight, Pad::Right),
                (egui::Key::ArrowUp, Pad::Up),
                (egui::Key::ArrowDown, Pad::Down),
                (egui::Key::Enter, Pad::Confirm),
                (egui::Key::Escape, Pad::Back),
                (egui::Key::F, Pad::Favourite),
                (egui::Key::F11, Pad::BigPicture),
            ] {
                if i.key_pressed(k) {
                    moves.push(p);
                }
            }
        });
        let shelves = self.shelves();
        for p in moves {
            let Some(big) = &mut self.big else { return };
            big.cursor.resize(shelves.len(), 0);
            let shelf = big.shelf.min(shelves.len().saturating_sub(1));
            let len = shelves.get(shelf).map(|s| s.games.len()).unwrap_or(0);
            match p {
                Pad::Left => big.cursor[shelf] = big.cursor[shelf].saturating_sub(1),
                Pad::Right => big.cursor[shelf] = (big.cursor[shelf] + 1).min(len.saturating_sub(1)),
                Pad::Up => big.shelf = shelf.saturating_sub(1),
                Pad::Down => big.shelf = (shelf + 1).min(shelves.len().saturating_sub(1)),
                Pad::Confirm => {
                    if let Some(id) = shelves.get(shelf).and_then(|s| s.games.get(big.cursor[shelf].min(len.saturating_sub(1)))).copied() {
                        self.play(id, now);
                    }
                }
                Pad::Favourite => {
                    if let Some(id) = shelves.get(shelf).and_then(|s| s.games.get(big.cursor[shelf].min(len.saturating_sub(1)))).copied() {
                        self.toggle_favourite(id);
                    }
                }
                Pad::Back | Pad::BigPicture => self.close_big_picture(ctx, now),
            }
        }
    }

    /// Draws Big Picture over everything (when it's open).
    pub fn draw_big_picture(&mut self, ctx: &egui::Context, now: f64) {
        let Some(big) = &self.big else { return };
        let reduced = self.reduced;
        let t = match big.closing {
            Some(since) => 1.0 - anim::progress(now, since, CLOSE_SECS, reduced),
            None => anim::progress(now, big.since, OPEN_SECS, reduced),
        };
        if big.closing.is_some() && t <= 0.0 {
            self.big = None;
            return;
        }
        if t < 1.0 {
            ctx.request_repaint();
        }
        let e = anim::ease_out_cubic(t);
        let shelves = self.shelves();
        let screen = ctx.content_rect();
        let dt = ctx.input(|i| i.stable_dt).min(0.1);

        // Keep the cursors within the shelves, and find the chosen game.
        let (shelf, chosen) = {
            let big = self.big.as_mut().unwrap();
            big.cursor.resize(shelves.len(), 0);
            big.hscroll.resize_with(shelves.len(), Follow::default);
            big.shelf = big.shelf.min(shelves.len().saturating_sub(1));
            for (i, s) in shelves.iter().enumerate() {
                big.cursor[i] = big.cursor[i].min(s.games.len().saturating_sub(1));
            }
            let chosen = shelves.get(big.shelf).and_then(|s| s.games.get(big.cursor[big.shelf])).copied();
            if chosen.is_some() && big.bg.map(|b| b.0) != chosen {
                big.prev_bg = big.bg;
                big.bg = chosen.map(|id| (id, now));
            }
            (big.shelf, chosen)
        };
        let pal = self.pal.clone();

        egui::Area::new(Id::unique("big-picture"))
            .order(Order::Foreground)
            .fade_in(false)
            .fixed_pos(screen.min)
            .show(ctx, |ui: &mut Ui| {
                ui.set_min_size(screen.size());
                ui.multiply_opacity(e);
                let p = ui.painter().with_clip_rect(screen);
                p.rect_filled(screen, CornerRadius::ZERO, Color32::from_rgb(8, 8, 12));

                // ---- background: the chosen game's banner, crossfading
                let (bg, prev) = self.big.as_ref().map(|b| (b.bg, b.prev_bg)).unwrap_or((None, None));
                let fade = bg.map(|(_, since)| anim::ease_in_out_cubic(anim::progress(now, since, BG_FADE_SECS, reduced))).unwrap_or(1.0);
                if fade < 1.0 {
                    ctx.request_repaint();
                    if let Some((pid, _)) = prev {
                        self.big_background(ui, &p, pid, screen, 1.0);
                    }
                }
                if let Some((id, _)) = bg {
                    self.big_background(ui, &p, id, screen, fade);
                }
                // Darken towards the left and the bottom so text and covers read clearly.
                horizontal_fade(&p, screen, Color32::from_black_alpha(215), Color32::from_black_alpha(40));
                vertical_fade(&p, Rect::from_min_max(pos2(screen.left(), screen.top() + screen.height() * 0.35), screen.max), Color32::TRANSPARENT, Color32::from_black_alpha(230));

                // ---- top bar: brand and clock
                let top = screen.top() + 34.0;
                p.image(self.brand.id(), Rect::from_min_size(pos2(screen.left() + SIDE, top), vec2(30.0, 30.0)), Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), Color32::WHITE);
                p.text(pos2(screen.left() + SIDE + 42.0, top + 15.0), Align2::LEFT_CENTER, "MotionPlay", semibold(17.0), Color32::WHITE);
                let secs = crate::paths::now_secs() + crate::ui::stats::local_offset();
                let clock = format!("{:02}:{:02}", secs.rem_euclid(86_400) / 3600, secs.rem_euclid(3600) / 60);
                p.text(pos2(screen.right() - SIDE, top + 15.0), Align2::RIGHT_CENTER, clock, semibold(20.0), Color32::WHITE);
                ui.ctx().request_repaint_after(std::time::Duration::from_secs(20));

                // ---- the chosen game: logo or name, facts, description
                if let Some(game) = chosen.and_then(|id| self.game(id).cloned()) {
                    let x = screen.left() + SIDE;
                    let mut y = screen.top() + screen.height() * 0.15;
                    let logo_box = Rect::from_min_size(pos2(x, y), vec2((screen.width() * 0.36).min(560.0), (screen.height() * 0.16).max(110.0)));
                    let ppp = ui.ctx().pixels_per_point();
                    let mut drawn = false;
                    if let Some(logo) = &game.logo {
                        if let Art::Ready(tex, _) = self.art.image(&crate::paths::resolve(logo), (logo_box.width() * ppp) as u32, (logo_box.height() * ppp) as u32) {
                            let size = tex.size_vec2();
                            let scale = (logo_box.width() / size.x).min(logo_box.height() / size.y);
                            let r = Rect::from_min_size(pos2(logo_box.left(), logo_box.bottom() - size.y * scale), size * scale);
                            p.image(tex.id(), r, Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), Color32::WHITE.gamma_multiply(fade.max(0.3)));
                            drawn = true;
                        }
                    }
                    if !drawn {
                        let g = wrapped(ui, &game.name, semibold(54.0), Color32::WHITE, logo_box.width() + 200.0, 2);
                        p.galley(pos2(logo_box.left(), logo_box.bottom() - g.size().y), g, Color32::WHITE);
                    }
                    y = logo_box.bottom() + 22.0;
                    let mut facts = Vec::new();
                    if game.total_playtime() >= 60 {
                        facts.push(format!("{} played", playtime_text(game.total_playtime())));
                    }
                    if let Some(t) = game.last_played {
                        facts.push(format!("Last played {}", ago(t, crate::paths::now_secs()).to_lowercase()));
                    }
                    facts.push(crate::ui::game_page::store_label(&game.provider));
                    if !game.installed {
                        facts.push("Not installed".into());
                    }
                    p.text(pos2(x, y), Align2::LEFT_TOP, facts.join("   ·   "), semibold(16.0), Color32::from_white_alpha(220));
                    y += 34.0;
                    if !game.details.description.is_empty() {
                        let g = wrapped(ui, &game.details.description, regular(16.0), Color32::from_white_alpha(170), (screen.width() * 0.42).min(680.0), 3);
                        p.galley(pos2(x, y), g, Color32::from_white_alpha(170));
                    }
                }

                // ---- shelves
                let cover_h = (screen.height() * 0.27).clamp(180.0, 340.0);
                let cover_w = cover_h / 1.5;
                let gap = 22.0;
                let row_h = cover_h + 84.0;
                let base_y = screen.top() + screen.height() * 0.53;
                let big = self.big.as_mut().unwrap();
                let moving_v = big.vscroll.update(shelf as f32 * row_h, dt, reduced);
                let vs = big.vscroll.value;
                let mut moving = moving_v;
                let scrolls: Vec<f32> = shelves
                    .iter()
                    .enumerate()
                    .map(|(i, _)| {
                        let target = big.cursor[i] as f32 * (cover_w + gap);
                        moving |= big.hscroll[i].update(target, dt, reduced);
                        big.hscroll[i].value
                    })
                    .collect();
                let cursors = big.cursor.clone();
                if moving {
                    ctx.request_repaint();
                }
                let mut clicked: Option<(usize, usize)> = None;
                // Shelves stay in their own area (they never slide over the game's details).
                let shelf_area = Rect::from_min_max(pos2(screen.left(), base_y - 10.0), screen.max);
                let sp = p.with_clip_rect(shelf_area);
                for (si, s) in shelves.iter().enumerate() {
                    let y = base_y + si as f32 * row_h - vs;
                    if y > screen.bottom() || y + row_h < screen.top() + screen.height() * 0.45 {
                        continue;
                    }
                    let focused_shelf = si == shelf;
                    let shelf_alpha = if focused_shelf { 1.0 } else { 0.45 };
                    sp.text(pos2(screen.left() + SIDE, y), Align2::LEFT_TOP, &s.title, semibold(20.0), Color32::WHITE.gamma_multiply(shelf_alpha));
                    for (gi, id) in s.games.iter().enumerate() {
                        let x = screen.left() + SIDE + gi as f32 * (cover_w + gap) - scrolls[si];
                        if x > screen.right() || x + cover_w < screen.left() - cover_w {
                            continue;
                        }
                        let is_cursor = focused_shelf && cursors[si] == gi;
                        let pop = ui.ctx().animate_bool_with_time(Id::unique(("bp-pop", si, *id)), is_cursor, if reduced { 0.0 } else { 0.22 });
                        let rect = Rect::from_min_size(pos2(x, y + 38.0), vec2(cover_w, cover_h));
                        let r = Rect::from_center_size(rect.center(), rect.size() * (1.0 + 0.08 * anim::ease_out_back(pop)));
                        let resp = ui.interact(rect.intersect(shelf_area), Id::unique(("bp-card", si, *id)), Sense::click());
                        if resp.clicked() {
                            clicked = Some((si, gi));
                        }
                        let Some(game) = self.game(*id).cloned() else { continue };
                        if pop > 0.0 {
                            sp.add(Shadow { offset: [0, 14], blur: 40, spread: 0, color: Color32::from_black_alpha((160.0 * pop) as u8) }.as_shape(r, CornerRadius::same(14)));
                        }
                        let sub = ui.new_child(egui::UiBuilder::new().max_rect(r.expand(8.0)));
                        let mut cp = sub.painter().with_clip_rect(shelf_area.intersect(sub.clip_rect().expand(20.0)));
                        cp.set_opacity(shelf_alpha.max(pop));
                        self.draw_cover(&cp, &sub, &game, r, 14, now);
                        if !game.installed {
                            cp.rect_filled(r, CornerRadius::same(14), Color32::from_black_alpha(120));
                        }
                        if pop > 0.01 {
                            cp.rect_stroke(r, CornerRadius::same(14), Stroke::new(3.0, Color32::WHITE.gamma_multiply(pop)), StrokeKind::Outside);
                        }
                        if game.favourite {
                            crate::ui::game_page::heart(&cp, pos2(r.right() - 18.0, r.top() + 18.0), 7.0, pal.danger, 1.0);
                        }
                    }
                }
                if let Some((si, gi)) = clicked {
                    let big = self.big.as_mut().unwrap();
                    if big.shelf == si && big.cursor.get(si) == Some(&gi) {
                        if let Some(id) = shelves[si].games.get(gi) {
                            self.play(*id, now);
                        }
                    } else {
                        big.shelf = si;
                        big.cursor[si] = gi;
                    }
                }

                // ---- button hints
                let hint_y = screen.bottom() - 40.0;
                let mut hx = screen.right() - SIDE;
                let installed = chosen.and_then(|id| self.game(id)).is_some_and(|g| g.installed);
                for (button, label, color) in [
                    ("B", "Exit", Color32::from_rgb(232, 72, 85)),
                    ("Y", "Favourite", Color32::from_rgb(242, 196, 48)),
                    ("A", if installed { "Play" } else { "Install" }, Color32::from_rgb(76, 200, 110)),
                ] {
                    let tw = ui.fonts_mut(|f| f.layout_no_wrap(label.to_string(), semibold(15.0), Color32::WHITE).size().x);
                    let text_x = hx - tw;
                    p.text(pos2(text_x, hint_y), Align2::LEFT_CENTER, label, semibold(15.0), Color32::WHITE);
                    let c = pos2(text_x - 20.0, hint_y);
                    p.circle_filled(c, 13.0, color);
                    p.text(c, Align2::CENTER_CENTER, button, semibold(13.0), Color32::from_rgb(16, 16, 20));
                    hx = c.x - 13.0 - 30.0;
                }
                if shelves.is_empty() {
                    p.text(screen.center(), Align2::CENTER_CENTER, "Your library is empty. Add games, then come back here.", regular(18.0), Color32::from_white_alpha(200));
                }
            });
    }

    /// One game's banner (or cover, or colour) filling the screen.
    fn big_background(&mut self, ui: &Ui, p: &egui::Painter, id: i64, screen: Rect, alpha: f32) {
        let Some(game) = self.game(id).cloned() else { return };
        let ppp = ui.ctx().pixels_per_point();
        let tint = Color32::WHITE.gamma_multiply(alpha);
        if let Some(hero) = &game.hero {
            if let Art::Ready(tex, _) = self.art.image(&crate::paths::resolve(hero), (screen.width() * ppp).min(2560.0) as u32, (screen.height() * ppp).min(1440.0) as u32) {
                image_cover(p, tex.id(), tex.size_vec2(), screen, 0, tint);
                return;
            }
        }
        if let Some(cover) = &game.cover {
            if let Art::Ready(tex, _) = self.art.image(&crate::paths::resolve(cover), 96, 144) {
                image_cover(p, tex.id(), tex.size_vec2(), screen, 0, Color32::WHITE.gamma_multiply(alpha * 0.6));
                return;
            }
        }
        let tile = self.tile(&game);
        image_cover(p, tile.id(), tile.size_vec2(), screen, 0, tint);
    }
}

fn horizontal_fade(p: &egui::Painter, rect: Rect, left: Color32, right: Color32) {
    let mut mesh = Mesh::default();
    mesh.colored_vertex(rect.left_top(), left);
    mesh.colored_vertex(rect.right_top(), right);
    mesh.colored_vertex(rect.right_bottom(), right);
    mesh.colored_vertex(rect.left_bottom(), left);
    mesh.add_triangle(0, 1, 2);
    mesh.add_triangle(0, 2, 3);
    p.add(egui::Shape::mesh(mesh));
}

fn vertical_fade(p: &egui::Painter, rect: Rect, top: Color32, bottom: Color32) {
    let mut mesh = Mesh::default();
    mesh.colored_vertex(rect.left_top(), top);
    mesh.colored_vertex(rect.right_top(), top);
    mesh.colored_vertex(rect.right_bottom(), bottom);
    mesh.colored_vertex(rect.left_bottom(), bottom);
    mesh.add_triangle(0, 1, 2);
    mesh.add_triangle(0, 2, 3);
    p.add(egui::Shape::mesh(mesh));
}
