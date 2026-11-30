import { useEffect, useMemo, useRef, useState } from "react";
import { AnimatePresence, motion } from "motion/react";
import {
  CheckCircle2,
  ChevronDown,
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
  Zap,
} from "lucide-react";
import { Toggle } from "../../components/LaunchProfileModal";
import { Section } from "../../views/SettingsView";
import { api, errorText, type Compat, type CommandOutput, type HealthCheck, type HealthReport, type Intervention, type OptimizerConfig } from "../../lib/api";
import { useStore } from "../../lib/store";
import PerfCheck from "./PerfCheck";

/**
 * PC Health Check + per-game boost. Backend: src-tauri/src/modules/health.rs
 * (read-only checks, HKCU-only undoable fixes) and optimizer.rs (launch hooks).
 */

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
  const items = useStore((s) => s.items);
  const updateItem = useStore((s) => s.updateItem);
  const perfRunning = useStore((s) => s.perfLive !== null);
  const perfAuto = useStore((s) => s.perfLive?.auto === true);
  const [config, setConfig] = useState<OptimizerConfig | null>(null);
  const [compat, setCompat] = useState<Record<number, Compat>>({});
  const [report, setReport] = useState<HealthReport | null>(null);
  const [scanning, setScanning] = useState(false);
  const [step, setStep] = useState(0);
  const [busyFix, setBusyFix] = useState<string | null>(null);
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
    setScanning(true);
    try {
      originals.current.clear();
      setReport(await api.healthScan());
    } catch (e) {
      toast(`The check didn't finish: ${errorText(e)}`, "error");
    } finally {
      setScanning(false);
    }
  };

  const replace = (id: string, next: HealthCheck) =>
    setReport((r) => (r ? { ...r, checks: r.checks.map((c) => (c.id === id ? next : c)) } : r));

  const applyFix = async (c: HealthCheck) => {
    if (!c.fix) return;
    setBusyFix(c.id);
    try {
      await api.healthApplyFix(c.fix.target);
      if (!originals.current.has(c.id)) originals.current.set(c.id, c);
      replace(c.id, { ...c, status: "good", value: "Fixed", why: "Done. You can undo this at any time.", fix: null, undo: c.fix.target, steps: [] });
      toast(`${c.fix.label}: done`, "success");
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
    <div className="min-h-0 flex-1 overflow-y-auto px-8 pb-10">
      <div className="pt-2 pb-6">
        <h1 className="font-display text-2xl font-semibold tracking-tight text-zinc-50">PC Health Check</h1>
        <p className="mt-1 max-w-2xl text-sm text-zinc-400">
          Finds common things that slow games down and explains them in plain words. Checking never changes anything. Fixes only happen when you
          click them, and every one can be undone.
        </p>
      </div>

      <div className="grid max-w-3xl gap-8">
        <div className="grid gap-4">
          <div className="flex items-center gap-4">
            <button
              className="btn btn-primary"
              onClick={runCheck}
              disabled={scanning || perfRunning}
              title={
                perfAuto
                  ? "A game is being measured in the background. Quit it or stop the measurement first, so this doesn't disturb its readings"
                  : perfRunning
                    ? "Finish the bottleneck check first, so this doesn't disturb its readings"
                    : undefined
              }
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
                  className="text-[13px] text-zinc-400"
                >
                  {STEPS[step]}
                </motion.span>
              </AnimatePresence>
            )}
            {!scanning && report && (
              <span className="text-[13px] text-zinc-400">
                {groups.attention.filter((c) => c.status !== "good").length === 0
                  ? "Nothing needs your attention."
                  : `${groups.attention.filter((c) => c.status !== "good").length} ${groups.attention.filter((c) => c.status !== "good").length === 1 ? "thing needs" : "things need"} your attention.`}
              </span>
            )}
          </div>

          {report && report.summary.length > 0 && (
            <div className="grid grid-cols-[auto_1fr] gap-x-6 gap-y-1.5 rounded-xl bg-white/[0.03] px-4 py-3 text-[13px] inner-line">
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
              <CheckGroup title="Needs attention" checks={groups.attention} busy={busyFix} onFix={applyFix} onUndo={undoFix} onLink={openLink} />
            )}
            {groups.tips.length > 0 && (
              <CheckGroup title="Good to know" checks={groups.tips} busy={busyFix} onFix={applyFix} onUndo={undoFix} onLink={openLink} />
            )}
            {groups.good.length > 0 && (
              <CheckGroup title="Looking good" checks={groups.good} busy={busyFix} onFix={applyFix} onUndo={undoFix} onLink={openLink} collapsed />
            )}
          </>
        )}

        <PerfCheck healthBusy={scanning} />

        {config && (
          <Section title="Game boost">
            <Toggle
              checked={config.powerPlanBoost}
              onChange={(v) => persist({ ...config, powerPlanBoost: v })}
              icon={<Zap size={16} className="text-accent2-300" />}
              label="High Performance while playing"
              detail="Switches Windows to full speed when a boosted game starts and back to your usual power plan when it closes."
            />
          </Section>
        )}

        <Section title={`Boosted games (${enabledCount} on)`}>
          {games.length === 0 ? (
            <p className="px-1 text-sm text-zinc-500">Add games to your library first.</p>
          ) : (
            <div className="divide-y divide-white/[0.04] rounded-xl bg-white/[0.03] inner-line">
              {games.map((g) => (
                <div key={g.id} className="flex items-center gap-3 px-4 py-2.5">
                  <span className="flex-1 truncate text-[13px] text-zinc-200">{g.name}</span>
                  {compat[g.id]?.policy === "strict" && (
                    <span className="rounded bg-white/[0.06] px-1.5 py-0.5 text-[10.5px] text-zinc-400" title={compat[g.id].reason}>
                      Commands off
                    </span>
                  )}
                  <span className="text-[11px] text-zinc-500">{g.kind === "game" ? "Game" : "App"}</span>
                  <button
                    role="switch"
                    aria-checked={g.optimizeOnLaunch}
                    aria-label={`Boost ${g.name} on launch`}
                    onClick={() => updateItem(g.id, { optimizeOnLaunch: !g.optimizeOnLaunch })}
                    className={`relative h-5 w-9 shrink-0 rounded-full transition-colors ${g.optimizeOnLaunch ? "bg-accent-400" : "bg-zinc-700"}`}
                  >
                    <span className={`absolute top-0.5 size-4 rounded-full bg-white shadow transition-[left] duration-200 ${g.optimizeOnLaunch ? "left-[18px]" : "left-0.5"}`} />
                  </button>
                </div>
              ))}
            </div>
          )}
        </Section>

        <ChangeLog refresh={`${busyFix}:${report?.checks.length ?? 0}`} />

        {config && <AdvancedTools config={config} setConfig={setConfig} persist={persist} />}
      </div>
    </div>
  );
}

