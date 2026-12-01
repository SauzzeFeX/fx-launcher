import { useEffect, useMemo, useRef, useState } from "react";
import { AnimatePresence, motion } from "motion/react";
import {
  Activity,
  Clock,
  FileText,
  FolderSearch,
  Gamepad2,
  AppWindow,
  History,
  LayoutGrid,
  Plus,
  Radar,
  RotateCcw,
  Search as SearchIcon,
  Settings,
  SlidersHorizontal,
  Palette,
  Star,
  Stethoscope,
  Wifi,
  Wrench,
  Zap,
  type LucideIcon,
} from "lucide-react";
import Cover from "./Cover";
import { itemsForView } from "./Library";
import { useStore, type PcTab, type View } from "../lib/store";
import { fuzzyFilter } from "../lib/fuzzy";
import { pickAndAddApp, scanCustomFolder } from "../lib/actions";
import { MODULES } from "../modules";
import { api, errorText, fileUrl, type Item, type ProofResult } from "../lib/api";
import { SOURCE_LABELS } from "../lib/format";
import { glide } from "../lib/motion";
import { matchFeatures, type Feature } from "../lib/features";
import { openFeature } from "../lib/jump";

type Entry =
  | { type: "item"; id: string; label: string; item: Item }
  | { type: "feature"; id: string; label: string; feature: Feature }
  | { type: "action"; id: string; label: string; icon: LucideIcon; run: () => void };

/** Changes search knows how to undo: Windows fixes, per-game boost and fullscreen optimizations.
 *  Any other kind hides the entry rather than claiming an undo it can't do. */
const canUndoHere = (p: ProofResult) => p.experiment.itemId == null || p.experiment.fix === "boost" || p.experiment.fix === "fso";
/** Commands shown before anything is typed; the rest appear as you type. */
const STARTERS = new Set(["a:scan", "pc:check", "pc:last", "pc:undo", "v:settings"]);
const LIBRARY_VIEWS: View[] = ["all", "games", "apps", "favorites", "recent"];

/**
 * One search for the whole app: the toolbar button and Ctrl+K open a dropdown
 * anchored under it. Games and apps come first, then settings and tools
 * (src/lib/features.ts), then commands. Choosing an item shows it in the
 * library (its card in the Index, the reel's hero otherwise) with focus on it,
 * so a second Enter plays it. Choosing a setting or tool opens its page and
 * tab and shows it (src/lib/jump.ts).
 */
