//! A game's own page: a wide banner with the game's logo, a big Play button,
//! play time and other facts, the description, details, and recent sessions.
//!
//! The banner drifts in with a slow, soft zoom as the page opens. Without a
//! banner, the cover (or the game's colour) fills in, darkened and faded.

use eframe::egui::{self, epaint::Mesh, pos2, vec2, Align2, Color32, CornerRadius, Id, Rect, Sense, Shadow, Stroke, StrokeKind, Ui};
use motion_ui::anim;
use motion_ui::style::{mix, regular, semibold};

use super::{action_button, button_width, image_cover, wrapped, Glyph, Kind};
use crate::app::{LibView, PlayApp, Route};
use crate::artwork::Art;
use crate::game::{ago, date, playtime_text, size_text, Game};

const SIDE: f32 = 40.0;

impl PlayApp {
    pub fn game_page(&mut self, ui: &mut Ui, id: i64, now: f64, open: f32) {
        let Some(game) = self.game(id).cloned() else {
            self.go(Route::Library, now);
            return;
        };
        let pal = self.pal.clone();
        let width = ui.available_width();
        let hero_h = (width * 0.36).clamp(260.0, 420.0);
        let (hero, _) = ui.allocate_exact_size(vec2(width, hero_h), Sense::hover());
        self.draw_hero(ui, &game, hero, now, open);

        // ---- the row under the banner: Play and friends on the left, facts on the right
        ui.add_space(22.0);
        let (row, _) = ui.allocate_exact_size(vec2(width, 52.0), Sense::hover());
        let left = row.left() + SIDE;
        let mut x = left;
        let running = self.running.get(&id).copied();
        let (label, icon, enabled) = if let Some(since) = running {
            (format!("Playing · {}", playtime_text((crate::paths::now_secs() - since).max(60))), None, false)
        } else if self.is_starting(id) {
            ("Starting…".to_string(), None, false)
        } else if game.installed {
            ("Play".to_string(), Some(Glyph::Play), true)
        } else {
            ("Install".to_string(), Some(Glyph::Download), true)
        };
        let pw = (button_width(ui, &label, icon.is_some()) + 30.0).max(160.0);
        let play = Rect::from_min_size(pos2(x, row.top()), vec2(pw, 52.0));
        if !enabled && running.is_some() {
            // A calm "playing" pill with a breathing dot.
            ui.painter().rect_filled(play, CornerRadius::same(12), pal.success.gamma_multiply(0.16));
            let t = if self.reduced { 0.5 } else { ((now * 2.0).sin() * 0.5 + 0.5) as f32 };
            let dot = pos2(play.left() + 22.0, play.center().y);
            ui.painter().circle_filled(dot, 4.0 + 3.0 * t, pal.success.gamma_multiply(0.25 * (1.0 - t)));
            ui.painter().circle_filled(dot, 4.0, pal.success);
            ui.painter().text(pos2(dot.x + 14.0, dot.y), Align2::LEFT_CENTER, &label, semibold(15.0), mix(pal.success, pal.text, 0.3));
            if !self.reduced {
                ui.ctx().request_repaint_after(std::time::Duration::from_millis(50));
            }
        } else if action_button(ui, play, Id::unique(("page-play", id)), &label, icon, Kind::Primary, enabled, &pal).clicked() {
            self.play(id, now);
        }
        x = play.right() + 12.0;

        // Favourite (a heart that fills in).
        let fav = Rect::from_min_size(pos2(x, row.top() + 4.0), vec2(44.0, 44.0));
        let fr = ui.interact(fav, Id::unique(("page-fav", id)), Sense::click()).on_hover_cursor(egui::CursorIcon::PointingHand);
        let fr = fr.on_hover_text(if game.favourite { "Remove from favourites" } else { "Add to favourites" });
        let fh = ui.ctx().animate_bool_with_time(fr.id, fr.hovered(), 0.12);
        let on = ui.ctx().animate_bool_with_time(Id::unique(("page-fav-on", id)), game.favourite, if self.reduced { 0.0 } else { 0.25 });
        ui.painter().rect_filled(fav, CornerRadius::same(12), mix(pal.surface, pal.text, 0.04 + 0.05 * fh));
        heart(ui.painter(), fav.center(), 9.0 * (1.0 + 0.15 * (on * (1.0 - on)) * 4.0), mix(pal.muted, pal.danger, on), on);
        if fr.clicked() {
            self.toggle_favourite(id);
        }
        x = fav.right() + 8.0;

        // Collections menu.
        let cw = button_width(ui, "Collections", false);
        let cb = Rect::from_min_size(pos2(x, row.top() + 4.0), vec2(cw, 44.0));
        let cr = action_button(ui, cb, Id::unique(("page-coll", id)), "Collections", None, Kind::Secondary, true, &pal);
        self.collections_menu(&cr, &game, now);
        x = cb.right() + 8.0;

        // More: edit, store page, folder, uninstall, hide.
        let mb = Rect::from_min_size(pos2(x, row.top() + 4.0), vec2(44.0, 44.0));
        let mr = action_button(ui, mb, Id::unique(("page-more", id)), "···", None, Kind::Secondary, true, &pal).on_hover_text("More");
        self.more_menu(&mr, &game, now);

        // Facts, right-aligned.
        let facts = self.facts(&game);
        let mut fx = row.right() - SIDE;
        for (k, v) in facts.iter().rev() {
            let vw = ui.fonts_mut(|f| f.layout_no_wrap(v.clone(), semibold(15.0), Color32::WHITE).size().x);
            let kw = ui.fonts_mut(|f| f.layout_no_wrap(k.to_uppercase(), semibold(10.5), Color32::WHITE).size().x);
            let w = vw.max(kw);
            if fx - w < mb.right() + 30.0 {
                break; // not enough room: the details card below has them all
            }
            ui.painter().text(pos2(fx - w, row.top() + 8.0), Align2::LEFT_TOP, k.to_uppercase(), semibold(10.5), pal.faint);
            ui.painter().text(pos2(fx - w, row.top() + 26.0), Align2::LEFT_TOP, v, semibold(15.0), pal.text);
            fx -= w + 34.0;
        }

        // ---- body: about + sessions on the left, details card on the right
        ui.add_space(30.0);
        let body_w = width - SIDE * 2.0;
        let side_w = (body_w * 0.34).clamp(260.0, 360.0);
        let main_w = body_w - side_w - 32.0;
        let top = ui.cursor().top();
        let main_x = row.left() + SIDE;
        let mut y = top;
        let p = ui.painter().clone();

        p.text(pos2(main_x, y), Align2::LEFT_TOP, "About", semibold(17.0), pal.text);
        y += 32.0;
        let about = if game.details.description.trim().is_empty() {
            if game.meta_fetched_at.is_none() && self.settings.auto_fetch {
                "Looking up details…".to_string()
            } else {
                "No description yet. Add one with Edit › Details.".to_string()
            }
        } else {
            game.details.description.clone()
        };
        let g = wrapped(ui, &about, regular(14.5), pal.muted, main_w, 12);
        let gh = g.size().y;
        p.galley(pos2(main_x, y), g, pal.muted);
        y += gh + 18.0;

        // Genre chips (click one to see your games of that genre).
        if !game.details.genres.is_empty() {
            let mut gx = main_x;
            for genre in &game.details.genres {
                let tw = ui.fonts_mut(|f| f.layout_no_wrap(genre.clone(), semibold(12.5), Color32::WHITE).size().x);
                let r = Rect::from_min_size(pos2(gx, y), vec2(tw + 24.0, 30.0));
                if r.right() > main_x + main_w {
                    break;
                }
                let resp = ui.interact(r, Id::unique(("genre-chip", id, genre.as_str())), Sense::click()).on_hover_cursor(egui::CursorIcon::PointingHand);
                let h = ui.ctx().animate_bool_with_time(resp.id, resp.hovered(), 0.12);
                p.rect_filled(r, CornerRadius::same(15), mix(pal.text.gamma_multiply(0.05), pal.accent.gamma_multiply(0.25), h));
                p.text(r.center(), Align2::CENTER_CENTER, genre, semibold(12.5), mix(pal.muted, pal.text, h));
                if resp.on_hover_text(format!("Show your {genre} games")).clicked() {
                    self.settings.genre_filter = Some(genre.clone());
                    self.settings.save();
                    self.show_library(LibView::All, now);
                }
                gx = r.right() + 8.0;
            }
            y += 30.0 + 26.0;
        }

        // Recent sessions.
        p.text(pos2(main_x, y), Align2::LEFT_TOP, "Recent play", semibold(17.0), pal.text);
        y += 32.0;
        let sessions = self.recent_sessions(id);
        if sessions.is_empty() {
            let note = if game.imported_playtime_s > 0 {
                "Sessions you play from MotionPlay will show here. Steam's own play time is included in the total above."
            } else {
                "Sessions you play from MotionPlay will show here."
            };
            let g = wrapped(ui, note, regular(13.5), pal.faint, main_w, 3);
            let gh = g.size().y;
            p.galley(pos2(main_x, y), g, pal.faint);
            y += gh;
        } else {
            let longest = sessions.iter().map(|s| s.duration_s).max().unwrap_or(1).max(1) as f32;
            let now_s = crate::paths::now_secs();
            for s in &sessions {
                let r = Rect::from_min_size(pos2(main_x, y), vec2(main_w, 30.0));
                p.text(pos2(r.left(), r.center().y), Align2::LEFT_CENTER, ago(s.started_at, now_s), regular(13.5), pal.muted);
                // A thin bar for how long it was (one colour: the accent).
                let bar_x = r.left() + 150.0;
                let bar_w = (r.width() - 150.0 - 90.0).max(40.0);
                let frac = s.duration_s as f32 / longest;
                let track = Rect::from_min_size(pos2(bar_x, r.center().y - 3.0), vec2(bar_w, 6.0));
                p.rect_filled(track, CornerRadius::same(3), pal.text.gamma_multiply(0.06));
                p.rect_filled(Rect::from_min_size(track.min, vec2((bar_w * frac).max(6.0), 6.0)), CornerRadius::same(3), pal.accent);
                p.text(pos2(r.right(), r.center().y), Align2::RIGHT_CENTER, playtime_text(s.duration_s), semibold(13.0), pal.text);
                ui.interact(r, Id::unique(("session", id, s.started_at)), Sense::hover())
                    .on_hover_text(format!("{} · {}", date(s.started_at), playtime_text(s.duration_s)));
                y += 34.0;
            }
        }

        // ---- details card on the right
        let card_x = main_x + main_w + 32.0;
        let rows = self.detail_rows(&game);
        let card_h = 24.0 + rows.len() as f32 * 46.0 + 8.0;
        let card = Rect::from_min_size(pos2(card_x, top), vec2(side_w, card_h));
        p.rect_filled(card, CornerRadius::same(14), mix(pal.background, pal.surface, 0.45));
        p.rect_stroke(card, CornerRadius::same(14), Stroke::new(1.0, pal.border), StrokeKind::Inside);
        let mut cy = card.top() + 18.0;
        for (k, v) in &rows {
            p.text(pos2(card.left() + 20.0, cy), Align2::LEFT_TOP, k.to_uppercase(), semibold(10.5), pal.faint);
            let g = wrapped(ui, v, regular(13.5), pal.text, side_w - 40.0, 1);
            p.galley(pos2(card.left() + 20.0, cy + 16.0), g, pal.text);
            cy += 46.0;
        }

        let bottom = y.max(card.bottom());
        ui.allocate_space(vec2(width, (bottom - top).max(0.0)));
    }

