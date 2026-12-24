# Arcádia

[Português](README.pt-BR.md)

One place for your games from Steam, GOG, Epic, Amazon Games and itch.io, plus any game you add yourself. A Windows app built with Tauri 2, Rust, React and SQLite. The interface comes in English, Portuguese and Spanish.

See the screens on the [Arcádia website](https://arcadia-app.pages.dev).

## What it does

- Brings your stores together in one library, grouping editions of the same game, with a Duplicates screen and a "Do I own this game?" check.
- Launches games, tracks playtime and asks where you left off.
- Installs, updates, verifies and uninstalls, with a download queue and a download schedule.
- Keeps your saves before uninstalling and moves a save from one store to another.
- Keeps GOG's DRM-free installers and your unused keys, tells you what left your library and tracks spending.

Version 1 is still being tested: some of these features have not been checked with real games.

## Install

Download the installer from the releases page, or build your own as described below. Requires Windows 10 or 11.

## First steps

1. In **Integrations**, click Connect for each store. The sign-in window is the store's own.
2. Genres, covers and game length come from IGDB through the Arcádia server. If you prefer your own key, create a [Twitch application](https://dev.twitch.tv/console/apps).
3. Click a game to play it, install it, compare its copies or manage it.

Saves are located with the [Ludusavi](https://github.com/mtkennerly/ludusavi-manifest) manifest, and DRM information comes from [PCGamingWiki](https://www.pcgamingwiki.com) when it answers the app.

## Develop on Windows

You need [Rust](https://rustup.rs) (MSVC toolchain), [Node.js](https://nodejs.org) 22.12 or newer and the Visual Studio Build Tools with the "Desktop development with C++" workload. WebView2 already ships with Windows 10 and 11.

```powershell
npm install
npm run tauri dev      # opens the app with hot reload
npm test               # backend tests
npm run tauri build    # writes the installer to src-tauri/target/release/bundle/nsis
```

`npm run sidecars` downloads Legendary, gogdl and Nile with the version and SHA-256 pinned in `scripts/fetch-sidecars.mjs`. The commands above already do it.

Code and comments are in Portuguese; commit messages are in English. The contributor guide is [CLAUDE.md](CLAUDE.md), also in Portuguese.

## Where things are

| Folder | What it holds |
| --- | --- |
| `src/` | React interface. `lib/api.ts` lists the backend commands |
| `src-tauri/src/` | Rust backend |
| `src-tauri/migrations/` | Database schema. Changes go in as new files |
| `scripts/` | Download of the store tools |
| `server/` | Server that holds the IGDB key and emails problem reports ([how to deploy](server/README.md)) |

Data lives in `%APPDATA%\io.github.collombaro.arcadia`. Logins go to Windows Credential Manager. Legendary, gogdl and Nile read the token from a file that only exists while they run (`src-tauri/src/session.rs`).

### Arcádia Dev

```powershell
npm run build:dev-app
```

Builds a second app, "Arcadia Dev", with its own icon, database and logins, which can stay installed next to the regular version. Only this one (and `tauri dev`) has:

```powershell
arcadia.exe --diagnostico result.json   # checks the installation without opening the window
arcadia.exe --exemplo                   # opens with a made-up library
```

### Arcádia Teste

```powershell
npm run build:clean-app
```

Builds the same version users get, without the development tools but with its own database and logins. Use it to test the first run without touching the data of the regular version.

## License

GPLv3 or later. See [LICENSE](LICENSE). Legendary, gogdl and Nile are separate projects with their own GPLv3 licenses.
