import { useEffect, useLayoutEffect, useRef, useState } from "react";
import { AnimatePresence, motion } from "motion/react";
import { CircleArrowDown, EyeOff, FolderOpen, Image, Layers, Play, SlidersHorizontal, Star, Tag, Trash2 } from "lucide-react";
import { useStore } from "../lib/store";
import { hideItem, launch, openLocation, openStore, removeItem, storeName, toggleFavorite } from "../lib/actions";
import { hasPicker, pendingUpdate } from "./GameVersions";
import { snap, fast } from "../lib/motion";
import { trapTab, useFocusReturn } from "../lib/focus";

export default function ContextMenu() {
  const menu = useStore((s) => s.menu);
  const set = useStore((s) => s.set);
  const ref = useRef<HTMLDivElement>(null);
  const [pos, setPos] = useState({ x: 0, y: 0 });
  // Removing can't be undone from here, so it takes a second click.
  const [confirmRemove, setConfirmRemove] = useState(false);
  useEffect(() => setConfirmRemove(false), [menu]);
  useFocusReturn(!!menu, ref);

  useLayoutEffect(() => {
    if (!menu) return;
    const w = ref.current?.offsetWidth ?? 230;
    const h = ref.current?.offsetHeight ?? 300;
    setPos({
      x: Math.min(menu.x, window.innerWidth - w - 8),
      y: Math.min(menu.y, window.innerHeight - h - 8),
    });
    // The remove note makes the menu taller, so it's placed again then.
  }, [menu, confirmRemove]);

  useEffect(() => {
    if (!menu) return;
    const close = () => set({ menu: null });
    const onDown = (e: MouseEvent) => !ref.current?.contains(e.target as Node) && close();
    const onKey = (e: KeyboardEvent) => e.key === "Escape" && close();
    window.addEventListener("mousedown", onDown);
    window.addEventListener("keydown", onKey);
    window.addEventListener("blur", close);
    window.addEventListener("resize", close);
    return () => {
      window.removeEventListener("mousedown", onDown);
      window.removeEventListener("keydown", onKey);
      window.removeEventListener("blur", close);
      window.removeEventListener("resize", close);
    };
  }, [menu, set]);

  const item = menu?.item;
  const info = useStore((s) => (menu ? s.info[menu.item.id] : undefined));
  const update = pendingUpdate(info);
  const run = (fn: () => void) => () => {
    set({ menu: null });
    fn();
  };

  return (
    <AnimatePresence>
      {menu && item && (
        <motion.div
          ref={ref}
          key={item.id + ":" + menu.x + ":" + menu.y}
          initial={{ opacity: 0, scale: 0.92 }}
          animate={{ opacity: 1, scale: 1 }}
          exit={{ opacity: 0, scale: 0.95, transition: { duration: fast } }}
          transition={snap}
          style={{ left: pos.x, top: pos.y, transformOrigin: "top left" }}
          className="glass fixed z-[60] w-56 rounded-xl p-1.5 shadow-2xl shadow-black/60 outline-none"
          tabIndex={-1}
          role="group"
          aria-label={`Actions for ${item.name}`}
          onKeyDown={(e) => trapTab(e, ref.current)}
          onContextMenu={(e) => e.preventDefault()}
        >
          <p className="truncate px-3 pt-1.5 pb-2 text-cap font-semibold tracking-wide text-zinc-500 uppercase">{item.name}</p>
          <Entry icon={<Play size={15} />} label="Launch" onClick={run(() => launch(item))} />
          <Entry
            icon={<Star size={15} fill={item.favorite ? "currentColor" : "none"} />}
            label={item.favorite ? "Unfavorite" : "Favorite"}
            onClick={run(() => toggleFavorite(item))}
          />
          {hasPicker(info) && (
            <Entry icon={<Layers size={15} />} label="Game Version…" onClick={run(() => set({ versionMenu: { item, x: menu.x, y: menu.y } }))} />
          )}
          {update && (
            <Entry icon={<CircleArrowDown size={15} />} label={`Update in ${storeName(update.store)}`} onClick={run(() => openStore(item))} />
          )}
          <Entry icon={<SlidersHorizontal size={15} />} label="Configure Launch Profile" onClick={run(() => set({ profileFor: item }))} />
          <Entry icon={<Image size={15} />} label="Change Artwork" onClick={run(() => set({ artworkFor: item }))} />
          {item.kind === "app" && <Entry icon={<Tag size={15} />} label="Set Category…" onClick={run(() => set({ categoryFor: item }))} />}
          <Entry
            icon={<FolderOpen size={15} />}
            label={item.path || item.installDir ? "Open File Location" : "No file location saved"}
            onClick={run(() => openLocation(item))}
            disabled={!item.path && !item.installDir}
          />
          <div className="my-1 h-px bg-white/[0.06]" />
          <Entry icon={<EyeOff size={15} />} label="Hide" onClick={run(() => hideItem(item))} />
          <Entry
            icon={<Trash2 size={15} />}
            label={confirmRemove ? "Click again to remove" : "Remove from Library"}
            danger
            onClick={confirmRemove ? run(() => removeItem(item)) : () => setConfirmRemove(true)}
          />
          {confirmRemove && <p className="px-3 pt-0.5 pb-1.5 text-small text-zinc-400">FX won't suggest it in scans again. Hide keeps it instead.</p>}
        </motion.div>
      )}
    </AnimatePresence>
  );
}

function Entry({ icon, label, onClick, danger, disabled }: { icon: React.ReactNode; label: string; onClick: () => void; danger?: boolean; disabled?: boolean }) {
  return (
    <button
      disabled={disabled}
      onClick={onClick}
      className={`flex w-full items-center gap-3 rounded-lg px-3 py-1.5 text-left text-body disabled:opacity-40 ${
        danger ? "text-rose-300 hover:bg-rose-500/15" : "text-zinc-200 hover:bg-white/[0.07]"
      }`}
    >
      <span className={danger ? "text-rose-300" : "text-zinc-400"}>{icon}</span>
      {label}
    </button>
  );
}
