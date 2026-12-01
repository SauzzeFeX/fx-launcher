import { useEffect, useMemo, useRef, useState } from "react";
import { AnimatePresence, motion } from "motion/react";
import {
  Activity,
  Clock,
  FileText,
  FolderSearch,
  Gamepad2,
  History,
  LayoutGrid,
  Plus,
  Radar,
  RotateCcw,
  Search,
  Settings,
  Star,
  Stethoscope,
  Wifi,
  Zap,
  type LucideIcon,
} from "lucide-react";
import Cover from "./Cover";
import { useStore, type PcTab, type View } from "../lib/store";
import { fuzzyFilter } from "../lib/fuzzy";
import { launch, pickAndAddApp, scanCustomFolder } from "../lib/actions";
import { MODULES } from "../modules";
import { api, errorText, type Item, type ProofResult } from "../lib/api";
import { formatPlaytime } from "../lib/format";
import { snap, glide, fast } from "../lib/motion";
import { trapTab, useFocusReturn } from "../lib/focus";

type Entry =
  | { type: "item"; id: string; label: string; item: Item }
  | { type: "action"; id: string; label: string; icon: LucideIcon; run: () => void };

/** Changes the palette knows how to undo: Windows fixes, per-game boost and fullscreen optimizations.
 *  Any other kind hides the entry rather than claiming an undo it can't do. */
const canUndoHere = (p: ProofResult) => p.experiment.itemId == null || p.experiment.fix === "boost" || p.experiment.fix === "fso";

