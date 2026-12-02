// Dev-only fixture data for the speed test and "Your connection" (gallery and
// web demo). Every number, address and name here is invented: addresses come
// from the documentation ranges (203.0.113.0/24, 2001:db8::/32), the provider
// from the private AS range.
import type {
  Connection,
  ConnectionTimes,
  PingStats,
  PublicInfo,
  SpeedHistory,
  SpeedPreflight,
  SpeedResult,
  SpeedStatus,
  Throughput,
} from "../lib/speedApi";

/** Same "now" as fixtures.ts. */
const NOW = 1798675200;
const H = 3600;
const D = 86400;

/** A repeatable wobble, so the graphs look alive without changing between loads. */
function wobble(i: number, size: number): number {
  return Math.sin(i * 1.7) * size + Math.sin(i * 0.37) * size * 0.6;
}

/** 100 ms samples: a 2 s ramp, then `mbps` with a little wobble. */
function samples(mbps: number, secs: number): number[] {
  return Array.from({ length: Math.round(secs * 10) }, (_, i) => {
    const t = (i + 1) / 10;
    const v = t < 2 ? (mbps * t) / 2 : mbps + wobble(i, mbps * 0.02);
    return Math.round(v * 10) / 10;
  });
}

function perSecond(s: number[]): number[] {
  const out: number[] = [];
  for (let i = 0; i + 10 <= s.length; i += 10) out.push(Math.round((s.slice(i, i + 10).reduce((a, b) => a + b, 0) / 10) * 10) / 10);
  return out;
}

function ping(p50: number, jitter: number, n = 20): PingStats {
  return {
    n,
    min: Math.round((p50 - jitter * 1.5) * 10) / 10,
    p50,
    p90: Math.round((p50 + jitter * 1.6) * 10) / 10,
    p95: Math.round((p50 + jitter * 2.1) * 10) / 10,
    p99: Math.round((p50 + jitter * 3.4) * 10) / 10,
    max: Math.round((p50 + jitter * 3.8) * 10) / 10,
    mean: Math.round((p50 + jitter * 0.3) * 10) / 10,
    jitter,
  };
}

function throughput(conns: number, mbps: number, secs: number, loaded: PingStats | null, other = 0): Throughput {
  const s = samples(mbps, secs);
  const bytes = Math.round(((mbps * 1e6) / 8) * (secs - 1));
  return {
    conns,
    mbps,
    perConn: Array.from({ length: conns }, (_, i) => Math.round((mbps / conns + wobble(i + 3, mbps * 0.01)) * 10) / 10),
    bytes,
    seconds: secs,
    fromS: secs - 3,
    toS: secs,
    warmupS: 2,
    steady: true,
    spreadPct: 2.4,
    ended: "stable",
    atLeast: false,
    p10: Math.round(mbps * 0.96 * 10) / 10,
    p50: mbps,
    p90: Math.round(mbps * 1.03 * 10) / 10,
    perSecond: perSecond(s),
    samples: s,
    ifBytes: Math.round(bytes * 1.045 + ((other * 1e6) / 8) * secs),
    otherMbps: other,
    loaded,
  };
}

/** A whole run: every part measured. */
type Whole = SpeedResult & { down6: Throughput; up: Throughput };

function result(at: number, hour: number, link: "cable" | "wifi", down: number, up: number, idle: number, lag: number): Whole {
  const idleStats = ping(idle, 1.2);
  const down6 = throughput(6, down, 8.1, ping(idle + lag, 6.5, 32), link === "cable" ? 12 : 0);
  const upT = throughput(4, up, 7.6, ping(idle + lag * 0.66, 5.2, 30));
  const down1 = throughput(1, Math.round(down * 0.34 * 10) / 10, 9.4, ping(idle + lag * 0.4, 3.1, 37));
  return {
    v: 1,
    mode: "standard",
    at,
    hour,
    link,
    linkMbps: link === "cable" ? 1000 : 866.7,
    wifiSignal: link === "wifi" ? -61 : null,
    server: "Cloudflare",
    site: "SEA",
    dnsMs: 9.1,
    connectMs: 11.4,
    idle: idleStats,
    minRttMs: null,
    lagDown: lag,
    lagUp: Math.round(lag * 0.66 * 10) / 10,
    sqmHint: lag >= 50,
    down1,
    down6,
    up: upT,
    bytesTotal: down1.bytes + down6.bytes + upT.bytes,
    secondsTotal: 31.2,
    cutShort: null,
  };
}

