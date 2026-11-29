//! The Stats page: how much you play, and what.
//!
//! Headline numbers as tiles, then three simple charts, each one series in the
//! theme's accent colour (so no legend is needed; the title names it): play
//! time per day for the last two weeks, your most played games, and play time
//! per store. Every bar shows its exact value on hover.

use std::collections::HashMap;

use eframe::egui::{self, pos2, vec2, Align2, Color32, CornerRadius, Id, Rect, Sense, Stroke, StrokeKind, Ui};
use motion_ui::anim;
use motion_ui::style::{mix, regular, semibold};

use super::game_page::store_label;
use super::{image_cover, wrapped};
use crate::app::PlayApp;
use crate::artwork::Art;
use crate::game::playtime_text;

const DAYS: i64 = 14;

/// Your time zone's offset from UTC, in seconds (so "today" means your today).
pub fn local_offset() -> i64 {
    local_offset_secs()
}

fn local_offset_secs() -> i64 {
    use windows::Win32::System::Time::{GetTimeZoneInformation, TIME_ZONE_INFORMATION};
    let mut tz = TIME_ZONE_INFORMATION::default();
    let id = unsafe { GetTimeZoneInformation(&mut tz) };
    let bias = tz.Bias + if id == 2 { tz.DaylightBias } else { tz.StandardBias };
    -(bias as i64) * 60
}

/// Play time per day for the last `DAYS` days, oldest first: (day start, seconds).
pub fn daily_totals(sessions: &[crate::db::Session], now: i64, offset: i64) -> Vec<(i64, i64)> {
    let today = (now + offset).div_euclid(86_400);
    let mut out: Vec<(i64, i64)> = (0..DAYS).map(|i| ((today - (DAYS - 1) + i) * 86_400 - offset, 0)).collect();
    for s in sessions {
        let day = (s.started_at + offset).div_euclid(86_400);
        let idx = day - (today - (DAYS - 1));
        if (0..DAYS).contains(&idx) {
            out[idx as usize].1 += s.duration_s;
        }
    }
    out
}

