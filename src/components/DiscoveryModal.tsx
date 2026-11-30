import { memo, useEffect, useMemo, useRef, useState } from "react";
import { motion } from "motion/react";
import { BadgeCheck, EyeOff, Loader2, Plus, Undo2 } from "lucide-react";
import Modal from "./Modal";
import { api, errorText, fileUrl, steamCapsule, type Candidate, type Kind } from "../lib/api";
import { hueFor, monogram, SOURCE_LABELS } from "../lib/format";
import { useStore, type DiscoveryTab } from "../lib/store";

const PAGE = 120;

export default function DiscoveryModal() {
  const open = useStore((s) => s.discoveryOpen);
  const discovered = useStore((s) => s.discovered);
  const source = useStore((s) => s.discoverySource);
  const initialTab = useStore((s) => s.discoveryTab);
  const set = useStore((s) => s.set);
  const toast = useStore((s) => s.toast);
  const upsertItems = useStore((s) => s.upsertItems);

  const [rows, setRows] = useState<Candidate[]>([]);
  const [tab, setTab] = useState<DiscoveryTab>("new");
  const [checked, setChecked] = useState<Set<string>>(new Set());
  const [limit, setLimit] = useState(PAGE);
  const [busy, setBusy] = useState<"add" | "ignore" | "restore" | null>(null);

  const wasOpen = useRef(false);
  useEffect(() => {
    const opening = open && !wasOpen.current;
    wasOpen.current = open;
    if (!opening) return;
    setRows(discovered);
    setTab(initialTab);
    setChecked(initialTab === "new" ? new Set(discovered.filter((c) => c.verified && !c.ignored).map((c) => c.key)) : new Set());
    setLimit(PAGE);
  }, [open, discovered, initialTab]);

  const close = () => set({ discoveryOpen: false });
  const newCount = useMemo(() => rows.filter((r) => !r.ignored).length, [rows]);
  const ignoredCount = rows.length - newCount;
  const visible = useMemo(() => rows.filter((r) => r.ignored === (tab === "ignored")), [rows, tab]);
  const verifiedCount = useMemo(() => visible.filter((r) => r.verified).length, [visible]);
  const allChecked = visible.length > 0 && checked.size === visible.length;

  const switchTab = (t: DiscoveryTab) => {
    setTab(t);
    setChecked(new Set());
    setLimit(PAGE);
  };

  const toggle = (key: string) =>
    setChecked((prev) => {
      const next = new Set(prev);
      if (next.has(key)) next.delete(key);
      else next.add(key);
      return next;
    });

  const setKind = (key: string, kind: Kind) => setRows((rs) => rs.map((r) => (r.key === key ? { ...r, kind } : r)));

  /** Apply a change to handled rows locally and in the shared "discovered" list. null removes the row. */
  const update = (keys: Set<string>, change: (c: Candidate) => Candidate | null) => {
    const apply = (list: Candidate[]) =>
      list.flatMap((c) => {
        if (!keys.has(c.key)) return [c];
        const next = change(c);
        return next ? [next] : [];
      });
    const local = apply(rows);
    setRows(local);
    setChecked(new Set());
    const shared = apply(useStore.getState().discovered);
    set({ discovered: shared, hasNewDiscoveries: shared.some((c) => !c.ignored) });
    if (local.length === 0) close();
  };

  const picked = () => visible.filter((r) => checked.has(r.key));
  const plural = (n: number) => `${n} item${n === 1 ? "" : "s"}`;

  const addSelected = async () => {
    const list = picked();
    if (!list.length) return;
    setBusy("add");
    try {
      const added = await api.importCandidates(list);
      upsertItems(added);
      toast(`Added ${plural(added.length)} to your library. Fetching artwork…`, "success");
      update(new Set(list.map((p) => p.key)), () => null);
    } catch (e) {
      toast(`Couldn't add items: ${errorText(e)}`, "error");
    } finally {
      setBusy(null);
    }
  };

  const ignoreSelected = async () => {
    const list = picked();
    if (!list.length) return;
    setBusy("ignore");
    try {
      await api.ignoreCandidates(list);
      toast(`Ignored ${plural(list.length)}. Changed your mind? They're on the Ignored tab.`, "info");
      update(new Set(list.map((p) => p.key)), (c) => ({ ...c, ignored: true }));
    } catch (e) {
      toast(errorText(e), "error");
    } finally {
      setBusy(null);
    }
  };

  const restoreSelected = async () => {
    const list = picked();
    if (!list.length) return;
    setBusy("restore");
    try {
      await api.unignoreCandidates(list.map((p) => p.key));
      toast(`Restored ${plural(list.length)}. They're back on the New tab.`, "success");
      update(new Set(list.map((p) => p.key)), (c) => ({ ...c, ignored: false }));
    } catch (e) {
      toast(errorText(e), "error");
    } finally {
      setBusy(null);
    }
  };

  const subtitle =
    tab === "new"
      ? `${plural(newCount)} found · ${verifiedCount} verified store install${verifiedCount === 1 ? "" : "s"}`
      : "Things you chose to skip. Restore one to see it in scans again, or add it straight to your library.";

  return (
    <Modal
      open={open}
      onClose={close}
      width="max-w-4xl"
      title={source === "folder" ? "Folder scan results" : "Discovered on this PC"}
      subtitle={subtitle}
      footer={
        <>
          <button className="btn" onClick={() => setChecked(allChecked ? new Set() : new Set(visible.map((r) => r.key)))} disabled={!visible.length}>
            {allChecked ? "Deselect All" : "Select All"}
          </button>
          <span className="ml-2 text-[12px] tabular-nums text-zinc-500">{checked.size} selected</span>
          <span className="flex-1" />
          {tab === "new" ? (
            <button className="btn" onClick={ignoreSelected} disabled={!checked.size || !!busy}>
              {busy === "ignore" ? <Loader2 size={15} className="animate-spin" /> : <EyeOff size={15} />} Ignore Selected
            </button>
          ) : (
            <button className="btn" onClick={restoreSelected} disabled={!checked.size || !!busy}>
              {busy === "restore" ? <Loader2 size={15} className="animate-spin" /> : <Undo2 size={15} />} Restore Selected
            </button>
          )}
          <button className="btn btn-primary" onClick={addSelected} disabled={!checked.size || !!busy}>
            {busy === "add" ? <Loader2 size={15} className="animate-spin" /> : <Plus size={15} />} Add Selected
          </button>
        </>
      }
    >
      <div className="flex gap-1 px-6 pt-3" role="tablist">
        {(
          [
            ["new", `New (${newCount})`],
            ["ignored", `Ignored (${ignoredCount})`],
          ] as const
        ).map(([t, label]) => (
          <button
            key={t}
            role="tab"
            aria-selected={tab === t}
            onClick={() => switchTab(t)}
            className={`rounded-md px-3 py-1.5 text-[12.5px] font-medium transition-colors ${
              tab === t ? "bg-white/[0.08] text-zinc-100" : "text-zinc-500 hover:bg-white/[0.04] hover:text-zinc-300"
            }`}
          >
            {label}
          </button>
        ))}
      </div>
      {visible.length === 0 ? (
        <p className="px-6 py-10 text-center text-[13px] text-zinc-500">
          {tab === "new" ? "Nothing new here." : "Nothing ignored. Items you ignore show up here so you can undo it."}
        </p>
      ) : (
        <ul className="divide-y divide-white/[0.04] px-3 py-2">
          {visible.slice(0, limit).map((c, i) => (
            <Row key={c.key} c={c} index={i} checked={checked.has(c.key)} onToggle={toggle} onKind={setKind} />
          ))}
        </ul>
      )}
      {visible.length > limit && (
        <div className="flex justify-center pb-5">
          <button className="btn" onClick={() => setLimit((l) => l + PAGE)}>
            Show {Math.min(PAGE, visible.length - limit)} more
          </button>
        </div>
      )}
    </Modal>
  );
}

