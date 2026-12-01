<p align="center">
  <img src=".github/assets/banner.svg" alt="FX Launcher: every PC game in one library" width="100%">
</p>

<p align="center">
  <a href="https://github.com/SauzzeFeX/fx-launcher/releases/latest"><img src="https://img.shields.io/github/v/release/SauzzeFeX/fx-launcher?style=flat-square&color=8b5cf6&label=release" alt="Latest release"></a>
  <a href="https://github.com/SauzzeFeX/fx-launcher/releases"><img src="https://img.shields.io/github/downloads/SauzzeFeX/fx-launcher/total?style=flat-square&color=22d3ee" alt="Downloads"></a>
  <img src="https://img.shields.io/badge/platform-Windows%2010%20%7C%2011-18181b?style=flat-square&logo=windows&logoColor=white" alt="Windows 10 and 11">
  <img src="https://img.shields.io/badge/built%20with-Tauri%202-18181b?style=flat-square&logo=tauri&logoColor=24C8DB" alt="Built with Tauri 2">
  <a href="LICENSE"><img src="https://img.shields.io/badge/license-MIT-18181b?style=flat-square" alt="MIT licence"></a>
</p>

<p align="center">
  <a href="https://github.com/SauzzeFeX/fx-launcher/releases/latest"><b>⬇&nbsp; Download for Windows</b></a>
  &nbsp;·&nbsp;
  <a href="#features">Features</a>
  &nbsp;·&nbsp;
  <a href="#how-measuring-works">How measuring works</a>
  &nbsp;·&nbsp;
  <a href="#roadmap">Roadmap</a>
  &nbsp;·&nbsp;
  <a href="#install">Install</a>
  &nbsp;·&nbsp;
  <a href="#development">Development</a>
  &nbsp;·&nbsp;
  <a href="#legal">Legal</a>
</p>

---

FX Launcher puts your **Steam, Battle.net and Epic** games, plus any other app you like, in one fast library. It's small and starts quickly. It also measures how your games actually run while you play, and tells you whether a change made things better or worse.

## Features

<table>
  <tr>
    <td width="50%" valign="top">
      <h3>🎮 One library for everything</h3>
      Scans Steam, Battle.net, Epic, the Start menu and installed programs automatically. Add custom folders or single apps whenever you want. Browse as a <b>reel</b>, with wide game art and a filmstrip, or as a dense <b>index</b> grid. Favorites, recently played, custom cover art and <b>app categories</b> (such as Work or Media) are built in.
    </td>
    <td width="50%" valign="top">
      <h3>🔀 Game version switching</h3>
      Choose the edition you want to play for multi-edition games, such as <b>WoW Retail, Classic and Classic Era</b>, right from the game's card.
    </td>
  </tr>
  <tr>
    <td valign="top">
      <h3>📈 Measure while you play</h3>
      Turn on <b>Measure my games while I play</b> and every game started from FX or the dock is measured with frame timing (bundled PresentMon). You get 1% lows, long frames and smoothness, plus input latency when the game reports it. FX learns each game's normal range from ordinary play, so there are no test runs to sit through. A running bar under the library links to the live session, and a report card appears when it ends.
    </td>
    <td valign="top">
      <h3>🧭 Bottleneck check</h3>
      Watches CPU (per thread), GPU and memory alongside the frames, then tells you what's actually limiting your frame rate. A smoothness budget gives each game an hourly allowance of long frames from its own history and shows how your last session did against it.
    </td>
  </tr>
  <tr>
    <td valign="top">
      <h3>🛩️ Stutter black box</h3>
      For a session's worst stutters, FX keeps what the PC was doing in that second and names what stood out: game thread maxed out, loading from disk, video memory full, drivers busy, another program busy, RAM nearly full, Wi-Fi searching or resending. Something is named only when it's well above that session's usual, and it's worded as what was seen, not as the cause.
    </td>
    <td valign="top">
      <h3>🧾 "Did it help?"</h3>
      FX notices driver, Windows, game-build, game-settings and addon changes by itself. Each one is judged against the game's normal range, before and after. Every change FX makes is listed under <b>What FX changed</b> with a reason, the result and an undo.
    </td>
  </tr>
  <tr>
    <td valign="top">
      <h3>📶 Network sensing</h3>
      Wi-Fi signal, resends and background scans go on the session timeline, along with the game's own connection: round trip, longest wait for game data, and resent data. You can see whether a stutter came from your PC or from the network. FX only watches, apart from the opt-in Wi-Fi scan hold below, and it keeps numbers only, with no addresses or packet contents.
    </td>
    <td valign="top">
      <h3>🧩 WoW companion addon (optional)</h3>
      One click installs FX's own small addon, which uses Blizzard's public addon profiler to show which addons cost frame time. FX reads its results after the game closes. It never talks to the running game.
    </td>
  </tr>
  <tr>
    <td valign="top">
      <h3>🩺 PC Health</h3>
      Checks your graphics driver, power plan, Game Mode, memory, monitor refresh rate, background apps and storage. Each problem comes with a plain explanation, and safe problems can be fixed in one click.
    </td>
    <td valign="top">
      <h3>🔔 Update alerts</h3>
      Get a warning before you launch when a patch is out, so you aren't surprised by a download. It reads Battle.net's public version API and Steam's install state.
    </td>
  </tr>
  <tr>
    <td valign="top">
      <h3>🗂️ Origami dock (optional)</h3>
      A folded-paper launcher that tucks into the edge of your screen. Hover or press a shortcut to unfold your recent games, live GPU/CPU/memory stats and shortcuts. Pin the stats strip, slim it down, and pick its edge, size and colours.
    </td>
    <td valign="top">
      <h3>⚡ Built for speed</h3>
      Press <kbd>Ctrl</kbd>&nbsp;+&nbsp;<kbd>K</kbd> to search games, apps and commands such as <i>Check my PC</i> or <i>Undo last change</i>. Launch from the system tray and set per-game launch profiles. Calm mode pauses animations while FX is hidden or your game is running.
    </td>
  </tr>
  <tr>
    <td valign="top">
      <h3>🖼️ Covers that stay current</h3>
      Cover art comes from Steam's current store art (seasonal covers included), SteamGridDB and Wikipedia, and covers FX picked itself are refreshed weekly. Covers you choose are never replaced.
    </td>
    <td valign="top">
      <h3>🧹 Debloat Windows</h3>
      Turn off Windows ads, nags, tracking and AI extras, switch off startup programs, and remove apps that came with Windows, each explained in plain words. Every change has an undo, FX tells you when Windows turns something back on, and a <i>What we skip</i> list explains the popular tweaks FX won't make.
    </td>
  </tr>
  <tr>
    <td valign="top">
      <h3>🎨 Make it yours</h3>
      An <b>Appearance</b> page with a live preview built from your own library. Pick a theme, including the warm <b>Marquee</b> look, or set your own colours, panel opacity, blur and card size. Performance Mode turns off the effects on older GPUs.
    </td>
    <td valign="top">
      <h3>💽 Free up space</h3>
      Finds leftovers that are safe to delete and explains each one, and maps what's using space on each drive. Looking never deletes anything, and your games and your own files are never touched.
    </td>
  </tr>
