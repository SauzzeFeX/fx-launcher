// Applies the theme preset + user appearance settings as CSS variables on <html>.
import type { AppSettings, Appearance } from "./api";

/** `bg`: the preset's own window background (others use the default). */
export const THEME_PRESETS: readonly { id: string; label: string; a: string; b: string; bg?: string }[] = [
  { id: "aurora", label: "Aurora", a: "#a78bfa", b: "#22d3ee" },
  { id: "marquee", label: "Marquee", a: "#edb98b", b: "#bcb1a2", bg: "#111110" },
  { id: "ember", label: "Ember", a: "#fb923c", b: "#fb7185" },
  { id: "verdant", label: "Verdant", a: "#34d399", b: "#a3e635" },
  { id: "ocean", label: "Ocean", a: "#38bdf8", b: "#818cf8" },
  { id: "sakura", label: "Sakura", a: "#f472b6", b: "#a78bfa" },
  { id: "mono", label: "Mono", a: "#a1a1aa", b: "#e4e4e7" },
];

export const DEFAULT_APPEARANCE: Appearance = {
  accent: "#a78bfa",
  accent2: "#22d3ee",
  background: "#09090b",
  glassOpacity: 55,
  blur: 18,
  cardRadius: 12,
  cardSize: 156,
  ambient: 100,
  showCardTitles: true,
  font: "segoe",
};

export const FONTS: Record<string, { label: string; stack: string }> = {
  segoe: { label: "Segoe UI Variable", stack: '"Segoe UI Variable Text", "Segoe UI", system-ui, sans-serif' },
  bahnschrift: { label: "Bahnschrift", stack: 'Bahnschrift, "Segoe UI", system-ui, sans-serif' },
  system: { label: "System default", stack: "system-ui, sans-serif" },
  mono: { label: "Cascadia Mono", stack: '"Cascadia Mono", Consolas, ui-monospace, monospace' },
};

const HEX = /^#[0-9a-f]{6}$/i;
const hex = (v: string, fallback: string) => (HEX.test(v) ? v : fallback);
const clamp = (v: number, lo: number, hi: number, fallback: number) => (Number.isFinite(v) ? Math.min(hi, Math.max(lo, Math.round(v))) : fallback);

/** Window effect decides how see-through the background is (Mica/Acrylic show through). */
const BG_ALPHA = { mica: 62, acrylic: 40, none: 100 } as const;

const RAMP_VARS = ["100", "200", "300", "400", "500"].map((n) => `--color-accent-${n}`).concat(["200", "300", "400"].map((n) => `--color-accent2-${n}`));

export function applyTheme(settings: AppSettings, windowEffect: keyof typeof BG_ALPHA) {
  const root = document.documentElement;
  const a = { ...DEFAULT_APPEARANCE, ...settings.appearance };
  const d = DEFAULT_APPEARANCE;

  const custom = settings.theme === "custom";
  root.dataset.theme = custom ? "custom" : THEME_PRESETS.some((p) => p.id === settings.theme) ? settings.theme : "aurora";

  // Custom accent: derive a light/dark ramp from the two picked colors.
  if (custom) {
    const c1 = hex(a.accent, d.accent);
    const c2 = hex(a.accent2, d.accent2);
    const mix = (c: string, other: string, pct: number) => `color-mix(in oklab, ${c} ${pct}%, ${other})`;
    root.style.setProperty("--color-accent-100", mix(c1, "white", 20));
    root.style.setProperty("--color-accent-200", mix(c1, "white", 45));
    root.style.setProperty("--color-accent-300", mix(c1, "white", 72));
    root.style.setProperty("--color-accent-400", c1);
    root.style.setProperty("--color-accent-500", mix(c1, "black", 80));
    root.style.setProperty("--color-accent2-200", mix(c2, "white", 45));
    root.style.setProperty("--color-accent2-300", mix(c2, "white", 72));
    root.style.setProperty("--color-accent2-400", c2);
  } else {
    RAMP_VARS.forEach((v) => root.style.removeProperty(v));
  }

  const bg = hex(a.background, d.background);
  root.style.setProperty("--app-bg", `color-mix(in srgb, ${bg} ${BG_ALPHA[windowEffect]}%, transparent)`);
  root.style.setProperty("--glass-alpha", `${clamp(a.glassOpacity, 20, 100, d.glassOpacity)}%`);
  root.style.setProperty("--glass-blur", `${clamp(a.blur, 0, 40, d.blur)}px`);
  root.style.setProperty("--card-radius", `${clamp(a.cardRadius, 0, 28, d.cardRadius)}px`);
  root.style.setProperty("--card-min", `${clamp(a.cardSize, 110, 260, d.cardSize)}px`);
  root.style.setProperty("--ambient-strength", `${clamp(a.ambient, 0, 100, d.ambient) / 100}`);
  root.style.setProperty("--font-ui", (FONTS[a.font] ?? FONTS.segoe).stack);
}