export default function CommandPalette() {
  const open = useStore((s) => s.paletteOpen);
  const items = useStore((s) => s.items);
  const set = useStore((s) => s.set);
  const runScan = useStore((s) => s.runScan);
  const toast = useStore((s) => s.toast);
  const updateItem = useStore((s) => s.updateItem);
  // The newest change FX made that's still in effect, for "Undo last change".
  const [lastChange, setLastChange] = useState<ProofResult | null>(null);
  const [q, setQ] = useState("");
  const [sel, setSel] = useState(0);
  const inputRef = useRef<HTMLInputElement>(null);
  const listRef = useRef<HTMLDivElement>(null);
  const box = useRef<HTMLDivElement>(null);
  // Focus starts in the search box (the first control) and returns on close.
  useFocusReturn(open, box);

  useEffect(() => {
    if (!open) return;
    setQ("");
    setSel(0);
    setLastChange(null);
    let live = true;
    api
      .proofResults()
      .then((r) => {
        const last = r.find((p) => p.canUndo);
        if (live) setLastChange(last && canUndoHere(last) ? last : null);
      })
      .catch(() => {});
    return () => {
      live = false;
    };
  }, [open]);

  const close = () => set({ paletteOpen: false });
  const go = (view: View) => () => set({ view, query: "" });
  const pc = (pcTab: PcTab) => () => set({ view: "module:optimizer", pcTab, query: "" });

  const openLastSession = async () => {
    try {
      const reports = await api.perfReports();
      if (reports.length === 0) return toast("No measured sessions yet. Measure a game on the Game sessions tab.", "info");
      const last = reports.reduce((a, b) => (b.createdAt > a.createdAt ? b : a));
      set({ view: "module:optimizer", pcTab: "sessions", perfOpen: last.id, query: "" });
    } catch (e) {
      toast(`Couldn't load your measured sessions: ${errorText(e)}`, "error");
    }
  };

  const undoLastChange = async (p: ProofResult) => {
    const { fix, itemId } = p.experiment;
    try {
      if (itemId == null) {
        await api.healthUndoFix(fix);
        // The last check may still show it as fixed.
        set({ healthReport: null });
      } else if (fix === "boost") await updateItem(itemId, { optimizeOnLaunch: false });
      else await api.gameFsoSet(itemId, false);
      toast(`Undone: ${p.experiment.label}`, "success", { label: "See in Changes", run: pc("changes") });
    } catch (e) {
      toast(`Couldn't undo: ${errorText(e)}`, "error");
    }
  };

  const entries = useMemo<Entry[]>(() => {
    const actions: Entry[] = [
      { type: "action", id: "a:scan", label: "Scan PC for games & apps", icon: Radar, run: () => runScan() },
      { type: "action", id: "a:folder", label: "Scan custom folder…", icon: FolderSearch, run: () => scanCustomFolder() },
      { type: "action", id: "a:add", label: "Add single app…", icon: Plus, run: () => pickAndAddApp() },
      { type: "action", id: "v:all", label: "Go to All Items", icon: LayoutGrid, run: go("all") },
      { type: "action", id: "v:games", label: "Go to Games", icon: Gamepad2, run: go("games") },
      { type: "action", id: "v:fav", label: "Go to Favorites", icon: Star, run: go("favorites") },
      { type: "action", id: "v:recent", label: "Go to Recently Played", icon: Clock, run: go("recent") },
      ...MODULES.map<Entry>((m) => ({ type: "action", id: "m:" + m.id, label: `Open ${m.name}`, icon: m.icon, run: go(m.route as View) })),
      { type: "action", id: "pc:check", label: "Check my PC", icon: Stethoscope, run: () => set({ view: "module:optimizer", pcTab: "health", pcCheckNow: true, query: "" }) },
      { type: "action", id: "pc:last", label: "Open last measured session", icon: FileText, run: () => void openLastSession() },
      { type: "action", id: "pc:sessions", label: "Go to Game sessions", icon: Activity, run: pc("sessions") },
      { type: "action", id: "pc:changes", label: "Go to Changes", icon: History, run: pc("changes") },
      { type: "action", id: "pc:network", label: "Go to Network", icon: Wifi, run: pc("network") },
      { type: "action", id: "pc:boost", label: "Go to Game boost", icon: Zap, run: pc("boost") },
      ...(lastChange
        ? [{ type: "action", id: "pc:undo", label: `Undo last change: ${lastChange.experiment.label}`, icon: RotateCcw, run: () => void undoLastChange(lastChange) } as Entry]
        : []),
      { type: "action", id: "v:settings", label: "Open Settings", icon: Settings, run: go("settings") },
    ];
    const library: Entry[] = items
      .filter((i) => !i.hidden)
      .map((i) => ({ type: "item", id: "i:" + i.id, label: i.name, item: i }));

    if (!q.trim()) {
      const recent = library
        .filter((e) => e.type === "item" && e.item.lastPlayed)
        .sort((a, b) => ((b as { item: Item }).item.lastPlayed ?? 0) - ((a as { item: Item }).item.lastPlayed ?? 0))
        .slice(0, 6);
      return [...recent, ...actions];
    }
    return fuzzyFilter([...library, ...actions], q, (e) => e.label).slice(0, 40);
  }, [items, q, runScan, lastChange]);

  useEffect(() => setSel(0), [q]);
  useEffect(() => {
    listRef.current?.querySelector<HTMLElement>(`[data-idx="${sel}"]`)?.scrollIntoView({ block: "nearest" });
  }, [sel]);

  const activate = (e: Entry | undefined) => {
    if (!e) return;
    close();
    if (e.type === "item") launch(e.item);
    else e.run();
  };

  const onKey = (e: React.KeyboardEvent) => {
    if (e.key === "ArrowDown") {
      e.preventDefault();
      setSel((s) => Math.min(s + 1, entries.length - 1));
    } else if (e.key === "ArrowUp") {
      e.preventDefault();
      setSel((s) => Math.max(s - 1, 0));
    } else if (e.key === "Enter") {
      e.preventDefault();
      activate(entries[sel]);
    } else if (e.key === "Escape") {
      // Closes only the palette, not a dialog open behind it.
      e.stopPropagation();
      close();
    }
  };

  return (
    <AnimatePresence>
      {open && (
        <motion.div className="fixed inset-0 z-[55] flex justify-center pt-[12vh]" initial={{ opacity: 0 }} animate={{ opacity: 1 }} exit={{ opacity: 0 }} transition={{ duration: fast }}>
          <div className="absolute inset-0 bg-black/50" onClick={close} />
          <motion.div
            initial={{ opacity: 0, scale: 0.95, y: -10 }}
            animate={{ opacity: 1, scale: 1, y: 0 }}
            exit={{ opacity: 0, scale: 0.97, y: -6 }}
            transition={glide}
            ref={box}
            role="dialog"
            aria-modal="true"
            aria-label="Command palette"
            onKeyDown={(e) => trapTab(e, box.current)}
            className="glass relative flex h-fit max-h-[60vh] w-full max-w-xl flex-col overflow-hidden rounded-2xl shadow-2xl shadow-black/60"
          >
            <div className="flex items-center gap-3 border-b border-white/[0.06] px-4">
              <Search size={17} className="text-zinc-500" />
              <input
                ref={inputRef}
                value={q}
                onChange={(e) => setQ(e.target.value)}
                onKeyDown={onKey}
                placeholder="Launch a game or run a command…"
                className="h-13 flex-1 bg-transparent text-[15px] text-zinc-100 outline-none placeholder:text-zinc-500"
              />
              <span className="kbd">Esc</span>
            </div>
            <div ref={listRef} className="overflow-y-auto p-1.5">
              {entries.length === 0 && <p className="px-3 py-6 text-center text-sm text-zinc-500">No matches</p>}
              {entries.map((e, idx) => (
                <button
                  key={e.id}
                  data-idx={idx}
                  onMouseMove={() => setSel(idx)}
                  onClick={() => activate(e)}
                  className={`relative flex w-full items-center gap-3 rounded-lg px-3 py-2 text-left ${sel === idx ? "text-zinc-50" : "text-zinc-300"}`}
                >
                  {sel === idx && <motion.span layoutId="palette-sel" transition={snap} className="absolute inset-0 rounded-lg bg-white/[0.08]" />}
                  {e.type === "item" ? (
                    <span className="relative h-9 w-6 shrink-0 overflow-hidden rounded-[4px]">
                      <Cover item={e.item} />
                    </span>
                  ) : (
                    <span className="relative grid size-6 shrink-0 place-items-center text-zinc-400">
                      <e.icon size={16} />
                    </span>
                  )}
                  <span className="relative flex-1 truncate text-lead">{e.label}</span>
                  {e.type === "item" && (
                    <span className="relative text-cap text-zinc-500">
                      {e.item.totalPlaytimeSeconds > 0 ? formatPlaytime(e.item.totalPlaytimeSeconds) : "Launch"}
                    </span>
                  )}
                </button>
              ))}
            </div>
          </motion.div>
        </motion.div>
      )}
    </AnimatePresence>
  );
}
