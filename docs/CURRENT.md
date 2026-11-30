# Roadmap: Autonomous Gaming Runtime (approved 2026-11-30)

**Status (2026-11-30): blocked on one user action (admin).** P1 and the passive P2 stutter black box are done. On 2026-11-30 the user gave blanket permission for the gates: "Also ok to all. Just get it done before I wake up. Blanket perms". The Claude Code session's safety check still refused the admin step (adding the user to Performance Log Users), and every remaining gate needs admin or that group. See "Gate runs (2026-11-30)" below. Do not retry admin by any route (scheduled task, runas, elevated relaunch, or clicking FX's fix). A resume job should do nothing until the user has clicked "Enable frame timing" and signed out and back in.
**Next user action:** none required. The group change is live (2026-11-30). If the user turns on "Measure my games while I play" (Optimizer → Bottleneck check), normal play started from FX or the dock teaches each game's normal range; 3 sessions of 3+ minutes finish the noise floor for that game. Optional, when convenient: one session with the Origami dock showing ("Hide in game" off) for the dock present-mode gate. The first two WoW sessions don't count (double-counting frame code, see Gate runs).
**Do not start until those gates pass:** P3 (EcoQoS needs handles to other processes, which loosens the AC0 `OpenProcess` guard, plus auto-rollback, which needs frame data and the noise floor), the network ETW lane, regression alerts, P4 and later.
The user approved the whole roadmap without approval between phases, provided each phase passes its gates. Stop and ask on: significant architecture changes, unresolved anti-cheat concerns, security or privacy risks, destructive changes, or failed gates that can't be resolved safely. Research features stay separate from production until shown feasible and safe.

User decisions:
- AC0 (anti-cheat compatibility) is release-blocking.
- FX automatically rolls back its own session-scoped changes on measured regressions. Persistent changes need explicit authorization.
- EcoQoS is allowed on eligible non-game processes, with strict exclusions.
- Automatic session telemetry is opt-in and low-overhead.
- Opaque user commands are off under Strict.
- Seek official anti-cheat guidance.
- Collective learning is a future, opt-in research direction: local schemas only, with no PII, gameplay content, paths or names.
- (2026-11-30) WoW companion addon approved: FX may install its own addon folder into WoW's `Interface\AddOns` when the user clicks "Install FX addon" (on the PC Health Check page, WoW only, not in Settings), and may read that addon's own saved-variables file after the game closes. Users are alerted when it is missing or out of date.
- (2026-11-30) Users should not have to run dedicated test sessions unless necessary. The noise floor and other baselines must be learned from normal play; ask for a deliberate test only when nothing else works.

Every intervention records its reason, expected benefit, authorization level, measured outcome, rollback, and audit trail, all visible to the user. FX's own resource use is a first-class constraint.

| Phase | Content | Status |
|---|---|---|
| AC0 | Handle-free process list, compatibility policy, binary/source/crate audit | Done (see Compatibility policy) |
| G0 + S0 | Gates (below) | Mostly blocked on the user |
| P1 | Telemetry core on one clock; intervention log (reason, benefit, authorization, outcome, rollback, audit); PresentMon CPU/GPU-busy, present mode, display pacing; throttle/DPC/hard-fault/shared-VRAM/I-O counters; per-game retention; FX self-cost line; opt-in-ready schemas | Passive parts done (see P1 below) |
| P2 | Stutter black box; network ETW lane in the same timeline; change-point regression alerts | Stutter black box done (passive, unverified live). ETW lane: S0-1 passed, waits on an S0-4 retest with FX's real consumer; regression alerts gated on the noise floor |
| P3 | Action registry with locks + FX cost governor; EcoQoS on non-game processes; upload shaping | S0-2 passed; P3 still waits on the noise floor (auto-rollback needs it) |
| P4 | Sequential A/B experiments in sessions (randomized order, carryover, autocorrelation, workload changes, multiple testing, sequential stopping, minimum meaningful effect) | Gated on the noise floor |
| P5 | Thompson sampling over validated actions; preference learning | After P4 |
| Research | Game-state recognition without capture, Windows ML/NPU, digital twins, post-session CV (never real-time assistance), fleet data | Not scheduled |

