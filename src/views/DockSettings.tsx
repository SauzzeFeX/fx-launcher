import { useEffect, useRef, useState } from "react";
import { emit } from "@tauri-apps/api/event";
import { Check, Keyboard, RotateCcw, Sparkles } from "lucide-react";
import { Select, Toggle } from "../components/ui";
import { ColorField, Slider } from "./AppearanceSettings";
import { api, type DockSettings as Dock, type MonitorInfo } from "../lib/api";
import { useStore } from "../lib/store";
import { DEFAULT_DOCK, dockSettings, paperFor } from "../dock/paper";
import { LITE_RESET_EVENT, clearLite, savedLite } from "../dock/lite";

const EDGES: [Dock["edge"], string][] = [
  ["top", "Top"],
  ["left", "Left"],
  ["right", "Right"],
];
const PAPERS: [Dock["paper"], string, string][] = [
  ["classic", "Classic", "Cream, charcoal and coral"],
  ["theme", "Match theme", "Follows your accent and background"],
  ["custom", "Custom", "Pick all three colours"],
];

/** Turns a keydown into Tauri's shortcut syntax, e.g. "Ctrl+Alt+Space". */
function shortcutFrom(e: React.KeyboardEvent): string | null {
  const mods = [e.ctrlKey && "Ctrl", e.altKey && "Alt", e.shiftKey && "Shift", e.metaKey && "Super"].filter(Boolean) as string[];
  const c = e.code;
  let key: string | null = null;
  if (/^Key[A-Z]$/.test(c)) key = c.slice(3);
  else if (/^Digit\d$/.test(c)) key = c.slice(5);
  else if (/^F\d{1,2}$/.test(c)) key = c;
  else if (["Space", "Backquote", "Tab", "Home", "End", "PageUp", "PageDown", "Insert"].includes(c)) key = c;
  if (!key) return null;
  // Function keys alone are fine; anything else needs a modifier.
  if (!mods.length && !/^F\d/.test(key)) return null;
  return [...mods, key].join("+");
}

