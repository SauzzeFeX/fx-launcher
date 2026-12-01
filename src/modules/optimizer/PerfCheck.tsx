import { useEffect, useMemo, useRef, useState } from "react";
import { motion } from "motion/react";
import { Pause, Play } from "lucide-react";
import { Activity, ChevronDown, Cpu, ExternalLink, Gauge, ListChecks, Loader2, MonitorPlay, OctagonAlert, Square, Trash2, TriangleAlert } from "lucide-react";
import { Chip, Collapse, Disclosure, EYEBROW, LoadError, Section, Select, Toggle } from "../../components/ui";
import { api, errorText, type AddonStats, type Baseline, type BlackBox, type Drift, type FrameStats, type PerfFinding, type PerfLive, type PerfPoint, type PerfReport, type PerfVerdict, type Place, type PlaceKind, type Presentation, type ProofResult, type Readings, type WarmHint, type WowAddonStatus } from "../../lib/api";
import { formatRelative, formatWhen } from "../../lib/format";
import { useStore } from "../../lib/store";
import { useMotionOn } from "../../lib/motionOn";
import { PROOF_LABEL } from "./Changes";

/**
 * Bottleneck check: measures CPU vs graphics card load while a game runs.
 * Backend: src-tauri/src/modules/perfcheck. Reads Windows counters only.
 */

// Validated (dataviz validator, dark surface): distinct under all CVD types.
const GPU_COLOR = "#338ced";
const CPU_COLOR = "#e76624";
// Stutter markers: a state (something went wrong), so the warning amber.
const STUTTER_COLOR = "#fbbf24";
const FRAME_COLOR = "#a1a1aa";
const SCAN_COLOR = "#38bdf8";
const WAIT_COLOR = "#c4b5fd";
/** WoW place kinds from the FX addon, in the order they're listed. */
const PLACE: Record<PlaceKind, { label: string; color: string }> = {
  city: { label: "City or inn", color: "#f0abfc" },
  world: { label: "Open world", color: "#86efac" },
  dungeon: { label: "Dungeon", color: "#fdba74" },
  raid: { label: "Raid", color: "#fca5a5" },
  pvp: { label: "PvP", color: "#5eead4" },
};
const placeAt = (places: Place[] | undefined, t: number) => places?.find((p) => t >= p.from && t < p.to) ?? null;
const MIN_S = 120;
const GOOD_S = 300;

const VERDICT_LABEL: Record<PerfVerdict, string> = {
  gpu: "Graphics card limit",
  cpu: "Processor limit",
  capped: "Frame-rate limit",
  mixed: "Balanced",
  unknown: "Unclear",
  too_short: "Too short",
};

const CONFIDENCE_LABEL = { high: "Confident", medium: "Fairly sure", low: "Rough guess" } as const;

function mmss(s: number) {
  const m = Math.floor(s / 60);
  return m > 0 ? `${m} min ${String(Math.floor(s % 60)).padStart(2, "0")} s` : `${Math.floor(s)} s`;
}

const pct = (x: number | null | undefined) => (x == null ? "–" : `${Math.round(x)}%`);

