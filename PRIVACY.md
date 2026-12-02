# Privacy

FX Launcher has no accounts, no analytics and no crash reporting. It does not send your library, your sessions or your performance data anywhere. What it measures stays in a database on your PC.

It does contact a few websites to do its job. This page lists them, and what each one receives.

## What FX Launcher keeps on your PC

FX Launcher's data is in `%APPDATA%\com.fxlauncher.app\`:

- **`library.db`** (SQLite):
  - **Your library.** Each game or app's name, file path, launch link, launch options, install folder, Steam app ID, play time, when you last played it, favourites and hidden items. Items you chose to ignore.
  - **Your settings.** This includes your SteamGridDB API key if you add one. The key is stored as plain text.
  - **Session reports**, only if you turn on **Measure my games while I play** (it is off by default) or run a check yourself. FX keeps the newest 30 reports per game, and at most 300 in total.
  - **What FX changed.** A log of the changes FX made or skipped, with the reason and the undo. FX keeps the newest 2,000 entries.
  - **Debloat undo records.** For each Windows setting or startup program you change on the Debloat page, the value that was there before, with the Windows build, so Undo can put it back. For each app you remove, its name. They are deleted when you undo the change.
- **`artwork\`** and **`icons\`**: covers it downloaded and icons it read from your programs.

The app window's browser engine (WebView2) keeps its own profile and cache in `%LOCALAPPDATA%\com.fxlauncher.app\EBWebView\`.

If you used the app when it was called NexusLaunch, the old folder `%APPDATA%\com.nexuslaunch.app\` is copied once and left in place as a backup.

### What a session report contains

- The game's name and the time of the session.
- Frame timing, and CPU, GPU, memory and disk load, second by second.
- The names of your processor and graphics card, the graphics driver version, the display mode, the power plan and the Windows build.
- The file names, sizes and modified times of the game's programs, so FX can notice a game update. Folder names are not kept.
- Wi-Fi signal strength, resends and background scans, when you are on Wi-Fi, and how long the Wi-Fi scan hold was on. FX does not read the network name or the access point, and does not list nearby networks.
- For the game's own network connections, second by second: the round-trip time, how often data had to be resent, and the longest wait for incoming data. FX reads these from Windows' built-in event tracing. It uses the connection details only to tell which connections belong to the game, and does not keep addresses, ports or any data the game sent or received.
- Which programs from a fixed list (overlays, capture tools, lighting and wallpaper apps) ran beside the game for a minute or more.
- For the session's worst stutters: the name of the busiest other program in that second.
- World of Warcraft only: the names and timings of your loaded addons and the kind of place you were in (city or inn, open world, dungeon, raid, PvP), if you installed the FX companion addon; and a fixed list of graphics settings from `Config.wtf`.

While measuring, FX asks Windows how long ago the last keyboard or mouse input was, and whether a controller's state changed. It uses this only to leave idle time out of a report. It does not read which keys or buttons were pressed. PresentMon is started with input tracking off. FX does not read game memory.

### The process list

While a game it started is running, FX reads the list of running programs from Windows, to know when the game closes. While measuring, it reads the list once a second. It reads program names and resource use only. It does not open the programs. The PC Health page also reads this list, your startup entries and recent Windows hardware-error events, to show its results. The Debloat page reads the Windows settings it lists, your startup entries and which Windows apps are installed. None of it leaves your PC.

## What FX Launcher sends over the internet

All requests use HTTPS. Every site below sees your IP address, as any website does. FX's own requests identify themselves as `FXLauncher`.

| Site | When | What is sent |
|---|---|---|
| **GitHub** (`github.com`) | A few seconds after each start, and when you click **Check for updates**. This can't be turned off in the app. | A request for the latest version file. If you click **Update now**, the installer is downloaded from GitHub. |
| **Steam** (`api.steampowered.com`, `store.steampowered.com`, Steam's image servers) | When FX looks for a cover: for new items, when you ask, and about once a week for covers FX picked. | The Steam app ID. For a game that isn't from Steam, the game's name. When you open **Change Artwork**, the name of any item without a Steam app ID. |
| **SteamGridDB** (`www.steamgriddb.com` and its image servers) | Only if you add your own API key. Same times as above. | Your API key, and the Steam app ID or the item's name. This includes the names of non-game apps in your library. |
| **Wikidata and Wikipedia** (`www.wikidata.org`, `en.wikipedia.org`, `upload.wikimedia.org`) | When no cover was found elsewhere for a game, and when you open **Change Artwork** for any item. | The item's name. |
| **Battle.net version server** (`us.version.battle.net`) | If **Tell me when a game has an update** is on (it is on by default) and you have Battle.net games. At most every 2 hours, or when you ask. | The product code of each installed Battle.net game. |
| **Internet speed test** (Cloudflare, `speed.cloudflare.com`) | Only when you pick Cloudflare and press **Start** on PC Health → Network. Never on a schedule. | Download and upload requests of filler data and tiny ping requests, with the User-Agent `FXLauncher-speedtest`. FX keeps the numbers, the link kind (cable, Wi-Fi, VPN or other), the Wi-Fi signal and Cloudflare's three-letter site code: never your IP, provider, city or network name. The newest 50 results are kept; delete or export them any time. |
| **Internet speed test** (M-Lab, `locate.measurementlab.net` and the M-Lab test server it names, `*.measurement-lab.org`) | Only when you pick M-Lab and press **Start**, after you have agreed once to the note below. Never on a schedule. | A request for the nearest test servers, then one download and one upload of filler data (about 10 s each, over a secure WebSocket), with the User-Agent `FXLauncher/<version> fx-ndt7/1`. Nothing else: no client details in the address. **M-Lab publishes every test's IP address, date and time as open data and keeps it indefinitely**; see [M-Lab's privacy policy](https://www.measurementlab.net/privacy/), which also says how to contact M-Lab about it. FX keeps the same as for Cloudflare, with M-Lab's three-letter site code, and never the one-time test address. |
| **DNS lookup time** | During a speed test, and when you open the connection times. | One DNS question for `speed.cloudflare.com`, sent straight to the first DNS server Windows uses. Nothing is kept. |
| **Router and provider times** | Only when you click for them. | Ping (ICMP) packets to your router, and pings toward `1.1.1.1` with short hop limits to find your provider's first router. Addresses beyond your router are never shown or kept. |
| **Your public address** (Cloudflare, `1.1.1.1` and `[2606:4700:4700::1111]` `/cdn-cgi/trace`, `speed.cloudflare.com/meta`) | Only when you click **Show**. | Ordinary web requests (`/meta` carries the Origin header that page needs). FX reads only your address, country, provider (with its AS number), city and Cloudflare site, shows them, and never stores or logs them. |
| **Game status pages** (`status.epicgames.com`, `discordstatus.com`, `esi.evetech.net`, Riot's `lol.secure.dyn.riotcdn.net` and `valorant.secure.dyn.riotcdn.net` (unofficial), `api.steampowered.com`) | Only if you turn on **Check game servers** (off by default): every 5 minutes with the Servers tab open, 15 otherwise, paused while a Strict game runs. Which ones depends on the games in your library. | Plain requests with no account data. Riot sees the region you picked; Steam sees which Steam game's relays are being checked. For Steam games FX also pings Valve's published relay addresses from your PC. |
| **Battle.net API** (`oauth.battle.net`, `<region>.api.blizzard.com`) | Only if you add your own free Battle.net key, for WoW realms. Same times as game status, and when you click **Test key**. | Your client ID and secret (sent only to Blizzard) and the realm search. On this PC the ID is stored plainly and the secret sealed with Windows DPAPI for your Windows account; **Remove key** deletes both. Blizzard's API terms apply. |

Before the first M-Lab test FX asks once whether you agree to M-Lab publishing that test data; **Read M-Lab's privacy policy** opens the page in your browser. Until you agree, nothing is sent to M-Lab, not even the server lookup. Your answer and the server you picked last are kept in FX's settings.

There is no switch for cover lookups. They happen for items that have no cover.

The app window also loads some cover images straight from Steam's, SteamGridDB's and Wikimedia's image servers, for example in the **Change Artwork** picker. Those requests come from the WebView2 browser engine, not from FX's own code.

Links on the PC Health page (to NVIDIA, AMD or Intel driver pages, and the Servers tab's Battle.net setup and status pages) open in your browser only when you click them.

The PC speed check (PC Health → PC health) sends nothing. To test a drive it writes its own temporary file, `fx-speed-check.tmp`, in FX's app folder (`%LOCALAPPDATA%\com.fxlauncher.app`) or at the top of another drive that holds your games; the file deletes itself when the test ends, and any leftover with that exact name is removed when a check starts. FX never reads or writes game files. A saved check holds drive letters, the graphics card's name and the measured numbers, no file paths, and can be deleted.

The installer may download Microsoft's WebView2 runtime from Microsoft if your PC doesn't have it.

## What FX Launcher does not do

- It sends no performance data, session reports, process lists, network or Wi-Fi readings, file paths or hardware details to anyone, including this project.

## The Wi-Fi log

**Save Wi-Fi log** (PC Health → Network) writes a file only when you click it, to the place you pick. FX does not send it; you decide whether to send it to anyone. For each game session played over Wi-Fi it holds:
- the day (not the time), "game 1", "game 2" and so on instead of game names, and whether the game counts as Standard or Strict;
- the session summary: verdict, minutes, load averages, frame rates, stutters per minute, present mode and FX's own processor use;
- Wi-Fi signal, resends and background scans, how many scans landed inside waits for game data, and how long the scan hold was on;
- the game's connection: typical round-trip time, longest wait for data, and resends.

Once per file: the FX version, the Windows build, whether the scan hold setting is on, and the Wi-Fi adapter's model and driver version as Windows reports them when you save (for example "Intel(R) Wi-Fi 6E AX211 160MHz", "23.60.0.10"), so adapters that suffer from scan lag can be found. It never holds the network name, access point, location, addresses, serial numbers, file paths, other hardware names or game names.

## The Wi-Fi scan hold

Off by default. When you turn it on, and a boosted game that isn't Strict starts while your internet goes over Wi-Fi, FX asks Windows to pause background Wi-Fi network scans until the game closes. It needs no admin and changes nothing permanently: FX lets go when the game closes, when Wi-Fi disconnects, when a Strict game starts from FX or when you turn the setting off, and Windows undoes it by itself if FX closes. Each change is listed under PC Health → Changes.

## The WoW companion addon

The addon is optional. It is installed only when you click **Install FX addon**. When you log out, it saves WoW's own per-addon timings, with addon names, to WoW's saved-variables file. Since version 2 it also saves when the kind of place you were in changed: city or inn, open world, dungeon, raid or PvP, from WoW's `IsInInstance` and `IsResting` only. It never saves a zone, map, character, guild or realm name. FX reads that file after the game closes. The addon sends nothing over the network.

## Deleting your data

- You can delete a session report, or clear a cover, inside the app.
- To delete everything, close FX Launcher and delete `%APPDATA%\com.fxlauncher.app\` and `%LOCALAPPDATA%\com.fxlauncher.app\` (and `%APPDATA%\com.nexuslaunch.app\` if it exists).
- **Remove FX addon** on the PC Health page deletes the addon's two files. The numbers the addon saved stay in WoW's `WTF` folder (`SavedVariables\FXLauncher.lua`) until you delete them.

## Changes and contact

This page describes the version it ships with.

Questions: open an issue at <https://github.com/SauzzeFeX/fx-launcher/issues>.