/** The mockup's run: 912 down, 38.4 up, 11 ms idle, +80 ms busy-line lag. */
export const SPEED_RESULT: SpeedResult = result(NOW - 2 * 60, 14, "cable", 912, 38.4, 11, 80);

export const SPEED_HISTORY: SpeedHistory = {
  runs: [
    { id: 9, result: SPEED_RESULT },
    { id: 8, result: result(NOW - 1 * D + 7 * H, 21, "cable", 640, 37.9, 12, 92) },
    { id: 7, result: result(NOW - 1 * D - 2 * H, 10, "wifi", 318, 31.2, 16, 138) },
    { id: 6, result: result(NOW - 2 * D + 6 * H, 20, "cable", 650, 38.1, 12, 88) },
    { id: 5, result: result(NOW - 2 * D - 3 * H, 9, "wifi", 324, 30.8, 17, 131) },
    { id: 4, result: result(NOW - 3 * D, 11, "cable", 922, 38.6, 11, 79) },
  ],
  patterns: [
    { kind: "evening", text: "Evenings run about 30% slower on this line (645 vs 917 Mbps in the daytime)." },
    { kind: "wifi", text: "Wi-Fi gets about 40% of cable speed here, with 1.6× the busy-line lag." },
  ],
  keep: 50,
};

export const SPEED_PREFLIGHT: SpeedPreflight = {
  server: "cloudflare",
  mlabConsent: false,
  link: { kind: "cable", adapter: "Ethernet controller (2.5 GbE)", alias: "Ethernet", downMbps: 1000, upMbps: 1000, mtu: 1500, wifiSignal: null },
  metered: false,
  gameRunning: false,
  cooldownS: 0,
  canStart: true,
  whyNot: null,
  suggested: "standard",
  modes: [
    { mode: "standard", bytes: 1_250_000_000 },
    { mode: "light", bytes: 145_000_000 },
  ],
};

const LIVE_SAMPLES = samples(905, 4.6);

/** Mid-way through the download on 6 connections. */
export const SPEED_RUNNING: SpeedStatus = {
  state: "running",
  id: 10,
  mode: "standard",
  server: "cloudflare",
  phase: "down6",
  progress: 46.5,
  phaseS: 4.6,
  mbps: 905.2,
  lanes: [151.2, 149.8, 152.6, 150.1, 148.9, 152.6],
  samples: LIVE_SAMPLES,
  warmupS: 2,
  idlePings: [11.2, 10.8, 11.6, 10.9, 12.1, 11.0, 10.7, 11.3, 11.9, 10.6, 11.1, 11.4, 10.9, 12.4, 11.0, 10.8, 11.2, 11.7, 10.9, 11.1],
  pingCount: 20,
  idleMs: 11.1,
  loadedPings: [64.2, 78.9, 88.1, 90.4, 91.7, 89.8, 92.3, 90.9, 93.1, 91.2, 90.4, 92.8, 89.9, 91.6, 90.7, 92.2, 91.4, 90.1],
  bytesUsed: 812_000_000,
  bytesPlanned: 1_250_000_000,
  link: "cable",
  site: "SEA",
  down1Mbps: 310.1,
  down6Mbps: null,
};

/**
 * A live download for `?sim=speed` (state=learning): what a fast line looks like
 * to the graph, in invented numbers. A ramp, a dip about every 0.4 s, a peak that
 * keeps rising past the dial's 1,000, and the 12 s phase starting over.
 */
export function simSpeed(tick: number): SpeedStatus {
  const n = tick % 121;
  const v = Array.from({ length: n }, (_, i) => {
    const ramp = Math.min(1, (i + 1) / 14);
    const rise = 1020 + i * 2.2 + 40 * Math.sin(i / 6);
    const dip = i % 4 === 3 ? 0.8 : 1;
    const wobble = ((i * 7919) % 13) - 6;
    return Math.round(ramp * rise * dip + wobble * 4);
  });
  const mbps = n ? v.slice(-10).reduce((a, b) => a + b, 0) / Math.min(10, n) : 0;
  return { ...(SPEED_RUNNING as Extract<SpeedStatus, { state: "running" }>), phase: "down6", phaseS: n / 10, samples: v, mbps: Math.round(mbps), progress: 35 + (30 * n) / 120 };
}

