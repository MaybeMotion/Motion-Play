# MotionPlay

Every game you own, from every store, in one library. Part of the Motion suite
(Rust, egui 0.37, shared look from `..\MotionShared`).

## Build and run

MotionShared must sit next to this folder (`Desktop\MotionShared`).

```powershell
cargo run --release
```

The app is `target\release\MotionPlay.exe`: one file, no installer needed.

## Release for MotionHub

```powershell
.\tools\package.ps1
```

Builds `dist\`: the exe, README, third-party notices, the zip, SHA256SUMS,
`motion-play.png` (catalogue icon) and `catalogue-entry.json` (size and hash
filled in) to paste into the Motion catalogue.

## Command line (MotionLaunch uses this)

| Command | What it does |
|---|---|
| `--launch "Hades"` | starts the best-matching game (play time is tracked) |
| `--game "Hades"` | opens its page |
| `--list [text] [--json]` | prints the library (best matches first) |
| `--big-picture` | opens Big Picture |
| `--background` | starts in the tray (used at sign-in) |
| `--version` | prints the version |

A running MotionPlay receives commands over the named pipe
`\\.\pipe\MotionPlay-<user>`; otherwise MotionPlay starts in the tray to carry
them out. PowerShell doesn't capture output from windowed programs: read
`--list` through a pipe from another program (as MotionLaunch does) or a file
(`cmd /c "MotionPlay.exe --list --json > games.json"`).

## Where things are kept

`%APPDATA%\Motion\MotionPlay\`: `settings.toml`, `library.db` (SQLite) and
`cache\` (artwork). The theme follows `%APPDATA%\Motion\suite.toml` when
"Use the Motion suite's theme" is on.

## Layout

| Path | What |
|---|---|
| `motion-play/src/app.rs` | window state, routes, launching, tray/pipe/controller wiring |
| `motion-play/src/providers/` | one module per store behind `LibraryProvider` |
| `motion-play/src/db.rs` | the library database and its migrations |
| `motion-play/src/launch.rs`, `tracker.rs` | starting games and tracking play time |
| `motion-play/src/metadata/` | artwork and details (Steam store, SteamGridDB, IGDB) |
| `motion-play/src/bigpicture.rs`, `gamepad.rs` | Big Picture and controllers |
| `motion-play/src/tray.rs`, `window.rs`, `commands.rs`, `startup.rs` | tray, single instance, pipe, command line, start with Windows |
| `motion-play/src/discord.rs` | optional Discord Rich Presence |
| `motion-play/src/ui/` | library, game page, stats, editor, settings, overlays |
| `motion-play/src/testhook.rs` | scripted UI checks for test copies only |
| `tools/` | package script, release README, catalogue entry template |

## Testing without touching your real library

```powershell
$env:MOTIONPLAY_DATA_DIR = "$PWD\target\playtest\data"
$env:MOTIONPLAY_TEST_OFFSCREEN = "1"
.\target\debug\MotionPlay.exe
```

A test copy opens off-screen, skips the tray, pipe and single-instance lock,
and reads commands from `<data>\test-commands.txt` (see `testhook.rs`).
`MOTIONPLAY_NO_SCAN` and `MOTIONPLAY_NO_FETCH` switch off store scans and
online lookups.
