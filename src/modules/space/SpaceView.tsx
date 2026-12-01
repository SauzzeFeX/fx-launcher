import { useEffect, useMemo, useState } from "react";
import { CircleAlert, CircleCheck, HardDrive, Loader2, RefreshCw, Trash2 } from "lucide-react";
import { Chip, Collapse, LoadError, PAGE_PAD_WIDE, Section, Tabs, tabPanel } from "../../components/ui";
import { api, errorText } from "../../lib/api";
import { sizeText, spaceApi, type SpaceDrive, type SpaceOutcome, type SpaceReport, type SpaceTarget } from "../../lib/spaceApi";
import { useStore, type SpaceTab } from "../../lib/store";
import AdminPanel from "./AdminPanel";
import DiskMap from "./DiskMap";
import GamesPanel from "./GamesPanel";

/**
 * Free up space. Backend: src-tauri/src/modules/space/ (catalog.rs lists
 * everything it can clean). Measuring never deletes; the page sends ids only,
 * and every clean is logged in "What FX changed".
 */

const selectable = (t: SpaceTarget) => t.files > 0 && !t.blocked;

const TABS = [
  { id: "clean", label: "Clean up" },
  { id: "map", label: "What's using space" },
  { id: "games", label: "Games" },
] as const;
type Tab = SpaceTab;

