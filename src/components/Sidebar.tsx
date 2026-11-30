import { motion } from "motion/react";
import { Clock, Gamepad2, LayoutGrid, AppWindow, Settings, Star, type LucideIcon } from "lucide-react";
import { useStore, type View } from "../lib/store";
import { MODULES } from "../modules";

interface Entry {
  view: View;
  label: string;
  icon: LucideIcon;
  count?: number;
}

const spring = { type: "spring", stiffness: 520, damping: 38 } as const;

function NavButton({ entry, active }: { entry: Entry; active: boolean }) {
  const setView = useStore((s) => s.set);
  const Icon = entry.icon;
  return (
    <button
      onClick={() => setView({ view: entry.view, query: "" })}
      className={`relative flex w-full items-center gap-3 rounded-lg px-3 py-2 text-left text-[13px] transition-colors ${
        active ? "text-zinc-50" : "text-zinc-400 hover:text-zinc-200"
      }`}
    >
      {active && (
        <motion.span
          layoutId="nav-pill"
          transition={spring}
          className="absolute inset-0 rounded-lg bg-white/[0.07] shadow-[inset_0_0_0_1px_rgba(255,255,255,0.08)]"
        />
      )}
      {active && (
        <motion.span layoutId="nav-bar" transition={spring} className="absolute top-2 bottom-2 left-0 w-[3px] rounded-full bg-gradient-to-b from-accent-400 to-accent2-300" />
      )}
      <Icon size={16} strokeWidth={1.8} className="relative" />
      <span className="relative flex-1 truncate">{entry.label}</span>
      {entry.count !== undefined && entry.count > 0 && (
        <span className="relative text-[11px] tabular-nums text-zinc-500">{entry.count}</span>
      )}
    </button>
  );
}

export default function Sidebar() {
  const view = useStore((s) => s.view);
  const items = useStore((s) => s.items);
  const visible = items.filter((i) => !i.hidden);

  const library: Entry[] = [
    { view: "all", label: "All Items", icon: LayoutGrid, count: visible.length },
    { view: "games", label: "Games", icon: Gamepad2, count: visible.filter((i) => i.kind === "game").length },
    { view: "apps", label: "Apps", icon: AppWindow, count: visible.filter((i) => i.kind === "app").length },
    { view: "favorites", label: "Favorites", icon: Star, count: visible.filter((i) => i.favorite).length },
    { view: "recent", label: "Recently Played", icon: Clock },
  ];

  return (
    <aside className="flex w-56 shrink-0 flex-col gap-6 px-3 pt-2 pb-4">
      <nav className="flex flex-col gap-0.5">
        <p className="px-3 pb-1.5 text-[11px] font-semibold tracking-[0.08em] text-zinc-500 uppercase">Library</p>
        {library.map((e) => (
          <NavButton key={e.view} entry={e} active={view === e.view} />
        ))}
      </nav>
      <nav className="flex flex-col gap-0.5">
        <p className="px-3 pb-1.5 text-[11px] font-semibold tracking-[0.08em] text-zinc-500 uppercase">Tools</p>
        {MODULES.map((m) => (
          <NavButton key={m.id} entry={{ view: m.route as View, label: m.name, icon: m.icon }} active={view === m.route} />
        ))}
      </nav>
      <div className="mt-auto">
        <NavButton entry={{ view: "settings", label: "Settings", icon: Settings }} active={view === "settings"} />
      </div>
    </aside>
  );
}
