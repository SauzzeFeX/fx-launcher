// Words and numbers for the speed test (SpeedTest.tsx) and "Your connection"
// (Connection.tsx). Pure functions, so the wording rules live in one place:
// a loaded ping of 3000 ms reads "3 s or more", a capped phase "at least",
// an unsteady one "varied ±x%".
import type { LinkKind, PingStats, SpeedResult, Throughput } from "../../lib/speedApi";

/** Loaded pings that run out are kept at this value (run.rs, LOADED_TIMEOUT). */
export const PING_FLOOR_MS = 3000;

/** "912", "38.4", "4.2". */
export function mbps(v: number): string {
  // Round first, so 99.96 reads "100", not "100.0".
  if (Math.round(v * 10) / 10 >= 100) return Math.round(v).toLocaleString("en-US");
  return v.toFixed(1);
}

/** Megabytes a second: Mbps / 8. */
export function mbs(v: number): string {
  const b = v / 8;
  return b >= 100 ? String(Math.round(b)) : b.toFixed(1);
}

export function bytes(n: number): string {
  if (n >= 1e9) return `${(n / 1e9).toFixed(2)} GB`;
  if (n >= 1e6) return `${Math.round(n / 1e6)} MB`;
  if (n >= 1e3) return `${Math.round(n / 1e3)} KB`;
  return `${n} bytes`;
}

/** "1 Gbps", "2.5 Gbps", "866.7 Mbps". */
export function linkSpeed(v: number): string {
  if (v >= 1000) return `${+(v / 1000).toFixed(1)} Gbps`;
  return `${+v.toFixed(1)} Mbps`;
}

/** An idle ping: "11 ms", "4.2 ms". */
export function ms(v: number): string {
  return v < 10 ? `${v.toFixed(1)} ms` : `${Math.round(v)} ms`;
}

/** A ping while the line was busy: one that ran out reads "3 s or more". */
export function loadedMs(v: number): string {
  return v >= PING_FLOOR_MS ? "3 s or more" : ms(v);
}

/** "912 Mbps" or "at least 1,480 Mbps". */
export function speedWords(t: Throughput): string {
  return `${t.atLeast ? "at least " : ""}${mbps(t.mbps)} Mbps`;
}

/** "steady" or "varied ±14%". */
export function steadiness(t: Throughput): string {
  return t.steady ? "steady" : `varied ±${Math.round(t.spreadPct)}%`;
}

/** How long a download of `gb` gigabytes takes at `v` Mbps, in words. */
export function downloadTime(gb: number, v: number): string {
  if (v <= 0) return "can't tell";
  const s = (gb * 8e9) / (v * 1e6);
  if (s < 60) return "under a minute";
  const min = Math.round(s / 60);
  if (min < 60) return `about ${min} min`;
  const h = Math.floor(min / 60);
  const rest = min % 60;
  return rest === 0 ? `about ${h} h` : `about ${h} h ${rest} min`;
}

export const LINK_WORD: Record<LinkKind, string> = {
  cable: "Cable",
  wifi: "Wi-Fi",
  vpn: "VPN",
  other: "Other",
};

/** A result from M-Lab, which measures one connection each way and has no ping step. */
export function isMlab(r: SpeedResult): boolean {
  return r.server === "M-Lab";
}

/** The download headline: the whole line, or one connection when the test stopped before that (or on M-Lab). */
export function headline(r: SpeedResult): Throughput {
  return r.down6 ?? r.down1;
}

/** A Cloudflare test that stopped before the whole line was measured, so the headline is a floor. */
export function stoppedEarly(r: SpeedResult): boolean {
  return !r.down6 && !isMlab(r);
}

/** One download against the whole line. */
export function connectionsVerdict(r: SpeedResult): string {
  if (isMlab(r))
    return `One connection, which is what M-Lab measures, gets ${speedWords(r.down1)}. Launchers that download over several connections, like most game stores, may get more.`;
  if (!r.down6) return `One download gets ${speedWords(r.down1)}. The test stopped before it measured the whole line.`;
  const one = r.down1.mbps;
  const all = r.down6.mbps;
  const head = `One download gets ${speedWords(r.down1)}; the whole line carries ${r.down6.atLeast ? "at least " : ""}${mbps(all)}.`;
  if (all > one * 1.3) return `${head} Launchers that download over several connections, like most game stores, get the full speed.`;
  return `${head} A single download already gets nearly all of it.`;
}

