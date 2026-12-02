// Dev-only fixture data for gallery.tsx: what each backend command answers in
// each gallery state. Everything here is invented (games, hardware, times).
// Typed against src/lib/api.ts, so `tsc` flags drift when the API changes.
import type {
  AppSettings,
  Baseline,
  Candidate,
  Compat,
  HealthReport,
  Intervention,
  Item,
  ItemInfo,
  MonitorInfo,
  OptimizerConfig,
  PerfLive,
  PerfPoint,
  PerfReport,
  ProofResult,
  Telemetry,
  WarmHint,
  WowAddonStatus,
  PerfSight,
} from "../lib/api";
import type { BuildStatus } from "../lib/buildChip";
import type { DebloatApp, DebloatGroup, DebloatItem, DebloatScan } from "../lib/debloatApi";
import type { SpaceBlock, SpaceMapView, SpaceReport, SpaceScan, SpaceTarget } from "../lib/spaceApi";
// Free up space: games and admin items
import type { GameRow, SpaceAdminReport } from "../lib/spaceApi";
import { DEFAULT_SETTINGS } from "../lib/store";
// PC speed check
import type { PcSpeedPast, PcSpeedPreflight, PcSpeedStatus } from "../lib/pcspeedApi";
import { PCSPEED_IDLE, PCSPEED_PREFLIGHT, pcspeedHistory } from "./pcspeedFixtures";
// Art for six games, from the Marquee design prototype (invented, like the games). Used as both wide art and cover.
import copperlineArt from "./art/copperline-racing.jpg";
import emberArt from "./art/ember-road.jpg";
import hollowArt from "./art/hollow-signal.jpg";
import northwindArt from "./art/northwind-rally.jpg";
import starfallArt from "./art/starfall-tactics.jpg";
import tidebreakerArt from "./art/tidebreaker-online.jpg";
// Game status
import type { Overview as StatusOverview, RealmList, StatusRow } from "../lib/statusApi";
// Speed test UI
import type { Connection as SpeedConnection, ConnectionTimes, PublicInfo, SpeedHistory, SpeedPreflight, SpeedStatus } from "../lib/speedApi";
import {
  CONNECTION_TIMES_CGNAT,
  CONNECTION_WIFI,
  PUBLIC_INFO_PARTIAL,
  SPEED_DONE_ROUGH,
  SPEED_FIXTURES,
  SPEED_DONE_CUT,
  SPEED_HISTORY_CUT,
  SPEED_HISTORY_EMPTY,
  SPEED_HISTORY_OLD,
  SPEED_HISTORY_ROUGH,
  SPEED_PREFLIGHT_COOLDOWN,
  SPEED_PREFLIGHT_METERED,
  SPEED_PREFLIGHT_GAME,
  SPEED_RUNNING,
  SPEED_STOPPED,
} from "./speedFixtures";
const art = (src: string): Partial<Item> => ({ heroPath: src, artworkPath: src });

/** The gallery's "now" in Unix seconds; the page clock is pinned near it. */
export const NOW = 1798675200;
const H = 3600;
const D = 86400;

export const STATES = ["empty", "healthy", "learning", "worse", "live", "errors", "history"] as const;
export type GalleryState = (typeof STATES)[number];

/** Command name -> response type, for the commands answered from fixtures. */
export interface Responses {
  get_items: Item[];
  get_settings: AppSettings;
  window_effect: "mica" | "acrylic" | "none";
  running_items: number[];
  startup_notices: string[];
  perf_status: PerfLive | null;
  game_info: ItemInfo[];
  scan_pc: Candidate[];
  ignored_count: number;
  build_status: BuildStatus;
  optimizer_get_config: OptimizerConfig;
  health_scan: HealthReport;
  compat_all: Record<number, Compat>;
  proof_results: ProofResult[];
  interventions_list: Intervention[];
  perf_reports: PerfReport[];
  perf_baselines: Baseline[];
  perf_warm_up: WarmHint[];
  wow_addon_status: WowAddonStatus[];
  perf_sight: PerfSight;
  dock_monitors: MonitorInfo[];
  dock_hotkey_error: string | null;
  telemetry_sample: Telemetry;
  space_measure: SpaceReport;
  space_scan_status: SpaceScan;
  space_layout: SpaceMapView;
  debloat_scan: DebloatScan;
  debloat_apps: DebloatApp[];
  // Free up space: games and admin items
  space_games: GameRow[];
  space_admin_measure: SpaceAdminReport;
  // PC speed check
  pcspeed_preflight: PcSpeedPreflight;
  pcspeed_status: PcSpeedStatus;
  pcspeed_history: PcSpeedPast[];
  // Game status
  status_overview: StatusOverview;
  status_set_enabled: StatusOverview;
  status_set_watching: null;
  status_set_region: StatusOverview;
  status_realms: RealmList;
  status_star_realm: StatusOverview;
  status_bnet_test: string;
  status_bnet_remove: StatusOverview;
  status_open_link: null;
  // Speed test UI
  speed_preflight: SpeedPreflight;
  speed_status: SpeedStatus;
  speed_history: SpeedHistory;
  speed_start: number;
  speed_stop: null;
  speed_mlab_consent: null;
  speed_mlab_privacy: null;
  speed_delete: null;
  speed_export: string | null;
  connection_info: SpeedConnection;
  connection_public: PublicInfo;
  connection_times: ConnectionTimes;
}
export type Cmd = keyof Responses;

export interface Fixture {
  responses: Responses;
  /** Commands that reject on purpose (the errors state). */
  reject: Cmd[];
  /** Events emitted once the page has mounted. */
  events: { event: string; payload: unknown }[];
  /** Click "Check my PC" when showing the health or network tab. */
  autoCheck: boolean;
}

// ---------- items ----------

function item(id: number, name: string, extra: Partial<Item> = {}): Item {
  return {
    id,
    name,
    kind: "game",
    source: "steam",
    path: null,
    launchUri: null,
    args: null,
    workingDir: null,
    installDir: null,
    steamAppid: null,
    artworkPath: null,
    iconPath: null,
    heroPath: null,
    category: null,
    favorite: false,
    hidden: false,
    optimizeOnLaunch: false,
    totalPlaytimeSeconds: 0,
    lastPlayed: null,
    addedAt: NOW - 40 * D,
    ...extra,
  };
}

