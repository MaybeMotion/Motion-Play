//! MotionPlay's screens and the small drawing pieces they share.
//!
//! Shared Motion controls (toggle, segmented picker, setting rows) come from
//! `motion_ui::widgets`; what's here is specific to MotionPlay, drawn in the
//! same style as MotionHub.

pub mod editor;
pub mod game_page;
pub mod library;
pub mod stats;
pub mod overlay;
pub mod settings_page;
pub mod sidebar;

use eframe::egui::{
    self, epaint::RectShape, pos2, vec2, Align2, Color32, ColorImage, CornerRadius, Id, Margin, Painter, Pos2, Rect,
    Response, RichText, Sense, Shadow, Stroke, StrokeKind, TextureId, Ui,
};
use motion_ui::style::{mix, regular, semibold, Palette};

// ------------------------------------------------------------ palette

/// A palette part-way between two themes (for the smooth theme change).
pub fn blend(a: &Palette, b: &Palette, t: f32) -> Palette {
    let m = |x: Color32, y: Color32| mix(x, y, t);
    Palette {
        dark: if t < 0.5 { a.dark } else { b.dark },
        background: m(a.background, b.background),
        glass: m(a.glass, b.glass),
        surface: m(a.surface, b.surface),
        text: m(a.text, b.text),
        muted: m(a.muted, b.muted),
        faint: m(a.faint, b.faint),
        accent: m(a.accent, b.accent),
        on_accent: m(a.on_accent, b.on_accent),
        selection: m(a.selection, b.selection),
        selection_text: m(a.selection_text, b.selection_text),
        selection_muted: m(a.selection_muted, b.selection_muted),
        border: m(a.border, b.border),
        danger: m(a.danger, b.danger),
        success: m(a.success, b.success),
        shadow: m(a.shadow, b.shadow),
        radius: a.radius + (b.radius - a.radius) * t,
        bold_selection: if t < 0.5 { a.bold_selection } else { b.bold_selection },
    }
}

// ------------------------------------------------------------ text

/// Lays out text wrapped to `width`, cut to `max_rows` lines with "…".
pub fn wrapped(ui: &Ui, text: &str, font: egui::FontId, color: Color32, width: f32, max_rows: usize) -> std::sync::Arc<egui::Galley> {
    let mut job = egui::text::LayoutJob::simple(text.to_string(), font, color, width);
    job.wrap.max_rows = max_rows;
    job.wrap.overflow_character = Some('…');
    ui.fonts_mut(|f| f.layout_job(job))
}

/// A centred, wrapped version of `wrapped`.
pub fn wrapped_centred(ui: &Ui, text: &str, font: egui::FontId, color: Color32, width: f32, max_rows: usize) -> std::sync::Arc<egui::Galley> {
    let mut job = egui::text::LayoutJob::simple(text.to_string(), font, color, width);
    job.wrap.max_rows = max_rows;
    job.wrap.overflow_character = Some('…');
    job.halign = egui::Align::Center;
    ui.fonts_mut(|f| f.layout_job(job))
}

// ------------------------------------------------------------ glyphs

