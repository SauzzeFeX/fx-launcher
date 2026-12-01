import { useEffect, useState } from "react";
import { CircleAlert, CircleCheck, Loader2, ShieldCheck } from "lucide-react";
import { Chip, LoadError, Section } from "../../components/ui";
import { errorText } from "../../lib/api";
import { sizeText, spaceApi, type SpaceAdminItem, type SpaceAdminReport, type SpaceAdminRun } from "../../lib/spaceApi";
import { useStore } from "../../lib/store";

/**
 * Free up space > Clean up > items that need administrator rights.
 * Backend: src-tauri/src/modules/space/admin.rs. Windows asks for permission
 * once for everything picked; FX runs only Windows' own tools and sends ids.
 */

const WAIT = "This can take up to half an hour. FX shows the result when Windows is done.";

export default function AdminPanel() {
  const toast = useStore((s) => s.toast);
  const [report, setReport] = useState<SpaceAdminReport | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [picked, setPicked] = useState<Set<string>>(new Set());
  const [confirming, setConfirming] = useState<string[] | null>(null);
  const [running, setRunning] = useState(false);
  const [result, setResult] = useState<SpaceAdminRun | null>(null);

  const load = async () => {
    try {
      const r = await spaceApi.adminMeasure();
      setReport(r);
      setError(null);
      setPicked((p) => new Set(r.items.filter((i) => p.has(i.id) && !i.undo).map((i) => i.id)));
    } catch (e) {
      setError(errorText(e));
    }
  };

  useEffect(() => {
    load();
  }, []);

  const run = async (ids: string[]) => {
    setConfirming(null);
    setRunning(true);
    try {
      const r = await spaceApi.adminRun(ids);
      setResult(r);
      const failed = r.items.some((i) => !i.ok);
      toast(r.stillRunning ? "Windows is still working." : failed ? "Some of it didn't go through." : "Done.", failed ? "error" : "success");
      setPicked(new Set());
    } catch (e) {
      toast(errorText(e), "error");
    } finally {
      setRunning(false);
      load();
    }
  };

  if (error && !report) return <LoadError what="the items that need administrator rights" error={error} />;
  if (!report || report.items.length === 0) return null;

  const locked = !report.adminOk;
  const cleanItems = report.items.filter((i) => !i.undo || i.id === "hibernate-off");
  const undoItems = report.items.filter((i) => i.undo && i.id !== "hibernate-off");
  const chosen = cleanItems.filter((i) => picked.has(i.id));
  const seen = chosen.reduce((n, i) => n + (i.bytes ?? 0), 0);
  const unseen = chosen.some((i) => i.bytes === null);
  const disabled = locked || running;

  const pick = (id: string, on: boolean) => {
    setConfirming(null);
    setPicked((p) => {
      const n = new Set(p);
      if (on) n.add(id);
      else n.delete(id);
      return n;
    });
  };

  return (
    <Section title="Needs administrator rights" find="space-admin">
      <p className="text-body text-zinc-400">These use Windows' own tools. Windows asks for permission once for everything you pick.</p>
      {locked && report.blocked && <p className="text-body text-amber-300">{report.blocked}</p>}
      {result && <RunResult r={result} onClose={() => setResult(null)} />}

      <div className="grid gap-2">
        {cleanItems.map((i) => (
          <AdminRow key={i.id} i={i} picked={picked.has(i.id)} onPick={(on) => pick(i.id, on)} disabled={disabled} />
        ))}
        {undoItems.map((i) => (
          <div key={i.id} className="grid gap-2 rounded-xl bg-white/[0.03] p-3 inner-line">
            <p className="text-body font-medium text-zinc-100">{i.title}</p>
            <p className="text-small text-zinc-400">{i.what}</p>
            <p className="text-small text-zinc-400">
              <span className="font-medium">Afterwards:</span> {i.after}
            </p>
            <button
              className="btn !py-1 text-small justify-self-start"
              disabled={disabled}
              onClick={() => setConfirming([i.id])}
              title={locked ? (report.blocked ?? undefined) : undefined}
            >
              <ShieldCheck size={14} /> {i.title}
            </button>
          </div>
        ))}
      </div>

      <div className="grid gap-2 rounded-xl bg-white/[0.03] p-3 inner-line">
        {confirming ? (
          <>
            <p className="text-body text-zinc-200">Windows will ask for permission. {WAIT}</p>
            <div className="flex flex-wrap gap-2">
              <button className="btn !py-1 text-small" onClick={() => run(confirming)} disabled={disabled}>
                <ShieldCheck size={14} /> Continue
              </button>
              <button className="btn !py-1 text-small" onClick={() => setConfirming(null)}>
                Cancel
              </button>
            </div>
          </>
        ) : (
          <div className="flex flex-wrap items-center gap-2">
            <button className="btn !py-1 text-small" onClick={() => setConfirming(chosen.map((i) => i.id))} disabled={disabled || chosen.length === 0}>
              {running ? <Loader2 size={14} className="animate-spin" /> : <ShieldCheck size={14} />}
              {running ? "Windows is working…" : "Clean with Windows' tools"}
            </button>
            <span className="text-small text-zinc-500">
              {locked
                ? "Locked: see above."
                : running
                  ? WAIT
                  : chosen.length === 0
                    ? "Pick what to clean."
                    : seen > 0
                      ? `At least ${sizeText(seen)}${unseen ? ", plus what FX can't see" : ""}.`
                      : "FX can't see these sizes; the result shows what was freed."}
            </span>
          </div>
        )}
      </div>
    </Section>
  );
}

