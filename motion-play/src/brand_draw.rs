//! Draws the MotionPlay logo: a rounded green-to-sky-blue square holding a
//! soft white play triangle, with the suite's little "motion" circle beside it.
//! Plain Rust with no dependencies, so it's shared by the app (window icon,
//! sidebar) and by `build.rs` (the .exe's icon file).

/// RGBA pixels (straight alpha), `size` x `size`.
pub fn icon_rgba(size: u32) -> Vec<u8> {
    let s = size as f32;
    let mut out = vec![0u8; (size * size * 4) as usize];

    let top_left = [34.0, 197.0, 94.0];
    let bottom_right = [14.0, 140.0, 233.0];

    // The play triangle, a little left of centre so it looks balanced.
    let a = (s * 0.37, s * 0.29);
    let b = (s * 0.37, s * 0.71);
    let c = (s * 0.69, s * 0.50);
    let round = s * 0.055;
    // The motion circle.
    let dot = (s * 0.755, s * 0.755);
    let dot_r = s * 0.068;

    for y in 0..size {
        for x in 0..size {
            let px = x as f32 + 0.5;
            let py = y as f32 + 0.5;

            let outside = rounded_box((px, py), (s * 0.5, s * 0.5), (s * 0.5, s * 0.5), s * 0.24);
            let bg_alpha = (0.5 - outside).clamp(0.0, 1.0);
            if bg_alpha <= 0.0 {
                continue;
            }

            let t = ((px + py) / (2.0 * s)).clamp(0.0, 1.0);
            let mut col = [0.0f32; 3];
            for i in 0..3 {
                col[i] = top_left[i] + (bottom_right[i] - top_left[i]) * t;
            }

            let tri = triangle((px, py), a, b, c) - round;
            let circle = ((px - dot.0).powi(2) + (py - dot.1).powi(2)).sqrt() - dot_r;
            let fg = (0.5 - tri.min(circle)).clamp(0.0, 1.0);
            for v in col.iter_mut() {
                *v += (255.0 - *v) * fg;
            }

            let i = ((y * size + x) * 4) as usize;
            out[i] = col[0] as u8;
            out[i + 1] = col[1] as u8;
            out[i + 2] = col[2] as u8;
            out[i + 3] = (bg_alpha * 255.0) as u8;
        }
    }
    out
}

/// Signed distance (pixels) from `p` to a rounded box centred on `c`.
pub fn rounded_box(p: (f32, f32), c: (f32, f32), half: (f32, f32), r: f32) -> f32 {
    let qx = (p.0 - c.0).abs() - (half.0 - r);
    let qy = (p.1 - c.1).abs() - (half.1 - r);
    (qx.max(0.0).powi(2) + qy.max(0.0).powi(2)).sqrt() + qx.max(qy).min(0.0) - r
}

/// Signed distance (pixels) from `p` to the triangle a-b-c (negative inside).
fn triangle(p: (f32, f32), a: (f32, f32), b: (f32, f32), c: (f32, f32)) -> f32 {
    let sub = |u: (f32, f32), v: (f32, f32)| (u.0 - v.0, u.1 - v.1);
    let dot = |u: (f32, f32), v: (f32, f32)| u.0 * v.0 + u.1 * v.1;
    let cross = |u: (f32, f32), v: (f32, f32)| u.0 * v.1 - u.1 * v.0;
    let (e0, e1, e2) = (sub(b, a), sub(c, b), sub(a, c));
    let (v0, v1, v2) = (sub(p, a), sub(p, b), sub(p, c));
    let near = |v: (f32, f32), e: (f32, f32)| {
        let t = (dot(v, e) / dot(e, e)).clamp(0.0, 1.0);
        let q = (v.0 - e.0 * t, v.1 - e.1 * t);
        dot(q, q)
    };
    let dist = near(v0, e0).min(near(v1, e1)).min(near(v2, e2)).sqrt();
    let s = cross(e0, e2).signum();
    let inside = s * cross(v0, e0) >= 0.0 && s * cross(v1, e1) >= 0.0 && s * cross(v2, e2) >= 0.0;
    if inside {
        -dist
    } else {
        dist
    }
}
