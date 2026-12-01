// Game server status shared by the library dots and the Servers tab.
// Backend: src-tauri/src/status (checks run there, off until turned on).
import { create } from "zustand";
import { listen } from "@tauri-apps/api/event";
import { statusApi, type Alert, type Level, type Overview } from "./statusApi";
import { useStore } from "./store";

interface GameStatusState {
  overview: Overview | null;
  set: (o: Overview) => void;
}

export const useGameStatus = create<GameStatusState>((set) => ({
  overview: null,
  set: (overview) => set({ overview }),
}));

let started = false;

/** Loads the last known state and follows updates. Safe to call often. */
export function startGameStatus() {
  if (started) return;
  started = true;
  statusApi
    .overview()
    .then((o) => useGameStatus.getState().set(o))
    .catch(() => {});
  listen<Overview>("status-update", ({ payload }) => useGameStatus.getState().set(payload)).catch(() => {});
  // Favourites only, and only in the app (no Windows notifications).
  listen<Alert[]>("status-alerts", ({ payload }) => {
    for (const a of payload) useStore.getState().toast(a.text, a.tone);
  }).catch(() => {});
}

export const LEVEL_WORDS: Record<Level, string> = {
  ok: "Working",
  notice: "Working, with a notice",
  maintenance: "Under maintenance",
  degraded: "Having problems",
  outage: "Down",
  unknown: "Unknown",
};

/** Dot colour per level. Unknown is grey, never green. */
export const LEVEL_DOT: Record<Level, string> = {
  ok: "bg-emerald-400",
  notice: "bg-sky-400",
  maintenance: "bg-amber-400",
  degraded: "bg-orange-400",
  outage: "bg-rose-500",
  unknown: "bg-zinc-500",
};
