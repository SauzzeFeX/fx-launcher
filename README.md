# FX Launcher

One place for all your PC games: Steam, Battle.net, Epic and anything else. Includes game version switching (e.g. WoW Retail / Classic), update alerts, a PC health check and an in-game bottleneck check.

## Install

1. Open the [latest release](https://github.com/SauzzeFeX/fx-launcher/releases/latest).
2. Download **`FX Launcher_x.y.z_x64-setup.exe`** and run it. No admin rights needed.
3. Windows may show **"Windows protected your PC"**, because the installer isn't code-signed. Click **More info → Run anyway**.

## Updates

FX Launcher checks for a new version a few seconds after it starts. When one is out, it shows **Update now**: it downloads, installs and restarts by itself. You can also check from **Settings → About → Check for updates**.

Updates are signature-checked, so only builds signed by this project are installed.

## Development

Needs Node 22+ and Rust (stable).

```sh
npm install
npm run tauri dev      # run the app
npm run build          # type-check + build the UI
cd src-tauri && cargo test
```

## Releasing a new version

```sh
npm run release -- 0.2.0
```

This sets the version, commits, tags `v0.2.0` and pushes. GitHub Actions builds the signed installer and publishes the release (about 15 minutes). Installed copies then offer the update.

The build needs the repo secrets `TAURI_SIGNING_PRIVATE_KEY` and `TAURI_SIGNING_PRIVATE_KEY_PASSWORD`. Keep a backup of the key: without it, installed copies can't be updated.