/** The Origami dock skin: everything about how it looks and behaves. */
export default function DockSettings() {
  const settings = useStore((s) => s.settings);
  const set = useStore((s) => s.set);
  const save = useStore((s) => s.saveSettings);
  const d = dockSettings(settings);
  const timer = useRef<number | undefined>(undefined);
  const [monitors, setMonitors] = useState<MonitorInfo[]>([]);
  const [hotkeyErr, setHotkeyErr] = useState<string | null>(null);
  const [recording, setRecording] = useState(false);
  const [lite, setLite] = useState(savedLite);

  useEffect(() => () => window.clearTimeout(timer.current), []);
  useEffect(() => {
    api.dockMonitors().then(setMonitors).catch(() => {});
  }, []);
  useEffect(() => {
    // Registration happens after the save; give it a moment.
    const t = window.setTimeout(() => api.dockHotkeyError().then(setHotkeyErr).catch(() => {}), 400);
    return () => window.clearTimeout(t);
  }, [d.enabled, d.hotkey]);

  /** Preview now, persist shortly after (sliders and colour pickers fire a lot). */
  const update = (patch: Partial<Dock>, now = false) => {
    const s = useStore.getState().settings;
    const next = { ...dockSettings(s), ...patch };
    set({ settings: { ...s, dock: next } });
    window.clearTimeout(timer.current);
    const go = () => save({ dock: dockSettings(useStore.getState().settings) });
    if (now) go();
    else timer.current = window.setTimeout(go, 300);
  };

  const p = paperFor({ ...settings, dock: d });

  return (
    <>
      <Toggle
        checked={d.enabled}
        onChange={(v) => update({ enabled: v }, true)}
        label="Origami dock"
        detail={`A folded-paper launcher that hides on the edge of your screen. Hover the paper corner, click it, or press ${d.hotkey || "your shortcut"} to unfold your games, live PC stats and shortcuts. The library window stays available from the dock and the tray.`}
      />
      {d.enabled && (
        <div className="grid gap-4 rounded-xl bg-white/[0.03] p-4 inner-line">
          <Row label="Screen edge" detail="You can also drag the paper corner along the edge.">
            <Segmented value={d.edge} options={EDGES} onChange={(v) => update({ edge: v, pos: 0.5 }, true)} />
          </Row>
          {monitors.length > 1 && (
            <Row label="Monitor">
              <Select
                value={d.monitor}
                onChange={(e) => update({ monitor: e.target.value }, true)}
              >
                <option value="">Primary display</option>
                {monitors.map((m, i) => (
                  <option key={m.name} value={m.name}>
                    Display {i + 1} · {m.width}×{m.height}
                    {m.primary ? " (primary)" : ""}
                  </option>
                ))}
              </Select>
            </Row>
          )}
          <Slider label="Size" value={d.size} min={70} max={140} unit="%" onChange={(v) => update({ size: v })} />
          <Slider label="Games shown" value={d.games} min={3} max={8} unit="" onChange={(v) => update({ games: v })} />
          <Row label="Which games">
            <Segmented
              value={d.source}
              options={[
                ["recent", "Recently played"],
                ["favorites", "Favorites first"],
              ]}
              onChange={(v) => update({ source: v }, true)}
            />
          </Row>

          <div className="grid gap-2">
            <span className="text-body text-zinc-300">Paper</span>
            <div className="grid grid-cols-3 gap-2">
              {PAPERS.map(([id, label, detail]) => {
                const pp = paperFor({ ...settings, dock: { ...d, paper: id } });
                const active = d.paper === id;
                return (
                  <button
                    key={id}
                    onClick={() => update({ paper: id }, true)}
                    className={`relative grid gap-2 rounded-xl p-3 text-left transition-colors inner-line ${active ? "bg-white/[0.08]" : "bg-white/[0.03] hover:bg-white/[0.05]"}`}
                  >
                    <span className="flex h-8 overflow-hidden rounded-md shadow">
                      <span className="flex-1" style={{ background: pp.p1 }} />
                      <span className="flex-1" style={{ background: pp.p2 }} />
                      <span className="flex-1" style={{ background: pp.p3 }} />
                    </span>
                    <span className="text-body font-medium text-zinc-100">{label}</span>
                    <span className="text-cap leading-snug text-zinc-500">{detail}</span>
                    {active && (
                      <span className="absolute top-1.5 right-1.5 grid size-4 place-items-center rounded-full bg-accent-400 text-zinc-950">
                        <Check size={11} strokeWidth={3} />
                      </span>
                    )}
                  </button>
                );
              })}
            </div>
            {d.paper === "custom" && (
              <div className="grid grid-cols-3 gap-3">
                <ColorField label="Stats strip" value={d.color1} onChange={(v) => update({ color1: v })} />
                <ColorField label="Games strip" value={d.color2} onChange={(v) => update({ color2: v })} />
                <ColorField label="Shortcuts strip" value={d.color3} onChange={(v) => update({ color3: v })} />
              </div>
            )}
            {d.paper === "custom" && <p className="text-small text-zinc-500">Text colour on each strip is picked automatically so it stays readable. Highlights use <span style={{ color: p.accent }}>this colour</span>.</p>}
          </div>

          <Row label="Shortcut" detail={hotkeyErr ?? "Opens and closes the dock from anywhere. Click, then press the keys. Backspace clears it."}>
            <button
              className={`btn min-w-40 justify-center font-mono text-body ${recording ? "ring-1 ring-accent-400" : ""} ${hotkeyErr ? "text-rose-300" : ""}`}
              onClick={() => setRecording(true)}
              onBlur={() => setRecording(false)}
              onKeyDown={(e) => {
                if (!recording) return;
                e.preventDefault();
                if (e.key === "Escape") return setRecording(false);
                if (e.key === "Backspace" || e.key === "Delete") {
                  setRecording(false);
                  return update({ hotkey: "" }, true);
                }
                const k = shortcutFrom(e);
                if (k) {
                  setRecording(false);
                  update({ hotkey: k }, true);
                }
              }}
            >
              <Keyboard size={14} /> {recording ? "Press keys…" : d.hotkey || "None"}
            </button>
          </Row>

          <Toggle
            checked={d.pinned}
            onChange={(v) => update({ pinned: v }, true)}
            label="Keep telemetry visible"
            detail="Leaves the stats strip unfolded on the edge: GPU, CPU and memory load, plus FPS while a bottleneck check is running. You can also press T or the pin while the dock is open."
          />
          {d.pinned && (
            <Toggle
              checked={d.minimal}
              onChange={(v) => update({ minimal: v }, true)}
              label="Minimal strip"
              detail="Hides the FX mark and the now-playing name, and makes the strip slimmer."
            />
          )}
          <Toggle
            checked={d.hideInGame}
            onChange={(v) => update({ hideInGame: v }, true)}
            label="Hide the corner while a game is running"
            detail="So it can't get in the way of a game's own menus. Your shortcut still opens it, and a pinned strip stays."
          />
          <Toggle checked={d.startHidden} onChange={(v) => update({ startHidden: v }, true)} label="Start with only the dock" detail="The library window stays closed when FX starts." />
          <Toggle checked={d.sounds} onChange={(v) => update({ sounds: v }, true)} label="Paper sounds" detail="Quiet crinkles when it folds and unfolds." />
          {lite && (
            <Row
              label="Plain look is on"
              detail="The dock found its own animations slow on this PC, so it dropped the paper texture and sheen. After 30 days it tries the full look again by itself, the next time FX starts."
            >
              <button
                className="btn"
                onClick={() => {
                  clearLite();
                  void emit(LITE_RESET_EVENT);
                  setLite(false);
                }}
              >
                <Sparkles size={15} /> Try the full look again
              </button>
            </Row>
          )}
          <div>
            <button className="btn" onClick={() => update({ ...DEFAULT_DOCK, enabled: true, monitor: d.monitor }, true)}>
              <RotateCcw size={15} /> Reset dock
            </button>
          </div>
        </div>
      )}
    </>
  );
}

function Row({ label, detail, children }: { label: string; detail?: string; children: React.ReactNode }) {
  return (
    <div className="flex flex-wrap items-center justify-between gap-3">
      <span className="grid gap-0.5">
        <span className="text-body text-zinc-300">{label}</span>
        {detail && <span className="max-w-sm text-small text-zinc-500">{detail}</span>}
      </span>
      {children}
    </div>
  );
}

function Segmented<T extends string>({ value, options, onChange }: { value: T; options: [T, string][]; onChange: (v: T) => void }) {
  return (
    <span className="flex rounded-lg bg-black/35 p-0.5 inner-line">
      {options.map(([id, label]) => (
        <button
          key={id}
          onClick={() => onChange(id)}
          className={`rounded-md px-3 py-1.5 text-body transition-colors ${value === id ? "bg-white/[0.1] text-zinc-50" : "text-zinc-400 hover:text-zinc-200"}`}
        >
          {label}
        </button>
      ))}
    </span>
  );
}
