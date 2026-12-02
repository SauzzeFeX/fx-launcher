# Future work

Designs for gated phases and ideas that are not approved yet. Approved work lives in the CURRENT.md queue.

## Design notes for gated phases (not built)
- **Experiments (P4).** Within-session A/B blocks of a few minutes, order randomized per session (ABBA-style counterbalancing), a washout period discarded after each switch (carryover), block-level means instead of per-second values (autocorrelation), blocks rejected when workload markers differ (scene/FPS cap/resolution/background load), one primary metric per experiment with Holm correction when several are reported, sequential stopping with a pre-set alpha-spending rule, and a minimum meaningful effect taken from the per-game noise floor (G0). Nothing starts until the noise floor is measured.
- **Regression alerts (P2, held).** Change-point detection needs the same noise floor to set its false-alarm rate, so it waits on G0.
- **Research track (separate from production).** Game-state recognition without capture, Windows ML/NPU, digital twins. Post-session computer vision only on recordings the user makes, never real-time assistance. Each needs its own feasibility and safety gate before touching production code.
- **Collective learning (future, opt-in).** Local only. `perfcheck/schema.rs` fixes the shape: numbers and closed-list values, no names, paths, hardware names, timestamps, ids or gameplay content. Nothing writes or sends it; any sharing feature is a new decision for the user.

## Not approved yet (from the 2026-11-30 plans)
- **Background restraint:** apply EcoQoS, low memory priority or ignore-timer-resolution, verify, then roll back. It only targets processes the black box repeatedly saw at stutter moments, and needs `OpenProcess` on non-game processes.
- **CPU-set herding:** steer interfering processes off the game's preferred cores (`PROCESS_SET_LIMITED_INFORMATION` on the other process, never the game). This is a new action class.
- **Optional performance items:**
  - a frame-cap advisor (a cap from the learned distribution; the user sets it in game and FX verifies);
  - a pre-flight check at the Play click (Windows Update or a scan running, low RAM, disk over 85% full, known interferers).
- **Optional Wi-Fi items:**
  - a UDP inbound-gap metric;
  - scan windows during idle or alt-tab;
  - scan prediction in the dock;
  - evidence-based advice on admin-only adapter properties;
  - collective learning by adapter and driver.
- **Optional GUI items:**
  - a live sparkline (would reopen the "one live FPS line" decision);
  - a session ribbon heading each report;
  - a per-game page.
- **Moonshots:**
  - latency-criticality inference from context switches (as in scx_lavd);
  - a contextual bandit over actions with workload as context;
  - an on-device stutter forecaster (Windows ML);
  - a per-game what-if model;
  - opt-in fleet priors for cold-start baselines.

## Plan: ideas + GUI pass (Fable, approved 2026-11-30)
Planned 2026-11-30 by a Fable agent from the six ideas in CURRENT.md and a review of the frontend. Approved 2026-11-30; it runs after W4, phase by phase. Phase 4 items still need the user's decisions. Nothing needs a game launch.

**Phase 0, see it (first).** Done 2026-11-30; see PAST.md and the by-eye checklist in CURRENT.md.
1. Fixture gallery (M): a dev-only route renders the real pages and the dock over `@tauri-apps/api/mocks` with fixture states (empty, learning, healthy, worse with undo, live, load failures). Headless Edge screenshots at two widths, Performance Mode on and off. Absent from release builds.
2. By-eye checklist (S): what only the real window shows (blur, calm mode, focus return, dock hover and fly-away with Performance Mode off, pinned dock, multi-monitor DPI). About 10 minutes of the user's time.

**Phase 1, cleanup (first).** Done 2026-11-30; see PAST.md. Item 7's toast button says "See in Changes": not every fix is tracked for proof, but every one is in the change log.
3. Naming and copy (S): one name for the check ("Bottleneck check" / "Play & check" / "Measure my games"), an intro covering all four tabs, a shorter Measure toggle text, "Waiting for a check" fixed for background measuring, one date style.
4. One reduced-motion path (S/M): today three mechanisms (`perf` class, `useMotionOn`, MotionConfig); make `useMotionOn` the one switch, cover transitions, pulse, button scale and Play overshoot; stop the CheckCard stagger replaying on each tab switch.
5. Report and charts polish (M): `ReportRow` uses `Collapse`; one heading class; shared axis/hover code for the two timelines; readable axis colour; no `title=`-only information; one error colour.
6. State, errors, empty states (S/M): tab and health report kept in the store; `LoadError` instead of silent catches (addon status, proofs, baselines); real empty states for Favorites and Recent; library-only top-bar actions hidden elsewhere; duplicate "Check my PC" removed.
7. Measure, prove, undo from anywhere (S): palette verbs (Check my PC, Open last report, go to a tab, Undo last change) and a "See proof" toast after each fix.

