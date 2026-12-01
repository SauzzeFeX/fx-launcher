// Search finds features: every setting and tool search can open, and where it lives.
// Each entry's target element carries data-find="<id>" (the `find` prop on Section and
// Toggle, or the attribute itself); src/lib/jump.ts opens the page and tab, then scrolls
// to it. The gallery's findcheck=1 mode (src/dev/gallery.tsx) fails on an entry whose
// element never renders. Type-only imports, so Node can load this file on its own.
import type { DebloatTab, PcTab, SpaceTab, View } from "./store";

interface Entry {
  id: string;
  label: string;
  /** Where it lives, as the page and tab names read. */
  where: string;
  /** A setting changes how FX or Windows behaves; a tool is something you run or look at. */
  kind: "setting" | "tool";
  /** Other words people type for it. Matched as whole words or word starts, like the label. */
  keywords: readonly string[];
  /** `tab` is the Debloat or Free up space tab. */
  target: { view: View; pcTab?: PcTab; tab?: DebloatTab | SpaceTab };
  /** The PC health card it points at (a check id from health.rs); cards exist only after Check my PC. */
  card?: string;
  /** Why it may not be on screen, said when search lands on the tab without it. */
  missing?: string;
}

const PC = "module:optimizer" as const;
const DEBLOAT = "module:debloat" as const;
const SPACE = "module:space" as const;
const AFTER_CHECK = "This shows after Check my PC, on the PC health tab.";
const NEEDS_WOW = "This shows when World of Warcraft is in your library or a Battle.net key is saved.";