impl PlayApp {
    pub fn stats_page(&mut self, ui: &mut Ui, now: f64) {
        let pal = self.pal.clone();
        let width = ui.available_width();
        let now_s = crate::paths::now_secs();
        let offset = local_offset_secs();
        let recent = self.db.sessions_since(now_s - DAYS * 86_400 - 86_400);
        let days = daily_totals(&recent, now_s, offset);
        let reduced = self.reduced;
        let grow = anim::ease_out_cubic(anim::progress(now, self.route_since, 0.6, reduced));
        if grow < 1.0 {
            ui.ctx().request_repaint();
        }

        ui.label(egui::RichText::new("Stats").font(semibold(28.0)).color(pal.text));
        ui.label(egui::RichText::new("Play time counts games started from MotionPlay, plus what Steam already knew.").font(regular(13.5)).color(pal.muted));
        ui.add_space(22.0);

        // ---- headline tiles
        let games: Vec<_> = self.games.iter().filter(|g| !g.hidden).cloned().collect();
        let total: i64 = games.iter().map(|g| g.total_playtime()).sum();
        let played = games.iter().filter(|g| g.total_playtime() >= 60).count();
        let week: i64 = days.iter().rev().take(7).map(|d| d.1).sum();
        let top = games.iter().max_by_key(|g| g.total_playtime()).filter(|g| g.total_playtime() > 0);
        let tiles = [
            ("Total play time", playtime_text(total)),
            ("Games played", played.to_string()),
            ("Last 7 days", playtime_text(week)),
            ("Most played", top.map(|g| g.name.clone()).unwrap_or_else(|| "—".into())),
        ];
        let gap = 16.0;
        let tw = (width - gap * 3.0) / 4.0;
        let (row, _) = ui.allocate_exact_size(vec2(width, 96.0), Sense::hover());
        for (i, (k, v)) in tiles.iter().enumerate() {
            let r = Rect::from_min_size(pos2(row.left() + i as f32 * (tw + gap), row.top()), vec2(tw, 96.0));
            let p = ui.painter();
            p.rect_filled(r, CornerRadius::same(14), mix(pal.background, pal.surface, 0.45));
            p.rect_stroke(r, CornerRadius::same(14), Stroke::new(1.0, pal.border), StrokeKind::Inside);
            p.text(pos2(r.left() + 20.0, r.top() + 20.0), Align2::LEFT_TOP, k.to_uppercase(), semibold(11.0), pal.faint);
            let g = wrapped(ui, v, semibold(24.0), pal.text, r.width() - 40.0, 1);
            p.galley(pos2(r.left() + 20.0, r.top() + 44.0), g, pal.text);
        }
        ui.add_space(30.0);

        // ---- play time per day
        section(ui, &pal, "Play time, last 14 days");
        let (chart, _) = ui.allocate_exact_size(vec2(width, 220.0), Sense::hover());
        self.day_chart(ui, chart, &days, offset, grow);
        ui.add_space(30.0);

        // ---- most played + by store, side by side
        let col_w = (width - 32.0) / 2.0;
        let mut ranked: Vec<_> = games.iter().filter(|g| g.total_playtime() >= 60).cloned().collect();
        ranked.sort_by_key(|g| std::cmp::Reverse(g.total_playtime()));
        ranked.truncate(8);
        let mut stores: HashMap<String, i64> = HashMap::new();
        for g in &games {
            *stores.entry(store_label(&g.provider)).or_default() += g.total_playtime();
        }
        let mut stores: Vec<(String, i64)> = stores.into_iter().filter(|(_, s)| *s >= 60).collect();
        stores.sort_by_key(|(_, s)| std::cmp::Reverse(*s));

        let rows = ranked.len().max(stores.len()).max(1);
        let (area, _) = ui.allocate_exact_size(vec2(width, 40.0 + rows as f32 * 44.0), Sense::hover());
        let left = Rect::from_min_size(area.min, vec2(col_w, area.height()));
        let right = Rect::from_min_size(pos2(area.left() + col_w + 32.0, area.top()), vec2(col_w, area.height()));
        ui.painter().text(left.min, Align2::LEFT_TOP, "Most played", semibold(17.0), pal.text);
        ui.painter().text(right.min, Align2::LEFT_TOP, "By store", semibold(17.0), pal.text);

        if ranked.is_empty() {
            ui.painter().text(left.min + vec2(0.0, 40.0), Align2::LEFT_TOP, "Play something from MotionPlay and it shows up here.", regular(13.5), pal.faint);
        }
        let max_game = ranked.first().map(|g| g.total_playtime()).unwrap_or(1).max(1) as f32;
        for (i, g) in ranked.iter().enumerate() {
            let r = Rect::from_min_size(pos2(left.left(), left.top() + 40.0 + i as f32 * 44.0), vec2(col_w, 36.0));
            // A small cover beside the bar.
            let thumb = Rect::from_min_size(r.min, vec2(24.0, 36.0));
            let ppp = ui.ctx().pixels_per_point();
            let drawn = g.cover.as_ref().is_some_and(|c| {
                if let Art::Ready(tex, _) = self.art.image(&crate::paths::resolve(c), (24.0 * ppp) as u32, (36.0 * ppp) as u32) {
                    image_cover(ui.painter(), tex.id(), tex.size_vec2(), thumb, 4, Color32::WHITE);
                    true
                } else {
                    false
                }
            });
            if !drawn {
                let tile = self.tile(g);
                image_cover(ui.painter(), tile.id(), tile.size_vec2(), thumb, 4, Color32::WHITE);
            }
            let label_r = Rect::from_min_max(pos2(thumb.right() + 10.0, r.top()), r.max);
            self.hbar(ui, label_r, &g.name, g.total_playtime(), max_game, grow, Id::unique(("top", g.id)));
            let click = ui.interact(r, Id::unique(("top-open", g.id)), Sense::click()).on_hover_cursor(egui::CursorIcon::PointingHand);
            if click.clicked() {
                self.open_game(g.id, now);
            }
        }

        if stores.is_empty() {
            ui.painter().text(right.min + vec2(0.0, 40.0), Align2::LEFT_TOP, "Nothing yet.", regular(13.5), pal.faint);
        }
        let max_store = stores.first().map(|s| s.1).unwrap_or(1).max(1) as f32;
        for (i, (name, secs)) in stores.iter().enumerate() {
            let r = Rect::from_min_size(pos2(right.left(), right.top() + 40.0 + i as f32 * 44.0), vec2(col_w, 36.0));
            self.hbar(ui, r, name, *secs, max_store, grow, Id::unique(("store-bar", name.as_str())));
        }
    }

    /// One labelled horizontal bar: name and value above, bar below.
    #[allow(clippy::too_many_arguments)]
    fn hbar(&self, ui: &Ui, r: Rect, label: &str, secs: i64, max: f32, grow: f32, id: Id) {
        let pal = &self.pal;
        let p = ui.painter();
        let value = playtime_text(secs);
        let vw = ui.fonts_mut(|f| f.layout_no_wrap(value.clone(), semibold(12.5), Color32::WHITE).size().x);
        let g = wrapped(ui, label, regular(13.0), pal.text, r.width() - vw - 16.0, 1);
        p.galley(pos2(r.left(), r.top()), g, pal.text);
        p.text(pos2(r.right(), r.top()), Align2::RIGHT_TOP, value, semibold(12.5), pal.text);
        let track = Rect::from_min_size(pos2(r.left(), r.bottom() - 8.0), vec2(r.width(), 6.0));
        p.rect_filled(track, CornerRadius::same(3), pal.text.gamma_multiply(0.06));
        let w = (track.width() * (secs as f32 / max) * grow).max(6.0);
        let resp = ui.interact(r, id, Sense::hover());
        let h = ui.ctx().animate_bool_with_time(id, resp.hovered(), 0.12);
        p.rect_filled(Rect::from_min_size(track.min, vec2(w, 6.0)), CornerRadius::same(3), mix(pal.accent, Color32::WHITE, 0.15 * h));
        resp.on_hover_text(format!("{label}: {}", playtime_text(secs)));
    }

