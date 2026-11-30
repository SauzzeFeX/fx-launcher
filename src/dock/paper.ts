// Colours for the Origami dock's three paper strips.
//   classic: cream / charcoal / coral, the original look.
//   theme:   follows the app's accent and background (Settings → Appearance).
//   custom:  three colours the user picks; text colour is chosen for contrast.
import type { AppSettings, DockSettings } from "../lib/api";
import { THEME_PRESETS } from "../lib/theme";

export const DEFAULT_DOCK: DockSettings = {
  enabled: false,
  edge: "top",
  pos: 0.5,
  monitor: "",
  pinned: false,
  minimal: false,
  size: 100,
  hotkey: "Ctrl+Alt+Space",
  paper: "classic",
  color1: "#f3ede2",
  color2: "#2a2c34",
  color3: "#ff7a59",
  games: 5,
  source: "recent",
  sounds: true,
  hideInGame: true,
  startHidden: true,
};

export function dockSettings(s: AppSettings): DockSettings {
  return { ...DEFAULT_DOCK, ...(s.dock ?? {}) };
}

const HEX = /^#[0-9a-f]{6}$/i;
const hexOr = (v: string | undefined, d: string) => (v && HEX.test(v) ? v : d);

function rgb(hex: string): [number, number, number] {
  const n = parseInt(hex.slice(1), 16);
  return [(n >> 16) & 255, (n >> 8) & 255, n & 255];
}

/** WCAG relative luminance, 0..1. */
export function luminance(hex: string): number {
  const f = (c: number) => {
    const s = c / 255;
    return s <= 0.03928 ? s / 12.92 : ((s + 0.055) / 1.055) ** 2.4;
  };
  const [r, g, b] = rgb(hex);
  return 0.2126 * f(r) + 0.7152 * f(g) + 0.0722 * f(b);
}

/** Dark ink on light paper, light ink on dark paper. */
export const inkFor = (hex: string) => (luminance(hex) > 0.36 ? "#1d2230" : "#fff7f0");

export interface Paper {
  p1: string;
  p2: string;
  p3: string;
  ink1: string;
  ink2: string;
  ink3: string;
  /** Highlight colour: FX mark, pin, sparkline, tab. */
  accent: string;
}

/** Accent hex of the app theme, from the preset list or the custom pick. */
function themeAccent(s: AppSettings): string {
  if (s.theme === "custom") return hexOr(s.appearance?.accent, "#a78bfa");
  return THEME_PRESETS.find((p) => p.id === s.theme)?.a ?? "#a78bfa";
}

export function paperFor(s: AppSettings): Paper {
  const d = dockSettings(s);
  let p1: string, p2: string, p3: string;
  if (d.paper === "custom") {
    p1 = hexOr(d.color1, DEFAULT_DOCK.color1);
    p2 = hexOr(d.color2, DEFAULT_DOCK.color2);
    p3 = hexOr(d.color3, DEFAULT_DOCK.color3);
  } else if (d.paper === "theme") {
    const acc = themeAccent(s);
    const bg = hexOr(s.appearance?.background, "#09090b");
    p1 = `color-mix(in oklab, ${acc} 14%, #f4f1ec)`;
    p2 = `color-mix(in oklab, ${bg} 70%, #2a2c34)`;
    p3 = acc;
    return { p1, p2, p3, ink1: "#1d2230", ink2: "#fff7f0", ink3: inkFor(acc), accent: acc };
  } else {
    p1 = DEFAULT_DOCK.color1;
    p2 = DEFAULT_DOCK.color2;
    p3 = DEFAULT_DOCK.color3;
  }
  // The accent must read on the light strip: use strip 3 unless it's too pale.
  const accent = luminance(p3) < 0.6 ? p3 : luminance(p2) < 0.6 ? p2 : "#ff7a59";
  return { p1, p2, p3, ink1: inkFor(p1), ink2: inkFor(p2), ink3: inkFor(p3), accent };
}

export function applyPaper(el: HTMLElement, p: Paper) {
  const set = (k: string, v: string) => el.style.setProperty(k, v);
  set("--o-p1", p.p1);
  set("--o-p2", p.p2);
  set("--o-p3", p.p3);
  set("--o-ink1", p.ink1);
  set("--o-ink2", p.ink2);
  set("--o-ink3", p.ink3);
  set("--o-accent", p.accent);
}