export const FEATURES = [
  // ---------- PC Health: PC health tab ----------
  { id: "pc-speed", label: "PC speed check", where: "PC Health › PC health", kind: "tool", target: { view: PC, pcTab: "health" },
    keywords: ["speed check", "benchmark", "disk", "drive", "ssd", "nvme", "processor", "cpu", "memory", "ram", "bandwidth", "pcie", "gpu link", "throttling", "test"] },
  { id: "what-fx-sees", label: "What FX can see on this PC", where: "PC Health › PC health", kind: "tool", target: { view: PC, pcTab: "health" },
    keywords: ["frame timing", "presentmon", "sensors", "permissions", "wifi", "addon"] },
  { id: "game-mode", label: "Game Mode", where: "PC Health › PC health", kind: "setting", target: { view: PC, pcTab: "health" }, card: "gamemode", missing: AFTER_CHECK,
    keywords: ["windows", "priority", "gaming"] },
  { id: "power-plan", label: "Power plan", where: "PC Health › PC health", kind: "setting", target: { view: PC, pcTab: "health" }, card: "power", missing: AFTER_CHECK,
    keywords: ["high performance", "balanced", "battery", "power"] },
  { id: "gpu-scheduling", label: "Hardware-accelerated GPU scheduling", where: "PC Health › PC health", kind: "setting", target: { view: PC, pcTab: "health" }, card: "hags", missing: AFTER_CHECK,
    keywords: ["hags", "graphics", "gpu", "scheduling", "frame generation", "dlss"] },
  { id: "background-recording", label: "Background recording", where: "PC Health › PC health", kind: "setting", target: { view: PC, pcTab: "health" }, card: "gamedvr", missing: AFTER_CHECK,
    keywords: ["game dvr", "game bar", "capture", "record", "xbox"] },
  { id: "mouse-acceleration", label: "Mouse acceleration", where: "PC Health › PC health", kind: "setting", target: { view: PC, pcTab: "health" }, card: "mouseaccel", missing: AFTER_CHECK,
    keywords: ["enhance pointer precision", "aim", "mouse", "sensitivity"] },
  { id: "graphics-driver", label: "Graphics driver", where: "PC Health › PC health", kind: "tool", target: { view: PC, pcTab: "health" }, card: "gpu-driver", missing: AFTER_CHECK,
    keywords: ["gpu", "nvidia", "amd", "intel", "radeon", "geforce", "update driver"] },
  { id: "memory-integrity", label: "Memory Integrity (Core isolation)", where: "PC Health › PC health", kind: "setting", target: { view: PC, pcTab: "health" }, card: "memintegrity", missing: AFTER_CHECK,
    keywords: ["hvci", "vbs", "virtualization", "core isolation", "security"] },
  { id: "refresh-rate", label: "Monitor refresh rate", where: "PC Health › PC health", kind: "setting", target: { view: PC, pcTab: "health" }, card: "refresh-0", missing: AFTER_CHECK,
    keywords: ["hz", "hertz", "display", "monitor", "screen", "144", "165", "240"] },

  // ---------- PC Health: Game sessions ----------
  { id: "bottleneck-check", label: "Bottleneck check", where: "PC Health › Game sessions", kind: "tool", target: { view: PC, pcTab: "sessions" },
    keywords: ["play & check", "fps", "stutter", "lag", "cpu", "gpu", "processor", "graphics card", "frames", "benchmark", "measure"] },
  { id: "measure-games", label: "Measure my games while I play", where: "PC Health › Game sessions", kind: "setting", target: { view: PC, pcTab: "sessions" },
    keywords: ["measured session", "background", "automatic", "record", "sessions"] },

  // ---------- PC Health: Changes ----------
  { id: "did-it-help", label: "Did it help?", where: "PC Health › Changes", kind: "tool", target: { view: PC, pcTab: "changes" },
    keywords: ["compare", "before", "after", "results", "proof", "fix"] },
  { id: "change-log", label: "What FX changed", where: "PC Health › Changes", kind: "tool", target: { view: PC, pcTab: "changes" },
    keywords: ["undo", "history", "log", "revert", "changes"] },

  // ---------- PC Health: Network ----------
  { id: "speed-test", label: "Internet speed test", where: "PC Health › Network", kind: "tool", target: { view: PC, pcTab: "network" },
    keywords: ["speed test", "internet", "download", "upload", "ping", "jitter", "latency", "mbps", "bandwidth", "bufferbloat"] },
  { id: "your-connection", label: "Your connection", where: "PC Health › Network", kind: "tool", target: { view: PC, pcTab: "network" },
    keywords: ["ip address", "public ip", "provider", "isp", "dns", "router", "gateway", "ipv6", "cgnat", "adapter"] },
  { id: "wifi-scan-hold", label: "Pause Wi-Fi network searches while playing", where: "PC Health › Network", kind: "setting", target: { view: PC, pcTab: "network" },
    keywords: ["wifi", "scan hold", "lag spikes", "background scan", "wireless"] },
  { id: "wifi-log", label: "Wi-Fi while you played", where: "PC Health › Network", kind: "tool", target: { view: PC, pcTab: "network" },
    keywords: ["wifi", "save wifi log", "signal", "wireless"] },

  // ---------- PC Health: Game boost ----------
  { id: "high-performance", label: "High Performance while playing", where: "PC Health › Game boost", kind: "setting", target: { view: PC, pcTab: "boost" },
    keywords: ["power plan", "boost", "performance"] },
  { id: "boosted-games", label: "Boosted games", where: "PC Health › Game boost", kind: "setting", target: { view: PC, pcTab: "boost" },
    keywords: ["boost", "per game", "launch", "commands off"] },
  { id: "own-tools", label: "Connect your own tools", where: "PC Health › Game boost", kind: "tool", target: { view: PC, pcTab: "boost" },
    keywords: ["advanced", "scripts", "commands", "before launch", "after", "scan tool"] },

  // ---------- PC Health: Servers ----------
  { id: "game-servers", label: "Game server status", where: "PC Health › Servers", kind: "tool", target: { view: PC, pcTab: "servers" },
    keywords: ["check game servers", "servers", "status", "outage", "down", "maintenance", "online"] },
  { id: "wow-realms", label: "World of Warcraft realms", where: "PC Health › Servers", kind: "tool", target: { view: PC, pcTab: "servers" }, missing: NEEDS_WOW,
    keywords: ["wow", "realm", "realms", "blizzard", "warcraft"] },
  { id: "battlenet-key", label: "Battle.net key", where: "PC Health › Servers", kind: "setting", target: { view: PC, pcTab: "servers" }, missing: NEEDS_WOW,
    keywords: ["battlenet", "blizzard", "api key", "client id", "secret"] },

  // ---------- Debloat ----------
  { id: "debloat-ads", label: "Ads and suggestions", where: "Debloat › Windows settings", kind: "setting", target: { view: DEBLOAT, tab: "settings" },
    keywords: ["ads", "advertising", "tips", "start menu", "lock screen", "recommendations", "recommended", "copilot button", "web results", "explorer", "bloat"] },
  { id: "debloat-privacy", label: "Privacy and data sent to Microsoft", where: "Debloat › Windows settings", kind: "setting", target: { view: DEBLOAT, tab: "settings" },
    keywords: ["telemetry", "tracking", "advertising id", "diagnostics", "location", "activity history", "speech", "typing", "feedback"] },
  { id: "debloat-ai", label: "AI features", where: "Debloat › Windows settings", kind: "setting", target: { view: DEBLOAT, tab: "settings" },
    keywords: ["copilot", "recall", "click to do", "snapshots", "paint"] },
  { id: "debloat-background", label: "Background downloads", where: "Debloat › Windows settings", kind: "setting", target: { view: DEBLOAT, tab: "settings" },
    keywords: ["delivery optimization", "update sharing", "sharing updates", "bandwidth"] },
  { id: "startup-programs", label: "Programs that start with Windows", where: "Debloat › Startup", kind: "setting", target: { view: DEBLOAT, tab: "startup" },
    keywords: ["startup", "boot", "autostart", "autorun", "task manager"] },
  { id: "windows-apps", label: "Apps that came with Windows", where: "Debloat › Apps", kind: "tool", target: { view: DEBLOAT, tab: "apps" },
    keywords: ["bloatware", "uninstall", "remove apps", "preinstalled", "store apps"] },
  { id: "debloat-skip", label: "Tweaks FX won't make", where: "Debloat › What we skip", kind: "tool", target: { view: DEBLOAT, tab: "skip" },
    keywords: ["myths", "nagle", "sysmain", "superfetch", "registry tweaks", "skip"] },

  // ---------- Free up space ----------
  { id: "space-clean", label: "Clean up leftovers", where: "Free up space › Clean up", kind: "tool", target: { view: SPACE, tab: "clean" },
    keywords: ["temp", "temporary files", "cache", "junk", "recycle bin", "shader cache", "crash reports", "driver installers", "disk space", "storage"] },
  { id: "space-admin", label: "Windows cleanup that needs administrator rights", where: "Free up space › Clean up", kind: "tool", target: { view: SPACE, tab: "clean" },
    missing: "This shows after Free up space finishes measuring, when Windows has files only an administrator can remove.",
    keywords: ["admin", "hibernation", "hiberfil", "windows old", "update files", "update sharing cache", "component store"] },
  { id: "disk-map", label: "What's using space", where: "Free up space › What's using space", kind: "tool", target: { view: SPACE, tab: "map" },
    keywords: ["disk map", "folder sizes", "largest folders", "treemap", "storage", "drive"] },
  { id: "space-games", label: "Games by size", where: "Free up space › Games", kind: "tool", target: { view: SPACE, tab: "games" },
    keywords: ["game sizes", "uninstall games", "installed games", "largest games", "storage"] },

  // ---------- Settings ----------
  { id: "scan-on-startup", label: "Scan for new games on startup", where: "Settings › General", kind: "setting", target: { view: "settings" },
    keywords: ["scan", "detect", "auto", "find games"] },
  { id: "close-to-tray", label: "Close to system tray", where: "Settings › General", kind: "setting", target: { view: "settings" },
    keywords: ["tray", "minimize", "minimise", "background", "close button"] },
  { id: "game-updates", label: "Tell me when a game has an update", where: "Settings › General", kind: "setting", target: { view: "settings" },
    keywords: ["updates", "patch", "notification", "version"] },
  { id: "origami-dock", label: "Origami dock", where: "Settings › Origami dock", kind: "setting", target: { view: "settings" },
    keywords: ["dock", "sidebar", "edge", "hotkey", "shortcut", "paper"] },
  { id: "steamgriddb-key", label: "SteamGridDB API key", where: "Settings › Artwork", kind: "setting", target: { view: "settings" },
    keywords: ["artwork", "covers", "api key", "steamgriddb", "images"] },
  { id: "fetch-artwork", label: "Fetch missing artwork", where: "Settings › Artwork", kind: "tool", target: { view: "settings" },
    keywords: ["artwork", "covers", "images", "download"] },
  { id: "hidden-items", label: "Hidden and ignored items", where: "Settings › Library", kind: "setting", target: { view: "settings" },
    keywords: ["unhide", "hidden", "ignore list", "ignored", "review ignored"] },
  { id: "fx-updates", label: "Check for FX Launcher updates", where: "Settings › About", kind: "tool", target: { view: "settings" },
    keywords: ["update", "version", "about", "licence", "license"] },

  // ---------- Appearance ----------
  { id: "theme", label: "Theme and colors", where: "Appearance › Theme", kind: "setting", target: { view: "appearance" },
    keywords: ["theme", "colours", "accent", "background", "font", "blur", "opacity", "card size", "corner radius", "ambient glow", "marquee", "aurora"] },
  { id: "performance-mode", label: "Reduced Motion / Performance Mode", where: "Appearance › Motion", kind: "setting", target: { view: "appearance" },
    keywords: ["animations", "motion", "low end", "older gpu", "tilt", "glow"] },
  { id: "card-titles", label: "Show names and playtime under cards", where: "Appearance › Theme", kind: "setting", target: { view: "appearance" },
    keywords: ["titles", "names", "playtime", "cards"] },
] as const satisfies readonly Entry[];