const ACTION_LABEL: Record<string, string> = {
  power_plan: "Power plan",
  before_command: "Your before command",
  after_command: "Your after command",
  user_commands: "Your before/after commands",
  scan_command: "Your external scan",
  wow_addon_install: "FX addon installed",
  wow_addon_update: "FX addon updated",
  wow_addon_remove: "FX addon removed",
};
const EVENT_LABEL: Record<Intervention["event"], string> = { applied: "Done", reverted: "Undone", skipped: "Skipped", failed: "Failed" };
const AUTH_LABEL: Record<Intervention["authorization"], string> = {
  setting: "a setting you turned on",
  click: "you clicked it",
  policy: "FX's compatibility rules",
};

/** "What FX changed": every change FX made or deliberately skipped, newest first. */
function ChangeLog({ refresh }: { refresh: string }) {
  const items = useStore((s) => s.items);
  const [rows, setRows] = useState<Intervention[]>([]);
  const [open, setOpen] = useState(false);
  const [all, setAll] = useState(false);
  useEffect(() => {
    api.interventions().then(setRows).catch(() => {});
  }, [refresh, open]);
  const name = (id: number | null) => (id == null ? null : (items.find((i) => i.id === id)?.name ?? null));
  const label = (a: string) => ACTION_LABEL[a] ?? (a.startsWith("fix:") ? `PC health fix (${a.slice(4)})` : a);
  const shown = all ? rows : rows.slice(0, 15);
  return (
    <section className="grid gap-2">
      <button className="flex items-center gap-2 px-1 text-left text-[12px] font-semibold tracking-wider text-zinc-500 uppercase" onClick={() => setOpen(!open)}>
        <ChevronDown size={14} className={`transition-transform ${open ? "" : "-rotate-90"}`} />
        What FX changed <span className="font-normal text-zinc-600">({rows.length})</span>
      </button>
      {open &&
        (rows.length === 0 ? (
          <p className="px-1 text-[12.5px] text-zinc-500">Nothing yet. Every change FX makes to your PC, and every one it skips, shows up here.</p>
        ) : (
          <div className="divide-y divide-white/[0.04] rounded-xl bg-white/[0.03] inner-line">
            {shown.map((r) => (
              <div key={r.id} className="grid gap-0.5 px-4 py-2.5 text-[12.5px]">
                <div className="flex items-baseline gap-2">
                  <span className="font-medium text-zinc-100">{label(r.action)}</span>
                  <span className={r.event === "failed" ? "text-rose-400" : r.event === "skipped" ? "text-amber-300" : "text-zinc-400"}>
                    {EVENT_LABEL[r.event]}
                  </span>
                  {name(r.itemId) && <span className="truncate text-zinc-500">· {name(r.itemId)}</span>}
                  <span className="ml-auto shrink-0 text-[11px] text-zinc-500">{new Date(r.at * 1000).toLocaleString()}</span>
                </div>
                {r.outcome && <span className="text-zinc-300 select-text">{r.outcome}</span>}
                <span className="text-zinc-500">
                  Why: {r.reason} Expected: {r.expected} Allowed by {AUTH_LABEL[r.authorization]}
                  {r.scope === "session" ? ", for this session only" : ", until you undo it"}. Undo: {r.rollback}
                </span>
              </div>
            ))}
            {rows.length > shown.length && (
              <button className="w-full px-4 py-2 text-left text-[12px] text-zinc-400 hover:text-zinc-200" onClick={() => setAll(true)}>
                Show all {rows.length}
              </button>
            )}
          </div>
        ))}
    </section>
  );
}

