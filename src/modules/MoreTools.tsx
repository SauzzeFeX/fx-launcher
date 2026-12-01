// The other tools under PC Health (Debloat, Free up space…), as links on the
// PC Health page. Built from the module list, so a new module shows up here.
import { ChevronRight } from "lucide-react";
import { MODULES } from ".";
import { useStore, type View } from "../lib/store";

export default function MoreTools() {
  const set = useStore((s) => s.set);
  const tools = MODULES.slice(1);
  if (tools.length === 0) return null;
  return (
    <div className="mt-3 flex flex-wrap items-center gap-2">
      <span className="text-small text-zinc-500">More tools</span>
      {tools.map((m) => (
        <button key={m.id} className="btn h-8 !px-3 text-small" title={m.description} onClick={() => set({ view: m.route as View })}>
          <m.icon size={14} /> {m.name} <ChevronRight size={13} className="text-zinc-500" />
        </button>
      ))}
    </div>
  );
}
