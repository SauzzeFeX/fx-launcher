// A strip under the library while a game runs: which one (the selected game
// if it's among them), how many others, and a way to its measured session, or
// to start measuring it when nothing is.
import { useState } from "react";
import { ChevronRight, Gauge } from "lucide-react";
import { useStore } from "../lib/store";
import { api, errorText, type Item } from "../lib/api";

/** `items` is the whole library; `shown` is what the current page lists. */
export default function RunningBar({ items, shown }: { items: Item[]; shown: Item[] }) {
  const launch = useStore((s) => s.launch);
  const selected = useStore((s) => s.selected);
  const live = useStore((s) => s.perfLive);
  const set = useStore((s) => s.set);
  const toast = useStore((s) => s.toast);
  const [starting, setStarting] = useState(false);

  const running = items.filter((i) => i.kind === "game" && !i.hidden && launch[i.id] === "running");
  if (running.length === 0) return null;
  const game = running.find((i) => i.id === selected) ?? running.find((i) => i.id === live?.itemId) ?? running[0];
  const measured = live?.itemId === game.id;

  const measure = async () => {
    setStarting(true);
    try {
      await api.perfStart(game.id);
      toast(`Measuring ${game.name}. Play normally; the report comes when you quit.`, "info");
      set({ perfLive: await api.perfStatus() });
    } catch (e) {
      toast(errorText(e), "error");
    } finally {
      setStarting(false);
    }
  };

  return (
    <div className="mx-8 mb-4 flex shrink-0 flex-wrap items-center gap-x-3 gap-y-2 rounded-lg bg-emerald-950/40 px-3 py-2 ring-1 ring-emerald-400/20">
      <span className="size-2 rounded-full bg-emerald-400" aria-hidden />
      <span className="text-small text-emerald-200/80">Running</span>
      <button
        className="min-w-0 truncate text-small font-semibold text-zinc-50 hover:underline"
        title={`Show ${game.name}`}
        onClick={() => set({ selected: game.id, reveal: game.id, ...(shown.includes(game) ? {} : { view: "all" as const }) })}
      >
        {game.name}
      </button>
      {running.length > 1 && <span className="text-small text-zinc-400">+{running.length - 1}</span>}
      <span className="ml-auto" />
      {measured ? (
        <button className="btn h-8 !px-3 text-small" onClick={() => set({ view: "module:optimizer", pcTab: "sessions" })}>
          View session <ChevronRight size={14} />
        </button>
      ) : (
        live == null && (
          <button className="btn h-8 !px-3 text-small" disabled={starting} onClick={measure} title="Find out whether the processor or the graphics card holds this game back">
            <Gauge size={14} /> Measure this session
          </button>
        )
      )}
    </div>
  );
}
