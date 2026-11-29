//! Automated UI checks for test copies only (MOTIONPLAY_TEST_OFFSCREEN=1).
//!
//! The test copy watches `<data folder>\test-commands.txt`. Each line is one
//! command, run in order, one per frame:
//!
//! * `shot <file.png>`  – saves what egui drew (works even off-screen)
//! * `page library` / `page settings`
//! * `add` / `edit <n>` / `remove <n>` – open the dialogs (n = card position)
//! * `uninstalled <n>` – shows that card as not installed (memory only)
//! * `select <n>`, `search <text>`, `sort name|played|added`, `theme <id>`
//! * `tab <0|1|2>` – switches the open editor's tab (`tab 2.1` = Artwork, Banner)
//! * `page stats`, `game <n>`, `list on|off`, `fav <n>`, `collect <n> <name>`,
//!   `session <n> <minutes> <days ago>` (adds a past session to the test library)
//! * `close` – closes any dialog
//! * `wait [seconds]` – lets animations finish (default 0.6 s)
//!
//! A normal copy never looks at any of this.

use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

use eframe::egui;

use crate::app::{PlayApp, Route};
use crate::settings::Sort;

#[derive(Default)]
pub struct TestHook {
    queue: Vec<String>,
    /// A screenshot is on its way.
    shooting: Arc<AtomicBool>,
    last_check: f64,
    /// `wait`: no commands before this time.
    resume_at: f64,
}

fn commands_file() -> PathBuf {
    crate::paths::data_dir().join("test-commands.txt")
}

impl PlayApp {
    pub fn run_test_hook(&mut self, ctx: &egui::Context, now: f64) {
        if !crate::test_offscreen() {
            return;
        }
        ctx.request_repaint_after(std::time::Duration::from_millis(250));
        if self.test.shooting.load(Ordering::SeqCst) || now < self.test.resume_at {
            return; // wait for the screenshot (or a `wait`) before the next command
        }
        if now - self.test.last_check > 0.25 {
            self.test.last_check = now;
            if let Ok(text) = std::fs::read_to_string(commands_file()) {
                let _ = std::fs::remove_file(commands_file());
                self.test.queue.extend(text.lines().map(|l| l.trim().to_string()).filter(|l| !l.is_empty()));
            }
        }
        if self.test.queue.is_empty() {
            return;
        }
        let cmd = self.test.queue.remove(0);
        let (verb, arg) = cmd.split_once(' ').map_or((cmd.as_str(), ""), |(v, a)| (v, a.trim()));
        let nth = |app: &PlayApp| arg.parse::<usize>().ok().and_then(|n| app.visible_games().get(n).map(|g| g.id));
        match verb {
            "shot" => {
                let path = PathBuf::from(arg);
                let busy = self.test.shooting.clone();
                busy.store(true, Ordering::SeqCst);
                ctx.request_screenshot(move |image| {
                    let [w, h] = image.size;
                    let bytes: Vec<u8> = image.pixels.iter().flat_map(|c| c.to_array()).collect();
                    if let Some(buf) = image::RgbaImage::from_raw(w as u32, h as u32, bytes) {
                        let _ = buf.save(&path);
                    }
                    busy.store(false, Ordering::SeqCst);
                });
            }
            "wait" => self.test.resume_at = now + arg.parse::<f64>().unwrap_or(0.6),
            "page" => self.go(
                match arg {
                    "settings" => Route::Settings,
                    "stats" => Route::Stats,
                    _ => Route::Library,
                },
                now,
            ),
            "game" => {
                if let Some(id) = nth(self) {
                    self.open_game(id, now);
                }
            }
            "list" => self.settings.list_view = arg != "off",
            "big" => {
                if arg == "off" {
                    self.close_big_picture(ctx, now);
                } else {
                    self.open_big_picture(ctx, now);
                }
            }
            // `pad <left|right|up|down|a|b|y>`: a controller press in Big Picture.
            "pad" => {
                use crate::gamepad::Pad;
                let p = match arg {
                    "left" => Pad::Left,
                    "right" => Pad::Right,
                    "up" => Pad::Up,
                    "down" => Pad::Down,
                    "b" => Pad::Back,
                    "y" => Pad::Favourite,
                    _ => Pad::Confirm,
                };
                if p != Pad::Confirm {
                    self.big_picture_input(ctx, &[p], now);
                }
            }
            "fav" => {
                if let Some(id) = nth(self) {
                    self.toggle_favourite(id);
                }
            }
            // `collect <n> <name>`: puts card n in a collection (made if needed).
            "collect" => {
                if let Some((n, name)) = arg.split_once(' ') {
                    let game = n.parse::<usize>().ok().and_then(|n| self.visible_games().get(n).map(|g| g.id));
                    let existing = self.collections.iter().find(|c| c.name == name).map(|c| c.id);
                    match (existing, game) {
                        (Some(c), Some(g)) => self.set_in_collection(c, g, true),
                        (None, g) => self.create_collection(name, g, now),
                        _ => {}
                    }
                }
            }
            // `session <n> <minutes> <days ago>`: a past play session, for the stats.
            "session" => {
                let parts: Vec<i64> = arg.split_whitespace().filter_map(|x| x.parse().ok()).collect();
                if let [n, mins, days] = parts.as_slice() {
                    if let Some(g) = self.visible_games().get(*n as usize).map(|g| g.id) {
                        let start = crate::paths::now_secs() - days * 86_400 - mins * 60;
                        self.db.add_session(g, start, start + mins * 60);
                        self.reload_for_tests();
                    }
                }
            }
            "add" => self.open_editor_new(None, now),
            "edit" => {
                if let Some(id) = nth(self) {
                    self.open_editor_for(id, now);
                }
            }
            "remove" => {
                if let Some(id) = nth(self) {
                    self.ask_remove(id, now);
                }
            }
            "select" => self.selected = nth(self),
            "tab" => {
                if let Some(ed) = &mut self.editor {
                    ed.test_tab(arg.parse().unwrap_or(0.0));
                }
            }
            // Shows a game as owned-but-not-installed (in memory only, nothing is saved).
            "uninstalled" => {
                if let Some(id) = nth(self) {
                    if let Some(g) = self.games.iter_mut().find(|g| g.id == id) {
                        g.installed = false;
                    }
                }
            }
            "search" => self.search = arg.to_string(),
            "sort" => {
                self.settings.sort = match arg {
                    "played" => Sort::RecentlyPlayed,
                    "added" => Sort::RecentlyAdded,
                    _ => Sort::Name,
                }
            }
            "theme" => self.set_theme(arg.to_string(), ctx, false),
            "close" => {
                self.editor = None;
                self.overlay.confirm = None;
            }
            _ => {}
        }
    }
}
