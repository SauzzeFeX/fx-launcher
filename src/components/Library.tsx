import { useEffect, useMemo, useState } from "react";
import { AnimatePresence, motion } from "motion/react";
import { Clock, FolderSearch, GalleryHorizontal, LayoutGrid, Plus, Radar, Star } from "lucide-react";
import GameCard from "./GameCard";
import Reel from "./Reel";
import RunningBar from "./RunningBar";
import LibraryTools from "./LibraryTools";
import { useStore, type View } from "../lib/store";
import { pickAndAddApp, scanCustomFolder } from "../lib/actions";
import { api, type Item, type WarmHint } from "../lib/api";
import { appCategories } from "../lib/categories";

// The Library tab's filters; Apps is its own tab.
const FILTERS: [View, string][] = [
  ["all", "All Items"],
  ["games", "Games"],
  ["favorites", "Favorites"],
  ["recent", "Recently Played"],
];

type Layout = "reel" | "index";
const LAYOUT_KEY = "fx-library-layout";

function savedLayout(): Layout {
  try {
    return localStorage.getItem(LAYOUT_KEY) === "index" ? "index" : "reel";
  } catch {
    return "reel";
  }
}

export function itemsForView(items: Item[], view: View): Item[] {
  const visible = items.filter((i) => !i.hidden);
  switch (view) {
    case "games":
      return visible.filter((i) => i.kind === "game");
    case "apps":
      return visible.filter((i) => i.kind === "app");
    case "favorites":
      return visible.filter((i) => i.favorite);
    case "recent":
      return visible.filter((i) => i.lastPlayed).sort((a, b) => (b.lastPlayed ?? 0) - (a.lastPlayed ?? 0));
    default:
      return visible;
  }
}

export default function Library() {
  const items = useStore((s) => s.items);
  const view = useStore((s) => s.view);
  const reveal = useStore((s) => s.reveal);
  const set = useStore((s) => s.set);
  const runScan = useStore((s) => s.runScan);
  const scanning = useStore((s) => s.scanning);
  const perfVersion = useStore((s) => s.perfVersion);
  const [warm, setWarm] = useState<Map<number, WarmHint["why"]>>(new Map());
  const [layout, setLayout] = useState<Layout>(savedLayout);
  // The Apps page's category chip: null = all, "" = apps with none.
  const [picked, setPicked] = useState<string | null>(null);
  // Apps have no wide art to browse, so they stay in the Index (with category chips).
  const reel = layout === "reel" && view !== "apps";
  const pickLayout = (l: Layout) => {
    setLayout(l);
    try {
      localStorage.setItem(LAYOUT_KEY, l);
    } catch {
      /* a convenience only */
    }
  };

  // Read after the library shows and after each measured session, never on
  // the launch path. A quiet hint: if it can't be read, nothing is shown.
  useEffect(() => {
    let live = true;
    api.perfWarmUp().then(
      (hs) => live && setWarm(new Map(hs.map((h) => [h.itemId, h.why]))),
      () => {},
    );
    return () => {
      live = false;
    };
  }, [perfVersion]);

  const categories = useMemo(() => (view === "apps" ? appCategories(items) : []), [items, view]);
  const appCount = view === "apps" ? itemsForView(items, "apps").length : 0;
  const uncategorised = appCount - categories.reduce((n, [, c]) => n + c, 0);
  // A chip whose last app moved away falls back to all, and the pick is
  // dropped so the chip coming back later doesn't re-filter. Other pages keep
  // the pick for when you return to Apps.
  const cat = picked !== null && (picked === "" ? uncategorised > 0 : categories.some(([c]) => c === picked)) ? picked : null;
  useEffect(() => {
    if (view === "apps" && picked !== null && cat === null) setPicked(null);
  }, [view, picked, cat]);

  const shown = useMemo(() => {
    let base = itemsForView(items, view);
    if (view === "apps" && cat !== null) base = base.filter((i) => (i.category ?? "") === cat);
    if (view === "recent") return base;
    return base.slice().sort((a, b) => Number(b.favorite) - Number(a.favorite) || a.name.localeCompare(b.name));
  }, [items, view, cat]);

  // Search chose an item: focus its Play button in the reel, or its card in
  // the Index, so Enter plays it. Waits a frame for the page to be on screen.
  useEffect(() => {
    if (reveal == null) return;
    const f = requestAnimationFrame(() => {
      const el = document.querySelector<HTMLElement>(reel ? "[data-hero-play]:not(:disabled)" : `[data-item-id="${reveal}"]`);
      el?.scrollIntoView({ block: "nearest" });
      el?.focus({ preventScroll: true });
      set({ reveal: null });
    });
    return () => cancelAnimationFrame(f);
  }, [reveal, reel, set]);

  return (
    <div className="flex min-h-0 flex-1 flex-col">
      <div className="flex flex-wrap items-center gap-x-3 gap-y-2 px-8 pt-1 pb-4 [@media(max-height:680px)]:pb-2">
        <h1 className="font-display text-2xl font-semibold tracking-tight text-zinc-50">{view === "apps" ? "Apps" : "Library"}</h1>
        <span className="text-sm tabular-nums text-zinc-500">{shown.length}</span>
        <span className="flex-1" />
        {view !== "apps" && shown.length > 0 && (
          <div role="group" aria-label="Layout" className="flex rounded-lg bg-white/[0.04] p-0.5 inner-line">
            {(
              [
                ["reel", "Reel", GalleryHorizontal],
                ["index", "Index", LayoutGrid],
              ] as const
            ).map(([key, label, Icon]) => (
              <button
                key={key}
                aria-pressed={layout === key}
                onClick={() => pickLayout(key)}
                className={`flex items-center gap-1.5 rounded-md px-2.5 py-1 text-small font-medium transition-colors ${
                  layout === key ? "bg-white/10 text-zinc-50" : "text-zinc-400 hover:text-zinc-200"
                }`}
              >
                <Icon size={13} /> {label}
              </button>
            ))}
          </div>
        )}
        <LibraryTools />
      </div>

      {view !== "apps" && items.length > 0 && (
        <div role="group" aria-label="Show" className="flex flex-wrap items-center gap-1.5 px-8 pb-5 [@media(max-height:680px)]:pb-3">
          {FILTERS.map(([v, label]) => (
            <Chip key={v} on={view === v} onClick={() => set({ view: v })} label={label} count={v === "recent" ? undefined : itemsForView(items, v).length} />
          ))}
        </div>
      )}

      {appCount > 0 && (
        <div role="group" aria-label="Categories" className="flex flex-wrap items-center gap-1.5 px-8 pb-5">
          {categories.length === 0 ? (
            <p className="text-small text-zinc-500">Right-click an app to give it a category, such as Work or Media.</p>
          ) : (
            [
              [null, "All", appCount] as const,
              ...categories.map(([c, n]) => [c, c, n] as const),
              ...(uncategorised > 0 ? [["", "No category", uncategorised] as const] : []),
            ].map(([key, label, n]) => <Chip key={key ?? "\0all"} on={cat === key} onClick={() => setPicked(key)} label={label} count={n} />)
          )}
        </div>
      )}

      {shown.length === 0 ? (
        <EmptyState view={view} hasItems={items.length > 0} scanning={scanning} onScan={() => runScan()} />
      ) : reel ? (
        <div className="flex min-h-0 flex-1 flex-col px-8 pb-5 [container-type:inline-size] [@media(max-height:680px)]:pb-3">
          <Reel items={shown} warm={warm} />
        </div>
      ) : (
        <div className="min-h-0 flex-1 overflow-y-auto px-8 pb-10">
          {/* Cards leaving a filter are popped out of the layout while they fade;
              clipping them here keeps them from holding the scroll height, so the
              scrollbar updates in the same motion instead of afterwards. */}
          <motion.div layout className="grid grid-cols-[repeat(auto-fill,minmax(var(--card-min),1fr))] relative gap-x-5 gap-y-6 [overflow:clip] [overflow-clip-margin:28px]">
            <AnimatePresence mode="popLayout">
              {shown.map((item) => (
                <GameCard key={item.id} item={item} warm={warm.get(item.id)} />
              ))}
            </AnimatePresence>
          </motion.div>
        </div>
      )}
      <RunningBar items={items} shown={shown} />
    </div>
  );
}

