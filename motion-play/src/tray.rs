//! The tray icon. Left-click opens MotionPlay; right-click shows the menu:
//! your recently played games (click one to play it), Big Picture, Settings
//! and Quit. The menu is rebuilt only when the recent games change.

use std::collections::HashMap;
use std::sync::mpsc::{channel, Receiver};
use std::sync::{Arc, Mutex};

use eframe::egui;
use tray_icon::menu::{Menu, MenuEvent, MenuId, MenuItem, PredefinedMenuItem};
use tray_icon::{Icon, MouseButton, MouseButtonState, TrayIcon, TrayIconBuilder, TrayIconEvent};

use crate::window;

/// Recent games shown in the menu.
pub const RECENT: usize = 6;

/// Things the menu asks the app to do (picked up on its next frame).
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum TrayCommand {
    Show,
    Play(i64),
    BigPicture,
    Settings,
    Quit,
}

pub struct Tray {
    icon: TrayIcon,
    /// Which menu entry does what (shared with the menu's event handler).
    actions: Arc<Mutex<HashMap<MenuId, TrayCommand>>>,
    commands: Receiver<TrayCommand>,
    /// The recent games the menu shows now: (id, name).
    shown: Vec<(i64, String)>,
}

impl Tray {
    pub fn create(ctx: &egui::Context) -> Option<Self> {
        let icon = Icon::from_rgba(crate::brand::icon_rgba(32), 32, 32).ok()?;
        let actions: Arc<Mutex<HashMap<MenuId, TrayCommand>>> = Arc::default();
        let menu = build_menu(&[], &actions)?;
        let tray_icon = TrayIconBuilder::new()
            .with_icon(icon)
            .with_tooltip("MotionPlay")
            .with_menu(Box::new(menu))
            .with_menu_on_left_click(false)
            .build()
            .ok()?;

        let (tx, rx) = channel();
        let handler_actions = actions.clone();
        let menu_ctx = ctx.clone();
        MenuEvent::set_event_handler(Some(Arc::new(move |event: MenuEvent| {
            let action = handler_actions.lock().ok().and_then(|a| a.get(&event.id).copied());
            match action {
                Some(TrayCommand::Quit) => std::process::exit(0),
                Some(TrayCommand::Show) => window::show(&menu_ctx),
                Some(cmd) => {
                    let _ = tx.send(cmd);
                    if matches!(cmd, TrayCommand::BigPicture | TrayCommand::Settings) {
                        window::show(&menu_ctx);
                    }
                    menu_ctx.request_repaint();
                }
                None => {}
            }
        })));

        let click_ctx = ctx.clone();
        TrayIconEvent::set_event_handler(Some(move |event: TrayIconEvent| {
            if let TrayIconEvent::Click { button: MouseButton::Left, button_state: MouseButtonState::Up, .. } = event {
                window::show(&click_ctx);
            }
        }));

        Some(Self { icon: tray_icon, actions, commands: rx, shown: Vec::new() })
    }

    pub fn next_command(&self) -> Option<TrayCommand> {
        self.commands.try_recv().ok()
    }

    /// Updates the recent games in the menu (rebuilt only when they change).
    pub fn set_recent(&mut self, recent: Vec<(i64, String)>) {
        if recent == self.shown {
            return;
        }
        if let Some(menu) = build_menu(&recent, &self.actions) {
            self.icon.set_menu(Some(Box::new(menu)));
            self.shown = recent;
        }
    }

    /// The tooltip, e.g. "MotionPlay: playing Hades".
    pub fn set_tooltip(&self, text: &str) {
        let _ = self.icon.set_tooltip(Some(text));
    }
}

/// The menu: Open, recent games, Big Picture, Settings, Quit.
fn build_menu(recent: &[(i64, String)], actions: &Arc<Mutex<HashMap<MenuId, TrayCommand>>>) -> Option<Menu> {
    let menu = Menu::new();
    let open = MenuItem::new("Open MotionPlay", true, None);
    menu.append(&open).ok()?;
    menu.append(&PredefinedMenuItem::separator()).ok()?;
    let mut map = HashMap::new();
    map.insert(open.id().clone(), TrayCommand::Show);
    if recent.is_empty() {
        menu.append(&MenuItem::new("No recent games yet", false, None)).ok()?;
    } else {
        menu.append(&MenuItem::new("Recently played", false, None)).ok()?;
        for (id, name) in recent {
            // Menus treat "&" as a shortcut marker: double it to show it.
            let item = MenuItem::new(format!("    {}", name.replace('&', "&&")), true, None);
            map.insert(item.id().clone(), TrayCommand::Play(*id));
            menu.append(&item).ok()?;
        }
    }
    menu.append(&PredefinedMenuItem::separator()).ok()?;
    let big = MenuItem::new("Big Picture mode", true, None);
    let settings = MenuItem::new("Settings", true, None);
    let quit = MenuItem::new("Quit MotionPlay", true, None);
    map.insert(big.id().clone(), TrayCommand::BigPicture);
    map.insert(settings.id().clone(), TrayCommand::Settings);
    map.insert(quit.id().clone(), TrayCommand::Quit);
    menu.append_items(&[&big, &settings, &PredefinedMenuItem::separator(), &quit]).ok()?;
    if let Ok(mut a) = actions.lock() {
        *a = map;
    }
    Some(menu)
}
