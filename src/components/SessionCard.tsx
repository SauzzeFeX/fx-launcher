// The report card a finished bottleneck check leaves in the corner: what held
// the game back and its frame numbers, with a way into the full report. It
// stays until dismissed, since it usually lands while the game still has focus.
import { useEffect, useState } from "react";
import { motion } from "motion/react";
import { Gauge, X } from "lucide-react";
import { useStore } from "../lib/store";
import { snap } from "../lib/motion";
import { api, type PerfReport } from "../lib/api";

export default function SessionCard() {
  const id = useStore((s) => s.sessionCard);
  const set = useStore((s) => s.set);
  const [report, setReport] = useState<PerfReport | null>(null);

  useEffect(() => {
    setReport(null);
    if (id == null) return;
    let gone = false;
    const fallback = () => {
      if (gone) return;
      const st = useStore.getState();
      st.set({ sessionCard: null });
      st.toast("The bottleneck check is ready.", "success", { label: "View", run: () => useStore.getState().set({ view: "module:optimizer", perfOpen: id }) });
    };
    api.perfReports().then((all) => {
      if (gone) return;
      const r = all.find((x) => x.id === id);
      if (r) setReport(r);
      else fallback();
    }, fallback);
    return () => {
      gone = true;
    };
  }, [id]);

  if (id == null || !report || report.id !== id) return null;
  const f = report.stats.frames;
  const close = () => set({ sessionCard: null });
  const numbers: [string, number][] = f
    ? [
        ["Average FPS", Math.round(f.avgFps)],
        ["1% low", Math.round(f.low1Fps)],
        ["Stutters", f.stutters],
      ]
    : [];

  return (
    <motion.section
      layout
      initial={{ opacity: 0, x: 40, scale: 0.96 }}
      animate={{ opacity: 1, x: 0, scale: 1 }}
      transition={snap}
      aria-label={`Session report for ${report.game}`}
      className="glass pointer-events-auto grid gap-2.5 rounded-xl px-4 py-3 shadow-xl shadow-black/50"
    >
      <div className="flex items-center gap-2">
        <Gauge size={15} className="text-accent-300" aria-hidden />
        <span className="min-w-0 flex-1 truncate text-small text-zinc-400">
          Session report · <span className="text-zinc-200">{report.game}</span>
        </span>
        <button className="text-zinc-500 hover:text-zinc-200" onClick={close} aria-label="Dismiss">
          <X size={14} />
        </button>
      </div>
      <p className="text-body leading-snug font-semibold text-zinc-50">{report.headline}</p>
      {numbers.length > 0 && (
        <dl className="grid grid-cols-3 gap-2">
          {numbers.map(([label, value]) => (
            <div key={label} className="rounded-lg bg-white/[0.04] px-2 py-1.5">
              <dt className="text-cap text-zinc-500">{label}</dt>
              <dd className="font-mono text-body tabular-nums text-zinc-100">{value}</dd>
            </div>
          ))}
        </dl>
      )}
      <button
        className="justify-self-start text-small font-semibold text-accent-300 hover:text-accent-200"
        onClick={() => {
          set({ view: "module:optimizer", pcTab: "sessions", perfOpen: report.id, sessionCard: null });
        }}
      >
        View report ›
      </button>
    </motion.section>
  );
}
