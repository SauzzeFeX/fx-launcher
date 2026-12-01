<p align="center">
  <img src=".github/assets/banner.svg" alt="FX Launcher: every PC game in one library" width="100%">
</p>

<p align="center">
  <a href="https://github.com/SauzzeFeX/fx-launcher/releases/latest"><img src="https://img.shields.io/github/v/release/SauzzeFeX/fx-launcher?style=flat-square&color=8b5cf6&label=release" alt="Latest release"></a>
  <a href="https://github.com/SauzzeFeX/fx-launcher/releases"><img src="https://img.shields.io/github/downloads/SauzzeFeX/fx-launcher/total?style=flat-square&color=22d3ee" alt="Downloads"></a>
  <img src="https://img.shields.io/badge/platform-Windows%2010%20%7C%2011-18181b?style=flat-square&logo=windows&logoColor=white" alt="Windows 10 and 11">
  <img src="https://img.shields.io/badge/built%20with-Tauri%202-18181b?style=flat-square&logo=tauri&logoColor=24C8DB" alt="Built with Tauri 2">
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
</p>

---

FX Launcher puts your **Steam, Battle.net and Epic** games, plus any other app you like, in one fast library. It's small and starts quickly. It also measures how your games actually run while you play, and tells you whether a change made things better or worse.

## Features

<table>
  <tr>
    <td width="50%" valign="top">
      <h3>🎮 One library for everything</h3>
      Scans Steam, Battle.net, Epic, the Start menu and installed programs automatically. Add custom folders or single apps whenever you want. Favorites, recently played and custom cover art are built in.
    </td>
    <td width="50%" valign="top">
      <h3>🔀 Game version switching</h3>
      Choose the edition you want to play for multi-edition games, such as <b>WoW Retail, Classic and Classic Era</b>, right from the game's card.
    </td>
  </tr>
  <tr>
    <td valign="top">
      <h3>📈 Measure while you play</h3>
      Turn on <b>Measure my games while I play</b> and every game started from FX or the dock is measured with frame timing (bundled PresentMon). You get 1% lows, long frames and smoothness, plus input latency when the game reports it. FX learns each game's normal range from ordinary play, so there are no test runs to sit through.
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
      <h3>📶 Wi-Fi sensing</h3>
      Signal, resends and background Wi-Fi scans go on the session timeline, so you can see whether a stutter lined up with the network. Passive only: FX changes no adapter settings.
    </td>
    <td valign="top">
      <h3>🧩 WoW companion addon (optional)</h3>
      One click installs FX's own small addon, which uses Blizzard's public addon profiler to show which addons cost frame time. FX reads its results after the game closes. It never talks to the running game.
    </td>
  </tr>
  <tr>
    <td valign="top">
      <h3>🩺 PC Health Check</h3>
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
      Press <kbd>Ctrl</kbd>&nbsp;+&nbsp;<kbd>K</kbd> to open the command palette, launch from the system tray, set per-game launch profiles, and pick from six accent themes. Calm mode pauses animations while FX is hidden or your game is running.
    </td>
  </tr>
  <tr>
    <td colspan="2" valign="top">
      <h3>🖼️ Covers that stay current</h3>
      Cover art comes from Steam's current store art (seasonal covers included), SteamGridDB and Wikipedia, and covers FX picked itself are refreshed weekly. Covers you choose are never replaced.
    </td>
  </tr>
</table>

The performance tools live under **Performance**, in four tabs: **Health**, **Sessions**, **Changes** and **Network**.

## How measuring works

```mermaid
flowchart LR
    play(["▶ Play from FX<br/>or the dock"]) --> sources

    subgraph sources["While you play (read-only)"]
        direction TB
        pm["Frame timing<br/><sub>PresentMon</sub>"]
        cnt["CPU · GPU · memory<br/><sub>Windows counters</sub>"]
        wifi["Wi-Fi signal and scans"]
        net["Game connection lane<br/><sub>in progress</sub>"]
    end

    sources --> session[("Session record")]
    session --> report["Report<br/>bottleneck · smoothness<br/>stutter black box"]
    session --> normal["Normal range<br/><sub>learned per game</sub>"]
    ledger["Change ledger<br/><sub>driver · Windows · game<br/>settings · addons</sub>"] --> judge
    normal --> judge{"Did it help?"}
    report --> judge
    judge --> keep(["Keep"])
    judge --> undo(["Undo"])

    classDef wip stroke-dasharray: 5 5
    class net wip
```

Only games started from FX or the dock are measured. Measuring is opt-in and FX counts its own CPU use, which stays small. Frame timing needs a one-time **Enable frame timing** click, which adds you to Windows' *Performance Log Users* group after a Windows prompt. You can undo it.

## Roadmap

FX is in active development. The diagram shows where each track stands. The working record is in [`docs/CURRENT.md`](docs/CURRENT.md), with history in [`docs/PAST.md`](docs/PAST.md) and designs in [`docs/FUTURE.md`](docs/FUTURE.md).

