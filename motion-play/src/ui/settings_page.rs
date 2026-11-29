//! The Settings page: look and feel, library view, and where things are kept.
//! Stage 1 has the basics; stores, API keys, scan folders and start-with-Windows
//! arrive with the stages that need them.

use eframe::egui::{self, pos2, vec2, Align2, CornerRadius, Id, Rect, Sense, Stroke, StrokeKind, Ui};
use motion_ui::style::{color, mix, semibold};
use motion_ui::widgets::{self, card, divider, group_label, row, segmented, toggle};

use crate::app::PlayApp;
use crate::providers::Availability;
use crate::settings::{Animations, CoverSize};

impl PlayApp {
    pub fn settings_page(&mut self, ui: &mut Ui, _now: f64) {
        let pal = self.pal.clone();
        let reduced = self.reduced;
        let width = ui.available_width().min(860.0);
        ui.set_max_width(width);
        ui.label(egui::RichText::new("Settings").font(semibold(28.0)).color(pal.text));

        // ---- appearance
        group_label(ui, &pal, "Appearance");
        self.theme_tiles(ui);
        ui.add_space(12.0);
        card(ui, &pal, |ui| {
            row(ui, &pal, "Animations", "Auto follows Windows' animation effects setting.", |ui| {
                let options = ["Auto", "Full", "Reduced"];
                let mut i = match self.settings.animations {
                    Animations::Auto => 0,
                    Animations::Full => 1,
                    Animations::Reduced => 2,
                };
                if segmented(ui, &pal, "animations", &options, &mut i, reduced) {
                    self.settings.animations = [Animations::Auto, Animations::Full, Animations::Reduced][i];
                    self.settings_changed(true);
                }
            });
            divider(ui, &pal);
            row(
                ui,
                &pal,
                "Glass backdrop",
                "Windows 11's Mica behind dark themes, when Windows' transparency effects are on.",
                |ui| {
                    if toggle(ui, &pal, &mut self.settings.glass, reduced).changed() {
                        self.settings_changed(false);
                        self.apply_backdrop();
                    }
                },
            );
            divider(ui, &pal);
            row(
                ui,
                &pal,
                "Use the Motion suite's theme",
                "Follow the theme picked in MotionHub, and share changes made here with the other Motion apps.",
                |ui| {
                    if toggle(ui, &pal, &mut self.settings.follow_suite, reduced).changed() {
                        self.settings_changed(false);
                        if self.settings.follow_suite {
                            // Adopt the suite's look straight away.
                            if let Some(theme) = motion_theme::suite::load().and_then(|s| s.theme) {
                                if self.themes.iter().any(|t| t.id == theme) {
                                    let ctx = ui.ctx().clone();
                                    self.set_theme(theme, &ctx, false);
                                }
                            }
                        }
                    }
                },
            );
        });

        // ---- library
        group_label(ui, &pal, "Library");
        card(ui, &pal, |ui| {
            row(ui, &pal, "Cover size", "How big games are in the grid.", |ui| {
                let options = ["Small", "Medium", "Large"];
                let mut i = match self.settings.cover_size {
                    CoverSize::Small => 0,
                    CoverSize::Medium => 1,
                    CoverSize::Large => 2,
                };
                if segmented(ui, &pal, "cover-size", &options, &mut i, reduced) {
                    self.settings.cover_size = [CoverSize::Small, CoverSize::Medium, CoverSize::Large][i];
                    self.settings_changed(false);
                }
            });
            divider(ui, &pal);
            let hidden = self.games.iter().filter(|g| g.hidden).count();
            let desc = match hidden {
                0 => "Right-click a game and choose Hide to tuck it away (handy for tools and soundtracks).".to_string(),
                1 => "1 game is hidden.".to_string(),
                n => format!("{n} games are hidden."),
            };
            if hidden == 0 {
                // (A row with no control would get the wrong height: use the text-only row.)
                widgets::info_row(ui, &pal, "Hidden games", &desc);
            } else {
                row(ui, &pal, "Hidden games", &desc, |ui| {
                    if widgets::button(ui, &pal, "Show all", widgets::ButtonKind::Secondary).clicked() {
                        let now = ui.input(|i| i.time);
                        self.unhide_all(now);
                    }
                });
            }
            divider(ui, &pal);
            row(
                ui,
                &pal,
                "Minimise when a game starts",
                "MotionPlay steps aside and frees its memory, so it uses next to nothing while you play.",
                |ui| {
                    if toggle(ui, &pal, &mut self.settings.minimise_on_launch, reduced).changed() {
                        self.settings_changed(false);
                    }
                },
            );
        });

        // ---- background, controller, Discord
        group_label(ui, &pal, "Background & controller");
        self.background_card(ui);

        // ---- stores
        group_label(ui, &pal, "Stores");
        self.stores_card(ui);

        // ---- artwork & details
        group_label(ui, &pal, "Artwork & details");
        self.metadata_card(ui);

        // ---- about
        group_label(ui, &pal, "About");
        card(ui, &pal, |ui| {
            row(
                ui,
                &pal,
                "Library folder",
                &format!("Your library, covers and settings: {}", crate::paths::data_dir().display()),
                |ui| {
                    if widgets::button(ui, &pal, "Open", widgets::ButtonKind::Secondary).clicked() {
                        let dir = crate::paths::data_dir();
                        let _ = std::fs::create_dir_all(&dir);
                        let _ = std::process::Command::new("explorer.exe").arg(&dir).spawn();
                    }
                },
            );
            divider(ui, &pal);
            widgets::info_row(ui, &pal, &format!("MotionPlay {}", crate::VERSION), "Part of the Motion suite.");
        });
    }

