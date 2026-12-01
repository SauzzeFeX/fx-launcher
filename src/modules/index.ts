import { Eraser, Gauge } from "lucide-react";
import type { AppModule } from "./types";
import OptimizerView from "./optimizer/OptimizerView";
import DebloatView from "./debloat/DebloatView";

// Register new modules here. They appear in the sidebar automatically.
export const MODULES: AppModule[] = [
  {
    id: "optimizer",
    name: "PC Health Check",
    description: "Plain-language PC check for gamers, safe undoable fixes, and a per-game boost that reverts when the game exits.",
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
];

export function moduleForRoute(route: string): AppModule | undefined {
  return MODULES.find((m) => m.route === route);
}
