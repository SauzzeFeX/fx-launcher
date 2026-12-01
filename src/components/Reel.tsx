import { useDeferredValue, useEffect, useRef, useState } from "react";
import { motion } from "motion/react";
import { ChevronDown, ChevronLeft, ChevronRight, CircleArrowDown, Layers, Loader2, Play, Star, Zap } from "lucide-react";
import Cover from "./Cover";
import { fileUrl, type Item, type WarmHint } from "../lib/api";
import { formatPlaytime, formatRelative, SOURCE_LABELS } from "../lib/format";
import { useStore } from "../lib/store";
import { useMotionOn } from "../lib/motionOn";
import { launch, openStore, storeName, toggleFavorite } from "../lib/actions";
import { currentVariant, hasPicker, pendingUpdate } from "./GameVersions";
import StatusDot from "./StatusDot";

const FRAMES = 4;
const WARM: Record<WarmHint["why"], string> = {
  driver: "new driver",
  game: "game updated",
  driver_game: "driver and game updated",
};

/**
 * Marquee reel: the selected item fills a wide frame with one Play action;
 * a strip of four frames, arrows and a scrubber move through the list.
 * Selection lives in the store so search and the running bar can set it.
 */
export default function Reel({ items, warm }: { items: Item[]; warm: Map<number, WarmHint["why"]> }) {
  const selected = useStore((s) => s.selected);
  const set = useStore((s) => s.set);
  const found = items.findIndex((i) => i.id === selected);
  const idx = found === -1 ? 0 : found;
  const item = items[idx];
  const root = useRef<HTMLDivElement>(null);

  const pick = (i: number) => {
    const next = items[Math.max(0, Math.min(items.length - 1, i))];
    if (next) set({ selected: next.id });
  };

  // Arrows move the reel when focus is in it or nowhere in particular (after a
  // launch or a closed dialog), never while typing or inside a menu.
  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      if (e.defaultPrevented || e.altKey || e.ctrlKey || e.metaKey) return;
      const t = e.target as HTMLElement;
      if (t !== document.body && !root.current?.contains(t)) return;
      if (t instanceof HTMLInputElement || t instanceof HTMLTextAreaElement || t instanceof HTMLSelectElement || t.isContentEditable) return;
      const to = { ArrowLeft: idx - 1, ArrowRight: idx + 1, Home: 0, End: items.length - 1 }[e.key];
      if (to === undefined) return;
      e.preventDefault();
      const next = items[Math.max(0, Math.min(items.length - 1, to))];
      if (next) set({ selected: next.id });
    };
    document.addEventListener("keydown", onKey);
    return () => document.removeEventListener("keydown", onKey);
  }, [idx, items, set]);

  if (!item) return null;
  const start = Math.floor(idx / FRAMES) * FRAMES;
  const strip = items.slice(start, start + FRAMES);

  return (
    <div ref={root} className="flex min-h-0 flex-1 flex-col">
      <Hero item={item} warm={warm.get(item.id)} />

      <div className="grid shrink-0 grid-cols-[2.5rem_minmax(0,1fr)_2.5rem] items-center gap-2.5 pt-3">
        <button className="btn h-full justify-center !px-0" aria-label="Previous" disabled={idx === 0} onClick={() => pick(idx - 1)}>
          <ChevronLeft size={20} />
        </button>
        <div className="grid grid-cols-4 gap-2.5">
          {strip.map((it) => (
            <Frame key={it.id} item={it} active={it.id === item.id} onPick={() => set({ selected: it.id })} />
          ))}
        </div>
        <button className="btn h-full justify-center !px-0" aria-label="Next" disabled={idx === items.length - 1} onClick={() => pick(idx + 1)}>
          <ChevronRight size={20} />
        </button>
      </div>

      <div className="flex shrink-0 items-center gap-3 pt-2">
        <input
          type="range"
          className="scrub flex-1"
          min={0}
          max={Math.max(0, items.length - 1)}
          value={idx}
          disabled={items.length < 2}
          aria-label="Scrub through the library"
          aria-valuetext={item.name}
          style={{ "--progress": `${items.length > 1 ? (idx / (items.length - 1)) * 100 : 0}%` } as React.CSSProperties}
          onChange={(e) => pick(Number(e.target.value))}
        />
        <output className="min-w-16 text-right font-mono text-small tabular-nums text-zinc-400">
          {String(idx + 1).padStart(2, "0")} / {String(items.length).padStart(2, "0")}
        </output>
      </div>
    </div>
  );
}