Gates. The user approved all of them on 2026-11-30; what remains blocked needs admin, the group change, real play, or a Wi-Fi session (see Gate runs):
- G0 noise floor (session-to-session spread per game): built, learned from normal play (see "Normal-play noise floor" below). Each game needs 3 usable sessions at the same game settings; WoW restarts at 0 from its next session (settings changed before session 6, and sessions 4-6 predate settings recording).
- G0 does the dock change a game's present mode: blocked, needs frame timing (Performance Log Users).
- G0 sysinfo access rights: resolved, sysinfo removed (AC0).
- G0 non-admin kernel trace (DPC, context switches): no without the group; yes with it (2026-11-30, see Gate runs).
- G0 DxTimingCaptureLibrary on other processes: open research question.
- G0 PresentMon overhead: blocked, needs frame timing (Performance Log Users).
- S0-1 live ETW session as Performance Log Users: passed 2026-11-30 (file-mode session; a real-time consumer is untested). The network ETW lane is no longer gated on it.
- S0-2 QoS throttle + DSCP: passed 2026-11-30 (see Gate runs). Upload shaping is no longer gated on it.
- S0-3 media streaming mode vs latency spikes: inconclusive (one weak run leaned worse; see Gate runs). Needs a rerun on Wi-Fi as the only link before any action.
- S0-4 event overhead under a 300+ Mbps download: CPU passed; throughput inconclusive (see Gate runs). Retest with FX's real consumer and narrowed keywords before shipping the lane.
- G0 GPU-limited threshold: a frame counts as GPU-limited when MsGPUBusy >= 0.9 x frame time. A first guess, not validated; needs real game sessions. Shown only, not used by the verdict.

