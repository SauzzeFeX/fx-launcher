# Current work: frame timing + proof-of-fix (started 2026-11-29)

Approved by the user. Resume from the first unchecked item. Commit after each stage.

## Decisions (made by the user)
- Frame-time permission: **A**. One-time "Enable frame timing" button. It asks for admin once and adds the user to "Performance Log Users"; undoable. Without it, fall back to today's CPU/GPU-only check.
- Live display: the FX window only, as one small live FPS line. The report is the focus: average FPS, 1%/0.1% lows, stutter count, and a frame-time graph with spikes.
- Build both parts. Part 1 ships as 0.2.0 and Part 2 as 0.3.0, unless they finish together.

## Rules
- Never launch games. Never write to game folders.
- Never run the admin/group change on this PC; only the user may do that, by clicking it.
- No "anti-cheat safe" claims.
- Get a Sonnet review per part.
- Don't release (tag) without the user's OK. Commit and push to main only.

## Part 1: frame-time capture
- [x] 1. Bundle PresentMon.exe (pinned version + SHA-256) as a Tauri sidecar; fetch script `scripts/fetch-presentmon.mjs`; CI runs it.
- [x] 2. `perfcheck/frames.rs`: spawn PresentMon on the game PID, parse CSV columns by header name, roll up per second.
- [x] 3. Stats: avg FPS, 1%/0.1% lows, stutter count (frame > 2.5× rolling median), skipping paused gaps. Unit tests.
- [x] 4. Feed into the verdict and report; permission check plus the "Enable frame timing" fix in health (undoable).
- [x] 5. UI: live FPS line, report frame-time chart with stutter markers, lows in the stats row, fallback label.
- [x] 6. Review, fixes, build and tests green, commit.

## Part 2: proof-of-fix
- [x] 7. Store frame stats and a fingerprint (driver, resolution, power plan) with each report.
- [x] 8. `modules/proof.rs` and an `experiments` table: record a fix with its before session; the next qualifying session becomes after.
- [x] 9. Comparison: medians, a noise band from past sessions, verdicts helped / no clear change / worse / not enough data. Unit tests.
- [x] 10. Undo from a "worse" result through the existing health undo or an optimizer toggle; never automatic.
- [x] 11. UI: a "Did it help?" card per fix; a line in the game report.
- [x] 12. Review, fixes, build and tests green, commit.

## Progress log
- 2026-11-29: Part 1 items 1-5 built (commits 99e1b6b + UI). The live capture can't be tested here: the user isn't in Performance Log Users and games must not be launched. Parsing is tested on real PresentMon output. Next: Sonnet review (item 6).
- Part 1 reviewed (Sonnet); fixed: swap-chain re-pick, System32 via API, u16 clamp, denied match. Part 2: proof.rs comparison + fingerprint done; next commands/hooks/UI (8, 10, 11).
- Part 2 items 8-11 built (experiments kept in settings JSON, not a new table: no migration needed). Next: review (12).
- Part 2 review fixes: stutter verdict needs >=1/min change, fix bookkeeping never fails a fix, proof_undo re-checks server-side, list lock, cap drops finished first, post-undo sessions excluded, latest game name. 69 tests green.
- Review items not changed: 7 (Hide stops tracking an open change on purpose), 10 (fingerprint heuristics fine), 11 (re-applying a fix records it again, low impact), 12 (no action needed).

## Origami dock skin (2026-11-29)
Optional, off by default (Settings → Origami dock). A second window (label `dock`, `src-tauri/src/dock.rs`, `src/dock/*`) sits on a screen edge: corner tab, games strip, telemetry strip, shortcuts strip. Options: edge, monitor, size, game count/source, paper colours (classic / match theme / custom), hotkey, pinned telemetry (tab hidden), minimal pinned strip, hide in game, start hidden, sounds.
- Window stays tab-sized and only grows to the work area while open/animating, so it never blocks clicks.
- Launches go through the main window (`tray-launch`); the main window is now shown by setup, not by config.
- Not yet verified by hand: focus behaviour when clicking the dock, multi-monitor DPI, live launch from the dock. FPS only appears during a bottleneck check; no GPU temperature.

## Fixes + security pass (2026-11-30)
- Dock: pinned strip no longer flickers on hover (grows in depth only; ignores the leave event a resize fires).
- Covers: Steam's current (hashed) store art first; `items.art_auto` marks covers FX picked, refreshed weekly (`art_refreshed_at` setting). User-picked covers never change. Existing covers start as not-auto: use Change artwork → Auto once. Non-Steam games (WoW) still depend on SteamGridDB or a manual pick.
- Library: grid clips leaving cards so the scrollbar updates with the filter.
- Security audit (no critical/high): cmd metachar stripping for NEXUS_* values, native confirm before saving custom commands, redirect allowlist, capped downloads + image magic check, `discard` rejects `..`, dock capability narrowed, CI actions pinned to SHAs, weekly dependency audit workflow, private vulnerability reporting + Dependabot alerts on.
- Open: SteamGridDB key is stored in plain text (low value); installer is not Authenticode-signed; turn on 2FA and protect `v*` tags on GitHub.