type CardHandlers = {
  busy: string | null;
  onFix: (c: HealthCheck) => void;
  onUndo: (c: HealthCheck) => void;
  onLink: (target: string) => void;
};

function CheckGroup({ title, checks, collapsed, ...h }: { title: string; checks: HealthCheck[]; collapsed?: boolean } & CardHandlers) {
  const [open, setOpen] = useState(!collapsed);
  return (
    <section className="grid gap-2">
      <button className="flex items-center gap-2 px-1 text-left text-[12px] font-semibold tracking-wider text-zinc-500 uppercase" onClick={() => setOpen(!open)}>
        <ChevronDown size={14} className={`transition-transform ${open ? "" : "-rotate-90"}`} />
        {title} <span className="font-normal text-zinc-600">({checks.length})</span>
      </button>
      {open && checks.map((c, i) => <CheckCard key={c.id} c={c} index={i} {...h} />)}
    </section>
  );
}

function StatusIcon({ status }: { status: HealthCheck["status"] }) {
  if (status === "critical") return <OctagonAlert size={17} className="mt-0.5 shrink-0 text-rose-400" />;
  if (status === "warn") return <CircleAlert size={17} className="mt-0.5 shrink-0 text-amber-400" />;
  if (status === "good") return <CheckCircle2 size={17} className="mt-0.5 shrink-0 text-emerald-400" />;
  return <Info size={17} className="mt-0.5 shrink-0 text-sky-300" />;
}

