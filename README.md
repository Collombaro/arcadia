# Arcádia

[Português](README.pt-BR.md)

One place for the games you own on stores such as Steam, GOG and Epic, plus any game you add yourself. A Windows app built with Tauri, Rust, React and SQLite, with the interface in several languages.

![Home screen with the last game played, a note about where you stopped and recent downloads](docs/images/home.en.jpg)

![Library with the covers of games from several stores](docs/images/library.en.jpg)

The pictures use a made-up library. See more on the [Arcádia website](https://arcadia-app.pages.dev).

## What it does

- Brings your stores together in one library, grouping editions of the same game and showing what you bought twice.
- Launches games, tracks playtime and asks where you left off.
- Installs, updates, verifies and uninstalls, with a download queue and a download schedule.
- Keeps your saves before uninstalling and moves a save from one store to another.
- Brings collections, favorites and hidden games over from other library apps.
- Shows what the makers of an installed game have announced on Steam.
- If you turn it on, shows the open game on Discord.
- Lists the mods already installed in a game.
- Keeps DRM-free installers and your unused keys, tells you what left your library and tracks spending.

What each store supports varies. The notes of each release say what is new, what the limits are and what has not been tested yet.

## Install

Download the installer from the [releases page](../../releases), or build your own as described below. Requires Windows 10 or newer.

## First steps

1. In **Integrations**, click Connect for each store. The sign-in window is the store's own.
2. Genres, covers and game length come from IGDB through the Arcádia server. If you prefer your own key, create a [Twitch application](https://dev.twitch.tv/console/apps).
3. Click a game to play it, install it, compare its copies or manage it.

Saves are located with the [Ludusavi](https://github.com/mtkennerly/ludusavi-manifest) manifest. Technical details come from the stores and, when available, from [PCGamingWiki](https://www.pcgamingwiki.com).

## Develop on Windows

You need [Rust](https://rustup.rs) (MSVC toolchain), the LTS version of [Node.js](https://nodejs.org) and the Visual Studio Build Tools with the "Desktop development with C++" workload. The app uses WebView2, which ships with Windows.

```powershell
npm install
npm run tauri dev      # opens the app with hot reload
npm test               # backend tests
npm run tauri build    # writes the installer to src-tauri/target/release/bundle/nsis
```

`npm run sidecars` downloads the store tools with the version and SHA-256 pinned in `scripts/fetch-sidecars.mjs`. The commands above already do it.

Comments and error messages in the code are in Portuguese; commit messages are in English. To send a change, read [CONTRIBUTING.md](CONTRIBUTING.md).

## Where things are

| Folder | What it holds |
| --- | --- |
| `src/` | React interface. `lib/api.ts` lists the backend commands |
| `src-tauri/src/` | Rust backend |
| `src-tauri/migrations/` | Database schema. Changes go in as new files |
| `scripts/` | Download of the store tools |
| `server/` | Server that holds the IGDB key and emails problem reports ([how to deploy](server/README.md)) |

Data lives in `%APPDATA%\io.github.collombaro.arcadia`. Logins go to Windows Credential Manager. The store tools read the token from a file that only exists while they run (`src-tauri/src/session.rs`).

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

## Code signing policy

Signed releases use free code signing provided by [SignPath.io](https://about.signpath.io), certificate by [SignPath Foundation](https://signpath.org). A release that is not signed says so in its notes. Signed installers are built by GitHub Actions from this repository ([workflow](.github/workflows/installer.yml)), and each signature is approved by hand.

- Committers and reviewers: [Collombaro](https://github.com/Collombaro)
- Approvers: [Collombaro](https://github.com/Collombaro)

## Privacy

Arcádia has no telemetry. See the [privacy policy](PRIVACY.md) for everything it sends over the network.

## License

GPLv3 or later. See [LICENSE](LICENSE). The store tools that ship with the app, such as [Legendary](https://github.com/legendary-gl/legendary), [gogdl](https://github.com/Heroic-Games-Launcher/heroic-gogdl) and [Nile](https://github.com/imLinguin/nile), are separate projects with their own licenses. The installation puts the license in `LICENSE.txt` and the third-party notices, with the source code of each tool, in `THIRD-PARTY-NOTICES.txt` inside the app folder.

Copyright © 2026 Collombaro. The names "Arcádia" and "Arcadia" and the icon are not covered by the license: a modified version needs its own. See [authorship, name and icon](TRADEMARKS.md).