/** Wide art if the item has one, else its tall cover on a blurred fill of itself. */
export function HeroArt({ item }: { item: Item }) {
  const [broken, setBroken] = useState<string | null>(null);
  const wide = fileUrl(item.heroPath);
  const tall = fileUrl(item.artworkPath);
  if (wide && broken !== wide) {
    return (
      <img
        src={wide}
        alt=""
        draggable={false}
        decoding="async"
        onError={() => setBroken(wide)}
        className="absolute inset-y-0 right-0 left-[13%] h-full w-[87%] object-cover object-[66%_center]"
      />
    );
  }
  return (
    <>
      {tall && <img src={tall} alt="" draggable={false} className="absolute inset-0 size-full scale-110 object-cover opacity-45 blur-2xl" />}
      <div className="absolute top-[7%] right-[7%] bottom-[7%] aspect-[2/3] overflow-hidden rounded-lg shadow-2xl shadow-black/60">
        <Cover item={item} label={false} />
      </div>
    </>
  );
}

function Hero({ item, warm }: { item: Item; warm?: WarmHint["why"] }) {
  const motionOn = useMotionOn();
  // Scrubbing fires on every step: the art follows when React has time; the
  // title and buttons follow at once, so Play always means the selected item.
  const art = useDeferredValue(item);
  const state = useStore((s) => s.launch[item.id]);
  const info = useStore((s) => s.info[item.id]);
  const set = useStore((s) => s.set);
  const busy = state === "launching" || state === "optimizing";
  const running = state === "running";
  const update = pendingUpdate(info);
  const variant = currentVariant(info);
  const kind = item.kind === "app" ? "App" : "Game";
  const played = item.totalPlaytimeSeconds > 0 ? `${formatPlaytime(item.totalPlaytimeSeconds)} played` : item.kind === "app" ? "" : "Not played yet";
  const meta = [item.lastPlayed ? `Last played ${formatRelative(item.lastPlayed)}` : "", played].filter(Boolean).join(" · ");

  return (
    <section
      aria-label={`Selected: ${item.name}`}
      onContextMenu={(e) => {
        e.preventDefault();
        set({ menu: { item, x: e.clientX, y: e.clientY } });
      }}
      // Double-clicking the art plays; a fast double click on a button only presses it.
      onDoubleClick={(e) => !(e.target as HTMLElement).closest("button") && launch(item)}
      className="relative isolate grid min-h-[220px] flex-1 [@media(max-height:680px)]:min-h-[200px] items-end overflow-hidden rounded-xl bg-zinc-950 inner-line"
    >
      <motion.div
        key={art.id}
        className="absolute inset-0 -z-20"
        initial={motionOn ? { opacity: 0.5, scale: 1.013 } : false}
        animate={{ opacity: 1, scale: 1 }}
        transition={{ duration: 0.22, ease: "easeOut" }}
      >
        <HeroArt item={art} />
      </motion.div>
      {/* Copy stays legible over any art: dark from the left, and from the bottom. */}
      <div className="hero-shade pointer-events-none absolute inset-0 -z-10" />

      <div className="grid w-[min(52%,480px)] min-w-[250px] gap-3 p-[clamp(16px,3.6cqw,36px)]">
        <div className="flex flex-wrap items-center gap-2">
          <span className="font-mono text-cap tracking-[0.14em] text-accent-200 uppercase">
            {SOURCE_LABELS[item.source] ?? item.source} · {kind}
          </span>
          {(busy || running) && (
            <span className="flex items-center gap-1.5 rounded-full bg-emerald-950/80 px-2 py-0.5 font-mono text-cap text-emerald-200">
              <span className={`size-1.5 rounded-full ${running ? "bg-emerald-300" : "animate-pulse bg-accent-300"}`} />
              {state === "optimizing" ? "Boosting" : running ? "Running" : "Launching"}
            </span>
          )}
        </div>
        <h2 className="hero-title line-clamp-3 [@media(max-height:680px)]:line-clamp-2 text-[clamp(2.25rem,6.4cqw,4.75rem)] text-[#fff4e4]">{item.name}</h2>
        {meta && <p className="text-small text-zinc-300">{meta}</p>}
        {warm && <p className="text-small text-zinc-400">Warm-up: {WARM[warm]}. The first session after an update often stutters more.</p>}
        <div className="flex flex-wrap items-center gap-2">
          <button data-hero-play className="btn btn-primary" disabled={busy || running} onClick={() => launch(item)}>
            {busy ? <Loader2 size={15} className="animate-spin" /> : <Play size={15} fill="currentColor" />}
            {running ? "Running" : busy ? (state === "optimizing" ? "Boosting…" : "Launching…") : item.kind === "app" ? "Open app" : "Play now"}
          </button>
          <button className="btn" aria-pressed={item.favorite} onClick={() => toggleFavorite(item)}>
            <Star size={14} fill={item.favorite ? "currentColor" : "none"} className={item.favorite ? "text-amber-300" : ""} />
            {item.favorite ? "Favorited" : "Favorite"}
          </button>
          {hasPicker(info) && (
            <button
              className="btn"
              aria-haspopup="dialog"
              title="Pick which version Play starts"
              onClick={(e) => {
                const r = e.currentTarget.getBoundingClientRect();
                set({ versionMenu: { item, x: r.left, y: r.bottom + 6 }, menu: null });
              }}
            >
              <Layers size={14} /> {variant?.name ?? "Choose version"} <ChevronDown size={14} />
            </button>
          )}
          {update && (
            <button className="btn" onClick={() => openStore(item)} title={`Open ${storeName(update.store)}`}>
              <CircleArrowDown size={14} className="text-amber-300" /> Update
            </button>
          )}
          {item.optimizeOnLaunch && (
            <span title="Game boost on" className="grid size-8 place-items-center text-accent2-300">
              <Zap size={14} fill="currentColor" />
            </span>
          )}
          <StatusDot itemId={item.id} text />
        </div>
      </div>
    </section>
  );
}

