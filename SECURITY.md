# Security policy

## Supported versions

Only the latest release gets security fixes. FX Launcher offers updates itself, so please update before you report.

## Reporting a problem

Please report security problems privately. Do not open a public issue.

1. Go to <https://github.com/SauzzeFeX/fx-launcher/security/advisories/new>.
2. Say what you found, the FX Launcher version, your Windows version, and the steps to reproduce it.

This is a one-person project, so replies may take a while.

## What counts

- Anything that lets a website, a file or another program make FX Launcher run code, write outside its own folders, or install an update that isn't signed by this project.
- Anything that makes FX Launcher send data that [PRIVACY.md](PRIVACY.md) says it doesn't send.
- Anything that breaks the project's compatibility rules: reading or writing game memory, injecting code, simulating input, or writing to game folders outside FX's own WoW addon folder.

## What doesn't

- The Windows SmartScreen warning that the installer isn't code-signed. That is known and is described in the README.
- Problems that need an attacker who already has admin rights on the PC.
- Whether a particular anti-cheat accepts FX Launcher. The project makes no promise about that. See the README.

## How releases are protected

- Updates install only if they carry this project's signature.
- Release builds are scanned for forbidden Windows functions, and dependencies are checked for known advisories on every push and weekly.
- The bundled PresentMon is pinned to one version and one SHA-256 hash.
