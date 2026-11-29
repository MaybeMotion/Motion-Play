//! MotionPlay's command line, used by MotionLaunch, shortcuts and scripts.
//!
//! ```text
//! MotionPlay.exe --launch "Hades"       start a game (by name; the best match wins)
//! MotionPlay.exe --game "Hades"         open a game's page
//! MotionPlay.exe --list [text]          list games (installed ones first) as text
//! MotionPlay.exe --list [text] --json   ...as JSON (id, name, store, installed, cover, ...)
//! MotionPlay.exe --big-picture          open the controller-friendly full-screen view
//! MotionPlay.exe --background           start in the tray (how Windows starts it at sign-in)
//! MotionPlay.exe --version
//! ```
//!
//! If MotionPlay is already running, the command goes to that copy (over a
//! named pipe); otherwise MotionPlay starts in the tray and carries it out,
//! so play time is still tracked. `--list` never opens a window: it reads the
//! library and prints it.

use crate::game::Game;

#[derive(Clone, Debug, PartialEq)]
pub enum Command {
    Show,
    Launch(String),
    OpenGame(String),
    BigPicture,
}

impl Command {
    /// One line for the command pipe.
    pub fn to_line(&self) -> String {
        match self {
            Command::Show => "show".into(),
            Command::Launch(n) => format!("launch\t{n}"),
            Command::OpenGame(n) => format!("game\t{n}"),
            Command::BigPicture => "bigpicture".into(),
        }
    }

    pub fn from_line(line: &str) -> Option<Command> {
        let line = line.trim_end_matches(['\r', '\n']);
        let (word, arg) = line.split_once('\t').unwrap_or((line.trim(), ""));
        Some(match word {
            "show" => Command::Show,
            "launch" if !arg.is_empty() => Command::Launch(arg.to_string()),
            "game" if !arg.is_empty() => Command::OpenGame(arg.to_string()),
            "bigpicture" => Command::BigPicture,
            _ => return None,
        })
    }

    /// Commands that do their job without the window having to open.
    pub fn is_quiet(&self) -> bool {
        matches!(self, Command::Launch(_))
    }
}

/// What the command line asks for.
#[derive(Debug, Default, PartialEq)]
pub struct Args {
    pub commands: Vec<Command>,
    /// Start in the tray without showing the window.
    pub background: bool,
    /// `--list`: print the library (optionally only games matching this text).
    pub list: Option<String>,
    pub json: bool,
    pub version: bool,
}

pub fn parse_args(args: &[String]) -> Args {
    let mut out = Args::default();
    let mut i = 0;
    while i < args.len() {
        let next = args.get(i + 1).filter(|n| !n.starts_with("--")).cloned();
        match args[i].as_str() {
            "--background" => out.background = true,
            "--big-picture" | "--fullscreen" => out.commands.push(Command::BigPicture),
            "--json" => out.json = true,
            "--version" | "-v" => out.version = true,
            "--launch" | "--play" => {
                if let Some(n) = next {
                    out.commands.push(Command::Launch(n));
                    i += 1;
                }
            }
            "--game" => {
                if let Some(n) = next {
                    out.commands.push(Command::OpenGame(n));
                    i += 1;
                }
            }
            "--list" => {
                out.list = Some(next.clone().unwrap_or_default());
                if next.is_some() {
                    i += 1;
                }
            }
            _ => {}
        }
        i += 1;
    }
    out
}

fn squash(s: &str) -> String {
    s.chars().filter(|c| c.is_alphanumeric()).flat_map(|c| c.to_lowercase()).collect()
}

/// How well a game's name matches what was typed (None = not at all).
/// Exact beats "starts with" beats "every word appears"; installed games win ties.
pub fn match_score(game: &Game, query: &str) -> Option<i32> {
    let q = squash(query);
    if q.is_empty() {
        return Some(0);
    }
    let name = squash(&game.name);
    let words_match = query.split_whitespace().all(|w| name.contains(&squash(w)));
    let mut score = if name == q {
        1000
    } else if name.starts_with(&q) {
        600 - (name.len() as i32 - q.len() as i32).min(200)
    } else if name.contains(&q) {
        400 - (name.len() as i32 - q.len() as i32).min(200)
    } else if words_match {
        200
    } else {
        return None;
    };
    if game.installed {
        score += 50;
    }
    Some(score)
}

/// The best match for a name among the library's (visible) games.
pub fn find_game<'a>(games: &'a [Game], query: &str) -> Option<&'a Game> {
    games
        .iter()
        .filter(|g| !g.hidden)
        .filter_map(|g| match_score(g, query).map(|s| (s, g)))
        .max_by_key(|(s, g)| (*s, g.last_played.unwrap_or(0)))
        .map(|(_, g)| g)
}