const ITEMS: Item[] = [
  item(1, "Starfall Tactics", { ...art(starfallArt), favorite: true, optimizeOnLaunch: true, totalPlaytimeSeconds: 52 * H + 1200, lastPlayed: NOW - 2 * H }),
  item(2, "Ember Road", { ...art(emberArt), source: "epic", optimizeOnLaunch: true, totalPlaytimeSeconds: 31 * H, lastPlayed: NOW - 1 * D }),
  item(3, "Hollow Signal", { ...art(hollowArt), source: "gog", totalPlaytimeSeconds: 9 * H + 600, lastPlayed: NOW - 4 * D }),
  item(4, "Tidebreaker Online", { ...art(tidebreakerArt), source: "battlenet", favorite: true, totalPlaytimeSeconds: 140 * H, lastPlayed: NOW - 6 * H }),
  item(5, "Paper Lanterns", { source: "manual", totalPlaytimeSeconds: 2 * H, lastPlayed: NOW - 12 * D }),
  item(6, "Northwind Rally", { ...art(northwindArt), totalPlaytimeSeconds: 18 * H, lastPlayed: NOW - 20 * D }),
  item(7, "Copperline Racing", { ...art(copperlineArt), source: "xbox", addedAt: NOW - 3 * D }),
  item(8, "Quiet Harbor Studio", { kind: "app", source: "manual", category: "Creative", totalPlaytimeSeconds: 5 * H, lastPlayed: NOW - 3 * D }),
  item(9, "Gallery Notes", { kind: "app", source: "manual", category: "Work", addedAt: NOW - 9 * D }),
  item(10, "Gallery Capture", { kind: "app", source: "manual", addedAt: NOW - 2 * D }),
];

const settings = (patch: Partial<AppSettings> = {}): AppSettings => ({
  ...DEFAULT_SETTINGS,
  firstRunDone: true,
  autoScanOnStartup: false,
  ...patch,
});

// ---------- PC health ----------

const CONFIG: OptimizerConfig = {
  powerPlanBoost: true,
  beforeCommand: "",
  afterCommand: "",
  scanCommand: "",
  commandTimeoutSecs: 60,
  wifiScanHold: false,
};

const SUMMARY = [
  { label: "Processor", value: "Gallery Ryzen 7 7700 (8 cores)" },
  { label: "Graphics card", value: "Gallery RTX 4070 (12 GB), driver 999.01" },
  { label: "Memory", value: "32 GB at 6000 MT/s" },
  { label: "Display", value: "2560 × 1440 at 165 Hz" },
];

type Check = HealthReport["checks"][number];
const check = (id: string, category: string, title: string, value: string, status: Check["status"], why: string, extra: Partial<Check> = {}): Check => ({
  id,
  category,
  title,
  value,
  status,
  why,
  fix: null,
  undo: null,
  link: null,
  steps: [],
  ...extra,
});

const GOOD_CHECKS: Check[] = [
  check("gpudriver", "Graphics", "Graphics driver", "Up to date", "good", "Released 3 weeks ago."),
  check("refresh", "Display", "Monitor refresh rate", "165 Hz", "good", "Your monitor runs at its fastest setting."),
  check("ram", "Memory", "Memory speed", "6000 MT/s", "good", "The memory runs at its rated speed (XMP/EXPO is on)."),
  check("gamemode", "Windows", "Game Mode", "On", "good", "Windows gives games priority while they run."),
  check("power", "Windows", "Power plan", "Balanced", "good", "FX switches to High Performance while boosted games run."),
  check("storage", "Storage", "Free space on the game drive", "412 GB free", "good", "Plenty of room for updates and shader caches."),
  check("network", "Network", "Connection", "Ethernet, 1 Gbit/s", "good", "A cable connection: steady, no Wi-Fi searches to worry about."),
];

const HEALTHY_REPORT: HealthReport = {
  summary: SUMMARY,
  checks: [
    ...GOOD_CHECKS,
    check("hags", "Graphics", "Hardware-accelerated GPU scheduling", "Off", "info", "Some games run a little smoother with it on, others don't. Worth a try if a game stutters.", {
      steps: ["Open Settings > System > Display > Graphics.", "Turn on Hardware-accelerated GPU scheduling.", "Restart the PC."],
    }),
  ],
};

const WORSE_REPORT: HealthReport = {
  summary: SUMMARY,
  checks: [
    check("gamedvr", "Windows", "Background recording", "Fixed", "good", "Done. You can undo this at any time.", { undo: "gamedvr" }),
    check("refresh", "Display", "Monitor refresh rate", "60 Hz", "critical", "Your monitor can do 165 Hz but Windows runs it at 60 Hz, so games can't show more than 60 frames a second.", {
      link: { label: "Open display settings", target: "ms-settings:display-advanced" },
      steps: ["Open Settings > System > Display > Advanced display.", "Pick 165 Hz under Choose a refresh rate."],
    }),
    check("mouseaccel", "Input", "Mouse acceleration", "On", "warn", "Aim changes with how fast you move the mouse. Most players turn it off.", {
      fix: { label: "Turn it off", target: "mouseaccel" },
    }),
    check("network", "Network", "Connection", "Wi-Fi, fair signal (-67 dBm)", "warn", "Wi-Fi can add lag spikes when Windows searches for networks. A cable is steadier.", {
      steps: ["Use an Ethernet cable if you can.", "Or move closer to the router."],
    }),
    ...GOOD_CHECKS.filter((c) => c.id !== "refresh" && c.id !== "network"),
  ],
};

const COMPAT: Record<number, Compat> = {
  4: { policy: "strict", antiCheat: [{ name: "Gallery Guard", certainty: "detected", evidence: "driver file in the game folder" }], reason: "Anti-cheat found, so your own commands never run for this game." },
};

// ---------- game sessions ----------

/** A smooth, repeatable timeline (no randomness, so screenshots are stable). */
function timeline(n: number, gpu: number, thread: number, fps: number, stutterEvery = 0): PerfPoint[] {
  return Array.from({ length: n }, (_, i) => {
    const w = Math.sin(i / 3) * 4 + Math.sin(i / 7) * 3;
    const stutter = stutterEvery > 0 && i % stutterEvery === stutterEvery - 1;
    return {
      t: i * 10,
      gpu: Math.round(gpu + w),
      thread: Math.round(thread - w / 2),
      cpu: Math.round(thread * 0.6 + w / 3),
      counted: i > 1,
      fps: Math.round(fps + w * 2 - (stutter ? 18 : 0)),
      worstMs: stutter ? 72 : Math.round(1000 / fps + 4 + Math.abs(w)),
      stutters: stutter ? 3 : 0,
      scans: 0,
    };
  });
}

const STATS_BASE: PerfReport["stats"] = {
  cpuName: "Gallery Ryzen 7 7700",
  gpuName: "Gallery RTX 4070",
  avgGpu: 96,
  avgCpu: 34,
  avgThread: 58,
  peakVram: 71,
  peakRam: 48,
  frames: { avgFps: 118, low1Fps: 84, low01Fps: 66, medianMs: 8.4, stutters: 2, stuttersPerMin: 0.2, frames: 70800, over50PerMin: 0.1, over100PerMin: 0 },
  fxCpu: 0.6,
  fxMemMb: 182,
  presentation: { gpuLimitedShare: 0.91, cardWaitedShare: 0.05, heldShare: 0.02, droppedShare: 0.002, presentMode: "Hardware: Independent Flip", presentModeShare: 0.99, shownFps: 117, shownLow1Fps: 83, pacingMs: 0.42 },
};