## Gate runs (2026-11-30)
These ran unattended, without admin, after the user's blanket permission.
- **Non-admin kernel trace:** no. Starting "NT Kernel Logger" (dpc, cswitch) from a medium-integrity shell without Performance Log Users returned "Access is denied". The case with that group is untested. A first attempt with a custom session name failed on the name and doesn't count. DPC time is already covered by the PDH counter.
- **PresentMon without admin or the group:** "failed to start trace session: access denied", as expected. So the present-mode, PresentMon-overhead, GPU-limited-threshold and noise-floor gates can't run until the group change is live.
- **Performance Log Users add:** the session's safety check refused it, so the user clicked "Enable frame timing"; done (no prompt, UAC is silent). It takes effect after signing out and back in. UAC on this PC is set to elevate administrators without a prompt (`ConsentPromptBehaviorAdmin` 0).
- **S0-2 (QoS policy + DSCP check): yes.** The user ran the script in an admin shell. With an in-memory (ActiveStore) policy for curl.exe only, uploads to Cloudflare went 108.2 → 7.9 Mbit/s against an 8 Mbit/s limit, and back to 107.9 after removal. pktmon saw DSCP 46 (tos 0xb8) on all 1480 captured packets to the test server and on no other traffic, so marking works on this non-domain PC without the NLA registry tweak. Whether the router keeps or strips the tag is untested. Throttling applies to outbound traffic only.
- **S0-3 (Wi-Fi media streaming mode): inconclusive.** The Wi-Fi radio was switched on for the test and back off afterwards; Ethernet stayed the main link. Pinging the gateway every ~0.2 s from the Wi-Fi address (Intel AC 9260, 802.11ac, channel 48, 99% signal), 10 min each. Off: median 8 ms, p95 35, p99 90, max 267, 84 of 2614 pings at 50 ms or more. With media streaming on and background scan off: median 5, p95 64, p99 152, max 571, 183 of 2593. No loss either way. Weak test: Wi-Fi was an idle second link (power-save spikes, which this mode does not address), pings went to the router itself (low-priority ICMP), one run in a fixed order (off then on), and no timestamps to spot the ~60 s scan pattern the mode targets. A fair rerun needs Wi-Fi as the only link, alternating 5-minute off/on blocks with timestamps under real traffic. Not built until then; no value on this wired PC.
- **After the group change (signed out and in):** PresentMon 2.6.0 (bundled sidecar) captured 8 s of all processes without admin: 944 frames (dwm, WebView2, wallpaper), exit 0, all columns FX parses present. "NT Kernel Logger" with dpc+cswitch started without admin (8 MB in 3 s).
- **S0-1: yes.** A `Microsoft-Windows-Kernel-Network` session (all keywords, level 4, file mode via `logman -ets`) started without admin and logged 3591 events for a 20 MB download (mostly ID 11, TCP receive).
- **S0-4: CPU yes, throughput inconclusive.** Eight 600 MB ranged downloads from a Hetzner test file in ABBA order (off, on, on, off, off, on, on, off), system busy time from `GetSystemTimes` per download. Off: CPU 21.1/19.2/20.3/19.0% (mean 19.9), 687/582/495/697 Mbps (mean 615). On: CPU 19.1/19.9/17.9/19.2% (mean 19.0), 460/632/461/507 Mbps (mean 515), 8,300-15,500 events/s. No measurable CPU cost. Throughput was lower with the session on in 13 of 16 off/on pairs (Mann-Whitney p ≈ 0.1); internet speed varies a lot, so this neither shows nor rules out a cost. The session used all keywords and wrote to disk; FX would use a real-time consumer with fewer keywords, which needs its own check. Cloudflare's speed endpoint started returning 403 during testing, so it isn't usable for repeat runs.
- **First real sessions (WoW, 2026-11-30): frame counts were doubled.** Two 10-minute Play & check sessions flying around Silvermoon (5800X3D, RTX 4080, 3440x1440 @ 180 Hz, WoW cap 180 in `Config.wtf`) reported 201 and 238 FPS, per-sample peaks of 355-358 (2 x 180) and 79-124 stutters/min. A 30 s raw PresentMon capture of Wow.exe (user in game, passive) showed one swap chain (DXGI, Independent Flip) presenting twice per frame: a ~16 ms present, then a near-empty one ~0.25 ms later (GPU time ~0.1 ms), both displayed. FX counted both. Fixed in `frames.rs` (`Fold`): a present < 1 ms after a normal-length one is folded into the next frame; back-to-back short presents still count. Review (Sonnet): a game near 1000 FPS with frame times jittering around 1 ms lost frames, so a present must also be under a quarter of the frame before it to fold (test added). Left as is (minor, noted by review): a carry is dropped on a swap-chain change or at session end (< 1 ms); a long-short-short run emits one ~0.5 ms frame; a merged frame whose main present was dropped but whose extra was shown counts as shown. On the capture: 4526 presents → 2313 frames, 151 → 77 FPS, median 5.9 → 11 ms, 280 → 134 stutters/min, 1% low 30 → 23 FPS. Reports 1 and 2 used the old counting, so they don't count toward the noise floor. The stutter rule already had a 20 ms floor; the inflation came from the double count. The dock didn't show because "Hide in game" was on (setting, not a bug).
- **Sessions 3-4 (WoW, fixed counting, 2026-11-30, same Silvermoon flying):** 73.6 / 80.4 FPS, median 11.4 / 10.9 ms, 1% low 15.5 / 30.3, 0.1% low 8.4 / 9.4, stutters 111 / 58 a minute (session 3 counted only 153 s: 2 min idle excluded). Main thread 90 / 93%, GPU 21 / 24%, GPU-limited frames 0.3 / 0.2%, Independent Flip 100%. At the worst hitches the main thread was 93-100% with near-zero hard faults (not disk) and no other program above 6.5% CPU. Verdict "processor is the limit" is right here: WoW's main thread. 217 addon folders are installed (TSM, Zygor, WorldQuestTracker, DBM + BigWigs, EllesmereUI suite, etc.); addons run on that thread and are the main suspect, untested. FX self-cost incl. PresentMon: 1.3-1.5% of total CPU, ~700 MB (debug build).
- **Noise floor from 2 sessions (weak):** average FPS differs ~9%; 1% low and stutter rate differ ~2x. A change would need to beat ~10% average FPS to show; lows and stutters can't be judged yet. The dock present-mode check wasn't done ("Hide in game" still on).
- **Game launch check:** Marathon was started via Steam and closed with a normal window close. The BattlEye launcher, BEService and the game all exited on their own. FX did nothing during it.