    /// Vertical bars, one per day; today is the last one.
    fn day_chart(&self, ui: &Ui, rect: Rect, days: &[(i64, i64)], offset: i64, grow: f32) {
        let pal = &self.pal;
        let p = ui.painter();
        let plot = Rect::from_min_max(pos2(rect.left() + 52.0, rect.top() + 8.0), pos2(rect.right(), rect.bottom() - 26.0));
        let max_secs = days.iter().map(|d| d.1).max().unwrap_or(0);
        // A tidy top for the scale: whole hours (or 30 minutes when it's quiet).
        let step = if max_secs <= 1800 { 900 } else if max_secs <= 7200 { 1800 } else { 3600 * ((max_secs / 3600) / 4 + 1) };
        let top = (((max_secs.max(1) + step - 1) / step) * step).max(step);
        // Recessive grid lines with their labels.
        let mut v = 0;
        while v <= top {
            let y = plot.bottom() - plot.height() * (v as f32 / top as f32);
            p.hline(plot.x_range(), y, Stroke::new(1.0, pal.border.gamma_multiply(if v == 0 { 1.0 } else { 0.55 })));
            let label = if v == 0 { "0".to_string() } else if v % 3600 == 0 { format!("{}h", v / 3600) } else { format!("{}m", v / 60) };
            p.text(pos2(plot.left() - 10.0, y), Align2::RIGHT_CENTER, label, regular(11.0), pal.faint);
            v += step;
        }
        if max_secs == 0 {
            p.text(plot.center(), Align2::CENTER_CENTER, "No play in the last two weeks", regular(13.5), pal.faint);
        }
        let n = days.len().max(1) as f32;
        let slot = plot.width() / n;
        let bar_w = (slot * 0.56).clamp(6.0, 34.0);
        for (i, (start, secs)) in days.iter().enumerate() {
            let cx = plot.left() + slot * (i as f32 + 0.5);
            let h = plot.height() * (*secs as f32 / top as f32) * grow;
            let id = Id::unique(("day-bar", i));
            let hit = Rect::from_center_size(pos2(cx, plot.center().y), vec2(slot, plot.height()));
            let resp = ui.interact(hit, id, Sense::hover());
            let hv = ui.ctx().animate_bool_with_time(id, resp.hovered(), 0.12);
            if hv > 0.0 {
                p.rect_filled(hit, CornerRadius::same(6), pal.text.gamma_multiply(0.04 * hv));
            }
            if *secs > 0 {
                // Rounded top, square foot on the baseline.
                let bar = Rect::from_min_max(pos2(cx - bar_w / 2.0, plot.bottom() - h.max(4.0)), pos2(cx + bar_w / 2.0, plot.bottom()));
                let corner = CornerRadius { nw: 4, ne: 4, sw: 0, se: 0 };
                p.rect_filled(bar, corner, mix(pal.accent, Color32::WHITE, 0.15 * hv));
            }
            // Day labels: every other one, plus today.
            let day_label = crate::game::date(start + offset);
            let short: String = day_label.split(' ').take(2).collect::<Vec<_>>().join(" ");
            if i % 2 == (days.len() - 1) % 2 {
                let text = if i == days.len() - 1 { "Today".to_string() } else { short.clone() };
                p.text(pos2(cx, plot.bottom() + 8.0), Align2::CENTER_TOP, text, regular(11.0), pal.faint);
            }
            resp.on_hover_text(format!("{short}: {}", if *secs > 0 { playtime_text(*secs) } else { "no play".to_string() }));
        }
    }
}

fn section(ui: &mut Ui, pal: &motion_ui::style::Palette, title: &str) {
    ui.label(egui::RichText::new(title).font(semibold(17.0)).color(pal.text));
    ui.add_space(12.0);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db::Session;

    #[test]
    fn days_add_up() {
        let now = 1_772_323_200 + 12 * 3600; // midday, 1 Mar 2026 (UTC)
        let s = |started_at, duration_s| Session { game_id: 1, started_at, duration_s };
        let sessions = vec![s(now - 3600, 1800), s(now - 7200, 600), s(now - 86_400, 900), s(now - 30 * 86_400, 5000)];
        let days = daily_totals(&sessions, now, 0);
        assert_eq!(days.len(), DAYS as usize);
        assert_eq!(days.last().unwrap().1, 2400, "today");
        assert_eq!(days[days.len() - 2].1, 900, "yesterday");
        assert_eq!(days.iter().map(|d| d.1).sum::<i64>(), 3300, "a month ago isn't counted");
        // An hour ahead of UTC: 23:30 UTC belongs to the next day.
        let late = vec![s(1_772_323_200 + 23 * 3600 + 1800, 600)];
        let d = daily_totals(&late, 1_772_323_200 + 86_400 + 3600, 3600);
        assert_eq!(d.last().unwrap().1, 600);
    }
}
