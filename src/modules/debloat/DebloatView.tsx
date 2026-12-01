import { useEffect, useMemo, useState } from "react";
import { CircleAlert, Info, Loader2, RefreshCw, RotateCcw, ShieldCheck, Store, Trash2, Undo2 } from "lucide-react";
import { Chip, Collapse, LoadError, PAGE_PAD, Section, Switch, Tabs, tabPanel } from "../../components/ui";
import { errorText } from "../../lib/api";
import { debloatApi, type BatchResult, type DebloatApp, type DebloatGroup, type DebloatItem, type DebloatScan, type StartupEntry } from "../../lib/debloatApi";
import { useStore, type DebloatTab } from "../../lib/store";
import type { FindId } from "../../lib/features";

/**
 * Debloat Windows. Backend: src-tauri/src/modules/debloat/ (catalog.rs lists
 * every change). Scanning changes nothing; every change is logged and has
 * Undo. Changes for the whole PC go through one Windows permission prompt.
 */

type Tab = DebloatTab;
const TABS = [
  { id: "settings", label: "Windows settings" },
  { id: "startup", label: "Startup" },
  { id: "apps", label: "Apps" },
  { id: "skip", label: "What we skip" },
] as const;

const GROUPS: { id: DebloatGroup; title: string; find: FindId }[] = [
  { id: "ads", title: "Ads and suggestions", find: "debloat-ads" },
  { id: "privacy", title: "Privacy and data sent to Microsoft", find: "debloat-privacy" },
  { id: "ai", title: "AI features", find: "debloat-ai" },
  { id: "background", title: "Background downloads", find: "debloat-background" },
];

const STATE_LABEL: Record<DebloatItem["state"], string> = {
  windows: "As Windows set it",
  done: "Off",
  partial: "Partly off",
  missing: "Not on this PC",
};

const selectable = (i: DebloatItem, adminOk: boolean) => (i.state === "windows" || i.state === "partial") && (adminOk || !i.admin);

const ADMIN_BLOCKED =
  "FX isn't installed in Program Files, so it can't safely change settings for the whole PC. To use these, uninstall FX, then install it again and choose all users.";

/** One line for a toast: what worked, what was already done, what failed. */
function summary(r: BatchResult, verb: string): { text: string; tone: "success" | "error" | "info" } {
  const parts: string[] = [];
  if (r.done.length) parts.push(`${verb} ${r.done.length}`);
  if (r.already.length) parts.push(`${r.already.length} already that way`);
  if (r.failed.length) parts.push(`${r.failed.length} didn't work`);
  const text = parts.length ? parts.join(", ") + "." : "Nothing changed.";
  return { text, tone: r.failed.length ? "error" : r.done.length ? "success" : "info" };
}

