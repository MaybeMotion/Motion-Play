MotionPlay {VERSION}
Every game you own, from every store, in one library. Part of the Motion suite.
Windows 10 and 11. One file, no installer, no administrator rights needed.

FIRST RUN
  Open MotionPlay.exe. Games from Steam, Epic Games, GOG, Xbox, EA app,
  Ubisoft Connect, Battle.net and Riot are found by themselves. Add anything
  else with "Add a game" (an .exe, shortcut or link), by dragging games onto
  the window, or with Settings > Stores > Game folders.

OPTIONAL KEYS (Settings)
  Steam Web API key      shows Steam games you own but haven't installed
  SteamGridDB key        covers, banners, logos and icons for any game
  IGDB (Twitch) app      details for games that aren't on Steam
  Discord Application ID shows what you're playing on Discord
  Keys are stored encrypted for your Windows account.

KEYBOARD AND CONTROLLER
  Ctrl+F search (Enter plays the first match), arrows move, Enter plays,
  F2 edits, Delete removes, Ctrl+N adds a game, Esc goes back.
  F11, or View + Menu on a controller: Big Picture (A play, Y favourite, B back).

COMMAND LINE (e.g. for MotionLaunch)
  MotionPlay.exe --launch "Hades"          start a game (best name match)
  MotionPlay.exe --game "Hades"            open its page
  MotionPlay.exe --list [text] [--json]    print the library
  MotionPlay.exe --big-picture | --background | --version
  If MotionPlay is running, the command goes to it; otherwise it starts in
  the tray to carry it out (so play time is still tracked).
  Note: PowerShell doesn't capture output from windowed programs; read
  --list through a pipe from another program, or redirect it to a file:
    cmd /c "MotionPlay.exe --list --json > games.json"

Your library, covers and settings: %APPDATA%\Motion\MotionPlay