function report(id: number, itemId: number, game: string, createdAt: number, extra: Partial<PerfReport> = {}): PerfReport {
  return {
    id,
    itemId,
    game,
    createdAt,
    partial: false,
    sessionS: 640,
    measuredS: 590,
    verdict: "gpu",
    confidence: "high",
    headline: "Your graphics card is the limit",
    summary: "The graphics card was busy nearly all the time while the processor had room to spare. Lower graphics settings or resolution scaling would raise FPS the most.",
    tips: ["Try DLSS or FSR on Quality: it usually gives 20-40% more FPS here.", "Shadows and volumetric fog cost the most in this game."],
    shares: { gpu: 0.88, cpu: 0.03, capped: 0.04, balanced: 0.05, unknown: 0 },
    stats: STATS_BASE,
    findings: [],
    notes: ["Measured with frame timing (PresentMon)."],
    timeline: timeline(59, 95, 56, 118),
    frameTiming: "ok",
    auto: false,
    apps: ["Gallery Chat Overlay"],
    ...extra,
  };
}

const HEALTHY_REPORTS: PerfReport[] = [
  // Reports its own input-to-screen latency; the others don't.
  report(101, 1, "Starfall Tactics", NOW - 2 * H, { stats: { ...STATS_BASE, presentation: { ...STATS_BASE.presentation, latencyMs: 29, latencyP95Ms: 44 } } }),
  report(102, 4, "Tidebreaker Online", NOW - 6 * H, {
    verdict: "cpu",
    headline: "Your processor is the limit",
    summary: "One processor thread was nearly maxed while the graphics card waited. Settings that load the processor (crowd density, view distance) matter most.",
    shares: { gpu: 0.12, cpu: 0.71, capped: 0.06, balanced: 0.11, unknown: 0 },
    stats: { ...STATS_BASE, avgGpu: 62, avgThread: 93, frames: { ...STATS_BASE.frames!, avgFps: 74, low1Fps: 49, low01Fps: 38 } },
    timeline: timeline(40, 60, 92, 74),
    auto: true,
  }),
  report(103, 2, "Ember Road", NOW - 1 * D, { verdict: "capped", headline: "Running at your frame-rate limit", confidence: "medium", shares: { gpu: 0.1, cpu: 0.05, capped: 0.8, balanced: 0.05, unknown: 0 } }),
];

const NORMAL: Baseline[] = [
  { itemId: 1, game: "Starfall Tactics", sessions: 7, needed: 3, avgFps: 118, low1Fps: 86, hitchesPerMin: 0.2, floor: { fps: 0.05, low: 0.08, hitch: 1.5, wide: false }, settingsChanged: false, latencyMs: 31, smoothness: { allowancePerHour: 12, lastPerHour: 6, slower: [] } },
  { itemId: 4, game: "Tidebreaker Online", sessions: 12, needed: 3, avgFps: 74, floor: { fps: 0.14, low: 0.2, hitch: 4, wide: true }, settingsChanged: false,
    appPatterns: [{ app: "Gallery Chat Overlay", withN: 6, withoutN: 6, with: { avgFps: 64, low1Fps: 38, hitchesPerMin: 2.4 }, without: { avgFps: 79, low1Fps: 51, hitchesPerMin: 0.8 } }] },
  { itemId: 2, game: "Ember Road", sessions: 4, needed: 3, avgFps: 60, floor: { fps: 0.02, low: 0.05, hitch: 1, wide: false }, settingsChanged: false },
];

const LEARNING: Baseline[] = [
  { itemId: 1, game: "Starfall Tactics", sessions: 2, needed: 3, avgFps: null, floor: null, settingsChanged: false },
  { itemId: 2, game: "Ember Road", sessions: 1, needed: 3, avgFps: null, floor: null, settingsChanged: true },
  { itemId: 3, game: "Hollow Signal", sessions: 1, needed: 3, avgFps: null, floor: null, settingsChanged: false, lastWarmUp: true },
];

const WORSE_REPORTS: PerfReport[] = [
  report(201, 1, "Starfall Tactics", NOW - 3 * H, {
    headline: "Your graphics card is the limit, with more stutters than usual",
    stats: { ...STATS_BASE, frames: { ...STATS_BASE.frames!, avgFps: 104, low1Fps: 58, low01Fps: 31, stutters: 41, stuttersPerMin: 4.2, over50PerMin: 2.8 }, avgDpc: 3.4, avgPerfLimit: 12 },
    findings: [
      { id: "stutter", important: true, title: "Stutters every few seconds", detail: "41 frames took over 50 ms, far more than this game's usual 1 or 2.", steps: ["Close the overlay apps listed below.", "Check that background recording is off."], link: null },
      { id: "dpc", important: false, title: "Drivers kept the processor busy", detail: "3.4% of processor time went to drivers, which is high.", steps: [], link: null },
    ],
    timeline: timeline(59, 95, 58, 104, 6).map((p) => (p.t === 50 ? { ...p, wait: true } : p)),
    blackBox: {
      usual: { gpu: 95, cpu: 35, thread: 57, dpc: 0.8, ram: 48 },
      moments: [
        { t: 50, stutters: 3, worstMs: 88, at: { gpu: 99, cpu: 52, thread: 71, dpc: 6.2, ram: 49 }, topProgram: "Gallery Sync Tool", topProgramCpu: 14, signs: ["driver time high"], slowFrame: "card_busy", waitMs: 800 },
        { t: 110, stutters: 3, worstMs: 72, at: { gpu: 97, cpu: 48, thread: 66, dpc: 5.1, ram: 49 }, topProgram: "Gallery Sync Tool", topProgramCpu: 11, signs: ["driver time high"], slowFrame: "held" },
      ],
    },
    drift: { fpsChange: -0.11, perfLimitUp: 9 },
    places: [
      { from: 0, to: 60, kind: "city" },
      { from: 60, to: 100, kind: "world" },
      { from: 100, to: 420, kind: "dungeon" },
      { from: 432, to: 580, kind: "world" },
    ],
    apps: ["Gallery Chat Overlay", "Gallery Sync Tool"],
  }),
  ...HEALTHY_REPORTS.slice(1),
];

const WORSE_BASELINES: Baseline[] = [
  { ...NORMAL[0], smoothness: { allowancePerHour: 12, lastPerHour: 168, slower: ["low1", "low01"] } },
  ...NORMAL.slice(1),
];