    /// What each store found, Rescan, and the optional Steam Web API details.
    fn stores_card(&mut self, ui: &mut Ui) {
        let pal = self.pal.clone();
        let reduced = self.reduced;
        let now = ui.input(|i| i.time);
        let statuses = self.store_status.clone();
        card(ui, &pal, |ui| {
            let scanning = self.is_scanning();
            let summary = if scanning {
                "Checking your stores…".to_string()
            } else if statuses.is_empty() {
                "MotionPlay looks for games when it starts and when you come back to it.".to_string()
            } else {
                "MotionPlay looks for games when it starts and when you come back to it. Games you add yourself are never touched.".to_string()
            };
            row(ui, &pal, "Find games", &summary, |ui| {
                let label = if scanning { "Checking…" } else { "Rescan now" };
                if widgets::button(ui, &pal, label, widgets::ButtonKind::Secondary).clicked() && !scanning {
                    self.start_scan(now);
                }
            });
            for s in statuses.iter().filter(|s| s.name != "Game folders") {
                divider(ui, &pal);
                let (text, ok) = match (&s.availability, &s.problem) {
                    (Availability::NotInstalled, _) => (format!("{} isn't installed on this PC.", s.name), true),
                    (Availability::Problem(p), _) => (p.clone(), false),
                    (Availability::Ready, problem) => {
                        let mut t = match s.installed {
                            0 => "No games installed".to_string(),
                            1 => "1 game installed".to_string(),
                            n => format!("{n} games installed"),
                        };
                        if s.owned > 0 {
                            t.push_str(&format!(" · {} owned", s.owned));
                        }
                        match problem {
                            Some(p) => (format!("{t}. {p}"), false),
                            None => (t, true),
                        }
                    }
                };
                row(ui, &pal, s.name, &text, |ui| {
                    let (rect, _) = ui.allocate_exact_size(vec2(10.0, 10.0), Sense::hover());
                    let c = if !ok {
                        pal.danger
                    } else if s.availability == Availability::Ready {
                        pal.success
                    } else {
                        pal.faint
                    };
                    ui.painter().circle_filled(rect.center(), 4.0, c);
                });
            }
        });

        // ---- game folders
        ui.add_space(12.0);
        let folders = self.settings.game_folders.clone();
        let folder_status = statuses.iter().find(|s| s.name == "Game folders").cloned();
        card(ui, &pal, |ui| {
            let desc = match (&folder_status, folders.is_empty()) {
                (_, true) => "Folders that hold games, one folder per game (e.g. D:\\Games). Great for games from outside the stores.".to_string(),
                (Some(s), false) if s.problem.is_some() => s.problem.clone().unwrap_or_default(),
                (Some(s), false) => format!("{} game{} found in these folders.", s.installed, if s.installed == 1 { "" } else { "s" }),
                (None, false) => "Looking through these folders…".to_string(),
            };
            row(ui, &pal, "Game folders", &desc, |ui| {
                let busy = self.folder_pick.is_some();
                if widgets::button(ui, &pal, if busy { "Choosing…" } else { "Add a folder…" }, widgets::ButtonKind::Secondary).clicked() && !busy {
                    self.folder_pick = Some(crate::filedialog::open(self.hwnd(), crate::filedialog::Pick::GameFolder));
                }
            });
            let mut remove = None;
            for (i, f) in folders.iter().enumerate() {
                divider(ui, &pal);
                row(ui, &pal, f, "", |ui| {
                    if widgets::button(ui, &pal, "Remove", widgets::ButtonKind::Secondary).clicked() {
                        remove = Some(i);
                    }
                });
            }
            if let Some(i) = remove {
                self.settings.game_folders.remove(i);
                self.settings_changed(false);
                self.scan_soon(now);
            }
        });

        // ---- GOG Galaxy
        if crate::providers::gog::galaxy_exe().is_some() {
            ui.add_space(12.0);
            card(ui, &pal, |ui| {
                row(
                    ui,
                    &pal,
                    "Start GOG games through GOG Galaxy",
                    "Keeps Galaxy's cloud saves and achievements working. Off starts them straight from their own files.",
                    |ui| {
                        if toggle(ui, &pal, &mut self.settings.gog_use_galaxy, reduced).changed() {
                            crate::providers::gog::USE_GALAXY.store(self.settings.gog_use_galaxy, std::sync::atomic::Ordering::Relaxed);
                            self.settings_changed(false);
                        }
                    },
                );
            });
        }

        ui.add_space(12.0);
        card(ui, &pal, |ui| {
            row(
                ui,
                &pal,
                "Steam Web API key (optional)",
                "Shows the Steam games you own but haven't installed. Get your own key from Steam; it's stored encrypted for your Windows account.",
                |ui| {
                    let (rect, _) = ui.allocate_exact_size(vec2(250.0, 36.0), Sense::hover());
                    let id = Id::unique("steam-key");
                    let mut key = self.settings.steam_api_key.clone();
                    let r = ui
                        .scope_builder(egui::UiBuilder::new().max_rect(rect), |ui| {
                            super::text_field(ui, &pal, rect, id, &mut key, "Paste your key", None, reduced)
                        })
                        .inner;
                    if r.changed() {
                        self.settings.steam_api_key = key.trim().to_string();
                        self.settings_changed(false);
                    }
                    if r.lost_focus() {
                        self.start_scan(now);
                    }
                    if widgets::button(ui, &pal, "Get a key", widgets::ButtonKind::Secondary).clicked() {
                        let _ = crate::providers::open_link("https://steamcommunity.com/dev/apikey");
                    }
                },
            );
            divider(ui, &pal);
            let detected = crate::providers::steam::steam_dir().and_then(|d| crate::providers::steam::signed_in_account(&d));
            let desc = match &detected {
                Some(_) => "Leave empty to use the account signed in to Steam on this PC.".to_string(),
                None => "Your SteamID64 (17 digits). Needed because no Steam sign-in was found on this PC.".to_string(),
            };
            row(ui, &pal, "Steam account", &desc, |ui| {
                let (rect, _) = ui.allocate_exact_size(vec2(250.0, 36.0), Sense::hover());
                let id = Id::unique("steam-id");
                let mut sid = self.settings.steam_id.clone();
                let hint = if detected.is_some() { "Signed-in account" } else { "7656119…" };
                let r = ui
                    .scope_builder(egui::UiBuilder::new().max_rect(rect), |ui| super::text_field(ui, &pal, rect, id, &mut sid, hint, None, reduced))
                    .inner;
                if r.changed() {
                    self.settings.steam_id = sid.trim().to_string();
                    self.settings_changed(false);
                }
                if r.lost_focus() {
                    self.start_scan(now);
                }
            });
        });
    }

