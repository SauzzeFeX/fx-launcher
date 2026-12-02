# FX Launcher: current state

Three files:
- **CURRENT.md** (this file): live rules, user decisions, gates, the compatibility policy, and the work queue.
- **PAST.md**: how finished work was built and tested, and what reviews found.
- **FUTURE.md**: designs for gated phases and ideas that aren't approved yet.

## Status (2026-12-01)
- **Active:** nothing being built. The 2026-12-01 batch (Free up space Phases 3-4, search finds settings, speed test, PC speed check, game server status) is merged and pushed (2026-12-01).
- **Waiting on real play:** 3 usable WoW sessions at one settings group for the noise floor (frame-count version 3; WoW restarts at 0), then the WoW stutter plan below.
- **Next user action:** none required. With "Measure my games while I play" on, normal play started from FX or the dock teaches each game's normal range. Optional: one session with the Origami dock showing ("Hide in game" off) for the dock present-mode gate.
- **Waiting on the user (2026-12-01):** the hand checks in the NET, NETUI, PCS, STATUS and FIND rows. Decided 2026-11-30: Fable plan approved (after W4, in its phase order); no Wi-Fi scan hold for Strict games; the hold setting stays per PC (no network identifier); build W4 without local evidence, plus a Wi-Fi log other users can save and send.

## Rules
- Never launch games. Never write to game folders, except the WoW companion addon when the user clicks (see Compatibility policy).
- Never run the admin/group change, and never retry admin by any route. Admin happens only through a user's click (UAC).
- No "anti-cheat safe" claims.
- Get an independent (Sonnet) review per part. Commit and push to main only. No tag or release without the user's OK.
- Don't edit `src-tauri` while a game is running: the dev build (`npm run tauri dev`) restarts FX on Rust changes.
- **Integrity level:** the agent shell on this PC is elevated (High integrity), and so is a dev build started from it. Any check claiming "works without admin" must run from a medium-integrity process, or it passes falsely.
- Checks per batch, run from `src-tauri`:
  - `$env:CARGO_TARGET_DIR="target-test"; cargo test --no-default-features`
  - clippy with `--no-default-features --all-targets`
  - `npx tsc --noEmit -p .`
  - `node scripts/audit-imports.mjs`

- **Words (2026-11-30, Phase 1 item 3):** a **bottleneck check** is what FX runs on a game, from **Play & check** or in the background; a **measured session** is its result. The toggle stays **Measure my games while I play** (README and PRIVACY quote it). Dates: `formatRelative` for "how long ago", `formatWhen` for when something happened. Since 2026-12-01 (Marquee step 7): the page is **PC Health** (top tab, heading, dock action, README, PRIVACY; it was "Performance" from 2026-11-30); **PC health** is its first tab and **Check my PC** that tab's button. Debloat and Free up space are linked from the top of PC Health and link back. "PC Health" is the page and "Performance Mode" the setting; never shorten either. The Debloat and Free up space files were brought in line in 4b4b2e1 (busy texts say "A bottleneck check is running."); `commands.rs` still says "A performance check is running." at the remove-game and fix refusals.

## User decisions
**Ground rules**
- The whole roadmap is approved without approval between phases, provided each phase passes its gates.
- Stop and ask on:
  - significant architecture changes;
  - unresolved anti-cheat concerns;
  - security or privacy risks;
  - destructive changes;
  - failed gates that can't be resolved safely.
- Research features stay separate from production until shown feasible and safe.
- Every intervention records its reason, expected benefit, authorization level, measured outcome, rollback and audit trail, all visible to the user.
- FX's own resource use is a first-class constraint.

**Decisions**
- AC0 (anti-cheat compatibility) is release-blocking.
- FX automatically rolls back its own session-scoped changes on measured regressions. Persistent changes need explicit authorization.
- EcoQoS is allowed on eligible non-game processes, with strict exclusions.
- Automatic session telemetry is opt-in and low-overhead.
- Opaque user commands are off under Strict.
- 2026-12-01: FX may call Cloudflare's `/meta` with the Origin header it needs (for "Show my public address"); the library skips Epic installs marked incomplete; the speed test sits near the top of the Network tab, under Connection.
- Seek official anti-cheat guidance.
- Collective learning is a future, opt-in research direction: local schemas only, with no PII, gameplay content, paths or names.
- **Frame timing (2026-11-29):**
  - one "Enable frame timing" click adds the user to Performance Log Users (undoable);
  - live display is one small live FPS line in the FX window;
  - the report is the focus.
- **WoW companion addon (2026-11-30):**
  - FX may install its own addon folder into WoW's `Interface\AddOns` when the user clicks "Install FX addon", and read that addon's saved-variables file after the game closes;
  - the card belongs to the performance pages, not Settings: today the PC Health Check page, Sessions after C2;
  - users are alerted when the addon is missing or out of date.
- **No dedicated test sessions (2026-11-30):** users should not have to run them unless necessary. Baselines are learned from normal play.
- **PresentMon handle (2026-11-30):** PresentMon's `PROCESS_QUERY_LIMITED_INFORMATION` handle to games is accepted.
  - That access can't read memory, inject into or control a process.
  - Intel PresentMon, CapFrameX, NVIDIA FrameView and AMD OCAT use the same capture.
  - The AC0 rule is "no handle that can read, write or control a game", not "no handle at all".
  - This is not a claim that any anti-cheat accepts it.
- **Not approved:**
  - power-plan switching experiments;
  - Game Mode / HAGS A/B tests;
  - a WoW graphics preset button (skipped).