/** The busy-line verdict: how much ping rises while the line is full. */
export function lagVerdict(r: SpeedResult): string | null {
  // The 1-connection download's pings when the test stopped before the 6-connection one.
  const down = headline(r).loaded;
  if (r.lagDown == null || !down) return null;
  if (down.p50 >= PING_FLOOR_MS) return "Ping goes to 3 s or more while downloading: voice and games will lag badly whenever the line is busy.";
  const lag = Math.round(r.lagDown);
  if (lag >= 50) return `Ping rises by ${lag} ms while downloading: voice and games will lag when the line is busy.`;
  if (lag >= 15) return `Ping rises by ${lag} ms while downloading: a little lag when the line is busy.`;
  return `Ping barely rises while downloading (${lag <= 0 ? "no change" : `+${lag} ms`}): games stay smooth while something downloads.`;
}

/** What the link between this PC and the router allows, and whether it was the cap. */
export function linkVerdict(r: SpeedResult): { head: string; sub: string } | null {
  if (r.link === "vpn")
    return {
      head: "Measured through a VPN.",
      sub: "The result is the VPN's speed, not your line's.",
    };
  // M-Lab's one connection says the link is the cap when it fills it, but not that the line is when it doesn't.
  const whole = r.down6 ?? (isMlab(r) ? r.down1 : null);
  if (r.linkMbps == null || r.linkMbps <= 0 || !whole) return null;
  const word = r.link === "wifi" ? "Wi-Fi" : r.link === "cable" ? "cable" : "network";
  const pct = Math.round((whole.mbps / r.linkMbps) * 100);
  if (pct >= 85) {
    const what = r.link === "wifi" ? "the Wi-Fi link" : r.link === "cable" ? "the cable or port" : "this link";
    return {
      head: `Your ${word} link is ${linkSpeed(r.linkMbps)}: ${what} is the cap.`,
      sub: "A faster plan wouldn't show up until this link is faster.",
    };
  }
  if (!r.down6) return null;
  return {
    head: `${LINK_WORD[r.link]} at ${linkSpeed(r.linkMbps)}: the test reached ${pct}% of it.`,
    sub: r.link === "wifi" ? "Wi-Fi rarely gets near its link speed; a cable usually does better." : "The line, not this PC, sets the limit.",
  };
}

/** Other programs on this PC during the download. */
export function otherVerdict(t: Throughput): { head: string; sub: string } {
  const sub = "Counted by Windows on this PC. FX can't see other devices on your network.";
  if (t.otherMbps == null)
    return {
      head: "Other traffic wasn't counted.",
      sub: "Windows didn't report this adapter's totals.",
    };
  if (t.otherMbps < 1) return { head: "No other traffic from this PC.", sub };
  return {
    head: `Other programs used about ${mbps(t.otherMbps)} Mbps.`,
    sub: `${sub} Close them for a fairer result.`,
  };
}

/** Ping table rows: [label, stats, loaded]. */
export function pingRows(r: SpeedResult): [string, PingStats, boolean][] {
  const rows: [string, PingStats, boolean][] = r.idle ? [["Idle", r.idle, false]] : [];
  if (r.down1.loaded) rows.push(["Downloading, 1 connection", r.down1.loaded, true]);
  if (r.down6?.loaded) rows.push(["Downloading, 6 connections", r.down6.loaded, true]);
  if (r.up?.loaded) rows.push(["Uploading", r.up.loaded, true]);
  return rows;
}

/** Median of the last few values, so a live number doesn't flicker. */
export function recentMedian(xs: number[], n = 5): number | null {
  if (xs.length === 0) return null;
  const tail = xs.slice(-n).sort((a, b) => a - b);
  return tail[Math.floor(tail.length / 2)];
}