export default function SpaceView() {
  const toast = useStore((s) => s.toast);
  // Kept in the store so search can open a tab (src/lib/jump.ts).
  const tab = useStore((s) => s.spaceTab);
  const setTab = (t: Tab) => useStore.getState().set({ spaceTab: t });
  const [report, setReport] = useState<SpaceReport | null>(null);
  const [loadError, setLoadError] = useState<string | null>(null);
  const [measuring, setMeasuring] = useState(false);
  const [picked, setPicked] = useState<Set<string>>(new Set());
  const [open, setOpen] = useState<string | null>(null);
  const [confirming, setConfirming] = useState(false);
  const [cleaning, setCleaning] = useState(false);
  const [results, setResults] = useState<SpaceOutcome[] | null>(null);

  const measure = async (first = false) => {
    setMeasuring(true);
    try {
      const r = await spaceApi.measure();
      setReport(r);
      setLoadError(null);
      // Keep what's still cleanable picked; the first time, pick the safe ones.
      setPicked((p) => new Set(r.targets.filter((t) => selectable(t) && (first ? t.preselect : p.has(t.id))).map((t) => t.id)));
    } catch (e) {
      setLoadError(errorText(e));
    } finally {
      setMeasuring(false);
    }
  };

  useEffect(() => {
    measure(true);
  }, []);

  const chosen = useMemo(() => report?.targets.filter((t) => picked.has(t.id) && selectable(t)) ?? [], [report, picked]);
  const total = chosen.reduce((n, t) => n + t.bytes, 0);
  const busy = measuring || cleaning;

  const pick = (id: string, on: boolean) => {
    setConfirming(false);
    setPicked((p) => {
      const n = new Set(p);
      if (on) n.add(id);
      else n.delete(id);
      return n;
    });
  };

  const pickSafe = () => {
    setConfirming(false);
    setPicked(new Set(report?.targets.filter((t) => selectable(t) && t.preselect).map((t) => t.id)));
  };

  const clean = async () => {
    setConfirming(false);
    setCleaning(true);
    try {
      const r = await spaceApi.clean(chosen.map((t) => t.id));
      const freed = r.reduce((n, o) => n + o.bytes, 0);
      const failed = r.filter((o) => !o.ok).length;
      toast(
        freed > 0 ? `Freed ${sizeText(freed)}.` : failed ? "Nothing was cleaned." : "Nothing to clean.",
        failed ? "error" : freed > 0 ? "success" : "info",
      );
      setResults(r);
    } catch (e) {
      toast(errorText(e), "error");
    } finally {
      setCleaning(false);
      measure();
    }
  };

  return (
    <div className={`min-h-0 flex-1 overflow-y-auto pb-10 ${PAGE_PAD_WIDE}`}>
      <div className="pt-2 pb-4">
        <h1 className="font-display text-2xl font-semibold tracking-tight text-zinc-50">Free up space</h1>
        <p className="mt-1 max-w-2xl text-sm text-zinc-400">
          Finds leftovers that are safe to delete and explains each one in plain words. Looking never deletes anything. Nothing goes until
          you click, and FX never touches your games or your own files.
        </p>
        {report && tab === "clean" && (
          <button
            className="mt-2 inline-flex items-center gap-1 text-small text-zinc-400 hover:text-zinc-200 disabled:opacity-50"
            onClick={() => measure()}
            disabled={busy}
          >
            <RefreshCw size={12} className={measuring ? "animate-spin" : ""} /> Check again
          </button>
        )}
      </div>

      <Tabs name="space" tabs={TABS} value={tab} onChange={setTab} label="Free up space sections" className="mb-6" />

      {tab === "map" && (
        <div {...tabPanel("space", "map")} className="max-w-5xl">
          <DiskMap drives={report?.drives ?? []} />
        </div>
      )}

      {tab === "games" && (
        <div {...tabPanel("space", "games")} className="max-w-3xl">
          <GamesPanel />
        </div>
      )}

      {tab === "clean" && (
        <div {...tabPanel("space", "clean")} className="grid max-w-3xl gap-8">
          {report && report.drives.length > 0 && <Drives drives={report.drives} />}
          {results && <Results results={results} onClose={() => setResults(null)} />}
          {loadError && !report && <LoadError what="what can be cleaned" error={loadError} />}
          {!report && !loadError && (
            <p className="flex items-center gap-2 text-body text-zinc-400">
              <Loader2 size={14} className="animate-spin" /> Measuring what can be cleaned…
            </p>
          )}

          {report && (
            <Section title="Clean up" find="space-clean">
              <div className="grid gap-2">
                {report.targets.map((t) => (
                  <TargetRow
                    key={t.id}
                    t={t}
                    picked={picked.has(t.id)}
                    onPick={(on) => pick(t.id, on)}
                    open={open === t.id}
                    onOpen={() => setOpen(open === t.id ? null : t.id)}
                    busy={busy}
                  />
                ))}
              </div>

              <div className="grid gap-2 rounded-xl bg-white/[0.03] p-3 inner-line">
                {confirming ? (
                  <>
                    <p className="text-body text-zinc-200">
                      Delete {sizeText(total)} for good? These files skip the Recycle Bin.
                      {chosen.some((t) => t.id === "recycle-bin") && " Files in the Recycle Bin can't be brought back afterwards."}
                    </p>
                    <div className="flex flex-wrap gap-2">
                      <button className="btn !py-1 text-small" onClick={clean} disabled={busy}>
                        <Trash2 size={14} /> Yes, delete
                      </button>
                      <button className="btn !py-1 text-small" onClick={() => setConfirming(false)}>
                        Cancel
                      </button>
                    </div>
                  </>
                ) : (
                  <div className="flex flex-wrap items-center gap-2">
                    <button className="btn !py-1 text-small" onClick={() => setConfirming(true)} disabled={busy || chosen.length === 0}>
                      {cleaning ? <Loader2 size={14} className="animate-spin" /> : <Trash2 size={14} />}
                      {cleaning ? "Cleaning…" : chosen.length ? `Clean ${sizeText(total)}` : "Clean"}
                    </button>
                    <button className="btn !py-1 text-small" onClick={pickSafe} disabled={busy}>
                      Pick the safe ones
                    </button>
                    <span className="text-small text-zinc-500">
                      {cleaning ? "Big caches can take a minute." : chosen.length ? `${chosen.length} picked` : "Pick what to clean."}
                    </span>
                  </div>
                )}
              </div>
            </Section>
          )}

          {report && <AdminPanel />}

          <p className="text-small text-zinc-500">
            Windows can clear old temporary files on its own with Storage Sense.{" "}
            <button
              className="text-accent-300 hover:underline"
              onClick={() => api.healthOpenLink("ms-settings:storagesense").catch((e) => toast(errorText(e), "error"))}
            >
              Open Storage Sense
            </button>
          </p>
        </div>
      )}
    </div>
  );
}

