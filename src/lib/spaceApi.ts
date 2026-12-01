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

export const spaceApi = {
  measure: () => invoke<SpaceReport>("space_measure"),
  clean: (ids: string[]) => invoke<SpaceOutcome[]>("space_clean", { ids }),
  scanStart: (drive: string) => invoke<number>("space_scan_start", { drive }),
  scanCancel: () => invoke<void>("space_scan_cancel"),
  scanStatus: () => invoke<SpaceScan>("space_scan_status"),
  layout: (id: number, node: number, w: number, h: number) => invoke<SpaceMapView>("space_layout", { id, node, w, h }),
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
