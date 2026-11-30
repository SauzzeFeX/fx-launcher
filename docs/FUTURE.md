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
