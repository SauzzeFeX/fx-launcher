// Game-version picker (WoW Retail / Classic / ...) and the "update waiting"
// question asked before starting an out-of-date Battle.net game.
import { useEffect, useLayoutEffect, useRef, useState } from "react";
import { AnimatePresence, motion } from "motion/react";
import { Check, CircleArrowDown, ExternalLink, Loader2, RefreshCw } from "lucide-react";
import Modal from "./Modal";
import type { Item, ItemInfo } from "../lib/api";
import { useStore } from "../lib/store";
import { checkUpdates, launch, openStore, selectVariant, storeName } from "../lib/actions";
import { snap, fast } from "../lib/motion";
import { trapTab, useFocusReturn } from "../lib/focus";

/** Show the picker for games that have editions, even with just one installed
 *  (WoW: so people learn Classic etc. can be added from Battle.net). */
export function hasPicker(info: ItemInfo | undefined) {
  if (!info) return false;
  return info.variants.length > 1 || info.variants.some((v) => v.product.startsWith("wow"));
}

/** Short label for what Play starts, e.g. "Retail". */
export function currentVariant(info: ItemInfo | undefined) {
  return info?.variants.find((v) => v.selected);
}

/** Any update waiting: for what Play starts, or another installed edition. */
export function pendingUpdate(info: ItemInfo | undefined) {
  if (!info) return null;
  if (info.update) return info.update;
  const v = info.variants.find((x) => x.updateTo);
  return v ? { store: "battlenet" as const, latest: v.updateTo } : null;
}

export function VersionMenu() {
  const menu = useStore((s) => s.versionMenu);
  const info = useStore((s) => (menu ? s.info[menu.item.id] : undefined));
  const item = useStore((s) => (menu ? s.items.find((i) => i.id === menu.item.id) ?? menu.item : null));
  const set = useStore((s) => s.set);
  const ref = useRef<HTMLDivElement>(null);
  const [pos, setPos] = useState({ x: 0, y: 0 });
  const [checking, setChecking] = useState(false);
  useFocusReturn(!!menu, ref);

  useLayoutEffect(() => {
    if (!menu) return;
    const w = ref.current?.offsetWidth ?? 300;
    const h = ref.current?.offsetHeight ?? 260;
    setPos({ x: Math.max(8, Math.min(menu.x, window.innerWidth - w - 8)), y: Math.max(8, Math.min(menu.y, window.innerHeight - h - 8)) });
  }, [menu, info]);

  useEffect(() => {
    if (!menu) return;
    const close = () => set({ versionMenu: null });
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

  const running = useStore((s) => (item ? s.launch[item.id] : undefined));
  const busy = running === "launching" || running === "optimizing" || running === "running";
  const variants = info?.variants ?? [];

  return (
    <AnimatePresence>
      {menu && item && (
        <motion.div
          ref={ref}
          key={item.id + ":" + menu.x + ":" + menu.y}
          initial={{ opacity: 0, scale: 0.94 }}
          animate={{ opacity: 1, scale: 1 }}
          exit={{ opacity: 0, scale: 0.96, transition: { duration: fast } }}
          transition={snap}
          style={{ left: pos.x, top: pos.y, transformOrigin: "top left" }}
          className="glass fixed z-[60] w-72 rounded-xl p-1.5 shadow-2xl shadow-black/60 outline-none"
          tabIndex={-1}
          role="dialog"
          aria-label={`Game version for ${item.name}`}
          onKeyDown={(e) => trapTab(e, ref.current)}
          onContextMenu={(e) => e.preventDefault()}
        >
          <p className="truncate px-3 pt-1.5 pb-1 text-cap font-semibold tracking-wide text-zinc-500 uppercase">{item.name} · version</p>
          {busy && <p className="px-3 pb-1 text-small text-zinc-400">Close the game to switch versions.</p>}
          {variants.map((v) => (
            <button
              key={v.product}
              disabled={busy}
              aria-pressed={v.selected}
              onClick={() => {
                set({ versionMenu: null });
                if (!v.selected) selectVariant(item, v.product, v.name);
              }}
              className="flex w-full items-start gap-3 rounded-lg px-3 py-2 text-left hover:bg-white/[0.07] disabled:opacity-50"
            >
              <span className="mt-0.5 w-4 text-accent-300">{v.selected && <Check size={15} />}</span>
              <span className="min-w-0 flex-1">
                <span className="block text-body font-medium text-zinc-100">{v.name}</span>
                <span className="block text-small text-zinc-500">{v.version ? `Version ${v.version}` : "Version unknown"}</span>
                {v.updateTo && (
                  <span className="mt-1 inline-flex items-center gap-1 rounded-full bg-amber-400/15 px-2 py-0.5 text-cap font-medium text-amber-200">
                    <CircleArrowDown size={12} /> Update to {v.updateTo}
                  </span>
                )}
              </span>
            </button>
          ))}
          <div className="my-1 h-px bg-white/[0.06]" />
          <p className="px-3 pt-1 pb-2 text-small leading-snug text-zinc-400">
            Other versions (like Classic) are installed from Battle.net, then show up here. Switching accounts happens in Battle.net, not here.
          </p>
          <div className="flex gap-1.5 px-1.5 pb-1.5">
            <button
              className="btn flex-1 justify-center text-body"
              onClick={() => {
                set({ versionMenu: null });
                openStore(item);
              }}
            >
              <ExternalLink size={14} /> Open Battle.net
            </button>
            <button
              className="btn flex-1 justify-center text-body"
              disabled={checking}
              onClick={async () => {
                setChecking(true);
                await checkUpdates();
                setChecking(false);
              }}
            >
              {checking ? <Loader2 size={14} className="animate-spin" /> : <RefreshCw size={14} />} Check for updates
            </button>
          </div>
        </motion.div>
      )}
    </AnimatePresence>
  );
}

export function UpdatePrompt() {
  const item = useStore((s) => s.updatePrompt);
  const info = useStore((s) => (item ? s.info[item.id] : undefined));
  const set = useStore((s) => s.set);
  const close = () => set({ updatePrompt: null });
  const shown = useRef<Item | null>(null);
  if (item) shown.current = item;
  const it = item ?? shown.current;
  const store = storeName(info?.update?.store);
  const variant = currentVariant(info);
  const game = it ? (variant ? `${it.name} (${variant.name})` : it.name) : "";

  return (
    <Modal
      open={!!item}
      onClose={close}
      width="max-w-md"
      title="An update is waiting"
      subtitle={game}
      footer={
        <>
          <span className="flex-1" />
          <button className="btn" onClick={close}>
            Cancel
          </button>
          <button
            className="btn"
            onClick={() => {
              close();
              if (it) launch(it, true);
            }}
          >
            Play anyway
          </button>
          <button
            className="btn btn-primary"
            onClick={() => {
              close();
              if (it) openStore(it);
            }}
          >
            Update in {store}
          </button>
        </>
      }
    >
      <div className="grid gap-2 p-6 text-lead leading-relaxed text-zinc-300">
        <p>
          {info?.update?.latest ? (
            <>
              Version <span className="font-medium text-zinc-100">{info.update.latest}</span> is out
              {info.version ? (
                <>
                  {" "}
                  (you have <span className="text-zinc-100">{info.version}</span>)
                </>
              ) : null}
              .
            </>
          ) : (
            "A newer version is out."
          )}{" "}
          Online games usually won't let you play until it's installed.
        </p>
        <p className="text-zinc-400">Open {store}, let it finish updating, then press Play here again.</p>
      </div>
    </Modal>
  );
}