function Drives({ drives }: { drives: SpaceDrive[] }) {
  return (
    <div className="grid gap-3 sm:grid-cols-2">
      {drives.map((d) => {
        const used = d.total > 0 ? Math.min(1, Math.max(0, (d.total - d.free) / d.total)) : 0;
        const low = d.total > 0 && d.free / d.total < 0.1;
        return (
          <div key={d.mount} className="grid gap-2 rounded-xl bg-white/[0.03] p-3 inner-line">
            <p className="flex items-center gap-2 text-body text-zinc-200">
              <HardDrive size={16} className="shrink-0 text-zinc-400" />
              <span className="font-medium">{d.mount}</span>
              <span className="text-zinc-400">
                {sizeText(d.free)} free of {sizeText(d.total)}
              </span>
            </p>
            <div
              className="h-1.5 overflow-hidden rounded-full bg-white/[0.06]"
              role="meter"
              aria-label={`${d.mount} space used`}
              aria-valuemin={0}
              aria-valuemax={100}
              aria-valuenow={Math.round(used * 100)}
            >
              <div className={`h-full rounded-full ${low ? "bg-amber-400" : "bg-accent-400"}`} style={{ width: `${used * 100}%` }} />
            </div>
          </div>
        );
      })}
    </div>
  );
}

function TargetRow({
  t,
  picked,
  onPick,
  open,
  onOpen,
  busy,
}: {
  t: SpaceTarget;
  picked: boolean;
  onPick: (on: boolean) => void;
  open: boolean;
  onOpen: () => void;
  busy: boolean;
}) {
  const can = selectable(t);
  const empty = t.files === 0 && !t.blocked;
  return (
    <div className={`rounded-xl bg-white/[0.03] inner-line ${empty ? "opacity-60" : ""}`}>
      <div className="flex items-center gap-3 p-3">
        <input
          type="checkbox"
          className="size-4 shrink-0 cursor-pointer accent-accent-400 disabled:cursor-default"
          aria-label={`Select ${t.title}`}
          checked={picked && can}
          disabled={!can || busy}
          onChange={(e) => onPick(e.target.checked)}
        />
        <button className="flex-1 text-left" aria-expanded={open} onClick={onOpen}>
          <span className="block text-body font-medium text-zinc-100">{t.title}</span>
          {t.blocked && <span className="block text-small text-amber-300">{t.blocked}</span>}
        </button>
        <div className="flex shrink-0 flex-wrap items-center justify-end gap-1.5">
          {t.caution && <Chip tone="warn">Read first</Chip>}
          {t.rebuilt && <Chip>Grows back</Chip>}
          <span className="min-w-20 text-right text-body tabular-nums text-zinc-200">{empty ? "Nothing to clean" : sizeText(t.bytes)}</span>
        </div>
      </div>
      <Collapse open={open} className="grid gap-2 px-3 pb-3 pl-10 text-small">
        <p className="text-zinc-300">{t.what}</p>
        <p className={t.caution ? "text-amber-300" : "text-zinc-400"}>
          <span className="font-medium">Afterwards:</span> {t.after}
        </p>
        {t.files > 0 && (
          <p className="text-zinc-500">
            {t.files.toLocaleString("en-US")} {t.files === 1 ? "file" : "files"}. Anything in use when you clean is left alone.
          </p>
        )}
      </Collapse>
    </div>
  );
}

function Results({ results, onClose }: { results: SpaceOutcome[]; onClose: () => void }) {
  return (
    <div role="status" className="grid gap-2 rounded-xl bg-white/[0.03] p-4 inner-line">
      {results.map((o) => (
        <p key={o.id} className={`flex items-start gap-2 text-body ${o.ok ? "text-zinc-300" : "text-rose-300"}`}>
          {o.ok ? (
            <CircleCheck size={16} className="mt-0.5 shrink-0 text-emerald-400" />
          ) : (
            <CircleAlert size={16} className="mt-0.5 shrink-0" />
          )}
          <span>
            <span className="font-medium">{o.title || "Unknown item"}:</span> {o.message}
          </span>
        </p>
      ))}
      <p className="text-small text-zinc-500">Each one is listed under Changes on the PC Health page.</p>
      <button className="btn !py-1 text-small justify-self-start" onClick={onClose}>
        OK
      </button>
    </div>
  );
}