#[derive(Clone, Copy, PartialEq)]
pub enum Glyph {
    Grid,
    Gear,
    Search,
    Close,
    Plus,
    Play,
    Folder,
    Image,
    Download,
    /// Store marks: simple drawings, not the stores' real logos.
    Steam,
    Epic,
    Xbox,
    /// A few letters, for stores marked by their initials (GOG, EA, ...).
    Letters(&'static str),
    /// Stacked folders: games found in your game folders.
    Folders,
    /// Bars: the Stats page.
    Chart,
    /// A heart outline (Favourites; drawn by `game_page::heart`).
    Heart,
    /// Stacked cards: a collection.
    Stack,
    /// Rows: list view.
    List,
    /// A game controller: Big Picture.
    Controller,
}

/// The mark drawn on a card for a game's store.
pub fn store_glyph(provider: &str) -> Glyph {
    use crate::providers as p;
    match provider {
        p::steam::ID => Glyph::Steam,
        p::epic::ID => Glyph::Epic,
        p::xbox::ID => Glyph::Xbox,
        p::gog::ID => Glyph::Letters("G"),
        p::ea::ID => Glyph::Letters("EA"),
        p::ubisoft::ID => Glyph::Letters("U"),
        p::battlenet::ID => Glyph::Letters("B"),
        p::riot::ID => Glyph::Letters("R"),
        p::folders::ID => Glyph::Folders,
        _ => Glyph::Folder,
    }
}

/// Simple line icons, drawn so they stay sharp at any size. `s` is about 16.
pub fn glyph(p: &Painter, g: Glyph, c: Pos2, s: f32, color: Color32) {
    let k = s / 16.0;
    let w = 1.6 * k.max(0.9);
    let st = Stroke::new(w, color);
    let at = |x: f32, y: f32| pos2(c.x + x * k, c.y + y * k);
    match g {
        Glyph::Grid => {
            for (x, y) in [(-4.0, -4.0), (4.0, -4.0), (-4.0, 4.0), (4.0, 4.0)] {
                let r = Rect::from_center_size(at(x, y), vec2(6.0 * k, 6.0 * k));
                p.rect_stroke(r, CornerRadius::same((2.0 * k) as u8), st, StrokeKind::Middle);
            }
        }
        Glyph::Gear => {
            p.circle_stroke(c, 4.6 * k, st);
            p.circle_stroke(c, 1.6 * k, Stroke::new(w * 0.9, color));
            for i in 0..8 {
                let a = i as f32 * std::f32::consts::TAU / 8.0;
                let (sn, cs) = a.sin_cos();
                p.line_segment([at(cs * 5.6, sn * 5.6), at(cs * 7.6, sn * 7.6)], Stroke::new(w * 1.25, color));
            }
        }
        Glyph::Search => {
            p.circle_stroke(at(-1.5, -1.5), 5.2 * k, st);
            p.line_segment([at(2.4, 2.4), at(6.5, 6.5)], st);
        }
        Glyph::Close => {
            p.line_segment([at(-5.0, -5.0), at(5.0, 5.0)], st);
            p.line_segment([at(5.0, -5.0), at(-5.0, 5.0)], st);
        }
        Glyph::Plus => {
            p.line_segment([at(0.0, -6.0), at(0.0, 6.0)], st);
            p.line_segment([at(-6.0, 0.0), at(6.0, 0.0)], st);
        }
        Glyph::Play => {
            // A filled triangle, nudged right so it looks centred.
            let pts = vec![at(-3.6, -6.0), at(6.2, 0.0), at(-3.6, 6.0)];
            p.add(egui::Shape::convex_polygon(pts, color, Stroke::new(w * 0.8, color)));
        }
        Glyph::Folder => {
            let pts = vec![at(-6.5, -4.5), at(-2.0, -4.5), at(-0.5, -3.0), at(6.5, -3.0), at(6.5, 5.0), at(-6.5, 5.0)];
            p.add(egui::Shape::closed_line(pts, st));
        }
        Glyph::Download => {
            p.line_segment([at(0.0, -6.5), at(0.0, 2.5)], st);
            p.line_segment([at(-4.0, -1.5), at(0.0, 2.5)], st);
            p.line_segment([at(4.0, -1.5), at(0.0, 2.5)], st);
            p.line_segment([at(-6.0, 6.5), at(6.0, 6.5)], st);
        }
        Glyph::Steam => {
            // A ring with a small wheel and a rod: a nod to Steam's piston.
            p.circle_stroke(c, 6.8 * k, st);
            p.circle_stroke(at(2.4, -2.0), 2.3 * k, st);
            p.line_segment([at(0.6, -0.4), at(-4.5, 3.6)], Stroke::new(w * 1.2, color));
            p.circle_filled(at(-4.5, 3.6), 1.4 * k, color);
        }
        Glyph::Epic => {
            // A shield with an "E".
            let shield = vec![at(-5.5, -7.0), at(5.5, -7.0), at(5.5, 3.5), at(0.0, 7.5), at(-5.5, 3.5)];
            p.add(egui::Shape::closed_line(shield, st));
            p.line_segment([at(-2.2, -3.8), at(-2.2, 2.6)], st);
            p.line_segment([at(-2.2, -3.8), at(2.4, -3.8)], st);
            p.line_segment([at(-2.2, -0.6), at(1.8, -0.6)], st);
            p.line_segment([at(-2.2, 2.6), at(2.4, 2.6)], st);
        }
        Glyph::Xbox => {
            // A ring with two crossing curves.
            p.circle_stroke(c, 6.8 * k, st);
            p.add(egui::Shape::line(vec![at(-4.2, -4.6), at(-1.0, -0.6), at(0.0, 0.6), at(3.6, 5.0)], st));
            p.add(egui::Shape::line(vec![at(4.2, -4.6), at(1.0, -0.6), at(0.0, 0.6), at(-3.6, 5.0)], st));
        }
        Glyph::Letters(text) => {
            let size = if text.len() > 1 { 8.6 } else { 10.5 } * k;
            p.text(c + vec2(0.0, 0.3 * k), Align2::CENTER_CENTER, text, semibold(size), color);
        }
        Glyph::Folders => {
            let back = vec![at(-4.5, -6.5), at(-1.0, -6.5), at(0.2, -5.2), at(7.0, -5.2), at(7.0, 2.5)];
            p.add(egui::Shape::line(back, st));
            let front = vec![at(-6.5, -3.5), at(-2.5, -3.5), at(-1.2, -2.0), at(5.0, -2.0), at(5.0, 5.5), at(-6.5, 5.5)];
            p.add(egui::Shape::closed_line(front, st));
        }
        Glyph::Chart => {
            for (x, h) in [(-5.0, 5.0), (0.0, 10.0), (5.0, 7.0)] {
                p.line_segment([at(x, 6.0), at(x, 6.0 - h)], Stroke::new(w * 1.5, color));
            }
        }
        Glyph::Heart => game_page::heart(p, c, 7.0 * k, color, 0.0),
        Glyph::Stack => {
            let back = Rect::from_center_size(at(1.5, -1.5), vec2(10.0 * k, 10.0 * k));
            p.rect_stroke(back, CornerRadius::same((2.0 * k) as u8), Stroke::new(w * 0.8, color.gamma_multiply(0.6)), StrokeKind::Middle);
            let front = Rect::from_center_size(at(-1.5, 1.5), vec2(10.0 * k, 10.0 * k));
            p.rect_stroke(front, CornerRadius::same((2.0 * k) as u8), st, StrokeKind::Middle);
        }
        Glyph::Controller => {
            // A rounded pad body with two grips, a d-pad and two buttons.
            let body = vec![
                at(-7.5, -1.0),
                at(-6.0, -4.0),
                at(6.0, -4.0),
                at(7.5, -1.0),
                at(7.5, 3.5),
                at(5.0, 5.0),
                at(3.0, 2.5),
                at(-3.0, 2.5),
                at(-5.0, 5.0),
                at(-7.5, 3.5),
            ];
            p.add(egui::Shape::closed_line(body, st));
            p.line_segment([at(-5.0, -0.8), at(-2.4, -0.8)], Stroke::new(w * 0.9, color));
            p.line_segment([at(-3.7, -2.1), at(-3.7, 0.5)], Stroke::new(w * 0.9, color));
            p.circle_filled(at(3.0, -1.4), 0.9 * k, color);
            p.circle_filled(at(4.8, 0.2), 0.9 * k, color);
        }
        Glyph::List => {
            for y in [-4.5, 0.0, 4.5] {
                p.circle_filled(at(-5.5, y), 1.1 * k, color);
                p.line_segment([at(-2.5, y), at(6.5, y)], st);
            }
        }
        Glyph::Image => {
            let r = Rect::from_center_size(c, vec2(14.0 * k, 11.0 * k));
            p.rect_stroke(r, CornerRadius::same((2.0 * k) as u8), st, StrokeKind::Middle);
            p.add(egui::Shape::line(vec![at(-5.5, 4.0), at(-1.5, -0.5), at(1.5, 2.5), at(3.0, 1.0), at(5.5, 3.5)], st));
            p.circle_filled(at(3.0, -2.0), 1.2 * k, color);
        }
    }
}

// ------------------------------------------------------------ pieces

/// A soft coloured glow (a blurred shadow with no offset) behind `rect`.
pub fn glow(p: &Painter, rect: Rect, radius: f32, color: Color32, blur: f32) {
    let shadow = Shadow {
        offset: [0, 0],
        blur: blur.clamp(0.0, 255.0) as u8,
        spread: 0,
        color,
    };
    p.add(shadow.as_shape(rect, CornerRadius::same(radius as u8)));
}

/// A picture drawn into a rounded rectangle, cropped to fill it (like CSS
/// `object-fit: cover`). `tint` fades it.
pub fn image_cover(p: &Painter, tex: TextureId, tex_size: egui::Vec2, rect: Rect, radius: u8, tint: Color32) {
    let (iw, ih) = (tex_size.x.max(1.0), tex_size.y.max(1.0));
    let scale = (rect.width() / iw).max(rect.height() / ih);
    let (vw, vh) = (rect.width() / (iw * scale), rect.height() / (ih * scale));
    let uv = Rect::from_min_max(pos2((1.0 - vw) / 2.0, (1.0 - vh) / 2.0), pos2((1.0 + vw) / 2.0, (1.0 + vh) / 2.0));
    p.add(RectShape::filled(rect, CornerRadius::same(radius), tint).with_texture(tex, uv));
}

/// A picture fitted inside `rect` (nothing cropped), keeping its shape.
pub fn image_fit(p: &Painter, tex: TextureId, tex_size: egui::Vec2, rect: Rect, tint: Color32) {
    let scale = (rect.width() / tex_size.x.max(1.0)).min(rect.height() / tex_size.y.max(1.0));
    let r = Rect::from_center_size(rect.center(), tex_size * scale);
    p.image(tex, r, Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), tint);
}

