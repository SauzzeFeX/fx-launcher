import { Eraser, Gauge, HardDrive } from "lucide-react";
import type { AppModule } from "./types";
import OptimizerView from "./optimizer/OptimizerView";
import DebloatView from "./debloat/DebloatView";
import SpaceView from "./space/SpaceView";

// Register new modules here. The first is the PC Health page; the rest are
// reached from it (and from search).
export const MODULES: AppModule[] = [
  {
    id: "optimizer",
    name: "PC Health",
    description: "Plain-language PC check for gamers, game measurements, safe undoable fixes, and a per-game boost that reverts when the game exits.",
    icon: Gauge,
    route: "module:optimizer",
    uiComponent: OptimizerView,
    backendHookId: "optimizer",
  },
  {
    id: "debloat",
    name: "Debloat",
    description: "Turn off Windows ads, nags, tracking, startup programs and preinstalled apps, in plain words, with Undo for every change.",
    icon: Eraser,
    route: "module:debloat",
    uiComponent: DebloatView,
  },
  {
    id: "space",
    name: "Free up space",
    description: "See what's safe to delete, in plain words: old temporary files, caches and leftovers. Never your games or your own files.",
    icon: HardDrive,
    route: "module:space",
    uiComponent: SpaceView,
    wide: true,
  },
];

export function moduleForRoute(route: string): AppModule | undefined {
  return MODULES.find((m) => m.route === route);
}