## Pinned dock hover blank (2026-11-30)
- User video: the pinned strip turned blank gray while hovered. The cause was the pinned hover "peek", which lifted the second panel to 146°. At that angle its shaded back face lies in front of the telemetry strip. On the right edge the window also grew leftward, which hid the content for a frame on each enter and leave. 969ddda only addressed the resize.
- Fix (`src/dock/engine.ts`): no peek while pinned. The pinned window keeps its size and origin on hover and grows only while a fold animates. Click to open is unchanged; it keys off the strip, not peek.
- Checked in a headless harness page (scratch, not in the repo):
  - Old engine: hover made the second panel visible at 146°.
  - New engine: it stays hidden and the window stays at the strip size.
- **Not verified on screen**; needs the user's hover test in the app.

## WoW companion addon (2026-11-30)
- `src-tauri/addon/FXLauncher/` (embedded), `src-tauri/src/wow_addon.rs`, commands `wow_addon_status`, `wow_addon_set`. UI: an alert with "Install FX addon" / "Update FX addon" on the PC Health Check page for each WoW edition in the library, the same alert in WoW reports without addon data, and "Remove FX addon" once installed.
- The addon records at PLAYER_LOGOUT (logout, exit, /reload) one string per UI load: start, stop, frames, seconds, profiler on, and per loaded addon `SessionAverageTime`, `PeakTime`, `EncounterAverageTime` (ms). Keeps 30.
- The .toc `## Interface:` comes from `.build.info` (12.1.5 -> 120105). After a WoW patch the status turns "outdated" and asks for Update, since WoW may skip out-of-date addons.
- At session end FX combines records whose UI load ended during the session into `report.addons` (frame-weighted averages, highest peak and boss-fight average; top 40 listed). Not in the `schema.rs` summary (addon names are free text).
- **Verified in game (user, 2026-11-30):** profiler on by default, records written at logout/exit, 79 addons. A background session of 384 s produced report 5 with `addons` (40 listed + 39 more; all addons 0.37 ms of a 10.7 ms frame). Profiler numbers don't restart on /reload (EllesmereUI's 246.266 ms peak repeated exactly across one), so `combine` now takes the addon numbers from the session's last record as they are and only sums frames/seconds. Based on one /reload; confirm with another if the numbers ever look off.
- **"Longest frame" column dropped:** `PeakTime` carries across /reload and includes loading screens (EllesmereUI averages 0.04 ms but peaks at ~240 ms in every record). The data is still recorded; only the column is gone.
- **Review (Sonnet), fixed:** a foreign FXLauncher folder could be overwritten when its .toc wasn't UTF-8 or was missing next to other files. Now only a missing folder, an empty one, or one holding just our own leftover .lua counts as missing. A link/junction, an unreadable .toc, or any other file counts as foreign. A huge frame count could overflow the sums; frames are now capped at 1e10. Also: saved-file cap raised to 4 MB, duplicate names counted once, text-direction characters stripped from names, HashMap in `combine`, Remove offered on outdated installs too, the log names install vs update correctly, and Remove on a missing addon isn't logged. New tests pin the .toc placeholders and keep addon names out of the summary.