#[derive(Clone, Copy, PartialEq)]
pub enum Kind {
    Primary,
    Secondary,
    Ghost,
    Danger,
}

/// A big rounded button placed at `rect`. Hover brightens it (and gives the
/// primary one a soft glow), pressing sinks it a little.
#[allow(clippy::too_many_arguments)]
pub fn action_button(ui: &mut Ui, rect: Rect, id: Id, label: &str, icon: Option<Glyph>, kind: Kind, enabled: bool, pal: &Palette) -> Response {
    let sense = if enabled { Sense::click() } else { Sense::hover() };
    let resp = ui.interact(rect, id, sense);
    let hover = ui.ctx().animate_bool_with_time(id, enabled && resp.hovered(), 0.14);
    let p = ui.painter();
    let rect = if enabled && resp.is_pointer_button_down_on() { rect.shrink(1.5) } else { rect };
    let corner = CornerRadius::same(10);
    let accent = pal.accent;
    let (fill, fg) = match kind {
        Kind::Primary => (mix(accent, Color32::WHITE, 0.12 * hover), pal.on_accent),
        Kind::Danger => (mix(pal.danger, Color32::WHITE, 0.12 * hover), Color32::WHITE),
        Kind::Secondary => (mix(mix(pal.surface, pal.background, 0.1), pal.text, 0.05 + 0.07 * hover), pal.text),
        Kind::Ghost => (pal.text.gamma_multiply(0.07 * hover), mix(pal.muted, pal.text, hover)),
    };
    let (fill, fg) = if enabled { (fill, fg) } else { (mix(pal.surface, pal.background, 0.3), pal.faint) };
    if matches!(kind, Kind::Primary | Kind::Danger) && enabled && hover > 0.0 {
        let c = if kind == Kind::Danger { pal.danger } else { accent };
        glow(p, rect.translate(vec2(0.0, 3.0)), 10.0, c.gamma_multiply(0.45 * hover), 18.0);
    }
    p.rect_filled(rect, corner, fill);
    if kind == Kind::Secondary || !enabled {
        p.rect_stroke(rect, corner, Stroke::new(1.0, pal.border), StrokeKind::Inside);
    }
    let font = semibold(13.5);
    let tw = ui.fonts_mut(|f| f.layout_no_wrap(label.to_string(), font.clone(), fg).size().x);
    let icon_w = if icon.is_some() { 22.0 } else { 0.0 };
    let x = rect.center().x - (tw + icon_w) / 2.0;
    if let Some(g) = icon {
        glyph(p, g, pos2(x + 7.0, rect.center().y), 13.0, fg);
    }
    p.text(pos2(x + icon_w, rect.center().y), Align2::LEFT_CENTER, label, font, fg);
    if enabled {
        resp.on_hover_cursor(egui::CursorIcon::PointingHand)
    } else {
        resp
    }
}