```mermaid
flowchart LR
    subgraph perf["Performance"]
        direction TB
        A1["A1 latency and<br/>frame-generation label"]:::done
        A3["A3 warm-up and drift"]:::done
        A2["A2 change ledger"]:::done
        A7["A7 overlay and<br/>background apps"]:::done
        A4["A4 stutter labels"]:::done
        A5["A5 workload regimes<br/><sub>shadow</sub>"]:::done
        A6["A6 smoothness budget"]:::done
    end

    subgraph netw["Network"]
        direction TB
        W1["W1 Wi-Fi sensing"]:::done
        W2["W2 connection lane<br/><sub>RTT · resends · gaps</sub>"]:::active
        W0["W0 Wi-Fi self-test"]:::blocked
        W3["W3 scans vs stalls<br/>per network"]:::pending
        W4["W4 scan hold<br/><sub>off by default</sub>"]:::pending
        W5["W5 network judge"]:::pending
        W1 --> W3
        W2 --> W3
        W0 --> W4
        W3 --> W4 --> W5
    end

    subgraph gui["Interface"]
        direction TB
        C1["C1 shared UI pieces"]:::done
        C2["C2 Health · Sessions ·<br/>Changes · Network"]:::done
        C3["C3 accessibility"]:::done
        C4["C4 motion and calm mode"]:::done
        D1["D1 smoother dock"]:::done
    end

    subgraph gated["Waiting on real play"]
        direction TB
        NF["Noise floor<br/><sub>3 normal sessions per game</sub>"]:::active
        P2["Regression alerts"]:::pending
        P3["Safe actions with<br/>auto-rollback"]:::pending
        P4["In-session A/B tests"]:::pending
        NF --> P2
        NF --> P3 --> P4
    end

    classDef done fill:#14532d,stroke:#22c55e,color:#ffffff
    classDef active fill:#1e3a8a,stroke:#60a5fa,color:#ffffff
    classDef blocked fill:#7f1d1d,stroke:#f87171,color:#ffffff
    classDef pending fill:#27272a,stroke:#a1a1aa,color:#ffffff
```

<sub>🟩 done · 🟦 in progress · 🟥 blocked · ⬜ planned</sub>

**In progress now**
- **W2, connection lane.** FX reads round-trip time, resends and pauses in incoming data for the game's own connections from Windows event tracing, without admin. It keeps numbers only: no addresses, ports or packet contents.
- **Noise floor.** FX learns each game's normal range from everyday play. Regression alerts, safe actions with automatic rollback, and in-session A/B tests all wait on it, so that FX only reports a change that is bigger than normal session-to-session variation.

**Blocked:** W0, the Wi-Fi self-test, needs a PC with the Wi-Fi radio on. Until it passes, Wi-Fi stays advice-only.

**Proposed, not yet approved:** a pass over the interface (a fixture gallery for screenshots, one reduced-motion switch, clearer naming, palette commands such as *Check my PC* and *Undo last change*), plus a few small features:
- a "usual" value under each report number;
- an "Expect a warm-up" note after driver updates;
- a dock that checks its own smoothness;
- a per-frame CPU-vs-GPU reading.

## Safety

FX Launcher is built to be safe to leave running:

- **No admin rights** to install or run. The one optional step that needs admin (enabling frame timing) asks Windows first and can be undone.
- **Never reads, writes or injects into games.** No memory access, no hooks, no simulated input, no packet changes. Release builds are scanned for forbidden imports before every release, and the dependency list is checked for banned crates.
- **Process access is limited.** The process list comes from a system snapshot without opening any process. PresentMon opens games only with *limited query* access, the same capture Intel PresentMon, CapFrameX and NVIDIA FrameView use, which can't read memory or control a process. This isn't a promise that any particular anti-cheat accepts it.
- **Game folders are read, not written.** The one exception is the optional WoW addon: FX writes only its own `FXLauncher` folder, only when you click Install, Update or Remove, and never overwrites a folder that isn't its own.
- **Stricter rules for anti-cheat games.** Games with anti-cheat (detected, likely or unknown) run in *Strict* mode, which skips your custom before/after commands.
- **Health-check fixes are limited** to a fixed list of current-user settings, each with an undo record.
- **Only talks to known sites** (Steam, Battle.net's version server, SteamGridDB, Wikipedia/Wikidata, GitHub for updates), over HTTPS only. Downloads are size-capped, redirects to other sites are refused, and images are checked to really be images.
- **Signed updates.** An update installs only if it carries this project's signature.
- **Strict content policy** in the app window: it loads no remote scripts.
- **Custom commands need your OK.** Before/after-launch commands you add are confirmed in a Windows dialog, and game names are stripped of shell characters before they reach them.
- **Dependencies are audited** automatically on every change and weekly.

Found a security problem? Please open a private [security advisory](https://github.com/SauzzeFeX/fx-launcher/security/advisories/new) instead of a public issue.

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

---

<p align="center">
  <sub>Made for people with too many launchers.</sub>
</p>