export default function DebloatView() {
  const toast = useStore((s) => s.toast);
  // Kept in the store so search can open a tab (src/lib/jump.ts).
  const tab = useStore((s) => s.debloatTab);
  const setTab = (t: Tab) => useStore.getState().set({ debloatTab: t });
  const [scan, setScan] = useState<DebloatScan | null>(null);
  const [scanError, setScanError] = useState<string | null>(null);
  const [scanning, setScanning] = useState(false);
  const [busy, setBusy] = useState(false);
  const [last, setLast] = useState<BatchResult | null>(null);

  const rescan = async () => {
    setScanning(true);
    try {
      setScan(await debloatApi.scan());
      setScanError(null);
    } catch (e) {
      setScanError(errorText(e));
    } finally {
      setScanning(false);
    }
  };

  useEffect(() => {
    rescan();
  }, []);

  /** Runs a batch, reports it, keeps failures on screen, and rescans. */
  const run = async (what: Promise<BatchResult>, verb: string) => {
    setBusy(true);
    try {
      const r = await what;
      const s = summary(r, verb);
      toast(s.text, s.tone);
      setLast(r.failed.length || r.restorePoint ? r : null);
      return r;
    } catch (e) {
      toast(errorText(e), "error");
      return null;
    } finally {
      setBusy(false);
      rescan();
    }
  };

  const titleOf = (id: string) => scan?.items.find((i) => i.id === id)?.title ?? scan?.startup.find((s) => s.applyId === id || s.undoId === id)?.name ?? id;

  return (
    <div className={`min-h-0 flex-1 overflow-y-auto pb-10 ${PAGE_PAD}`}>
      <div className="pt-2 pb-4">
        <h1 className="font-display text-2xl font-semibold tracking-tight text-zinc-50">Debloat Windows</h1>
        <p className="mt-1 max-w-2xl text-sm text-zinc-400">
          Turns off ads, nags, tracking and apps you don't use, explained in plain words. Looking never changes anything. Nothing happens until you
          click, and every change can be undone here.
        </p>
        {scan && (
          <p className="mt-2 flex items-center gap-2 text-small text-zinc-500">
            {scan.windowsName}
            <button className="inline-flex items-center gap-1 text-zinc-400 hover:text-zinc-200 disabled:opacity-50" onClick={rescan} disabled={scanning || busy}>
              <RefreshCw size={12} className={scanning ? "animate-spin" : ""} /> Check again
            </button>
          </p>
        )}
      </div>

      <Tabs name="debloat" tabs={TABS} value={tab} onChange={setTab} label="Debloat sections" className="mb-6" />

      <div {...tabPanel("debloat", tab)} className="grid max-w-3xl gap-8">
        {scan && scan.unreadableLists.length > 0 && <UnreadableList lists={scan.unreadableLists} busy={busy} onDone={rescan} />}
        {last && <LastResult r={last} titleOf={titleOf} onClose={() => setLast(null)} />}
        {scanError && !scan && <LoadError what="the Windows settings" error={scanError} />}
        {!scan && !scanError && (
          <p className="flex items-center gap-2 text-body text-zinc-400">
            <Loader2 size={14} className="animate-spin" /> Looking at your Windows settings…
          </p>
        )}
        {scan && tab === "settings" && <SettingsPanel scan={scan} busy={busy} run={run} />}
        {scan && tab === "startup" && <StartupPanel entries={scan.startup} adminOk={scan.adminOk} busy={busy} run={run} />}
        {tab === "apps" && <AppsPanel />}
        {scan && tab === "skip" && <SkipPanel scan={scan} />}

        <p className="text-small text-zinc-500">
          Looking for gaming fixes? The{" "}
          <button className="text-accent-300 hover:underline" onClick={() => useStore.getState().set({ view: "module:optimizer" })}>
            PC Health
          </button>{" "}
          page has those.
        </p>
      </div>
    </div>
  );
}

/** A saved list FX can't read blocks every change; this is the way out. */
function UnreadableList({ lists, busy, onDone }: { lists: DebloatScan["unreadableLists"]; busy: boolean; onDone: () => void }) {
  const toast = useStore((s) => s.toast);
  const [sure, setSure] = useState(false);
  const [working, setWorking] = useState(false);
  const what = lists.map((l) => (l === "apps" ? "the apps it removed" : "the changes it made")).join(" and ");
  const go = async () => {
    setWorking(true);
    try {
      await debloatApi.startFresh();
      toast("Started a new list. Debloat works again.", "success");
    } catch (e) {
      toast(errorText(e), "error");
    } finally {
      setWorking(false);
      setSure(false);
      onDone();
    }
  };
  return (
    <div role="alert" className="grid gap-2 rounded-xl bg-amber-400/[0.06] p-4 inner-line">
      <p className="flex items-start gap-2 text-body text-zinc-200">
        <CircleAlert size={16} className="mt-0.5 shrink-0 text-amber-300" />
        <span>
          FX can't read its list of {what}, so it won't change anything here: it might save over something it needs to undo later.
        </span>
      </p>
      <p className="text-small text-zinc-400">
        Starting a new list makes Debloat work again. What FX changed before stays as it is, but loses its Undo button here; you can still change
        it back in Windows Settings. The old list is kept in FX's settings, not deleted.
      </p>
      {sure ? (
        <div className="flex flex-wrap gap-2">
          <button className="btn !py-1 text-small" onClick={go} disabled={busy || working}>
            {working ? <Loader2 size={14} className="animate-spin" /> : null} Yes, start a new list
          </button>
          <button className="btn !py-1 text-small" onClick={() => setSure(false)} disabled={working}>
            Cancel
          </button>
        </div>
      ) : (
        <button className="btn !py-1 text-small justify-self-start" onClick={() => setSure(true)} disabled={busy}>
          Start a new list
        </button>
      )}
    </div>
  );
}