const WORSE_PROOFS: ProofResult[] = [
  {
    experiment: { id: 7, fix: "fix:gamedvr", label: "Turned off background recording", itemId: null, appliedAt: NOW - 3 * D, undoneAt: null },
    verdict: "worse",
    games: [{ itemId: 1, game: "Starfall Tactics", verdict: "worse", beforeN: 5, afterN: 2, text: "about 12% lower FPS and more stutters than before, more than its usual ups and downs.", caveat: null, afterIds: [201] }],
    canUndo: true,
  },
  {
    experiment: { id: 6, fix: "noticed_driver", label: "Graphics driver updated to 999.01", itemId: null, appliedAt: NOW - 5 * D, undoneAt: null },
    verdict: "no_change",
    games: [{ itemId: 4, game: "Tidebreaker Online", verdict: "no_change", beforeN: 6, afterN: 3, text: "within its usual ups and downs.", caveat: "This game varies a lot, so only big changes show up.", afterIds: [102] }],
    canUndo: false,
  },
  {
    experiment: { id: 5, fix: "power_plan", label: "High Performance while playing", itemId: 2, appliedAt: NOW - 9 * D, undoneAt: NOW - 8 * D },
    verdict: "not_enough",
    games: [],
    canUndo: false,
  },
];

const HEALTHY_PROOFS: ProofResult[] = [
  {
    experiment: { id: 3, fix: "fix:gamemode", label: "Turned on Game Mode", itemId: null, appliedAt: NOW - 12 * D, undoneAt: null },
    verdict: "helped",
    games: [{ itemId: 1, game: "Starfall Tactics", verdict: "helped", beforeN: 4, afterN: 3, text: "about 7% higher 1% lows than before, more than its usual ups and downs.", caveat: null, afterIds: [101] }],
    canUndo: true,
  },
];

/** Starfall Tactics measured over three weeks, for the Over time chart: one warm-up, two changes in between. */
const HISTORY_REPORTS: PerfReport[] = [
  ...HEALTHY_REPORTS,
  // Newest first, as the backend lists them.
  ...[
    [20, 108, 71],
    [18, 111, 74],
    [16, 104, 66, true],
    [14, 110, 73],
    [11, 115, 80],
    [9, 117, 82],
    [7, 116, 81],
    [4, 119, 85],
    [2, 117, 84],
  ].map(([days, avg, low, warm], i) =>
    report(110 + i, 1, "Starfall Tactics", NOW - (days as number) * D, {
      stats: { ...STATS_BASE, frames: { ...STATS_BASE.frames!, avgFps: avg as number, low1Fps: low as number } },
      warmUp: warm ? "driver" : null,
      auto: true,
    }),
  ).reverse(),
];

const HISTORY_PROOFS: ProofResult[] = [
  ...HEALTHY_PROOFS,
  {
    experiment: { id: 4, fix: "boost", label: "Boosted Starfall Tactics", itemId: 1, appliedAt: NOW - 5 * D, undoneAt: null },
    verdict: "no_change",
    games: [{ itemId: 1, game: "Starfall Tactics", verdict: "no_change", beforeN: 4, afterN: 3, text: "about the same as before, within its usual ups and downs.", caveat: null, afterIds: [117, 118, 101] }],
    canUndo: true,
  },
];

const change = (id: number, at: number, action: string, event: Intervention["event"], extra: Partial<Intervention> = {}): Intervention => ({
  id,
  at,
  itemId: null,
  action,
  event,
  scope: "persistent",
  authorization: "click",
  reason: "You asked for it from the PC health check.",
  expected: "Fewer background interruptions while playing.",
  rollback: "Undo puts the old value back.",
  outcome: null,
  experimentId: null,
  ...extra,
});

const WORSE_CHANGES: Intervention[] = [
  change(40, NOW - 3 * H, "power_plan", "reverted", { itemId: 1, scope: "session", authorization: "setting", reason: "Starfall Tactics closed.", expected: "", rollback: "Your usual power plan is back.", outcome: "Back to Balanced." }),
  change(39, NOW - 3 * H - 640, "user_commands", "skipped", { itemId: 4, scope: "session", authorization: "policy", reason: "Tidebreaker Online uses anti-cheat.", expected: "Your commands didn't run.", rollback: "Nothing to undo." }),
  change(38, NOW - 3 * H - 700, "power_plan", "applied", { itemId: 1, scope: "session", authorization: "setting", reason: "Starfall Tactics is boosted.", expected: "Full processor speed while it runs.", rollback: "Switched back when the game closes." }),
  change(37, NOW - 3 * D, "fix:gamedvr", "applied", { outcome: "Background recording is off.", experimentId: 7 }),
  change(36, NOW - 4 * D, "wifi_scan_hold", "failed", { scope: "session", authorization: "setting", reason: "Wi-Fi was connected.", expected: "Pause network searches while playing.", rollback: "Nothing changed.", outcome: "Windows refused the change." }),
  change(35, NOW - 9 * D, "fix:mouseaccel", "reverted", { outcome: "Mouse acceleration is back on." }),
];

const HEALTHY_CHANGES: Intervention[] = [
  change(12, NOW - 2 * H, "power_plan", "reverted", { itemId: 1, scope: "session", authorization: "setting", reason: "Starfall Tactics closed.", expected: "", rollback: "Your usual power plan is back.", outcome: "Back to Balanced." }),
  change(11, NOW - 2 * H - 640, "power_plan", "applied", { itemId: 1, scope: "session", authorization: "setting", reason: "Starfall Tactics is boosted.", expected: "Full processor speed while it runs.", rollback: "Switched back when the game closes." }),
  change(10, NOW - 12 * D, "fix:gamemode", "applied", { outcome: "Game Mode is on.", experimentId: 3 }),
];

const LIVE: PerfLive = {
  itemId: 1,
  game: "Starfall Tactics",
  phase: "measuring",
  measuredS: 184,
  gpu: 94,
  cpu: 37,
  thread: 61,
  inFront: true,
  idle: false,
  fps: 112,
  auto: false,
  wifi: true,
  scanHold: true,
  warmUp: "game",
  net: { rttMs: 42, pauseMs: null, steady: true },
};

const WIFI_REPORTS: PerfReport[] = HEALTHY_REPORTS.map((r, i) => ({
  ...r,
  stats: { ...r.stats, wifiSignal: -58 - i * 6, wifiRetry: 3 + i * 4, wifiSearches: i, wifiHoldS: i === 0 ? 590 : null, netRttMs: 24 + i * 9, netPauseMs: 180 + i * 400, netResends: i * 2 },
}));

// ---------- free up space ----------

