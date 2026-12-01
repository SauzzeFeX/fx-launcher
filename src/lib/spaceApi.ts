// Typed wrappers around the "Free up space" commands in src-tauri/src/modules/space/cmds.rs.
import { invoke } from "@tauri-apps/api/core";

export interface SpaceDrive {
  /** "C:" */
  mount: string;
  total: number;
  free: number;
}

export interface SpaceTarget {
  id: string;
  title: string;
  what: string;
  /** What the user notices afterwards. */
  after: string;
  /** Windows or an app makes it again by itself. */
  rebuilt: boolean;
  /** Picked by "Pick the safe ones". */
  preselect: boolean;
  /** Has a real downside: shown in amber, never picked for the user. */
  caution: boolean;
  bytes: number;
  files: number;
  /** Why it can't be cleaned right now, in plain words. */
  blocked: string | null;
}

export interface SpaceReport {
  drives: SpaceDrive[];
  targets: SpaceTarget[];
}

export interface SpaceOutcome {
  id: string;
  title: string;
  ok: boolean;
  bytes: number;
  files: number;
  /** Files in use that were left. */
  left: number;
  message: string;
}

// ---------- disk map (src-tauri/src/modules/space/map.rs) ----------

export type SpaceCat = "games" | "launchers" | "apps" | "yours" | "videos" | "cleanable" | "windows" | "other";
export type SpaceBlockKind = "folder" | "file" | "game" | "more" | "unseen";

export interface SpaceBlock {
  /** The folder to zoom into or describe; null for merged and unseen blocks. */
  id: number | null;
  name: string;
  bytes: number;
  /** In the units of the view's `w` and `h`. */
  x: number;
  y: number;
  w: number;
  h: number;
  /** 1: a block of its own; 2: inside a depth-1 folder. */
  depth: number;
  cat: SpaceCat;
  kind: SpaceBlockKind;
  hint: string | null;
  /** Has blocks of its own to zoom into. */
  zoom: boolean;
  /** Windows wouldn't list (part of) it. */
  denied: boolean;
  /** How many items a "more" block stands for. */
  count: number;
}

export interface SpaceMapView {
  id: number;
  node: number;
  w: number;
  h: number;
  /** From the drive down to `node`. */
  crumbs: { id: number; name: string }[];
  bytes: number;
  blocks: SpaceBlock[];
}

/** Where the map stands; also the `space-scan` event. Never holds a path. */
export type SpaceScan =
  | { state: "idle" }
  | { state: "scanning"; id: number; drive: string; folders: number; bytes: number }
  | { state: "ready"; id: number; drive: string; used: number; scanned: number; cloud: number }
  | { state: "stopped"; id: number; drive: string; why: string };

export const SPACE_SCAN_EVENT = "space-scan";

// ---------- games (src-tauri/src/modules/space/games.rs) ----------

/** Where a game's size came from. "xbox": Windows shows it in Settings. */
export type GameSizeFrom = "steam" | "epic" | "windows" | "folder" | "xbox" | "unknown";
/** What FX opens to uninstall: Steam's own prompt, the Epic launcher, or Windows' Installed apps. */
export type GameVia = "steam" | "epic" | "settings";

export interface GameRow {
  /** "steam:<appid>" or "item:<id>"; the only thing sent back. */
  id: string;
  name: string;
  store: string;
  bytes: number | null;
  sizeFrom: GameSizeFrom;
  /** Some folders couldn't be listed: the size is "at least". */
  partial: boolean;
  /** Unix seconds; null when nobody recorded it. */
  lastPlayed: number | null;
  /** The date is from games started from FX. */
  playedViaFx: boolean;
  running: boolean;
  via: GameVia;
}

// ---------- admin items (src-tauri/src/modules/space/admin.rs) ----------

export interface SpaceAdminItem {
  id: string;
  title: string;
  what: string;
  after: string;
  bytes: number | null;
  /** Why there's no size, when there isn't one. */
  unseen: string | null;
  /** A setting with a one-click way back (hibernation). */
  undo: boolean;
}

export interface SpaceAdminReport {
  adminOk: boolean;
  /** Why every item is locked, when FX isn't installed for all users. */
  blocked: string | null;
  items: SpaceAdminItem[];
}

export interface SpaceAdminOutcome {
  id: string;
  title: string;
  ok: boolean;
  message: string;
}

export interface SpaceAdminRun {
  /** Free space on the Windows drive before and after. */
  before: number | null;
  after: number | null;
  items: SpaceAdminOutcome[];
  stillRunning: boolean;
}

export const spaceApi = {
  measure: () => invoke<SpaceReport>("space_measure"),
  clean: (ids: string[]) => invoke<SpaceOutcome[]>("space_clean", { ids }),
  scanStart: (drive: string) => invoke<number>("space_scan_start", { drive }),
  scanCancel: () => invoke<void>("space_scan_cancel"),
  scanStatus: () => invoke<SpaceScan>("space_scan_status"),
  layout: (id: number, node: number, w: number, h: number) => invoke<SpaceMapView>("space_layout", { id, node, w, h }),
  games: () => invoke<GameRow[]>("space_games"),
  gameUninstall: (id: string) => invoke<void>("space_game_uninstall", { id }),
  adminMeasure: () => invoke<SpaceAdminReport>("space_admin_measure"),
  adminRun: (ids: string[]) => invoke<SpaceAdminRun>("space_admin_run", { ids }),
};

const MB = 1024 ** 2;
const GB = 1024 ** 3;

/** Same wording as the Rust side's `size_text`. */
export function sizeText(bytes: number): string {
  if (bytes >= 100 * GB) return `${Math.round(bytes / GB)} GB`;
  if (bytes >= GB) return `${(bytes / GB).toFixed(1)} GB`;
  if (bytes >= MB) return `${Math.round(bytes / MB)} MB`;
  return bytes > 0 ? "less than 1 MB" : "0 MB";
}
