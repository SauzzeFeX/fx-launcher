import { useEffect, useMemo, useRef, useState } from "react";
import { AnimatePresence, motion } from "motion/react";
import {
  CheckCircle2,
  CircleAlert,
  ExternalLink,
  Info,
  ListChecks,
  Loader2,
  OctagonAlert,
  Play,
  RotateCcw,
  Stethoscope,
  Terminal,
  Wand2,
  Wifi,
  Zap,
} from "lucide-react";
import { Collapse, Disclosure, LoadError, PAGE_PAD, Section, Switch, Tabs, Toggle, tabPanel } from "../../components/ui";
import { SightCard } from "./Sight";
import { api, errorText, type Compat, type CommandOutput, type HealthCheck, type HealthReport, type OptimizerConfig, type PerfReport } from "../../lib/api";
import { formatRelative } from "../../lib/format";
import { useStore, type PcTab } from "../../lib/store";
import Changes from "./Changes";
import PerfCheck from "./PerfCheck";
import MoreTools from "../MoreTools";
// PC speed check
import PcSpeed from "./PcSpeed";
// Game status
import Servers from "./Servers";
// Search finds features
import { findForCheck } from "../../lib/features";
// Speed test UI
import SpeedTest from "./SpeedTest";

/**
 * The PC Health page. Backend: src-tauri/src/modules/health.rs
 * (read-only checks, HKCU-only undoable fixes) and optimizer.rs (launch hooks).
 * Tabs: PC health, game sessions (PerfCheck.tsx), changes (Changes.tsx), network, game boost.
 */

type Tab = PcTab;
const TABS = [
  { id: "health", label: "PC health" },
  { id: "sessions", label: "Game sessions" },
  { id: "changes", label: "Changes" },
  { id: "network", label: "Network" },
  { id: "boost", label: "Game boost" },
  // Game status
  { id: "servers", label: "Servers" },
] as const;

const STEPS = [
  "Checking your graphics card and driver…",
  "Looking at your monitor settings…",
  "Checking memory and storage…",
  "Seeing what's running in the background…",
  "Checking Windows gaming settings…",
  "Almost done…",
];