const Row = memo(function Row({
  c,
  index,
  checked,
  onToggle,
  onKind,
}: {
  c: Candidate;
  index: number;
  checked: boolean;
  onToggle: (key: string) => void;
  onKind: (key: string, kind: Kind) => void;
}) {
  return (
    <motion.li
      initial={{ opacity: 0, y: 6 }}
      animate={{ opacity: 1, y: 0, transition: { delay: Math.min(index * 0.015, 0.25) } }}
      className={`flex items-center gap-4 rounded-lg px-3 py-2.5 transition-colors ${checked ? "bg-accent-400/[0.06]" : "hover:bg-white/[0.03]"}`}
    >
      <input
        type="checkbox"
        checked={checked}
        onChange={() => onToggle(c.key)}
        className="size-4 shrink-0 cursor-pointer accent-accent-400"
        aria-label={`Select ${c.name}`}
      />
      <Preview c={c} />
      <button className="min-w-0 flex-1 text-left" onClick={() => onToggle(c.key)}>
        <div className="flex items-center gap-2">
          <span className="truncate text-[13.5px] font-medium text-zinc-100">{c.name}</span>
          {c.verified && <BadgeCheck size={14} className="shrink-0 text-emerald-400" aria-label="Verified store install" />}
        </div>
        <p className="truncate font-mono text-[11px] text-zinc-500" title={c.path ?? c.launchUri ?? ""}>
          {c.installDir ?? c.path ?? c.launchUri}
        </p>
      </button>
      <span className="shrink-0 rounded-md bg-white/[0.06] px-2 py-0.5 text-[11px] font-medium text-zinc-300">{SOURCE_LABELS[c.source] ?? c.source}</span>
      <select
        value={c.kind}
        onChange={(e) => onKind(c.key, e.target.value as Kind)}
        className="shrink-0 rounded-md bg-black/40 px-2 py-1 text-[12px] text-zinc-300 outline-none inner-line"
      >
        <option value="game">Game</option>
        <option value="app">App</option>
      </select>
    </motion.li>
  );
});