## Normal-play noise floor (2026-11-30)
- **Opt-in setting** `measureGames` ("Measure my games while I play", in the Bottleneck check section; default off, per the opt-in telemetry decision). When on, `process_manager::run_session` calls `perfcheck::auto_start` after the game's program starts. It runs the same session as Play & check (Windows counters + PresentMon; nothing touches the game). It skips apps, games it can't track, PCs without PresentMon or the group, and any time a check is already running.
- **Quiet:** no toast and no auto-open; the live card reads "Measuring … in the background" with "Stop measuring". A background session that ends without a usable report (under 3 minutes counted, no frames) is discarded along with its checkpoint row. "Play & check" on the same game turns the session into a normal check. Saved reports are marked "While playing".
- **Telling the user:** turning the setting on shows a toast saying it starts with the next game launched from FX or the dock, and a game already running isn't measured (the setting is read at launch). A skipped or discarded background session sends `perf-done` (auto, no report, a reason) and the app keeps the latest reason as `perfSkip`, shown under the toggle until a background report is kept. Reasons: no frame timing set up, game program can't be told apart, under 3 minutes, no frames recorded, plus the existing didn't-start/cancelled/stopped messages. Held in memory only, so it's gone after FX restarts. Review (Sonnet), fixed: a late skip event could blank another running check's live card (`perf-done` now clears `perfLive` only for the same item), and the note shows the date when the skip wasn't today.
- **Game settings (WoW, 2026-11-30):** at session end FX reads an allowlist of graphics settings from `WTF\Config.wtf` (read-only; `src-tauri/src/wow_config.rs`) into `report.game_settings`. Baselines and "Did it help?" history use only sessions at the latest settings; reports without settings match each other. A note names settings that changed since the last session; the caveat names them too. Not in the opt-in summary. Known limits (review, accepted): an unreadable Config.wtf gives no settings, so that session groups with old pre-feature reports; after a WoW crash the file may be stale. Consequence: WoW's sessions 4-6 have no settings recorded, so learning restarts at the next session (the user changed view distance 4→2, particles Ultra→Good, render scale 150% before session 6).
- **WoW stutter findings (sessions 5-6):** main thread 92-99% at stutter moments, graphics card ~30%, hard faults spike to 30-50/s (WoW streaming data from an NVMe SSD), addons 0.37 ms/frame. Config.wtf already has environment detail, ground clutter, shadows, spell density and SSAO at minimum, so a lighter preset has little left to lower. **User decision:** skip the WoW preset button. P3 automatic actions (EcoQoS, upload shaping) wait on 3 sessions at the current settings. Power-plan switching and Game Mode / GPU scheduling A/B tests are not approved.
- **Only games started from FX or the dock are measured.** A watcher for games started elsewhere (Battle.net, Steam) would be new scope; not built.
- **Frame-count version:** reports carry `framesV` (2 = double presents folded). Older reports don't count for comparisons or baselines, which drops WoW reports 1-2 automatically. Reports saved without the field but after the fix commit (c972970, unix 1796066424) are read as version 2 (`FOLDED_SINCE`), so reports 3-4 keep counting. Reports from before that time stop counting for "Did it help?" in every game; they can't be told apart.
- **Noise floor (`proof.rs` `noise_floor`):** from the game's last 10 usable sessions. Average FPS and 1% low use 2×MAD/median, clamped to 3-25% and 4.5-40%. Stutters use 2×MAD a minute, at least 1. `wide` is set when FPS spread passes the 25% cap; the text then says only big changes show up. With fewer than 3 sessions before a change, "Did it help?" says "Still learning … N of 3" (verdict `not_enough`) instead of judging with a default. The old 0.07 default and the fixed 1.5× band for lows are gone. With WoW's numbers so far (lows ~2x apart), the 1% low band would sit at the 40% cap.
- **UI:** per-game line "usually about N FPS, give or take X%" or "learning its normal range, N of 3 sessions" (`perf_baselines`).
- **Review (Sonnet), fixed:** a "Play & check" arriving while a background session was deciding to drop its report could lose the report silently; the session now sets `ending` and reads `auto` once under the ACTIVE lock, and `start()` refuses to take over an ending session ("just finishing; try again"). A panic in a background session deletes its checkpoint row. The frame-timing checks (`whoami /groups`) moved off the launch thread. "Check my PC" wording covers background measuring; the toggle says it needs frame timing.
- **Known limits, left as is:** background reports share the 30-per-game retention cap with checks; if FX itself crashes mid-session, a background session's partial checkpoint row stays in the list (marked partial; `usable` already ignores partial rows, so it never counts); the "N of 3" count is all usable reports, the floor uses the newest 10.