export default function OptimizerView() {
  const toast = useStore((s) => s.toast);
  const set = useStore((s) => s.set);
  const items = useStore((s) => s.items);
  const updateItem = useStore((s) => s.updateItem);
  const perfRunning = useStore((s) => s.perfLive !== null);
  const perfAuto = useStore((s) => s.perfLive?.auto === true);
  // Why "Check my PC" is off, said next to it rather than in a tooltip.
  const checkBlocked = perfAuto
    ? "A game is being measured in the background. Quit it or stop the measurement first, so the check doesn't disturb its readings."
    : perfRunning
      ? "Finish the bottleneck check first, so this check doesn't disturb its readings."
      : null;
  const perfOpen = useStore((s) => s.perfOpen);
  // The tab you last picked; before that, the sessions while one is measured or a finished one is waiting to open.
  const [firstTab] = useState<Tab>(() => (perfRunning || perfOpen != null ? "sessions" : "health"));
  const tab = useStore((s) => s.pcTab) ?? firstTab;
  const setTab = (t: Tab) => set({ pcTab: t });
  // Say it in the store too, so the title bar's Measuring chip knows the sessions are on screen.
  useEffect(() => {
    if (firstTab === "sessions" && useStore.getState().pcTab == null) set({ pcTab: "sessions" });
  }, [firstTab, set]);
  useEffect(() => {
    if (perfOpen != null) set({ pcTab: "sessions" });
  }, [perfOpen, set]);
  const [config, setConfig] = useState<OptimizerConfig | null>(null);
  const [compat, setCompat] = useState<Record<number, Compat>>({});
  // Kept in the store, so the last check is still there when you come back to the page.
  const report = useStore((s) => s.healthReport);
  const setReport = (r: HealthReport | null) => set({ healthReport: r });
  const scanning = useStore((s) => s.healthScanning);
  const setScanning = (v: boolean) => set({ healthScanning: v });
  const [step, setStep] = useState(0);
  const [busyFix, setBusyFix] = useState<string | null>(null);
  // Cards fade in one by one after a check, not again on every return to the tab.
  const [stagger, setStagger] = useState(false);
  // The card as it was before we fixed it, so Undo can put it back.
  const originals = useRef(new Map<string, HealthCheck>());

  useEffect(() => {
    api.optimizerGetConfig().then(setConfig).catch((e) => toast(errorText(e), "error"));
  }, [toast]);

  useEffect(() => {
    if (!scanning) return;
    setStep(0);
    const t = setInterval(() => setStep((s) => Math.min(s + 1, STEPS.length - 1)), 1300);
    return () => clearInterval(t);
  }, [scanning]);

  const persist = async (next: OptimizerConfig) => {
    setConfig(next);
    try {
      setConfig(await api.optimizerSaveConfig(next));
    } catch (e) {
      toast(`Couldn't save settings: ${errorText(e)}`, "error");
      api.optimizerGetConfig().then(setConfig).catch(() => {});
    }
  };

  const runCheck = async () => {
    if (useStore.getState().healthScanning) return;
    setScanning(true);
    try {
      originals.current.clear();
      setReport(await api.healthScan());
      setStagger(true);
    } catch (e) {
      toast(`The check didn't finish: ${errorText(e)}`, "error");
    } finally {
      setScanning(false);
    }
  };

  // "Check my PC" from the palette. While a game is measured, the tab says why it can't run.
  // Read from the store, not this render, so the request runs once even when effects run twice (dev).
  const checkNow = useStore((s) => s.pcCheckNow);
  useEffect(() => {
    if (!useStore.getState().pcCheckNow) return;
    set({ pcCheckNow: false });
    if (!perfRunning) runCheck();
  }, [checkNow]);

  const replace = (id: string, next: HealthCheck) => {
    const r = useStore.getState().healthReport;
    if (r) setReport({ ...r, checks: r.checks.map((c) => (c.id === id ? next : c)) });
  };

  const applyFix = async (c: HealthCheck) => {
    if (!c.fix) return;
    setBusyFix(c.id);
    try {
      await api.healthApplyFix(c.fix.target);
      if (!originals.current.has(c.id)) originals.current.set(c.id, c);
      replace(c.id, { ...c, status: "good", value: "Fixed", why: "Done. You can undo this at any time.", fix: null, undo: c.fix.target, steps: [] });
      toast(`${c.fix.label}: done`, "success", { label: "See in Changes", run: () => set({ view: "module:optimizer", pcTab: "changes" }) });
    } catch (e) {
      toast(`Couldn't change that: ${errorText(e)}`, "error");
    } finally {
      setBusyFix(null);
    }
  };

  const undoFix = async (c: HealthCheck) => {
    if (!c.undo) return;
    setBusyFix(c.id);
    try {
      await api.healthUndoFix(c.undo);
      const before = originals.current.get(c.id);
      originals.current.delete(c.id);
      toast("Put back the way it was", "success");
      // A card that already had an Undo came from an earlier session: rescan to get it right.
      if (before && !before.undo) replace(c.id, before);
      else {
        originals.current.clear();
        setReport(await api.healthScan());
      }
    } catch (e) {
      toast(`Couldn't undo: ${errorText(e)}`, "error");
    } finally {
      setBusyFix(null);
    }
  };

  const openLink = (target: string) => api.healthOpenLink(target).catch((e) => toast(errorText(e), "error"));

  const groups = useMemo(() => {
    const checks = report?.checks ?? [];
    // A card fixed in this session stays where it was until the next check.
    const status = (c: HealthCheck) => originals.current.get(c.id)?.status ?? c.status;
    const rank = (c: HealthCheck) => (status(c) === "critical" ? 0 : 1);
    return {
      attention: checks.filter((c) => status(c) === "critical" || status(c) === "warn").sort((a, b) => rank(a) - rank(b)),
      tips: checks.filter((c) => status(c) === "info"),
      good: checks.filter((c) => status(c) === "good"),
    };
  }, [report]);
  // Cards fixed this session keep their place in the group but no longer count.
  const needCount = groups.attention.filter((c) => c.status !== "good").length;

  const games = useMemo(
    () => items.filter((i) => !i.hidden).sort((a, b) => Number(b.optimizeOnLaunch) - Number(a.optimizeOnLaunch) || a.name.localeCompare(b.name)),
    [items],
  );
  const enabledCount = games.filter((g) => g.optimizeOnLaunch).length;
  const libraryKey = items.map((i) => `${i.id}:${i.source}:${i.installDir ?? ""}:${i.path ?? ""}`).join("|");
  useEffect(() => {
    api.compatAll().then(setCompat).catch(() => {});
  }, [libraryKey]);

  return (
    <div className={`min-h-0 flex-1 overflow-y-auto pb-10 ${PAGE_PAD}`}>
      <div className="pt-2 pb-4">
        <h1 className="font-display text-2xl font-semibold tracking-tight text-zinc-50">PC Health</h1>
        <p className="mt-1 max-w-2xl text-sm text-zinc-400">
          Finds what slows your games down, in plain words. PC health checks Windows, Game sessions measures games, Changes shows what helped,
          Network covers your connection, and Game boost sets what happens when a game starts. Checking changes nothing: fixes happen only
          when you click them, and each can be undone.
        </p>
        <MoreTools />
      </div>

      <Tabs name="pc" tabs={TABS} value={tab} onChange={(t) => {
          setTab(t);
          setStagger(false);
        }} label="PC Health sections" className="mb-6" />

      <div {...tabPanel("pc", tab)} className="grid max-w-3xl gap-8">
        {tab === "sessions" && <PerfCheck healthBusy={scanning} />}
        {tab === "changes" && <Changes />}
        {tab === "network" && (
          <NetworkPanel
            check={report?.checks.find((c) => c.id === "network") ?? null}
            scanning={scanning}
            onOpenHealth={() => setTab("health")}
            handlers={{ busy: busyFix, onFix: applyFix, onUndo: undoFix, onLink: openLink }}
            config={config}
            persist={persist}
          />
        )}
        {tab === "health" && (
          <>
            <div className="grid gap-4">
              <div className="flex flex-wrap items-center gap-x-4 gap-y-2">
                <button
                  className="btn btn-primary"
                  onClick={runCheck}
                  disabled={scanning || perfRunning}
                >
                  {scanning ? <Loader2 size={15} className="animate-spin" /> : <Stethoscope size={15} />}
                  {report ? "Check again" : "Check my PC"}
                </button>
                {scanning && (
                  <AnimatePresence mode="wait">
                    <motion.span
                      key={step}
                      initial={{ opacity: 0, y: 4 }}
                      animate={{ opacity: 1, y: 0 }}
                      exit={{ opacity: 0, y: -4 }}
                      className="text-body text-zinc-400"
                    >
                      {STEPS[step]}
                    </motion.span>
                  </AnimatePresence>
                )}
                {!scanning && checkBlocked && <span className="text-body text-zinc-400">{checkBlocked}</span>}
                {!scanning && report && (
                  <span className="text-body text-zinc-400">
                    {needCount === 0 ? "Nothing needs your attention." : `${needCount} ${needCount === 1 ? "thing needs" : "things need"} your attention.`}
                  </span>
                )}
              </div>

              {report && report.summary.length > 0 && (
                <div className="grid grid-cols-[auto_1fr] gap-x-6 gap-y-1.5 rounded-xl bg-white/[0.03] px-4 py-3 text-body inner-line">
                  {report.summary.map((r) => (
                    <div key={r.label} className="contents">
                      <span className="text-zinc-500">{r.label}</span>
                      <span className="truncate text-zinc-200 select-text">{r.value}</span>
                    </div>
                  ))}
                </div>
              )}
            </div>

            {report && (
              <>
                {groups.attention.length > 0 && (
                  <CheckGroup title="Needs attention" checks={groups.attention} stagger={stagger} busy={busyFix} onFix={applyFix} onUndo={undoFix} onLink={openLink} />
                )}
                {groups.tips.length > 0 && (
                  <CheckGroup title="Good to know" checks={groups.tips} stagger={stagger} busy={busyFix} onFix={applyFix} onUndo={undoFix} onLink={openLink} />
                )}
                {groups.good.length > 0 && (
                  <CheckGroup title="Looking good" checks={groups.good} stagger={stagger} busy={busyFix} onFix={applyFix} onUndo={undoFix} onLink={openLink} collapsed />
                )}
              </>
            )}
            <SightCard />
            <PcSpeed card={(c, i) => <CheckCard key={c.id} c={c} index={i} busy={null} onFix={() => {}} onUndo={() => {}} onLink={openLink} />} />
          </>
        )}
        {tab === "boost" && (
          <>
            {config && (
              <Section title="Game boost">
                <Toggle
                  find="high-performance"
                  checked={config.powerPlanBoost}
                  onChange={(v) => persist({ ...config, powerPlanBoost: v })}
                  icon={<Zap size={16} className="text-accent2-300" />}
                  label="High Performance while playing"
                  detail="Switches Windows to full speed when a boosted game starts and back to your usual power plan when it closes."
                />
              </Section>
            )}

            <Section title={`Boosted games (${enabledCount} on)`} find="boosted-games">
              {games.length === 0 ? (
                <p className="px-1 text-sm text-zinc-500">Add games to your library first.</p>
              ) : (
                <div className="divide-y divide-white/[0.04] rounded-xl bg-white/[0.03] inner-line">
                  {games.map((g) => (
                    <div key={g.id} className="flex items-center gap-3 px-4 py-2.5">
                      <span className="min-w-0 flex-1">
                        <span className="block truncate text-body text-zinc-200">{g.name}</span>
                        {compat[g.id]?.policy === "strict" && <span className="block text-cap text-zinc-500">{compat[g.id].reason}</span>}
                      </span>
                      {compat[g.id]?.policy === "strict" && <span className="rounded bg-white/[0.06] px-1.5 py-0.5 text-cap text-zinc-400">Commands off</span>}
                      <span className="text-cap text-zinc-500">{g.kind === "game" ? "Game" : "App"}</span>
                      <Switch checked={g.optimizeOnLaunch} label={`Boost ${g.name} on launch`} onChange={(v) => updateItem(g.id, { optimizeOnLaunch: v })} />
                    </div>
                  ))}
                </div>
              )}
            </Section>

            {config && <AdvancedTools config={config} setConfig={setConfig} persist={persist} />}
          </>
        )}
        {/* Game status */}
        {tab === "servers" && <Servers />}
      </div>
    </div>
  );
}