function LastResult({ r, titleOf, onClose }: { r: BatchResult; titleOf: (id: string) => string; onClose: () => void }) {
  return (
    <div role="status" className="grid gap-2 rounded-xl bg-white/[0.03] p-4 inner-line">
      {r.restorePoint && (
        <p className="flex items-start gap-2 text-body text-zinc-300">
          <ShieldCheck size={16} className="mt-0.5 shrink-0 text-emerald-400" /> {r.restorePoint}
        </p>
      )}
      {r.failed.map((f) => (
        <p key={f.id} className="flex items-start gap-2 text-body text-rose-300">
          <CircleAlert size={16} className="mt-0.5 shrink-0" />
          <span>
            <span className="font-medium">{titleOf(f.id)}:</span> {f.error}
          </span>
        </p>
      ))}
      <button className="btn !py-1 text-small justify-self-start" onClick={onClose}>
        OK
      </button>
    </div>
  );
}

type Run = (what: Promise<BatchResult>, verb: string) => Promise<BatchResult | null>;

function SettingsPanel({ scan, busy, run }: { scan: DebloatScan; busy: boolean; run: Run }) {
  const [picked, setPicked] = useState<Set<string>>(new Set());
  const [open, setOpen] = useState<string | null>(null);
  const [review, setReview] = useState(false);

  // Drop picks that are no longer pickable after a rescan.
  useEffect(() => {
    setPicked((p) => new Set([...p].filter((id) => scan.items.some((i) => i.id === id && selectable(i, scan.adminOk)))));
  }, [scan]);

  const drifted = scan.items.filter((i) => i.drift);
  const byFx = scan.items.filter((i) => i.byFx);
  const chosen = scan.items.filter((i) => picked.has(i.id));
  const adminCount = chosen.filter((i) => i.admin).length;

  const toggle = (id: string, on: boolean) =>
    setPicked((p) => {
      const n = new Set(p);
      if (on) n.add(id);
      else n.delete(id);
      return n;
    });

  const pickSafe = () => setPicked(new Set(scan.items.filter((i) => selectable(i, scan.adminOk) && !i.breaks).map((i) => i.id)));

  const apply = async () => {
    const r = await run(debloatApi.apply([...picked]), "Changed");
    if (r) {
      setPicked(new Set(r.failed.map((f) => f.id)));
      setReview(false);
    }
  };

  const nothingLeft = !scan.items.some((i) => selectable(i, scan.adminOk));
  const locked = !scan.adminOk && scan.items.some((i) => i.admin);

  return (
    <>
      {drifted.length > 0 && (
        <div className="flex items-start gap-3 rounded-xl bg-amber-400/[0.06] p-4 inner-line">
          <CircleAlert size={18} className="mt-0.5 shrink-0 text-amber-300" />
          <div className="grid gap-2">
            <p className="text-body text-zinc-200">
              {drifted.some((i) => i.updatedSince) ? "Windows was updated since you made these changes, and " : ""}
              {drifted.length === 1 ? "1 setting FX turned off is" : `${drifted.length} settings FX turned off are`} back on:{" "}
              {drifted.map((i) => i.title).join(", ")}.
            </p>
            <button className="btn !py-1 text-small justify-self-start" disabled={busy} onClick={() => setPicked((p) => new Set([...p, ...drifted.map((i) => i.id)]))}>
              Select them again
            </button>
          </div>
        </div>
      )}

      {locked && (
        <p className="flex items-start gap-2 px-1 text-small text-zinc-400">
          <Info size={14} className="mt-0.5 shrink-0" />
          {ADMIN_BLOCKED}
        </p>
      )}

      {scan.newSuggestions > 0 && (
        <p className="flex items-start gap-2 px-1 text-small text-zinc-400">
          <Info size={14} className="mt-0.5 shrink-0" />
          Windows has {scan.newSuggestions} kind{scan.newSuggestions === 1 ? "" : "s"} of suggestion FX doesn't know yet. "Tips and suggested apps" covers most
          of them.
        </p>
      )}

      <div className="flex flex-wrap items-center gap-2">
        <button className="btn !py-1 text-small" disabled={busy || nothingLeft} onClick={pickSafe}>
          Select the ones with no side effects
        </button>
        {picked.size > 0 && (
          <button className="btn !py-1 text-small" disabled={busy} onClick={() => setPicked(new Set())}>
            Clear
          </button>
        )}
        {byFx.length > 0 && (
          <button className="btn !py-1 text-small ml-auto" disabled={busy} onClick={() => run(debloatApi.undo(byFx.map((i) => i.id)), "Put back")}>
            <Undo2 size={14} /> Undo all {byFx.length}
          </button>
        )}
      </div>

      {GROUPS.map((g) => {
        const items = scan.items.filter((i) => i.group === g.id);
        if (!items.length) return null;
        return (
          <Section key={g.id} title={g.title} find={g.find}>
            <div className="grid gap-2">
              {items.map((i) => (
                <ItemRow
                  key={i.id}
                  i={i}
                  adminOk={scan.adminOk}
                  picked={picked.has(i.id)}
                  onPick={(on) => toggle(i.id, on)}
                  open={open === i.id}
                  onOpen={() => setOpen(open === i.id ? null : i.id)}
                  busy={busy}
                  onUndo={() => run(debloatApi.undo([i.id]), "Put back")}
                />
              ))}
            </div>
          </Section>
        );
      })}

      {picked.size > 0 && (
        <div className="sticky bottom-0 grid gap-3 rounded-xl bg-zinc-900/95 p-4 inner-line backdrop-blur">
          {!review ? (
            <div className="flex items-center gap-3">
              <span className="flex-1 text-body text-zinc-300">
                {picked.size} selected{adminCount ? `, ${adminCount} for the whole PC` : ""}
              </span>
              <button className="btn btn-primary !py-1 text-small" disabled={busy} onClick={() => setReview(true)}>
                Review
              </button>
            </div>
          ) : (
            <>
              <ul className="grid gap-1 text-body text-zinc-300">
                {chosen.map((i) => (
                  <li key={i.id}>
                    • {i.title}
                    {i.breaks && <span className="text-amber-300"> (side effect: see details)</span>}
                  </li>
                ))}
              </ul>
              {adminCount > 0 && (
                <p className="text-small text-zinc-400">
                  {adminCount === 1 ? "1 change is" : `${adminCount} changes are`} for the whole PC, so Windows will ask for permission once.{" "}
                  {scan.restorePoints
                    ? "FX makes a restore point first."
                    : "System restore is off on this PC, so there's no restore point. Each change still has Undo here."}
                </p>
              )}
              <div className="flex gap-2">
                <button className="btn btn-primary !py-1 text-small" disabled={busy} onClick={apply}>
                  {busy ? <Loader2 size={14} className="animate-spin" /> : null} Apply {picked.size}
                </button>
                <button className="btn !py-1 text-small" disabled={busy} onClick={() => setReview(false)}>
                  Back
                </button>
              </div>
            </>
          )}
        </div>
      )}
    </>
  );
}

