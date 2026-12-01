// Typed wrappers around the Rust commands in src-tauri/src/commands.rs.
import { convertFileSrc, invoke } from "@tauri-apps/api/core";

export type Kind = "game" | "app";

export interface Item {
  id: number;
  name: string;
  kind: Kind;
  source: string;
  path: string | null;
  launchUri: string | null;
  args: string | null;
  workingDir: string | null;
  installDir: string | null;
  steamAppid: number | null;
  artworkPath: string | null;
  /** Wide art for the library reel (games only; FX picks it). */
  heroPath: string | null;
  /** The user's category; null = uncategorised. */
  category: string | null;
  iconPath: string | null;
  favorite: boolean;
  hidden: boolean;
  optimizeOnLaunch: boolean;
  totalPlaytimeSeconds: number;
  lastPlayed: number | null;
  addedAt: number;
}

export interface Candidate {
  key: string;
  name: string;
  kind: Kind;
  source: string;
  path: string | null;
  launchUri: string | null;
  args: string | null;
  workingDir: string | null;
  installDir: string | null;
  steamAppid: number | null;
  verified: boolean;
  /** On the ignore list; shown on the modal's Ignored tab so it can be restored. */
  ignored: boolean;
}

export interface ItemPatch {
  name?: string;
  kind?: Kind;
  args?: string | null;
  workingDir?: string | null;
  favorite?: boolean;
  hidden?: boolean;
  optimizeOnLaunch?: boolean;
  /** null or blank = no category. */
  category?: string | null;
}

export interface AppSettings {
  autoScanOnStartup: boolean;
  minimizeToTray: boolean;
  reducedMotion: boolean;
  steamgriddbKey: string;
  firstRunDone: boolean;
  theme: string;
  appearance: Appearance;
  checkForUpdates: boolean;
  dock: DockSettings;
  /** Measure games started from FX in the background (opt-in). */
  measureGames: boolean;
}

/** The optional Origami dock skin. Mirrors DockSettings in models.rs. */
export interface DockSettings {
  enabled: boolean;
  edge: "top" | "left" | "right";
  pos: number;
  monitor: string;
  pinned: boolean;
  minimal: boolean;
  size: number;
  hotkey: string;
  paper: "classic" | "theme" | "custom";
  color1: string;
  color2: string;
  color3: string;
  games: number;
  source: "recent" | "favorites";
  sounds: boolean;
  hideInGame: boolean;
  startHidden: boolean;
}

export interface WorkArea {
  name: string;
  x: number;
  y: number;
  w: number;
  h: number;
  scale: number;
}

export interface MonitorInfo {
  name: string;
  primary: boolean;
  width: number;
  height: number;
}

export interface Telemetry {
  cpu: number | null;
  gpu: number | null;
  ram: number | null;
  fps: number | null;
  game: string | null;
}

export interface Appearance {
  accent: string;
  accent2: string;
  background: string;
  glassOpacity: number;
  blur: number;
  cardRadius: number;
  cardSize: number;
  ambient: number;
  showCardTitles: boolean;
  font: string;
}

export interface ArtOption {
  url: string;
  thumb: string;
  source: string;
}

export type LaunchStateName = "optimizing" | "launching" | "running" | "exited" | "untracked" | "error";

export interface LaunchEvent {
  id: number;
  state: LaunchStateName;
  message: string | null;
}

export interface OptimizerConfig {
  powerPlanBoost: boolean;
  beforeCommand: string;
  afterCommand: string;
  scanCommand: string;
  commandTimeoutSecs: number;
  /** Pause background Wi-Fi searches while a boosted Standard game plays over Wi-Fi. */
  wifiScanHold: boolean;
}

export type HealthStatus = "critical" | "warn" | "good" | "info";

export interface HealthAction {
  label: string;
  /** Fix id for `fix`, a URI for `link`. */
  target: string;
}

export interface HealthCheck {
  id: string;
  category: string;
  title: string;
  value: string;
  status: HealthStatus;
  why: string;
  fix: HealthAction | null;
  /** Fix id that can be undone, when one of our fixes is in effect. */
  undo: string | null;
  link: HealthAction | null;
  steps: string[];
}

