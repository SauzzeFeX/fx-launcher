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
  <a href="#install">Install</a>
  &nbsp;·&nbsp;
  <a href="#development">Development</a>
</p>

---

FX Launcher puts your **Steam, Battle.net and Epic** games, plus any other app you like, in one fast library. It's small, starts quickly, and adds tools the store launchers don't have: switching between game editions, update alerts, and checks that show what's slowing your PC down.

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
      <h3>🔔 Update alerts</h3>
      Get a warning before you launch when a patch is out, so you aren't surprised by a download. It reads Battle.net's public version API and Steam's install state.
    </td>
    <td valign="top">
      <h3>🩺 PC Health Check</h3>
      Checks your graphics driver, power plan, Game Mode, memory, monitor refresh rate, background apps and storage. Each problem comes with a plain explanation, and safe problems can be fixed in one click.
    </td>
  </tr>
  <tr>
    <td valign="top">
      <h3>📈 Bottleneck check</h3>
      Watches CPU (per thread), GPU and memory while you play, then tells you what's actually limiting your frame rate.
    </td>
    <td valign="top">
      <h3>⚡ Built for speed</h3>
      Press <kbd>Ctrl</kbd>&nbsp;+&nbsp;<kbd>K</kbd> to open the command palette, launch from the system tray, set per-game launch profiles, and pick from six accent themes.
    </td>
  </tr>
  <tr>
    <td valign="top">
      <h3>🗂️ Origami dock (optional)</h3>
      A folded-paper launcher that tucks into the edge of your screen. Hover or press a shortcut to unfold your recent games, live GPU/CPU/memory stats and shortcuts. Pin the stats strip, slim it down, and pick its edge, size and colours.
    </td>
    <td valign="top">
      <h3>🖼️ Covers that stay current</h3>
      Cover art comes from Steam's current store art (seasonal covers included), SteamGridDB and Wikipedia, and covers FX picked itself are refreshed weekly. Covers you choose are never replaced.
    </td>
  </tr>
</table>

## Safety

FX Launcher is built to be safe to leave running:

- **No admin rights** to install or run. The one optional fix that needs admin (frame timing) asks Windows first and can be undone.
- **Never touches game files.** It reads install folders to find games; it doesn't write to them, inject into them, or read their memory.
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
