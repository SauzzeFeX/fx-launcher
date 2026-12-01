import { useEffect, useRef } from "react";
import { motion } from "motion/react";
import { Check, RotateCcw } from "lucide-react";
import { Select, Toggle } from "../components/ui";
import { useStore } from "../lib/store";
import { DEFAULT_APPEARANCE, FONTS, THEME_PRESETS } from "../lib/theme";
import type { Appearance } from "../lib/api";

/** Theme presets plus full manual control. Changes preview instantly; saving is debounced. */
export default function AppearanceSettings() {
  const settings = useStore((s) => s.settings);
  const set = useStore((s) => s.set);
  const save = useStore((s) => s.saveSettings);
  const windowEffect = useStore((s) => s.windowEffect);
  const timer = useRef<number | undefined>(undefined);
  const a = { ...DEFAULT_APPEARANCE, ...settings.appearance };

  useEffect(() => () => window.clearTimeout(timer.current), []);

  /** Preview now, persist after the user stops dragging. */
  const update = (patch: Partial<Appearance>, theme?: string) => {
    const s = useStore.getState().settings;
    const next = { ...s, theme: theme ?? s.theme, appearance: { ...DEFAULT_APPEARANCE, ...s.appearance, ...patch } };
    set({ settings: next });
    window.clearTimeout(timer.current);
    timer.current = window.setTimeout(() => save({ theme: next.theme, appearance: next.appearance }), 350);
  };

  const presets = [...THEME_PRESETS, { id: "custom", label: "Custom", a: a.accent, b: a.accent2 }];
  // The color fields show the colors in use: a preset's own (an unknown id falls back to Aurora, as in applyTheme),
  // or your saved custom pair. Editing one starts Custom from what is shown.
  const shown = presets.find((p) => p.id === settings.theme) ?? THEME_PRESETS[0];
  // A preset with its own background brings it, and leaving it puts the
  // default back; a background you picked yourself stays either way.
  const presetBgs = [DEFAULT_APPEARANCE.background, ...THEME_PRESETS.flatMap((p) => (p.bg ? [p.bg] : []))];
  const pick = (p: (typeof presets)[number]) =>
    update(presetBgs.includes(a.background.toLowerCase()) && p.id !== "custom" ? { background: ("bg" in p && p.bg) || DEFAULT_APPEARANCE.background } : {}, p.id);

  return (
    <>
      <div className="grid grid-cols-[repeat(auto-fill,minmax(96px,1fr))] gap-2">
        {presets.map((p) => {
          const active = settings.theme === p.id;
          return (
            <motion.button
              key={p.id}
              whileTap={{ scale: 0.96 }}
              onClick={() => pick(p)}
              className={`relative flex flex-col items-center gap-2 rounded-xl p-3 text-small transition-colors inner-line ${
                active ? "bg-white/[0.08] text-zinc-50" : "bg-white/[0.03] text-zinc-400 hover:bg-white/[0.05]"
              }`}
            >
              <span className="size-9 rounded-full shadow-lg" style={{ background: `linear-gradient(135deg, ${p.a}, ${p.b})` }} />
              {p.label}
              {active && (
                <span className="absolute top-1.5 right-1.5 grid size-4 place-items-center rounded-full bg-accent-400 text-zinc-950">
                  <Check size={11} strokeWidth={3} />
                </span>
              )}
            </motion.button>
          );
        })}
      </div>

      <div className="grid gap-4 rounded-xl bg-white/[0.03] p-4 inner-line">
        <div className="grid grid-cols-3 gap-3">
          <ColorField label="Accent" value={shown.a} onChange={(v) => update({ accent: v, accent2: shown.b }, "custom")} />
          <ColorField label="Secondary" value={shown.b} onChange={(v) => update({ accent: shown.a, accent2: v }, "custom")} />
          <ColorField label="Background" value={a.background} onChange={(v) => update({ background: v })} />
        </div>
        <p className="-mt-1 text-small text-zinc-500">Picking an accent or secondary color switches to the Custom theme.</p>

        <Slider label="Panel opacity" value={a.glassOpacity} min={20} max={100} unit="%" onChange={(v) => update({ glassOpacity: v })} />
        <Slider
          label="Background blur"
          value={a.blur}
          min={0}
          max={40}
          unit="px"
          onChange={(v) => update({ blur: v })}
          note={settings.reducedMotion ? "Off while Performance Mode is on" : undefined}
        />
        <Slider label="Card size" value={a.cardSize} min={110} max={260} unit="px" onChange={(v) => update({ cardSize: v })} />
        <Slider label="Card corner radius" value={a.cardRadius} min={0} max={28} unit="px" onChange={(v) => update({ cardRadius: v })} />
        <Slider
          label="Ambient glow"
          value={a.ambient}
          min={0}
          max={100}
          unit="%"
          onChange={(v) => update({ ambient: v })}
          note={settings.reducedMotion ? "Off while Performance Mode is on" : undefined}
        />

        <label className="flex items-center justify-between gap-3 text-body text-zinc-300">
          Font
          <Select
            value={a.font}
            onChange={(e) => update({ font: e.target.value })}
          >
            {Object.entries(FONTS).map(([id, f]) => (
              <option key={id} value={id}>
                {f.label}
              </option>
            ))}
          </Select>
        </label>
      </div>

      <Toggle checked={a.showCardTitles} onChange={(v) => update({ showCardTitles: v })} label="Show names and playtime under cards" find="card-titles" />

      <div className="flex items-center gap-3">
        <button className="btn" onClick={() => update({ ...DEFAULT_APPEARANCE }, "aurora")}>
          <RotateCcw size={15} /> Reset appearance
        </button>
        <span className="text-small text-zinc-500">
          Window material: <span className="text-zinc-300">{windowEffect === "none" ? "solid (Mica/Acrylic unavailable)" : windowEffect}</span>
        </span>
      </div>
    </>
  );
}

export function ColorField({ label, value, onChange }: { label: string; value: string; onChange: (v: string) => void }) {
  return (
    <label className="grid gap-1.5">
      <span className="text-small text-zinc-400">{label}</span>
      <span className="flex items-center gap-2 rounded-lg bg-black/35 px-2 py-1.5 inner-line">
        <input type="color" value={value} onChange={(e) => onChange(e.target.value)} className="size-6 shrink-0 cursor-pointer rounded border-0 bg-transparent p-0" />
        <span className="font-mono text-small text-zinc-300 uppercase">{value}</span>
      </span>
    </label>
  );
}

export function Slider({
  label,
  value,
  min,
  max,
  unit,
  note,
  onChange,
}: {
  label: string;
  value: number;
  min: number;
  max: number;
  unit: string;
  note?: string;
  onChange: (v: number) => void;
}) {
  return (
    <label className="grid gap-1.5">
      <span className="flex items-baseline justify-between text-body text-zinc-300">
        <span>
          {label}
          {note && <span className="ml-2 text-cap text-zinc-500">{note}</span>}
        </span>
        <span className="font-mono text-small tabular-nums text-zinc-400">
          {value}
          {unit}
        </span>
      </span>
      <input type="range" min={min} max={max} value={value} onChange={(e) => onChange(Number(e.target.value))} className="w-full accent-accent-400" />
    </label>
  );
}
