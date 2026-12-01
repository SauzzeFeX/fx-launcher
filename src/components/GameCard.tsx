import { forwardRef, memo, useRef } from "react";
import { AnimatePresence, motion, useMotionTemplate, useMotionValue, useSpring, useTransform } from "motion/react";
import { ChevronDown, CircleArrowDown, Layers, Loader2, Play, Star, Zap } from "lucide-react";
import Cover from "./Cover";
import { fileUrl, type Item, type WarmHint } from "../lib/api";
import { formatPlaytime } from "../lib/format";
import { accentFor } from "../lib/color";
import { useStore } from "../lib/store";
import { useMotionOn } from "../lib/motionOn";
import { launch, openStore, storeName, toggleFavorite } from "../lib/actions";
import { currentVariant, hasPicker, pendingUpdate } from "./GameVersions";
import { glide } from "../lib/motion";
import StatusDot from "./StatusDot";

const MAX_TILT = 6;
const WARM: Record<WarmHint["why"], string> = {
  driver: "new driver",
  game: "game updated",
  driver_game: "driver and game updated",
};
const tiltSpring = { stiffness: 260, damping: 22, mass: 0.6 };

// forwardRef: AnimatePresence mode="popLayout" measures the exiting card via its ref.
const GameCard = forwardRef<HTMLDivElement, { item: Item; warm?: WarmHint["why"] }>(function GameCard({ item, warm }, outerRef) {
  const perf = !useMotionOn();
  const state = useStore((s) => s.launch[item.id]);
  const set = useStore((s) => s.set);
  const showTitles = useStore((s) => s.settings.appearance.showCardTitles);
  const info = useStore((s) => s.info[item.id]);
  const variant = currentVariant(info);
  const update = pendingUpdate(info);
  const version = info?.version;
  const ref = useRef<HTMLDivElement>(null);

  // Pointer position normalised to 0..1 across the card.
  const px = useMotionValue(0.5);
  const py = useMotionValue(0.5);
  const rotateX = useSpring(useTransform(py, [0, 1], [MAX_TILT, -MAX_TILT]), tiltSpring);
  const rotateY = useSpring(useTransform(px, [0, 1], [-MAX_TILT, MAX_TILT]), tiltSpring);
  const sheenX = useTransform(px, (v) => `${v * 100}%`);
  const sheenY = useTransform(py, (v) => `${v * 100}%`);
  const sheen = useMotionTemplate`radial-gradient(70% 55% at ${sheenX} ${sheenY}, rgba(255,255,255,0.20), transparent 60%)`;

  const busy = state === "launching" || state === "optimizing";
  const running = state === "running";

  const onMove = (e: React.PointerEvent) => {
    if (perf || !ref.current) return;
    const r = ref.current.getBoundingClientRect();
    px.set((e.clientX - r.left) / r.width);
    py.set((e.clientY - r.top) / r.height);
  };
  const onEnter = () => {
    accentFor(fileUrl(item.artworkPath) ?? fileUrl(item.iconPath), item.name).then((c) => set({ ambient: c }));
  };
  const onLeave = () => {
    px.set(0.5);
    py.set(0.5);
  };

  return (
    <motion.div
      ref={outerRef}
      layout={!perf}
      initial={{ opacity: 0, scale: 0.96 }}
      animate={{ opacity: 1, scale: 1 }}
      exit={{ opacity: 0, scale: 0.94 }}
      transition={glide}
      className="group relative [perspective:900px]"
    >
      <motion.div
        ref={ref}
        role="button"
        tabIndex={0}
        data-item-id={item.id}
        aria-label={`Launch ${item.name}`}
        onPointerMove={onMove}
        onPointerEnter={onEnter}
        onPointerLeave={onLeave}
        onDoubleClick={() => launch(item)}
        onKeyDown={(e) => {
          // Only the card's own keys: Enter on its star or Play button is theirs.
          // A held key or a shortcut with a modifier doesn't launch.
          if (e.target !== e.currentTarget || (e.key !== "Enter" && e.key !== " ")) return;
          if (e.repeat || e.ctrlKey || e.altKey || e.metaKey || e.shiftKey) return;
          e.preventDefault();
          launch(item);
        }}
        onContextMenu={(e) => {
          e.preventDefault();
          // From the keyboard (menu key, Shift+F10) the point can be anywhere: open at the card.
          const r = e.currentTarget.getBoundingClientRect();
          const inside = e.clientX >= r.left && e.clientX <= r.right && e.clientY >= r.top && e.clientY <= r.bottom;
          set({ menu: { item, x: inside ? e.clientX : r.left + 12, y: inside ? e.clientY : r.top + 12 } });
        }}
        style={perf ? undefined : { rotateX, rotateY, transformStyle: "preserve-3d" }}
        whileHover={perf ? undefined : { y: -4 }}
        whileTap={{ scale: 0.98 }}
        className={`relative aspect-[2/3] cursor-pointer overflow-hidden rounded-[var(--card-radius)] bg-zinc-900 shadow-lg shadow-black/40 outline-none focus-visible:ring-2 focus-visible:ring-accent-400/70 ${
          busy ? "shimmer" : ""
        }`}
      >
        <Cover item={item} />

        {/* 1px inner highlight */}
        <div className="pointer-events-none absolute inset-0 rounded-[var(--card-radius)] shadow-[inset_0_0_0_1px_rgba(255,255,255,0.08),inset_0_1px_0_rgba(255,255,255,0.12)]" />

        {/* Specular sheen follows the pointer */}
        {!perf && (
          <motion.div
            className="pointer-events-none absolute inset-0 opacity-0 mix-blend-overlay transition-opacity duration-200 group-hover:opacity-100"
            style={{ background: sheen }}
          />
        )}

        {/* Quick-launch overlay */}
        <div className="pointer-events-none absolute inset-0 bg-gradient-to-t from-black/75 via-black/10 to-transparent opacity-0 transition-opacity duration-200 group-hover:opacity-100 group-has-[:focus-visible]:opacity-100" />
        <div className="absolute inset-0 grid place-items-center">
          <motion.button
            aria-label={`Play ${item.name}`}
            onClick={(e) => {
              e.stopPropagation();
              launch(item);
            }}
            initial={false}
            className="grid size-14 scale-75 place-items-center rounded-full bg-white/90 text-zinc-950 opacity-0 shadow-xl shadow-black/50 transition-[opacity,transform] duration-200 ease-[cubic-bezier(.34,1.56,.64,1)] group-hover:scale-100 group-hover:opacity-100 group-has-[:focus-visible]:scale-100 group-has-[:focus-visible]:opacity-100 hover:bg-white focus-visible:ring-2 focus-visible:ring-accent-400 focus-visible:outline-none"
          >
            {busy ? <Loader2 size={22} className="animate-spin" /> : <Play size={22} fill="currentColor" className="translate-x-[1px]" />}
          </motion.button>
        </div>

        <div className="absolute top-2 left-2 flex gap-1">
          {/* Star toggle: always shown when favorited, on hover otherwise. */}
          <motion.button
            aria-label={item.favorite ? `Unfavorite ${item.name}` : `Favorite ${item.name}`}
            aria-pressed={item.favorite}
            title={item.favorite ? "Unfavorite" : "Favorite"}
            onClick={(e) => {
              e.stopPropagation();
              toggleFavorite(item);
            }}
            onDoubleClick={(e) => e.stopPropagation()}
            whileTap={{ scale: 0.8 }}
            className={`grid size-7 place-items-center rounded-md bg-black/55 backdrop-blur-sm transition-[opacity,color] duration-150 hover:bg-black/75 ${
              item.favorite ? "text-amber-300 opacity-100" : "text-zinc-300 opacity-0 group-hover:opacity-100 hover:text-amber-200 focus-visible:opacity-100"
            }`}
          >
            <Star size={14} fill={item.favorite ? "currentColor" : "none"} />
          </motion.button>
          {update && (
            <button
              aria-label={`Update ${item.name} in ${storeName(update.store)}`}
              title={update.latest ? `Version ${update.latest} is out. Click to open ${storeName(update.store)}.` : `${storeName(update.store)} has an update queued. Click to open it.`}
              onClick={(e) => {
                e.stopPropagation();
                openStore(item);
              }}
              onDoubleClick={(e) => e.stopPropagation()}
              className="flex h-6 items-center gap-1 rounded-md bg-amber-400/90 px-1.5 text-cap font-semibold text-zinc-950 shadow shadow-black/40 hover:bg-amber-300"
            >
              <CircleArrowDown size={13} /> Update
            </button>
          )}
          {item.optimizeOnLaunch && (
            <span title="Game boost on" className="grid size-6 place-items-center rounded-md bg-black/55 text-accent2-300 backdrop-blur-sm">
              <Zap size={13} fill="currentColor" />
            </span>
          )}
          <StatusDot itemId={item.id} />
        </div>

        <AnimatePresence>
          {(busy || running) && (
            <motion.div
              initial={{ opacity: 0, y: -6 }}
              animate={{ opacity: 1, y: 0 }}
              exit={{ opacity: 0, y: -6 }}
              className="absolute top-2 right-2 flex items-center gap-1.5 rounded-full bg-black/65 px-2 py-0.5 text-cap font-medium text-zinc-100 backdrop-blur-sm"
            >
              <span className={`size-1.5 rounded-full ${running ? "bg-emerald-400" : "animate-pulse bg-accent-300"}`} />
              {state === "optimizing" ? "Boosting" : running ? "Running" : "Launching"}
            </motion.div>
          )}
        </AnimatePresence>

        {/* Launch pulse ring */}
        <AnimatePresence>
          {busy && !perf && (
            <motion.div
              className="pointer-events-none absolute inset-0 rounded-[var(--card-radius)] ring-2 ring-accent-300/70"
              initial={{ opacity: 0.9, scale: 1 }}
              animate={{ opacity: [0.9, 0.2, 0.9], scale: [1, 0.985, 1] }}
              exit={{ opacity: 0 }}
              transition={{ duration: 1.4, repeat: Infinity, ease: "easeInOut" }}
            />
          )}
        </AnimatePresence>
      </motion.div>

      {hasPicker(info) && (
        <button
          aria-haspopup="dialog"
          aria-label={`Game version for ${item.name}: ${variant?.name ?? "choose"}`}
          title="Pick which version Play starts"
          onClick={(e) => {
            const r = e.currentTarget.getBoundingClientRect();
            set({ versionMenu: { item, x: r.left, y: r.bottom + 6 }, menu: null });
          }}
          className="mt-2 flex h-9 w-full items-center gap-2 rounded-lg bg-white/[0.06] px-2.5 text-left inner-line transition-colors hover:bg-white/[0.11] focus-visible:ring-2 focus-visible:ring-accent-400/70 focus-visible:outline-none"
        >
          <Layers size={15} className="shrink-0 text-accent-300" />
          <span className="min-w-0 flex-1 leading-tight">
            <span className="block truncate text-body font-semibold text-zinc-100">{variant?.name ?? "Choose version"}</span>
            {version && <span className="block truncate text-cap text-zinc-400">{version}</span>}
          </span>
          <ChevronDown size={16} className="shrink-0 text-zinc-300" />
        </button>
      )}

      {showTitles && (
      <div className="mt-2 px-0.5">
        <p className="truncate text-body font-medium text-zinc-200">{item.name}</p>
        <p className="truncate text-cap text-zinc-500">
          {[item.kind === "app" && item.category, item.totalPlaytimeSeconds > 0 ? formatPlaytime(item.totalPlaytimeSeconds) + " played" : item.kind === "app" ? !item.category && "App" : "Not played yet"]
            .filter(Boolean)
            .join(" · ")}
        </p>
        {version && !hasPicker(info) && <p className="truncate text-cap text-zinc-500" title={`Installed version ${version}`}>Version {version}</p>}
        {warm && (
          <p
            className="truncate text-cap text-zinc-400"
            title="The first session after an update often stutters more while the game rebuilds its shader caches. It won't count toward the game's normal range."
          >
            Warm-up: {WARM[warm]}
          </p>
        )}
      </div>
      )}
    </motion.div>
  );
});

export default memo(GameCard);
