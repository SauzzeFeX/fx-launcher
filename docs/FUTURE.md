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

**Phase 0, see it (first).**
1. Fixture gallery (M): a dev-only route renders the real pages and the dock over `@tauri-apps/api/mocks` with fixture states (empty, learning, healthy, worse with undo, live, load failures). Headless Edge screenshots at two widths, Performance Mode on and off. Absent from release builds.
2. By-eye checklist (S): what only the real window shows (blur, calm mode, focus return, dock hover and fly-away with Performance Mode off, pinned dock, multi-monitor DPI). About 10 minutes of the user's time.

**Phase 1, cleanup (first).**
3. Naming and copy (S): one name for the check ("Bottleneck check" / "Play & check" / "Measure my games"), an intro covering all four tabs, a shorter Measure toggle text, "Waiting for a check" fixed for background measuring, one date style.
4. One reduced-motion path (S/M): today three mechanisms (`perf` class, `useMotionOn`, MotionConfig); make `useMotionOn` the one switch, cover transitions, pulse, button scale and Play overshoot; stop the CheckCard stagger replaying on each tab switch.
5. Report and charts polish (M): `ReportRow` uses `Collapse`; one heading class; shared axis/hover code for the two timelines; readable axis colour; no `title=`-only information; one error colour.
6. State, errors, empty states (S/M): tab and health report kept in the store; `LoadError` instead of silent catches (addon status, proofs, baselines); real empty states for Favorites and Recent; library-only top-bar actions hidden elsewhere; duplicate "Check my PC" removed.
7. Measure, prove, undo from anywhere (S): palette verbs (Check my PC, Open last report, go to a tab, Undo last change) and a "See proof" toast after each fix.

**Phase 2, small ideas.**
8. Latency tile and "usual" lines (S): an "Input to screen" tile when the game reports it ("Reported by the game. FX doesn't watch your keyboard or mouse."), and a "usual N" line under each report number from the baseline.
9. Expect a warm-up (S/M): during the session, after a driver or game update, the live card says the first session will stutter more and won't count toward the normal range. A hint before Play needs a user decision.
10. Dock self-check (M): the dock times its own frames; slow across two animations, it drops the costly touches (texture blend, sheen, blurred shadow) for good. By eye only with Performance Mode off.

**Phase 3, shadow data (needs real play).**
11. Per-frame CPU vs GPU (M): fold `MsCPUBusy`, `MsCPUWait`, `MsGPUWait` like `gpu_busy`; a separate display-only reading beside the verdict; never "processor-limited" from `MsCPUBusy` alone (it includes limiter sleep).
12. Apps that go with worse sessions (M): a pattern line per game only beyond the noise floor with enough sessions on each side. Needs weeks of play.

**Phase 4, gated.**
13. Moments labelled by the game (M, needs the user's OK to change the addon Lua): a closed list (city, world, dungeon, raid, pvp) with timestamps; no zone, character, realm or account names.
14. User decisions: rename the page to "Performance"; move Game boost and Advanced tools off Health; an app-wide "Measuring" chip (no FPS); a per-game timeline; a warm-up hint before Play. A live sparkline is not recommended.

**Top GUI/UX ideas by value for effort:** palette verbs (Raycast style); "usual" under every number (Steam Deck, NVIDIA App); change receipts linking to the proof rail (Linear, Arc); a quiet "Measuring" chip (Game Bar); a per-game timeline.

## Debloat toolset (approved 2026-11-30, being built)
The user approved the recommended approach on 2026-11-30: a Debloat page under Tools, per-user app removal only (no all-users deprovisioning), admin items in one batch behind one Windows prompt.

**How it works.** Scan (read only) → preview (what changes, what you'll notice, what might break) → apply → undo to the exact prior value. Code: `src-tauri/src/modules/debloat/`, `src/modules/debloat/`, `src/lib/debloatApi.ts`.
- Every registry value FX changes is backed up (value, type, or "not set") before the write, with the Windows build and edition. One undo record per value: no debloat item writes a value that a Health fix writes (a test checks this).
- **Drift:** each scan re-reads what FX changed. Anything changed back is shown with "turn off again" and, if Windows was updated since, says so.
- **Gating:** Win11-only items are hidden below build 22000 (ProductName says "Windows 10" on Win11, so the build decides). Policies that only Enterprise/Education honour are never offered. Policies on Windows Home get a "may have no effect" note.
- **Admin batch:** FX relaunches its own exe elevated with a request file and its SHA-256 on the command line. The elevated side never opens FX's database, applies only catalog items (ids only; undo values are checked against the catalog's keys, types and ranges) and writes per-user policies to `HKEY_USERS\<SID>` so an over-the-shoulder admin can't redirect them. It makes a restore point first when System Protection is on (Windows allows one a day; a recent one is reused). The unelevated side keeps all bookkeeping and re-reads every item afterwards.
- **Apps:** per-user `Remove-AppxPackage` from an allowlist; never-touch names (Xbox app, Xbox Identity Provider, Gaming Services, Game Bar, Xbox TCUI/speech overlay, Store, App Installer, Edge/WebView2) are refused in code. Reinstall: `Add-AppxPackage -RegisterByFamilyName` while Windows still has the package, otherwise the Store page.

**Never offered:** Xbox services and apps, Store, App Installer, Edge/WebView2/edgeupdate, XblGameSaveTask, the global background-apps policy, HAGS, Memory Integrity, hosts file, Defender, UCPD, IFEO, firewall blocks, TaskbarDa (UCPD blocks it), Ent/Edu-only policies, all-users deprovisioning.

**Deferred from the approved list (decide later):**
- F02 Game DVR capture off (`GameConfigStore\GameDVR_Enabled`, `GameDVR\AppCaptureEnabled`): Health already turns off background recording; this would also remove Game Bar capture, so it needs its own wording.
- F05 per-game fullscreen optimizations off (`AppCompatFlags\Layers`): a per-game compatibility fix; it belongs on a game's page, not in debloat.
- F06 optimizations for windowed games (`DirectXUserGlobalSettings` `SwapEffectUpgradeEnable=1;`): the registry path is from memory and absent on the dev PC; verify before offering.
- Per-app "background activity off" for listed apps (`BackgroundAccessApplications\<family>`): how well Windows 11 still honours this key is unverified; removing the app covers the common case.

**Unverified until the user runs it:** the admin batch (UAC, restore point, services, tasks, HKLM startup items) and real app removal were only tested against scratch keys and parsers on the dev PC.