function ItemRow({
  i,
  adminOk,
  picked,
  onPick,
  open,
  onOpen,
  busy,
  onUndo,
}: {
  i: DebloatItem;
  adminOk: boolean;
  picked: boolean;
  onPick: (on: boolean) => void;
  open: boolean;
  onOpen: () => void;
  busy: boolean;
  onUndo: () => void;
}) {
  const canPick = selectable(i, adminOk);
  const locked = i.admin && !adminOk;
  return (
    <div className={`rounded-xl bg-white/[0.03] inner-line ${i.state === "missing" ? "opacity-60" : ""}`}>
      <div className="flex items-center gap-3 p-3">
        <input
          type="checkbox"
          className="size-4 shrink-0 cursor-pointer accent-accent-400 disabled:cursor-default"
          aria-label={`Select ${i.title}`}
          checked={picked}
          disabled={!canPick || busy}
          onChange={(e) => onPick(e.target.checked)}
        />
        <button className="flex-1 text-left" aria-expanded={open} onClick={onOpen}>
          <span className="block text-body font-medium text-zinc-100">{i.title}</span>
          <span className="block text-small text-zinc-400">{i.what}</span>
        </button>
        <div className="flex shrink-0 flex-wrap items-center justify-end gap-1.5">
          {i.drift && <Chip tone="warn">Back on</Chip>}
          {i.admin && <Chip>Whole PC</Chip>}
          <Chip>{STATE_LABEL[i.state]}</Chip>
          {i.byFx && (
            <button className="btn !py-1 text-small" disabled={busy || locked} onClick={onUndo} title={locked ? ADMIN_BLOCKED : "Put back what was there before FX"}>
              <RotateCcw size={14} /> Undo
            </button>
          )}
        </div>
      </div>
      <Collapse open={open} className="grid gap-2 px-3 pb-3 pl-10 text-small">
        <p className="text-zinc-300">{i.notice}</p>
        {i.breaks && (
          <p className="text-amber-300">
            <span className="font-medium">Side effect:</span> {i.breaks}
          </p>
        )}
        {i.note && <p className="text-zinc-400">{i.note}</p>}
        {i.homePolicy && <p className="text-zinc-400">This is a policy setting. Windows Home may ignore it.</p>}
        {i.admin && (
          <p className="text-zinc-400">
            {locked ? ADMIN_BLOCKED : "This is for every account on the PC, so Windows asks for permission before it changes."}
          </p>
        )}
        {!i.lossless && <p className="text-zinc-400">Undo lifts the block, but you turn the feature back on yourself in Windows.</p>}
      </Collapse>
    </div>
  );
}