</table>

The performance tools live under **PC Health**, in five tabs: **PC health**, **Game sessions**, **Changes**, **Network** and **Game boost**. Debloat and Free up space are linked from the top of the page.

## How measuring works

```mermaid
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
  <img src=".github/assets/roadmap.svg" alt="FX Launcher roadmap. Interface: 6 steps done, including the Marquee redesign; a polish pass proposed. Performance insight: 7 steps done, per-frame CPU vs GPU proposed. Network: Wi-Fi sensing, connection lane and Wi-Fi self-test done; scans vs stalls gathering evidence; the scan hold built and gathering evidence; network judge planned. Learning from your play: each game's normal range is being learned now; four steps wait on it." width="100%">
</p>

FX grows in four tracks. Each step is built, tested and reviewed on its own, and anything that changes your PC has to prove it's safe before it ships. Open a track below to see what each step does and why it matters. The full working record is in [`docs/CURRENT.md`](docs/CURRENT.md).

<details open>
<summary><b>🧠 Learning from your play</b>: the foundation for everything smart, learning now</summary>
<br>

PC performance varies from session to session even when nothing changes. FX first learns how much your games normally vary. After that, it only calls something better or worse when the difference is bigger than that normal variation.

| | Step | What it does | Why it matters |
|:-:|---|---|---|
| 🔵 | **Normal range per game** | Learns each game's usual frame rate, 1% lows and stutter rate from 3 ordinary sessions at the same settings. No test runs. | Without it, any "it got better" could be luck. Everything below depends on it. |
| ⚪ | **Regression alerts** | Tells you when a game runs measurably worse than its normal range. | Catches a bad driver or patch the day it lands, not weeks later. |
| ⚪ | **Safe fixes, auto-undo** | Small, reversible tweaks, such as efficiency mode for background apps (never the game). Each is logged with its reason, and rolled back by itself if it measures worse. | FX only keeps a change it can show helped on *your* PC. |
| ⚪ | **In-session A/B tests** | Switches a setting on and off in short blocks while you play, in random order, and compares the blocks. | Answers "does this tweak actually help?" with evidence instead of tweak-guide folklore. |
| ⚪ | **Learns what works for you** | Over time, prefers the fixes that keep proving themselves on your PC. | Gets better the more you play. |

</details>

<details open>
<summary><b>📶 Network</b>: telling "my PC hitched" apart from "the network hitched"</summary>
<br>

| | Step | What it does | Why it matters |
|:-:|---|---|---|
| ✅ | **Wi-Fi sensing** | Puts Wi-Fi signal, resends and background network scans on the session timeline. | Windows scans for Wi-Fi networks in the background, and that can cause regular lag spikes. Now you can see whether a spike lined up with a scan. |
| ✅ | **Connection lane** | Reads round-trip time, resends and pauses in incoming data for the game's own connections, using Windows' built-in event tracing, without admin. Numbers only: no addresses, ports or packet contents. | Shows whether a stutter came from your PC or from the connection. |
| ✅ | **Wi-Fi self-test** | Proved that FX can pause background Wi-Fi scans without admin, that scans really stop, and that Windows undoes the pause by itself when FX closes. | No Wi-Fi setting ships until its undo is proven. That proof is now in, so the scan hold can use it. |
| 🔵 | **Scans vs stalls** | Quietly records, in each session, how many Wi-Fi scans landed inside waits for game data. Stored only: not shown and not acted on yet. | FX acts only if scans really hurt on *your* PC. *Built; gathering evidence from real play over Wi-Fi.* |
| 🔵 | **Wi-Fi scan hold** | Pauses background scans while a boosted game plays over Wi-Fi, without admin. Lets go when the game closes, Wi-Fi disconnects or you switch it off; Windows undoes it by itself if FX closes. Off by default. Never used while a Strict (anti-cheat) game started from FX is running. | Can remove a common cause of lag spikes on Wi-Fi. *Built; not proven yet. **Save Wi-Fi log** (PC Health → Network) saves numbers and the Wi-Fi adapter model, with no network or game names, for you to share.* |
| ⚪ | **Network judge** | Shows "Did it help?" for network changes, before against after. | Every network change has to prove itself, like every other change. |

</details>

<details>
<summary><b>📈 Performance insight</b>: 7 done, turning numbers into answers</summary>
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
| 🟡 | **Per-frame CPU vs GPU** | Uses the game's own per-frame timings to say what limited each moment. | A sharper bottleneck answer, for example "graphics-limited in town, processor-limited in raids". *Proposed.* |

</details>

<details>
<summary><b>🖥️ Interface</b>: 6 done, calm, fast and accessible</summary>
<br>

| | Step | What it does | Why it matters |
|:-:|---|---|---|
| ✅ | **Shared building blocks** | One set of toggles, sections, menus, motion and type styles, and a visible keyboard focus ring. | Every page looks and behaves the same, and a fix lands everywhere at once. |
| ✅ | **Four performance tabs** | Health, Sessions, Changes and Network, with long details behind a toggle. | Each question has one place to go: "is my PC OK?", "how did I play?", "what changed?", "is it the network?" |
| ✅ | **Accessibility & clear states** | Keyboard Play, proper dialog focus, screen-reader announcements, reasons on disabled buttons, delete confirmations, real error and empty states. | Usable without a mouse, and nothing fails silently. |
| ✅ | **Motion & calm mode** | Animations pause while FX is hidden or your game is running. Each fix shows a rail: applied → measured → verdict → undo. | FX never spends your game's frames on eye candy, and every fix shows its proof. |
| ✅ | **Smoother dock** | Reworked dock animations to hold 60 fps or more, at lower cost. | A launcher at the edge of your screen should feel instant. |
| ✅ | **Marquee redesign** | Top tabs (Library, Apps, PC Health, Appearance) instead of a sidebar, a reel with wide game art, one search under the toolbar, a running bar and session report card, app categories, and an Appearance page with a live preview. | The library feels like a game shelf, and every page is one click from the top of the window. |
| 🟡 | **Interface polish pass** | Screenshots of every page state, one reduced-motion switch, clearer names, and palette commands such as *Check my PC* and *Undo last change*. | Fewer rough edges, and the most common actions one keystroke away. *Proposed.* |

</details>

<sub>✅ done · 🔵 in progress · 🔴 blocked · ⚪ planned · 🟡 proposed, awaiting approval</sub>

## Safety

FX Launcher is built to be safe to leave running:

- **No admin rights** to install or run. The optional steps that need admin (enabling frame timing, and Debloat changes for the whole PC) ask Windows first, only when you click, and can be undone.
- **Never reads, writes or injects into games.** No memory access, no hooks, no simulated input, no packet changes. Release builds are scanned for forbidden imports before every release, and the dependency list is checked for banned crates.
- **Process access is limited.** The process list comes from a system snapshot without opening any process. PresentMon opens games only with *limited query* access, the same capture Intel PresentMon, CapFrameX and NVIDIA FrameView use, which can't read memory or control a process. This isn't a promise that any particular anti-cheat accepts it.
- **Game folders are read, not written.** The one exception is the optional WoW addon: FX writes only its own `FXLauncher` folder, only when you click Install, Update or Remove, and never overwrites a folder that isn't its own.
- **Stricter rules for anti-cheat games.** Games with anti-cheat (detected, likely or unknown) run in *Strict* mode, which skips your custom before/after commands.
- **Health-check fixes are limited** to a fixed list of current-user settings, each with an undo record.
- **Debloat changes come from a fixed list** in FX's code, and each saves what was there before so Undo can put it back. Apps are removed for your account only, from a fixed list that never includes Xbox, the Store, security or system parts. FX makes a restore point before changes for the whole PC when System Protection is on.
- **Only talks to known sites** (Steam, Battle.net's version server, SteamGridDB, Wikipedia/Wikidata, GitHub for updates), over HTTPS only. Downloads are size-capped, redirects to other sites are refused, and images are checked to really be images. [PRIVACY.md](PRIVACY.md) lists what each site receives.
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