    /// The facts shown beside the Play button.
    fn facts(&self, game: &Game) -> Vec<(&'static str, String)> {
        let now = crate::paths::now_secs();
        let mut v = vec![("Play time", playtime_text(game.total_playtime()))];
        v.push(("Last played", game.last_played.map(|t| ago(t, now)).unwrap_or_else(|| "Never".to_string())));
        v.push(("Store", store_label(&game.provider)));
        if let Some(size) = game.install_size.filter(|s| *s > 0 && game.installed) {
            v.push(("Size", size_text(size)));
        }
        v
    }

    fn detail_rows(&self, game: &Game) -> Vec<(&'static str, String)> {
        let mut rows = Vec::new();
        let d = &game.details;
        if !d.developer.is_empty() {
            rows.push(("Developer", d.developer.clone()));
        }
        if !d.publisher.is_empty() {
            rows.push(("Publisher", d.publisher.clone()));
        }
        if !d.release_date.is_empty() {
            rows.push(("Released", nice_release(&d.release_date)));
        }
        if !d.genres.is_empty() {
            rows.push(("Genres", d.genres.join(", ")));
        }
        rows.push(("Store", store_label(&game.provider)));
        rows.push(("Play time", playtime_text(game.total_playtime())));
        if game.play_count > 0 {
            rows.push(("Sessions", game.play_count.to_string()));
        }
        rows.push(("Added", date(game.added_at)));
        if let Some(dir) = &game.install_dir {
            if game.installed {
                rows.push(("Folder", dir.clone()));
            }
        }
        rows
    }