/// `--list`: the matching games, best first, as text or JSON.
pub fn list_output(games: &[Game], query: &str, json: bool) -> String {
    let mut found: Vec<(i32, &Game)> = games.iter().filter(|g| !g.hidden).filter_map(|g| match_score(g, query).map(|s| (s, g))).collect();
    found.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| b.1.last_played.unwrap_or(0).cmp(&a.1.last_played.unwrap_or(0))).then_with(|| a.1.sort_name.cmp(&b.1.sort_name)));
    if json {
        let items: Vec<serde_json::Value> = found
            .iter()
            .map(|(_, g)| {
                serde_json::json!({
                    "id": g.id,
                    "name": g.name,
                    "store": crate::ui::game_page::store_label(&g.provider),
                    "provider": g.provider,
                    "installed": g.installed,
                    "favourite": g.favourite,
                    "last_played": g.last_played,
                    "playtime_seconds": g.total_playtime(),
                    "cover": g.cover.as_ref().map(|c| crate::paths::resolve(c).to_string_lossy().into_owned()),
                    "icon": g.icon.as_ref().map(|c| crate::paths::resolve(c).to_string_lossy().into_owned()),
                    "launch": format!("--launch \"{}\"", g.name.replace('"', "")),
                })
            })
            .collect();
        serde_json::to_string_pretty(&items).unwrap_or_else(|_| "[]".into())
    } else {
        found
            .iter()
            .map(|(_, g)| {
                let store = crate::ui::game_page::store_label(&g.provider);
                format!("{}\t{}{}", g.name, store, if g.installed { "" } else { " (not installed)" })
            })
            .collect::<Vec<_>>()
            .join("\n")
    }
}

/// Lets `--list` / `--version` print to the terminal that started us
/// (MotionPlay is a windowed app, so it has no console of its own). When
/// another program reads our output through a pipe, that already works.
pub fn attach_console() {
    use windows::Win32::System::Console::{AttachConsole, GetStdHandle, ATTACH_PARENT_PROCESS, STD_OUTPUT_HANDLE};
    unsafe {
        // Output already goes somewhere (a pipe or a file): leave it there.
        let redirected = GetStdHandle(STD_OUTPUT_HANDLE).is_ok_and(|h| !h.is_invalid() && !h.0.is_null());
        if !redirected {
            let _ = AttachConsole(ATTACH_PARENT_PROCESS);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn game(name: &str, installed: bool) -> Game {
        let db = crate::db::Db::in_memory();
        let mut g = db
            .upsert_game(&crate::game::NewGame {
                provider: "manual".into(),
                provider_game_id: name.into(),
                name: name.into(),
                installed,
                install_dir: None,
                launch: serde_json::json!({}),
            })
            .unwrap();
        g.installed = installed;
        g
    }

    #[test]
    fn lines_and_args() {
        for c in [Command::Show, Command::Launch("Risk of Rain 2".into()), Command::OpenGame("Hades".into()), Command::BigPicture] {
            assert_eq!(Command::from_line(&c.to_line()), Some(c));
        }
        assert_eq!(Command::from_line("launch\t"), None);
        let a: Vec<String> = ["--launch", "Hades", "--background", "--list", "--json"].iter().map(|s| s.to_string()).collect();
        let p = parse_args(&a);
        assert_eq!(p.commands, vec![Command::Launch("Hades".into())]);
        assert!(p.background && p.json);
        assert_eq!(p.list.as_deref(), Some(""));
        assert_eq!(parse_args(&["--list".into(), "rain".into()]).list.as_deref(), Some("rain"));
    }

    #[test]
    fn finding_games_by_name() {
        let games = vec![game("Hades", true), game("Hades II", true), game("Risk of Rain 2", true), game("Risk of Rain Returns", false)];
        assert_eq!(find_game(&games, "hades").unwrap().name, "Hades");
        assert_eq!(find_game(&games, "hades ii").unwrap().name, "Hades II");
        assert_eq!(find_game(&games, "risk of rain").unwrap().name, "Risk of Rain 2", "installed wins a tie");
        assert_eq!(find_game(&games, "returns").unwrap().name, "Risk of Rain Returns");
        assert!(find_game(&games, "celeste").is_none());
        let text = list_output(&games, "risk", false);
        assert!(text.starts_with("Risk of Rain 2"));
        let json: serde_json::Value = serde_json::from_str(&list_output(&games, "", true)).unwrap();
        assert_eq!(json.as_array().unwrap().len(), 4);
    }
}