export interface HealthReport {
  summary: { label: string; value: string }[];
  checks: HealthCheck[];
}

export interface PerfLive {
  itemId: number;
  game: string;
  phase: "waiting" | "warming" | "measuring";
  measuredS: number;
  gpu: number | null;
  cpu: number | null;
  thread: number | null;
  inFront: boolean;
  idle: boolean;
  /** Frames per second over the last couple of seconds; null without frame timing. */
  fps: number | null;
  /** Measuring in the background during normal play. */
  auto: boolean;
  /** Wi-Fi readings are being recorded right now. */
  wifi: boolean;
  /** The Wi-Fi scan hold is on right now. */
  scanHold: boolean;
  /** First full session since a graphics driver or game update: it won't count toward the normal range. */
  warmUp?: "driver" | "game" | "driver_game" | null;
  /** The game's connection, while FX hears it: round trip, and a rare pause in its data that just ended. `steady`: enough seen, pauses rare, none just now. */
  net?: { rttMs: number | null; pauseMs: number | null; steady: boolean } | null;
}

/** Which of the bottleneck check's readings work on this PC (perfcheck/sight.rs). */
export interface PerfSight {
  /** The user may read graphics events in this sign-in session. */
  frameTiming: boolean;
  /** PresentMon is next to the app. */
  presentmon: boolean;
  /** Windows refused the network lane earlier in this run. */
  laneDenied: boolean;
  /** A Wi-Fi adapter is present. */
  wifi: boolean;
}

export interface PerfDone {
  itemId: number;
  game: string;
  reportId: number | null;
  message: string | null;
  /** A background session: update quietly, no toast. */
  auto: boolean;
}

/** Fullscreen optimizations for one game (gameflags.rs). */
export interface FsoState {
  /** FX knows the game's program file. */
  eligible: boolean;
  /** Off for this game, by anyone. */
  off: boolean;
  /** FX turned them off and can turn them back on. */
  byFx: boolean;
}

/** One game's normal session-to-session range (proof.rs Floor). */
export interface NoiseFloor {
  fps: number;
  low: number;
  /** Frames over 50 ms a minute. */
  hitch: number;
  wide: boolean;
}

export interface Baseline {
  itemId: number;
  game: string;
  sessions: number;
  needed: number;
  avgFps: number | null;
  /** Medians of recent sessions' 1% low and frames over 50 ms a minute. Shown only. */
  low1Fps?: number | null;
  hitchesPerMin?: number | null;
  floor: NoiseFloor | null;
  /** Learning restarted because the game's graphics settings changed. */
  settingsChanged: boolean;
  /** Typical input-to-screen latency over recent sessions, ms; only for games that report it. */
  latencyMs?: number | null;
  /** The latest full session was a warm-up after an update and didn't count. */
  lastWarmUp?: boolean;
  /** Shadow only: session-to-session spread within one kind of moment, next to the whole-session spread. Not used for verdicts. */
  likeForLike?: { kind: "gpu" | "cpu" | "balanced"; sessions: number; fps: number; allFps: number } | null;
  /** Display only: the last session's hitches an hour against the game's usual allowance, and which frame times were slower than usual. */
  smoothness?: { allowancePerHour: number; lastPerHour: number; slower: ("typical" | "low1" | "low01")[] } | null;
  /** Apps that ran in clearly worse sessions. A pattern, not a cause. */
  appPatterns?: { app: string; withN: number; withoutN: number; with: SessionMetrics; without: SessionMetrics }[];
}

export interface PerfFinding {
  id: string;
  important: boolean;
  title: string;
  detail: string;
  steps: string[];
  link: string | null;
}

export interface PerfPoint {
  t: number;
  gpu: number | null;
  thread: number | null;
  cpu: number | null;
  counted: boolean;
  /** Missing in reports made before frame timing existed. */
  fps?: number | null;
  worstMs?: number | null;
  stutters?: number;
  /** Wi-Fi background scans that finished in this stretch. */
  scans?: number;
  /** Part of this stretch was a wait for game data (only when such waits were rare that session). */
  wait?: boolean;
}

