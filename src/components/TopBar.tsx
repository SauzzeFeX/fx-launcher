import { useEffect, useRef, useState } from "react";
import { AnimatePresence, motion } from "motion/react";
import { ChevronDown, FolderSearch, Plus, Radar, Search, X } from "lucide-react";
import { useStore } from "../lib/store";
import { pickAndAddApp, scanCustomFolder } from "../lib/actions";
import { glide, pop } from "../lib/motion";

export default function TopBar() {
  const query = useStore((s) => s.query);
  const set = useStore((s) => s.set);
  const scanning = useStore((s) => s.scanning);
  const hasNew = useStore((s) => s.hasNewDiscoveries);
  const newCount = useStore((s) => s.discovered.filter((c) => !c.ignored).length);
  const runScan = useStore((s) => s.runScan);
  const view = useStore((s) => s.view);
  const [menuOpen, setMenuOpen] = useState(false);
  // Scan PC and Add act on the library, so they show only there; search works from anywhere.
  const onLibrary = view !== "settings" && !view.startsWith("module:");
  const menuRef = useRef<HTMLDivElement>(null);

  useEffect(() => {
    if (!menuOpen) return;
    const close = (e: MouseEvent) => !menuRef.current?.contains(e.target as Node) && setMenuOpen(false);
    window.addEventListener("mousedown", close);
    return () => window.removeEventListener("mousedown", close);
  }, [menuOpen]);

  const onScanClick = () => {
    if (hasNew && newCount > 0) set({ discoveryOpen: true, discoveryTab: "new" });
    else runScan();
  };

  return (
    <div className="flex items-center gap-3 px-8 pt-3 pb-4">
      <div className="glass relative flex h-10 max-w-xl flex-1 items-center gap-2 rounded-xl px-3">
        <Search size={16} className="text-zinc-500" />
        <input
          value={query}
          onChange={(e) => set({ query: e.target.value, view: view === "settings" || view.startsWith("module:") ? "all" : view })}
          placeholder="Search your library"
          className="h-full flex-1 bg-transparent text-sm text-zinc-100 outline-none placeholder:text-zinc-500"
        />
        {query ? (
          <button onClick={() => set({ query: "" })} className="text-zinc-500 hover:text-zinc-200" aria-label="Clear search">
            <X size={15} />
          </button>
        ) : (
          <button className="flex items-center gap-1" onClick={() => set({ paletteOpen: true })} title="Command palette">
            <span className="kbd">Ctrl</span>
            <span className="kbd">K</span>
          </button>
        )}
      </div>

      <div className={`ml-auto flex items-center gap-2 ${onLibrary ? "" : "hidden"}`}>
        <button className="btn relative h-10" onClick={onScanClick} disabled={scanning}>
          <Radar size={15} className={scanning ? "animate-spin [animation-duration:2s]" : ""} />
          {scanning ? "Scanning…" : hasNew ? "Review Finds" : "Scan PC"}
          <AnimatePresence>
            {hasNew && !scanning && (
              <motion.span
                initial={{ scale: 0 }}
                animate={{ scale: 1 }}
                exit={{ scale: 0 }}
                transition={pop}
                className="absolute -top-1 -right-1 grid h-[18px] min-w-[18px] place-items-center rounded-full bg-gradient-to-br from-accent-400 to-accent2-300 px-1 text-[10px] font-bold text-zinc-950 shadow-[0_0_12px_var(--color-accent-400)]"
              >
                {newCount > 99 ? "99+" : newCount}
              </motion.span>
            )}
          </AnimatePresence>
        </button>

        <div ref={menuRef} className="relative">
          <button className="btn btn-primary h-10" onClick={() => setMenuOpen((o) => !o)}>
            <Plus size={16} /> Add <ChevronDown size={14} />
          </button>
          <AnimatePresence>
            {menuOpen && (
              <motion.div
                initial={{ opacity: 0, scale: 0.95, y: -4 }}
                animate={{ opacity: 1, scale: 1, y: 0 }}
                exit={{ opacity: 0, scale: 0.96, y: -4 }}
                transition={glide}
                style={{ transformOrigin: "top right" }}
                className="glass absolute top-12 right-0 z-30 w-60 rounded-xl p-1.5 shadow-2xl shadow-black/50"
              >
                <MenuEntry
                  icon={<Plus size={15} />}
                  label="Add Single App"
                  hint=".exe or .lnk"
                  onClick={() => {
                    setMenuOpen(false);
                    pickAndAddApp();
                  }}
                />
                <MenuEntry
                  icon={<FolderSearch size={15} />}
                  label="Scan Custom Folder"
                  hint="e.g. D:\Games"
                  onClick={() => {
                    setMenuOpen(false);
                    scanCustomFolder();
                  }}
                />
                <MenuEntry
                  icon={<Radar size={15} />}
                  label="Scan Now"
                  hint="All stores + Start Menu"
                  onClick={() => {
                    setMenuOpen(false);
                    runScan();
                  }}
                />
              </motion.div>
            )}
          </AnimatePresence>
        </div>
      </div>
    </div>
  );
}

function MenuEntry({ icon, label, hint, onClick }: { icon: React.ReactNode; label: string; hint: string; onClick: () => void }) {
  return (
    <button onClick={onClick} className="flex w-full items-center gap-3 rounded-lg px-3 py-2 text-left hover:bg-white/[0.07]">
      <span className="text-zinc-400">{icon}</span>
      <span className="flex-1">
        <span className="block text-body text-zinc-100">{label}</span>
        <span className="block text-cap text-zinc-500">{hint}</span>
      </span>
    </button>
  );
}