const GiB = 1024 ** 3;
const target = (id: string, title: string, bytes: number, files: number, o: Partial<SpaceTarget> = {}): SpaceTarget => ({
  id,
  title,
  what: "Invented gallery text: what this is, in plain words.",
  after: "Invented gallery text: what you notice afterwards.",
  rebuilt: true,
  preselect: false,
  caution: false,
  bytes,
  files,
  blocked: null,
  ...o,
});
const SPACE: SpaceReport = {
  drives: [
    { mount: "C:", total: 931 * GiB, free: 64 * GiB },
    { mount: "D:", total: 1863 * GiB, free: 702 * GiB },
  ],
  targets: [
    target("temp-user", "Old temporary files", 3.4 * GiB, 1840, { preselect: true }),
    target("steam-web", "Steam's web cache", 0.5 * GiB, 6100, { preselect: true, blocked: "Close Steam first, then try again." }),
    target("shaders", "Saved game shaders", 21.7 * GiB, 470, { caution: true }),
    target("crash-dumps", "Old crash reports", 12 * 1024 ** 2, 3, { rebuilt: false }),
    target("driver-leftovers", "Old driver installers", 0, 0, { rebuilt: false }),
    target("recycle-bin", "Recycle Bin", 0.8 * GiB, 229, { rebuilt: false, caution: true }),
  ],
};
// The disk map: invented folders laid out by hand in 1000 x 440 units.
const blk = (id: number | null, name: string, gib: number, [x, y, w, h]: number[], o: Partial<SpaceBlock> = {}): SpaceBlock => ({
  id,
  name,
  bytes: gib * GiB,
  x,
  y,
  w,
  h,
  depth: 1,
  cat: "other",
  kind: "folder",
  hint: null,
  zoom: false,
  denied: false,
  count: 0,
  ...o,
});
const YOURS = "Your own files. FX never deletes these.";
const APPS = "Installed apps and the data they keep.";
const GAME = "A game. To free this space, uninstall it from its launcher.";
const SPACE_MAP: SpaceMapView = {
  id: 1,
  node: 0,
  w: 1000,
  h: 440,
  crumbs: [{ id: 0, name: "C:" }],
  bytes: 777 * GiB,
  blocks: [
    blk(1, "Users", 380, [0, 0, 430, 440], { zoom: true, cat: "yours", hint: YOURS }),
    blk(7, "Documents", 120, [2, 18, 179, 315], { depth: 2, zoom: true, cat: "yours", hint: YOURS }),
    blk(8, "Downloads", 40, [2, 333, 179, 105], { depth: 2, zoom: true, cat: "yours", hint: YOURS }),
    blk(9, "AppData", 110, [181, 18, 247, 210], { depth: 2, zoom: true, cat: "apps", hint: "Settings, saves and caches your apps keep for you." }),
    blk(10, "Videos", 90, [181, 228, 247, 172], { depth: 2, zoom: true, cat: "videos", hint: "Your videos and recordings. FX never deletes these." }),
    blk(null, "Smaller items", 20, [181, 400, 247, 38], { depth: 2, kind: "more", count: 214, hint: "214 more items, each too small to show." }),
    blk(2, "Program Files (x86)", 210, [430, 0, 570, 190], { zoom: true, cat: "apps", hint: APPS }),
    blk(11, "Steam", 160, [432, 18, 431, 170], { depth: 2, zoom: true, cat: "launchers", hint: "A game launcher and its own files." }),
    blk(null, "Smaller items", 50, [863, 18, 135, 170], { depth: 2, kind: "more", count: 61, cat: "apps", hint: "61 more items, each too small to show." }),
    blk(null, "Not looked at", 90, [430, 190, 329, 141], {
      kind: "unseen",
      hint: "Used space FX couldn't count. Windows wouldn't let FX look inside 412 folders, and there's space Windows keeps for itself, such as restore points and the drive's own records.",
    }),
    blk(3, "Games", 70, [430, 331, 329, 109], { zoom: true }),
    blk(12, "Starfall Tactics", 45, [432, 349, 209, 89], { depth: 2, kind: "game", cat: "games", hint: GAME }),
    blk(13, "Hollow Signal", 25, [641, 349, 116, 89], { depth: 2, kind: "game", cat: "games", hint: GAME }),
    blk(4, "Windows", 40, [759, 190, 241, 85], { zoom: true, cat: "windows", denied: true, hint: "Part of Windows. Leave it to Windows." }),
    blk(null, "Smaller items", 40, [759, 275, 241, 85], { kind: "more", count: 38, hint: "38 more items, each too small to show." }),
    blk(5, "hiberfil.sys", 25, [759, 360, 241, 53], { kind: "file", cat: "windows", hint: "Where Windows saves memory for Hibernate and Fast Startup." }),
    blk(6, "pagefile.sys", 12, [759, 413, 241, 27], {
      kind: "file",
      cat: "windows",
      hint: "Windows' page file: extra memory on the drive. Windows sizes it itself.",
    }),
  ],
};
const SCAN_READY: SpaceScan = { state: "ready", id: 1, drive: "C:", used: 867 * GiB, scanned: 777 * GiB, cloud: 3.2 * GiB };

const SPACE_EMPTY: SpaceReport = { ...SPACE, targets: SPACE.targets.map((t) => ({ ...t, bytes: 0, files: 0, blocked: null })) };

// ---------- debloat ----------
// Titles match catalog.rs so the page reads like the real one; the rest is invented.