- **Work queue (2026-11-30):** the queue below is approved. The user said "go with your recommendations", so:
  - **Wi-Fi gate:** S0-3's "rerun on Wi-Fi only before any action" is replaced by the W0 self-test plus per-network proof in the field.
  - **Dropped Wi-Fi levers:**
    - media streaming mode (admin only here);
    - DSCP tagging (admin, and it rewrites the game's packet headers);
    - automatic adapter-property changes (advice only);
    - pinging the gateway during play (self-test only).
  - **Navigation:** top tabs Library / Apps / PC Health / Appearance, with search and a Settings gear (2026-12-01; the sidebar is gone). PC Health's tabs: PC health / Game sessions / Changes / Network / Game boost.
  - **Calm mode:** animations pause automatically while FX is hidden or a game it launched is running.
  - **Live display:** no live sparkline; the "one small live FPS line" decision stands.
  - **`NEXUS_*` variables:** keep the names, and add `FX_*` copies.
  - **Not approved (decide later):**
    - widening `OpenProcess` to non-game processes (background restraint, CPU-set herding);
    - every item marked optional.
  - **Wi-Fi scan hold (decided 2026-11-30):**
    - Standard games only; skipped for Strict games, and the skip is logged.
    - One setting per PC; FX never stores which network it was on.
    - Built without local evidence. Other players can save a Wi-Fi log (numbers plus the Wi-Fi adapter model and driver version; no network or game names) and send it to the developer; it shows when Wi-Fi is being logged.
    - The Fable plan in FUTURE.md is approved; it runs after W4, phase by phase.
  - **Debloat follow-ups (decided 2026-11-30):**
    - The per-game fullscreen optimizations switch is offered for Strict anti-cheat games too.
    - "Optimizations for windowed games": show the state read-only with a "Show me" link to Settings, no FX switch. Built after the user's hand check (DB2 row).
    - The installer offers "install for all users" (NSIS `both`). Whole-PC changes (Debloat admin items, admin startup entries, frame timing) work only when FX runs from Program Files; a per-user install shows them locked with an explanation. Accepted downside: per-machine updates ask for permission every time.
  - **Free up space wording (2026-11-30):** temp files older than a week are safe (Windows does the same; files in use are skipped). Shader cache is safe, but games stutter while it rebuilds; it grows back; never in "clean all". Turning hibernation off frees the file but loses Hibernate and Fast Startup; one-click undo; laptops care more.
- **Network, speed checks, search, game status (2026-12-01):** the user approved the plans in FUTURE.md ("Network, speed checks, search and game status") with every recommended default: Cloudflare only; Standard about 2 GB / Light about 150 MB; newest 50 results per kind; a 1 GB self-deleting temp file (`%LOCALAPPDATA%` on C:, drive root elsewhere); the PC speed check is a section on PC health; memory bandwidth and GPU link width yes, GPU render test no; store the server's site code (in PRIVACY.md); provider name optional with a trace-only fallback; Riot's unofficial JSON labelled; Xbox and PSN later; status polling off by default behind one switch; in-app toasts only; a Servers tab in PC Health plus a dot on library cards. The mockup's extras are in: History "Pattern" insights, the SQM hint, the Standard / Light toggle. **Override:** WoW realm status uses an opt-in Battle.net developer key the user enters, with a step-by-step, linked walkthrough ("make it monkey proof"). Order: SP Phases 3 and 4 first.
- **Speed test: M-Lab as a second server (2026-12-02):** the user chose "Picker, remembered": a Cloudflare / M-Lab choice beside Standard / Light, remembered; a Cloudflare refusal offers "Use M-Lab instead"; the first M-Lab test asks a one-time consent (M-Lab publishes each test's IP address, date and time). The plan in FUTURE.md is approved with that picker. The one live M-Lab run is the user's. **First live runs (2026-12-02, from FX, at the user's request):** M-Lab Standard completed end to end on a 1 Gbps cable link: 886 Mbps down (1 connection), 586 Mbps up, lowest ping 4.0 ms, busy-line lag +7 ms (11 ms while downloading), site IAD, 1.59 GB in 18 s, about 25 s from Agree to Done. The consent panel showed before it; the download part settled within 5% and ended at 8 s. Then Cloudflare Light was still refused: 403 on its first download, no Retry-After, nothing saved, and "Use M-Lab instead" was offered.
- **Speed test: Cloudflare removed (2026-12-02):** after the research (Cloudflare's server refuses FX with 403; getting past that would mean evading the refusal), the user wrote "if cloudfare will never work then remove it" (the message was cut off). The speed test is M-Lab only: no server picker, no "Use M-Lab instead"; M-Lab consent is checked before every test. Results saved from Cloudflare still read, show, compare and export. "Show my public address" still asks Cloudflare (`/meta` with its Origin header): unchanged, the user's call.
- **Innovation:** the user wants FX ahead of its time. Look for innovative ideas while working and present them when the queue is done.

## Work queue (approved 2026-11-30)
Statuses: `pending` · `active` · `done` · `blocked`. Work top to bottom. Each item gets tests, a review, a note here and a commit.

| # | Item | Status | Notes |
|---|---|---|---|
| H0 | Docs split into CURRENT / PAST / FUTURE | done | |
| C1 | GUI foundations: shared Toggle/Section/Collapsible/Select, motion and type tokens, focus ring, dead code (grep each before deleting), stale copy, `FX_*` env copies | done | See PAST.md |
| A1 | PresentMon latency, animation-error and frame-type columns; normal range for latency; label sessions with driver frame generation | done | See PAST.md |
| A3 | Warm-up tag after a driver or game-build change; within-session drift | done | See PAST.md |
| W1 | Wi-Fi passive sensing (signal, resends, background scans) on the timeline and in the black box; a measured Wi-Fi check replaces the `health.rs` tip | done | See PAST.md. Live readings still unverified: W0 ran the radio, but this PC plays over Ethernet, so no game traffic has gone over Wi-Fi |
| C2 | Navigation split (Health / Sessions / Changes / Network); report details behind "Details" | done | See PAST.md. Not checked by eye (no screenshots here) |
| A2 | Change ledger: driver, Windows build, game build, settings and addon-count changes registered and judged in "Did it help?" | done | See PAST.md |
| A7 | Overlay and interferer inventory per session (process list, overlay settings) | done | See PAST.md. The user OK'd reading overlay settings (2026-11-30), but they can't be read reliably or safely: Discord keeps its overlay switch beside login tokens, which FX never reads, and the others change format between versions. Running processes stay the signal. Swap-chain heuristic only after a real capture shows it works |
| C3 | Accessibility and states: dialog focus, keyboard Play, toast live region, inline disabled reasons, contrast, delete confirmations, error/empty states | done | See PAST.md. Not checked by eye in the running app |
| C4 | Motion: calm mode, collapsibles, apply → measure → verdict → undo rail, chart draw-in | done | See PAST.md. Not checked by eye; calm mode's focus signal untested in the real window |
| A4 | Stutter labels in the black box | done | Display only, synthetic tests. Labels come from counters: the kernel trace is denied without admin (G0 below), so it is off the table unless that changes |
| A5 | Workload regimes | done | See PAST.md. Shadow only; shows after 5 new sessions |
| A6 | Smoothness budget | done | See PAST.md. Display only |
| W0 | Wi-Fi self-test: non-admin scan hold set/readback, revert on handle close, scans stop | done | Passed at medium integrity, 2026-11-30. See PAST.md |
| W2 | Stall/RTT lane | done | See PAST.md. TCP/IP events only (Kernel-Network needs admin). Shows round trip, longest wait for game data and resends; display only. Not yet seen in a real game session |
| W3 | Per-network shadow analysis (scans vs stalls) | built; evidence gate unmet | See PAST.md. Each report stores, unseen, how many Wi-Fi searches fell inside waits for game data versus how much of the session such waits covered. Per PC, not per network: telling networks apart needs a network identifier, which FX doesn't read (open question for the user). Evidence needs real play over Wi-Fi |
| W4 | Non-admin background-scan hold with rollback triggers and kill switch, off by default | done | Standard games only. Built without local evidence and not verified live here (Ethernet); **Save Wi-Fi log** collects evidence from players. See PAST.md |
| W5 | Network judge | blocked | After W4 |
| D1 | Origami dock animations: launch fly-away doesn't play, hover isn't smooth; everything at 60 fps or more | done | See PAST.md. The cause was FX's Performance Mode being on (by design it cuts the animations); turn it off for the full fly-away and hover. Frame-loop costs fixed; not measured by eye here |
| P0 | Fable plan Phase 0: fixture gallery and by-eye checklist | done | See PAST.md and "By-eye checklist" below. The checklist needs about 10 minutes of the user's time in the real window |
| P1 | Fable plan Phase 1: cleanup (FUTURE.md items 3-7) | done | See PAST.md. Sonnet review: 1 bug and 6 minors fixed; leftovers under Open issues |
| P3a | Fable plan Phase 3 item 11: per-frame CPU vs GPU shares in Details | done | See PAST.md. Thresholds (25% idle, 25% in Present) are first guesses, not yet checked against real play |
| P3b | Fable plan Phase 3 item 12: apps that go with worse sessions, on each game's normal range | done | See PAST.md. Needs weeks of play (5 sessions with and 5 without an app) before any line shows |
| P2 | Fable plan Phase 2: latency tile and "usually" lines, live warm-up line, dock self-check (FUTURE.md items 8-10) | done | See PAST.md. Item 9's hint before Play waits on the user. Dock self-check: by eye only (checklist item 11) |
| Z | Present innovation ideas found along the way | done | Presented 2026-11-30; see "Ideas found along the way" |
| DB | Debloat toolset: Windows settings (ads, privacy, AI, background), startup programs, per-user app removal, "What we skip" list | done | See PAST.md. Approved 2026-11-30. **Tested by the user in the running app (2026-11-30):** it works, including an admin change through the Windows prompt and app removal. Deferred items are in FUTURE.md |
| DB2 | Rest of Debloat (Fable plan 2026-11-30): admin-gap design documented (gate before the next tag); startup-on asks for admin only when needed; per-game fullscreen optimizations off; windowed-games switch read-only after a hand check; background apps skipped | done except the windowed-games row (waiting on the user's hand check) | Asked 2026-11-30: Fable plans, then build. Built 2026-11-30 (3b3ae28) |
| AG | Admin gate: whole-PC changes only when FX runs from Program Files; installer offers install for all users | done | Built 2026-11-30 (FUTURE.md, "Admin gate"). Release-build hand check under Open issues |
| SP | Free up space: show what takes space, clean safe junk (no-admin first, then admin items behind one prompt), old unplayed games by size (uninstall through their launcher; FX never deletes game files), a visual disk map like WinDirStat/WizTree but nicer | in progress | Approved 2026-11-30. Research and Fable plan done (FUTURE.md, "Free up space (SP): plan"). All recommended defaults accepted by the user 2026-11-30 (decisions 1-9, 11). Building phase by phase. Phase 1 (Clean up, no admin) done 2026-11-30: d4375e0, fe45d7e, 253e2d3; see PAST.md. Hand checks still owed: a release-build temp clean against Explorer; the page by eye in the real app. Phase 2 (disk map) done 2026-11-30: 261c58a, eaf5e86, 53dbdf7, a52ad71, 62f5115, 4b4b2e1 (Performance-page wording); see PAST.md. Hand check owed: map C: in the real app by eye (scan, zoom in and out by mouse and keyboard, Stop mid-scan, Map again). Phases 3 (Games) and 4 (admin items): see rows SP3 and SP4. |
| SP3 | Free up space Phase 3: Games tab (sizes, last played, uninstall through the launcher) | done | 2026-12-01, see PAST.md. Hand checks owed: `steam://uninstall` shows Steam's confirm and removes nothing by itself; a real Epic `.item` has InstallSize; "Open Epic Games" starts no game; sizing time at medium integrity on big non-Steam folders; uninstall-list sizes for GOG/Ubisoft look sensible |
| SP4 | Free up space Phase 4: admin items behind one prompt (`--fx-space`) | done (built against fakes) | 2026-12-01, see PAST.md. Owed to the user: one real run from a Program Files install (one prompt for DISM, Delivery Optimization, hibernation off, then the undo); hibernation hidden on a laptop; Delivery Optimization size readable at medium integrity; a per-user install shows the items locked; the Disk Cleanup spike (StateFlags left behind? per-user handlers? a window? time?), then set `CLEANMGR_READY = true` |
| NET | Speed test engine and Your connection backend | done: M-Lab only; Standard ran live end to end (2026-12-02); Cloudflare removed (2026-12-02) | 2026-12-01, see PAST.md. Cloudflare refused every live run (403) and was taken out of the speed test; see Open issues. Hand checks owed (normal FX build, medium integrity): (1) per phase `ifBytes` within about 5% of `bytes × 1.045` on a quiet line; (2) Standard, then another speed test in a browser: numbers close; (3) Stop in each phase: stops within about 0.2 s, "Stopped. Nothing was saved.", no history row, 60 s cooldown; (4) start a game during upload: stops, saves nothing; (5) set the connection metered in Windows: Light suggested (set it back); (6) router, provider and DNS times appear with no admin prompt; (7) public info on an IPv6 line fills both addresses; (8) on a badly queued line, a high busy-line lag and the SQM hint |
| NETUI | Speed test and Your connection UI (the mockup) | done (first live run on M-Lab, 2026-12-02, see NET) | 2026-12-01, see PAST.md. Hand checks owed (real app; a few at medium integrity): (1) a Standard run moves through the phases and ends on "Done / This test" with no flash of the old result; (2) Stop partway: the reason shows; (3) Run again in the cooldown: Start disabled, countdown ticks each second; (4) start a game: Start disabled with the reason; (5) on a metered connection Light is listed first and chosen; (6) Show, then Hide, the public address; restart FX: gone, never written to disk; (7) router and provider times run only on click; (8) save one and save all as JSON; delete one, leave the tab, come back: still gone; (9) reopen more than 10 minutes after a test: "Last test, ..."; (10) motion off and calm mode: dial and graph stay still |
| PCS | PC speed check (disk, processor, memory bandwidth, GPU link) | done | 2026-12-01, see PAST.md. Hand checks owed (medium integrity): (1) a full run finishes and shows under "Earlier checks"; (2) `fx-speed-check.tmp` gone afterwards from `%LOCALAPPDATA%\com.fxlauncher.app` and game-drive roots; (3) kill FX mid-disk-test: file gone, or swept on next Start; (4) C: reads in the same class as a known disk tool (lower is expected); (5) a non-C: game drive is tested or skipped with the admin reason; (6) drive class (NVMe/SATA/HDD) right; (7) memory channels, MT/s, XMP and GPU lane findings right for known hardware; (8) a GPU behind a PCIe bridge may report the bridge's link; (9) start a game or bottleneck check with the page open: Start disables within about 5 s, a running check stops; (10) CPU thresholds on stock chips (laptop sustained limit, desktop at rated speed); (11) the 5 s preflight refresh doesn't keep a sleeping hard drive awake |
| STATUS | Game server status: Servers tab, library dot, opt-in Battle.net key | done (WoW realms unverified) | 2026-12-01, see PAST.md. Hand checks owed: (1) create a Battle.net client by the card's steps exactly: Redirect URIs can stay empty, the Service URL wording matches, the authenticator link is the right page; (2) Test key in each region: "Key works. N realms found in <region>." stays visible after the card folds; classic flavours list realms; (3) star a realm: WoW row and dot fill in; Remove key: they go and don't come back on the next poll; (4) a Strict game running: tab says paused, Show realms and Test key refuse with the reason; (5) medium integrity: key survives a restart (DPAPI) and Valve pings return times; (6) note the "Reached N of M relay sites" ratio on a normal network; routinely under half means the threshold needs changing; (7) dot looks right on Index cards and the Reel hero; (8) a favourite's change gives one in-app toast, no OS notification |
| FIND | Search finds settings and tools | done | 2026-12-01, see PAST.md. Hand checks owed (real app): (1) Ctrl+K "performance mode", Enter: Appearance opens, switch centred, focused, flashes about 1.5 s; (2) same with Performance Mode on: still outline, no smooth scroll; (3) after Check my PC, "game mode": the "Looking good" group opens and the card flashes; (4) without a check, "mouse acceleration": toast "This shows after Check my PC, on the PC health tab."; (5) steps 3-4 for "graphics driver", "memory integrity", "refresh rate" (no fixture has them); (6) first Debloat visit via "copilot" lands on AI features after the scan, no early toast; Free up space via "hibernation" waits while the spinner shows; (7) Debloat and Free up space reopen on the last tab; (8) "settings" shows only Open Settings; (9) "wifi", "speed test", "my ip" land on their Network sections (all four Network targets pass the gallery's findcheck) |

## By-eye checklist (Phase 0, for the user)
The fixture gallery shows every page and state, but only the real window shows these. About 10 minutes, no game needed except item 4.
1. **Window look:** the main window is frosted (Mica/blur), not flat black. The title bar drags; minimise, maximise and close work.
2. **Real covers and icons** load in the library and the dock (the gallery shows invented art for six games, served by Vite, not the real cover cache).
3. **Focus return:** open and close a dialog (Add app, a delete confirmation) with the keyboard; focus lands back on the button that opened it.
4. **Dock, Performance Mode off:** hover across the covers is smooth; Play shows the full fly-away and the dock closes. Pinned (pin icon), it stays open after a launch.
5. **Calm mode:** with a game running, switch away from FX; its animations stop, and they resume without a jump when you come back.
6. **Two monitors or different scaling:** move the main window across; text stays sharp. Open the dock on each monitor; it sits top-centre.
7. **Tray and hotkey:** the tray menu works and the hotkey opens the dock.
8. **Drag an .exe** onto the window; it is added.
9. **Debloat page** opens and scans this PC (the gallery covers its pages with invented data since 2026-12-01; this checks the real scan). Checked by the user 2026-11-30.
10. **Palette (Ctrl+K), Phase 1:** "Check my PC" opens PC health and runs the check; "Undo last change" names the change and undoes it; after a fix, the toast's "See in Changes" opens Changes.
11. **Dock self-check, Phase 2, Performance Mode off, no game running:** open and close the dock a few times; on a normal PC it keeps its paper texture and card sheen. It turns plain only after two slow animations in a row, and then stays plain (saved as `fx-dock-lite` in the dock window's local storage; there is no switch back yet).

**Gallery** (never in a release build; `vite build --mode demo` builds it alone as the public web demo, https://sauzzefex.github.io/fx-launcher/, published by `.github/workflows/pages.yml` on pushes that touch `src/`): with `npm run tauri dev` running, open `http://localhost:1420/gallery.html?state=healthy&view=optimizer&tab=sessions` (states: empty, healthy, learning, worse, live, errors; see the header of `src/dev/gallery.tsx`). Screenshots: `node scripts/gallery-shots.mjs <folder>`; `--check` only checks that every page renders with nothing unmocked.

**What the gallery showed (2026-11-30)** is fixed in Phase 1 (see PAST.md). Still true: the gallery shows each error toast twice; that is React's dev-only double run, so check a release build before de-duplicating.

## Ideas found along the way
Approved 2026-11-30 as the Fable plan (FUTURE.md). Built: per-frame split (item 11, as a display-only reading, not a verdict), warm-up live line (item 9; the hint before Play waits on the user), apps that go with worse sessions (item 12), dock self-check (item 10), latency tile (item 8). Moments labelled by the game is Phase 4 (needs the user's OK for the addon Lua). The original notes:
- **Per-frame CPU vs GPU verdict.** PresentMon 2.6 already gives `MsCPUBusy` and `MsCPUWait` for every frame (seen in real output, 2026-11-30). Next to `MsGPUBusy`, that names the limit frame by frame, from the game's own frames, instead of from whole-PC load counters. Could make the bottleneck verdict sharper and per-moment (e.g. "graphics-limited in town, processor-limited in raids").
- **"Expect a warm-up" before play.** A3 detects a driver update only after the session. The same fingerprint check at launch could tell the player before they queue for a raid: "Graphics driver updated: the first session will stutter while shaders rebuild; a few minutes somewhere quiet first helps." Cheap, uses data FX already has.
- **Moments labelled by the game, not by load.** A5's kinds (graphics-busy, processor-busy) come from load, which follows the frame rate, so they're partly circular. Two fixes: the per-frame CPU/GPU split above, or the FX WoW addon writing the zone type (city, raid, open world) with a timestamp. The addon route needs the user's OK to change its Lua.
- **Which apps go with worse sessions.** A7 records what runs beside each game. Over many sessions FX could say "sessions with X running had about twice the hitches" (worded as a pattern, not a cause), using A6's hitch counts.
- **The dock checks its own smoothness.** The dock's frame loop already times every frame. If a PC can't hold 60 fps, it could drop its costliest touches (paper texture blend, sheen) by itself, instead of the user having to find Performance Mode.
- **Latency without watching input.** `MsPCLatency` comes from the game's own Reflex markers (WoW has a low-latency setting), so FX can show latency without tracking keyboard or mouse at all. Click-to-photon needs input tracking, which FX keeps off.
- **GUI/UX, second round (2026-11-30, not in the Fable plan yet):**
  - **"Was that freeze my PC or the connection?"** W2 now knows when the game waited for data. On the timeline and in the black box, mark hitches that fell inside a wait for game data apart from frame-only hitches. Players usually blame their PC; this tells them when it was the connection or server instead. Display only, worded as "happened during", not "caused by".
  - **"What FX can see on this PC" card.** One plain checklist in Health: frame timing (on), game connection (on), Wi-Fi readings (not on Wi-Fi), kernel trace (needs admin; not needed). It turns hidden permission states into something a player can read, which matters across very different PCs. Each line says what it adds and how to turn it on, if it can be.
  - **A connection line on the live card.** One quiet line while a game runs, for example "Connection steady · 42 ms", that changes only on a real wait. No graph, so it keeps the "one small live line" decision.
- **Found during Phases 2-3 (2026-11-30, not approved):**
  - **Dock plain-look reset.** The self-check's plain look is for good. A "Try the full look again" line in Settings, or a quiet re-check after a few weeks, would undo a trip caused by a one-off slow moment.
  - **Even chart time ticks.** The session charts label 0, 2, 5, 7, 10 min (rounded fifths). Ticks on whole steps (0, 2, 4, 6, 8, 10) read faster.
  - **Frame-split per moment.** Item 11's shares are per session. Per stutter moment in the black box ("the card waited on the game during this hitch") would tie them to what the player felt. Display only.

## Roadmap phases and gates
| Phase | Content | Status |
|---|---|---|
| AC0 | Handle-free process list, compatibility policy, binary/source/crate audit | Done |
| G0 + S0 | Gates (below) | Mostly done; the noise floor and the dock present-mode check wait on real play |
| P1 | Telemetry core, intervention log, PresentMon extras, Windows counters, retention, FX self-cost, opt-in-ready schema | Passive parts done (PAST.md: P1) |
| P2 | Stutter black box; network ETW lane; change-point regression alerts | Black box done (passive, unverified live). ETW lane is W2. Alerts gated on the noise floor |
| P3 | Action registry with locks + FX cost governor; EcoQoS on non-game processes; upload shaping | Waits on the noise floor; its actions don't target WoW's measured cause (PAST.md: P3 and the measured cause) |
| P4 | Sequential A/B experiments in sessions | Gated on the noise floor (FUTURE.md) |
| P5 | Thompson sampling over validated actions; preference learning | After P4 |
| Research | Game-state recognition without capture, Windows ML/NPU, digital twins, post-session CV, fleet data | Not scheduled |

**Gates** (approved 2026-11-30; details in PAST.md: Gate runs)
- **G0 noise floor:** built, learned from normal play. 3 usable sessions per game at the same settings, frame-count version 3.
- **G0 dock and present mode:** waits on one session with the dock showing.
- **G0 sysinfo access rights:** resolved; sysinfo removed.
- **G0 non-admin kernel trace:** no. Rechecked at medium integrity 2026-11-30: "NT Kernel Logger" (dpc, cswitch) is denied even with Performance Log Users (the earlier pass was from the elevated shell). FX doesn't need it: DPC time comes from the PDH counter. PresentMon, which frame timing rests on, works at medium integrity (5 s capture, 563 frames, exit 0).
- **G0 DxTimingCaptureLibrary on other processes:** open research question.
- **G0 PresentMon overhead:** passed in practice (1.3–1.5% CPU, debug build). A release-build figure is still to come.
- **G0 GPU-limited threshold** (MsGPUBusy ≥ 0.9 × frame time): first guess, shown only.
- **S0-1 live ETW session as Performance Log Users:** corrected 2026-11-30. The first pass ran from the elevated shell. At medium integrity, TCP/IP works (file and real-time); Kernel-Network is denied.
- **S0-2 QoS throttle + DSCP:** passed (admin shell).
- **S0-3 media streaming mode:** inconclusive. Replaced by W0 plus field proof (user decision above). The "on" arm may have applied only the background-scan half: media streaming mode needs admin here, and the run's integrity level wasn't recorded.
- **S0-4 network event overhead:** superseded by the W2 retest with FX's real consumer at medium integrity: system busy 20.4% off vs 20.8% on across 8 runs of 8-second fast downloads, 7–12 thousand events a second, 0 lost.

## WoW stutter plan (user's own steps, proposed 2026-11-30)
One change at a time, each for 2 sessions of ~10 minutes on the same route (Silvermoon flying), launched from FX with measuring on. Judge on frames over 50 ms and the 1% low, not average FPS. FX now registers driver, Windows, game, settings and addon changes itself (A2) and judges them under Changes > "Did it help?".
1. **Preload and streaming settings:** `worldPreloadNonCritical`, `worldPreloadHighResTextures`, `preloadStreamingDistObject/Terrain` and `preloadLoadingDistObject/Terrain` are all 0 here (likely from a tweak guide). Reset them to defaults with `C_CVar.SetCVar(k, C_CVar.GetCVarDefault(k))`. To undo, set them all back to 0.
2. **Addons:** off, on, off, on (WoW's "Disable all", then turn FXLauncher back on). Clearly fewer hitches with addons off → halve the addon list until the culprit is found.
3. **Background apps:** close memory-heavy ones (hard faults spike to 30–50/s system-wide at stutter moments).
4. **Smaller tests:** an FPS cap a little below the average (pacing), DX11 vs DX12, free the SSD below ~85% full.
5. **Memory:** 2 × 32 GB G.Skill F4-3600C18 runs at 2666 (DOCP off) on a TUF X570-Plus, BIOS 4408 (2022), with a 5800X3D.
   - Order: BIOS update, then DOCP, then a memory stability test. If unstable, try 3200 or looser timings.
   - The X3D cache makes this a smaller gain than on most CPUs.
   - The event log has no WHEA errors and no bugchecks; Kernel-Power 41 on 2026-07-25 and 2026-10-26.
   - The user doesn't remember why it is at 2666.
6. **Then:** 3 sessions at the final setup so FX learns the normal range.

## Compatibility policy (AC0, 2026-11-30)
Release-blocking. FX never:
- reads or writes game memory;
- injects code;
- hooks graphics or input, or simulates input;
- touches game files or packets;
- interferes with anti-cheat.

Passing these checks shows observed compatibility only; it is not proof that an account can't be banned.

**Passive monitoring** (always allowed)
- Process snapshots from `NtQuerySystemInformation` (`procs.rs`; no process handles are opened).
- System counters.
- PresentMon ETW, which opens games only with `PROCESS_QUERY_LIMITED_INFORMATION` (accepted by the user).
- File size and modified time of the game's running programs (path from the process snapshot), to notice game updates. The file isn't opened, and only the file name is kept. Same kind of read as the install-folder scan.

**Authorized interventions**
- Session-scoped, reversible system settings the user turned on (power plan via `optimize_on_launch`).
- Persistent changes need explicit authorization (health fixes, each undoable).
- Per-game fullscreen optimizations off (`gameflags.rs`, Launch Profile): the user's own `AppCompatFlags\Layers` value for the game's exe, the same as the Properties box. Never the game's files. Undo puts back the exact value, or takes out only FX's flag if something else was added since. Not verified by hand.

**Per-game policy** (`compat.rs`)
- **Strict** when anti-cheat is:
  - detected;
  - possible (Steam → VAC, Battle.net → Blizzard);
  - unknown (no install folder, or the folder scan hit a limit or an unreadable folder).
- Strict skips the user's opaque before/after commands and shows "Commands off". The power plan switch still applies.
- **Standard** is for apps and games with no anti-cheat files found. The UI says that isn't a guarantee.

**Guard** (`scripts/audit-imports.mjs`)
- Fails on:
  - forbidden imports or names in release binaries: memory access, injection, module enumeration incl. Toolhelp, hooks, input simulation, debugging, thread suspend/context, `Zw*` aliases;
  - forbidden calls in FX's source and `tauri.conf.json`;
  - banned crates in `Cargo.lock` (sysinfo, input simulation, injection, hooking, memory access), so a dependency update can't quietly bring one back.
- CI runs the source and crate checks on every audit, and the binary check before every release.
- It doesn't check `OpenProcess` in binaries; FX's own source is checked for it.

**`SendInput` (allowed, but FX never reaches it)**
- tao presses Alt (`force_window_active`) from `set_focus` and when creating a fullscreen window. So:
  - FX uses `win::focus` (SetForegroundWindow only);
  - the capability no longer allows `setFocus`;
  - fullscreen is banned in source and config.
- muda's predefined Edit items send Ctrl+keys; FX doesn't use them.
- PresentMon only presses keys with `--scroll_ind`/`--hotkey`, which FX never passes. It opens games with `PROCESS_QUERY_LIMITED_INFORMATION` (from reading its source, not checked by the script).
- Checked against tao 0.37.3, muda 0.20.0, PresentMon 2.6.0.
- `sysinfo` was removed (it opened processes with `PROCESS_VM_READ` and enumerated modules).

**Review (Sonnet)**
- Fixed:
  - the release workflow wasn't running the binary check;
  - `SendInput` source rule;
  - incomplete scans now Strict;
  - depth 6 and more markers;
  - mapped-drive games fall back to name matching;
  - snapshot failures end a session after ~5 min;
  - chip renamed.
- Not changed:
  - failed path lookups stay cached per process (low);
  - FX can no longer pull itself in front of a fullscreen game (by design).

**WoW companion addon** (user decision 2026-11-30): the one exception to "never touches game files".
- **Writes:** only `<edition>\Interface\AddOns\FXLauncher\` (`FXLauncher.toc`, `FXLauncher.lua`), only when the user clicks Install/Update/Remove. Each is logged in "What FX changed" (Persistent, Click).
- **Never overwrites:** it never overwrites or deletes a folder of that name that isn't its own (no `X-FX-Launcher` line in the .toc). Remove deletes only its two files.
- **Reads, at the end of a WoW session** (size-capped, parsed as untrusted text):
  - `<edition>\WTF\Account\*\SavedVariables\FXLauncher.lua`;
  - `<edition>\WTF\Config.wtf`, as an allowlist of performance settings, never account or realm names.
- Account folder names are never stored or shown.
- **The addon itself:** it runs inside WoW's own addon sandbox, uses only Blizzard's public `C_AddOnProfiler`, changes no settings or CVars, and only counts frames during play. FX never talks to the running game.

**Still to do:** official compatibility guidance from Riot, Easy Anti-Cheat, BattlEye, Activision and Blizzard. No game was launched to test.

## Open issues
- **Hand check (user): Battle.net launch.** Play Diablo IV from FX: it should start without pressing Play in Battle.net, show Running for the whole session and record playtime. Overwatch takes the same route and is also untested.
- **Security:**
  - the SteamGridDB key is stored in plain text (low value);
  - the installer is not Authenticode-signed;
  - turn on 2FA and protect `v*` tags on GitHub;
  - Debloat's admin step starts FX's own exe elevated, and FX installs per user, so a program already running as the user could replace the exe before the Windows prompt (the prompt then runs that program). Frame timing's admin step has the same exposure: it elevates Windows PowerShell, but the per-user FX exe writes the script. Rechecked 2026-11-30: elevating Windows tools instead of FX ("option 1") doesn't close it, since a swapped FX would hand them different commands, and it would drop the helper's checks (ids only, rebuilt from the catalog, backups checked). A signature check doesn't close it either (the file can change after the check). The only real fix: admin changes only when FX runs from a folder the user can't write (Program Files), keeping the current helper. **Gated 2026-11-30:** release builds make whole-PC changes only when FX runs from Program Files (FUTURE.md, "Admin gate"; installer now `both`). v0.1.0 and v0.1.1 are public, and neither has an admin step (checked 2026-11-30). Unconfirmed: whether an existing per-user install stays per-user when updated under `both`.
- **Not verified by hand:**
  - the admin gate in a release build: a per-user install shows whole-PC items locked with the explanation and the helper refuses; an all-users install (Program Files) makes them after one Windows prompt;
  - the fullscreen optimizations switch in the Launch Profile (that the game's Properties box shows it ticked, and that Undo clears it);
  - dock focus behaviour;
  - multi-monitor DPI;
  - live launch from the dock;
  - the pinned-dock hover fix;
  - the stutter black box with real stutters.
- **Phase 3 leftovers (2026-11-30):** the frame-timing shares (item 11) are checked by unit tests and the gallery only. Their 25% thresholds and live values are unchecked against real games; look at a few WoW sessions before trusting them. The app-pattern lines (item 12) are proven by unit tests and a fixture only; no real data has enough sessions yet.
- **Phase 2 leftovers (2026-11-30):**
  - The dock's plain look is for good, as planned, with no way back except clearing `fx-dock-lite`. Raise at completion: a reset in Settings, or re-checking after a while.
  - "Usually" lines compare a report with the game's normal range now, not as it was when the report was made.
  - A report with five tiles shows 3 + 2 at medium widths.
- **Phase 1 leftovers (2026-11-30):**
  - The palette's "Undo last change" covers Windows fixes, per-game boost and per-game fullscreen optimizations. A new per-game change kind must be added to `canUndoHere` in `Search.tsx` (the palette merged into search on 2026-12-01), or the entry hides when it is the newest change.
  - On the PC page, the optimizer settings and compatibility loads still report failures only as toasts.
  - The page is "PC Health" now, in every file (see Words at the top).
- **Only games started from FX or the dock are measured.** A watcher for games started elsewhere would be new scope.
- **Found 2026-12-01 (Free up space Phases 3-4):**
  - Frame timing's elevated PowerShell script doesn't restrict `PSModulePath` like the Debloat and Free up space helpers now do. Not changed: it is the group-change path, which can't be tested here.
- **Found 2026-12-01 (speed test, PC speed check, game status):**
  - **Cloudflare refused FX's speed test (user's call).** The one live Light run stopped at its first download request (15 MB, 1 connection) with 403, before any probing. Plain `curl` probes with FX's User-Agent then got 200 up to 50 MB and 403 from 100 MB up; uploads up to 40 MB and pings got 200. Cloudflare's own browser client (MIT, github.com/cloudflare/speedtest) asks for up to 250 MB per request with no special headers, so Cloudflare may treat requests from outside its own page differently, but that isn't proven: the refused 15 MB is within what `curl` got through, so a temporary refusal of this address or a difference in FX's own request fits too. Making FX look like Cloudflare's page would be evading the refusal, so it wasn't tried. FX did what the plan says: stopped at the first 403, no retry, "The test server said no. Try later." Development exceeded the one-run rule: four live starts plus about 130 MB of upload and tens of MB of download probes, so this address may be refused for a while. Options for the user: another server (M-Lab ndt7: needs a WebSocket crate and its own consent text), asking Cloudflare, shipping as is with the refusal text, or first (no Cloudflare traffic) capturing FX's exact request against the local stand-in and comparing it with the `curl` command that passed. No further live run from the agent shell; one later run on the user's own PC is a hand check. **Request comparison (2026-12-01, read from code and `curl -V`, no traffic):** the same request line, `Host`, `User-Agent` and `Accept: */*`, no `Accept-Encoding`, both HTTP/1.1 (FX's reqwest has no http2 feature; this curl has no HTTP/2). The one difference left is the TLS library: FX uses rustls, curl uses Windows' Schannel, and Cloudflare can tell TLS clients apart. That, or a temporary refusal after the earlier live starts, are the two candidates; neither is proven. **Default until the user decides (user unsure, 2026-12-01):** ship as is with the refusal text, and the user tries one test from FX in a few days. If it still says no, the choice is M-Lab (made for outside apps, but publishes each test's IP address in its open data, so it needs its own consent text) or asking Cloudflare. Switching FX to Windows' TLS just to get past the refusal would count as evading it. `/meta` also needs an Origin header (in the approved plan); not called again from the agent shell. **New evidence (2026-12-01, the user's own run from FX):** it connected, pinged and downloaded on 1 connection for several seconds (scale up to about 1,295 Mbps) before the refusal. A block of this address or of FX's TLS would refuse the first request, so those two candidates are now unlikely; a volume or request-rate limit fits. For comparison, Standard asks for up to 1.95 GB in 50 MB requests, with a loaded ping every 250 ms. Cloudflare's own client (README defaults) asks for about 1 GB down and 0.3 GB up at most, with loaded pings every 400 ms and at most 20. Also simulated: with 50 MB requests on one connection near 1 Gbps, the gap between requests makes dips about every 0.4 s. These can keep the ±5% rule from settling, so a fast line runs a phase to its cap. Refusals now record the code, the request and Retry-After (message and dev log), which tells a rate limit (429) from a block (403). The 50 MB request cap came from the earlier probes and may be the same limit rather than a size rule. **Options for the user:** make Standard about as heavy as Cloudflare's own client (fewer bytes, slower loaded pings); keep what was measured when a refusal comes mid-run; add a second server (M-Lab: publishes each test's IP address, so it needs consent text). No server can promise never to refuse. **Decided (2026-12-01): lighter + keep partial, done.** Standard is now 250 / 700 / 300 MB (1.25 GB at most), loaded pings every 400 ms with at most 20 per part, and a refusal after the first download keeps what was measured. Next evidence: the user's next Standard run; if it is still refused, the code (403 or 429) decides between a second server and asking Cloudflare. **Still refused (2026-12-02, the user's run from FX):** 403 on a download during the first part (1 connection), so the run stopped with nothing saved. The lighter plan didn't help, and 403 is a refusal, not a rate limit (429). The earlier explanation that the old Standard plan was too heavy was wrong. **Decided (2026-12-02): add M-Lab as a second server.** Its plan (consent first, since M-Lab publishes each test's IP address; one connection, time-bound tests; lag from the server's TCP figures) needs the user's approval before any code. **Outcome (2026-12-02):** M-Lab is built and its first live Standard run completed (see the Speed test bullet above); Cloudflare Light was refused again (403, first download, no Retry-After). Cloudflare stayed as a choice with its refusal text and a "Use M-Lab instead" button until it was removed later that day (see the decision above); its old results still show.
  - Speed test: IPv6-only lines are refused as "no internet" (route lookup and address choice use IPv4); `/meta` isn't pinned to v4 or v6, so provider and city may describe the IPv6 path; Wi-Fi band isn't read (`wifiBand` always null, page shows "band unknown"); the 50 ms SQM threshold is a first guess; on fast lines Light's caps end each direction early with "at least" figures; an upload refused with a Retry-After keeps the download and shows the wait in its text, but only the usual 60 s cooldown applies (pre-existing, found in review 2026-12-02; a download or locate refusal does honour it); the old `speed:server` setting row stays in existing databases, unread.
  - Speed test page: an old "stopped" message (e.g. a refusal) still shows when the tab is reopened, until the next run (the status has no timestamp to age it out); above 50 Mbps upload the needle stays at full scale (the number is right); the mode note's "Takes under a minute" held for M-Lab Standard (about 25 s); M-Lab Standard on a gigabit line used 1.59 GB (only time bounds it; the picker says the data depends on your speed).
  - PC speed check: preflight can list a drive that Start then skips (admin or create failure; the reason shows only in the saved run's Details); disk floors and CPU thresholds are first guesses; the gallery has no running state.
  - Search: the longer wait (up to 10 s) keys off any spinner on the page (a simple heuristic); Memory Integrity shows only when Windows reports it, so its "after Check my PC" toast may be wrong on some PCs; no TS test framework, so the matcher has no committed unit tests (checked with a throwaway script and headless Edge probes).
  - Game status: the Battle.net token has no single-flight guard (a test and a poll at once can each fetch one); the status cache only grows (rows for removed games stay until Remove key or a reset); "N realms found" counts connected-realm groups; the plain secret isn't zeroized after use (no new crates); the Strict pause only counts games FX started; `valve.rs` duplicates the speed test's ICMP code. Dropped sources (no live shape check passed or no safe id mapping): GW2, Hypixel, Deadlock relays, Epic app names for Rocket League and Fall Guys, other Riot regions; Xbox and PSN later.