function StartupPanel({ entries, adminOk, busy, run }: { entries: StartupEntry[]; adminOk: boolean; busy: boolean; run: Run }) {
  // If FX made the current state, switching back is its Undo, so the original
  // value comes back. Otherwise it's a new change.
  const flip = (e: StartupEntry) => {
    const fxMadeThis = e.undoId != null && e.undoId.startsWith(e.enabled ? "startup-on:" : "startup-off:");
    run(fxMadeThis ? debloatApi.undo([e.undoId!]) : debloatApi.apply([e.applyId]), "Changed");
  };
  return (
    <Section title="Programs that start with Windows" find="startup-programs">
      <p className="px-1 text-small text-zinc-400">
        Switching one off works like Task Manager's Startup tab: the program stays installed and you can switch it back on any time. Programs for every account
        ask Windows for permission.
      </p>
      {!adminOk && entries.some((e) => e.admin) && (
        <p className="flex items-start gap-2 px-1 text-small text-zinc-400">
          <Info size={14} className="mt-0.5 shrink-0" />
          {ADMIN_BLOCKED}
        </p>
      )}
      {entries.length === 0 ? (
        <p className="px-1 text-body text-zinc-400">Nothing starts with Windows from the usual places.</p>
      ) : (
        <div className="grid gap-2">
          {entries.map((e) => (
            <div key={`${e.loc}:${e.name}`} className="flex items-center gap-3 rounded-xl bg-white/[0.03] p-3 inner-line">
              <div className="min-w-0 flex-1">
                <span className="block truncate text-body font-medium text-zinc-100">{e.name}</span>
                <span className="block truncate text-small text-zinc-500" title={e.command}>
                  {e.command}
                </span>
              </div>
              {e.admin && <Chip>All accounts</Chip>}
              {e.admin && !adminOk ? (
                <span className="pointer-events-none opacity-40" title={ADMIN_BLOCKED}>
                  <Switch checked={e.enabled} label={`${e.name} starts with Windows (can't change: FX isn't installed for all users)`} onChange={() => {}} />
                </span>
              ) : (
                <Switch checked={e.enabled} label={`${e.name} starts with Windows`} onChange={() => !busy && flip(e)} />
              )}
            </div>
          ))}
        </div>
      )}
    </Section>
  );
}