export default function PerfCheck({ healthBusy }: { healthBusy: boolean }) {
  const toast = useStore((s) => s.toast);
  const items = useStore((s) => s.items);
  const live = useStore((s) => s.perfLive);
  const version = useStore((s) => s.perfVersion);
  const perfOpen = useStore((s) => s.perfOpen);
  const set = useStore((s) => s.set);
  const [reports, setReports] = useState<PerfReport[]>([]);
  const [open, setOpen] = useState<number | null>(null);
  const [starting, setStarting] = useState(false);
  const [proofs, setProofs] = useState<ProofResult[]>([]);
  const [baselines, setBaselines] = useState<Baseline[]>([]);
  const [wow, setWow] = useState<WowAddonStatus[]>([]);
  const [warm, setWarm] = useState<WarmHint[]>([]);
  // What failed to load, shown where it would have been.
  const [errs, setErrs] = useState<Partial<Record<"reports" | "proofs" | "baselines" | "wow", string>>>({});
  const load = <T,>(key: keyof typeof errs, p: Promise<T>, put: (v: T) => void) =>
    p.then((v) => (put(v), setErrs((e) => ({ ...e, [key]: undefined })))).catch((e) => setErrs((x) => ({ ...x, [key]: errorText(e) })));
  const loadWow = () => load("wow", api.wowAddonStatus(), setWow);
  const loadProofs = () => load("proofs", api.proofResults(), setProofs);

  const games = useMemo(
    () =>
      items
        .filter((i) => !i.hidden)
        .sort((a, b) => Number(b.kind === "game") - Number(a.kind === "game") || (b.lastPlayed ?? 0) - (a.lastPlayed ?? 0) || a.name.localeCompare(b.name)),
    [items],
  );
  const [pick, setPick] = useState<number | null>(null);
  const chosen = pick ?? games[0]?.id ?? null;

  useEffect(() => {
    // A finished check opens via perfOpen (set by the perf-done handler),
    // so a failed check never pops open an older, unrelated report.
    load("reports", api.perfReports(), setReports);
    loadProofs();
    load("baselines", api.perfBaselines(), setBaselines);
    loadWow();
    // A quiet hint: if it can't be read, nothing is shown.
    api.perfWarmUp().then(setWarm, () => setWarm([]));
  }, [version]);

  useEffect(() => {
    if (perfOpen != null) {
      setOpen(perfOpen);
      set({ perfOpen: null });
    }
  }, [perfOpen, set]);

  const start = async () => {
    if (chosen == null) return;
    setStarting(true);
    try {
      const how = await api.perfStart(chosen);
      const name = games.find((g) => g.id === chosen)?.name ?? "The game";
      toast(how === "attached" ? `${name} is already running, so it's being measured now.` : `Starting ${name}. Play normally, then quit the game when you're done.`, "info");
      set({ perfLive: await api.perfStatus() });
    } catch (e) {
      toast(errorText(e), "error");
    } finally {
      setStarting(false);
    }
  };

  const remove = async (id: number) => {
    try {
      await api.perfDeleteReport(id);
      setReports((r) => r.filter((x) => x.id !== id));
      if (open === id) setOpen(null);
    } catch (e) {
      toast(errorText(e), "error");
    }
  };

  // While a check runs, its in-progress save would show as "Didn't finish".
  const liveDraft = live ? reports.find((r) => r.itemId === live.itemId) : undefined;
  const shown = liveDraft?.partial ? reports.filter((r) => r !== liveDraft) : reports;

  return (
    <Section title="Bottleneck check" find="bottleneck-check">
      <p className="px-1 text-body leading-relaxed text-zinc-400">
        Finds out whether your <span className="text-zinc-200">processor</span> or your <span className="text-zinc-200">graphics card</span> is holding a game back,
        and what to do about it. Pick a game, play normally for 5 to 10 minutes, then quit. The result shows up here. It only watches from outside the game,
        through Windows' own performance counters and frame timing: nothing is added to or changed in the game.
      </p>

      {live ? (
        <LiveCard live={live} />
      ) : games.length === 0 ? (
        <p className="px-1 text-sm text-zinc-500">Add a game to your library first.</p>
      ) : (
        <div className="flex flex-wrap items-center gap-3 rounded-xl bg-white/[0.03] px-4 py-3 inner-line">
          <label className="sr-only" htmlFor="perf-game">
            Game to check
          </label>
          <Select id="perf-game" value={chosen ?? ""} onChange={(e) => setPick(Number(e.target.value))} size="lg" className="min-w-0 flex-1">
            {games.map((g) => (
              <option key={g.id} value={g.id} className="bg-zinc-900">
                {g.name}
                {g.kind !== "game" ? " (app)" : ""}
              </option>
            ))}
          </Select>
          <button className="btn btn-primary" onClick={start} disabled={starting || healthBusy || chosen == null}>
            {starting ? <Loader2 size={15} className="animate-spin" /> : <MonitorPlay size={15} />} Play & check
          </button>
          {healthBusy && <p className="basis-full text-small text-zinc-400">Wait for Check my PC to finish first, so it doesn't disturb the readings.</p>}
          {(() => {
            const w = warm.find((h) => h.itemId === chosen);
            return (
              w && (
                <p className="basis-full text-small text-zinc-400">
                  First session since {WARM_UP_WHAT[w.why] ?? WARM_UP_WHAT.driver_game}. Games often rebuild their shader caches then, so it may stutter more,
                  and it won't count toward the normal range.
                </p>
              )
            );
          })()}
          <p className="basis-full text-small text-zinc-500">Already playing? Pick the game anyway: it's measured without starting it again.</p>
        </div>
      )}

      {errs.wow && <LoadError what="the WoW addon status" error={errs.wow} />}
      <WowAddons statuses={wow} reload={loadWow} />

      {errs.baselines && <LoadError what="each game's normal range" error={errs.baselines} />}
      <NormalRange baselines={baselines} />

      {(live?.itemId ?? chosen) != null && <OverTime itemId={(live?.itemId ?? chosen)!} reports={reports} proofs={proofs} />}

      {errs.reports && <LoadError what="your measured sessions" error={errs.reports} />}
      {errs.proofs && <LoadError what="whether your changes helped" error={errs.proofs} />}

      {shown.length > 0 && (
        <div className="grid gap-2">
          {shown.map((r) => (
            <ReportRow
              key={r.id}
              r={r}
              proofs={proofs}
              wow={wow.find((w) => w.itemId === r.itemId)}
              usual={baselines.find((b) => b.itemId === r.itemId && b.floor != null && b.avgFps != null)}
              reloadWow={loadWow}
              open={open === r.id}
              onToggle={() => setOpen(open === r.id ? null : r.id)}
              onDelete={() => remove(r.id)}
            />
          ))}
        </div>
      )}
    </Section>
  );
}

const WARM_UP_WHAT: Record<string, string> = {
  driver: "your graphics driver was updated",
  game: "the game was updated",
  driver_game: "your graphics driver and the game were updated",
};

function LiveCard({ live }: { live: PerfLive }) {
  const toast = useStore((s) => s.toast);
  const [confirm, setConfirm] = useState(false);
  const [stopping, setStopping] = useState(false);
  const progress = Math.min(1, live.measuredS / GOOD_S);

  const finish = async () => {
    if (!live.auto && live.phase !== "waiting" && live.measuredS < MIN_S && !confirm) {
      setConfirm(true);
      return;
    }
    setStopping(true);
    try {
      await api.perfStop();
    } catch (e) {
      toast(errorText(e), "error");
      setStopping(false);
    }
  };

  let status: string;
  if (live.auto) status = "Measuring in the background while you play. Nothing to do: just play.";
  else if (live.phase === "waiting") status = `Waiting for ${live.game} to start… Launchers and updates can take a minute.`;
  else if (live.phase === "warming") status = "Game started. Skipping the first few seconds of loading…";
  else if (live.measuredS < MIN_S) status = "Measuring. Keep playing: at least 2 minutes are needed for a result.";
  else if (live.measuredS < GOOD_S) status = "Enough for a first result. A few more minutes makes it more reliable.";
  else status = "Plenty measured. Quit the game whenever you like and the result appears here.";

  const warning =
    live.phase === "measuring" && !live.inFront
      ? "The game isn't the window in front, so this time isn't counted. Switch back to the game."
      : live.phase === "measuring" && live.idle
        ? "No input for a while. Time away from the game isn't counted."
        : null;

  return (
    <motion.div initial={{ opacity: 0, y: 6 }} animate={{ opacity: 1, y: 0 }} className="grid gap-3 rounded-xl bg-accent-500/[0.07] px-4 py-3.5 inner-line">
      <div className="flex items-center gap-3">
        <Activity size={17} className="shrink-0 animate-pulse text-accent-300" />
        <div className="min-w-0 flex-1">
          <div className="truncate text-lead font-medium text-zinc-100">
            {live.auto ? "Measuring" : "Checking"} {live.game}
          </div>
          <div className="text-body text-zinc-400">{status}</div>
          {live.warmUp && (
            <div className="mt-1 text-small text-zinc-400">
              First session since {WARM_UP_WHAT[live.warmUp] ?? WARM_UP_WHAT.driver_game}. Games often rebuild their shader caches then, so expect more
              stutter than usual. This session won't count toward the game's normal range.
            </div>
          )}
          {live.wifi && (
            <div className="mt-1 flex flex-wrap gap-1.5">
              <Chip>Wi-Fi logging on</Chip>
              {live.scanHold && <Chip>Wi-Fi scans held</Chip>}
            </div>
          )}
          {live.net && (live.net.pauseMs != null || live.net.steady || live.net.rttMs != null) && (
            <div className="mt-1 text-small text-zinc-400 tabular-nums">
              {[
                live.net.pauseMs != null ? `Game data paused for ${seconds(live.net.pauseMs)} just now` : live.net.steady ? "Connection steady" : null,
                live.net.rttMs != null ? `${live.net.rttMs} ms round trip` : null,
              ]
                .filter(Boolean)
                .join(" · ")}
            </div>
          )}
        </div>
        <button className="btn !py-1 text-small" onClick={finish} disabled={stopping}>
          {stopping ? <Loader2 size={13} className="animate-spin" /> : <Square size={12} />} {live.auto ? "Stop measuring" : "Finish check"}
        </button>
      </div>

      {live.phase !== "waiting" && (
        <>
          <div>
            <div className="mb-1 flex justify-between text-small text-zinc-500">
              <span>Gameplay counted: {mmss(live.measuredS)}</span>
              <span>Needs 2 min, 5 min+ is best</span>
            </div>
            <div className="relative h-1.5 overflow-hidden rounded-full bg-white/[0.06]" role="progressbar" aria-valuenow={Math.round(progress * 100)} aria-valuemin={0} aria-valuemax={100}>
              <div className="h-full rounded-full bg-accent-400 transition-[width] duration-700" style={{ width: `${progress * 100}%` }} />
              <div className="absolute top-0 h-full w-px bg-zinc-400/60" style={{ left: `${(MIN_S / GOOD_S) * 100}%` }} />
            </div>
          </div>
          <div className="flex flex-wrap gap-x-6 gap-y-1 text-body">
            <LiveNum color={GPU_COLOR} label="Graphics card" value={live.gpu} />
            <LiveNum color={CPU_COLOR} label="Busiest processor thread" value={live.thread} />
            <LiveNum label="Whole processor" value={live.cpu} />
            {live.fps != null && (
              <span className="flex items-center gap-1.5 text-zinc-400">
                FPS<span className="w-9 text-right font-medium text-zinc-100 tabular-nums">{Math.round(live.fps)}</span>
              </span>
            )}
          </div>
        </>
      )}

      {warning && (
        <div className="flex items-start gap-2 text-body text-amber-300">
          <TriangleAlert size={14} className="mt-0.5 shrink-0" /> {warning}
        </div>
      )}
      {confirm && (
        <div className="flex flex-wrap items-center gap-2 rounded-lg bg-black/20 px-3 py-2 text-body text-zinc-300">
          Only {mmss(live.measuredS)} counted so far, which isn't enough for a result. Finish anyway?
          <button className="btn !py-0.5 text-small" onClick={finish}>
            Finish anyway
          </button>
          <button className="btn btn-primary !py-0.5 text-small" onClick={() => setConfirm(false)}>
            Keep measuring
          </button>
        </div>
      )}
      <p className="text-small text-zinc-500">Finishing the check doesn't close your game.</p>
    </motion.div>
  );
}

function LiveNum({ label, value, color }: { label: string; value: number | null; color?: string }) {
  return (
    <span className="flex items-center gap-1.5 text-zinc-400">
      {color && <span className="size-2 rounded-full" style={{ background: color }} />}
      {label}
      <span className="w-9 text-right font-medium text-zinc-100 tabular-nums">{pct(value)}</span>
    </span>
  );
}

function VerdictIcon({ v }: { v: PerfVerdict }) {
  if (v === "gpu") return <MonitorPlay size={17} style={{ color: GPU_COLOR }} className="shrink-0" />;
  if (v === "cpu") return <Cpu size={17} style={{ color: CPU_COLOR }} className="shrink-0" />;
  return <Gauge size={17} className="shrink-0 text-zinc-400" />;
}

function ReportRow({
  r,
  proofs,
  wow,
  usual,
  reloadWow,
  open,
  onToggle,
  onDelete,
}: {
  r: PerfReport;
  proofs: ProofResult[];
  wow?: WowAddonStatus;
  usual?: Baseline;
  reloadWow: () => void;
  open: boolean;
  onToggle: () => void;
  onDelete: () => void;
}) {
  return (
    <div className="rounded-xl bg-white/[0.03] inner-line">
      <button className="flex w-full items-center gap-3 px-4 py-2.5 text-left" onClick={onToggle} aria-expanded={open}>
        <VerdictIcon v={r.verdict} />
        <span className="min-w-0 flex-1 truncate text-body text-zinc-200">{r.game}</span>
        {r.warmUp && <span className="text-cap text-zinc-500">Warm-up</span>}
        {r.auto && <span className="text-cap text-zinc-500">While playing</span>}
        <span className="text-small text-zinc-300">{VERDICT_LABEL[r.verdict]}</span>
        <span className="w-24 text-right text-small text-zinc-500">{formatRelative(r.createdAt)}</span>
        <ChevronDown size={14} className={`text-zinc-500 transition-transform ${open ? "" : "-rotate-90"}`} />
      </button>
      <Collapse open={open}>
        <ReportView r={r} proofs={proofs} wow={wow} usual={usual} reloadWow={reloadWow} onDelete={onDelete} />
      </Collapse>
    </div>
  );
}

function ReportView({
  r,
  proofs,
  wow,
  usual,
  reloadWow,
  onDelete,
}: {
  r: PerfReport;
  proofs: ProofResult[];
  wow?: WowAddonStatus;
  /** The game's normal range, once it's known. */
  usual?: Baseline;
  reloadWow: () => void;
  onDelete: () => void;
}) {
  const [details, setDetails] = useState(false);
  const [sure, setSure] = useState(false);
  const since = proofs.flatMap((p) => p.games.filter((g) => g.afterIds.includes(r.id) && g.verdict !== "not_enough").map((g) => ({ id: p.experiment.id, label: p.experiment.label, g })));
  const important = r.findings.filter((f) => f.important);
  const other = r.findings.filter((f) => !f.important);
  const s = r.stats;
  const p = s.presentation;
  const measuredOnly =
    p != null || s.avgPerfLimit != null || s.avgDpc != null || s.avgHardFaults != null || s.peakSharedVramMb != null || s.netRttMs != null || s.netPauseMs != null || s.netResends != null;
  const shareRows: [string, number][] = (
    [
      ["Graphics card was the limit", r.shares.gpu],
      ["Processor was the limit", r.shares.cpu],
      ["Neither maxed (frame-rate limit)", r.shares.capped],
      ["Balanced", r.shares.balanced],
      ["Unclear", r.shares.unknown],
    ] as [string, number][]
  ).filter(([, v]) => v >= 0.01);

  return (
    <div className="grid gap-4 border-t border-white/[0.05] px-4 pt-3.5 pb-4">
      <div>
        <div className="flex flex-wrap items-center gap-2">
          <h3 className="text-[15px] font-semibold text-zinc-50">{r.headline}</h3>
          {r.verdict !== "too_short" && r.verdict !== "unknown" && <Chip>{CONFIDENCE_LABEL[r.confidence]}</Chip>}
          {r.partial && <Chip tone="warn">Didn't finish</Chip>}
        </div>
        <p className="mt-1 text-body leading-relaxed text-zinc-300">{r.summary}</p>
        {since.map(({ id, label, g }) => (
          <p key={id} className="mt-1 text-body text-zinc-400">
            <span className="text-zinc-200">Since “{label}”:</span> {g.text}
          </p>
        ))}
      </div>

      {important.length > 0 && (
        <div className="grid gap-2">
          <div className={EYEBROW}>Fix this first</div>
          {important.map((f) => (
            <FindingCard key={f.id} f={f} />
          ))}
        </div>
      )}

      {r.tips.length > 0 && (
        <ul className="grid list-disc gap-1 pl-5 text-body leading-relaxed text-zinc-300">
          {r.tips.map((t) => (
            <li key={t}>{t}</li>
          ))}
        </ul>
      )}

      {s.frames && <FrameRow f={s.frames} p={p} usual={usual} />}
      {r.drift && <DriftLine d={r.drift} />}
      {p?.frameGen && p.frameGenShare != null && (
        <p className="rounded-lg bg-amber-400/10 px-3 py-2 text-small text-amber-200 inner-line">
          Frame generation was on ({p.frameGen}): it made {Math.round(p.frameGenShare * 100)}% of the frames. The FPS here
          counts those frames too, so it reads higher than what the game itself drew.
        </p>
      )}

      {r.apps && r.apps.length > 0 && (
        <p className="text-small text-zinc-500">
          Also running while you played: {r.apps.join(", ")}. That isn't proof they slowed the game. If this list changes and stays
          changed, FX notices and compares the sessions under Changes.
        </p>
      )}

      {other.length > 0 && (
        <div className="grid gap-2">
          <div className={EYEBROW}>Also found</div>
          {other.map((f) => (
            <FindingCard key={f.id} f={f} />
          ))}
        </div>
      )}

      {r.addons ? null : wow?.state === "missing" || wow?.state === "outdated" ? (
        <WowAddonAlert s={wow} reload={reloadWow} />
      ) : wow?.state === "installed" ? (
        <p className="text-small text-zinc-500">
          No addon times for this session. WoW saves them when you log out, exit or /reload, so a check stopped while you're
          still logged in has none.
        </p>
      ) : null}

      <section>
        <Disclosure open={details} onToggle={() => setDetails((d) => !d)} title="Details" />
        <Collapse open={details} className="grid gap-3 pt-3">
            {r.verdict !== "too_short" && shareRows.length > 0 && (
              <div className="grid gap-1.5">
                <div className={EYEBROW}>Share of your gameplay</div>
                {shareRows.map(([label, v]) => (
                  <ShareBar key={label} label={label} v={v} />
                ))}
              </div>
            )}
            {p && r.verdict !== "too_short" && <FrameSplit p={p} />}

            {r.timeline.length > 1 && <Timeline points={r.timeline} />}
            {r.timeline.some((p) => p.worstMs != null) && <FrameTimeline points={r.timeline} places={r.places} />}
            {r.blackBox && r.blackBox.moments.length > 0 && <StutterMoments bb={r.blackBox} places={r.places} />}

            <div className="grid grid-cols-[auto_1fr] gap-x-6 gap-y-1 rounded-lg bg-black/20 px-3 py-2.5 text-body">
              <Stat label="Played">{mmss(r.sessionS)}</Stat>
              <Stat label="Gameplay counted">{mmss(r.measuredS)}</Stat>
              {s.gpuName && <Stat label="Graphics card">{s.gpuName}</Stat>}
              {s.cpuName && <Stat label="Processor">{s.cpuName}</Stat>}
              <Stat label="Average graphics card load">{pct(s.avgGpu)}</Stat>
              <Stat label="Average busiest thread">{pct(s.avgThread)}</Stat>
              <Stat label="Average whole processor">{pct(s.avgCpu)}</Stat>
              {s.peakVram != null && <Stat label="Most video memory used">{pct(s.peakVram)}</Stat>}
              {s.peakRam != null && <Stat label="Most RAM used">{pct(s.peakRam)}</Stat>}
              {s.peakSharedVramMb != null && s.peakSharedVramMb >= 1 && (
                <Stat label="Graphics card borrowed from RAM">up to {Math.round(s.peakSharedVramMb)} MB</Stat>
              )}
              {s.avgPerfLimit != null && <Stat label="Processor speed was limited by">{pct(s.avgPerfLimit)} on average</Stat>}
              {s.avgDpc != null && <Stat label="Processor time in drivers (DPC)">{s.avgDpc.toFixed(1)}%</Stat>}
              {s.avgHardFaults != null && <Stat label="Memory read back from disk">{Math.round(s.avgHardFaults)} pages/s</Stat>}
              {p?.shownFps != null && (
                <Stat label="Frames shown on screen">
                  {Math.round(p.shownFps)} FPS{p.shownLow1Fps != null ? `, 1% low ${Math.round(p.shownLow1Fps)}` : ""}
                </Stat>
              )}
              {p?.droppedShare != null && <Stat label="Frames never shown">{(p.droppedShare * 100).toFixed(1)}%</Stat>}
              {p?.pacingMs != null && <Stat label="Frame pacing (typical jitter)">{p.pacingMs.toFixed(2)} ms</Stat>}
              {p?.animErrorMs != null && (
                <Stat label="Motion smoothness (timing error)">
                  {p.animErrorMs.toFixed(2)} ms typical{p.animErrorP95Ms != null ? `, ${p.animErrorP95Ms.toFixed(2)} ms worst 5%` : ""}
                </Stat>
              )}
              {p?.presentMode && (
                <Stat label="Presentation mode">
                  {p.presentMode}
                  {p.presentModeShare != null ? ` (${Math.round(p.presentModeShare * 100)}% of frames)` : ""}
                </Stat>
              )}
              {s.wifiSignal != null && <Stat label="Wi-Fi signal (typical)">{Math.round(s.wifiSignal)} dBm</Stat>}
              {s.wifiRetry != null && <Stat label="Wi-Fi data resent (typical)">{Math.round(s.wifiRetry)}%</Stat>}
              {s.wifiSearches != null && <Stat label="Wi-Fi searched for networks">{s.wifiSearches === 1 ? "once" : `${s.wifiSearches} times`}</Stat>}
              {s.netRttMs != null && <Stat label="Game connection round trip (typical)">{Math.round(s.netRttMs)} ms</Stat>}
              {s.netPauseMs != null && <Stat label="Longest wait for game data">{waitText(s.netPauseMs)}</Stat>}
              {s.netResends != null && (
                <Stat label="Game data resent">{s.netResends === 0 ? "never" : s.netResends === 1 ? "once" : `${s.netResends} times`}</Stat>
              )}
              {s.fxCpu != null && (
                <Stat label="FX Launcher itself used">
                  {s.fxCpu < 0.1 ? "under 0.1" : s.fxCpu.toFixed(1)}% processor{s.fxMemMb != null ? `, ${Math.round(s.fxMemMb)} MB` : ""}
                </Stat>
              )}
              {measuredOnly && (
                <p className="col-span-2 pt-1 text-cap text-zinc-500">
                  Processor limit, driver, disk-paging, frame-delivery, motion, latency and game-connection lines are measurements only. They
                  don't change the verdict above yet.
                </p>
              )}
            </div>

            {r.addons && <AddonTimes a={r.addons} />}
          </Collapse>
      </section>

      {r.notes.length > 0 && (
        <ul className="grid gap-0.5 text-small text-zinc-500">
          {r.notes.map((n) => (
            <li key={n}>{n}</li>
          ))}
        </ul>
      )}

      <div>
        {/* Deleting can't be undone, so it takes a second click. */}
        <button className="btn !py-1 text-small" onClick={sure ? onDelete : () => setSure(true)} onBlur={() => setSure(false)}>
          <Trash2 size={13} /> {sure ? "Click again to delete" : "Delete this result"}
        </button>
      </div>
    </div>
  );
}

const READING_ROWS: [keyof Readings, string, (v: number) => string][] = [
  ["gpu", "Graphics card load", (v) => `${Math.round(v)}%`],
  ["thread", "Busiest game thread", (v) => `${Math.round(v)}%`],
  ["cpu", "Whole processor", (v) => `${Math.round(v)}%`],
  ["disk", "Game drive busy", (v) => `${Math.round(v)}%`],
  ["hardFaults", "Memory read from disk", (v) => `${Math.round(v)}/s`],
  ["dpc", "Driver time (DPC)", (v) => `${v.toFixed(1)}%`],
  ["perfLimit", "Processor speed limited", (v) => `${Math.round(v)}%`],
  ["ram", "RAM used", (v) => `${Math.round(v)}%`],
  ["wifiSignal", "Wi-Fi signal", (v) => `${Math.round(v)} dBm`],
  ["wifiRetry", "Wi-Fi data resent", (v) => `${Math.round(v)}%`],
  ["netRtt", "Game connection round trip", (v) => `${Math.round(v)} ms`],
  ["netPause", "Wait for game data", (v) => waitText(v)],
];

/** A wait in ms, in seconds once it's a second or more. */
function waitText(ms: number) {
  return ms >= 1000 ? `${(ms / 1000).toFixed(1)} s` : `${Math.round(ms)} ms`;
}

const KIND_LABEL = { gpu: "the graphics card was busiest", cpu: "the processor was busiest", balanced: "neither was clearly busiest" } as const;

const SLOWER_LABEL = { typical: "typical frames", low1: "the slowest 1% of frames", low01: "the slowest 0.1% of frames" } as const;

/** Display only: the last session's hitches against the game's usual allowance. */
function SmoothnessLine({ s }: { s: NonNullable<Baseline["smoothness"]> }) {
  const [allow, last] = [Math.round(s.allowancePerHour), Math.round(s.lastPerHour)];
  return (
    <span className="block text-small text-zinc-500">
      FX counts up to about {allow} hitches (frames of 50 ms or more) an hour as normal for this game; the last counted session had {last},{" "}
      {last > allow ? "more than usual" : "within that"}.
      {s.slower.length > 0 && ` Slower than usual: ${s.slower.map((k) => SLOWER_LABEL[k]).join(", ")}.`}
    </span>
  );
}

/** Shadow only: would comparing like with like narrow the normal range? */
function LikeForLikeLine({ l }: { l: NonNullable<Baseline["likeForLike"]> }) {
  const pct = (x: number) => `${Math.round(x * 100)}%`;
  return (
    <span className="block text-small text-zinc-500">
      Looking only at moments when {KIND_LABEL[l.kind]}, FPS gives or takes about {pct(l.fps)} between sessions, against {pct(l.allFps)} for all
      moments in the same {l.sessions} sessions. Not used for verdicts yet.
    </span>
  );
}

/** Display only: an app that ran in clearly worse sessions. Worded as a pattern, never a cause. */
function AppPatternLine({ a }: { a: NonNullable<Baseline["appPatterns"]>[number] }) {
  const fps = (m: typeof a.with) => `${Math.round(m.avgFps)} FPS (1% low ${Math.round(m.low1Fps)})`;
  // Only a gap worth reading: "0.3 against 0.2 hitches" says nothing.
  const hitches = a.with.hitchesPerMin - a.without.hitchesPerMin >= 0.5;
  return (
    <span className="block text-small text-zinc-500">
      Sessions with {a.app} running averaged {fps(a.with)}
      {hitches ? ` and ${a.with.hitchesPerMin.toFixed(1)} hitches a minute` : ""}, against {fps(a.without)}
      {hitches ? ` and ${a.without.hitchesPerMin.toFixed(1)}` : ""} without it ({a.withN} and {a.withoutN} sessions). That's a pattern,
      not proof {a.app} was the cause: other things can differ between those sessions.
    </span>
  );
}

/** The sign seen at the most stutter moments, when it's at least two of them. */
function commonSign(moments: BlackBox["moments"]): { sign: string; n: number } | null {
  const count = new Map<string, number>();
  for (const m of moments) for (const s of m.signs ?? []) count.set(s, (count.get(s) ?? 0) + 1);
  let best: { sign: string; n: number } | null = null;
  for (const [sign, n] of count) if (n >= 2 && (!best || n > best.n)) best = { sign, n };
  return best;
}

const SLOW_FRAME = { card_busy: "Card busy", card_waited: "Card waiting", held: "Held back", unclear: "Unclear" } as const;
const seconds = (ms: number) => `${(ms / 1000).toFixed(1)} s`;

/** The worst stutter seconds, next to what was usual. Describes, doesn't diagnose. */
function StutterMoments({ bb, places }: { bb: BlackBox; places?: Place[] }) {
  const [open, setOpen] = useState(false);
  const rows = READING_ROWS.filter(([k]) => bb.usual[k] != null || bb.moments.some((m) => m.at[k] != null));
  const cell = (v: number | null | undefined, f: (v: number) => string) => (v == null ? "–" : f(v));
  const common = commonSign(bb.moments);
  const kinds = bb.moments.some((m) => m.slowFrame);
  const waits = bb.moments.some((m) => m.waitMs != null);
  return (
    <div>
      <Disclosure open={open} onToggle={() => setOpen((o) => !o)} title="Around the worst stutters" />
      {common && (
        <p className="pt-1 text-small text-zinc-400">
          Stood out at {common.n} of the {bb.moments.length} worst stutters: {common.sign}. That may be related, or a coincidence.
        </p>
      )}
      <Collapse open={open} className="grid gap-1.5 pt-1.5">
          <p className="text-small text-zinc-500">
            What the PC was doing in those seconds, next to what was usual this session. Something that stands out may
            be related, or may be a coincidence.
          </p>
          <div className="overflow-x-auto">
            <table className="text-small tabular-nums">
              <thead>
                <tr className="text-zinc-500">
                  <th className="pr-4 text-left font-normal" />
                  <th className="pr-4 text-right font-normal">Usual</th>
                  {bb.moments.map((m) => (
                    <th key={m.t} className="pr-4 text-right font-normal">
                      {mmss(m.t)}
                    </th>
                  ))}
                </tr>
              </thead>
              <tbody className="text-zinc-200">
                {(places?.length ?? 0) > 0 && (
                  <tr>
                    <td className="pr-4 whitespace-nowrap text-zinc-500">Where</td>
                    <td className="pr-4 text-right">–</td>
                    {bb.moments.map((m) => {
                      const p = placeAt(places, m.t);
                      return (
                        <td key={m.t} className="pr-4 text-right whitespace-nowrap">
                          {p ? PLACE[p.kind].label : "–"}
                        </td>
                      );
                    })}
                  </tr>
                )}
                {bb.moments.some((m) => m.signs?.length) && (
                  <tr>
                    <td className="pr-4 align-top whitespace-nowrap text-zinc-500">Stood out</td>
                    <td className="pr-4 text-right align-top">–</td>
                    {bb.moments.map((m) => (
                      <td key={m.t} className="pr-4 text-right align-top text-zinc-100">
                        {m.signs?.length ? m.signs.map((s) => <div key={s}>{s}</div>) : "–"}
                      </td>
                    ))}
                  </tr>
                )}
                <tr>
                  <td className="pr-4 whitespace-nowrap text-zinc-500">Slowest frame</td>
                  <td className="pr-4 text-right">–</td>
                  {bb.moments.map((m) => (
                    <td key={m.t} className="pr-4 text-right">
                      {m.worstMs.toFixed(0)} ms
                    </td>
                  ))}
                </tr>
                {kinds && (
                  <tr>
                    <td className="pr-4 whitespace-nowrap text-zinc-500">Slowest frame was</td>
                    <td className="pr-4 text-right">–</td>
                    {bb.moments.map((m) => (
                      <td key={m.t} className="pr-4 text-right whitespace-nowrap">
                        {m.slowFrame ? SLOW_FRAME[m.slowFrame] : "–"}
                      </td>
                    ))}
                  </tr>
                )}
                {waits && (
                  <tr>
                    <td className="pr-4 whitespace-nowrap text-zinc-500">Around a wait for game data</td>
                    <td className="pr-4 text-right">–</td>
                    {bb.moments.map((m) => (
                      <td key={m.t} className="pr-4 text-right whitespace-nowrap">
                        {m.waitMs != null ? `Yes, ${seconds(m.waitMs)} wait` : "–"}
                      </td>
                    ))}
                  </tr>
                )}
                {rows.map(([k, label, f]) => (
                  <tr key={k}>
                    <td className="pr-4 whitespace-nowrap text-zinc-500">{label}</td>
                    <td className="pr-4 text-right">{cell(bb.usual[k], f)}</td>
                    {bb.moments.map((m) => (
                      <td key={m.t} className="pr-4 text-right">
                        {cell(m.at[k], f)}
                      </td>
                    ))}
                  </tr>
                ))}
                {bb.moments.some((m) => m.wifiScan != null) && (
                  <tr>
                    <td className="pr-4 whitespace-nowrap text-zinc-500">Wi-Fi searching for networks</td>
                    <td className="pr-4 text-right">–</td>
                    {bb.moments.map((m) => (
                      <td key={m.t} className="pr-4 text-right">
                        {m.wifiScan == null ? "–" : m.wifiScan ? "Yes" : "No"}
                      </td>
                    ))}
                  </tr>
                )}
                <tr>
                  <td className="pr-4 align-top whitespace-nowrap text-zinc-500">Busiest other program</td>
                  <td className="pr-4 text-right align-top">–</td>
                  {bb.moments.map((m) => (
                    <td key={m.t} className="pr-4 text-right align-top">
                      {m.topProgram ? (
                        <>
                          <div className="ml-auto max-w-[8rem] break-words">{m.topProgram}</div>
                          <div className="text-zinc-500">{(m.topProgramCpu ?? 0).toFixed(1)}%</div>
                        </>
                      ) : (
                        "–"
                      )}
                    </td>
                  ))}
                </tr>
              </tbody>
            </table>
          </div>
          {kinds && (
            <p className="text-small text-zinc-500">
              Card busy: the graphics card worked most of the frame. Card waiting: the card sat idle, waiting on the game.
              Held back: the frame was ready but waited to be shown, for example by V-Sync, a frame cap or a full queue.
              Freezes longer than 0.65 s aren't split.
            </p>
          )}
          {waits && (
            <p className="text-small text-zinc-500">
              The game's connections also went quiet then: no data arrived for a while. FX saw both within about a
              second; it can't tell which came first or whether one caused the other.
            </p>
          )}
        </Collapse>
    </div>
  );
}

function ShareBar({ label, v, dim }: { label: string; v: number; dim?: boolean }) {
  return (
    <div className="grid grid-cols-[minmax(0,14rem)_1fr_3rem] items-center gap-3 text-body">
      <span className="truncate text-zinc-400">{label}</span>
      <div className="h-2 rounded-full bg-white/[0.05]">
        <div className={`h-full rounded-full ${dim ? "bg-zinc-400/40" : "bg-zinc-300/70"}`} style={{ width: `${Math.max(2, v * 100)}%` }} />
      </div>
      <span className="text-right text-zinc-200 tabular-nums">{Math.round(v * 100)}%</span>
    </div>
  );
}

/** A per-frame reading from frame timing, shown beside the load-based verdict. Display only. */
function FrameSplit({ p }: { p: Presentation }) {
  const rows = (
    [
      ["Graphics card busy most of the frame", p.gpuLimitedShare],
      ["Graphics card waited on the game", p.cardWaitedShare],
      ["Game held back handing frames over", p.heldShare],
    ] as [string, number | null | undefined][]
  ).filter((r): r is [string, number] => r[1] != null);
  if (!rows.length) return null;
  return (
    <div className="grid gap-1.5">
      <div className={EYEBROW}>Share of frames, from frame timing</div>
      {rows.map(([label, v]) => (
        <ShareBar key={label} label={label} v={v} dim />
      ))}
      <p className="text-cap text-zinc-500">
        Measured only: the verdict above comes from load and doesn't use these, so the two can differ. “Waited on the game” can be the
        game's own work or its frame-rate cap; the timing can't tell which. “Held back” means V-Sync, a cap or a full queue.
      </p>
    </div>
  );
}

function Stat({ label, children }: { label: string; children: React.ReactNode }) {
  return (
    <div className="contents">
      <span className="text-zinc-500">{label}</span>
      <span className="truncate text-zinc-200 select-text">{children}</span>
    </div>
  );
}

function FindingCard({ f }: { f: PerfFinding }) {
  const toast = useStore((s) => s.toast);
  const [steps, setSteps] = useState(f.important);
  return (
    <div className="flex items-start gap-3 rounded-lg bg-white/[0.03] px-3.5 py-2.5 inner-line">
      {f.important ? <OctagonAlert size={16} className="mt-0.5 shrink-0 text-amber-400" /> : <TriangleAlert size={16} className="mt-0.5 shrink-0 text-sky-300" />}
      <div className="min-w-0 flex-1">
        <div className="text-body font-medium text-zinc-100">{f.title}</div>
        <p className="mt-0.5 text-body leading-relaxed text-zinc-400 select-text">{f.detail}</p>
        <div className="mt-2 flex flex-wrap gap-2">
          {f.link && (
            <button className="btn !py-1 text-small" onClick={() => api.healthOpenLink(f.link!).catch((e) => toast(errorText(e), "error"))}>
              <ExternalLink size={13} /> {f.id === "wrong_gpu" ? "Open Graphics settings" : "Open Power settings"}
            </button>
          )}
          {f.steps.length > 0 && (
            <button className="btn !py-1 text-small" onClick={() => setSteps(!steps)}>
              <ListChecks size={13} /> {steps ? "Hide steps" : "What to do"}
            </button>
          )}
        </div>
        {steps && (
          <ol className="mt-2 grid list-decimal gap-1 pl-5 text-body text-zinc-300 select-text">
            {f.steps.map((s) => (
              <li key={s}>{s}</li>
            ))}
          </ol>
        )}
      </div>
    </div>
  );
}

// Axis labels: zinc-400, readable at 10px on the dark panel (zinc-500 was too faint).
const AXIS_COLOR = "#a1a1aa";
type Pad = { l: number; r: number; t: number; b: number };

/** Steps for the time labels, in seconds: the smallest that fits five labels or fewer is used. */
const TICK_STEPS = [1, 2, 5, 10, 15, 30, 60, 120, 300, 600, 900, 1200, 1800, 3600, 7200, 14400];

/** Time labels on whole steps (0, 2, 4, 6 min), not fractions of the session (0, 2, 5, 7 min). */
function timeTicks(tMax: number): { ticks: number[]; step: number } {
  if (!(tMax > 0)) return { ticks: [0], step: 60 };
  const step = TICK_STEPS.find((s) => tMax / s <= 5) ?? Math.ceil(tMax / 5 / 3600) * 3600;
  const ticks: number[] = [];
  for (let t = 0; t <= tMax + 1e-6; t += step) ticks.push(t);
  return { ticks, step };
}

function tickLabel(t: number, step: number): string {
  if (step < 60) return `${Math.floor(t / 60)}:${String(Math.round(t) % 60).padStart(2, "0")}`;
  return `${Math.round(t / 60)} min`;
}

/** The two session charts' frame: grid lines labelled on the left, time labels on whole steps along the bottom. */
function ChartAxes({ W, H, pad, tMax, x, y, grid, unit }: { W: number; H: number; pad: Pad; tMax: number; x: (t: number) => number; y: (v: number) => number; grid: number[]; unit: string }) {
  const { ticks, step } = timeTicks(tMax);
  return (
    <>
      {grid.map((v) => (
        <g key={v}>
          <line x1={pad.l} x2={W - pad.r} y1={y(v)} y2={y(v)} stroke="rgba(255,255,255,0.07)" strokeWidth={1} />
          <text x={pad.l - 6} y={y(v) + 3.5} textAnchor="end" fontSize={10} fill={AXIS_COLOR}>
            {v}
            {unit}
          </text>
        </g>
      ))}
      {ticks.map((t) => (
        <text key={t} x={x(t)} y={H - 6} textAnchor={t === 0 ? "start" : x(t) > W - pad.r - 24 ? "end" : "middle"} fontSize={10} fill={AXIS_COLOR}>
          {tickLabel(t, step)}
        </text>
      ))}
    </>
  );
}

/** The session point nearest the pointer; spread `svg` onto the chart's <svg>. */
function useChartHover(points: PerfPoint[], W: number, pad: Pad, tMax: number) {
  const ref = useRef<SVGSVGElement>(null);
  const [hover, setHover] = useState<number | null>(null);
  const onPointerMove = (e: React.PointerEvent) => {
    const r = ref.current?.getBoundingClientRect();
    if (!r) return;
    const t = ((((e.clientX - r.left) / r.width) * W - pad.l) / (W - pad.l - pad.r)) * tMax;
    let best = 0;
    points.forEach((p, i) => {
      if (Math.abs(p.t - t) < Math.abs(points[best].t - t)) best = i;
    });
    setHover(best);
  };
  return { hp: hover != null ? points[hover] : null, svg: { ref, onPointerMove, onPointerLeave: () => setHover(null) } };
}

/** Replays a session across its chart: a cursor that walks the whole trace in
 *  about 3 seconds, pausable, and a scrubber to put it anywhere. */
function useReplay(count: number) {
  const motionOn = useMotionOn();
  const [at, setAt] = useState<number | null>(null);
  const [playing, setPlaying] = useState(false);
  const frame = useRef(0);
  useEffect(() => () => cancelAnimationFrame(frame.current), []);
  const last = count - 1;
  const stop = () => {
    cancelAnimationFrame(frame.current);
    frame.current = 0;
    setPlaying(false);
  };
  const toggle = () => {
    if (playing) return stop();
    // Reduced motion: no walk, straight to the end.
    if (!motionOn) return setAt(last);
    const from = at != null && at < last ? at : 0;
    const ms = (3000 * (last - from)) / last;
    const t0 = performance.now();
    setPlaying(true);
    const tick = (now: number) => {
      const k = Math.min(1, (now - t0) / ms);
      setAt(Math.round(from + k * (last - from)));
      if (k < 1) frame.current = requestAnimationFrame(tick);
      else stop();
    };
    frame.current = requestAnimationFrame(tick);
  };
  const seek = (i: number) => {
    stop();
    setAt(i);
  };
  return { at, playing, toggle, seek, usable: count > 1 };
}

/** The readout beside the hovered point; `at` is its position across the chart (0 to 1). */
function ChartTip({ at, children }: { at: number; children: React.ReactNode }) {
  return (
    <div
      className="pointer-events-none absolute top-0 z-10 rounded-lg bg-zinc-900/95 px-2.5 py-1.5 text-small shadow-lg inner-line"
      style={{ left: `${at * 100}%`, transform: `translateX(${at > 0.5 ? "calc(-100% - 8px)" : "8px"})` }}
    >
      {children}
    </div>
  );
}

/** Graphics card load and busiest-thread load over the session (one 0-100% axis). */
function Timeline({ points }: { points: PerfPoint[] }) {
  const W = 640;
  const H = 150;
  const pad = { l: 34, r: 12, t: 10, b: 22 };
  const tMax = Math.max(1, points[points.length - 1].t);
  const { hp: hovered, svg } = useChartHover(points, W, pad, tMax);
  const replay = useReplay(points.length);
  // The replay cursor while it plays; otherwise the pointer, then where it stopped.
  const pinned = replay.at != null ? points[replay.at] : null;
  const hp = replay.playing ? pinned : (hovered ?? pinned);
  const x = (t: number) => pad.l + (t / tMax) * (W - pad.l - pad.r);
  const y = (v: number) => pad.t + (1 - v / 100) * (H - pad.t - pad.b);

  const path = (key: "gpu" | "thread") => {
    let d = "";
    let pen = false;
    for (const p of points) {
      const v = p[key];
      if (v == null) {
        pen = false;
        continue;
      }
      d += `${pen ? "L" : "M"}${x(p.t).toFixed(1)},${y(v).toFixed(1)}`;
      pen = true;
    }
    return d;
  };

  // Spans that weren't counted (loading, other window, away).
  const gaps: [number, number][] = [];
  points.forEach((p, i) => {
    if (p.counted) return;
    const end = points[i + 1]?.t ?? p.t;
    const last = gaps[gaps.length - 1];
    if (last && Math.abs(last[1] - p.t) < 1e-6) last[1] = end;
    else gaps.push([p.t, end]);
  });

  const hasGpu = points.some((p) => p.gpu != null);
  const hasThread = points.some((p) => p.thread != null);
  const lastWith = (k: "gpu" | "thread") => [...points].reverse().find((p) => p[k] != null);


  return (
    <div className="grid gap-1.5">
      <div className="flex flex-wrap items-center gap-x-4 gap-y-1 text-small text-zinc-400">
        <span className={EYEBROW}>During your game</span>
        {hasGpu && (
          <span className="flex items-center gap-1.5">
            <span className="h-0.5 w-3 rounded" style={{ background: GPU_COLOR }} /> Graphics card
          </span>
        )}
        {hasThread && (
          <span className="flex items-center gap-1.5">
            <span className="h-0.5 w-3 rounded" style={{ background: CPU_COLOR }} /> Busiest processor thread
          </span>
        )}
        <span className="flex items-center gap-1.5">
          <span className="h-2.5 w-3 rounded-sm bg-white/[0.07]" /> Not counted
        </span>
        {replay.usable && (
          <button className="btn ml-auto h-7 !px-2.5 text-small" onClick={replay.toggle} aria-label={replay.playing ? "Pause the replay" : "Replay the session"}>
            {replay.playing ? <Pause size={13} /> : <Play size={13} />} {replay.playing ? "Pause" : "Replay"}
          </button>
        )}
      </div>
      <div className="relative">
        <svg
          {...svg}
          viewBox={`0 0 ${W} ${H}`}
          className="block w-full touch-none select-none"
          role="img"
          aria-label="Graphics card and busiest processor thread load over the session"
        >
          {gaps.map(([a, b]) => (
            <rect key={a} x={x(a)} y={pad.t} width={Math.max(1, x(b) - x(a))} height={H - pad.t - pad.b} fill="rgba(255,255,255,0.05)" />
          ))}
          <ChartAxes W={W} H={H} pad={pad} tMax={tMax} x={x} y={y} grid={[0, 50, 100]} unit="%" />
          {hasGpu && <DrawnPath d={path("gpu")} stroke={GPU_COLOR} />}
          {hasThread && <DrawnPath d={path("thread")} stroke={CPU_COLOR} />}
          {hp && (
            <g>
              <line x1={x(hp.t)} x2={x(hp.t)} y1={pad.t} y2={H - pad.b} stroke="rgba(255,255,255,0.35)" strokeWidth={1} />
              {hp.gpu != null && <circle cx={x(hp.t)} cy={y(hp.gpu)} r={4} fill={GPU_COLOR} stroke="#141417" strokeWidth={2} />}
              {hp.thread != null && <circle cx={x(hp.t)} cy={y(hp.thread)} r={4} fill={CPU_COLOR} stroke="#141417" strokeWidth={2} />}
            </g>
          )}
        </svg>
        {/* Direct labels at the line ends. */}
        {!hp &&
          (["gpu", "thread"] as const).map((k) => {
            const p = lastWith(k);
            if (!p || p[k] == null) return null;
            return (
              <span
                key={k}
                className="pointer-events-none absolute text-cap text-zinc-300"
                style={{ right: 0, top: `${(y(p[k]!) / H) * 100}%`, transform: `translateY(${k === "gpu" ? -110 : 10}%)` }}
              >
                {k === "gpu" ? "Graphics" : "Thread"}
              </span>
            );
          })}
        {hp && (
          <ChartTip at={x(hp.t) / W}>
            <div className="text-zinc-400">{mmss(hp.t)}</div>
            {hp.gpu != null && <div className="text-zinc-100">Graphics card {hp.gpu}%</div>}
            {hp.thread != null && <div className="text-zinc-100">Busiest thread {hp.thread}%</div>}
            {hp.cpu != null && <div className="text-zinc-400">Whole processor {hp.cpu}%</div>}
            {!hp.counted && <div className="text-zinc-500">Not counted</div>}
          </ChartTip>
        )}
      </div>
      {replay.usable && (
        <div className="flex items-center gap-3">
          <input
            type="range"
            className="scrub flex-1"
            min={0}
            max={points.length - 1}
            value={replay.at ?? 0}
            aria-label="Session time"
            aria-valuetext={mmss(points[replay.at ?? 0].t)}
            style={{ "--progress": `${((replay.at ?? 0) / (points.length - 1)) * 100}%` } as React.CSSProperties}
            onChange={(e) => replay.seek(Number(e.target.value))}
          />
          <output className="min-w-24 text-right font-mono text-cap tabular-nums text-zinc-400">
            {mmss(points[replay.at ?? 0].t)} / {mmss(tMax)}
          </output>
        </div>
      )}
    </div>
  );
}

/** The headline frame numbers: average FPS, the lows, stutters and, when the game reports it, input to screen.
 *  `usual` (the game's normal range) adds what's usual under each number it covers. */
function FrameRow({ f, p, usual }: { f: FrameStats; p?: Presentation | null; usual?: Baseline }) {
  const was = (v: number | null | undefined, fmt: (n: number) => string) => (v != null ? `Usually ${fmt(v)}` : undefined);
  const fps = (n: number) => `${Math.round(n)}`;
  const tiles: [string, string, string, string?][] = [
    ["Average FPS", fps(f.avgFps), `Typical frame ${f.medianMs.toFixed(1)} ms`, was(usual?.avgFps, fps)],
    ["1% low", fps(f.low1Fps), "FPS in the slowest 1% of frames", was(usual?.low1Fps, fps)],
    ["0.1% low", fps(f.low01Fps), "FPS in the slowest 0.1%"],
    [
      "Stutters",
      `${f.stutters}`,
      `${f.stuttersPerMin.toFixed(1)} a minute`,
      f.over50PerMin != null && f.over100PerMin != null
        ? `Over 50 ms: ${f.over50PerMin.toFixed(1)} a minute${usual?.hitchesPerMin != null ? ` (usually ${usual.hitchesPerMin.toFixed(1)})` : ""}
Over 100 ms: ${f.over100PerMin.toFixed(1)} a minute`
        : undefined,
    ],
  ];
  if (p?.latencyMs != null) {
    const ms = (n: number) => `${Math.round(n)} ms`;
    tiles.push([
      "Input to screen",
      ms(p.latencyMs),
      "Reported by the game. FX doesn't watch your keyboard or mouse.",
      [p.latencyP95Ms != null ? `Slowest 5%: ${ms(p.latencyP95Ms)}` : "", was(p.frameGen ? null : usual?.latencyMs, ms) ?? ""].filter(Boolean).join("\n") || undefined,
    ]);
  }
  return (
    <div className={`grid grid-cols-2 gap-2 ${tiles.length > 4 ? "sm:grid-cols-3 lg:grid-cols-5" : "sm:grid-cols-4"}`}>
      {tiles.map(([label, value, sub, more]) => (
        <div key={label} className="rounded-lg bg-black/20 px-3 py-2">
          <div className="text-cap text-zinc-500">{label}</div>
          <div className="text-[20px] leading-tight font-semibold text-zinc-50 tabular-nums">{value}</div>
          <div className="text-cap text-zinc-500">{sub}</div>
          {more && <div className="text-cap whitespace-pre-line text-zinc-500">{more}</div>}
        </div>
      ))}
    </div>
  );
}

/** Slowest frame in each stretch of the session, with stutter markers. */
function FrameTimeline({ points, places = [] }: { points: PerfPoint[]; places?: Place[] }) {
  const W = 640;
  const H = 130;
  const pad = { l: 40, r: 12, t: 10, b: 22 };
  const tMax = Math.max(1, points[points.length - 1].t);
  const { hp, svg } = useChartHover(points, W, pad, tMax);
  const worst = points.map((p) => p.worstMs ?? 0).filter((v) => v > 0).sort((a, b) => a - b);
  // Scale to the 95th percentile so one huge spike doesn't flatten the rest.
  const yMax = Math.max(33, Math.ceil((worst[Math.floor(worst.length * 0.95)] ?? 33) * 1.25));
  const x = (t: number) => pad.l + (t / tMax) * (W - pad.l - pad.r);
  const y = (v: number) => pad.t + (1 - Math.min(v, yMax) / yMax) * (H - pad.t - pad.b);

  let d = "";
  let pen = false;
  for (const p of points) {
    if (p.worstMs == null) {
      pen = false;
      continue;
    }
    d += `${pen ? "L" : "M"}${x(p.t).toFixed(1)},${y(p.worstMs).toFixed(1)}`;
    pen = true;
  }
  const marks = points.filter((p) => (p.stutters ?? 0) > 0 && p.worstMs != null);
  const scans = points.filter((p) => (p.scans ?? 0) > 0);
  const waits = points.filter((p) => p.wait);
  const grid = [0, Math.round(yMax / 2), yMax];
  const shown = places.filter((p) => p.from < tMax);
  const kinds = (Object.keys(PLACE) as PlaceKind[]).filter((k) => shown.some((p) => p.kind === k));
  const hpPlace = hp ? placeAt(shown, hp.t) : null;


  return (
    <div className="grid gap-1.5">
      <div className="flex flex-wrap items-center gap-x-4 gap-y-1 text-small text-zinc-400">
        <span className={EYEBROW}>Slowest frame (ms, lower is smoother)</span>
        {marks.length > 0 && (
          <span className="flex items-center gap-1.5">
            <span className="size-2 rounded-full" style={{ background: STUTTER_COLOR }} /> Stutter
          </span>
        )}
        {scans.length > 0 && (
          <span className="flex items-center gap-1.5">
            <span className="h-2 w-0.5 rounded-full" style={{ background: SCAN_COLOR }} /> Wi-Fi searching for networks
          </span>
        )}
        {waits.length > 0 && (
          <span className="flex items-center gap-1.5">
            <span className="h-2 w-0.5 rounded-full" style={{ background: WAIT_COLOR }} /> Waiting for game data
          </span>
        )}
      </div>
      {kinds.length > 0 && (
        <div className="flex flex-wrap items-center gap-x-4 gap-y-1 text-small text-zinc-400">
          <span className="text-zinc-500">Where (from the FX addon):</span>
          {kinds.map((k) => (
            <span key={k} className="flex items-center gap-1.5">
              <span className="h-1.5 w-3 rounded-full" style={{ background: PLACE[k].color }} /> {PLACE[k].label}
            </span>
          ))}
        </div>
      )}
      <div className="relative">
        <svg
          {...svg}
          viewBox={`0 0 ${W} ${H}`}
          className="block w-full touch-none select-none"
          role="img"
          aria-label={`Slowest frame time over the session, with stutters${scans.length > 0 ? ", Wi-Fi searches" : ""}${waits.length > 0 ? ", waits for game data" : ""} marked`}
        >
          <ChartAxes W={W} H={H} pad={pad} tMax={tMax} x={x} y={y} grid={grid} unit=" ms" />
          <DrawnPath d={d} stroke={FRAME_COLOR} />
          {scans.map((p) => (
            <line key={`s${p.t}`} x1={x(p.t)} x2={x(p.t)} y1={H - pad.b - 8} y2={H - pad.b} stroke={SCAN_COLOR} strokeWidth={2} strokeLinecap="round" />
          ))}
          {waits.map((p) => (
            <line key={`w${p.t}`} x1={x(p.t)} x2={x(p.t)} y1={pad.t} y2={pad.t + 8} stroke={WAIT_COLOR} strokeWidth={2} strokeLinecap="round" />
          ))}
          {marks.map((p) => (
            <circle key={p.t} cx={x(p.t)} cy={y(p.worstMs!)} r={4} fill={STUTTER_COLOR} stroke="#141417" strokeWidth={2} />
          ))}
          {hp && <line x1={x(hp.t)} x2={x(hp.t)} y1={pad.t} y2={H - pad.b} stroke="rgba(255,255,255,0.35)" strokeWidth={1} />}
        </svg>
        {shown.length > 0 && (
          <div className="relative mt-1 h-1.5" aria-hidden>
            {shown.map((p, i) => (
              <span
                key={i}
                className="absolute inset-y-0 rounded-full opacity-70"
                style={{
                  left: `${(x(p.from) / W) * 100}%`,
                  width: `${((x(Math.min(p.to, tMax)) - x(p.from)) / W) * 100}%`,
                  background: PLACE[p.kind].color,
                }}
              />
            ))}
          </div>
        )}
        {hp && (
          <ChartTip at={x(hp.t) / W}>
            <div className="text-zinc-400">{mmss(hp.t)}</div>
            {hp.fps != null && <div className="text-zinc-100">{Math.round(hp.fps)} FPS</div>}
            {hp.worstMs != null && <div className="text-zinc-100">Slowest frame {hp.worstMs} ms</div>}
            {(hp.stutters ?? 0) > 0 && <div style={{ color: STUTTER_COLOR }}>{hp.stutters} stutter{hp.stutters === 1 ? "" : "s"}</div>}
            {(hp.scans ?? 0) > 0 && <div style={{ color: SCAN_COLOR }}>Wi-Fi searched for networks</div>}
            {hp.wait && <div style={{ color: WAIT_COLOR }}>Around a wait for game data</div>}
            {hpPlace && <div style={{ color: PLACE[hpPlace.kind].color }}>{PLACE[hpPlace.kind].label}</div>}
            {!hp.counted && <div className="text-zinc-500">Not counted</div>}
          </ChartTip>
        )}
      </div>
    </div>
  );
}

const OVER_TIME_MAX = 30;
const AVG_COLOR = "#e4e4e7";
const LOW_COLOR = "#a1a1aa";
const shortDay = (unix: number) => new Date(unix * 1000).toLocaleDateString([], { month: "short", day: "numeric" });

/** One game's measured sessions side by side: average FPS and 1% low, with your changes marked where they happened. */
function OverTime({ itemId, reports, proofs }: { itemId: number; reports: PerfReport[]; proofs: ProofResult[] }) {
  const ref = useRef<SVGSVGElement>(null);
  const [hover, setHover] = useState<number | null>(null);
  const runs = reports
    .filter((r) => r.itemId === itemId && !r.partial && r.verdict !== "too_short" && r.stats.frames)
    .sort((a, b) => a.createdAt - b.createdAt)
    .slice(-OVER_TIME_MAX);
  if (runs.length === 0) return null;
  const game = runs[runs.length - 1].game;
  const head = <span className={EYEBROW}>Over time: {game}</span>;
  if (runs.length < 3)
    return (
      <div className="grid gap-1 px-1">
        {head}
        <p className="text-small text-zinc-400">
          {runs.length} measured session{runs.length === 1 ? "" : "s"} so far. Play a few more measured sessions to see how it changes over time.
        </p>
      </div>
    );

  const W = 640;
  const H = 150;
  const pad = { l: 40, r: 14, t: 18, b: 22 };
  const n = runs.length;
  const x = (i: number) => pad.l + (i / (n - 1)) * (W - pad.l - pad.r);
  const top = Math.max(...runs.map((r) => r.stats.frames!.avgFps));
  const step = top > 200 ? 100 : top > 100 ? 50 : 20;
  const yMax = Math.max(step, Math.ceil((top * 1.1) / step) * step);
  const y = (v: number) => pad.t + (1 - Math.min(v, yMax) / yMax) * (H - pad.t - pad.b);
  const line = (get: (r: PerfReport) => number) => runs.map((r, i) => `${i ? "L" : "M"}${x(i).toFixed(1)},${y(get(r)).toFixed(1)}`).join("");

  // Your changes for this game (or the whole PC), placed between the sessions before and after them.
  // Ones made before the first session shown are left out; ones since the last are listed without a line.
  const mine = proofs
    .map((p) => ({ p, g: p.games.find((g) => g.itemId === itemId) }))
    .filter(({ p, g }) => g || p.experiment.itemId === itemId)
    .map(({ p, g }) => ({ p, g, after: runs.findIndex((r) => r.createdAt >= p.experiment.appliedAt) }))
    .sort((a, b) => a.p.experiment.appliedAt - b.p.experiment.appliedAt);
  const marks: { p: ProofResult; g: (typeof mine)[number]["g"]; pos: number }[] = [];
  for (const m of mine.filter((m) => m.after > 0)) {
    // Two changes between the same sessions sit side by side, not on top of each other.
    const same = marks.filter((k) => k.p !== m.p && runs.findIndex((r) => r.createdAt >= k.p.experiment.appliedAt) === m.after).length;
    marks.push({ p: m.p, g: m.g, pos: (x(m.after - 1) + x(m.after)) / 2 + same * 12 });
  }
  const since = mine.filter((m) => m.after === -1);
  const [first, last] = [runs[0].stats.frames!, runs[n - 1].stats.frames!];

  // Dates under the first, middle and last session, without repeating a day.
  const picks = [0, Math.floor((n - 1) / 2), n - 1];
  const labels = picks.filter((i, k) => picks.indexOf(i) === k && (k === 0 || shortDay(runs[i].createdAt) !== shortDay(runs[picks[k - 1]].createdAt)));
  const grid = [0, yMax / 2, yMax];
  const hr = hover != null ? runs[hover] : null;
  const warm = runs.some((r) => r.warmUp);

  const onPointerMove = (e: React.PointerEvent) => {
    const b = ref.current?.getBoundingClientRect();
    if (!b) return;
    const px = ((e.clientX - b.left) / b.width) * W;
    setHover(Math.max(0, Math.min(n - 1, Math.round(((px - pad.l) / (W - pad.l - pad.r)) * (n - 1)))));
  };

  return (
    <div className="grid gap-1.5 px-1">
      <div className="flex flex-wrap items-center gap-x-4 gap-y-1 text-small text-zinc-400">
        {head}
        <span className="flex items-center gap-1.5">
          <span className="h-0.5 w-3 rounded-full" style={{ background: AVG_COLOR }} /> Average FPS
        </span>
        <span className="flex items-center gap-1.5">
          <span className="h-0 w-3 border-t-2 border-dashed" style={{ borderColor: LOW_COLOR }} /> 1% low
        </span>
        {warm && (
          <span className="flex items-center gap-1.5">
            <span className="size-2 rounded-full border-[1.5px]" style={{ borderColor: AVG_COLOR }} /> Right after an update
          </span>
        )}
      </div>
      <div className="relative">
        <svg
          ref={ref}
          onPointerMove={onPointerMove}
          onPointerLeave={() => setHover(null)}
          viewBox={`0 0 ${W} ${H}`}
          className="block w-full touch-none select-none"
          role="img"
          aria-label={`Average FPS and 1% low over the last ${n} measured sessions of ${game}${marks.length ? `, with ${marks.length} change${marks.length === 1 ? "" : "s"} marked` : ""}`}
        >
          {grid.map((v) => (
            <g key={v}>
              <line x1={pad.l} x2={W - pad.r} y1={y(v)} y2={y(v)} stroke="rgba(255,255,255,0.07)" strokeWidth={1} />
              <text x={pad.l - 6} y={y(v) + 3.5} textAnchor="end" fontSize={10} fill={AXIS_COLOR}>
                {v}
              </text>
            </g>
          ))}
          {labels.map((i) => (
            <text key={i} x={x(i)} y={H - 6} textAnchor={i === 0 ? "start" : i === n - 1 ? "end" : "middle"} fontSize={10} fill={AXIS_COLOR}>
              {shortDay(runs[i].createdAt)}
            </text>
          ))}
          {marks.map((m, k) => (
            <g key={m.p.experiment.id} opacity={m.p.experiment.undoneAt != null ? 0.5 : 1}>
              <line x1={m.pos} x2={m.pos} y1={pad.t} y2={H - pad.b} stroke="rgba(255,255,255,0.3)" strokeWidth={1} strokeDasharray="3 3" />
              <text x={m.pos} y={pad.t - 6} textAnchor="middle" fontSize={10} fontWeight={600} fill={AVG_COLOR}>
                {k + 1}
              </text>
            </g>
          ))}
          <path d={line((r) => r.stats.frames!.low1Fps)} fill="none" stroke={LOW_COLOR} strokeWidth={1.5} strokeDasharray="4 3" strokeLinejoin="round" />
          <path d={line((r) => r.stats.frames!.avgFps)} fill="none" stroke={AVG_COLOR} strokeWidth={2} strokeLinejoin="round" />
          {runs.map((r, i) => (
            <circle key={r.id} cx={x(i)} cy={y(r.stats.frames!.avgFps)} r={3.5} fill={r.warmUp ? "#141417" : AVG_COLOR} stroke={r.warmUp ? AVG_COLOR : "#141417"} strokeWidth={1.5} />
          ))}
          {hover != null && <line x1={x(hover)} x2={x(hover)} y1={pad.t} y2={H - pad.b} stroke="rgba(255,255,255,0.35)" strokeWidth={1} />}
        </svg>
        <p className="sr-only">
          Average FPS went from {Math.round(first.avgFps)} in the first session shown to {Math.round(last.avgFps)} in the latest, and the 1% low from{" "}
          {Math.round(first.low1Fps)} to {Math.round(last.low1Fps)}.
        </p>
        {hr && (
          <ChartTip at={x(hover!) / W}>
            <div className="text-zinc-400">{formatWhen(hr.createdAt * 1000)}</div>
            <div className="text-zinc-100">{Math.round(hr.stats.frames!.avgFps)} FPS average</div>
            <div className="text-zinc-100">{Math.round(hr.stats.frames!.low1Fps)} FPS 1% low</div>
            {hr.warmUp && <div className="text-zinc-500">Right after an update, so not part of the normal range</div>}
          </ChartTip>
        )}
      </div>
      {(marks.length > 0 || since.length > 0) && (
        <div className="grid gap-0.5 text-small text-zinc-400">
          {marks.length > 0 && (
            <ol className="grid gap-0.5">
              {marks.map((m, k) => (
                <li key={m.p.experiment.id}>
                  <span className="font-semibold text-zinc-200">{k + 1}</span> {m.p.experiment.label} ({shortDay(m.p.experiment.appliedAt)})
                  {m.g ? `: ${PROOF_LABEL[m.g.verdict]}` : ""}
                  {m.p.experiment.undoneAt != null ? `, undone ${shortDay(m.p.experiment.undoneAt)}` : ""}.
                </li>
              ))}
            </ol>
          )}
          {since.length > 0 && (
            <p>
              Since the last session: {since.map((m) => `${m.p.experiment.label} (${shortDay(m.p.experiment.appliedAt)})`).join(", ")}. Play to see it here.
            </p>
          )}
          <p className="text-zinc-500">The lines mark when you made a change. The verdict comes from comparing sessions before and after it.</p>
        </div>
      )}
    </div>
  );
}

/** Opt-in background measuring, and what's known about each game's normal range. */
function NormalRange({ baselines }: { baselines: Baseline[] }) {
  const on = useStore((s) => s.settings.measureGames);
  const save = useStore((s) => s.saveSettings);
  const toast = useStore((s) => s.toast);
  const skip = useStore((s) => s.perfSkip);
  const shown = baselines.filter((b) => b.sessions > 0);
  // The setting is read when a game starts, so a game that's already running
  // isn't picked up. Say so every time: a game started outside FX can't be seen.
  const toggle = (v: boolean) => {
    save({ measureGames: v });
    if (v) toast("Measuring is on. It starts with the next game you launch from FX Launcher or the dock. A game that's already running isn't measured.", "info");
  };
  return (
    <div className="grid gap-2">
      <Toggle
        checked={on}
        onChange={toggle}
        label="Measure my games while I play"
        find="measure-games"
        detail="Checks games you start from FX Launcher or the dock, in the background: nothing is added to the game, and it uses about 1 to 2% of the processor. After 3 sessions of 3 minutes or more, FX knows each game's normal range, so it can tell whether a change helped. Needs frame timing (Check my PC sets it up)."
      />
      {on && skip && (
        <p className="pl-[26px] text-small text-zinc-400">
          Last time ({formatWhen(skip.at)}): {skip.message}
        </p>
      )}
      {shown.length > 0 && (
        <div className="grid gap-1 rounded-xl bg-white/[0.03] px-4 py-2.5 text-body inner-line">
          {shown.map((b) => (
            <div key={b.itemId}>
              <span className="text-zinc-200">{b.game}:</span>{" "}
              {b.floor && b.avgFps != null ? (
                <span className="text-zinc-400">
                  usually about {Math.round(b.avgFps)} FPS, give or take {Math.round(b.floor.fps * 100)}% between sessions
                  {b.floor.wide ? " (varies a lot, so only big changes show up)" : ""}.
                  {b.latencyMs != null ? ` Input to screen usually about ${Math.round(b.latencyMs)} ms.` : ""}
                  {b.smoothness && <SmoothnessLine s={b.smoothness} />}
                  {b.likeForLike && <LikeForLikeLine l={b.likeForLike} />}
                  {b.appPatterns?.map((a) => <AppPatternLine key={a.app} a={a} />)}
                </span>
              ) : (
                <span className="text-zinc-400">
                  learning its normal range{b.settingsChanged ? " at your current graphics settings" : ""}, {Math.min(b.sessions, b.needed)} of {b.needed}{" "}
                  sessions{b.lastWarmUp ? " (the last one was right after an update, so it didn't count)" : ""}.
                </span>
              )}
            </div>
          ))}
        </div>
      )}
    </div>
  );
}

/** How a long session's FPS moved from start to end, and what moved with it. */
function DriftLine({ d }: { d: Drift }) {
  const change = Math.round(Math.abs(d.fpsChange) * 100);
  const causes = [
    d.perfLimitUp != null && "the processor was held below its rated speed more (often heat)",
    d.ramUp != null && `memory use was ${Math.round(d.ramUp)} points higher`,
    d.vramUp != null && `video memory use was ${Math.round(d.vramUp)} points higher`,
  ].filter(Boolean);
  return (
    <p className="rounded-lg bg-black/20 px-3 py-2 text-small text-zinc-300">
      FPS was {change}% {d.fpsChange < 0 ? "lower" : "higher"} in the last part of the session than in the first.
      {causes.length > 0
        ? ` By then ${causes.join(", and ")}.`
        : d.fpsChange < 0
          ? " Nothing FX measures moved with it, so it may just be a busier part of the game."
          : ""}
    </p>
  );
}

/** The FX companion addon, per WoW edition in the library. */
function WowAddons({ statuses, reload }: { statuses: WowAddonStatus[]; reload: () => void }) {
  if (statuses.length === 0) return null;
  return (
    <div className="grid gap-2">
      {statuses.map((s) =>
        s.state === "missing" || s.state === "outdated" ? (
          <WowAddonAlert key={s.itemId} s={s} reload={reload} />
        ) : (
          <div key={s.itemId} className="flex flex-wrap items-center gap-x-3 gap-y-1 rounded-xl bg-white/[0.03] px-4 py-2.5 text-body inner-line">
            <span className="text-zinc-200">{s.game}:</span>
            <span className="min-w-0 flex-1 text-zinc-400">
              {s.state === "foreign"
                ? "another addon named FXLauncher is installed, so FX Launcher leaves it alone and can't show addon times."
                : "FX addon installed. WoW's reports show time per frame by addon after you log out."}
            </span>
            {s.state === "installed" && <AddonButton s={s} install={false} reload={reload} />}
          </div>
        ),
      )}
    </div>
  );
}

function WowAddonAlert({ s, reload }: { s: WowAddonStatus; reload: () => void }) {
  const outdated = s.state === "outdated";
  return (
    <div className="grid gap-2 rounded-xl border border-amber-400/25 bg-amber-400/[0.06] px-4 py-3">
      <div className="flex items-start gap-2.5">
        <TriangleAlert size={16} className="mt-0.5 shrink-0 text-amber-300" />
        <div className="grid min-w-0 flex-1 gap-1">
          <p className="text-body text-zinc-100">
            {outdated && s.older
              ? `${s.game}: a newer FX addon is ready. It also notes the kind of place you're in (city, dungeon, raid…), never its name.`
              : outdated
                ? `${s.game}: the FX addon needs updating for this WoW version, or WoW may skip it as out of date.`
                : `${s.game}: the FX addon isn't installed, so reports can't show which addons take frame time.`}
          </p>
          <p className="text-small leading-relaxed text-zinc-400">
            It adds one small folder, Interface\AddOns\FXLauncher. When you log out, it saves WoW's own per-addon timings and
            the kind of place you were in (never its name), and FX Launcher reads them after WoW closes. FX Launcher never talks to the running game. If WoW is open, type /reload
            after installing.
          </p>
        </div>
      </div>
      <div className="flex flex-wrap gap-2 pl-[26px]">
        <AddonButton s={s} install reload={reload} />
        {outdated && <AddonButton s={s} install={false} reload={reload} />}
      </div>
    </div>
  );
}

function AddonButton({ s, install, reload }: { s: WowAddonStatus; install: boolean; reload: () => void }) {
  const toast = useStore((st) => st.toast);
  const [busy, setBusy] = useState(false);
  const run = async () => {
    setBusy(true);
    try {
      await api.wowAddonSet(s.itemId, install);
      toast(
        install
          ? `FX addon ${s.state === "missing" ? "installed" : "updated"} for ${s.game}. If WoW is open, type /reload.`
          : `FX addon removed from ${s.game}. WoW stops loading it at the next login or /reload.`,
        "success",
      );
    } catch (e) {
      toast(errorText(e), "error");
    } finally {
      setBusy(false);
      reload();
    }
  };
  const label = !install ? "Remove FX addon" : s.state === "outdated" ? "Update FX addon" : "Install FX addon";
  return (
    <button className={`btn ${install ? "btn-primary" : ""} !py-1 text-small`} onClick={run} disabled={busy}>
      {busy && <Loader2 size={13} className="animate-spin" />} {label}
    </button>
  );
}

function ms(v: number) {
  return v >= 10 ? v.toFixed(0) : v >= 1 ? v.toFixed(1) : v.toFixed(2);
}

/** Time per frame by addon, from WoW's own profiler via the FX addon. */
function AddonTimes({ a }: { a: AddonStats }) {
  const [all, setAll] = useState(false);
  if (!a.profilerOn) {
    return (
      <p className="text-small text-zinc-500">
        WoW didn't report addon times for this session: its addon profiler was off, or this edition of WoW doesn't have one.
      </p>
    );
  }
  if (a.addons.length === 0) return <p className="text-small text-zinc-500">No addon took measurable time this session.</p>;
  const pct = (v: number) => Math.round((v / (a.frameMs ?? 1)) * 1000) / 10;
  const boss = a.addons.some((x) => x.bossMs > 0);
  const rows = all ? a.addons : a.addons.slice(0, 8);
  return (
    <div className="grid gap-2">
      <div className={EYEBROW}>Addons: time per frame</div>
      <p className="text-body text-zinc-300">
        All addons together: {ms(a.totalMs)} ms per frame
        {a.frameMs ? `, ${pct(a.totalMs)}% of the average frame (${ms(a.frameMs)} ms)` : ""}.
      </p>
      <div className="overflow-x-auto">
        <table className="w-full text-small tabular-nums">
          <thead className="text-left text-zinc-500">
            <tr>
              <th className="py-1 pr-3 font-medium">Addon</th>
              <th className="py-1 pr-3 text-right font-medium">Average</th>
              {boss && <th className="py-1 text-right font-medium">Boss fights</th>}
            </tr>
          </thead>
          <tbody className="text-zinc-300">
            {rows.map((x) => (
              <tr key={x.name} className="border-t border-white/[0.04]">
                <td className="max-w-[16rem] py-1 pr-3 break-words">
                  {x.name}
                </td>
                <td className="py-1 pr-3 text-right">
                  {ms(x.avgMs)} ms{a.frameMs ? ` (${pct(x.avgMs)}%)` : ""}
                </td>
                {boss && <td className="py-1 text-right">{x.bossMs > 0 ? `${ms(x.bossMs)} ms` : "-"}</td>}
              </tr>
            ))}
          </tbody>
        </table>
      </div>
      {a.addons.length > 8 && (
        <button className="justify-self-start text-small text-zinc-400 hover:text-zinc-200" onClick={() => setAll(!all)}>
          {all ? "Show fewer" : `Show all ${a.addons.length}`}
        </button>
      )}
      <p className="text-cap text-zinc-500">
        From WoW's own addon profiler, saved by the FX addon when you logged out
        {a.loads > 1 ? ` (${a.loads} logins or reloads combined)` : ""}.{a.more > 0 ? ` ${a.more} more addons took less time.` : ""}{" "}
        Measurements only: an addon that takes time isn't necessarily what caused a stutter.
      </p>
    </div>
  );
}

/** A chart line that draws itself in from the left when shown (not with reduced motion). */
function DrawnPath({ d, stroke }: { d: string; stroke: string }) {
  const motionOn = useMotionOn();
  return (
    <motion.path
      d={d}
      fill="none"
      stroke={stroke}
      strokeWidth={2}
      strokeLinejoin="round"
      strokeLinecap="round"
      initial={motionOn ? { pathLength: 0 } : false}
      animate={{ pathLength: 1 }}
      transition={{ duration: 0.6, ease: "easeOut" }}
    />
  );
}
