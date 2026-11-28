# MotionPlay

Every game you own, from every store, in one library. Part of the Motion suite
(Rust, egui 0.37, shared look from `..\MotionShared`).

## Build and run

MotionShared must sit next to this folder (`Desktop\MotionShared`).

```powershell
cargo run --release
```

The app is `target\release\MotionPlay.exe`: one file, no installer needed.

## Where things are kept

`%APPDATA%\Motion\MotionPlay\`: `settings.toml`, `library.db` (SQLite) and
`cache\art\` (covers). The theme follows `%APPDATA%\Motion\suite.toml` when
"Use the Motion suite's theme" is on.

## Layout

| Path | What |
|---|---|
| `motion-play/src/app.rs` | window state, theme, launching, add/edit/remove |
| `motion-play/src/providers/` | one module per store behind `LibraryProvider`; `manual.rs` = games you add |
| `motion-play/src/db.rs` | the library database and its migrations |
| `motion-play/src/launch.rs` | starts games on background threads (UAC, shortcuts, links) |
| `motion-play/src/artwork.rs`, `shellicon.rs` | lazy cover/icon loading |
| `motion-play/src/ui/` | library grid, add/edit dialog, settings, overlays |
| `motion-play/src/testhook.rs` | scripted UI checks for test copies only |

## Testing without touching your real library

```powershell
$env:MOTIONPLAY_DATA_DIR = "$PWD\target\playtest\data"
$env:MOTIONPLAY_TEST_OFFSCREEN = "1"
.\target\debug\MotionPlay.exe
```

A test copy opens off-screen, skips the single-instance lock and reads
commands from `<data>\test-commands.txt` (see `testhook.rs`).