const signalWord = (dbm: number) => (dbm >= -60 ? "strong" : dbm >= -70 ? "fair" : "weak");

/** How this PC connects, and what Wi-Fi did during recent game sessions. */
/** The connection card also stays in the PC health list, which is the full checklist. */
function NetworkPanel({
  check,
  scanning,
  onOpenHealth,
  handlers,
  config,
  persist,
}: {
  check: HealthCheck | null;
  scanning: boolean;
  onOpenHealth: () => void;
  handlers: CardHandlers;
  config: OptimizerConfig | null;
  persist: (next: OptimizerConfig) => void;
}) {
  const toast = useStore((s) => s.toast);
  const measuring = useStore((s) => s.settings.measureGames);
  const loggingNow = useStore((s) => s.perfLive?.wifi === true);
  const [saving, setSaving] = useState(false);
  const saveLog = async () => {
    setSaving(true);
    try {
      const n = await api.wifiLogSave();
      if (n != null) toast(`Wi-Fi log saved (${n} session${n === 1 ? "" : "s"}).`, "info");
    } catch (e) {
      toast(errorText(e), "error");
    } finally {
      setSaving(false);
    }
  };
  const version = useStore((s) => s.perfVersion);
  const [reports, setReports] = useState<PerfReport[]>([]);
  const [err, setErr] = useState<string | null>(null);
  useEffect(() => {
    api
      .perfReports()
      .then((r) => (setReports(r), setErr(null)))
      .catch((e) => setErr(errorText(e)));
  }, [version]);
  const onWifi = reports.filter((r) => r.stats.wifiSearches != null).slice(0, 10);
  return (
    <>
      <Section title="Connection">
        {check ? (
          <CheckCard c={check} index={0} {...handlers} />
        ) : (
          <div className="flex flex-wrap items-center gap-3 rounded-xl bg-white/[0.03] px-4 py-3 inner-line">
            <span className="min-w-0 flex-1 text-body text-zinc-400">
              {scanning
                ? "Checking your PC…"
                : "Check my PC, on the PC health tab, shows whether this PC uses a cable or Wi-Fi, and how strong the signal is."}
            </span>
            {scanning ? (
              <Loader2 size={15} className="animate-spin text-zinc-400" />
            ) : (
              <button className="btn !py-1 text-small" onClick={onOpenHealth}>
                <Stethoscope size={13} /> Go to PC health
              </button>
            )}
          </div>
        )}
      </Section>
      {/* Speed test UI (with Your connection and History), near the top of the tab */}
      <SpeedTest />
      {config && (
        <Section title="Wi-Fi scan hold" find="wifi-scan-hold">
          <Toggle
            checked={config.wifiScanHold}
            onChange={(v) => persist({ ...config, wifiScanHold: v })}
            icon={<Wifi size={16} className="text-accent2-300" />}
            label="Pause Wi-Fi network searches while playing"
            detail="Windows searches for Wi-Fi networks in the background, which can cause regular lag spikes. When a boosted game starts over Wi-Fi, FX pauses those searches and turns them back on when the game closes, when Wi-Fi disconnects, or when you switch this off. Never used while a Strict game (anti-cheat) started from FX is running. Whether it helps isn't proven yet: the Wi-Fi log below records sessions with and without it."
          />
        </Section>
      )}
      <Section title="Wi-Fi while you played" find="wifi-log">
        <div className="flex flex-wrap items-center gap-3 rounded-xl bg-white/[0.03] px-4 py-3 inner-line">
          <span className="min-w-0 flex-1 text-body text-zinc-400">
            <span className="text-zinc-200">Wi-Fi logging is {measuring ? "on" : "off"}.</span>{" "}
            {loggingNow
              ? "Recording this game's Wi-Fi now."
              : measuring
                ? "Games you play over Wi-Fi are recorded while FX measures them."
                : "Turn on \"Measure my games while I play\" in Sessions to record games played over Wi-Fi."}
            <span className="block text-small text-zinc-500">
              The log holds numbers (signal, resends, network searches, the game's connection, whether searches were paused) and your Wi-Fi
              adapter's model and driver version. No network name, location or game names. FX never sends it; you choose who gets it.
            </span>
          </span>
          <button className="btn !py-1 text-small" onClick={saveLog} disabled={saving || onWifi.length === 0}>
            {saving ? <Loader2 size={13} className="animate-spin" /> : <Wifi size={13} />} Save Wi-Fi log
          </button>
        </div>
        {err ? (
          <LoadError what="your sessions" error={err} />
        ) : onWifi.length === 0 ? (
          <p className="px-1 text-body text-zinc-500">
            Game sessions played over Wi-Fi show their signal here, how much data had to be resent, and how often Wi-Fi searched for networks.
            Sessions on a cable, and ones measured before FX read Wi-Fi, don't show here.
          </p>
        ) : (
          <div className="divide-y divide-white/[0.04] rounded-xl bg-white/[0.03] inner-line">
            {onWifi.map((r) => {
              const s = r.stats;
              const parts = [
                s.wifiSignal != null ? `${signalWord(s.wifiSignal)} signal (${Math.round(s.wifiSignal)} dBm)` : null,
                s.wifiRetry != null ? `${Math.round(s.wifiRetry)}% resent` : null,
                s.wifiSearches === 0 ? "no network searches" : `searched ${s.wifiSearches === 1 ? "once" : `${s.wifiSearches} times`}`,
                s.wifiHoldS ? `searches paused ${Math.max(1, Math.round(s.wifiHoldS / 60))} min` : null,
              ].filter(Boolean);
              return (
                <div key={r.id} className="flex items-baseline gap-3 px-4 py-2.5 text-body">
                  <span className="w-40 shrink-0 truncate text-zinc-200">{r.game}</span>
                  <span className="min-w-0 flex-1 text-zinc-400">{parts.join(" · ")}</span>
                  <span className="shrink-0 text-small text-zinc-500">{formatRelative(r.createdAt)}</span>
                </div>
              );
            })}
          </div>
        )}
      </Section>
    </>
  );
}

type CardHandlers = {
  busy: string | null;
  onFix: (c: HealthCheck) => void;
  onUndo: (c: HealthCheck) => void;
  onLink: (target: string) => void;
  stagger?: boolean;
};

function CheckGroup({ title, checks, collapsed, ...h }: { title: string; checks: HealthCheck[]; collapsed?: boolean } & CardHandlers) {
  const [open, setOpen] = useState(!collapsed);
  // Search finds features: open when search asks for one of these cards.
  const jumpId = useStore((s) => s.jump?.id);
  useEffect(() => {
    if (jumpId && checks.some((c) => findForCheck(c.id) === jumpId)) setOpen(true);
  }, [jumpId, checks]);
  return (
    <section>
      <Disclosure open={open} onToggle={() => setOpen(!open)} title={title} count={checks.length} />
      <Collapse open={open} className="grid gap-2 pt-2">
        {checks.map((c, i) => (
          <CheckCard key={c.id} c={c} index={i} {...h} />
        ))}
      </Collapse>
    </section>
  );
}

function StatusIcon({ status }: { status: HealthCheck["status"] }) {
  if (status === "critical") return <OctagonAlert size={17} className="mt-0.5 shrink-0 text-rose-400" />;
  if (status === "warn") return <CircleAlert size={17} className="mt-0.5 shrink-0 text-amber-400" />;
  if (status === "good") return <CheckCircle2 size={17} className="mt-0.5 shrink-0 text-emerald-400" />;
  return <Info size={17} className="mt-0.5 shrink-0 text-sky-300" />;
}

function CheckCard({ c, index, busy, onFix, onUndo, onLink, stagger }: { c: HealthCheck; index: number } & CardHandlers) {
  const [showSteps, setShowSteps] = useState(false);
  const working = busy === c.id;
  const locked = busy !== null; // one change at a time
  const hasActions = c.fix || c.undo || c.link || c.steps.length > 0;
  return (
    <motion.div
      initial={stagger ? { opacity: 0, y: 6 } : false}
      animate={{ opacity: 1, y: 0, transition: { delay: Math.min(index, 10) * 0.03 } }}
      className="flex items-start gap-3 rounded-xl bg-white/[0.03] px-4 py-3 inner-line"
      data-find={findForCheck(c.id)}
    >
      <StatusIcon status={c.status} />
      <div className="min-w-0 flex-1">
        <div className="flex items-baseline justify-between gap-3">
          <span className="text-lead font-medium text-zinc-100">{c.title}</span>
          <span className="shrink-0 text-small text-zinc-300">{c.value}</span>
        </div>
        {c.why && <p className="mt-0.5 text-body leading-relaxed text-zinc-400">{c.why}</p>}
        {hasActions && (
          <div className="mt-2.5 flex flex-wrap gap-2">
            {c.fix && (
              <button className="btn btn-primary !py-1 text-small" disabled={locked} onClick={() => onFix(c)}>
                {working ? <Loader2 size={13} className="animate-spin" /> : <Wand2 size={13} />} {c.fix.label}
              </button>
            )}
            {c.undo && (
              <button className="btn !py-1 text-small" disabled={locked} onClick={() => onUndo(c)}>
                {working && !c.fix ? <Loader2 size={13} className="animate-spin" /> : <RotateCcw size={13} />} Undo
              </button>
            )}
            {c.link && (
              <button className="btn !py-1 text-small" onClick={() => onLink(c.link!.target)}>
                <ExternalLink size={13} /> {c.link.label}
              </button>
            )}
            {c.steps.length > 0 && (
              <button className="btn !py-1 text-small" onClick={() => setShowSteps(!showSteps)}>
                <ListChecks size={13} /> {showSteps ? "Hide steps" : "How to fix it"}
              </button>
            )}
          </div>
        )}
        {showSteps && (
          <ol className="mt-2.5 grid list-decimal gap-1 pl-5 text-body text-zinc-300">
            {c.steps.map((s) => (
              <li key={s}>{s}</li>
            ))}
          </ol>
        )}
      </div>
    </motion.div>
  );
}

/** Hooks for the user's own scripts. Hidden by default: most people never need it. */
function AdvancedTools({
  config,
  setConfig,
  persist,
}: {
  config: OptimizerConfig;
  setConfig: (c: OptimizerConfig) => void;
  persist: (c: OptimizerConfig) => void;
}) {
  const toast = useStore((s) => s.toast);
  const [open, setOpen] = useState(false);
  const [output, setOutput] = useState<CommandOutput | null>(null);
  const [running, setRunning] = useState(false);

  const runScanCommand = async () => {
    setRunning(true);
    setOutput(null);
    try {
      setOutput(await api.optimizerRunScanCommand());
    } catch (e) {
      toast(errorText(e), "error");
    } finally {
      setRunning(false);
    }
  };

  return (
    <section data-find="own-tools">
      <Disclosure open={open} onToggle={() => setOpen(!open)} title="Advanced: connect your own tools" />
      <Collapse open={open} className="grid gap-3 pt-3">
          <p className="px-1 text-body text-zinc-400">
            Only for people who already use their own tweak or benchmark scripts. FX Launcher can run them for you before a boosted game starts,
            after it closes, or on demand. Leave these empty if you're not sure: nothing here is needed for the health check.
          </p>
          <p className="px-1 text-body text-zinc-400">
            FX can't see what your commands do, so they're never run for games marked "Commands off": ones where anti-cheat was found, may be
            in use, or couldn't be checked. The power plan switch still applies to those games.
          </p>
          <CommandField
            label="Run before a boosted game starts"
            hint="Your command can read FX_PHASE, FX_ITEM_ID, FX_ITEM_NAME, FX_ITEM_PATH and FX_ITEM_URI (the older NEXUS_ names still work)."
            value={config.beforeCommand}
            placeholder='e.g. python "C:\Tools\optimizer.py" --apply'
            onSave={(v) => persist({ ...config, beforeCommand: v })}
          />
          <CommandField
            label="Run after it closes (to undo)"
            hint="Also runs on the next start if the launcher was closed while the game was running."
            value={config.afterCommand}
            placeholder='e.g. python "C:\Tools\optimizer.py" --revert'
            onSave={(v) => persist({ ...config, afterCommand: v })}
          />
          <CommandField
            label="My scan tool"
            hint="A command whose output you want to see here, e.g. a benchmark or diagnostics script."
            value={config.scanCommand}
            placeholder='e.g. "C:\Tools\scan.exe" --report'
            onSave={(v) => persist({ ...config, scanCommand: v })}
          />
          <label className="flex items-center gap-3 px-1 text-body text-zinc-300">
            Stop a command after
            <input
              type="number"
              min={5}
              max={600}
              className="field !w-24"
              value={config.commandTimeoutSecs}
              onChange={(e) => setConfig({ ...config, commandTimeoutSecs: Number(e.target.value) || 60 })}
              onBlur={() => persist(config)}
            />
            seconds
          </label>
          {config.scanCommand.trim() && (
            <div>
              <button className="btn" onClick={runScanCommand} disabled={running}>
                {running ? <Loader2 size={15} className="animate-spin" /> : <Terminal size={15} />} Run my scan tool
              </button>
            </div>
          )}
          {output && (
            <div className="rounded-xl bg-black/40 p-4 inner-line">
              <p className="mb-2 text-small text-zinc-400">{output.timedOut ? "Timed out" : `Exit code ${output.code ?? "?"}`}</p>
              <pre className="max-h-72 overflow-auto font-mono text-small whitespace-pre-wrap text-zinc-300 select-text">
                {(output.stdout + (output.stderr ? "\n" + output.stderr : "")).trim() || "(no output)"}
              </pre>
            </div>
          )}
        </Collapse>
    </section>
  );
}

function CommandField({ label, hint, value, placeholder, onSave }: { label: string; hint: string; value: string; placeholder: string; onSave: (v: string) => void }) {
  const [v, setV] = useState(value);
  useEffect(() => setV(value), [value]);
  return (
    <label className="grid gap-1.5 rounded-xl bg-white/[0.03] p-4 inner-line">
      <span className="flex items-center gap-2 text-lead font-medium text-zinc-100">
        <Play size={13} className="text-accent-300" /> {label}
      </span>
      <span className="text-small text-zinc-500">{hint}</span>
      <input
        className="field mt-1 font-mono text-body"
        value={v}
        placeholder={placeholder}
        spellCheck={false}
        onChange={(e) => setV(e.target.value)}
        onBlur={() => v !== value && onSave(v)}
        onKeyDown={(e) => e.key === "Enter" && v !== value && onSave(v)}
      />
    </label>
  );
}
