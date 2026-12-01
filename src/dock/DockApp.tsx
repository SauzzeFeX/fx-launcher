// Root of the dock window (label "dock"). It feeds the Origami scene with
// settings, games and telemetry, and turns its callbacks into backend calls.
// Launching goes through the main window ("tray-launch"), which already
// handles update prompts, launch hooks and error toasts.
import { useEffect, useRef } from "react";
import { emit, listen } from "@tauri-apps/api/event";
import { api, fileUrl, type AppSettings, type Item, type LaunchEvent, type WorkArea } from "../lib/api";
import { applyTheme } from "../lib/theme";
import { formatPlaytime, formatRelative } from "../lib/format";
import { DEFAULT_SETTINGS } from "../lib/store";
import { createDock, type Dock, type DockGame } from "./engine";
import { applyPaper, dockSettings, paperFor } from "./paper";
import "./dock.css";

declare global {
  interface Window {
    /** Set by the dev gallery: no self-check; `lite` shoots the plain look on purpose. */
    __fxDockGallery?: { lite: boolean };
  }
}

/** The dock found itself slow once; it stays plain from then on. */
const LITE_KEY = "fx-dock-lite";
function savedLite(): boolean {
  try {
    return localStorage.getItem(LITE_KEY) === "1";
  } catch {
    return false;
  }
}

function pickGames(items: Item[], running: Set<number>, count: number, source: "recent" | "favorites"): DockGame[] {
  const visible = items.filter((i) => !i.hidden);
  const recent = [...visible].sort((a, b) => (b.lastPlayed ?? 0) - (a.lastPlayed ?? 0) || b.addedAt - a.addedAt);
  const ordered = source === "favorites" ? [...recent.filter((i) => i.favorite), ...recent.filter((i) => !i.favorite)] : recent;
  return ordered.slice(0, count).map((i) => {
    const play = formatPlaytime(i.totalPlaytimeSeconds);
    return {
      id: i.id,
      name: i.name,
      meta: running.has(i.id) ? "running now" : [i.lastPlayed ? formatRelative(i.lastPlayed) : "never played", play].filter(Boolean).join(" · "),
      art: fileUrl(i.artworkPath),
      running: running.has(i.id),
    };
  });
}

export default function DockApp() {
  const host = useRef<HTMLDivElement>(null);

  useEffect(() => {
    document.documentElement.classList.add("dock-window");
    let settings: AppSettings = DEFAULT_SETTINGS;
    let items: Item[] = [];
    const running = new Set<number>();
    let area: WorkArea | null = null;
    let teleTimer = 0;
    let alive = true;
    const motionQuery = matchMedia("(prefers-reduced-motion: reduce)");

    const dock: Dock = createDock(host.current!, {
      async place(r) {
        if (!area) return;
        if (!r) return api.dockPlace(0, 0, 0, 0);
        const s = area.scale;
        await api.dockPlace(Math.round(area.x + r.x * s), Math.round(area.y + r.y * s), Math.max(1, Math.round(r.w * s)), Math.max(1, Math.round(r.h * s)));
      },
      launch: (id) => void emit("tray-launch", id),
      action: (a) => void emit("dock-nav", a === "library" ? "all" : a === "pc" ? "module:optimizer" : "settings"),
      patch: (p) => void api.dockPatch(p).catch((e) => console.warn("dock patch", e)),
      focus: (on) => void api.dockFocus(on).catch(() => {}),
      slow: window.__fxDockGallery
        ? undefined
        : () => {
            try {
              localStorage.setItem(LITE_KEY, "1");
            } catch {
              // Still plain for this run.
            }
            dock.setLite(true);
          },
      teleVisible(v) {
        clearInterval(teleTimer);
        if (!v) return;
        const tick = () => api.telemetry().then((t) => alive && dock.setTele({ ...t, now: nowPlaying(t.game) })).catch(() => {});
        tick();
        teleTimer = window.setInterval(tick, 1000);
      },
    });

    dock.setLite(window.__fxDockGallery ? window.__fxDockGallery.lite : savedLite());

    const nowPlaying = (perfGame: string | null) => {
      const r = items.find((i) => running.has(i.id));
      return r?.name ?? perfGame ?? "Desktop";
    };
    const refreshGames = () => {
      const d = dockSettings(settings);
      dock.setGames(pickGames(items, running, d.games, d.source));
    };
    const applySettings = () => {
      const d = dockSettings(settings);
      applyTheme(settings, "none");
      applyPaper(document.documentElement, paperFor(settings));
      dock.setConfig({
        edge: d.edge,
        pos: d.pos,
        pinned: d.pinned,
        minimal: d.minimal,
        size: d.size / 100,
        sounds: d.sounds,
        reduced: settings.reducedMotion || motionQuery.matches,
        inGame: d.hideInGame && running.size > 0,
        gameRunning: running.size > 0,
      });
      dock.repaint();
      refreshGames();
    };
    const loadArea = async () => {
      const a = await api.dockMonitor().catch(() => null);
      if (!a || !alive) return;
      const changed = !area || a.x !== area.x || a.y !== area.y || a.w !== area.w || a.h !== area.h || a.scale !== area.scale;
      area = a;
      if (changed) dock.setArea(a.w / a.scale, a.h / a.scale);
    };

    const unlisten = [
      listen<AppSettings>("settings-changed", async ({ payload }) => {
        const monitorChanged = dockSettings(payload).monitor !== dockSettings(settings).monitor;
        settings = payload;
        if (monitorChanged) await loadArea();
        applySettings();
      }),
      listen("dock-toggle", async () => {
        await loadArea();
        dock.toggle();
      }),
      listen<Item>("item-updated", ({ payload }) => {
        const i = items.findIndex((x) => x.id === payload.id);
        items = i >= 0 ? items.map((x) => (x.id === payload.id ? payload : x)) : [...items, payload];
        refreshGames();
      }),
      listen<LaunchEvent>("launch-state", ({ payload }) => {
        if (payload.state === "running") running.add(payload.id);
        else if (payload.state === "exited" || payload.state === "error" || payload.state === "untracked") running.delete(payload.id);
        else return;
        applySettings();
      }),
      // Items added/removed in the library.
      listen("artwork-jobs-done", () => api.getItems().then((x) => ((items = x), refreshGames()))),
    ];
    const onMotion = () => applySettings();
    motionQuery.addEventListener("change", onMotion);
    // Displays can change, and games can be added or removed in the library.
    const areaTimer = window.setInterval(() => {
      void loadArea();
      api.getItems().then((x) => alive && ((items = x), refreshGames())).catch(() => {});
    }, 15000);

    (async () => {
      const [s, its, run] = await Promise.all([api.getSettings(), api.getItems(), api.runningItems().catch(() => [])]);
      if (!alive) return;
      settings = s;
      items = its;
      run.forEach((id) => running.add(id));
      await loadArea();
      applySettings();
    })().catch((e) => console.error("dock init", e));

    return () => {
      alive = false;
      clearInterval(teleTimer);
      clearInterval(areaTimer);
      motionQuery.removeEventListener("change", onMotion);
      unlisten.forEach((p) => p.then((f) => f()));
      dock.destroy();
    };
  }, []);

  return <div ref={host} />;
}
