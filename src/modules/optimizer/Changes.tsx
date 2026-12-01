import { useEffect, useState } from "react";
import { motion } from "motion/react";
import { Chip, LoadError, Section } from "../../components/ui";
import { api, errorText, type Intervention, type ProofResult } from "../../lib/api";
import { formatRelative, formatWhen } from "../../lib/format";
import { useStore } from "../../lib/store";
import { glide } from "../../lib/motion";

/**
 * The Changes tab: whether each change helped (proof.rs), and the log of
 * everything FX changed or skipped (interventions.rs).
 */
export default function Changes() {
  // Undo from "Did it help?" adds a row to the change log.
  const [logVersion, setLogVersion] = useState(0);
  return (
    <>
      <ProofList onChanged={() => setLogVersion((v) => v + 1)} />
      <ChangeLog version={logVersion} />
    </>
  );
}

export const PROOF_LABEL = { helped: "It helped", no_change: "No clear change", worse: "Made it worse", not_enough: "Waiting for a check" } as const;

/** The verdict chip; an undone change that was never judged isn't waiting for anything. */
function proofLabel(p: ProofResult, measuring: boolean): string {
  if (p.verdict !== "not_enough") return PROOF_LABEL[p.verdict];
  if (p.experiment.undoneAt != null) return "Not judged";
  return measuring ? "Waiting for your next game" : PROOF_LABEL.not_enough;
}