    /// Start with Windows, the tray, Big Picture and Discord.
    fn background_card(&mut self, ui: &mut Ui) {
        let pal = self.pal.clone();
        let reduced = self.reduced;
        let now = ui.input(|i| i.time);
        card(ui, &pal, |ui| {
            let mut on = crate::startup::is_enabled();
            let desc = if on && crate::startup::points_elsewhere() {
                "Windows starts a different copy of MotionPlay. Turn this off and on again to use this one."
            } else {
                "Starts quietly in the tray when you sign in, ready for quick launches from the tray menu."
            };
            row(ui, &pal, "Start with Windows", desc, |ui| {
                if toggle(ui, &pal, &mut on, reduced).changed() {
                    if let Err(e) = crate::startup::set_enabled(on) {
                        self.toast(e, now);
                    }
                }
            });
            divider(ui, &pal);
            row(
                ui,
                &pal,
                "Keep running in the tray when closed",
                "Closing the window tucks MotionPlay into the tray (recent games are a right-click away). Quit from the tray menu.",
                |ui| {
                    if toggle(ui, &pal, &mut self.settings.close_to_tray, reduced).changed() {
                        self.settings_changed(false);
                    }
                },
            );
            divider(ui, &pal);
            row(ui, &pal, "Open in Big Picture", "Start MotionPlay full screen, ready for a controller (great for a TV).", |ui| {
                if toggle(ui, &pal, &mut self.settings.start_big_picture, reduced).changed() {
                    self.settings_changed(false);
                }
            });
            divider(ui, &pal);
            row(
                ui,
                &pal,
                "Controller shortcut",
                "Press View + Menu together on a controller to open Big Picture (only while MotionPlay is in front, never during a game). F11 works too.",
                |ui| {
                    if toggle(ui, &pal, &mut self.settings.controller_shortcut, reduced).changed() {
                        self.settings_changed(false);
                    }
                },
            );
        });

        ui.add_space(12.0);
        card(ui, &pal, |ui| {
            row(
                ui,
                &pal,
                "Show what you're playing on Discord",
                "Friends see the game, its store and how long you've played. Needs a Discord application of your own (free): create one named MotionPlay and paste its Application ID below.",
                |ui| {
                    if toggle(ui, &pal, &mut self.settings.discord_presence, reduced).changed() {
                        self.settings_changed(false);
                        self.restart_discord();
                    }
                },
            );
            if self.settings.discord_presence {
                divider(ui, &pal);
                row(ui, &pal, "Discord Application ID", "From discord.com/developers/applications › your app › General Information.", |ui| {
                    let (rect, _) = ui.allocate_exact_size(vec2(220.0, 36.0), Sense::hover());
                    let mut id = self.settings.discord_app_id.clone();
                    let r = ui
                        .scope_builder(egui::UiBuilder::new().max_rect(rect), |ui| super::text_field(ui, &pal, rect, Id::unique("discord-id"), &mut id, "e.g. 1234567890", None, reduced))
                        .inner;
                    if r.changed() {
                        self.settings.discord_app_id = id.chars().filter(|c| c.is_ascii_digit()).collect();
                        self.settings_changed(false);
                    }
                    if r.lost_focus() {
                        self.restart_discord();
                    }
                    if widgets::button(ui, &pal, "Open portal", widgets::ButtonKind::Secondary).clicked() {
                        let _ = crate::providers::open_link("https://discord.com/developers/applications");
                    }
                });
            }
        });
    }

