// Typed wrappers around the game status commands in src-tauri/src/status/cmds.rs.
import { invoke } from "@tauri-apps/api/core";

export type Level = "ok" | "notice" | "maintenance" | "degraded" | "outage" | "unknown";

export interface Part {
  name: string;
  level: Level;
}

export interface StatusRow {
  key: string;
  title: string;
  level: Level;
  summary: string;
  parts: Part[];
  notes: string[];
  /** Who said so, e.g. "Epic Games status page". */
  source: string;
  /** Read from a feed the company doesn't document. */
  unofficial: boolean;
  /** Measured from this PC, not said by the company. */
  fromPc: boolean;
  link: string | null;
  checkedAt: number | null;
  /** The last check failed; the rest is the last known state. */
  error: string | null;
}

export interface Choice {
  id: string;
  label: string;
}

export interface RegionPick {
  game: string;
  value: string | null;
  choices: Choice[];
}

export interface ItemRef {
  id: number;
  name: string;
  favorite: boolean;
}

export interface GameRow {
  row: StatusRow;
  items: ItemRef[];
  region: RegionPick | null;
}

export interface Dot {
  itemId: number;
  level: Level;
  title: string;
  summary: string;
  checkedAt: number | null;
  unofficial: boolean;
  fromPc: boolean;
}

export interface BnetInfo {
  hasKey: boolean;
  /** Shortened; the secret is never sent here. */
  clientId: string | null;
  region: string;
  regions: Choice[];
  flavors: Choice[];
  /** WoW editions found in the library (product codes). */
  installed: string[];
}

export interface Overview {
  enabled: boolean;
  paused: string | null;
  games: GameRow[];
  dots: Dot[];
  realms: StatusRow[];
  bnet: BnetInfo;
}

export interface Realm {
  id: number;
  name: string;
  level: Level;
  status: string;
  population: string | null;
  queue: boolean | null;
}

export interface RealmList {
  region: string;
  flavor: string;
  checkedAt: number;
  realms: Realm[];
}

export interface Alert {
  key: string;
  text: string;
  /** "success" = better, "error" = worse. */
  tone: "success" | "error";
}

/** Pages the Servers tab may open (the same list as cmds.rs LINKS). */
export const LINKS = {
  portal: "https://develop.battle.net/access/clients",
  account: "https://account.battle.net/creation/",
  authenticator: "https://support.blizzard.com/en/article/24520",
  terms: "https://www.blizzard.com/en-us/legal/a2989b50-5f16-43b1-abec-2ae17cc09dd6/blizzard-developer-api-terms-of-use",
} as const;

export const statusApi = {
  overview: () => invoke<Overview>("status_overview"),
  setEnabled: (on: boolean) => invoke<Overview>("status_set_enabled", { on }),
  setWatching: (open: boolean) => invoke<void>("status_set_watching", { open }),
  setRegion: (game: string, region: string) => invoke<Overview>("status_set_region", { game, region }),
  realms: (region: string, flavor: string) => invoke<RealmList>("status_realms", { region, flavor }),
  starRealm: (region: string, flavor: string, id: number, name: string, on: boolean) =>
    invoke<Overview>("status_star_realm", { region, flavor, id, name, on }),
  /** With nulls, tests the saved key. */
  bnetTest: (clientId: string | null, secret: string | null, region: string) => invoke<string>("status_bnet_test", { clientId, secret, region }),
  bnetRemove: () => invoke<Overview>("status_bnet_remove"),
  openLink: (target: string) => invoke<void>("status_open_link", { target }),
};
