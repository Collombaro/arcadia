# Privacy policy

[Português](PRIVACY.pt-BR.md)

Arcádia has no accounts of its own, no ads and no telemetry. Your library, playtime, notes and settings stay on your computer. This page lists everything the app and the website send over the network.

Last updated: December 28, 2026.

## Who is responsible

Arcádia is a personal, non-profit project maintained by [Collombaro](https://github.com/Collombaro), in Brazil. For privacy matters, write to [procollombaro@gmail.com](mailto:procollombaro@gmail.com).

## What leaves your computer

| To | What | When |
| --- | --- | --- |
| The stores you connect (such as Steam, GOG, Epic, Amazon Games, itch.io) | Your sign-in and the requests for your library, achievements and downloads | After you connect the store |
| The Arcádia server, which asks [IGDB](https://www.igdb.com) | Game titles and store IDs, to get genres, covers and game length | When the library is updated. With your own Twitch key, the app asks IGDB directly |
| Store image servers and IGDB | The address of each cover or picture | When the app shows it for the first time |
| [GitHub](https://github.com/Collombaro/arcadia/releases) | A request for the latest Arcádia version and, if you choose to update, the installer download | When the app opens. You can turn it off in **Settings** |
| [GitHub](https://github.com/mtkennerly/ludusavi-manifest) | A download of the public list of save locations | When you use the save features |
| Steam | The game's Steam number or, for a game from another store, its name | When you open **What changed** or a game's requirements |
| The Discord app on your PC, which shows it on your profile | The game's name and when it was opened | Only with the status turned on in **Settings** |
| Steam | The numbers of the installed Workshop items, to get their names | When you open a game's **Mods** |
| [Nexus Mods](https://www.nexusmods.com) | Your Nexus key, the Arcádia version and the mod you chose to download; and a request for their list of games | When you connect Nexus, when you click **Mod Manager Download** on the site and when you look for a game's mods there |
| [PCGamingWiki](https://www.pcgamingwiki.com) | The game you are comparing | When you compare copies of a game |
| The Arcádia server, which emails the maintainer | What you write in **Report a problem**, the contact if you fill it in, the app and Windows versions and the latest errors, with your user folder hidden | Only when you send a report. The screen shows everything before |

Every connection also shows your IP address to the other side, as with any internet access. The Arcádia server does not record who asked for game data; the address stays only in memory, for as long as the request limit needs it. Reports are not stored on the server: see [the server guide](server/README.md).

Passwords are typed on the store's own page and never reach Arcádia. Sign-in tokens and the Nexus key are kept in Windows Credential Manager.

## The website

The [website](https://arcadia-app.pages.dev) is hosted by Cloudflare, which receives your IP address to deliver the pages. It has no ads and no visitor counting. The contact form sends your email address and message to the maintainer. To limit abuse, the site keeps a code derived from your IP address, which changes every day and is deleted afterwards.

## What it is used for and who receives it

Game data is used to show your library. Reports and messages are used only to reply and to fix problems. Nothing is sold or used for advertising.

For this, the project uses Cloudflare (website and server) and Resend (email delivery), and the emails stay in the maintainer's mailbox. These companies may process the data outside Brazil.

Reports and messages are deleted within 12 months, or earlier if you ask.

## Your rights

Under Brazil's data protection law (LGPD), you can ask what the project holds about you, and request a copy, a correction or deletion, by writing to the address above. You can also complain to the [ANPD](https://www.gov.br/anpd), the Brazilian authority.

## Removing your data

Disconnect a store in **Integrations** to remove its sign-in. Uninstall Arcádia in the Windows settings. The library stays in `%APPDATA%\io.github.collombaro.arcadia`; delete that folder to remove it.

## Contact

Write to [procollombaro@gmail.com](mailto:procollombaro@gmail.com), or use **Report a problem** in the app. For matters without personal data there are also [issues](../../issues), which are public.