    /// Where artwork and details come from, your keys, and Refresh.
    fn metadata_card(&mut self, ui: &mut Ui) {
        let pal = self.pal.clone();
        let reduced = self.reduced;
        let now = ui.input(|i| i.time);
        card(ui, &pal, |ui| {
            row(
                ui,
                &pal,
                "Find artwork and details automatically",
                "Covers, banners, logos, descriptions, genres and release dates, saved on this PC so they show offline. Steam's store is used without any key.",
                |ui| {
                    if toggle(ui, &pal, &mut self.settings.auto_fetch, reduced).changed() {
                        self.settings_changed(false);
                        self.queue_missing();
                    }
                },
            );
            divider(ui, &pal);
            let pending = self.fetcher.pending();
            let desc = if pending > 0 {
                format!("Working on it: {pending} game{} to go.", if pending == 1 { "" } else { "s" })
            } else {
                "Looks everything up again. Artwork and details you changed yourself are kept.".to_string()
            };
            row(ui, &pal, "Refresh artwork and details", &desc, |ui| {
                if widgets::button(ui, &pal, "Refresh", widgets::ButtonKind::Secondary).clicked() {
                    self.refresh_all(now);
                }
            });
        });

        ui.add_space(12.0);
        card(ui, &pal, |ui| {
            let mut changed = false;
            row(
                ui,
                &pal,
                "SteamGridDB key (optional)",
                "Community-made covers, banners, logos and icons for any game, and the artwork picker. Free; stored encrypted.",
                |ui| {
                    let (rect, _) = ui.allocate_exact_size(vec2(250.0, 36.0), Sense::hover());
                    let mut key = self.settings.steamgriddb_key.clone();
                    let r = ui
                        .scope_builder(egui::UiBuilder::new().max_rect(rect), |ui| {
                            super::text_field(ui, &pal, rect, Id::unique("sgdb-key"), &mut key, "Paste your key", None, reduced)
                        })
                        .inner;
                    if r.changed() {
                        self.settings.steamgriddb_key = key.trim().to_string();
                        self.settings_changed(false);
                    }
                    changed |= r.lost_focus();
                    if widgets::button(ui, &pal, "Get a key", widgets::ButtonKind::Secondary).clicked() {
                        let _ = crate::providers::open_link("https://www.steamgriddb.com/profile/preferences/api");
                    }
                },
            );
            divider(ui, &pal);
            row(
                ui,
                &pal,
                "IGDB app (optional)",
                "Details for games that aren't on Steam. Create a free app at dev.twitch.tv and paste its Client ID and secret.",
                |ui| {
                    let (rect, _) = ui.allocate_exact_size(vec2(170.0, 36.0), Sense::hover());
                    let mut secret = self.settings.igdb_client_secret.clone();
                    let r = ui
                        .scope_builder(egui::UiBuilder::new().max_rect(rect), |ui| {
                            super::text_field(ui, &pal, rect, Id::unique("igdb-secret"), &mut secret, "Client secret", None, reduced)
                        })
                        .inner;
                    if r.changed() {
                        self.settings.igdb_client_secret = secret.trim().to_string();
                        self.settings_changed(false);
                    }
                    changed |= r.lost_focus();
                    let (rect, _) = ui.allocate_exact_size(vec2(170.0, 36.0), Sense::hover());
                    let mut id = self.settings.igdb_client_id.clone();
                    let r = ui
                        .scope_builder(egui::UiBuilder::new().max_rect(rect), |ui| {
                            super::text_field(ui, &pal, rect, Id::unique("igdb-id"), &mut id, "Client ID", None, reduced)
                        })
                        .inner;
                    if r.changed() {
                        self.settings.igdb_client_id = id.trim().to_string();
                        self.settings_changed(false);
                    }
                    changed |= r.lost_focus();
                },
            );
            if changed {
                self.keys_changed();
            }
        });
    }