function ProofList({ onChanged }: { onChanged: () => void }) {
  const toast = useStore((s) => s.toast);
  const version = useStore((s) => s.perfVersion);
  const measuring = useStore((s) => s.settings.measureGames);
  const [proofs, setProofs] = useState<ProofResult[]>([]);
  const [busy, setBusy] = useState<number | null>(null);
  const [err, setErr] = useState<string | null>(null);
  const reload = () =>
    api
      .proofResults()
      .then((p) => (setProofs(p), setErr(null)))
      .catch((e) => setErr(errorText(e)));
  useEffect(() => {
    reload();
  }, [version]);
  const act = async (id: number, f: (id: number) => Promise<void>, done?: string) => {
    setBusy(id);
    try {
      await f(id);
      if (done) toast(done, "info");
      reload();
      onChanged();
    } catch (e) {
      toast(errorText(e), "error");
    } finally {
      setBusy(null);
    }
  };
  return (
    <Section title="Did it help?" find="did-it-help">
      {err && <LoadError what="the comparisons" error={err} />}
      {proofs.length === 0 && !err && (
        <p className="px-1 text-body text-zinc-500">
          When you apply a PC health fix or boost a game, FX compares your next measured sessions with the ones before and shows here whether it
          helped. Changes FX notices on its own show here too: a graphics driver, Windows or game update, new graphics settings, or addons added
          or removed.
        </p>
      )}
      {proofs.map((p) => (
        <div key={p.experiment.id} className="grid gap-1.5 rounded-xl bg-white/[0.03] px-4 py-3 inner-line">
          <div className="flex flex-wrap items-center gap-2">
            <span className="min-w-0 flex-1 truncate text-body font-medium text-zinc-100">{p.experiment.label}</span>
            <Chip tone={p.verdict === "worse" ? "warn" : undefined}>{proofLabel(p, measuring)}</Chip>
            <span className="text-small text-zinc-500">{formatRelative(p.experiment.appliedAt)}</span>
          </div>
          <ProofRail p={p} />
          {p.games.length === 0 ? (
            p.experiment.undoneAt == null && (
              <p className="text-body text-zinc-400">
                {measuring
                  ? "Play a game for 3 minutes or more from FX Launcher or the dock; it's measured in the background."
                  : "Play a game with Play & check (3 minutes or more), or turn on \"Measure my games while I play\" in Game sessions, to see whether this made a difference."}
              </p>
            )
          ) : (
            p.games.map((g) => (
              <div key={g.itemId} className="text-body leading-relaxed text-zinc-400">
                <span className="text-zinc-200">{g.game}:</span> {g.text}
                {g.caveat && <span className="block text-zinc-500">{g.caveat}</span>}
              </div>
            ))
          )}
          {p.experiment.fix.startsWith("noticed_") && <p className="text-small text-zinc-500">FX noticed this change; it didn't make it.</p>}
          {p.experiment.undoneAt != null && <p className="text-small text-zinc-500">Undone {formatRelative(p.experiment.undoneAt)}.</p>}
          <div className="flex flex-wrap gap-2">
            {p.verdict === "worse" && p.canUndo && (
              <button className="btn !py-1 text-small" disabled={busy != null} onClick={() => act(p.experiment.id, (id) => api.proofUndo(id).then(() => useStore.getState().set({ healthReport: null })), "Change undone.")}>
                Undo this change
              </button>
            )}
            <button className="btn !py-1 text-small" disabled={busy != null} onClick={() => act(p.experiment.id, api.proofDismiss)}>
              Hide
            </button>
          </div>
        </div>
      ))}
    </Section>
  );
}

/** Sessions after a change before it's judged (proof::MIN_AFTER). */
const MIN_AFTER = 2;

/** Where a change is: made, measured, judged, and undone if it was. */
function ProofRail({ p }: { p: ProofResult }) {
  const judged = p.verdict !== "not_enough";
  const measured = Math.min(MIN_AFTER, Math.max(0, ...p.games.map((g) => g.afterN)));
  const enough = judged || measured >= MIN_AFTER;
  // Per game when there's one; with several, each game's line below says where it is.
  const counting = p.games.length <= 1 ? `Measured ${measured} of ${MIN_AFTER} sessions` : "Measuring";
  const steps = [
    { id: "made", label: p.experiment.fix.startsWith("noticed_") ? "Noticed" : "Applied", done: true },
    { id: "measured", label: enough ? "Measured" : counting, done: enough },
    // Enough sessions but no verdict: it needs sessions from before, or FX is still learning the game.
    { id: "verdict", label: judged || !enough ? "Verdict" : "Verdict: see below", done: judged },
  ];
  if (p.experiment.undoneAt != null) steps.push({ id: "undone", label: "Undone", done: true });
  const at = steps.findIndex((s) => !s.done);
  return (
    <ol className="flex flex-wrap items-center gap-x-2 gap-y-1 text-cap" aria-label="Progress of this change">
      {steps.map((s, i) => (
        <li key={s.id} className="flex items-center gap-2" aria-current={i === at ? "step" : undefined}>
          {i > 0 && (
            <span className="relative h-px w-5 overflow-hidden bg-white/10" aria-hidden>
              <motion.span
                className="absolute inset-0 origin-left bg-accent-300/70"
                initial={false}
                animate={{ scaleX: s.done || i === at ? 1 : 0 }}
                transition={glide}
              />
            </span>
          )}
          <span className={`size-2 rounded-full ${s.done ? "bg-accent-300" : i === at ? "ring-1 ring-accent-300" : "bg-white/15"}`} aria-hidden />
          <span className={s.done ? "text-zinc-300" : i === at ? "text-zinc-200" : "text-zinc-500"}>
            <span className="sr-only">{s.done ? "Done: " : i === at ? "Now: " : "Next: "}</span>
            {s.label}
          </span>
        </li>
      ))}
    </ol>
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
  wifi_scan_hold: "Wi-Fi scan hold",
  "gameflag:fso": "Fullscreen optimizations",
};
/** PC health fixes by id (see fix_why in interventions.rs). */
const FIX_LABEL: Record<string, string> = {
  gamemode: "Game Mode",
  gamedvr: "Background recording",
  gpupref: "Graphics card preference",
  mouseaccel: "Mouse acceleration",
  frametiming: "Frame timing",
};
const EVENT_LABEL: Record<Intervention["event"], string> = { applied: "Done", reverted: "Undone", skipped: "Skipped", failed: "Failed" };
const AUTH_LABEL: Record<Intervention["authorization"], string> = {
  setting: "You turned this on in settings.",
  click: "You clicked it.",
  policy: "Decided by FX's compatibility rules.",
};

/** "What FX changed": every change FX made or deliberately skipped, newest first. */
function ChangeLog({ version }: { version: number }) {
  const items = useStore((s) => s.items);
  const [rows, setRows] = useState<Intervention[]>([]);
  const [all, setAll] = useState(false);
  const [err, setErr] = useState<string | null>(null);
  useEffect(() => {
    api
      .interventions()
      .then((r) => (setRows(r), setErr(null)))
      .catch((e) => setErr(errorText(e)));
  }, [version]);
  const name = (id: number | null) => (id == null ? null : (items.find((i) => i.id === id)?.name ?? null));
  const label = (a: string) =>
    ACTION_LABEL[a] ??
    (a.startsWith("fix:") ? (FIX_LABEL[a.slice(4)] ?? "PC health fix") : a.startsWith("debloat-app:") ? "Debloat: app" : a.startsWith("debloat:") ? "Debloat" : a.startsWith("space:") ? "Free up space" : a);
  const shown = all ? rows : rows.slice(0, 15);
  return (
    <Section title={err ? "What FX changed" : `What FX changed (${rows.length})`} find="change-log">
      {err ? (
        <LoadError what="the change log" error={err} />
      ) : rows.length === 0 ? (
        <p className="px-1 text-body text-zinc-500">Nothing yet. Every change FX makes to your PC, and every one it skips, shows up here.</p>
      ) : (
        <div className="divide-y divide-white/[0.04] rounded-xl bg-white/[0.03] inner-line">
          {shown.map((r) => (
            <div key={r.id} className="grid gap-0.5 px-4 py-2.5 text-body">
              <div className="flex items-baseline gap-2">
                <span className="font-medium text-zinc-100">{label(r.action)}</span>
                <span className={r.event === "failed" ? "text-rose-400" : r.event === "skipped" ? "text-amber-300" : "text-zinc-400"}>
                  {EVENT_LABEL[r.event]}
                </span>
                {name(r.itemId) && <span className="truncate text-zinc-500">· {name(r.itemId)}</span>}
                <span className="ml-auto shrink-0 text-cap text-zinc-500">{formatWhen(r.at * 1000)}</span>
              </div>
              {r.outcome && <span className="text-zinc-300 select-text">{r.outcome}</span>}
              <span className="text-zinc-400">
                {r.reason} {r.expected}
              </span>
              <span className="text-zinc-500">
                {AUTH_LABEL[r.authorization]} {r.scope === "session" ? "For this session only." : "Lasts until you undo it."} {r.rollback}
              </span>
            </div>
          ))}
          {rows.length > shown.length && (
            <button className="w-full px-4 py-2 text-left text-small text-zinc-400 hover:text-zinc-200" onClick={() => setAll(true)}>
              Show all {rows.length}
            </button>
          )}
        </div>
      )}
    </Section>
  );
}