export const SPEED_DONE: SpeedStatus = { state: "done", id: 9, runId: 9, result: SPEED_RESULT };

export const SPEED_STOPPED: SpeedStatus = {
  state: "stopped",
  id: 10,
  why: "Cloudflare's test server said FX asked too often (code 429), so the test stopped. Nothing was saved. Try again later.",
  refusedBy: "cloudflare",
};

export const CONNECTION: Connection = {
  link: SPEED_PREFLIGHT.link,
  gateway: "192.168.1.1",
  dns: [
    { address: "1.1.1.1", label: "Cloudflare" },
    { address: "192.168.1.1", label: "Your router" },
  ],
  ipv6: true,
  wifiBand: null,
};

export const PUBLIC_INFO: PublicInfo = {
  ipv4: "203.0.113.47",
  ipv6: "2001:db8:4a::1c",
  country: "US",
  provider: "Northwind Fiber",
  asn: 64512,
  city: "Springfield",
  site: "SEA",
  full: true,
};

export const CONNECTION_TIMES: ConnectionTimes = {
  dnsMs: 9.1,
  router: "192.168.1.1",
  routerMs: 0.4,
  providerMs: 3.8,
  hops: [
    { ttl: 1, kind: "home", ms: 0.4 },
    { ttl: 2, kind: "internet", ms: 3.8 },
  ],
  cgnat: false,
};

// ---------- variants, so every way a result can read shows up somewhere ----------

const rough = result(NOW - 40 * 60, 21, "wifi", 186, 22.5, 24, 392);
/** Wi-Fi in the evening: a varied download, loaded pings that ran out at 3 s ("3 s or more"). */
export const SPEED_RESULT_ROUGH: SpeedResult = {
  ...rough,
  wifiSignal: -71,
  down6: {
    ...rough.down6,
    steady: false,
    spreadPct: 14.2,
    ended: "time",
    otherMbps: 3.4,
    loaded: { ...rough.down6.loaded!, p95: 3000, p99: 3000, max: 3000 },
  },
};

const fast = result(NOW - 3 * H, 15, "cable", 1480, 410, 6, 9);
/** Light mode on a fast line: its data ran out first ("at least"); little lag, so no SQM hint. */
export const SPEED_RESULT_CAPPED: SpeedResult = {
  ...fast,
  mode: "light",
  linkMbps: 2500,
  down6: { ...fast.down6, atLeast: true, ended: "cap", otherMbps: 0 },
  up: { ...fast.up, atLeast: true, ended: "cap" },
  bytesTotal: 144_000_000,
  secondsTotal: 9.8,
};

const cut = result(NOW - 20 * 60, 19, "cable", 905, 38, 11, 74);
/** The server refused the upload: the downloads are kept, the upload isn't measured. */
export const SPEED_RESULT_CUT: SpeedResult = {
  ...cut,
  up: null,
  lagUp: null,
  bytesTotal: cut.down1.bytes + cut.down6.bytes + 21_000_000,
  secondsTotal: 22.6,
  cutShort:
    "Cloudflare's test server said FX asked too often (code 429), so the test stopped early. What was measured before that is kept. Try again later.",
};

export const SPEED_DONE_CUT: SpeedStatus = { state: "done", id: 12, runId: 12, result: SPEED_RESULT_CUT };
export const SPEED_DONE_ROUGH: SpeedStatus = { state: "done", id: 11, runId: 11, result: SPEED_RESULT_ROUGH };

export const SPEED_HISTORY_EMPTY: SpeedHistory = { runs: [], patterns: [], keep: 50 };
export const SPEED_HISTORY_ROUGH: SpeedHistory = { ...SPEED_HISTORY, runs: [{ id: 11, result: SPEED_RESULT_ROUGH }, ...SPEED_HISTORY.runs] };
export const SPEED_HISTORY_CUT: SpeedHistory = { ...SPEED_HISTORY, runs: [{ id: 12, result: SPEED_RESULT_CUT }, ...SPEED_HISTORY.runs] };
export const SPEED_HISTORY_CAPPED: SpeedHistory = { ...SPEED_HISTORY, runs: [{ id: 10, result: SPEED_RESULT_CAPPED }, ...SPEED_HISTORY.runs] };