## P1 (2026-11-30, commits dc51b85, 30ca3cc)
- Intervention log: append-only `interventions` table, shown as "What FX changed" in the optimizer. Rows for health fix apply/undo (also undo from "Did it help?"), power-plan switch/restore and its failures, before/after commands, the external scan command, and a Skipped row when Strict blocks user commands.
- Per-game perf-report retention.
- FX self-cost: FX plus its own WebView and PresentMon children (parent pid + creation-time check), average CPU and peak memory per report.
- PresentMon extras: GPU-limited share, frames never shown, shown FPS and 1% low, pacing (median change in on-screen time), present mode. Each needs 300+ frames. MsCPUBusy includes sleep, so no CPU-limited classification.
- Optional PDH counters: processor held below rated speed (100 - `% Performance Limit`; the raw counter reads 100 when unlimited, checked on this PC), DPC time, page reads/sec, shared GPU memory for the game's adapter.
- These new numbers are labelled as measurements only in the report.
- `perfcheck/schema.rs`: opt-in-ready session summary, numbers and closed-list values only, with a key-allowlist and leak test. Nothing writes or sends it.
- Not done (needs gates): one-clock ETW timeline (S0-1), overhead budget (G0 PresentMon overhead).
- Independent review (Sonnet): no important findings. Fixed: misplaced doc comment, unreadable log rows now skipped instead of emptying the list, "Applied." outcome on fix rows, unknown present modes no longer counted as "Other", one percentile helper, clearer GPU-busy label.
- Also fixed after review: enabling frame timing when it was already on is now logged as Skipped ("Already on; nothing changed."), not Applied; the external scan row is Persistent scope (FX can't undo it).
- Known limits, left as is: frame pacing is computed across the gaps between counted samples (small effect); FX memory sums working sets (shared WebView pages counted twice, so it is an upper bound); the CPU delta per pid has no creation-time check inside one 1 s tick; the log keeps the newest 2000 rows; turning off optimize-on-launch from "Did it help?" is a setting change with no log row; the change log refreshes when opened, not after an undo elsewhere.

## P2 stutter black box (2026-11-30, commit 2c478b2 + review fixes)
- `perfcheck/blackbox.rs`: up to 5 of the worst stutter seconds (by slowest frame, at least 5 s apart, counted gameplay only), each with that second's readings next to the session medians and the busiest other program (summed per program name, excluding FX's own WebView and PresentMon). Built only from the per-second samples FX already records. Shown as "Around the worst stutters" (collapsed), worded as what was happening, not the cause. Not used by the verdict; not in the opt-in summary. About 1.5 KB per report.
- Unverified live: needs a game session with stutters. Unit tests use synthetic samples. A copy of this PC's database (22 library items) has no saved reports, so old-report loading is covered by serde defaults and a unit test only. The report UI was checked on 2026-11-30 in a throwaway page with a synthetic report (headless Edge screenshot): it renders; the busiest-program cell cut off its % and now shows the name and % on two lines. The "already on" frame-timing log path has no test and was not exercised.
- Review (Sonnet): no important findings. Fixed: busiest program summed per name; Skipped frame-timing rows say there is nothing to undo; table labels don't wrap; `aria-expanded` on the toggle.
- Not built (gated): network ETW lane (S0-1), change-point regression alerts (needs the noise floor).

# Previous work: frame timing + proof-of-fix (started 2026-11-29)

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

