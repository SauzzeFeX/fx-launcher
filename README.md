<p align="center">
  <img src=".github/assets/banner.png" alt="FX Launcher: every PC game, one fast, beautiful library. Steam, Battle.net, Epic and anything else." width="100%">
</p>

<p align="center">
  <a href="https://github.com/SauzzeFeX/fx-launcher/releases/latest"><img src="https://img.shields.io/github/v/release/SauzzeFeX/fx-launcher?style=flat-square&color=edb98b&labelColor=1e1c19&label=release" alt="Latest release"></a>
  <a href="https://github.com/SauzzeFeX/fx-launcher/releases"><img src="https://img.shields.io/github/downloads/SauzzeFeX/fx-launcher/total?style=flat-square&color=c9814f&labelColor=1e1c19" alt="Downloads"></a>
  <img src="https://img.shields.io/badge/Windows-10%20%7C%2011-38332d?style=flat-square&logo=windows&logoColor=f7f0e4&labelColor=1e1c19" alt="Windows 10 and 11">
  <img src="https://img.shields.io/badge/Tauri-2-38332d?style=flat-square&logo=tauri&logoColor=f7f0e4&labelColor=1e1c19" alt="Built with Tauri 2">
  <a href="LICENSE"><img src="https://img.shields.io/badge/licence-MIT-38332d?style=flat-square&labelColor=1e1c19" alt="MIT licence"></a>
</p>

<p align="center">
  <a href="https://github.com/SauzzeFeX/fx-launcher/releases/latest"><b>Download for Windows</b></a>
  &nbsp;·&nbsp; <a href="https://sauzzefex.github.io/fx-launcher/"><b>Try the live demo</b></a>
  &nbsp;·&nbsp; <a href="#what-it-does">What it does</a>
  &nbsp;·&nbsp; <a href="#roadmap">Roadmap</a>
  &nbsp;·&nbsp; <a href="#safety">Safety</a>
  &nbsp;·&nbsp; <a href="#install">Install</a>
  &nbsp;·&nbsp; <a href="#development">Development</a>
</p>

FX Launcher puts your **Steam, Battle.net and Epic** games, plus any app you like, in one fast library. It's small, starts quickly, and measures how your games actually run while you play, so you can tell whether a change made things better or worse.

<p align="center">
  <a href="https://sauzzefex.github.io/fx-launcher/"><img src=".github/assets/demo.gif" alt="A tour of FX Launcher: the library reel, search, a PC check, a game session report, Debloat, the disk space map, a speed test, game server status, and search jumping to the Performance Mode setting on the Appearance page." width="100%"></a>
  <br><sub>Invented games and data. <a href="https://sauzzefex.github.io/fx-launcher/"><b>Try it in your browser</b></a>: the real interface, nothing installed.</sub>
</p>

## What it does

**🎮 Your library**
- **Every launcher in one place.** Finds Steam, Battle.net, Epic, Start menu and installed programs by itself; add folders or single apps any time.
- **A reel or an index.** Wide game art with a filmstrip, or a dense grid. Favorites, recently played, app categories and custom covers.
- **Game versions.** Pick the edition to play, such as WoW Retail, Classic or Classic Era, from the game's card.
- **Fast to reach.** <kbd>Ctrl</kbd>+<kbd>K</kbd> finds games, apps, settings and tools, and commands like *Check my PC*; pick a setting and FX opens its page and shows it. Tray launch, per-game launch profiles, and an optional folded-paper **dock** at the edge of your screen.
- **Make it yours.** An Appearance page with a live preview: the warm **Marquee** theme, your own colours, blur and card size. Performance Mode for older GPUs.
- **Covers that stay current** from Steam, SteamGridDB and Wikipedia. Covers you choose are never replaced.

