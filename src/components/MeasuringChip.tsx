// A quiet chip in the title bar while FX measures a game, so it's visible from
// any page. No numbers: the live card under Game sessions has those. Hidden
// while that tab is on screen; a click goes there.
import { useStore } from "../lib/store";

export default function MeasuringChip() {
  const live = useStore((s) => s.perfLive);
  const onSessions = useStore((s) => s.view === "module:optimizer" && s.pcTab === "sessions");
  const set = useStore((s) => s.set);
  if (!live || onSessions) return null;
  const waiting = live.phase === "waiting";
  const label = waiting ? "Waiting for game" : "Measuring";
  const title = waiting ? `FX will measure ${live.game} once it's running. Click to see it.` : `FX is measuring ${live.game}. Click to see it.`;
  return (
    <button
      title={title}
      onClick={() => set({ view: "module:optimizer", pcTab: "sessions" })}
      className="mr-2 flex h-6 items-center gap-1.5 self-center rounded-full bg-white/[0.04] px-2.5 text-cap font-medium text-zinc-300 ring-1 ring-white/10 outline-none transition-colors hover:bg-white/[0.07] focus-visible:ring-2 focus-visible:ring-accent-400/60"
    >
      <span className={`size-1.5 rounded-full ${waiting ? "bg-zinc-400" : "bg-accent-400 animate-pulse"}`} aria-hidden />
      <span className="whitespace-nowrap">{label}</span>
    </button>
  );
}
