import { Gauge } from "lucide-react";
import type { AppModule } from "./types";
import OptimizerView from "./optimizer/OptimizerView";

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
];

export function moduleForRoute(route: string): AppModule | undefined {
  return MODULES.find((m) => m.route === route);
}

export async function runBeforeLaunch(ctx: Parameters<NonNullable<AppModule["onBeforeLaunch"]>>[0]) {
  for (const m of MODULES) {
    try {
      await m.onBeforeLaunch?.(ctx);
    } catch (e) {
      console.warn(`[module:${m.id}] onBeforeLaunch failed`, e);
    }
  }
}

export async function runAfterExit(ctx: Parameters<NonNullable<AppModule["onAfterExit"]>>[0]) {
  for (const m of MODULES) {
    try {
      await m.onAfterExit?.(ctx);
    } catch (e) {
      console.warn(`[module:${m.id}] onAfterExit failed`, e);
    }
  }
}