function Chip({ on, onClick, label, count }: { on: boolean; onClick: () => void; label: string; count?: number }) {
  return (
    <button
      aria-pressed={on}
      onClick={onClick}
      className={`flex items-center gap-1.5 rounded-full px-3 py-1 text-small font-medium transition-colors ${
        on ? "bg-white/10 text-zinc-50 inner-line" : "text-zinc-400 hover:bg-white/[0.04] hover:text-zinc-200"
      }`}
    >
      {label}
      {count !== undefined && <span className="text-cap tabular-nums text-zinc-500">{count}</span>}
    </button>
  );
}

function EmptyState({ view, hasItems, scanning, onScan }: { view: View; hasItems: boolean; scanning: boolean; onScan: () => void }) {
  if (hasItems && (view === "favorites" || view === "recent")) {
    const fav = view === "favorites";
    return (
      <div className="flex items-start gap-3 px-8 text-sm text-zinc-400">
        {fav ? <Star size={16} className="mt-0.5 shrink-0 text-zinc-500" /> : <Clock size={16} className="mt-0.5 shrink-0 text-zinc-500" />}
        <p>
          {fav
            ? "No favorites yet. Point at a game in your library and click its star, or right-click it, to keep it here."
            : "Nothing played yet. Games you start from FX Launcher or the dock show up here, newest first."}
        </p>
      </div>
    );
  }
  if (hasItems) {
    return <p className="px-8 text-sm text-zinc-500">Nothing here yet.</p>;
  }
  return (
    <div className="grid flex-1 place-items-center pb-20">
      <div className="max-w-md text-center">
        <div className="mx-auto mb-5 grid size-16 place-items-center rounded-2xl bg-gradient-to-br from-accent-500/20 to-accent2-400/20 shadow-[inset_0_0_0_1px_rgba(255,255,255,0.08)]">
          <Radar className="text-accent-300" size={28} />
        </div>
        <h2 className="font-display text-xl font-semibold text-zinc-100">Your library is empty</h2>
        <p className="mt-2 text-sm text-zinc-400">
          Scan this PC for Steam, Epic, GOG, Battle.net, Riot, Ubisoft and EA games, or add programs yourself. You can also drop .exe files onto
          this window.
        </p>
        <div className="mt-6 flex justify-center gap-2">
          <button className="btn btn-primary" onClick={onScan} disabled={scanning}>
            <Radar size={15} /> {scanning ? "Scanning…" : "Scan PC"}
          </button>
          <button className="btn" onClick={() => scanCustomFolder()}>
            <FolderSearch size={15} /> Scan Folder
          </button>
          <button className="btn" onClick={() => pickAndAddApp()}>
            <Plus size={15} /> Add App
          </button>
        </div>
      </div>
    </div>
  );
}
