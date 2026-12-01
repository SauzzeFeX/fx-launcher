import { create } from "zustand";
import { DEFAULT_APPEARANCE } from "./theme";
import { DEFAULT_DOCK } from "../dock/paper";
import { api, errorText, type AppSettings, type Candidate, type Item, type ItemInfo, type HealthReport, type LaunchStateName, type PerfLive } from "./api";
// Search finds features
import type { FindId } from "./features";

export type DiscoveryTab = "new" | "ignored";
export type PcTab = "health" | "sessions" | "changes" | "network" | "boost" | "servers";

// Search finds features: the Debloat and Free up space tabs, kept here like pcTab so search can open them.
export type DebloatTab = "settings" | "startup" | "apps" | "skip";
export type SpaceTab = "clean" | "map" | "games";

export type View = "all" | "games" | "apps" | "favorites" | "recent" | "settings" | "appearance" | `module:${string}`;

export interface Toast {
  id: number;
  text: string;
  tone: "info" | "success" | "error";
  action?: { label: string; run: () => void };
}

export interface AppUpdateState {
  kind: "idle" | "uptodate" | "available" | "downloading" | "error";
  version?: string;
  /** Download progress, 0-100; null while the size is unknown. */
  percent?: number | null;
}

interface MenuState {
  item: Item;
  x: number;
  y: number;
}

interface State {
  appName: string;
  items: Item[];
  settings: AppSettings;
  windowEffect: "mica" | "acrylic" | "none";
  view: View;
  launch: Record<number, LaunchStateName>;
  ambient: string | null;

  discovered: Candidate[];
  discoveryOpen: boolean;
  discoverySource: "auto" | "folder";
  /** Which tab the review modal opens on. */
  discoveryTab: DiscoveryTab;
  scanning: boolean;
  hasNewDiscoveries: boolean;

  /** The search dropdown under the toolbar (Ctrl+K). */
  paletteOpen: boolean;
  /** The item the library reel shows; search and the running bar set it too. */
  selected: number | null;
  /** An item search asked the library to show and focus; the library clears it. */
  reveal: number | null;
  menu: MenuState | null;
  artworkFor: Item | null;
  profileFor: Item | null;
  /** The app the category dialog is open for. */
  categoryFor: Item | null;
  toasts: Toast[];
  /** The running bottleneck check, if any. */
  perfLive: PerfLive | null;
  /** Bumped when a check finishes so the reports list reloads. */
  perfVersion: number;
  /** Why the last background measurement was skipped; cleared by the next one kept. */
  perfSkip: { message: string; at: number } | null;
  /** Report to open when the Health page shows. */
  perfOpen: number | null;
  /** A finished check's report, shown as a card in the corner until dismissed. */
  sessionCard: number | null;
  /** The PC page's tab (null until one is picked) and last health check, kept when you leave the page. */
  pcTab: PcTab | null;
  healthReport: HealthReport | null;
  /** Set by search: the PC page runs "Check my PC" once when it sees this. */
  pcCheckNow: boolean;
  /** "Check my PC" is running (kept here so leaving and coming back can't start a second one). */
  healthScanning: boolean;
  /** Versions and pending updates per item id. */
  info: Record<number, ItemInfo>;
  /** Game-version popover anchored at a point. */
  versionMenu: MenuState | null;
  /** Asked before starting a game that has an update waiting. */
  updatePrompt: Item | null;
  /** FX Launcher's own update, for the title-bar chip (appUpdate.ts). */
  appUpdate: AppUpdateState;
  // Search finds features
  debloatTab: DebloatTab;
  spaceTab: SpaceTab;
  /** A setting or tool search asked to show; useJump (src/lib/jump.ts) scrolls to it and clears it. `n` makes a repeat pick fire again. */
  jump: { id: FindId; n: number } | null;

  set: (p: Partial<State>) => void;
  upsertItem: (item: Item) => void;
  upsertItems: (items: Item[]) => void;
  removeLocal: (id: number) => void;
  toast: (text: string, tone?: Toast["tone"], action?: Toast["action"]) => void;
  dismissToast: (id: number) => void;
  saveSettings: (patch: Partial<AppSettings>) => Promise<void>;
  updateItem: (id: number, patch: Parameters<typeof api.updateItem>[1]) => Promise<void>;
  runScan: (opts?: { auto?: boolean; open?: boolean; tab?: DiscoveryTab }) => Promise<void>;
  openDiscovery: (cands: Candidate[], source: "auto" | "folder") => void;
}