/** Medians over a group of sessions. */
export interface SessionMetrics {
  avgFps: number;
  low1Fps: number;
  hitchesPerMin: number;
}

export interface FrameStats {
  avgFps: number;
  low1Fps: number;
  low01Fps: number;
  medianMs: number;
  stutters: number;
  stuttersPerMin: number;
  frames: number;
  /** Frames of 50 / 100 ms or more a minute; missing in older reports. */
  over50PerMin?: number | null;
  over100PerMin?: number | null;
}

export type PerfVerdict = "gpu" | "cpu" | "capped" | "mixed" | "unknown" | "too_short";

export interface Presentation {
  /** Share (0-1) of frames where the graphics card was busy for most of the frame. */
  gpuLimitedShare?: number | null;
  /** Share (0-1) of frames where the card sat idle waiting on the game (its work or its own cap). */
  cardWaitedShare?: number | null;
  /** Share (0-1) of frames where the game was held back handing the frame over (V-Sync, a cap, a full queue). */
  heldShare?: number | null;
  /** Share (0-1) of frames that never reached the screen. */
  droppedShare?: number | null;
  presentMode?: string | null;
  presentModeShare?: number | null;
  shownFps?: number | null;
  shownLow1Fps?: number | null;
  /** Typical change in on-screen time between neighbouring frames, ms. */
  pacingMs?: number | null;
  /** Input-to-screen latency from the game's own markers, ms (typical, slowest 5%). */
  latencyMs?: number | null;
  latencyP95Ms?: number | null;
  /** How far shown motion was from the game's clock, ms (typical, worst 5%). */
  animErrorMs?: number | null;
  animErrorP95Ms?: number | null;
  /** Driver frame generation seen (Intel or AMD; NVIDIA's isn't reported) and the share of frames it made. */
  frameGen?: string | null;
  frameGenShare?: number | null;
}

export interface Readings {
  gpu?: number | null;
  cpu?: number | null;
  thread?: number | null;
  disk?: number | null;
  hardFaults?: number | null;
  dpc?: number | null;
  perfLimit?: number | null;
  ram?: number | null;
  /** dBm. */
  wifiSignal?: number | null;
  /** Share of Wi-Fi frames resent or lost, 0-100. */
  wifiRetry?: number | null;
  /** Round-trip time of the game's connections, ms. */
  netRtt?: number | null;
  /** Longest wait for the game's incoming data that ended in that second, ms. */
  netPause?: number | null;
}

export interface StutterMoment {
  t: number;
  stutters: number;
  worstMs: number;
  at: Readings;
  topProgram?: string | null;
  topProgramCpu?: number | null;
  /** A Wi-Fi scan ran around then; null when not on Wi-Fi. */
  wifiScan?: boolean | null;
  /** What stood out in that second (fixed labels, blackbox.rs). Missing in older reports. */
  signs?: string[];
  /** What that second's slowest frame was waiting on, when PresentMon said (frames.rs `FrameKind`). */
  slowFrame?: "card_busy" | "card_waited" | "held" | "unclear";
  /** It happened during a wait for game data this long, ms. Seen together; not a cause. */
  waitMs?: number;
}

export interface BlackBox {
  /** Medians over the counted gameplay seconds. */
  usual: Readings;
  moments: StutterMoment[];
}