export type Feature = (typeof FEATURES)[number];
/** Every id a `find` prop can name; a typo is a type error. */
export type FindId = Feature["id"];

export const featureById = (id: FindId): Entry => FEATURES.find((f) => f.id === id)!;

/** The id for a PC health card, so the card can carry data-find. */
export const findForCheck = (checkId: string): FindId | undefined => FEATURES.find((f) => "card" in f && f.card === checkId)?.id;

const split = (s: string) => s.toLowerCase().split(/[^a-z0-9]+/).filter(Boolean);
/** "Wi-Fi" and "Battle.net" read as one word too, so "wifi" and "battlenet" find them. */
const joined = (s: string) => s.replace(/(?<=[a-z0-9])[-.'’](?=[a-z0-9])/gi, "");
const words = (s: string) => [...new Set([...split(s), ...split(joined(s))])];

/**
 * Settings and tools for what was typed. Every typed word must be a whole word or
 * the start of one in the label, keywords or place ("spe" finds "speed", "eed" finds
 * nothing). Label words count most, then keywords, then the place. The place only
 * adds to a match: "settings" alone opens the Settings page (a command), not every
 * setting whose place reads "Windows settings". One-letter words are ignored.
 */
export function matchFeatures(query: string, max = 5): Feature[] {
  if (query.trim().length < 2) return [];
  // "wi-fi" is tried as "wi fi" and as "wifi"; the better reading counts.
  const readings = [split(query), split(joined(query))].map((r) => r.filter((t) => t.length > 1)).filter((r) => r.length > 0);
  if (readings.length === 0) return [];
  const scored: { f: Feature; s: number; i: number }[] = [];
  FEATURES.forEach((f, i) => {
    const fields: [string[], number][] = [
      [words(f.label), 3],
      [f.keywords.flatMap(words), 2],
      [words(f.where), 1],
    ];
    const score = (typed: string[]) => {
      let s = 0;
      let named = false;
      for (const t of typed) {
        let best = 0;
        for (const [ws, weight] of fields) {
          for (const w of ws) {
            const hit = w === t ? weight * 2 : w.startsWith(t) ? weight : 0;
            if (hit && weight > 1) named = true;
            best = Math.max(best, hit);
          }
        }
        if (best === 0) return 0;
        s += best;
      }
      return named ? s : 0;
    };
    const s = Math.max(...readings.map(score));
    if (s > 0) scored.push({ f, s, i });
  });
  return scored
    .sort((a, b) => b.s - a.s || a.i - b.i)
    .slice(0, max)
    .map((x) => x.f);
}
