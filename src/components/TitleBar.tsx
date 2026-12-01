import { useEffect, useState } from "react";
import { getCurrentWindow } from "@tauri-apps/api/window";
import { Minus, Square, Copy, X } from "lucide-react";
import { useStore } from "../lib/store";
import Logo from "./Logo";
import BuildChip from "./BuildChip";
import MeasuringChip from "./MeasuringChip";

export default function TitleBar() {
  const appName = useStore((s) => s.appName);
  const [maximized, setMaximized] = useState(false);

  useEffect(() => {
    const win = getCurrentWindow();
    let unlisten: (() => void) | undefined;
    win.isMaximized().then(setMaximized).catch(() => {});
    win
      .onResized(() => {
        win.isMaximized().then(setMaximized).catch(() => {});
      })
      .then((u) => (unlisten = u));
    return () => unlisten?.();
  }, []);

  const win = getCurrentWindow();
  const btn = "grid h-full w-12 place-items-center text-zinc-400 transition-colors hover:bg-white/8 hover:text-zinc-100";

  return (
    <div data-tauri-drag-region className="relative z-40 flex h-9 shrink-0 items-center justify-between pl-4">
      <div data-tauri-drag-region className="pointer-events-none flex items-center gap-2 text-small font-semibold tracking-wide text-zinc-300">
        <Logo size={18} />
        {appName}
      </div>
      <div className="flex h-full">
        <MeasuringChip />
        <BuildChip />
        <button className={btn} aria-label="Minimize" onClick={() => win.minimize()}>
          <Minus size={15} strokeWidth={1.6} />
        </button>
        <button className={btn} aria-label={maximized ? "Restore" : "Maximize"} onClick={() => win.toggleMaximize()}>
          {maximized ? <Copy size={12} strokeWidth={1.6} className="-scale-x-100" /> : <Square size={11} strokeWidth={1.6} />}
        </button>
        <button
          className="grid h-full w-12 place-items-center text-zinc-400 transition-colors hover:bg-red-600 hover:text-white"
          aria-label="Close"
          onClick={() => win.close()}
        >
          <X size={16} strokeWidth={1.6} />
        </button>
      </div>
    </div>
  );
}