/// How wide `action_button` wants to be for this label.
pub fn button_width(ui: &Ui, label: &str, icon: bool) -> f32 {
    let tw = ui.fonts_mut(|f| f.layout_no_wrap(label.to_string(), semibold(13.5), Color32::WHITE).size().x);
    (tw + if icon { 22.0 } else { 0.0 } + 40.0).max(96.0)
}

/// A themed single-line text box at `rect`: soft fill, an outline that turns
/// accent-coloured (with a faint glow) while typing, and hint text.
#[allow(clippy::too_many_arguments)]
pub fn text_field(
    ui: &mut Ui,
    pal: &Palette,
    rect: Rect,
    id: Id,
    text: &mut String,
    hint: &str,
    icon: Option<Glyph>,
    reduced: bool,
) -> Response {
    let focused = ui.ctx().memory(|m| m.has_focus(id));
    let f = ui.ctx().animate_bool_with_time(id.with("focus"), focused, if reduced { 0.0 } else { 0.16 });
    let p = ui.painter();
    if f > 0.0 {
        glow(p, rect, 10.0, pal.accent.gamma_multiply(0.22 * f), 14.0);
    }
    p.rect_filled(rect, CornerRadius::same(10), mix(pal.background, pal.surface, 0.6));
    p.rect_stroke(rect, CornerRadius::same(10), Stroke::new(1.0 + 0.5 * f, mix(pal.border, pal.accent, f)), StrokeKind::Inside);
    let left = if let Some(g) = icon {
        glyph(p, g, pos2(rect.left() + 19.0, rect.center().y), 14.0, mix(pal.faint, pal.accent, f));
        38.0
    } else {
        14.0
    };
    let text_rect = Rect::from_min_max(pos2(rect.left() + left, rect.top()), pos2(rect.right() - 12.0, rect.bottom()));
    let edit = egui::TextEdit::singleline(text)
        .id(id)
        .frame(egui::Frame::NONE)
        .margin(Margin::ZERO)
        .font(regular(14.0))
        .text_color(pal.text)
        .hint_text(RichText::new(hint).color(pal.faint).font(regular(14.0)))
        .desired_width(text_rect.width())
        .align(Align2::LEFT_CENTER);
    ui.put(text_rect, edit)
}

