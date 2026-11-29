// No console window, ever.
#![windows_subsystem = "windows"]

mod app;
mod artwork;
mod bigpicture;
mod brand;
mod brand_draw;
mod commands;
mod db;
mod discord;
mod filedialog;
mod game;
mod gamepad;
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
mod startup;
mod testhook;
mod tracker;
mod tray;
mod ui;
mod window;

use eframe::egui;

pub const APP_NAME: &str = "MotionPlay";
pub const VERSION: &str = env!("CARGO_PKG_VERSION");

/// Test copies (MOTIONPLAY_TEST_OFFSCREEN=1) open off-screen, so clicks meant
/// for other windows can't land on them, and skip the tray, the command pipe
/// and the single-instance lock, so they can never touch your own copy.
pub fn test_offscreen() -> bool {
    std::env::var_os("MOTIONPLAY_TEST_OFFSCREEN").is_some()
}

fn main() -> eframe::Result {
    let argv: Vec<String> = std::env::args().skip(1).collect();
    let args = commands::parse_args(&argv);

    // Answers that never open a window.
    if args.version {
        commands::attach_console();
        println!("{APP_NAME} {VERSION}");
        return Ok(());
    }
    if let Some(query) = &args.list {
        commands::attach_console();
        let (db, _) = db::Db::open();
        println!("{}", commands::list_output(&db.load_games(), query, args.json));
        return Ok(());
    }

    // Only one MotionPlay runs: a second launch hands its commands to the first.
    if !test_offscreen() && !window::claim_single_instance() {
        let cmds = if args.commands.is_empty() { vec![commands::Command::Show] } else { args.commands.clone() };
        window::send_to_running(&cmds);
        return Ok(());
    }

    // Started at sign-in, or just to launch a game: straight to the tray.
    let background = args.background || (!args.commands.is_empty() && args.commands.iter().all(|c| c.is_quiet()));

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
    } else if background {
        // eframe always shows the window after its first frame; off-screen it
        // never flashes. It's hidden on the next frame and centred when opened.
        viewport = viewport.with_position([-32000.0, -32000.0]);
    }
    let options = eframe::NativeOptions {
        viewport,
        centered: !test_offscreen() && !background,
        ..Default::default()
    };
    let startup = app::Startup { background, commands: args.commands };
    eframe::run_native(APP_NAME, options, Box::new(move |cc| Ok(Box::new(app::PlayApp::new(cc, startup)))))
}