export default function Search() {
  const open = useStore((s) => s.paletteOpen);
  const set = useStore((s) => s.set);
  const [q, setQ] = useState("");
  const [sel, setSel] = useState(0);
  // The newest change FX made that's still in effect, for "Undo last change".
  const [lastChange, setLastChange] = useState<ProofResult | null>(null);
  const wrap = useRef<HTMLDivElement>(null);
  const trigger = useRef<HTMLButtonElement>(null);
  const input = useRef<HTMLInputElement>(null);
  const list = useRef<HTMLDivElement>(null);

  const close = (restore: boolean) => {
    set({ paletteOpen: false });
    if (restore) trigger.current?.focus();
  };

  // Ctrl+K opens and closes it in place; not over a dialog, whose focus it would steal.
  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      if (!(e.ctrlKey || e.metaKey) || e.key.toLowerCase() !== "k") return;
      e.preventDefault();
      if (document.querySelector('[aria-modal="true"]')) return;
      const st = useStore.getState();
      if (st.paletteOpen) close(true);
      else st.set({ paletteOpen: true, menu: null });
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, []);

  useEffect(() => {
    if (!open) return;
    setQ("");
    setSel(0);
    setLastChange(null);
    input.current?.focus();
    let live = true;
    api
      .proofResults()
      .then((r) => {
        const last = r.find((p) => p.canUndo);
        if (live) setLastChange(last && canUndoHere(last) ? last : null);
      })
      .catch(() => {});
    const outside = (e: MouseEvent) => !wrap.current?.contains(e.target as Node) && set({ paletteOpen: false });
    window.addEventListener("mousedown", outside);
    return () => {
      live = false;
      window.removeEventListener("mousedown", outside);
    };
  }, [open, set]);

  const entries = useEntries(q, lastChange);
  useEffect(() => setSel(0), [q]);
  useEffect(() => {
    list.current?.querySelector<HTMLElement>(`[data-idx="${sel}"]`)?.scrollIntoView({ block: "nearest" });
  }, [sel]);

  const choose = (e: Entry | undefined) => {
    if (!e) return;
    close(false);
    if (e.type === "item") reveal(e.item);
    else if (e.type === "feature") openFeature(e.feature.id);
    else e.run();
  };

  const onKey = (e: React.KeyboardEvent) => {
    const n = entries.length;
    if (e.key === "ArrowDown" || e.key === "ArrowUp") {
      e.preventDefault();
      if (n) setSel((s) => (s + (e.key === "ArrowDown" ? 1 : -1) + n) % n);
    } else if (e.key === "Enter") {
      e.preventDefault();
      choose(entries[sel]);
    } else if (e.key === "Escape") {
      // Closes only the search, not a dialog behind it.
      e.stopPropagation();
      close(true);
    }
  };

  return (
    <div
      ref={wrap}
      className="relative max-w-xl flex-1"
      onBlur={(e) => open && !wrap.current?.contains(e.relatedTarget as Node) && set({ paletteOpen: false })}
    >
      <button
        ref={trigger}
        aria-expanded={open}
        aria-controls="search-panel"
        onClick={() => (open ? close(false) : set({ paletteOpen: true, menu: null }))}
        className="glass flex h-10 w-full items-center gap-2 rounded-xl px-3 text-left text-sm text-zinc-500 hover:text-zinc-400"
      >
        <SearchIcon size={16} />
        <span className="flex-1 truncate">Find a game, app, setting or tool</span>
        <span className="kbd">Ctrl</span>
        <span className="kbd">K</span>
      </button>

      <AnimatePresence>
        {open && (
          <motion.div
            id="search-panel"
            initial={{ opacity: 0, y: -4 }}
            animate={{ opacity: 1, y: 0 }}
            exit={{ opacity: 0, y: -4 }}
            transition={glide}
            className="glass absolute top-0 right-0 z-40 w-[max(100%,28rem)] flex max-h-[min(480px,72vh)] flex-col overflow-hidden rounded-xl shadow-2xl shadow-black/60"
          >
            <div className="flex h-10 shrink-0 items-center gap-2 border-b border-white/[0.06] px-3">
              <SearchIcon size={16} className="text-zinc-500" />
              <input
              ref={input}
              type="search"
              role="combobox"
              aria-label="Find a game, app, setting or tool"
              aria-expanded
              aria-controls="search-results"
              aria-activedescendant={entries[sel] ? `search-opt-${sel}` : undefined}
              autoComplete="off"
              spellCheck={false}
              value={q}
              onChange={(e) => setQ(e.target.value)}
              onKeyDown={onKey}
              placeholder="Find a game, app, setting or tool"
              className="h-full min-w-0 flex-1 bg-transparent text-sm text-zinc-100 outline-none placeholder:text-zinc-500 [&::-webkit-search-cancel-button]:hidden"
            />
              <span className="kbd">Esc</span>
            </div>
            <div ref={list} id="search-results" role="listbox" aria-label="Results" className="grid grid-cols-[minmax(0,1fr)] gap-0.5 overflow-y-auto p-1.5">
              {entries.length === 0 && <p className="px-3 py-5 text-center text-sm text-zinc-500">No matches.</p>}
              {entries.map((e, idx) => (
                <Row key={e.id} entry={e} idx={idx} active={sel === idx} onHover={() => setSel(idx)} onChoose={() => choose(e)} />
              ))}
            </div>
          </motion.div>
        )}
      </AnimatePresence>
    </div>
  );
}

function Row({ entry: e, idx, active, onHover, onChoose }: { entry: Entry; idx: number; active: boolean; onHover: () => void; onChoose: () => void }) {
  const running = useStore((s) => e.type === "item" && s.launch[e.item.id] === "running");
  const tag =
    e.type === "action" ? "Command" : e.type === "feature" ? (e.feature.kind === "setting" ? "Setting" : "Tool") : running ? "Running" : e.item.kind === "app" ? "App" : "Game";
  const Icon = e.type === "action" ? e.icon : e.type === "feature" ? (e.feature.kind === "setting" ? SlidersHorizontal : Wrench) : null;
  const wide = e.type === "item" ? fileUrl(e.item.heroPath) : null;
  return (
    <div
      id={`search-opt-${idx}`}
      data-idx={idx}
      role="option"
      aria-selected={active}
      // Focus stays in the field; the row only takes the click.
      onMouseDown={(ev) => ev.preventDefault()}
      onMouseMove={onHover}
      onClick={onChoose}
      className={`flex min-h-10 cursor-pointer items-center gap-3 rounded-lg px-2 py-1.5 ${active ? "bg-accent-500/20 text-zinc-50" : "text-zinc-300"}`}
    >
      {e.type === "item" ? (
        <span className="h-8 w-12 shrink-0 overflow-hidden rounded-[4px] bg-zinc-900">
          {wide ? <img src={wide} alt="" draggable={false} className="size-full object-cover object-[66%_center]" /> : <Cover item={e.item} label={false} tiny className="object-[center_30%]" />}
        </span>
      ) : (
        <span className="grid h-8 w-12 shrink-0 place-items-center text-zinc-400">
          {Icon && <Icon size={16} />}
        </span>
      )}
      <span className="min-w-0 flex-1 truncate text-body">
        {e.label}
        {e.type === "feature" && (
          <span className="ml-2 text-small text-zinc-500">
            <span className="sr-only">, in </span>
            {e.feature.where}
          </span>
        )}
      </span>
      <span className={`shrink-0 font-mono text-cap tracking-wide ${running ? "text-emerald-300" : active ? "text-accent-100" : "text-zinc-500"}`}>{tag}</span>
    </div>
  );
}