    /// The banner, its soft fades, the back button and the logo (or title).
    fn draw_hero(&mut self, ui: &mut Ui, game: &Game, rect: Rect, now: f64, open: f32) {
        let pal = self.pal.clone();
        let p = ui.painter().with_clip_rect(rect);
        let ppp = ui.ctx().pixels_per_point();
        // A slow zoom-out as the page opens.
        let zoom = 1.0 + 0.05 * (1.0 - open);
        let art_rect = Rect::from_center_size(rect.center(), rect.size() * zoom);

        let mut drawn = false;
        if let Some(hero) = &game.hero {
            if let Art::Ready(tex, since) = self.art.image(&crate::paths::resolve(hero), (rect.width() * ppp) as u32, (rect.height() * ppp) as u32) {
                let t = anim::ease_out_cubic(anim::progress(now, since, 0.4, self.reduced));
                if t < 1.0 {
                    ui.ctx().request_repaint();
                }
                image_cover(&p, tex.id(), tex.size_vec2(), art_rect, 0, Color32::WHITE.gamma_multiply(t));
                drawn = true;
            }
        }
        if !drawn {
            // No banner: the cover, spread wide and dimmed, or the game's colour.
            let cover = game.cover.as_ref().map(|c| crate::paths::resolve(c));
            let mut used_cover = false;
            if let Some(c) = cover {
                if let Art::Ready(tex, _) = self.art.image(&c, 64, 96) {
                    image_cover(&p, tex.id(), tex.size_vec2(), art_rect, 0, Color32::WHITE.gamma_multiply(0.55));
                    used_cover = true;
                }
            }
            if !used_cover {
                let tile = self.tile(game);
                image_cover(&p, tile.id(), tile.size_vec2(), art_rect, 0, Color32::WHITE);
            }
        }

        // Fade the banner's bottom into the page, and darken its top a little for the back button.
        let bg = self.content_fill();
        let fade_h = rect.height() * 0.55;
        vertical_fade(&p, Rect::from_min_max(pos2(rect.left(), rect.bottom() - fade_h), rect.max), bg.gamma_multiply(0.0), bg);
        vertical_fade(&p, Rect::from_min_size(rect.min, vec2(rect.width(), 90.0)), Color32::from_black_alpha(90), Color32::TRANSPARENT);

        // Back.
        let back = Rect::from_min_size(rect.min + vec2(SIDE - 6.0, 22.0), vec2(108.0, 36.0));
        let br = ui.interact(back, Id::unique("page-back"), Sense::click()).on_hover_cursor(egui::CursorIcon::PointingHand);
        let bh = ui.ctx().animate_bool_with_time(br.id, br.hovered(), 0.12);
        p.rect_filled(back, CornerRadius::same(18), Color32::from_black_alpha((110.0 + 50.0 * bh) as u8));
        let c = pos2(back.left() + 20.0, back.center().y);
        p.line_segment([c + vec2(3.0, -5.0), c + vec2(-2.0, 0.0)], Stroke::new(1.8, Color32::WHITE));
        p.line_segment([c + vec2(-2.0, 0.0), c + vec2(3.0, 5.0)], Stroke::new(1.8, Color32::WHITE));
        let back_label = match self.lib_view {
            LibView::All => "Library".to_string(),
            LibView::Favourites => "Favourites".to_string(),
            LibView::Collection(cid) => self.collections.iter().find(|x| x.id == cid).map(|x| x.name.clone()).unwrap_or_else(|| "Library".into()),
        };
        let label = wrapped(ui, &back_label, semibold(13.0), Color32::WHITE, 70.0, 1);
        p.galley(pos2(back.left() + 32.0, back.center().y - label.size().y / 2.0), label, Color32::WHITE);
        if br.clicked() {
            self.reveal_selected = true;
            self.go(Route::Library, now);
        }

        // Logo, or the name in big letters, bottom-left.
        let logo_box = Rect::from_min_size(pos2(rect.left() + SIDE, rect.bottom() - 30.0 - 130.0), vec2((rect.width() * 0.42).min(420.0), 130.0));
        let rise = 16.0 * (1.0 - open);
        let mut logo_drawn = false;
        if let Some(logo) = &game.logo {
            if let Art::Ready(tex, _) = self.art.image(&crate::paths::resolve(logo), (logo_box.width() * ppp) as u32, (logo_box.height() * ppp) as u32) {
                let size = tex.size_vec2();
                let scale = (logo_box.width() / size.x).min(logo_box.height() / size.y);
                let r = Rect::from_min_size(pos2(logo_box.left(), logo_box.bottom() - size.y * scale + rise), size * scale);
                p.add(Shadow { offset: [0, 4], blur: 30, spread: 0, color: Color32::from_black_alpha(70) }.as_shape(r.shrink(r.height() * 0.2), CornerRadius::same(20)));
                p.image(tex.id(), r, Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), Color32::WHITE.gamma_multiply(open.max(0.2)));
                logo_drawn = true;
            }
        }
        if !logo_drawn {
            let g = wrapped(ui, &game.name, semibold(40.0), pal.text, logo_box.width() + 120.0, 2);
            let pos = pos2(logo_box.left(), logo_box.bottom() - g.size().y + rise);
            p.galley(pos + vec2(0.0, 2.0), g.clone(), Color32::from_black_alpha(80));
            p.galley(pos, g, pal.text);
        }
    }

    /// The Collections popup: tick the ones this game is in, or make a new one.
    fn collections_menu(&mut self, button: &egui::Response, game: &Game, now: f64) {
        let collections = self.collections.clone();
        let mut toggle: Option<(i64, bool)> = None;
        let mut new = false;
        egui::Popup::menu(button).show(|ui| {
            ui.set_min_width(220.0);
            if collections.is_empty() {
                ui.label(egui::RichText::new("No collections yet").color(self.pal.faint));
            }
            for c in &collections {
                let mut on = game.collections.contains(&c.id);
                if ui.checkbox(&mut on, &c.name).changed() {
                    toggle = Some((c.id, on));
                }
            }
            ui.separator();
            if ui.button("New collection…").clicked() {
                new = true;
                ui.close();
            }
        });
        if let Some((cid, on)) = toggle {
            self.set_in_collection(cid, game.id, on);
        }
        if new {
            self.ask_new_collection(Some(game.id), now);
        }
    }

    /// The "···" popup: edit, store page, folder, uninstall, hide/remove.
    fn more_menu(&mut self, button: &egui::Response, game: &Game, now: f64) {
        let provider = crate::providers::find(&game.provider);
        let caps = provider.capabilities();
        let store = provider.display_name();
        let manual = game.provider == crate::providers::manual::ID;
        let mut pick: Option<u8> = None;
        egui::Popup::menu(button).show(|ui| {
            ui.set_min_width(210.0);
            let mut item = |ui: &mut Ui, label: &str, n: u8| {
                if ui.button(label).clicked() {
                    pick = Some(n);
                    ui.close();
                }
            };
            item(ui, "Edit…", 0);
            if caps.store_page {
                item(ui, &format!("Open in {store}"), 1);
            }
            if game.installed && (Self::icon_file(game).is_some() || game.install_dir.is_some()) {
                item(ui, "Open file location", 2);
            }
            ui.separator();
            if game.installed && caps.uninstall {
                item(ui, &format!("Uninstall with {store}…"), 3);
            }
            item(ui, "Hide", 4);
            if manual {
                item(ui, "Remove from library", 5);
            }
        });
        match pick {
            Some(0) => self.open_editor_for(game.id, now),
            Some(1) => self.open_store_page(game.id, now),
            Some(2) => self.open_location(game.id, now),
            Some(3) => self.uninstall(game.id, now),
            Some(4) => {
                self.set_hidden(game.id, true, now);
                self.go(Route::Library, now);
            }
            Some(5) => self.ask_remove(game.id, now),
            _ => {}
        }
    }
}

