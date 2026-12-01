// The app's top row: four places (Library, Apps, PC Health, Appearance),
// search, and Settings behind the gear. The tabs only group the existing
// views, so anything that sets `view` lands on the right tab.
import { motion } from "motion/react";
import { Settings } from "lucide-react";
import Search from "./Search";
import { useStore, type View } from "../lib/store";
import { snap } from "../lib/motion";

type Place = "library" | "apps" | "health" | "appearance";

const PLACES: { id: Place; label: string; view: View }[] = [
  { id: "library", label: "Library", view: "all" },
  { id: "apps", label: "Apps", view: "apps" },
  { id: "health", label: "PC Health", view: "module:optimizer" },
  { id: "appearance", label: "Appearance", view: "appearance" },
];

export function placeOf(view: View): Place | null {
  if (view === "apps" || view === "appearance") return view;
  if (view === "settings") return null;
  if (view.startsWith("module:")) return "health";
  return "library";
}

export default function TopBar() {
  const view = useStore((s) => s.view);
  const set = useStore((s) => s.set);
  const here = placeOf(view);

  return (
    <div className="flex items-center gap-3 px-8 pt-3 pb-4">
      <nav aria-label="Main" className="flex shrink-0 items-center gap-1">
        {PLACES.map((p) => {
          const active = here === p.id;
          return (
            <button
              key={p.id}
              aria-current={active ? "page" : undefined}
              // Clicking the tab you're on does nothing, so Library keeps its filter.
              onClick={() => !active && set({ view: p.view })}
              className={`relative h-9 rounded-lg px-3.5 text-body font-medium transition-colors ${active ? "text-zinc-50" : "text-zinc-400 hover:text-zinc-200"}`}
            >
              {active && (
                <motion.span layoutId="top-tab" transition={snap} className="absolute inset-0 rounded-lg bg-white/[0.07] shadow-[inset_0_0_0_1px_rgba(255,255,255,0.08)]" />
              )}
              <span className="relative">{p.label}</span>
            </button>
          );
        })}
      </nav>

      <span className="flex-1" />
      <Search />
      <button
        aria-label="Settings"
        aria-current={view === "settings" ? "page" : undefined}
        title="Settings"
        onClick={() => set({ view: "settings" })}
        className={`grid size-10 shrink-0 place-items-center rounded-xl transition-colors ${
          view === "settings" ? "bg-white/[0.07] text-zinc-50 inner-line" : "text-zinc-400 hover:bg-white/[0.04] hover:text-zinc-200"
        }`}
      >
        <Settings size={17} strokeWidth={1.8} />
      </button>
    </div>
  );
}