const dItem = (id: string, group: DebloatGroup, title: string, o: Partial<DebloatItem> = {}): DebloatItem => ({
  id,
  group,
  title,
  what: "Invented gallery text: what turning this off does.",
  notice: "Invented gallery text: what you notice afterwards.",
  breaks: null,
  note: null,
  admin: false,
  lossless: true,
  homePolicy: false,
  state: "windows",
  byFx: false,
  drift: false,
  updatedSince: false,
  ...o,
});
const OFF = { state: "done", byFx: true } as const;
const DEBLOAT_ITEMS: DebloatItem[] = [
  dItem("ads.autoinstall", "ads", "Apps Windows installs by itself", OFF),
  dItem("ads.tips", "ads", "Tips and suggested apps", OFF),
  dItem("ads.lockscreen", "ads", "Fun facts and ads on the lock screen"),
  dItem("ads.start", "ads", "Recommendations in Start", { state: "partial" }),
  dItem("ads.phone", "ads", "Phone Link suggestions", { breaks: "Phone Link still works if you open it yourself." }),
  dItem("ads.webpolicy", "ads", "Web results in Start search (policy)", { admin: true, homePolicy: true }),
  dItem("privacy.adid", "privacy", "Advertising ID", OFF),
  dItem("privacy.speech", "privacy", "Online speech recognition", { breaks: "Voice typing (Windows key + H) stops working." }),
  dItem("privacy.telemetry", "privacy", "Telemetry service", { admin: true, lossless: false, breaks: "Some problem reports may not send." }),
  dItem("ai.snapshots", "ai", "Recall snapshots and Click to Do", { state: "missing" }),
  dItem("bg.delivery", "background", "Sharing updates with other PCs", { admin: true }),
];
const DEBLOAT: DebloatScan = {
  windows: { build: 26100, ubr: 4321, edition: "Professional", version: "24H2" },
  windowsName: "Windows 11 Pro 24H2 (build 26100.4321)",
  items: DEBLOAT_ITEMS,
  startup: [
    { loc: "u-run", name: "Gallery Chat", command: '"C:\\Users\\Gallery\\AppData\\Local\\GalleryChat\\chat.exe" --minimized', enabled: true, admin: false, applyId: "startup-off:u-run:Gallery Chat", undoId: null },
    { loc: "u-run", name: "Cloud Drive", command: '"C:\\Program Files\\Gallery Cloud\\drive.exe" /background', enabled: false, admin: false, applyId: "startup-on:u-run:Cloud Drive", undoId: "startup-off:u-run:Cloud Drive" },
    { loc: "u-folder", name: "Notes helper", command: "C:\\Users\\Gallery\\AppData\\Roaming\\Microsoft\\Windows\\Start Menu\\Programs\\Startup\\Notes helper.lnk", enabled: true, admin: false, applyId: "startup-off:u-folder:Notes helper", undoId: null },
    { loc: "m-run", name: "Gallery RGB Control", command: '"C:\\Program Files\\Gallery RGB\\rgb.exe" -tray', enabled: true, admin: true, applyId: "startup-off:m-run:Gallery RGB Control", undoId: null },
  ],
  newSuggestions: 0,
  restorePoints: true,
  adminOk: true,
  unreadableLists: [],
  myths: [
    { title: "Turn off Game Mode", why: "Game Mode on is the Windows default and gives the game priority." },
    { title: "Turn off hardware-accelerated GPU scheduling", why: "DLSS Frame Generation needs it on, and turning it off needs a restart to test." },
    { title: "Remove Microsoft Edge or WebView2", why: "Invented gallery text: many apps, FX included, draw their windows with WebView2." },
  ],
};
const dApp = (name: string, label: string, o: Partial<DebloatApp> = {}): DebloatApp => ({
  name,
  label,
  note: null,
  caution: false,
  installed: true,
  removedByFx: false,
  copyOnPc: false,
  ...o,
});
const DEBLOAT_APPS: DebloatApp[] = [
  dApp("Microsoft.BingNews", "News"),
  dApp("Microsoft.BingWeather", "Weather"),
  dApp("Microsoft.GetHelp", "Get Help", { installed: false, removedByFx: true, copyOnPc: true }),
  dApp("Microsoft.WindowsFeedbackHub", "Feedback Hub", { installed: false, removedByFx: true }),
  dApp("Microsoft.YourPhone", "Phone Link", { note: "Texts and calls from your phone on the PC stop.", caution: true }),
  dApp("Microsoft.ZuneMusic", "Media Player", { installed: false }),
];
// Fresh: nothing changed yet. Worse: settings came back on after an update, and an Undo list FX can't read.
const DEBLOAT_FRESH: DebloatScan = { ...DEBLOAT, items: DEBLOAT_ITEMS.map((i) => (i.byFx ? { ...i, state: "windows", byFx: false } : i)) };
const DEBLOAT_WORSE: DebloatScan = {
  ...DEBLOAT,
  items: DEBLOAT_ITEMS.map((i) => (i.id === "ads.tips" || i.id === "privacy.adid" ? { ...i, state: "windows", drift: true, updatedSince: true } : i)),
  newSuggestions: 3,
  adminOk: false,
  unreadableLists: ["undo"],
};

// ---------- free up space: games and admin items ----------
// Invented games and sizes; texts match games.rs and admin.rs.

const game = (id: string, name: string, store: string, bytes: number | null, extra: Partial<GameRow> = {}): GameRow => ({
  id,
  name,
  store,
  bytes,
  sizeFrom: "steam",
  partial: false,
  lastPlayed: null,
  playedViaFx: false,
  running: false,
  via: "steam",
  ...extra,
});

const SPACE_GAMES: GameRow[] = [
  game("steam:4001", "Starfall Tactics", "Steam", 86.4 * GiB, { lastPlayed: NOW - 2 * D }),
  game("item:2", "Ember Road", "Epic Games", 61.2 * GiB, { sizeFrom: "epic", via: "epic", lastPlayed: NOW - 40 * D }),
  game("steam:4002", "Northwind Rally", "Steam", 48.9 * GiB, { lastPlayed: NOW - 190 * D }),
  game("item:3", "Hollow Signal", "GOG", 23.5 * GiB, { sizeFrom: "windows", via: "settings" }),
  game("item:6", "Copperline Racing", "Other", 12.8 * GiB, { sizeFrom: "folder", partial: true, via: "settings", lastPlayed: NOW - 12 * D, playedViaFx: true }),
  game("item:5", "Tidebreaker Online", "Xbox", null, { sizeFrom: "xbox", via: "settings", lastPlayed: NOW - 5 * D, playedViaFx: true }),
];

const SPACE_ADMIN: SpaceAdminReport = {
  adminOk: true,
  blocked: null,
  items: [
    {
      id: "hibernate-off",
      title: "Hibernation file",
      what: "Windows keeps a file about the size of part of your memory so the PC can hibernate.",
      after: "Turning hibernation off frees the file, but you lose Hibernate and Fast Startup. You can turn it back on here with one click.",
      bytes: 12.7 * GiB,
      unseen: null,
      undo: true,
    },
    {
      id: "delivery-opt",
      title: "Update sharing cache",
      what: "Windows updates and Store apps Windows keeps after downloading them, to share with other PCs (Delivery Optimization).",
      after: "Windows downloads again whatever it needs.",
      bytes: null,
      unseen: "FX can't see this size without administrator rights. The result shows how much free space changed.",
      undo: false,
    },
    {
      id: "components",
      title: "Old Windows update files",
      what: "Older copies of Windows parts that updates replaced. Windows' own tool (DISM) removes the ones nothing needs any more.",
      after: "Takes a few minutes, sometimes up to half an hour. Your installed updates stay.",
      bytes: null,
      unseen: "FX can't see this size: only Windows' tool can work it out, as it cleans. The result shows how much free space changed.",
      undo: false,
    },
  ],
};

/** FX installed for one user only: every item locked; hibernation already off. */
const SPACE_ADMIN_LOCKED: SpaceAdminReport = {
  adminOk: false,
  blocked:
    "FX isn't installed in Program Files, so it can't safely change settings for the whole PC. To use these, uninstall FX, then install it again and choose all users.",
  items: [
    {
      id: "hibernate-on",
      title: "Turn hibernation back on",
      what: "Hibernation is off on this PC, so Hibernate and Fast Startup aren't available.",
      after: "Brings back Hibernate and Fast Startup. Windows makes the hibernation file again, so it uses that space again.",
      bytes: null,
      unseen: null,
      undo: true,
    },
    ...SPACE_ADMIN.items.slice(1),
  ],
};

// ---------- game status (invented services, realms and key) ----------

const statusRow = (r: Partial<StatusRow> & Pick<StatusRow, "key" | "title">): StatusRow => ({
  level: "ok",
  summary: "All working.",
  parts: [],
  notes: [],
  source: "Example status page",
  unofficial: false,
  fromPc: false,
  link: null,
  checkedAt: NOW - 4 * 60,
  error: null,
  ...r,
});