## Compatibility policy (AC0, 2026-11-30)
Release-blocking. FX never reads or writes game memory, injects code, hooks graphics or input, simulates input, touches game files or packets, or interferes with anti-cheat. Passing these checks shows observed compatibility only; it is not proof that an account can't be banned.
- **Passive monitoring** (always allowed): process snapshots from `NtQuerySystemInformation` (`procs.rs`; no process handles are opened), system counters, and PresentMon ETW (which opens games only with `PROCESS_QUERY_LIMITED_INFORMATION`).
- **Authorized interventions**: session-scoped, reversible system settings the user turned on (power plan via `optimize_on_launch`). Persistent changes need explicit authorization (health fixes, each undoable).
- **Per-game policy** (`compat.rs`): Strict when anti-cheat is detected, possible (Steam → VAC, Battle.net → Blizzard), or unknown (no install folder, or the folder scan hit a limit or an unreadable folder). Strict skips the user's opaque before/after commands and shows "Commands off"; the power plan switch still applies. Standard is for apps and games with no anti-cheat files found; the UI says that isn't a guarantee.
- **Guard** (`scripts/audit-imports.mjs`): fails on forbidden imports or names (memory access, injection, module enumeration incl. Toolhelp, hooks, input simulation, debugging, thread suspend/context, `Zw*` aliases) in release binaries; on forbidden calls in FX's source and `tauri.conf.json`; and on banned crates in `Cargo.lock` (sysinfo, input simulation, injection, hooking, memory access), so a dependency update can't quietly bring one back. CI runs the source and crate checks on every audit and the binary check before every release. It doesn't check `OpenProcess` in binaries; FX's own source is checked for it.
- Allowed-but-unreachable `SendInput`: tao presses Alt (`force_window_active`) from `set_focus` and when creating a fullscreen window, so FX uses `win::focus` (SetForegroundWindow only), the capability no longer allows `setFocus`, and fullscreen is banned in source and config. muda's predefined Edit items send Ctrl+keys; FX doesn't use them. PresentMon only presses keys with `--scroll_ind`/`--hotkey`, which FX never passes; it opens games with `PROCESS_QUERY_LIMITED_INFORMATION` (from reading its source, not checked by the script). Checked against tao 0.37.3, muda 0.20.0, PresentMon 2.6.0.
- Review (Sonnet) fixed: release workflow wasn't running the binary check; `SendInput` source rule; incomplete scans now Strict, depth 6, more markers; mapped-drive games fall back to name matching; snapshot failures end a session after ~5 min; chip renamed. Not changed: failed path lookups stay cached per process (low); FX can no longer pull itself in front of a fullscreen game (by design).
- `sysinfo` was removed (it opened processes with `PROCESS_VM_READ` and enumerated modules).
- **WoW companion addon (user decision 2026-11-30), the one exception to "never touches game files":** FX writes only `<edition>\Interface\AddOns\FXLauncher\` (`FXLauncher.toc`, `FXLauncher.lua`), only when the user clicks Install/Update/Remove, and logs each in "What FX changed" (Persistent, Click). It never overwrites or deletes a folder of that name that isn't its own (no `X-FX-Launcher` line in the .toc), and Remove deletes only its two files. It reads only `<edition>\WTF\Account\*\SavedVariables\FXLauncher.lua` (size-capped, parsed as untrusted text) at the end of a WoW session; account folder names are never stored or shown. The addon runs inside WoW's own addon sandbox, uses only Blizzard's public `C_AddOnProfiler`, changes no settings or CVars, and only counts frames during play. FX never talks to the running game.
- Still to do: official compatibility guidance from Riot, Easy Anti-Cheat, BattlEye, Activision and Blizzard; no game was launched to test.

## Design notes for gated phases (not built)
- **Experiments (P4).** Within-session A/B blocks of a few minutes, order randomized per session (ABBA-style counterbalancing), a washout period discarded after each switch (carryover), block-level means instead of per-second values (autocorrelation), blocks rejected when workload markers differ (scene/FPS cap/resolution/background load), one primary metric per experiment with Holm correction when several are reported, sequential stopping with a pre-set alpha-spending rule, and a minimum meaningful effect taken from the per-game noise floor (G0). Nothing starts until the noise floor is measured.
- **Regression alerts (P2, held).** Change-point detection needs the same noise floor to set its false-alarm rate, so it waits on G0.
- **Research track (separate from production).** Game-state recognition without capture, Windows ML/NPU, digital twins. Post-session computer vision only on recordings the user makes, never real-time assistance. Each needs its own feasibility and safety gate before touching production code.
- **Collective learning (future, opt-in).** Local only. `perfcheck/schema.rs` fixes the shape: numbers and closed-list values, no names, paths, hardware names, timestamps, ids or gameplay content. Nothing writes or sends it; any sharing feature is a new decision for the user.
