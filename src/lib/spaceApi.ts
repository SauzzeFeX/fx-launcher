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

export const spaceApi = {
  measure: () => invoke<SpaceReport>("space_measure"),
  clean: (ids: string[]) => invoke<SpaceOutcome[]>("space_clean", { ids }),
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