function AppsPanel() {
  const toast = useStore((s) => s.toast);
  const [apps, setApps] = useState<DebloatApp[] | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [picked, setPicked] = useState<Set<string>>(new Set());
  const [confirm, setConfirm] = useState(false);
  const [busy, setBusy] = useState<string | null>(null);

  const load = async () => {
    try {
      setApps(await debloatApi.apps());
      setError(null);
    } catch (e) {
      setError(errorText(e));
    }
  };
  useEffect(() => {
    load();
  }, []);

  const shown = useMemo(() => (apps ?? []).filter((a) => a.installed || a.removedByFx), [apps]);

  const remove = async () => {
    setBusy("remove");
    try {
      const r = await debloatApi.removeApps([...picked]);
      const s = summary(r, "Removed");
      toast(s.text, s.tone);
      for (const f of r.failed) toast(`${apps?.find((a) => a.name === f.id)?.label ?? f.id}: ${f.error}`, "error");
      setPicked(new Set());
      setConfirm(false);
    } catch (e) {
      toast(errorText(e), "error");
    } finally {
      setBusy(null);
      load();
    }
  };

  const putBack = async (a: DebloatApp) => {
    setBusy(a.name);
    try {
      await debloatApi.reinstallApp(a.name);
      toast(`${a.label} is back.`, "success");
    } catch (e) {
      toast(`${a.label}: ${errorText(e)}`, "error");
    } finally {
      setBusy(null);
      load();
    }
  };

  const store = (a: DebloatApp) => debloatApi.openStore(a.name).catch((e) => toast(errorText(e), "error"));

  if (error) return <LoadError what="your apps" error={error} />;
  if (!apps)
    return (
      <p className="flex items-center gap-2 text-body text-zinc-400">
        <Loader2 size={14} className="animate-spin" /> Looking at your apps…
      </p>
    );

  return (
    <Section title="Apps that came with Windows" find="windows-apps">
      <p className="px-1 text-small text-zinc-400">
        Removes an app for your account only. Other accounts keep it, and you can put it back here. FX only lists apps that are safe to remove; Xbox, the Store,
        security and system parts are never on this list.
      </p>
      {shown.length === 0 ? (
        <p className="px-1 text-body text-zinc-400">None of the apps FX knows about are on this PC.</p>
      ) : (
        <div className="grid gap-2">
          {shown.map((a) => (
            <div key={a.name} className="flex items-center gap-3 rounded-xl bg-white/[0.03] p-3 inner-line">
              {a.installed ? (
                <input
                  type="checkbox"
                  className="size-4 shrink-0 cursor-pointer accent-accent-400"
                  aria-label={`Remove ${a.label}`}
                  checked={picked.has(a.name)}
                  disabled={busy != null}
                  onChange={(e) =>
                    setPicked((p) => {
                      const n = new Set(p);
                      if (e.target.checked) n.add(a.name);
                      else n.delete(a.name);
                      return n;
                    })
                  }
                />
              ) : (
                <span className="size-4 shrink-0" />
              )}
              <div className="min-w-0 flex-1">
                <span className="block text-body font-medium text-zinc-100">{a.label}</span>
                {a.note && <span className={`block text-small ${a.caution ? "text-amber-300" : "text-zinc-400"}`}>{a.note}</span>}
              </div>
              {!a.installed && a.removedByFx && (
                <>
                  <Chip>Removed</Chip>
                  {a.copyOnPc && (
                    <button className="btn !py-1 text-small" disabled={busy != null} onClick={() => putBack(a)}>
                      {busy === a.name ? <Loader2 size={14} className="animate-spin" /> : <RotateCcw size={14} />} Put back
                    </button>
                  )}
                  <button className="btn !py-1 text-small" onClick={() => store(a)} title="Open it in the Microsoft Store">
                    <Store size={14} /> Store
                  </button>
                </>
              )}
            </div>
          ))}
        </div>
      )}

      {picked.size > 0 && (
        <div className="sticky bottom-0 flex flex-wrap items-center gap-3 rounded-xl bg-zinc-900/95 p-4 inner-line backdrop-blur">
          {!confirm ? (
            <>
              <span className="flex-1 text-body text-zinc-300">{picked.size} selected</span>
              <button className="btn btn-primary !py-1 text-small" onClick={() => setConfirm(true)}>
                <Trash2 size={14} /> Remove
              </button>
            </>
          ) : (
            <>
              <span className="flex-1 text-body text-zinc-300">
                Remove {picked.size} app{picked.size === 1 ? "" : "s"} for your account? You can put {picked.size === 1 ? "it" : "them"} back here.
              </span>
              <button className="btn btn-primary !py-1 text-small" disabled={busy != null} onClick={remove}>
                {busy === "remove" ? <Loader2 size={14} className="animate-spin" /> : null} Remove
              </button>
              <button className="btn !py-1 text-small" disabled={busy != null} onClick={() => setConfirm(false)}>
                Cancel
              </button>
            </>
          )}
        </div>
      )}
    </Section>
  );
}

function SkipPanel({ scan }: { scan: DebloatScan }) {
  return (
    <Section title="Tweaks FX won't make, and why" find="debloat-skip">
      <p className="px-1 text-small text-zinc-400">
        Other debloat tools often include these. They either don't help, break something you'd miss, or can't be cleanly undone.
      </p>
      <div className="grid gap-2">
        {scan.myths.map((m) => (
          <div key={m.title} className="rounded-xl bg-white/[0.03] p-3 inner-line">
            <span className="block text-body font-medium text-zinc-100">{m.title}</span>
            <span className="block text-small text-zinc-400">{m.why}</span>
          </div>
        ))}
      </div>
      <p className="px-1 text-small text-zinc-500">
        Every change FX makes is listed on the PC Health page, under Changes.
      </p>
    </Section>
  );
}