/** Steam capsule for Steam titles; otherwise the exe icon, loaded once the row scrolls into view. */
function Preview({ c }: { c: Candidate }) {
  const ref = useRef<HTMLDivElement>(null);
  const [icon, setIcon] = useState<string | null>(null);
  const [failed, setFailed] = useState(false);
  const steam = c.steamAppid ? steamCapsule(c.steamAppid) : null;

  useEffect(() => {
    if (steam || !c.path || !ref.current) return;
    let cancelled = false;
    const obs = new IntersectionObserver(
      (entries) => {
        if (!entries.some((e) => e.isIntersecting)) return;
        obs.disconnect();
        api
          .candidateIcon(c.path!)
          .then((p) => !cancelled && setIcon(fileUrl(p)))
          .catch(() => {});
      },
      { rootMargin: "200px" },
    );
    obs.observe(ref.current);
    return () => {
      cancelled = true;
      obs.disconnect();
    };
  }, [c.path, steam]);

  const hue = hueFor(c.name);
  return (
    <div
      ref={ref}
      className="grid h-10 w-[86px] shrink-0 place-items-center overflow-hidden rounded-md inner-line"
      style={{ background: `linear-gradient(135deg, hsl(${hue} 55% 24%), hsl(${(hue + 40) % 360} 50% 12%))` }}
    >
      {steam && !failed ? (
        <img src={steam} alt="" loading="lazy" referrerPolicy="no-referrer" onError={() => setFailed(true)} className="size-full object-cover" />
      ) : icon ? (
        <img src={icon} alt="" className="size-7 object-contain" />
      ) : (
        <span className="text-[13px] font-bold text-white/75">{monogram(c.name)}</span>
      )}
    </div>
  );
}