/// The store's name as shown to you.
pub fn store_label(provider: &str) -> String {
    if provider == crate::providers::manual::ID {
        "Added by you".to_string()
    } else {
        crate::providers::find(provider).display_name().to_string()
    }
}

/// "2020-08-11" → "11 Aug 2020".
fn nice_release(s: &str) -> String {
    const MONTHS: [&str; 12] = ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"];
    let parts: Vec<&str> = s.split('-').collect();
    if let [y, m, d] = parts.as_slice() {
        if let (Ok(m), Ok(d)) = (m.parse::<usize>(), d.parse::<u32>()) {
            if (1..=12).contains(&m) && y.len() == 4 {
                return format!("{d} {} {y}", MONTHS[m - 1]);
            }
        }
    }
    s.to_string()
}

/// A rectangle shaded from `top` colour to `bottom` colour.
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

/// A heart, outlined, filling in as `fill` goes 0 → 1.
pub fn heart(p: &egui::Painter, c: egui::Pos2, r: f32, color: Color32, fill: f32) {
    let pts: Vec<egui::Pos2> = (0..48)
        .map(|i| {
            let t = i as f32 / 48.0 * std::f32::consts::TAU;
            // The classic heart curve, scaled to about `r`.
            let x = 16.0 * t.sin().powi(3);
            let y = 13.0 * t.cos() - 5.0 * (2.0 * t).cos() - 2.0 * (3.0 * t).cos() - (4.0 * t).cos();
            pos2(c.x + x * r / 16.0, c.y - y * r / 16.0 - r * 0.1)
        })
        .collect();
    if fill > 0.01 {
        let mut mesh = Mesh::default();
        mesh.colored_vertex(c, color.gamma_multiply(fill));
        for q in &pts {
            mesh.colored_vertex(*q, color.gamma_multiply(fill));
        }
        for i in 0..pts.len() as u32 {
            mesh.add_triangle(0, 1 + i, 1 + (i + 1) % pts.len() as u32);
        }
        p.add(egui::Shape::mesh(mesh));
    }
    p.add(egui::Shape::closed_line(pts, Stroke::new(1.7, color)));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn release_dates() {
        assert_eq!(nice_release("2020-08-11"), "11 Aug 2020");
        assert_eq!(nice_release("Coming soon"), "Coming soon");
    }
}