**📈 How your games run**
- **Measure while you play.** Games started from FX are measured with frame timing (bundled PresentMon): 1% lows, long frames, smoothness, and input latency when the game reports it. FX learns each game's normal range from ordinary play, with no test runs.
- **Bottleneck check.** CPU per thread, GPU and memory beside the frames, so you see what's limiting your frame rate, plus an hourly smoothness budget per game.
- **Stutter black box.** For the worst stutters, what stood out in that second: game thread maxed out, disk loading, video memory full, Wi-Fi searching and more.
- **"Did it help?"** Driver, Windows, game, settings and addon changes are noticed by themselves and judged against the game's normal range.
- **Network sensing.** Wi-Fi signal, resends and scans, and the game connection's round trip and waits, on the same timeline. Numbers only, no addresses or packet contents.
- **Update alerts and a WoW addon profiler** (optional): know about a patch before you launch, and see which addons cost frame time.

**🩺 Your PC**
- **PC Health.** Checks driver, power plan, Game Mode, memory, refresh rate, background apps and storage, explains each problem, and fixes the safe ones in one click.
- **Debloat Windows.** Turn off ads, nags, tracking and AI extras, startup programs and built-in apps, each explained and each with an undo. FX tells you when Windows turns something back on.
- **Free up space.** Finds leftovers that are safe to delete and maps what's using each drive. Looking never deletes anything.
- **Internet speed test** (on click): download on 1 and 6 connections, upload, and ping while the line is busy, with a Light mode for metered connections and a history that spots evening slowdowns. Pick Cloudflare's test server or M-Lab's (one connection each way; asks once first, since M-Lab publishes each test's IP address and time). Built; no full live run has completed yet, see the roadmap. Plus **Your connection**: adapter, router and provider times, DNS servers, and your public address only when you click Show.
- **PC speed check** (optional): whether your graphics link, memory, drives and processor run as fast as their own parts should. Writes about 1 GB to each tested drive; fans will spin up.
- **Game servers** (optional, off by default): whether your games' online services are up, from each company's public status page, plus Valve relay reachability from your PC and WoW realms with your own free Battle.net key.

Every change FX makes is listed under **What FX changed** with its reason, its result and an undo.

## How measuring works

```mermaid
%%{init: {"theme": "base", "themeVariables": {"primaryColor": "#1e1c19", "primaryTextColor": "#f7f0e4", "primaryBorderColor": "#edb98b", "lineColor": "#c9814f", "secondaryColor": "#171614", "tertiaryColor": "#171614", "clusterBkg": "#171614", "clusterBorder": "#38332d", "edgeLabelBackground": "#171614"}}}%%
flowchart LR
    play(["▶ Play from FX<br/>or the dock"]) --> sources

    subgraph sources["While you play (read-only)"]
        direction TB
        pm["Frame timing<br/>(PresentMon)"]
        cnt["CPU, GPU, memory<br/>(Windows counters)"]
        wifi["Wi-Fi signal<br/>and scans"]
        net["Game connection<br/>(round trip, waits)"]
    end

    sources --> session[("Session record")]
    session --> report["Report:<br/>bottleneck,<br/>smoothness,<br/>stutter black box"]
    session --> normal["Normal range,<br/>learned per game"]
    ledger["Change ledger:<br/>driver, Windows,<br/>game, settings,<br/>addons"] --> judge
    normal --> judge{"Did it help?"}
    report --> judge
    judge --> keep(["Keep"])
    judge --> undo(["Undo"])
```

Only games started from FX or the dock are measured. Measuring is opt-in and FX counts its own CPU use, which stays small. Frame timing needs a one-time **Enable frame timing** click, which adds you to Windows' *Performance Log Users* group after a Windows prompt. You can undo it.

## Roadmap

<p align="center">
  <img src=".github/assets/roadmap.svg" alt="FX Launcher roadmap. Interface: 7 steps done, including the Marquee redesign and search that finds settings; a polish pass proposed. Performance insight: 8 steps done, including the PC speed check; per-frame CPU vs GPU proposed. Network: Wi-Fi sensing, connection lane, Wi-Fi self-test, Your connection and game server status done; scans vs stalls gathering evidence; the scan hold built and gathering evidence; the speed test built, with no full live run completed yet; network judge planned. Learning from your play: each game's normal range is being learned now; four steps wait on it." width="100%">
</p>

FX grows in four tracks. Each step is built, tested and reviewed on its own, and anything that changes your PC has to prove it's safe before it ships. Open a track below to see what each step does and why it matters. The full working record is in [`docs/CURRENT.md`](docs/CURRENT.md).

<details>
<summary><b>🧠 Learning from your play</b>: the foundation for everything smart, learning now</summary>
<br>

PC performance varies from session to session even when nothing changes. FX first learns how much your games normally vary. After that, it only calls something better or worse when the difference is bigger than that normal variation.

| | Step | What it does | Why it matters |
|:-:|---|---|---|
| 🟢 | **Normal range per game** | Learns each game's usual frame rate, 1% lows and stutter rate from 3 ordinary sessions at the same settings. No test runs. | Without it, any "it got better" could be luck. Everything below depends on it. |
| ⚪ | **Regression alerts** | Tells you when a game runs measurably worse than its normal range. | Catches a bad driver or patch the day it lands, not weeks later. |
| ⚪ | **Safe fixes, auto-undo** | Small, reversible tweaks, such as efficiency mode for background apps (never the game). Each is logged with its reason, and rolled back by itself if it measures worse. | FX only keeps a change it can show helped on *your* PC. |
| ⚪ | **In-session A/B tests** | Switches a setting on and off in short blocks while you play, in random order, and compares the blocks. | Answers "does this tweak actually help?" with evidence instead of tweak-guide folklore. |
| ⚪ | **Learns what works for you** | Over time, prefers the fixes that keep proving themselves on your PC. | Gets better the more you play. |

</details>

<details>
<summary><b>📶 Network</b>: telling "my PC hitched" apart from "the network hitched"</summary>
<br>

| | Step | What it does | Why it matters |
|:-:|---|---|---|
| ✅ | **Wi-Fi sensing** | Puts Wi-Fi signal, resends and background network scans on the session timeline. | Windows scans for Wi-Fi networks in the background, and that can cause regular lag spikes. Now you can see whether a spike lined up with a scan. |
| ✅ | **Connection lane** | Reads round-trip time, resends and pauses in incoming data for the game's own connections, using Windows' built-in event tracing, without admin. Numbers only: no addresses, ports or packet contents. | Shows whether a stutter came from your PC or from the connection. |
| ✅ | **Wi-Fi self-test** | Proved that FX can pause background Wi-Fi scans without admin, that scans really stop, and that Windows undoes the pause by itself when FX closes. | No Wi-Fi setting ships until its undo is proven. That proof is now in, so the scan hold can use it. |
| ✅ | **Your connection** | Shows the adapter and link, Wi-Fi signal, router and provider times, DNS servers and IPv6. Your public address only when you click Show, and never saved. | Tells you whether lag starts on your PC, your Wi-Fi, your router or past it. |
| ✅ | **Game server status** | Optional, off by default: whether your games' online services are up, from each company's public status page, plus Valve relay reachability and WoW realms with your own free Battle.net key. A dot on the game's card in the library. | "Is it me or the servers?" answered before you queue. |
| 🟢 | **Scans vs stalls** | Quietly records, in each session, how many Wi-Fi scans landed inside waits for game data. Stored only: not shown and not acted on yet. | FX acts only if scans really hurt on *your* PC. *Built; gathering evidence from real play over Wi-Fi.* |
| 🟢 | **Wi-Fi scan hold** | Pauses background scans while a boosted game plays over Wi-Fi, without admin. Lets go when the game closes, Wi-Fi disconnects or you switch it off; Windows undoes it by itself if FX closes. Off by default. Never used while a Strict (anti-cheat) game started from FX is running. | Can remove a common cause of lag spikes on Wi-Fi. *Built; not proven yet. **Save Wi-Fi log** (PC Health → Network) saves numbers and the Wi-Fi adapter model, with no network or game names, for you to share.* |
| 🔴 | **Speed test** | Download on 1 and 6 connections, upload, and how much ping rises while the line is busy, with a Light mode for metered plans and a history that spots evening slowdowns. Runs only when you click Start. | Lag under load ("bufferbloat") hurts games more than raw speed, and most speed tests don't show it. *Built and tested against local stand-ins. No full live run has completed yet: Cloudflare's test server keeps refusing FX, even with a lighter Standard, so M-Lab is now a second server to pick (one connection each way, asks once first); its first live run is the next step. A refusal partway keeps what was already measured, and offers the other server.* |
| ⚪ | **Network judge** | Shows "Did it help?" for network changes, before against after. | Every network change has to prove itself, like every other change. |

</details>

<details>
<summary><b>📈 Performance insight</b>: 8 done, turning numbers into answers</summary>
<br>

| | Step | What it does | Why it matters |
|:-:|---|---|---|
| ✅ | **Latency & frame-gen label** | Shows input-to-screen latency when the game reports it, and labels sessions that used driver frame generation. | Generated frames raise the FPS counter but not responsiveness. FX reads the game's own latency markers and never watches your keyboard or mouse. |
| ✅ | **Warm-up & drift** | Tags the first session after a driver or game update, and spots sessions that get slower as they go. | Shader rebuilds after an update would otherwise look like a regression and spoil your normal range. |
| ✅ | **Change ledger** | Notices driver, Windows, game, settings and addon changes by itself and judges each under "Did it help?". | You learn which change made things better or worse, without keeping notes. |
| ✅ | **Background apps** | Records the overlays and background apps running beside each game. | Groundwork for spotting apps that go with worse sessions. |
| ✅ | **Stutter signs** | Names what stood out at each of the worst stutters, such as disk loading, full video memory or busy drivers. | Turns "it stuttered" into something you can act on. |
| ✅ | **Workload types** | Sorts moments by the kind of load: graphics-busy or processor-busy. Hidden until there's enough data. | Lets FX compare like with like instead of mixing a busy city with an empty field. |
| ✅ | **Smoothness budget** | Gives each game an hourly allowance of long frames from its own history, and shows how the last session did. | A clear "smooth or not" for each game, instead of a wall of numbers. |
| ✅ | **PC speed check** | On click: whether the graphics card's slot link, memory channels and speed, drives and processor run as fast as their own parts should. Uses its own 1 GB test file, never game folders. | Finds the hidden limits, like memory running below its rated speed or a card in the wrong slot, that no in-game setting fixes. |
| 🟡 | **Per-frame CPU vs GPU** | Uses the game's own per-frame timings to say what limited each moment. | A sharper bottleneck answer, for example "graphics-limited in town, processor-limited in raids". *Proposed.* |

</details>

<details>
<summary><b>🖥️ Interface</b>: 7 done, calm, fast and accessible</summary>
<br>

| | Step | What it does | Why it matters |
|:-:|---|---|---|
| ✅ | **Shared building blocks** | One set of toggles, sections, menus, motion and type styles, and a visible keyboard focus ring. | Every page looks and behaves the same, and a fix lands everywhere at once. |
| ✅ | **Four performance tabs** | Health, Sessions, Changes and Network, with long details behind a toggle. | Each question has one place to go: "is my PC OK?", "how did I play?", "what changed?", "is it the network?" |
| ✅ | **Accessibility & clear states** | Keyboard Play, proper dialog focus, screen-reader announcements, reasons on disabled buttons, delete confirmations, real error and empty states. | Usable without a mouse, and nothing fails silently. |
| ✅ | **Motion & calm mode** | Animations pause while FX is hidden or your game is running. Each fix shows a rail: applied → measured → verdict → undo. | FX never spends your game's frames on eye candy, and every fix shows its proof. |
| ✅ | **Smoother dock** | Reworked dock animations to hold 60 fps or more, at lower cost. | A launcher at the edge of your screen should feel instant. |
| ✅ | **Marquee redesign** | Top tabs (Library, Apps, PC Health, Appearance) instead of a sidebar, a reel with wide game art, one search under the toolbar, a running bar and session report card, app categories, and an Appearance page with a live preview. | The library feels like a game shelf, and every page is one click from the top of the window. |
| ✅ | **Search finds settings** | <kbd>Ctrl</kbd>+<kbd>K</kbd> finds settings and tools as well as games and apps. Pick one and FX opens its page, scrolls to it and highlights it. | No hunting through tabs for a switch you saw once. |
| 🟡 | **Interface polish pass** | Screenshots of every page state, one reduced-motion switch, clearer names, and palette commands such as *Check my PC* and *Undo last change*. | Fewer rough edges, and the most common actions one keystroke away. *Proposed.* |

</details>

<sub>✅ done · 🟢 in progress · 🔴 blocked · ⚪ planned · 🟡 proposed, awaiting approval</sub>

## Safety

FX Launcher is built to be safe to leave running:

- **No admin rights** to install or run. The optional steps that need admin (enabling frame timing, and Debloat changes for the whole PC) ask Windows first, only when you click, and can be undone.
- **Never reads, writes or injects into games.** No memory access, no hooks, no simulated input, no packet changes. Release builds are scanned for forbidden imports before every release, and the dependency list is checked for banned crates.
- **Process access is limited.** The process list comes from a system snapshot without opening any process. PresentMon opens games only with *limited query* access, the same capture Intel PresentMon, CapFrameX and NVIDIA FrameView use, which can't read memory or control a process. This isn't a promise that any particular anti-cheat accepts it.
- **Game folders are read, not written.** The one exception is the optional WoW addon: FX writes only its own `FXLauncher` folder, only when you click Install, Update or Remove, and never overwrites a folder that isn't its own.
- **Stricter rules for anti-cheat games.** Games with anti-cheat (detected, likely or unknown) run in *Strict* mode, which skips your custom before/after commands.
- **Health-check fixes are limited** to a fixed list of current-user settings, each with an undo record.
- **Debloat changes come from a fixed list** in FX's code, and each saves what was there before so Undo can put it back. Apps are removed for your account only, from a fixed list that never includes Xbox, the Store, security or system parts. FX makes a restore point before changes for the whole PC when System Protection is on.
- **Only talks to known sites** (Steam, Battle.net's version server, SteamGridDB, Wikipedia/Wikidata, GitHub for updates; and only when you use them: Cloudflare or M-Lab for the speed test, Cloudflare for connection info, the game status pages, and Blizzard's API with your own key), over HTTPS only. Downloads are size-capped, redirects to other sites are refused, and images are checked to really be images. [PRIVACY.md](PRIVACY.md) lists what each site receives.
- **Signed updates.** An update installs only if it carries this project's signature.
- **Strict content policy** in the app window: it loads no remote scripts.
- **Custom commands need your OK.** Before/after-launch commands you add are confirmed in a Windows dialog, and game names are stripped of shell characters before they reach them.
- **Dependencies are audited** automatically on every change and weekly.

Found a security problem? Please report it privately, not in a public issue. See [SECURITY.md](SECURITY.md).

## Install

1. Open the [**latest release**](https://github.com/SauzzeFeX/fx-launcher/releases/latest).
2. Download **`FX.Launcher_x.y.z_x64-setup.exe`** and run it. You don't need admin rights.
3. Windows may say **"Windows protected your PC"** because the installer isn't code-signed. Click **More info → Run anyway**.

> [!TIP]
> **Updates install themselves.** A few seconds after FX Launcher starts, it checks for a new version. When one is out, click **Update now** and it downloads, installs and restarts. You can also check from **Settings → About → Check for updates**. Every update is signature-checked, so only builds signed by this project get installed.

## Development

You need **Node 22+** and **Rust (stable)**.

```sh
npm install
node scripts/fetch-presentmon.mjs   # once: downloads the bundled PresentMon (frame timing)
npm run tauri dev      # run the app with hot reload
npm run build          # type-check and build the UI
cd src-tauri && cargo test
node scripts/audit-imports.mjs      # compatibility guard: forbidden imports, calls and crates
node scripts/demo-gif.mjs           # re-record the README demo (dev server running, ffmpeg on PATH)
npx vite build --mode demo          # the web demo in dist-demo; .github/workflows/pages.yml publishes it
```

**Stack:** [Tauri 2](https://tauri.app) · Rust · React 18 · TypeScript · Vite · Tailwind CSS · SQLite

<details>
<summary><b>Releasing a new version</b></summary>
<br>

```sh
npm run release -- 0.2.0
```

This sets the version, commits, tags `v0.2.0` and pushes. GitHub Actions then builds the signed installer and publishes the release, which takes about 15 minutes. Installed copies offer the update after that.

The build needs the repo secrets `TAURI_SIGNING_PRIVATE_KEY` and `TAURI_SIGNING_PRIVATE_KEY_PASSWORD`. Keep a backup of the key: without it, installed copies can't be updated.

</details>

## Legal

**Licence.** FX Launcher is released under the [MIT licence](LICENSE). The licence covers the code. It doesn't cover the name "FX Launcher" or the logo.

**No warranty.** FX Launcher is provided "as is", without warranty of any kind, as the licence says. You use it at your own risk. Some features change Windows settings when you turn them on or click a fix: the power plan, a fixed list of current-user settings, membership of the *Performance Log Users* group, and the Windows settings, startup programs and apps you choose on the Debloat page. Each change is listed under **What FX changed** with an undo.

**Anti-cheat.** FX Launcher is built not to read, write or inject into games, and release builds are checked for this.

FX measures frames the same way as tools many players already use:
- [Intel PresentMon](https://game.intel.com/us/intel-presentmon/), which FX bundles;
- [NVIDIA FrameView](https://www.nvidia.com/en-us/geforce/technologies/frameview/);
- [CapFrameX](https://www.capframex.com/);
- [AMD OCAT](https://gpuopen.com/ocat/);
- the frame-rate counter in Windows' own Xbox Game Bar.

To measure frames, they all read the frame timing that Windows already reports for every game, without hooking into it. FX also draws nothing inside the game, unlike in-game overlays such as Steam's, Discord's or RivaTuner's.

That shows what FX does. It is not a promise that any anti-cheat system or game publisher accepts it, and it is not a guarantee against account action. If you are unsure, check the game's rules before you use the performance features with it.

**Not affiliated.** FX Launcher is an independent project. It is not affiliated with, endorsed by or sponsored by Valve, Blizzard Entertainment, Epic Games, Microsoft, Intel, NVIDIA, AMD, SteamGridDB, the Wikimedia Foundation or any game publisher. Steam, Battle.net, World of Warcraft, Epic Games, Windows, PresentMon and other names are trademarks of their owners. They are used here only to say what FX Launcher works with.

**Cover art.** FX Launcher ships no game artwork. It downloads covers to your PC from Steam, SteamGridDB (with your own API key) and Wikipedia, for your own library. Covers belong to their publishers or artists.

**Third-party software.** FX Launcher includes Intel PresentMon (MIT licence) and other open-source libraries. See [THIRD_PARTY_NOTICES.md](THIRD_PARTY_NOTICES.md).

**Privacy.** FX Launcher has no accounts, analytics or crash reporting, and what it measures stays on your PC. See [PRIVACY.md](PRIVACY.md) for the sites it contacts and what each one receives.

**Contributions.** This is a one-person project. Bug reports and ideas are welcome in [Issues](https://github.com/SauzzeFeX/fx-launcher/issues). Pull requests aren't accepted for now.

---

<p align="center">
  <sub>Made for people with too many launchers.</sub>
</p>