export interface PerfReport {
  id: number;
  itemId: number;
  game: string;
  createdAt: number;
  partial: boolean;
  sessionS: number;
  measuredS: number;
  verdict: PerfVerdict;
  confidence: "high" | "medium" | "low";
  headline: string;
  summary: string;
  tips: string[];
  shares: { gpu: number; cpu: number; capped: number; balanced: number; unknown: number };
  stats: {
    cpuName: string;
    gpuName: string | null;
    avgGpu: number | null;
    avgCpu: number | null;
    avgThread: number | null;
    peakVram: number | null;
    peakRam: number | null;
    frames?: FrameStats | null;
    /** FX's own processor use while measuring, % of the whole PC. */
    fxCpu?: number | null;
    /** FX's own peak memory in MB (with its WebView and PresentMon). */
    fxMemMb?: number | null;
    /** How frames reached the screen (PresentMon). Measured and shown only. */
    presentation?: Presentation | null;
    /** Average % the processor was held below its rated speed. */
    avgPerfLimit?: number | null;
    /** Average % of processor time in driver DPCs. */
    avgDpc?: number | null;
    /** Average pages read from disk per second (hard page faults). */
    avgHardFaults?: number | null;
    /** Most shared (system) memory the game's graphics card used, MB. */
    peakSharedVramMb?: number | null;
    /** Typical Wi-Fi signal (dBm) while playing over Wi-Fi. */
    wifiSignal?: number | null;
    /** Typical share of Wi-Fi frames resent or lost, %. */
    wifiRetry?: number | null;
    /** Network searches Wi-Fi finished while playing; absent when not on Wi-Fi. */
    wifiSearches?: number | null;
    /** Counted seconds on Wi-Fi with the scan hold on; absent when not on Wi-Fi. */
    wifiHoldS?: number | null;
    /** Typical round-trip time of the game's connections, ms. */
    netRttMs?: number | null;
    /** Longest wait between two pieces of data reaching the game, ms. */
    netPauseMs?: number | null;
    /** Times the game's connections resent data. */
    netResends?: number | null;
  };
  findings: PerfFinding[];
  notes: string[];
  timeline: PerfPoint[];
  /** What the PC was doing in the worst stutter seconds. Shown only. */
  blackBox?: BlackBox | null;
  /** "ok" | "not_enabled" | "missing" | "failed"; empty or missing in older reports. */
  frameTiming?: string;
  /** Measured automatically during normal play. */
  auto?: boolean;
  /** WoW only: time per frame by addon, from the FX companion addon. */
  addons?: AddonStats | null;
  /** WoW only: the kind of place the player was in, from the FX companion addon. Never a place's name. */
  places?: Place[];
  /** First session after a graphics driver or game update: "driver" | "game" | "driver_game". Not counted. */
  warmUp?: string | null;
  /** FPS change from the first to the last third of a long session. Shown only. */
  drift?: Drift | null;
  /** Known overlay and background apps that ran beside the game for a minute or more. Missing in older reports. */
  apps?: string[] | null;
}

export interface Drift {
  /** Fraction: -0.12 is 12% lower at the end. */
  fpsChange: number;
  /** Percentage-point rises that came with falling FPS. */
  perfLimitUp?: number | null;
  ramUp?: number | null;
  vramUp?: number | null;
}

/** One addon's time per frame over a WoW session, from WoW's own profiler. */
export interface AddonTime {
  name: string;
  avgMs: number;
  peakMs: number;
  /** 0 when there were no boss encounters. */
  bossMs: number;
}

export interface AddonStats {
  /** UI loads combined (each login or /reload). */
  loads: number;
  profilerOn: boolean;
  /** Average frame time counted by the FX addon, ms. */
  frameMs: number | null;
  totalMs: number;
  addons: AddonTime[];
  /** Addons with time that weren't listed. */
  more: number;
}

export interface WowAddonStatus {
  itemId: number;
  game: string;
  state: "missing" | "outdated" | "installed" | "foreign";
  /** Outdated because FX has a newer addon, not only a WoW patch. */
  older?: boolean;
}

/** A game whose next session will likely be a warm-up (proof.rs). */
export interface WarmHint {
  itemId: number;
  why: "driver" | "game" | "driver_game";
}

export type PlaceKind = "city" | "world" | "dungeon" | "raid" | "pvp";

/** A stretch of a WoW session in one kind of place (wow_addon.rs). Seconds since the game started. */
export interface Place {
  from: number;
  to: number;
  kind: PlaceKind;
}

export type ProofVerdict = "helped" | "no_change" | "worse" | "not_enough";

