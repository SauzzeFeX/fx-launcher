// Typed wrappers around the Debloat commands in src-tauri/src/modules/debloat/cmds.rs.
import { invoke } from "@tauri-apps/api/core";

export type DebloatGroup = "ads" | "privacy" | "ai" | "background";

export interface DebloatItem {
  id: string;
  group: DebloatGroup;
  title: string;
  what: string;
  notice: string;
  breaks: string | null;
  note: string | null;
  /** Windows asks for permission before this changes. */
  admin: boolean;
  /** Undo gives back exactly what was there. */
  lossless: boolean;
  /** A policy Windows Home may ignore. */
  homePolicy: boolean;
  /** "windows" = as Windows ships it; "done" = off; "partial"; "missing" = not on this PC. */
  state: "windows" | "done" | "partial" | "missing";
  byFx: boolean;
  /** FX turned it off, something turned it back on. */
  drift: boolean;
  updatedSince: boolean;
}

export interface StartupEntry {
  loc: "u-run" | "u-folder" | "m-run" | "m-run32";
  name: string;
  command: string;
  enabled: boolean;
  admin: boolean;
  applyId: string;
  undoId: string | null;
}

export interface Myth {
  title: string;
  why: string;
}

export interface DebloatScan {
  windows: { build: number; ubr: number; edition: string; version: string };
  windowsName: string;
  items: DebloatItem[];
  startup: StartupEntry[];
  newSuggestions: number;
  restorePoints: boolean;
  /** Whole-PC changes are allowed: FX is installed for all users. */
  adminOk: boolean;
  /** Saved lists FX can't read: changes stop until the user starts fresh. */
  unreadableLists: ("undo" | "apps")[];
  myths: Myth[];
}

export interface BatchResult {
  done: string[];
  already: string[];
  failed: { id: string; error: string }[];
  restorePoint: string | null;
}

export interface DebloatApp {
  name: string;
  label: string;
  note: string | null;
  caution: boolean;
  installed: boolean;
  removedByFx: boolean;
  /** Windows still has a copy, so putting it back works without the Store. */
  copyOnPc: boolean;
}

export const debloatApi = {
  scan: () => invoke<DebloatScan>("debloat_scan"),
  apply: (ids: string[]) => invoke<BatchResult>("debloat_apply", { ids }),
  undo: (ids: string[]) => invoke<BatchResult>("debloat_undo", { ids }),
  apps: () => invoke<DebloatApp[]>("debloat_apps"),
  removeApps: (names: string[]) => invoke<BatchResult>("debloat_remove_apps", { names }),
  reinstallApp: (name: string) => invoke<void>("debloat_reinstall_app", { name }),
  openStore: (name: string) => invoke<void>("debloat_open_store", { name }),
  startFresh: () => invoke<void>("debloat_start_fresh"),
};