    /// Every theme as a small swatch; the chosen one has an accent ring.
    fn theme_tiles(&mut self, ui: &mut Ui) {
        let pal = self.pal.clone();
        let themes = self.themes.clone();
        let width = ui.available_width();
        let tile_w = 132.0;
        let gap = 12.0;
        let cols = (((width + gap) / (tile_w + gap)).floor() as usize).max(1);
        let tile_w = (width - gap * (cols as f32 - 1.0)) / cols as f32;
        let tile_h = 84.0;
        let rows = themes.len().div_ceil(cols);
        let (area, _) = ui.allocate_exact_size(vec2(width, rows as f32 * (tile_h + gap) - gap), Sense::hover());
        let mut picked = None;
        for (i, t) in themes.iter().enumerate() {
            let (r, c) = (i / cols, i % cols);
            let rect = Rect::from_min_size(area.min + vec2(c as f32 * (tile_w + gap), r as f32 * (tile_h + gap)), vec2(tile_w, tile_h));
            let id = Id::unique(("theme-tile", &t.id));
            let resp = ui.interact(rect, id, Sense::click()).on_hover_cursor(egui::CursorIcon::PointingHand);
            let h = ui.ctx().animate_bool_with_time(id, resp.hovered(), 0.14);
            let chosen = t.id == self.settings.theme;
            let sel = ui.ctx().animate_bool_with_time(id.with("sel"), chosen, if self.reduced { 0.0 } else { 0.2 });
            let rect = rect.translate(vec2(0.0, -2.0 * h));
            let p = ui.painter();
            let bg = color(t.colors.background);
            let corner = CornerRadius::same(12);
            p.rect_filled(rect, corner, bg);
            // A tiny preview: a surface bar and the accent.
            let inner = rect.shrink(12.0);
            p.rect_filled(Rect::from_min_size(inner.min, vec2(inner.width() * 0.55, 8.0)), CornerRadius::same(4), color(t.colors.surface));
            p.rect_filled(
                Rect::from_min_size(inner.min + vec2(0.0, 14.0), vec2(inner.width() * 0.35, 8.0)),
                CornerRadius::same(4),
                color(t.colors.accent),
            );
            p.text(pos2(inner.left(), inner.bottom()), Align2::LEFT_BOTTOM, &t.name, semibold(13.0), color(t.colors.text));
            let stroke = if sel > 0.0 {
                Stroke::new(1.0 + 1.5 * sel, mix(pal.border, pal.accent, sel))
            } else {
                Stroke::new(1.0, mix(pal.border, pal.muted, 0.3 * h))
            };
            p.rect_stroke(rect, corner, stroke, StrokeKind::Outside);
            if resp.clicked() && !chosen {
                picked = Some(t.id.clone());
            }
        }
        if let Some(id) = picked {
            let ctx = ui.ctx().clone();
            self.set_theme(id, &ctx, true);
        }
    }
}
