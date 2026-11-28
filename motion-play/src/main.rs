// No console window, ever.
#![windows_subsystem = "windows"]

mod app;
mod artwork;
mod brand;
mod brand_draw;
mod db;
mod filedialog;
mod game;
mod launch;
mod metadata;
mod net;
mod paths;
mod providers;
mod registry;
mod scan;
mod secrets;
mod settings;
mod shellicon;
mod testhook;
mod tracker;
mod ui;
mod window;

use eframe::egui;

pub const APP_NAME: &str = "MotionPlay";
pub const VERSION: &str = env!("CARGO_PKG_VERSION");

/// Test copies (MOTIONPLAY_TEST_OFFSCREEN=1) open off-screen, so clicks meant
/// for other windows can't land on them, and don't take the single-instance lock.
pub fn test_offscreen() -> bool {
    std::env::var_os("MOTIONPLAY_TEST_OFFSCREEN").is_some()
}

fn main() -> eframe::Result {
    // Only one MotionPlay runs: a second launch brings the first one forward.
    if !test_offscreen() && !motion_ui::win::claim_single_instance("MotionPlay.SingleInstance", APP_NAME) {
        return Ok(());
    }

    let mut viewport = egui::ViewportBuilder::default()
        .with_title(APP_NAME)
        .with_inner_size([1280.0, 820.0])
        .with_min_inner_size([900.0, 600.0])
        // Transparent so Windows 11's Mica backdrop can show through.
        .with_transparent(true)
        .with_icon(brand::icon_data(64))
        // Accept games dragged in from Explorer.
        .with_drag_and_drop(true);
    if test_offscreen() {
        viewport = viewport.with_position([-3000.0, 40.0]);
        // MOTIONPLAY_TEST_HEIGHT: a tall test window shows a whole page without scrolling.
        if let Some(h) = std::env::var("MOTIONPLAY_TEST_HEIGHT").ok().and_then(|h| h.parse::<f32>().ok()) {
            viewport = viewport.with_inner_size([1280.0, h]);
        }
    }
    let options = eframe::NativeOptions {
        viewport,
        centered: !test_offscreen(),
        ..Default::default()
    };
    eframe::run_native(APP_NAME, options, Box::new(|cc| Ok(Box::new(app::PlayApp::new(cc)))))
}