**Phase 2, small ideas.** Done 2026-11-30; see PAST.md. Still open from item 9: the hint before Play (needs the user's decision).
8. Latency tile and "usual" lines (S): an "Input to screen" tile when the game reports it ("Reported by the game. FX doesn't watch your keyboard or mouse."), and a "usual N" line under each report number from the baseline.
9. Expect a warm-up (S/M): during the session, after a driver or game update, the live card says the first session will stutter more and won't count toward the normal range. A hint before Play needs a user decision.
10. Dock self-check (M): the dock times its own frames; slow across two animations, it drops the costly touches (texture blend, sheen, blurred shadow) for good. By eye only with Performance Mode off.

**Phase 3, shadow data (needs real play).**
11. Done 2026-11-30 (PAST.md; thresholds unchecked against real play). Per-frame CPU vs GPU (M): fold `MsCPUBusy`, `MsCPUWait`, `MsGPUWait` like `gpu_busy`; a separate display-only reading beside the verdict; never "processor-limited" from `MsCPUBusy` alone (it includes limiter sleep).
12. Done 2026-11-30 (PAST.md). Apps that go with worse sessions (M): a pattern line per game only beyond the noise floor with enough sessions on each side. Needs weeks of play.

**Phase 4, gated.**
13. Moments labelled by the game (M, needs the user's OK to change the addon Lua): a closed list (city, world, dungeon, raid, pvp) with timestamps; no zone, character, realm or account names.
14. User decisions: rename the page to "Performance"; move Game boost and Advanced tools off Health; an app-wide "Measuring" chip (no FPS); a per-game timeline; a warm-up hint before Play. A live sparkline is not recommended.

**Top GUI/UX ideas by value for effort:** palette verbs (Raycast style); "usual" under every number (Steam Deck, NVIDIA App); change receipts linking to the proof rail (Linear, Arc); a quiet "Measuring" chip (Game Bar); a per-game timeline.

### Phase 4 build plan (Fable, 2026-11-30; the user approved items 13, 14 and the new ideas)
Display only: `judge`, verdicts, experiments and the export (`schema.rs`, `SCHEMA_VERSION`) stay as they are; new report fields are `serde(default)` and skipped when empty. No new crates or packages. Done first, outside this list: the dock's plain-look reset (Settings, and a quiet re-check after 30 days) and chart time labels on whole steps.
- **A. Rename, tab, chip (S).** Done (c355784). The page is called "Performance" wherever the user sees it (sidebar, heading, dock action, README, PRIVACY); the id `optimizer` stays. "PC health" stays the first tab and "Check my PC" its button. Game boost and Advanced tools move to a fifth tab, "Game boost": they act when a game starts and aren't checks. A "Measuring" chip in the title bar while FX measures a game (no FPS), hidden when the live card is on screen; a click opens Game sessions. Text in the other session's files (Debloat, Free up space, LaunchProfileModal) is handed to that session.
- **B. Per-game timeline (M, frontend).** Done 2026-11-30: `OverTime` in `PerfCheck.tsx`, gallery state `history`. Your changes are numbered dashed lines (dimmed once undone, side by side when two fall between the same sessions); changes since the last session are listed without a line. Noticed changes (a driver update) are marked like yours when their proof lists the game. "Over time" under the game picker: average FPS and 1% low per measured session (the last 30 kept), in session order with dates; experiments and noticed changes as marks, warm-up sessions as hollow dots. Under three sessions: "Play a few more measured sessions."
- **C. Stutter moments (M).** Done 2026-11-30: `FrameKind` and `Presented.slowest` (frames.rs), `rare_waits`/`Point.wait` (mod.rs), `Moment.slow_frame`/`wait_ms` (blackbox.rs); shown as two rows under "Around the worst stutters" and violet ticks on the frame chart. Shown as "around a wait", not "during": the lane's seconds are only good to about one second. Redesigned: per-second shares can't describe one slow frame, so each second keeps the kind of its slowest frame (card busy, card waited on the game, held back, unclear; item 11's thresholds). Freezes over 0.65 s aren't split. Waits for game data: a hitch is marked "happened during a wait for game data" only when such gaps are rare in that session (under 10% of measured seconds, like `scans_routine`), because normal request spacing already makes 260 ms gaps. Never "caused by".
- **D. Connection line (S).** Done 2026-11-30: `live_net`/`LiveNet` (mod.rs), shown under the live card's chips. The round trip is real (median over 10 s of the lane's smoothed TCP round trip, the highest connection each second). A gap is only known once it ends, so the line says "Game data paused for 0.8 s just now" for 5 s after a rare pause; "Connection steady" only after 30 lane seconds with pauses rare and none just now; otherwise just the round trip. Planned as: one line on the live card ("Connection steady", or "Waiting for game data · 0.8 s") using C's rule; a round-trip figure only if the network lane really measures one.
- **E. Place kinds from the addon (L).** Done 2026-11-30: addon version 2 (`FXL1;<start>;<stop>;<unix>:<kind>;...` in `FXLauncherDB.p`, 30 kept), `parse_places`/`places`/`session` in wow_addon.rs, `Report.places`; a band under the frame chart, "Where" in the stutter moments and the chart tip; `Status.older` drives the update prompt. Checked with LuaJIT against stubbed WoW calls; not yet in the real game. The addon notes the kind of place on `PLAYER_ENTERING_WORLD`, `ZONE_CHANGED_NEW_AREA` and `PLAYER_UPDATE_RESTING`, from `IsInInstance()` and `IsResting()` only: raid, pvp (battlegrounds, arenas), dungeon (parties, scenarios), city (resting, so inns too: shown as "City or inn"), world; anything else ends the span and shows nothing. Up to 200 changes per login (the last one ends the span), saved at logout beside the `FXP1` record; FX keeps only the closed list. `ADDON_VERSION` 2; the update prompt says why ("also notes the kind of place, never its name"), and the user's click is still the only write to the game folder. A test fails if the Lua calls zone, map, unit or realm name functions. Unverified until the user plays: event timing, clocks, and a crash loses that login's places. The update prompt's "also notes the kind of place" is written for version 2; a later version needs its own line.
- **F. "What FX can see on this PC" (M).** Done 2026-11-30: `perfcheck/sight.rs`, `perf_sight`, `Sight.tsx` at the end of PC health. No kernel-trace line: no feature uses one today. "Available" means FX may use it; Windows can still refuse the network lane when a session starts. Planned as: a read-only card on PC health: frame timing, game connection, Wi-Fi readings, kernel trace, WoW addon; each line says what it adds and how to turn it on. Copy comes from what the code does today. It starts no trace and asks for nothing.
- **G. Warm-up hint before Play (M).** Done 2026-11-30: `proof::warm_up_hints` and `gpu_drivers`, command `perf_warm_up` (read when the library or Performance page shows and after each measured session); the card says "Warm-up: new driver" (or "game updated"), with the full reason under Play & check. The game's program is looked for beside the item's exe, then in its install folder, then one folder below (left out if found in more than one). It means the first *measured* session: games played unmeasured since the update keep the hint, and a driver rollback also counts. A quiet line on the game card and under Play & check when the graphics driver (registry read) or the game's exe (size and time, only when FX knows the exe) changed since its last measured session. It never delays or blocks a launch. Not in the dock: its line is too small and it doesn't load reports.

## Admin gate (built 2026-11-30)
Debloat's admin helper and frame timing elevate code the per-user FX exe controls (CURRENT.md, Open issues). Built as designed below (PAST.md); the debug bypass is in `win::admin_allowed()`:
- `win::install_protected()`: canonicalize `current_exe()` and compare it, case-insensitively, as a path prefix with `SHGetKnownFolderPath` for `FOLDERID_ProgramFiles` and `FOLDERID_ProgramFilesX64`. A prefix check, not an ACL check.
- Check it again in `admin::entry()`, so a helper started some other way refuses too. Skip the check under `cfg!(debug_assertions)` so development builds still work.
- `Scan.admin_ok`: admin items are shown but disabled, with "FX isn't installed in Program Files, so it can't safely change settings for the whole PC. To use these, uninstall FX, then install it again and choose all users."
- The same gate for frame timing's fix.
- Installer: NSIS `installMode` is `currentUser` now. `both` lets the user pick an install for all users, which needs admin, and per-machine updates then ask for permission every time. Unconfirmed: whether an existing per-user install stays per-user under `both`.

## Free up space (SP): plan (Fable, 2026-11-30; the user accepted every recommended default the same day)
Four phases, each shippable alone. No new crate or npm package. Rust: `modules/space/` (`catalog`, `clean`, `cmds`; then `scan`, `classify`, `layout`; `games`; `admin`). Frontend: `spaceApi.ts`, `modules/space/SpaceView.tsx` (+ `DiskMap.tsx`), module id `space`, "Free up space", icon `HardDrive`. Changes.tsx labels `space:*` "Free up space". Tabs: "Clean up", "What's using space", "Games". The map never deletes; the UI sends ids, never paths.

**Phase 1: Clean up, no admin.** Done 2026-11-30; see PAST.md. Fixed catalog (roots resolved in Rust, never from the UI); every item can be cleaned, only the first two are picked by "Pick the safe ones":
- `temp-user`: LocalAppData\Temp (never %TEMP%) older than 7 days, each top-level entry whole, preselected.
- `steam-web`: Steam htmlcache, preselected, refused while steam.exe runs.
- Unticked: `shaders` (NVIDIA DX/GL, D3DSCache, AMD Dx/Dxc/Vk; stutter warning, refused while a game FX launched runs), `crash-dumps` (>30 days), `driver-leftovers` (C:\AMD, C:\NVIDIA, >30 days), `recycle-bin` (`SHQueryRecycleBinW`/`SHEmptyRecycleBinW`, warned about in the confirmation).
- Known limits (accepted): a performance check that starts mid-clean doesn't stop it; WOF-compressed or deduplicated files (reparse points) are skipped; a folder partly cleaned isn't reported as such.
- Left out: thumbnail cache, Steam shadercache/depotcache/appcache, browser caches, pagefile, anything in a game folder. Storage Sense: link to `ms-settings:storagesense` only.
- Safety: one `eligible()` rule for measuring and deleting (newer of created/modified); folders removed only when empty; files that won't delete are counted "left in use" (no reboot-delete, no attribute changes); reparse points never entered or deleted; `safe_root()` refuses drive roots, the profile root, short paths, game and Steam library folders; cloud-attribute files (OFFLINE, RECALL_ON_OPEN, RECALL_ON_DATA_ACCESS, PINNED, UNPINNED) skipped and %OneDrive% roots refused; files are deleted for good (not to the Recycle Bin); refused during a performance check; shader and Steam items refused while a game FX launched runs; one module lock.
- Log: one row per target, `space:<id>`, rollback "Can't be undone. Windows and your apps make these files again when they need them.", outcome like "Freed 5.6 GB (41,203 files). 212 in use were left." Errors are a closed enum with fixed sentences (no paths).
- Plain wording for temp, shader cache and hibernation as told to the user 2026-11-30 (CURRENT.md, User decisions).

**Phase 2: the disk map.** Done 2026-11-30; see PAST.md. As built: logical sizes were right on this PC (scanned 1.52 of 1.77 TiB used), so no `FileIdExtdDirectoryInfo` switch; two levels, at most 40 top blocks with 7 inside each.
- Scan: `FindFirstFileExW` (basic info, large fetch) on up to 8 background-priority `std::thread` workers; sizes and attributes from directory entries only, no file opened. Folder-only arena tree; files of 100 MB or more kept by name. Reparse folders counted, not entered; cloud bytes kept apart; denied folders flagged; "Can't see without admin" block = used minus scanned, clamped at 0. Cancel flag; progress event 4 times a second, no paths. Refused during a performance check or while a game runs, auto-cancelled if one starts. Tree in memory only, cap 2 million folders.
- `space_layout(node, w, h)`: Rust squarifies two levels, merges small children into "N smaller items", returns at most about 400 blocks.
- Drawn as positioned HTML buttons (not canvas). Fixed category colours: games, launchers, apps, your files, videos, can be cleaned (amber), Windows, other. Labels when big enough, hatched "unseen" block, online-only shown beside the map. Hover detail strip with the "what this is" hint; click selects; double-click/Enter zooms (220 ms, instant with motion off); breadcrumb; roving-tabindex keyboard path plus a synced "Largest first" list.
- Logical sizes first; switch to `FileIdExtdDirectoryInfo` if scanned exceeds used by more than about 5%.
- Known limits (accepted): a game FX's library doesn't know about (on this PC `C:\Naraka`, and a SteamCMD server in `C:\program1`) shows as an ordinary "Other" folder, its folders named, until it is added to the library; hard-linked files count once per link (WinSxS looks bigger, its hint says so); any listing error, a folder deleted mid-scan included, counts as "Windows wouldn't let FX look"; a game with no install folder in the library seals its exe's whole folder (hides more, never less); Steam's `common` folder that can't be listed is simply not sealed, since the scan can't list it either; a Stop or a game that starts after the work is done but before the map is shown: Stop wins, a game doesn't (nothing is left to slow down).

**Phase 3: Games.** Steam `SizeOnDisk` and `LastPlayed` (new `manifest_sizes()`), Epic `InstallSize`, else Uninstall `EstimatedSize`, else folder total (decision 1), Xbox "Size in Windows Settings". Uninstall only through the launcher (`steam://uninstall/<id>`, the launcher, or `ms-settings:appsfeatures`); FX never runs an uninstaller or deletes game files. Never says "unplayed". Ticked rows show "Removing these would free about X".

**Phase 4: admin items behind one prompt** (needs the admin gate, built 2026-11-30). Separate helper flag `--fx-space`; the request is ids only. The helper runs only Windows' own tools from System32 and never hand-deletes: DISM StartComponentCleanup (never /ResetBase), `Delete-DeliveryOptimizationCache`, Disk Cleanup handlers via `cleanmgr /sagerun` (a spike first: stray StateFlags, per-user handlers, window, time), `powercfg /h off` as an undoable setting. Sizes FX can't see say so; the result reports free space before and after. Timeout 1800 s.

**Decisions (recommended default first):**
1. Sum game folder sizes from directory listings (never opened, no inner names shown): yes.
2. Shader caches: offer, never preselected, with the stutter warning.
3. Hibernation: offer "off" with one-click undo on desktops; hide on PCs with a battery; not "reduced".
4. Windows.old: offer only after the rollback window.
5. Storage Sense: link only.
6. Crash dumps older than 30 days: offer unticked.
7. C:\AMD and C:\NVIDIA leftovers: offer unticked.
8. FX's deletions skip the Recycle Bin: yes.
9. Order: map before admin items.
10. Admin gate first: done.
11. Add the page to the fixture gallery: yes.

**Hand checks after building:** medium-integrity scan time and unseen size; a release-build temp clean against Explorer; scanned vs used, and WinSxS vs DISM; OneDrive online-only files don't download; `steam://uninstall` shows Steam's confirm; an Epic `.item` has InstallSize; the Disk Cleanup spike; the map by eye (labels, hatching, zoom with motion on and off, keyboard, a second drive); no path in "What FX changed".

## Network, speed checks, search and game status: plan (Fable, approved 2026-12-01)
The user approved every recommended default on 2026-12-01 and asked for all of it, in this order: SP Phases 3 and 4 first, then the four parts below. Mockup (private canvas, invented data only): https://claude.ai/artifact/RnMHSy5hvpzTu3ooeokHQM. Shared groundwork, built first: `modules/jobs.rs` (one heavy job at a time: disk map, speed test, PC speed check; each also refuses during a bottleneck check and while a game FX started runs, and stops if one starts) and the `speed_runs` table (newest 50 per kind, `db::SPEED_KEEP`).

### Internet speed test (PC Health → Network, "Speed test")
- **Server:** Cloudflare only (`speed.cloudflare.com/__down?bytes=`, `/__up`), behind a small `Server` trait. M-Lab ndt7 maybe later (needs its own consent text and a WebSocket crate). Never retry on 403 or 429; the message names the code, the request and any Retry-After. A refusal after the first download keeps what was measured (`cutShort`); later parts are skipped. Standard caps: 250 / 700 / 300 MB (about Cloudflare's own test at most). Cloudflare's terms give no express permission for third-party clients (accepted risk).
- **Measures:** download on 1 connection and on 6, upload on 4, idle ping and jitter (20 tiny requests on one warm keep-alive connection, time to first byte minus `Server-Timing`), ping under load (same warm connection every 400 ms, at most 20 per part, as Cloudflare's own test, in both modes; never a new connection), DNS and TCP connect time. Out of scope: packet loss (the UI says so). Optional, not approved: TLS time, resent data, single-connection upload, history labels.
- **Method:** Rust only (reqwest has no `http2`, so each stream is its own TCP connection); download chunks counted and dropped (not `read_capped`); 100 ms samples on `Instant`; discard the first 2 s; stop when three 1 s windows agree within 5% after at least 5 s; hard stop 12 s per phase; result = mean of the stable window with "steady / varied ±x%". Cancel follows the disk map's start / emit / halt pattern.
- **Interface counters** (`GetIfEntry2`, as in `wifi.rs`): other traffic from this PC during the test ("can't see other devices"), link type and speed ("Your cable link is 100 Mbps: the cable or port is the cap"), VPN hint from the adapter type.
- **Modes:** Standard (up to about 1.25 GB: 250 / 700 / 300 MB caps) and Light (about 150 MB), chosen by a toggle; Light is offered first on metered connections (metered read must work without admin and raise no location prompt; spike). Above about 1 Gbps the cap ends the test early and the result reads "at least".
- **Safeguards:** click only, never scheduled; 60 s cooldown; refused during a bottleneck check or while a game FX started runs, cancelled if one starts; launching a game is never blocked.
- **Stored per run:** numbers, link kind ('cable' | 'wifi' | 'vpn' | 'other') and the test server's site code (for example "IAD"). Never the IP, provider, ASN, city or network name. Comparison: latest cable beside latest Wi-Fi.
- **UI (from the mockup):** the cinematic dial (scale 0–1000 Mbps, 0–50 during upload), Start / Stop / Run again, plain verdicts ("A 60 GB game: about 14 min", "One download gets 310 Mbps; the whole line carries 920", "Ping rises by 80 ms while downloading…", "Ping is to the test server, not your game's server"), Details (Mbps and MB/s, bytes, seconds, ping min/p50/p90/p95/p99/max, jitter, per-second samples), the graph with a faded warm-up band, History with "Pattern" insights (for example evening slowdowns, from the stored runs only), the SQM / Smart Queue hint when ping under load rises a lot, the Standard / Light toggle, Save results (JSON to a place the user picks).
- **Commands:** `speed_preflight`, `speed_start(mode)`, `speed_stop`, `speed_status`, `speed_history`, `speed_delete`, `speed_export`; event `speed-progress`.

### Your connection (PC Health → Network, above History)
- `src-tauri/src/netinfo.rs`: adapter, link kind and speed, gateway, DNS servers labelled from a short table (your router, Cloudflare, Google, Quad9, …), IPv6 yes/no (`GetAdaptersAddresses`, `MIB_IF_ROW2`). Wi-Fi band shows "band unknown" rather than a guess.
- Public address from `cdn-cgi/trace`, pinned to IPv4 and to IPv6. Hidden until the user clicks Show; never stored or logged. CGNAT hint when a hop in 100.64.0.0/10 shows up.
- Provider name and city from `speed.cloudflare.com/meta` (Origin header; deserialise only asn, asOrganization, country, city, colo.iata). Optional: when it fails, show the trace-only view (IP and country).
- Router time: one ICMP echo (`IcmpSendEcho2`) on click. Provider hop time: a short TTL trace on click. Never in the background.

### PC speed check (PC Health → PC health, "Speed check" section, not a sixth tab)
- **Disk:** FX's own 1 GB temp file, unbuffered, delete-on-close, swept at start; `%LOCALAPPDATA%` on C:, the drive root on other drives that hold games, never in game folders; skipped under 10 GB or 10% free, or when not writable without admin. Sequential write, sequential read, 4K random read, about 5 s each. Floor per drive class (first guesses): "This NVMe drive reads like a SATA drive."
- **Processor:** pure Rust, 5 s single-thread, 5 s all-thread, 60 s sustained, with PDH "% Processor Performance" and "% Performance Limit". "Slows by 22% after 40 seconds: cooling or a power limit." Compared with itself and its own history; no score database, no temperatures.
- **Memory bandwidth:** 2–3 s multi-threaded copy against channels × speed × 8 bytes (catches two sticks on one channel, confirms XMP when the part number won't parse). First-guess thresholds.
- **GPU link:** PCIe link width now against maximum; flag only reduced width (link speed drops at idle). No GPU render benchmark.
- Shown before start: about 2 minutes, "Writes 1 GB to each tested drive; fans will spin up." Findings as `CheckCard`s, numbers behind Details. No admin, no drivers, no new crates.

### Game status (PC Health → Servers tab, plus a status dot on library cards)
- `src-tauri/src/status/`: a provider trait; kinds: Atlassian Statuspage JSON, Riot's undocumented status JSON (labelled "unofficial"), EVE ESI `/status/`, GW2, and WoW realms through the Battle.net API with the user's own key. Xbox and PSN later.
- Two labelled signals per game: "Official status" and "From your PC" (only where verified targets exist, such as Valve's published relay list; guessed hostnames never ship).
- Polling off by default, one switch: every 5 minutes while the tab is open, 15 in the background; paused while a Strict game runs; back off on 403/429; cache with "last checked". Favourites raise in-app toasts only.
- **Battle.net key (opt-in, user override 2026-12-01):** a setup card with numbered steps and links (developer portal, create a client, copy ID and secret, paste, Test key). Pasted values trimmed, the secret masked and kept out of logs and exports, protected with Windows DPAPI for the current user, removable. A distinct plain message for each failure (wrong ID or secret, no internet, Blizzard said no, region has no realms). One line with a link: Blizzard's API terms apply. The realm parser isn't done until one live response has been seen (hand check owed by the user once a key exists).

### Search finds features (last, since it indexes everything)
- `src/lib/features.ts`: one typed list (about 40 entries plus the new parts) with `id`, `label`, `where`, `keywords[]`, target `{view, pcTab?, tab?}`, optional `missing` text. Whole-word or prefix matches only. `FindId` union so `tsc` catches typos; `find` prop renders `data-find`.
- `jump` in the store; `debloatTab` / `spaceTab` lifted into the store like `pcTab`; `useJump` waits up to about 2 s, scrolls to centre, focuses, flashes about 1.5 s (static under reduced motion); missing targets land on the tab with a toast.
- Ranking: games and apps (up to 6), then features (up to 5), then commands; tags "Setting" / "Tool". Placeholder: "Find a game, app, setting or tool". Gallery `findcheck=1` mode fails `gallery-shots.mjs --check` on a missing entry.

### Rules for all of it
- Only the agent runs a live Cloudflare test during development, once, in Light mode. The real IP or provider seen in output never goes into fixtures, tests, docs or commits; mockups and fixtures use invented data.
- PRIVACY.md gains rows for Cloudflare (speed test and connection info, only on click), each status source, and the Battle.net key; README gets a line per feature.
- Hand checks owed afterwards: medium-integrity runs of the speed test, PC check and status (the agent shell is elevated); FX's byte count within about 5% of the interface delta; C: against a known disk tool; temp file gone after a kill; a WoW realm response with a real key.

## Speed test: M-Lab as a second server: plan (approved 2026-12-02, built 2026-12-02; Cloudflare removed later that day, M-Lab is the only server; see PAST.md)
The user chose "add M-Lab" on 2026-12-02 after Cloudflare refused FX again (403 on the first download, even with the lighter plan), then approved this plan with the remembered picker.
- **M-Lab's rules (read 2026-12-02: AUP of 2025-07-15, privacy policy v4, developer page, ndt7 spec v0.11.0, ndt7-client-go):** informed consent before the test, with a link to M-Lab's privacy policy; FX's own PRIVACY.md must cover it (published, GDPR, how EU users reach M-Lab). Published per test: IP address, date and time, indefinitely, no opt-out. FX sends M-Lab nothing extra (no client metadata in the URL). Interactive users at most 40 tests a day (FX's cooldown keeps far under); automated testing would need its own consent and at most 4 a day, so FX never runs M-Lab on its own. A meaningful, versioned User-Agent. Locate's 204 means no capacity or the daily limit: say so, don't retry. Keep the one-time URL whole (token included) and never log it. Integrations fail gracefully when M-Lab is down.
- **Which server runs (the user decides; recommended: a remembered picker):** a Cloudflare / M-Lab choice beside the Standard / Light toggle, remembered. A Cloudflare refusal says so and offers "Use M-Lab instead". Other options: M-Lab only after a Cloudflare refusal (every run would hit Cloudflare first), or M-Lab as the default.
- **Consent first:** before the first M-Lab test, a one-time note: "M-Lab publishes every test's IP address, date and time as open data, kept indefinitely." Test or Cancel. Nothing is sent to M-Lab, not even the server lookup, before Test. PRIVACY.md gets a row and README's known sites list gains M-Lab. M-Lab's acceptable use policy must be read before shipping (not read yet).
- **How ndt7 works (from its spec):** `locate.measurementlab.net/v2/nearest/ndt/ndt7` returns nearby servers with one-time URLs (no key; 204 = no capacity, 503 = location unknown; on failure try the next server, never the same one again). Download and upload are separate WebSocket tests (`net.measurementlab.ndt.v7`), one TCP connection each, about 10 s each, measured by time, not bytes. A meaningful User-Agent and a 5 to 10 s handshake timeout.
- **What changes in the results:** M-Lab measures one connection each way, so there is no 6-connection download or 4-connection upload; the result says "M-Lab, one connection". Lag under load comes from the server's own TCP figures (RTT against MinRTT during the download), or reads "not measured". Kept apart from Cloudflare's HTTP pings in history and comparisons. Wording names the server; the Cloudflare "cut short" text isn't reused.
- **Data used:** time-bound, so a fast line can use more than 1 GB per test. Light on M-Lab stops each direction early at its byte cap (FX closes the connection) and says the result is from a shorter test.
- **Stored per run:** the server ('cloudflare' | 'mlab') and the site code from the server name. Never the IP, provider, city or the one-time URL.
- **Build:** a WebSocket crate (`tokio-tungstenite`) over reqwest's upgraded connection, so no second TLS stack; chosen by a `Via` enum beside the existing `Server` trait (built that way, since ndt7 isn't HTTP requests). Tests use a local ndt7 stand-in only. No live M-Lab run from the agent shell (it would publish this PC's IP); the one live run is the user's.

## Debloat: deferred items
The Debloat page is built (PAST.md, "Debloat toolset"). Left for later:

- F02 Game DVR capture off (`GameConfigStore\GameDVR_Enabled`, `GameDVR\AppCaptureEnabled`): Health already turns off background recording; this would also remove Game Bar capture, so it needs its own wording.
- F05 per-game fullscreen optimizations off: built 2026-11-30 in the Launch Profile (PAST.md). Still to do: check with PresentMon on a real old DX9/DX11 game. The global `GameDVR_FSE*` values are undocumented: skip.
- F06 optimizations for windowed games (`DirectXUserGlobalSettings` `SwapEffectUpgradeEnable=1;`): the registry path is from memory and absent on the dev PC; verify before offering. Researched 2026-11-30: Microsoft's own feature (DX10/11 windowed games move to flip model: lower latency, VRR, Auto HDR), global and per-app switches in Settings, no admin; Auto HDR forces it on. The value format comes only from a forum and the default when the value is absent is unknown, so first flip it in Settings and diff what Windows writes. Plan (2026-11-30): no FX switch. After the user's hand check (global switch, then one game's switch, with `reg query HKCU\Software\Microsoft\DirectX /s` before and after each), a read-only Graphics row in PC health (On / Off / Windows default) with a "Show me" link to `ms-settings:display-advancedgraphics`.
- Per-app "background activity off" for listed apps (`BackgroundAccessApplications\<family>`): how well Windows 11 still honours this key is unverified; removing the app covers the common case. Researched 2026-11-30: not being built. It affects Store apps only (Discord, Steam and other normal programs are untouched, per Microsoft), the store behind Always/Power optimized/Never is unconfirmed, and the documented policy needs admin and can break notifications.
- Startup records for programs that were uninstalled after FX switched them off stay saved but aren't shown; a "clean up" or listing for them.
- After a timed-out admin batch the helper's result file can be left in the temp folder (harmless clutter).

## Marquee follow-ups (not approved yet)
The Marquee prototype also shows these; recommended later: a three-tab PC Health, a "Your PC looks good" verdict card, a Changes headline card, a boost chooser sheet, accent swatches only.