/// A themed multi-line text box at `rect` (scrolls when the text is longer).
pub fn text_area(ui: &mut Ui, pal: &Palette, rect: Rect, id: Id, text: &mut String, hint: &str, reduced: bool) -> Response {
    let focused = ui.ctx().memory(|m| m.has_focus(id));
    let f = ui.ctx().animate_bool_with_time(id.with("focus"), focused, if reduced { 0.0 } else { 0.16 });
    let p = ui.painter();
    if f > 0.0 {
        glow(p, rect, 10.0, pal.accent.gamma_multiply(0.22 * f), 14.0);
    }
    p.rect_filled(rect, CornerRadius::same(10), mix(pal.background, pal.surface, 0.6));
    p.rect_stroke(rect, CornerRadius::same(10), Stroke::new(1.0 + 0.5 * f, mix(pal.border, pal.accent, f)), StrokeKind::Inside);
    let inner = rect.shrink2(vec2(14.0, 10.0));
    ui.scope_builder(egui::UiBuilder::new().max_rect(inner), |ui| {
        egui::ScrollArea::vertical()
            .id_salt(id.with("scroll"))
            .max_height(inner.height())
            .auto_shrink([false, false])
            .show(ui, |ui| {
                ui.add(
                    egui::TextEdit::multiline(text)
                        .id(id)
                        .frame(egui::Frame::NONE)
                        .margin(Margin::ZERO)
                        .font(regular(14.0))
                        .text_color(pal.text)
                        .hint_text(RichText::new(hint).color(pal.faint).font(regular(14.0)))
                        .desired_width(inner.width() - 12.0)
                        .desired_rows(((inner.height() / 19.0) as usize).max(1)),
                )
            })
            .inner
    })
    .inner
}