function Frame({ item, active, onPick }: { item: Item; active: boolean; onPick: () => void }) {
  const live = useStore((s) => s.launch[item.id] === "running");
  const set = useStore((s) => s.set);
  const wide = fileUrl(item.heroPath);
  return (
    <button
      aria-pressed={active}
      aria-label={`${item.name}${live ? ", running" : ""}`}
      onClick={onPick}
      onDoubleClick={() => launch(item)}
      onContextMenu={(e) => {
        e.preventDefault();
        set({ menu: { item, x: e.clientX, y: e.clientY } });
      }}
      className={`grid min-w-0 gap-1.5 rounded-lg p-1 text-left transition-colors ${
        active ? "bg-accent-500/15 shadow-[inset_0_0_0_1px_var(--color-accent-300)]" : "bg-white/[0.04] inner-line hover:bg-white/[0.08]"
      }`}
    >
      <span className="block h-[clamp(64px,11cqw,132px)] overflow-hidden rounded-md">
        {wide ? <img src={wide} alt="" draggable={false} loading="lazy" className="size-full object-cover object-[66%_center]" /> : <Cover item={item} label={false} className="object-[center_30%]" />}
      </span>
      <span className="flex min-w-0 items-center gap-1.5 px-1.5 pb-1 text-sm font-medium text-zinc-100">
        <span className="truncate">{item.name}</span>
        {live && <span className="size-2 shrink-0 rounded-full bg-emerald-300" aria-hidden />}
      </span>
    </button>
  );
}