const REALMS: StatusRow[] = [
  statusRow({ key: "realm:us:wow:101", title: "Silverbrook (US, Retail)", summary: "Realm is up.", notes: ["Population: High"], source: "Blizzard's realm list (your key)" }),
  statusRow({ key: "realm:us:wow:102", title: "Ashen Vale (US, Retail)", summary: "Realm is up.", notes: ["Population: Medium"], source: "Blizzard's realm list (your key)" }),
];

const STATUS: StatusOverview = {
  enabled: true,
  paused: null,
  games: [
    {
      row: statusRow({
        key: "example:ember",
        title: "Ember Road",
        level: "degraded",
        summary: "Some problems: Matchmaking.",
        parts: [
          { name: "Matchmaking", level: "degraded" },
          { name: "Login", level: "ok" },
        ],
        notes: ["Investigating: slow matchmaking in some regions."],
      }),
      items: [{ id: 2, name: "Ember Road", favorite: false }],
      region: null,
    },
    {
      row: statusRow({
        key: "example:hollow",
        title: "Hollow Signal (North America)",
        level: "notice",
        summary: "Working. Maintenance is planned.",
        notes: ["Scheduled maintenance tomorrow at 06:00."],
        source: "Example game feed",
        unofficial: true,
        checkedAt: NOW - 3 * H,
        error: "Couldn't reach the feed. Check your internet connection.",
      }),
      items: [{ id: 3, name: "Hollow Signal", favorite: false }],
      region: { game: "val", value: "na", choices: [{ id: "na", label: "North America" }, { id: "eu", label: "Europe" }] },
    },
    {
      row: statusRow({
        key: "example:starfall",
        title: "Starfall Tactics: relay network",
        summary: "Reached 9 of 10 relay sites. Nearest: Example City, 18 ms.",
        source: "Ping from your PC",
        fromPc: true,
      }),
      items: [{ id: 1, name: "Starfall Tactics", favorite: true }],
      region: null,
    },
    {
      row: statusRow({
        key: "wow:wow",
        title: "Tidebreaker Online (Retail)",
        summary: "2 starred realms up.",
        parts: REALMS.map((r) => ({ name: r.title, level: r.level })),
        source: "Blizzard's realm list (your key)",
      }),
      items: [{ id: 4, name: "Tidebreaker Online", favorite: true }],
      region: null,
    },
  ],
  dots: [
    { itemId: 1, level: "ok", title: "Starfall Tactics: relay network", summary: "Reached 9 of 10 relay sites.", checkedAt: NOW - 4 * 60, unofficial: false, fromPc: true },
    { itemId: 2, level: "degraded", title: "Ember Road", summary: "Some problems: Matchmaking.", checkedAt: NOW - 4 * 60, unofficial: false, fromPc: false },
    { itemId: 3, level: "notice", title: "Hollow Signal (North America)", summary: "Working. Maintenance is planned.", checkedAt: NOW - 3 * H, unofficial: true, fromPc: false },
    { itemId: 4, level: "ok", title: "Tidebreaker Online (Retail)", summary: "2 starred realms up.", checkedAt: NOW - 4 * 60, unofficial: false, fromPc: false },
  ],
  realms: REALMS,
  bnet: {
    hasKey: true,
    clientId: "ab12…yz89",
    region: "us",
    regions: ["us", "eu", "kr", "tw"].map((id) => ({ id, label: id.toUpperCase() })),
    flavors: [
      { id: "wow", label: "Retail" },
      { id: "wow_classic", label: "Classic" },
      { id: "wow_anniversary", label: "Classic Anniversary" },
      { id: "wow_classic_era", label: "Classic Era" },
    ],
    installed: ["wow"],
  },
};

const STATUS_OFF: StatusOverview = {
  enabled: false,
  paused: null,
  games: [],
  dots: [],
  realms: [],
  bnet: { ...STATUS.bnet, hasKey: false, clientId: null, installed: [] },
};

/** WoW installed, no key yet: the setup steps show. */
const STATUS_NO_KEY: StatusOverview = {
  ...STATUS,
  games: STATUS.games.map((g) =>
    g.row.key === "wow:wow" ? { ...g, row: { ...g.row, level: "unknown", summary: "Add your Battle.net key below to see realms.", parts: [], checkedAt: null } } : g,
  ),
  dots: STATUS.dots.filter((d) => d.itemId !== 4),
  realms: [],
  bnet: { ...STATUS.bnet, hasKey: false, clientId: null },
};

const REALM_LIST: RealmList = {
  region: "us",
  flavor: "wow",
  checkedAt: NOW - 60,
  realms: [
    { id: 102, name: "Ashen Vale", level: "ok", status: "Up", population: "Medium", queue: false },
    { id: 103, name: "Brightwater", level: "outage", status: "Down", population: "Low", queue: false },
    { id: 104, name: "Copperfen", level: "ok", status: "Up", population: "Full", queue: true },
    { id: 101, name: "Silverbrook", level: "ok", status: "Up", population: "High", queue: false },
  ],
};

// ---------- states ----------

const BASE: Responses = {
  get_items: ITEMS,
  get_settings: settings(),
  window_effect: "none",
  running_items: [],
  startup_notices: [],
  perf_status: null,
  game_info: [],
  scan_pc: [],
  ignored_count: 2,
  build_status: "official",
  optimizer_get_config: CONFIG,
  health_scan: HEALTHY_REPORT,
  compat_all: COMPAT,
  proof_results: HEALTHY_PROOFS,
  interventions_list: HEALTHY_CHANGES,
  perf_reports: HEALTHY_REPORTS,
  perf_baselines: NORMAL,
  perf_warm_up: [],
  wow_addon_status: [],
  perf_sight: { frameTiming: true, presentmon: true, laneDenied: false, wifi: true },
  dock_monitors: [{ name: "GALLERY-1", primary: true, width: 2560, height: 1440 }],
  dock_hotkey_error: null,
  telemetry_sample: { cpu: 37, gpu: 94, ram: 48, fps: 112, game: null },
  space_measure: SPACE,
  space_scan_status: SCAN_READY,
  space_layout: SPACE_MAP,
  debloat_scan: DEBLOAT,
  debloat_apps: DEBLOAT_APPS,
  // Free up space: games and admin items
  space_games: SPACE_GAMES,
  space_admin_measure: SPACE_ADMIN,
  // PC speed check
  pcspeed_preflight: PCSPEED_PREFLIGHT,
  pcspeed_status: PCSPEED_IDLE,
  pcspeed_history: pcspeedHistory(NOW),
  // Game status
  status_overview: STATUS,
  status_set_enabled: STATUS,
  status_set_watching: null,
  status_set_region: STATUS,
  status_realms: REALM_LIST,
  status_star_realm: STATUS,
  status_bnet_test: "Key works. 4 realms found in the Americas.",
  status_bnet_remove: STATUS_OFF,
  status_open_link: null,
  // Speed test UI
  ...SPEED_FIXTURES,
  speed_start: 12,
  speed_stop: null,
  speed_mlab_consent: null,
  speed_mlab_privacy: null,
  speed_delete: null,
  speed_export: "fx-speed-test.json",
};