/// A colour picked from a game's name: the same game always gets the same one.
pub fn name_hue(seed: &str) -> f32 {
    let hash = seed.bytes().fold(2166136261u32, |h, b| (h ^ b as u32).wrapping_mul(16777619));
    (hash % 360) as f32
}

/// A soft diagonal gradient (64 x 96, stretched smoothly) for covers without art.
pub fn gradient_tile(seed: &str, dark: bool) -> ColorImage {
    let (w, h) = (64usize, 96usize);
    let hue = name_hue(seed);
    let (v1, v2) = if dark { (0.62, 0.30) } else { (0.88, 0.60) };
    let c1 = hsv(hue, 0.55, v1);
    let c2 = hsv((hue + 40.0) % 360.0, 0.70, v2);
    let mut px = vec![0u8; w * h * 4];
    for y in 0..h {
        for x in 0..w {
            let t = ((x as f32 / w as f32) * 0.35 + (y as f32 / h as f32) * 0.65).clamp(0.0, 1.0);
            let i = (y * w + x) * 4;
            for ch in 0..3 {
                px[i + ch] = (c1[ch] + (c2[ch] - c1[ch]) * t) as u8;
            }
            px[i + 3] = 255;
        }
    }
    ColorImage::from_rgba_unmultiplied([w, h], &px)
}

fn hsv(h: f32, s: f32, v: f32) -> [f32; 3] {
    let c = v * s;
    let x = c * (1.0 - ((h / 60.0) % 2.0 - 1.0).abs());
    let m = v - c;
    let (r, g, b) = match (h / 60.0) as u32 {
        0 => (c, x, 0.0),
        1 => (x, c, 0.0),
        2 => (0.0, c, x),
        3 => (0.0, x, c),
        4 => (x, 0.0, c),
        _ => (c, 0.0, x),
    };
    [(r + m) * 255.0, (g + m) * 255.0, (b + m) * 255.0]
}

/// A status pill: tinted background, coloured dot and text. `right_centre` is its right-centre.
pub fn badge(p: &Painter, ui: &Ui, right_centre: Pos2, text: &str, color: Color32) -> Rect {
    let font = semibold(11.0);
    let gw = ui.fonts_mut(|f| f.layout_no_wrap(text.to_string(), font.clone(), color).size().x);
    let size = vec2(gw + 26.0, 22.0);
    let rect = Rect::from_min_size(pos2(right_centre.x - size.x, right_centre.y - size.y / 2.0), size);
    p.rect_filled(rect, CornerRadius::same(11), Color32::from_black_alpha(170));
    p.circle_filled(pos2(rect.left() + 11.0, rect.center().y), 3.2, color);
    p.text(pos2(rect.left() + 19.0, rect.center().y), Align2::LEFT_CENTER, text, font, Color32::WHITE);
    rect
}