/** Shows an item in the library and puts focus on it (see Library's reveal effect). */
function reveal(item: Item) {
  const st = useStore.getState();
  let view: View = item.kind === "app" ? "apps" : "all";
  // Stay on the current library list when the item is in it.
  if (LIBRARY_VIEWS.includes(st.view) && itemsForView(st.items, st.view).some((i) => i.id === item.id)) view = st.view;
  st.set({ view, selected: item.id, reveal: item.id });
}

function useEntries(q: string, lastChange: ProofResult | null): Entry[] {
  const items = useStore((s) => s.items);
  const set = useStore((s) => s.set);
  const runScan = useStore((s) => s.runScan);
  const toast = useStore((s) => s.toast);
  const updateItem = useStore((s) => s.updateItem);

  return useMemo<Entry[]>(() => {
    const go = (view: View) => () => set({ view });
    const pc = (pcTab: PcTab) => () => set({ view: "module:optimizer", pcTab });

    const openLastSession = async () => {
      try {
        const reports = await api.perfReports();
        if (reports.length === 0) return toast("No measured sessions yet. Measure a game on the Game sessions tab.", "info");
        const last = reports.reduce((a, b) => (b.createdAt > a.createdAt ? b : a));
        set({ view: "module:optimizer", pcTab: "sessions", perfOpen: last.id });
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

    const actions: Entry[] = [
      { type: "action", id: "a:scan", label: "Scan PC for games & apps", icon: Radar, run: () => runScan() },
      { type: "action", id: "a:folder", label: "Scan custom folder…", icon: FolderSearch, run: () => scanCustomFolder() },
      { type: "action", id: "a:add", label: "Add single app…", icon: Plus, run: () => pickAndAddApp() },
      { type: "action", id: "v:all", label: "Go to All Items", icon: LayoutGrid, run: go("all") },
      { type: "action", id: "v:games", label: "Go to Games", icon: Gamepad2, run: go("games") },
      { type: "action", id: "v:apps", label: "Go to Apps", icon: AppWindow, run: go("apps") },
      { type: "action", id: "v:fav", label: "Go to Favorites", icon: Star, run: go("favorites") },
      { type: "action", id: "v:recent", label: "Go to Recently Played", icon: Clock, run: go("recent") },
      ...MODULES.map<Entry>((m) => ({ type: "action", id: "m:" + m.id, label: `Open ${m.name}`, icon: m.icon, run: go(m.route as View) })),
      { type: "action", id: "pc:check", label: "Check my PC", icon: Stethoscope, run: () => set({ view: "module:optimizer", pcTab: "health", pcCheckNow: true }) },
      { type: "action", id: "pc:last", label: "Open last measured session", icon: FileText, run: () => void openLastSession() },
      { type: "action", id: "pc:sessions", label: "Go to Game sessions", icon: Activity, run: pc("sessions") },
      { type: "action", id: "pc:changes", label: "Go to Changes", icon: History, run: pc("changes") },
      { type: "action", id: "pc:network", label: "Go to Network", icon: Wifi, run: pc("network") },
      { type: "action", id: "pc:boost", label: "Go to Game boost", icon: Zap, run: pc("boost") },
      ...(lastChange
        ? [{ type: "action", id: "pc:undo", label: `Undo last change: ${lastChange.experiment.label}`, icon: RotateCcw, run: () => void undoLastChange(lastChange) } as Entry]
        : []),
      { type: "action", id: "v:settings", label: "Open Settings", icon: Settings, run: go("settings") },
      { type: "action", id: "v:appearance", label: "Open Appearance (theme, colors)", icon: Palette, run: go("appearance") },
    ];
    const library = items.filter((i) => !i.hidden).map<Entry>((i) => ({ type: "item", id: "i:" + i.id, label: i.name, item: i }));

    if (!q.trim()) {
      const recent = library
        .filter((e) => e.type === "item" && e.item.lastPlayed)
        .sort((a, b) => ((b as { item: Item }).item.lastPlayed ?? 0) - ((a as { item: Item }).item.lastPlayed ?? 0))
        .slice(0, 3);
      return [...recent, ...actions.filter((a) => STARTERS.has(a.id))];
    }
    // Items match on name, then on store or kind typed as a word ("steam", "app").
    const word = q.trim().toLowerCase();
    const match = (list: Entry[]) => fuzzyFilter(list, q, (e) => e.label).filter((e) => word.length >= 3 || e.label.toLowerCase().includes(word));
    const byName = match(library);
    const byGroup = library.filter(
      (e) => e.type === "item" && !byName.includes(e) && `${SOURCE_LABELS[e.item.source] ?? e.item.source} ${e.item.kind} ${e.item.category ?? ""}`.toLowerCase().includes(word),
    );
    // Settings and tools match whole words or word starts only (see matchFeatures).
    const features = matchFeatures(q, 5).map<Entry>((f) => ({ type: "feature", id: "f:" + f.id, label: f.label, feature: f }));
    return [...[...byName, ...byGroup].slice(0, 6), ...features, ...match(actions)];
  }, [items, q, lastChange, set, runScan, toast, updateItem]);
}