const fixture = (patch: Partial<Responses>, extra: Partial<Omit<Fixture, "responses">> = {}): Fixture => ({
  responses: { ...BASE, ...patch },
  reject: [],
  events: [],
  autoCheck: true,
  ...extra,
});

export function getFixture(state: GalleryState, perf: boolean): Fixture {
  const f = FIXTURES[state]();
  f.responses.get_settings = { ...f.responses.get_settings, reducedMotion: perf };
  return f;
}

const FIXTURES: Record<GalleryState, () => Fixture> = {
  empty: () =>
    fixture(
      {
        get_items: [],
        ignored_count: 0,
        compat_all: {},
        proof_results: [],
        interventions_list: [],
        perf_reports: [],
        perf_baselines: [],
        space_measure: SPACE_EMPTY,
        space_scan_status: { state: "idle" },
        debloat_scan: { ...DEBLOAT_FRESH, startup: [] },
        debloat_apps: DEBLOAT_APPS.filter((a) => !a.removedByFx),
        // Game status
        status_overview: STATUS_OFF,
      },
      { autoCheck: false },
    ),
  healthy: () => fixture({ get_settings: settings({ measureGames: true }) }),
  learning: () =>
    fixture({
      get_settings: settings({ measureGames: true }),
      perf_reports: [HEALTHY_REPORTS[0], { ...HEALTHY_REPORTS[2], itemId: 3, game: "Hollow Signal", id: 104, createdAt: NOW - 4 * D, warmUp: "driver" }],
      perf_baselines: LEARNING,
      perf_sight: { frameTiming: false, presentmon: true, laneDenied: false, wifi: false },
      proof_results: [{ ...HEALTHY_PROOFS[0], verdict: "not_enough", games: [{ ...HEALTHY_PROOFS[0].games[0], verdict: "not_enough", afterN: 1, text: "1 of 2 sessions measured so far." }] }],
      // Game status
      status_overview: STATUS_NO_KEY,
    }),
  worse: () =>
    fixture({
      get_settings: settings({ measureGames: true }),
      health_scan: WORSE_REPORT,
      perf_reports: WORSE_REPORTS,
      perf_baselines: WORSE_BASELINES,
      proof_results: WORSE_PROOFS,
      interventions_list: WORSE_CHANGES,
      optimizer_get_config: { ...CONFIG, wifiScanHold: true },
      wow_addon_status: [{ itemId: 1, game: "Starfall Tactics", state: "outdated", older: true }],
      perf_warm_up: [{ itemId: 1, why: "driver" }],
      debloat_scan: DEBLOAT_WORSE,
    }),
  live: () =>
    fixture(
      {
        get_settings: settings({ measureGames: true }),
        running_items: [1],
        perf_status: LIVE,
        perf_reports: WIFI_REPORTS,
        health_scan: WORSE_REPORT,
        optimizer_get_config: { ...CONFIG, wifiScanHold: true },
        telemetry_sample: { cpu: 37, gpu: 94, ram: 52, fps: 112, game: "Starfall Tactics" },
        space_scan_status: { state: "scanning", id: 2, drive: "C:", folders: 184_220, bytes: 402 * GiB },
      },
      { events: [{ event: "perf-live", payload: { ...LIVE, measuredS: 196, fps: 109 } satisfies PerfLive }] },
    ),
  history: () => fixture({ get_settings: settings({ measureGames: true }), perf_reports: HISTORY_REPORTS, proof_results: HISTORY_PROOFS }),
  errors: () =>
    fixture(
      {},
      { reject: ["perf_reports", "proof_results", "interventions_list", "optimizer_get_config", "health_scan", "perf_baselines", "ignored_count", "space_measure", "space_scan_status", "debloat_scan", "debloat_apps"] },
    ),
};

// Free up space: games and admin items, per state (kept apart so the lists above stay as they were).
const SPACE_STATES: Partial<Record<GalleryState, (f: Fixture) => void>> = {
  empty: (f) => {
    f.responses.space_games = [];
    f.responses.space_admin_measure = SPACE_ADMIN_LOCKED;
  },
  live: (f) => {
    f.responses.space_games = SPACE_GAMES.map((g) => (g.name === "Starfall Tactics" ? { ...g, running: true } : g));
  },
  errors: (f) => {
    f.reject.push("space_games", "space_admin_measure");
  },
};
for (const [state, patch] of Object.entries(SPACE_STATES) as [GalleryState, (f: Fixture) => void][]) {
  const make = FIXTURES[state];
  FIXTURES[state] = () => {
    const f = make();
    patch(f);
    return f;
  };
}

// Speed test UI, per state: empty = idle on a metered line with no history; healthy = a test just done;
// learning = running; history = cut short by the server (what was measured kept), in the cooldown; live = blocked by a game, the last result an
// old Cloudflare one (saved before Cloudflare was removed); worse = a rough Wi-Fi result (CGNAT, partial public info); errors = the reads fail after a run
// the server refused.
const SPEED_STATES: Partial<Record<GalleryState, (f: Fixture) => void>> = {
  empty: (f) => {
    f.responses.speed_status = { state: "idle" };
    f.responses.speed_history = SPEED_HISTORY_EMPTY;
    f.responses.speed_preflight = SPEED_PREFLIGHT_METERED;
  },
  learning: (f) => {
    f.responses.speed_status = SPEED_RUNNING;
  },
  history: (f) => {
    f.responses.speed_status = SPEED_DONE_CUT;
    f.responses.speed_preflight = SPEED_PREFLIGHT_COOLDOWN;
    f.responses.speed_history = SPEED_HISTORY_CUT;
  },
  live: (f) => {
    f.responses.speed_status = { state: "idle" };
    f.responses.speed_preflight = SPEED_PREFLIGHT_GAME;
    f.responses.speed_history = SPEED_HISTORY_OLD;
  },
  worse: (f) => {
    f.responses.speed_status = SPEED_DONE_ROUGH;
    f.responses.speed_history = SPEED_HISTORY_ROUGH;
    f.responses.connection_info = CONNECTION_WIFI;
    f.responses.connection_public = PUBLIC_INFO_PARTIAL;
    f.responses.connection_times = CONNECTION_TIMES_CGNAT;
  },
  errors: (f) => {
    f.responses.speed_status = SPEED_STOPPED;
    f.reject.push("speed_preflight", "speed_history", "connection_info");
  },
};
for (const [state, patch] of Object.entries(SPEED_STATES) as [GalleryState, (f: Fixture) => void][]) {
  const make = FIXTURES[state];
  FIXTURES[state] = () => {
    const f = make();
    patch(f);
    return f;
  };
}