/** Windows says the connection is metered: Light comes first. */
export const SPEED_PREFLIGHT_METERED: SpeedPreflight = { ...SPEED_PREFLIGHT, metered: true, suggested: "light" };
export const SPEED_PREFLIGHT_COOLDOWN: SpeedPreflight = {
  ...SPEED_PREFLIGHT,
  cooldownS: 42,
  canStart: false,
  whyNot: "You can run another test on this server in 42 seconds, so it isn't asked too often.",
};
export const SPEED_PREFLIGHT_GAME: SpeedPreflight = {
  ...SPEED_PREFLIGHT,
  gameRunning: true,
  canStart: false,
  whyNot: "Close your game first: the speed test fills your line and would make the game lag.",
};

export const CONNECTION_WIFI: Connection = {
  link: { kind: "wifi", adapter: "Wi-Fi 6 adapter", alias: "Wi-Fi", downMbps: 866.7, upMbps: 866.7, mtu: 1500, wifiSignal: -71 },
  gateway: "192.168.0.1",
  dns: [
    { address: "192.168.0.1", label: "Your router" },
    { address: "198.51.100.53", label: "Not a public one FX knows; often your provider's" },
  ],
  ipv6: false,
  wifiBand: null,
};

/** The provider lookup failed: only the address and country. */
export const PUBLIC_INFO_PARTIAL: PublicInfo = { ipv4: "203.0.113.82", ipv6: null, country: "US", provider: null, asn: null, city: null, site: null, full: false };

/** Behind the provider's shared address range (CGNAT), with a hop that doesn't answer. */
export const CONNECTION_TIMES_CGNAT: ConnectionTimes = {
  dnsMs: 31.5,
  router: "192.168.0.1",
  routerMs: 3.2,
  providerMs: 14.6,
  hops: [
    { ttl: 1, kind: "home", ms: 3.2 },
    { ttl: 2, kind: "shared", ms: 9.8 },
    { ttl: 3, kind: "silent", ms: null },
    { ttl: 4, kind: "internet", ms: 14.6 },
  ],
  cgnat: true,
};

/** An M-Lab run: one connection each way, no ping step (the lowest round trip stands in). */
const mlabDown = throughput(1, 684, 10.2, ping(41, 5.8, 38));
const mlabUp = throughput(1, 37.6, 10.1, null);
export const SPEED_RESULT_MLAB: SpeedResult = {
  v: 1,
  mode: "standard",
  at: NOW - 25 * 60,
  hour: 14,
  link: "cable",
  linkMbps: 1000,
  wifiSignal: null,
  server: "M-Lab",
  site: "SEA",
  dnsMs: 8.7,
  connectMs: 12.3,
  idle: null,
  minRttMs: 10.4,
  lagDown: 30.6,
  lagUp: null,
  sqmHint: false,
  down1: mlabDown,
  down6: null,
  up: mlabUp,
  bytesTotal: mlabDown.bytes + mlabUp.bytes,
  secondsTotal: 21.4,
  cutShort: null,
};
export const SPEED_HISTORY_MLAB: SpeedHistory = {
  ...SPEED_HISTORY_CAPPED,
  runs: [{ id: 13, result: SPEED_RESULT_MLAB }, ...SPEED_HISTORY_CAPPED.runs],
};
/** M-Lab picked, its question not answered yet; Standard is bounded by time, not data. */
export const SPEED_PREFLIGHT_MLAB_GAME: SpeedPreflight = {
  ...SPEED_PREFLIGHT_GAME,
  server: "mlab",
  modes: [
    { mode: "standard", bytes: null },
    { mode: "light", bytes: 145_000_000 },
  ],
};

/** Command name -> fixture answer, ready to merge into the gallery's responses. */
export const SPEED_FIXTURES = {
  speed_preflight: SPEED_PREFLIGHT,
  speed_status: SPEED_DONE,
  speed_history: SPEED_HISTORY,
  connection_info: CONNECTION,
  connection_public: PUBLIC_INFO,
  connection_times: CONNECTION_TIMES,
} as const;