export const DEFAULT_SETTINGS: AppSettings = {
  autoScanOnStartup: true,
  minimizeToTray: false,
  reducedMotion: false,
  steamgriddbKey: "",
  firstRunDone: false,
  theme: "aurora",
  appearance: DEFAULT_APPEARANCE,
  checkForUpdates: true,
  dock: DEFAULT_DOCK,
  measureGames: false,
};

let toastId = 1;

export const useStore = create<State>((set, get) => ({
  appName: "",
  items: [],
  settings: DEFAULT_SETTINGS,
  windowEffect: "none",
  view: "all",
  launch: {},
  ambient: null,

  discovered: [],
  discoveryOpen: false,
  discoverySource: "auto",
  discoveryTab: "new",
  scanning: false,
  hasNewDiscoveries: false,

  paletteOpen: false,
  selected: null,
  reveal: null,
  menu: null,
  artworkFor: null,
  profileFor: null,
  categoryFor: null,
  toasts: [],
  perfLive: null,
  perfVersion: 0,
  perfSkip: null,
  perfOpen: null,
  sessionCard: null,
  pcTab: null,
  healthReport: null,
  pcCheckNow: false,
  healthScanning: false,
  info: {},
  versionMenu: null,
  updatePrompt: null,
  appUpdate: { kind: "idle" },
  // Search finds features
  debloatTab: "settings",
  spaceTab: "clean",
  jump: null,

  set: (p) => set(p),

  upsertItem: (item) =>
    set((s) => {
      const idx = s.items.findIndex((i) => i.id === item.id);
      if (idx === -1) return { items: [...s.items, item] };
      const items = s.items.slice();
      items[idx] = item;
      return { items };
    }),

  upsertItems: (items) => items.forEach((i) => get().upsertItem(i)),

  removeLocal: (id) => set((s) => ({ items: s.items.filter((i) => i.id !== id) })),

  toast: (text, tone = "info", action) => {
    const id = toastId++;
    set((s) => ({ toasts: [...s.toasts, { id, text, tone, action }].slice(-4) }));
    // Errors and toasts with a button stay long enough to read and reach.
    setTimeout(() => get().dismissToast(id), action || tone === "error" ? 9000 : 4500);
  },

  dismissToast: (id) => set((s) => ({ toasts: s.toasts.filter((t) => t.id !== id) })),

  saveSettings: async (patch) => {
    const next = { ...get().settings, ...patch };
    set({ settings: next });
    try {
      set({ settings: await api.saveSettings(next) });
    } catch (e) {
      get().toast(`Couldn't save settings: ${errorText(e)}`, "error");
    }
  },

  updateItem: async (id, patch) => {
    try {
      get().upsertItem(await api.updateItem(id, patch));
    } catch (e) {
      get().toast(errorText(e), "error");
    }
  },

  runScan: async ({ auto = false, open = !auto, tab = "new" } = {}) => {
    if (get().scanning) return;
    set({ scanning: true });
    try {
      const found = await api.scanPc();
      const fresh = found.filter((c) => !c.ignored).length;
      const ignored = found.length - fresh;
      set({ discovered: found, discoverySource: "auto", hasNewDiscoveries: fresh > 0 });
      const review = (t: DiscoveryTab) => ({ label: "Review", run: () => set({ discoveryOpen: true, discoveryTab: t }) });
      const ign = `${ignored} ignored item${ignored === 1 ? "" : "s"}`;
      if (tab === "ignored") {
        if (ignored) set({ discoveryOpen: true, discoveryTab: "ignored" });
        else get().toast("Nothing is on the ignore list.", "info");
      } else if (fresh === 0) {
        if (!auto) get().toast(ignored ? `No new games or apps found. You have ${ign}.` : "No new games or apps found.", "info", ignored ? review("ignored") : undefined);
      } else if (open) {
        set({ discoveryOpen: true, discoveryTab: "new" });
      } else {
        get().toast(`Found ${fresh} new item${fresh === 1 ? "" : "s"} on this PC.`, "info", review("new"));
      }
    } catch (e) {
      get().toast(`Scan failed: ${errorText(e)}`, "error");
    } finally {
      set({ scanning: false });
    }
  },

  openDiscovery: (cands, source) =>
    set({ discovered: cands, discoverySource: source, discoveryOpen: true, discoveryTab: cands.some((c) => !c.ignored) ? "new" : "ignored" }),
}));