export interface ProofGame {
  itemId: number;
  game: string;
  verdict: ProofVerdict;
  beforeN: number;
  afterN: number;
  text: string;
  caveat: string | null;
  afterIds: number[];
}

export interface ProofResult {
  experiment: { id: number; fix: string; label: string; itemId: number | null; appliedAt: number; undoneAt: number | null };
  verdict: ProofVerdict;
  games: ProofGame[];
  canUndo: boolean;
}

export interface CommandOutput {
  code: number | null;
  stdout: string;
  stderr: string;
  timedOut: boolean;
}

/** One edition of a game installed in the same folder (WoW Retail, Classic...). */
export interface GameVariant {
  product: string;
  name: string;
  version: string | null;
  selected: boolean;
  updateTo: string | null;
}

export interface ItemInfo {
  itemId: number;
  version: string | null;
  variants: GameVariant[];
  /** Update pending for what Play starts. */
  update: { store: "battlenet" | "steam"; latest: string | null } | null;
}

export interface UpdateAlert {
  itemId: number;
  game: string;
  store: "battlenet" | "steam";
  latest: string | null;
}

export const api = {
  dockMonitor: () => invoke<WorkArea | null>("dock_monitor"),
  dockMonitors: () => invoke<MonitorInfo[]>("dock_monitors"),
  dockPlace: (x: number, y: number, w: number, h: number) => invoke<void>("dock_place", { x, y, w, h }),
  dockFocus: (on: boolean) => invoke<void>("dock_focus", { on }),
  dockPatch: (patch: { edge?: string; pos?: number; pinned?: boolean }) => invoke<void>("dock_patch", patch),
  dockHotkeyError: () => invoke<string | null>("dock_hotkey_error"),
  telemetry: () => invoke<Telemetry>("telemetry_sample"),
  getItems: () => invoke<Item[]>("get_items"),
  updateItem: (id: number, patch: ItemPatch) => invoke<Item>("update_item", { id, patch }),
  removeItem: (id: number, ignore: boolean) => invoke<void>("remove_item", { id, ignore }),
  unhideAll: () => invoke<number>("unhide_all"),
  /** Resolves to a notice when another installed version had to be started. */
  launchItem: (id: number) => invoke<string | null>("launch_item", { id }),
  gameInfo: () => invoke<ItemInfo[]>("game_info"),
  checkUpdatesNow: () => invoke<{ info: ItemInfo[]; enabled: boolean; asked: number; failed: number }>("check_updates_now"),
  setVariant: (id: number, product: string) => invoke<Item>("set_variant", { id, product }),
  openStore: (id: number) => invoke<void>("open_store", { id }),
  runningItems: () => invoke<number[]>("running_items"),
  openLocation: (id: number) => invoke<void>("open_location", { id }),

  scanPc: () => invoke<Candidate[]>("scan_pc"),
  scanFolder: (path: string) => invoke<Candidate[]>("scan_folder", { path }),
  importCandidates: (candidates: Candidate[]) => invoke<Item[]>("import_candidates", { candidates }),
  ignoreCandidates: (candidates: Candidate[]) => invoke<void>("ignore_candidates", { candidates }),
  unignoreCandidates: (keys: string[]) => invoke<void>("unignore_candidates", { keys }),
  clearIgnored: () => invoke<number>("clear_ignored"),
  ignoredCount: () => invoke<number>("ignored_count"),
  addManual: (path: string) => invoke<Item>("add_manual", { path }),
  candidateIcon: (path: string) => invoke<string | null>("candidate_icon", { path }),

  artworkOptions: (id: number) => invoke<ArtOption[]>("artwork_options", { id }),
  setArtworkUrl: (id: number, url: string) => invoke<Item>("set_artwork_url", { id, url }),
  setArtworkFile: (id: number, path: string) => invoke<Item>("set_artwork_file", { id, path }),
  clearArtwork: (id: number) => invoke<Item>("clear_artwork", { id }),
  refetchArtwork: (id: number) => invoke<void>("refetch_artwork", { id }),
  fillMissingArtwork: () => invoke<number>("fill_missing_artwork"),

  getSettings: () => invoke<AppSettings>("get_settings"),
  saveSettings: (settings: AppSettings) => invoke<AppSettings>("save_settings", { settings }),
  windowEffect: () => invoke<"mica" | "acrylic" | "none">("window_effect"),
  startupNotices: () => invoke<string[]>("startup_notices"),

  optimizerGetConfig: () => invoke<OptimizerConfig>("optimizer_get_config"),
  optimizerSaveConfig: (config: OptimizerConfig) => invoke<OptimizerConfig>("optimizer_save_config", { config }),
  healthScan: () => invoke<HealthReport>("health_scan"),
  healthApplyFix: (id: string) => invoke<void>("health_apply_fix", { id }),
  healthUndoFix: (id: string) => invoke<void>("health_undo_fix", { id }),
  gameFsoState: (id: number) => invoke<FsoState>("game_fso_state", { id }),
  gameFsoSet: (id: number, off: boolean) => invoke<FsoState>("game_fso_set", { id, off }),
  proofResults: () => invoke<ProofResult[]>("proof_results"),
  showMainWindow: () => invoke<void>("show_main_window"),
  compatAll: () => invoke<Record<number, Compat>>("compat_all"),
  interventions: () => invoke<Intervention[]>("interventions_list"),
  proofUndo: (id: number) => invoke<void>("proof_undo", { id }),
  proofDismiss: (id: number) => invoke<void>("proof_dismiss", { id }),
  healthOpenLink: (target: string) => invoke<void>("health_open_link", { target }),
  /** Returns "attached" (game already running) or "launching". */
  perfStart: (id: number) => invoke<"attached" | "launching">("perf_start", { id }),
  perfStop: () => invoke<void>("perf_stop"),
  perfStatus: () => invoke<PerfLive | null>("perf_status"),
  perfReports: () => invoke<PerfReport[]>("perf_reports"),
  /** Saves the Wi-Fi log where the player picks: the number of sessions, or null if cancelled. */
  wifiLogSave: () => invoke<number | null>("wifi_log_save"),
  perfDeleteReport: (id: number) => invoke<void>("perf_delete_report", { id }),
  perfBaselines: () => invoke<Baseline[]>("perf_baselines"),
  perfWarmUp: () => invoke<WarmHint[]>("perf_warm_up"),
  perfSight: () => invoke<PerfSight>("perf_sight"),
  wowAddonStatus: () => invoke<WowAddonStatus[]>("wow_addon_status"),
  /** Installs or updates (install: true) or removes the FX addon. */
  wowAddonSet: (id: number, install: boolean) => invoke<WowAddonStatus>("wow_addon_set", { id, install }),
  optimizerRunScanCommand: () => invoke<CommandOutput>("optimizer_run_scan_command"),
};

/** URL the webview can load for a cached local image. */
export function fileUrl(path: string | null | undefined): string | null {
  if (!path) return null;
  return convertFileSrc(path);
}

/** Small Steam capsule used as a preview in the discovery modal. */
export function steamCapsule(appid: number): string {
  return `https://shared.akamai.steamstatic.com/store_item_assets/steam/apps/${appid}/capsule_184x69.jpg`;
}

export function errorText(e: unknown): string {
  if (typeof e === "string") return e;
  if (e instanceof Error) return e.message;
  return JSON.stringify(e);
}

/** Per-game compatibility policy (see src-tauri/src/compat.rs). */
export type Compat = {
  policy: "standard" | "strict";
  antiCheat: { name: string; certainty: "detected" | "possible"; evidence: string }[];
  reason: string;
};

/** One row of "What FX changed" (see src-tauri/src/interventions.rs). */
export type Intervention = {
  id: number;
  at: number;
  itemId: number | null;
  action: string;
  event: "applied" | "reverted" | "skipped" | "failed";
  scope: "session" | "persistent";
  authorization: "setting" | "click" | "policy";
  reason: string;
  expected: string;
  rollback: string;
  outcome: string | null;
  experimentId: number | null;
};