function AdminRow({ i, picked, onPick, disabled }: { i: SpaceAdminItem; picked: boolean; onPick: (on: boolean) => void; disabled: boolean }) {
  return (
    <div className="grid gap-1 rounded-xl bg-white/[0.03] p-3 inner-line">
      <div className="flex items-center gap-3">
        <input
          type="checkbox"
          className="size-4 shrink-0 cursor-pointer accent-accent-400 disabled:cursor-default"
          aria-label={`Select ${i.title}`}
          checked={picked}
          disabled={disabled}
          onChange={(e) => onPick(e.target.checked)}
        />
        <span className="flex-1 text-body font-medium text-zinc-100">{i.title}</span>
        {i.undo && <Chip>Undo here</Chip>}
        <span className="min-w-20 text-right text-body tabular-nums text-zinc-200">{i.bytes !== null ? sizeText(i.bytes) : "Size unknown"}</span>
      </div>
      <div className="grid gap-1 pl-7 text-small">
        <p className="text-zinc-400">{i.what}</p>
        <p className={i.undo ? "text-amber-300" : "text-zinc-400"}>
          <span className="font-medium">Afterwards:</span> {i.after}
        </p>
        {i.unseen && <p className="text-zinc-500">{i.unseen}</p>}
      </div>
    </div>
  );
}

function RunResult({ r, onClose }: { r: SpaceAdminRun; onClose: () => void }) {
  const freed = r.before !== null && r.after !== null ? r.after - r.before : null;
  return (
    <div role="status" className="grid gap-2 rounded-xl bg-white/[0.03] p-4 inner-line">
      {r.before !== null && r.after !== null && (
        <p className="text-body text-zinc-200">
          Free space on the Windows drive: {sizeText(r.before)} before, {sizeText(r.after)} after
          {freed !== null && freed > 0 ? ` (${sizeText(freed)} more).` : "."}
        </p>
      )}
      {r.items.map((o) => (
        <p key={o.id} className={`flex items-start gap-2 text-body ${o.ok ? "text-zinc-300" : "text-rose-300"}`}>
          {o.ok ? <CircleCheck size={16} className="mt-0.5 shrink-0 text-emerald-400" /> : <CircleAlert size={16} className="mt-0.5 shrink-0" />}
          <span>
            <span className="font-medium">{o.title}:</span> {o.message}
          </span>
        </p>
      ))}
      <p className="text-small text-zinc-500">Each one is listed under Changes on the PC Health page. Other programs also change free space, so the difference is a guide.</p>
      <button className="btn !py-1 text-small justify-self-start" onClick={onClose}>
        OK
      </button>
    </div>
  );
}
