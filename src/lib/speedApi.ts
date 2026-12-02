// Typed wrappers around the speed test and "Your connection" commands in
// src-tauri/src/modules/speedtest/cmds.rs (types from speedtest/mod.rs,
// speedtest/math.rs and netinfo.rs).
import { invoke } from "@tauri-apps/api/core";

export type SpeedMode = "standard" | "light";
export type LinkKind = "cable" | "wifi" | "vpn" | "other";
/** prepare: looking up and connecting; down1 / down6: download on 1 / 6 connections; up: upload on 4. */
export type SpeedPhase = "prepare" | "ping" | "down1" | "down6" | "up";
/** stable: three 1 s windows agreed; time: the 12 s limit; cap: the mode's data ran out ("at least"). */
export type SpeedEnded = "stable" | "time" | "cap";

/** The adapter internet traffic leaves through. Never holds a network name. */
export interface LinkInfo {
  kind: LinkKind;
  /** The adapter's model. Shown, never stored. */
  adapter: string | null;
  /** What Windows calls it, such as "Ethernet 2". Shown, never stored. */
  alias: string | null;
  /** Link speed the adapter reports, Mbps. */
  downMbps: number | null;
  upMbps: number | null;
  /** Packet size, bytes. */
  mtu: number | null;
  /** dBm, on Wi-Fi. */
  wifiSignal: number | null;
}

/** Ping times in ms, server processing time taken off. */
export interface PingStats {
  n: number;
  min: number;
  p50: number;
  p90: number;
  p95: number;
  p99: number;
  max: number;
  mean: number;
  /** Average change from one ping to the next. */
  jitter: number;
}

/** One phase's result. Mbps throughout; MB/s is Mbps / 8. */
export interface Throughput {
  conns: number;
  /** The result: the mean over the counted span. */
  mbps: number;
  /** Each connection over the counted span. */
  perConn: number[];
  /** Counted over the whole phase, warm-up included. */
  bytes: number;
  seconds: number;
  /** The counted span, seconds into the phase. */
  fromS: number;
  toS: number;
  warmupS: number;
  /** true: "steady"; false: "varied ±spreadPct%". */
  steady: boolean;
  spreadPct: number;
  ended: SpeedEnded;
  /** The data cap ended the phase: show "at least". */
  atLeast: boolean;
  /** Percentiles of the 100 ms samples in the counted span. */
  p10: number;
  p50: number;
  p90: number;
  perSecond: number[];
  /** Every 100 ms sample, warm-up included. */
  samples: number[];
  /** What the adapter moved in this direction, all programs together. */
  ifBytes: number | null;
  /** Other programs' traffic during the phase (0 when it's within the guess for headers). */
  otherMbps: number | null;
  /** Ping while this phase's data moved. */
  loaded: PingStats | null;
}

/** A finished test, as stored and exported. */
export interface SpeedResult {
  v: 1;
  mode: SpeedMode;
  /** Unix seconds. */
  at: number;
  /** Local hour, 0-23. */
  hour: number;
  link: LinkKind;
  linkMbps: number | null;
  wifiSignal: number | null;
  /** "Cloudflare" */
  server: string;
  /** The server's three-letter site code. */
  site: string | null;
  dnsMs: number | null;
  connectMs: number | null;
  idle: PingStats;
  /** Busy-line lag: extra ping (medians) while downloading on 6 connections / uploading. */
  lagDown: number | null;
  lagUp: number | null;
  /** Lag high enough that the SQM / Smart Queue hint shows. */
  sqmHint: boolean;
  down1: Throughput;
  /** null when the server refused this part, or an earlier one. */
  down6: Throughput | null;
  up: Throughput | null;
  bytesTotal: number;
  secondsTotal: number;
  /** Why the run ended before every part was measured; null for a whole run. */
  cutShort: string | null;
}

