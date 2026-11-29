//! Discord Rich Presence (optional, off by default): while a game started
//! from MotionPlay runs, your Discord status shows its name, the store, and
//! how long you've been playing.
//!
//! Discord shows presence under an "application", which you create once at
//! https://discord.com/developers/applications (name it "MotionPlay"; that's
//! what friends see as "Playing MotionPlay"). Paste its Application ID in
//! Settings. Everything runs on a background thread and talks to the Discord
//! app on this PC only; if Discord isn't running, nothing happens.

use std::sync::mpsc::{channel, Sender};

use discord_rich_presence::{activity, DiscordIpc, DiscordIpcClient};

enum Msg {
    Playing { game: String, store: String, since: i64 },
    Clear,
}

pub struct Discord {
    tx: Sender<Msg>,
}

impl Discord {
    /// Starts the background thread for this application id.
    pub fn start(app_id: String) -> Self {
        let (tx, rx) = channel::<Msg>();
        std::thread::spawn(move || {
            let mut client: Option<DiscordIpcClient> = None;
            while let Ok(msg) = rx.recv() {
                match msg {
                    Msg::Playing { game, store, since } => {
                        // Connect lazily (Discord may have been started since last time).
                        if client.is_none() {
                            let mut c = DiscordIpcClient::new(&app_id);
                            if c.connect().is_ok() {
                                client = Some(c);
                            }
                        }
                        if let Some(c) = &mut client {
                            let state = format!("via {store}");
                            let act = activity::Activity::new()
                                .details(&game)
                                .state(&state)
                                .timestamps(activity::Timestamps::new().start(since));
                            if c.set_activity(act).is_err() {
                                // Discord went away: try again next time.
                                let _ = c.close();
                                client = None;
                            }
                        }
                    }
                    Msg::Clear => {
                        if let Some(c) = &mut client {
                            if c.clear_activity().is_err() {
                                let _ = c.close();
                                client = None;
                            }
                        }
                    }
                }
            }
            if let Some(mut c) = client {
                let _ = c.close();
            }
        });
        Self { tx }
    }

    pub fn playing(&self, game: &str, store: &str, since: i64) {
        let _ = self.tx.send(Msg::Playing { game: game.to_string(), store: store.to_string(), since });
    }

    pub fn clear(&self) {
        let _ = self.tx.send(Msg::Clear);
    }
}