function CheckCard({ c, index, busy, onFix, onUndo, onLink }: { c: HealthCheck; index: number } & CardHandlers) {
  const [showSteps, setShowSteps] = useState(false);
  const working = busy === c.id;
  const locked = busy !== null; // one change at a time
  const hasActions = c.fix || c.undo || c.link || c.steps.length > 0;
  return (
    <motion.div
      initial={{ opacity: 0, y: 6 }}
      animate={{ opacity: 1, y: 0, transition: { delay: Math.min(index, 10) * 0.03 } }}
      className="flex items-start gap-3 rounded-xl bg-white/[0.03] px-4 py-3 inner-line"
    >
      <StatusIcon status={c.status} />
      <div className="min-w-0 flex-1">
        <div className="flex items-baseline justify-between gap-3">
          <span className="text-[13.5px] font-medium text-zinc-100">{c.title}</span>
          <span className="shrink-0 text-[12px] text-zinc-300">{c.value}</span>
        </div>
        {c.why && <p className="mt-0.5 text-[12.5px] leading-relaxed text-zinc-400">{c.why}</p>}
        {hasActions && (
          <div className="mt-2.5 flex flex-wrap gap-2">
            {c.fix && (
              <button className="btn btn-primary !py-1 text-[12px]" disabled={locked} onClick={() => onFix(c)}>
                {working ? <Loader2 size={13} className="animate-spin" /> : <Wand2 size={13} />} {c.fix.label}
              </button>
            )}
            {c.undo && (
              <button className="btn !py-1 text-[12px]" disabled={locked} onClick={() => onUndo(c)}>
                {working && !c.fix ? <Loader2 size={13} className="animate-spin" /> : <RotateCcw size={13} />} Undo
              </button>
            )}
            {c.link && (
              <button className="btn !py-1 text-[12px]" onClick={() => onLink(c.link!.target)}>
                <ExternalLink size={13} /> {c.link.label}
              </button>
            )}
            {c.steps.length > 0 && (
              <button className="btn !py-1 text-[12px]" onClick={() => setShowSteps(!showSteps)}>
                <ListChecks size={13} /> {showSteps ? "Hide steps" : "How to fix it"}
              </button>
            )}
          </div>
        )}
        {showSteps && (
          <ol className="mt-2.5 grid list-decimal gap-1 pl-5 text-[12.5px] text-zinc-300">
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
    <section className="grid gap-3">
      <button className="flex items-center gap-2 px-1 text-left text-[12px] font-semibold tracking-wider text-zinc-500 uppercase" onClick={() => setOpen(!open)}>
        <ChevronDown size={14} className={`transition-transform ${open ? "" : "-rotate-90"}`} />
        Advanced: connect your own tools
      </button>
      {open && (
        <>
          <p className="px-1 text-[12.5px] text-zinc-400">
            Only for people who already use their own tweak or benchmark scripts. FX Launcher can run them for you before a boosted game starts,
            after it closes, or on demand. Leave these empty if you're not sure: nothing here is needed for the health check.
          </p>
          <p className="px-1 text-[12.5px] text-zinc-400">
            FX can't see what your commands do, so they're never run for games marked "Commands off": ones where anti-cheat was found, may be
            in use, or couldn't be checked. The power plan switch still applies to those games.
          </p>
          <CommandField
            label="Run before a boosted game starts"
            hint="Env vars: NEXUS_PHASE, NEXUS_ITEM_ID, NEXUS_ITEM_NAME, NEXUS_ITEM_PATH, NEXUS_ITEM_URI."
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
          <label className="flex items-center gap-3 px-1 text-[13px] text-zinc-300">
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
              <p className="mb-2 text-[12px] text-zinc-400">{output.timedOut ? "Timed out" : `Exit code ${output.code ?? "?"}`}</p>
              <pre className="max-h-72 overflow-auto font-mono text-[12px] whitespace-pre-wrap text-zinc-300 select-text">
                {(output.stdout + (output.stderr ? "\n" + output.stderr : "")).trim() || "(no output)"}
              </pre>
            </div>
          )}
        </>
      )}
    </section>
  );
}

function CommandField({ label, hint, value, placeholder, onSave }: { label: string; hint: string; value: string; placeholder: string; onSave: (v: string) => void }) {
  const [v, setV] = useState(value);
  useEffect(() => setV(value), [value]);
  return (
    <label className="grid gap-1.5 rounded-xl bg-white/[0.03] p-4 inner-line">
      <span className="flex items-center gap-2 text-[13.5px] font-medium text-zinc-100">
        <Play size={13} className="text-accent-300" /> {label}
      </span>
      <span className="text-[12px] text-zinc-500">{hint}</span>
      <input
        className="field mt-1 font-mono text-[12.5px]"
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