/** A running test, about 10 times a second. */
export interface SpeedLive {
  id: number;
  mode: SpeedMode;
  phase: SpeedPhase;
  /** The whole run, 0-100. */
  progress: number;
  phaseS: number;
  /** All connections over the last second. */
  mbps: number;
  /** Each connection over the last second. */
  lanes: number[];
  /** This phase's 100 ms samples so far. */
  samples: number[];
  /** The first this many seconds of a phase aren't counted. */
  warmupS: number;
  idlePings: number[];
  pingCount: number;
  idleMs: number | null;
  /** Pings while this phase's data moves. */
  loadedPings: number[];
  bytesUsed: number;
  bytesPlanned: number;
  link: LinkKind | null;
  site: string | null;
  down1Mbps: number | null;
  down6Mbps: number | null;
}

/** Where the test stands; also the `speed-progress` event. */
export type SpeedStatus =
  | { state: "idle" }
  | ({ state: "running" } & SpeedLive)
  /** runId is null when saving failed; the result still shows. */
  | { state: "done"; id: number; runId: number | null; result: SpeedResult }
  /** Stopped, refused or failed; nothing was saved. `why` is ready to show. */
  | { state: "stopped"; id: number; why: string };

export interface SpeedPreflight {
  /** null: no route to the internet. */
  link: LinkInfo | null;
  /** Windows' metered setting; null when it doesn't say. */
  metered: boolean | null;
  gameRunning: boolean;
  cooldownS: number;
  canStart: boolean;
  /** Ready to show when canStart is false. */
  whyNot: string | null;
  /** Light on a metered connection. */
  suggested: SpeedMode;
  /** The most each mode uses, bytes. */
  modes: { mode: SpeedMode; bytes: number }[];
}

export interface SpeedPattern {
  kind: "evening" | "wifi";
  text: string;
}

export interface SpeedHistory {
  /** Newest first. */
  runs: { id: number; result: SpeedResult }[];
  patterns: SpeedPattern[];
  /** How many results FX keeps. */
  keep: number;
}

// ---------- Your connection (src-tauri/src/netinfo.rs) ----------

export interface Connection {
  link: LinkInfo | null;
  /** The router's address on this network. */
  gateway: string | null;
  /** label: "Your router", "Cloudflare", "Google", "Quad9", "OpenDNS", "AdGuard", "Control D",
   *  "CleanBrowsing", "On your network", or "Not a public one FX knows; often your provider's". */
  dns: { address: string; label: string }[];
  /** The adapter has a global IPv6 address; `connectionPublic` says whether it works. */
  ipv6: boolean;
  /** Always null: show "band unknown". */
  wifiBand: string | null;
}

/** On click. Show only; never store. */
export interface PublicInfo {
  ipv4: string | null;
  ipv6: string | null;
  country: string | null;
  provider: string | null;
  asn: number | null;
  city: string | null;
  site: string | null;
  /** false: only the address and country could be read. */
  full: boolean;
}

/** home: your network; shared: the provider's 100.64/10 range (CGNAT); silent: no answer. */
export type HopKind = "home" | "shared" | "internet" | "silent";

/** On click. Hop addresses beyond the router are never returned. */
export interface ConnectionTimes {
  dnsMs: number | null;
  router: string | null;
  routerMs: number | null;
  /** The first router out on the internet, usually the provider's. */
  providerMs: number | null;
  hops: { ttl: number; kind: HopKind; ms: number | null }[];
  /** The provider shares one public address between customers. */
  cgnat: boolean;
}

export const SPEED_PROGRESS_EVENT = "speed-progress";

export const speedApi = {
  preflight: () => invoke<SpeedPreflight>("speed_preflight"),
  /** Resolves with the run's id; progress and the end come as `speed-progress` events. */
  start: (mode: SpeedMode) => invoke<number>("speed_start", { mode }),
  stop: () => invoke<void>("speed_stop"),
  status: () => invoke<SpeedStatus>("speed_status"),
  history: () => invoke<SpeedHistory>("speed_history"),
  remove: (id: number) => invoke<void>("speed_delete", { id }),
  /** One result, or all of them without an id. Resolves with the file name, or null when cancelled. */
  exportJson: (id?: number) => invoke<string | null>("speed_export", { id: id ?? null }),
  connection: () => invoke<Connection>("connection_info"),
  connectionPublic: () => invoke<PublicInfo>("connection_public"),
  connectionTimes: () => invoke<ConnectionTimes>("connection_times"),
};
