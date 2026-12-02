import { useEffect, useId, useLayoutEffect, useRef, useState } from "react";
import { useMotionOn } from "../../lib/motionOn";
import "./speed.css";

/**
 * The speed test's dial and graph (SpeedTest.tsx). Drawn in SVG from the
 * approved mockup: a lit, grained panel with a 270° arc, ticks, a glowing
 * head and pin. Download uses the theme's accent, upload a cool blue. Loops
 * run only while a test runs and motion is on.
 */

export type Tone = "down" | "up";

export const TONE: Record<Tone, { base: string; light: string; dark: string; glow: string }> = {
  down: {
    base: "var(--color-accent-400)",
    light: "var(--color-accent-200)",
    dark: "var(--color-accent-500)",
    glow: "color-mix(in oklab, var(--color-accent-400) 60%, transparent)",
  },
  up: { base: "#a1c3cd", light: "#d9eef5", dark: "#5a7c8b", glow: "rgb(156 195 224 / 0.55)" },
};

const ARC = "M 72.22 227.78 A 110 110 0 1 1 227.78 227.78";
/** The arc's length: 270° of a 110 radius. */
const ARC_LEN = 518.36;

function pt(r: number, q: number): [number, number] {
  const a = ((135 + 270 * q) * Math.PI) / 180;
  return [150 + r * Math.cos(a), 150 + r * Math.sin(a)];
}

const TICKS = (() => {
  let minor = "";
  let major = "";
  for (let k = 0; k <= 40; k++) {
    const isMajor = k % 10 === 0;
    const o = pt(101, k / 40);
    const i = pt(isMajor ? 89 : 95, k / 40);
    const seg = `M ${o[0].toFixed(1)} ${o[1].toFixed(1)} L ${i[0].toFixed(1)} ${i[1].toFixed(1)} `;
    if (isMajor) major += seg;
    else minor += seg;
  }
  return { minor, major };
})();

const MOTES = [
  { left: "72%", top: "30%", size: 3, dur: "7s", delay: "0s" },
  { left: "81%", top: "52%", size: 2, dur: "9s", delay: "1.6s" },
  { left: "64%", top: "18%", size: 2, dur: "8s", delay: "3.1s" },
  { left: "88%", top: "26%", size: 3, dur: "10s", delay: "4.4s" },
  { left: "58%", top: "44%", size: 2, dur: "11s", delay: "2.2s" },
];

export function Dial({
  value,
  scale,
  tone,
  big,
  unit,
  label,
  state,
  stateTone,
  live,
  footer,
}: {
  /** Where the arc points, in the scale's units. Clamped to the scale; `big` carries the real number. */
  value: number;
  scale: number;
  tone: Tone;
  big: string;
  unit: string;
  label: string;
  state: string;
  stateTone: "ready" | "live" | "done" | "stopped";
  live: boolean;
  footer: React.ReactNode;
}) {
  const motion = useMotionOn();
  const anim = live && motion;
  const id = useId().replace(/:/g, "");
  const c = TONE[tone];
  const f = Math.max(0, Math.min(1, value / scale));
  const dash = f * ARC_LEN;
  const labels = [0, 0.25, 0.5, 0.75, 1].map((q) => {
    const p = pt(131, q);
    return { text: Math.round(q * scale).toLocaleString("en-US"), left: p[0] / 3, top: (p[1] - 8) / 2.5 };
  });
  const stateColor = stateTone === "done" ? "#b8d8bb" : stateTone === "stopped" ? "#f0c48a" : stateTone === "live" ? c.light : "var(--color-zinc-300)";
  return (
    <div
      className="relative isolate overflow-hidden rounded-2xl"
      style={{
        border: "1px solid color-mix(in oklab, var(--color-accent-400) 28%, transparent)",
        background:
          "radial-gradient(ellipse at 65% 22%, color-mix(in oklab, var(--color-accent-500) 24%, #16110e) 0%, #18130f 58%, #120f0c 100%)",
        boxShadow: "0 18px 40px rgb(5 4 3 / 0.55), inset 0 1px 0 rgb(255 224 184 / 0.07)",
      }}
    >
      {/* A beam of light from the top right, brighter as the needle climbs. */}
      <div
        aria-hidden="true"
        className={`pointer-events-none absolute -inset-[30%] -z-10 transition-opacity duration-300 ${anim ? "speed-flicker" : ""}`}
        style={{
          opacity: 0.4 + 0.6 * f,
          background:
            "conic-gradient(from 212deg at 81.6% 6.25%, rgb(255 214 170 / 0) 0deg, rgb(255 214 170 / 0.15) 12deg, rgb(255 214 170 / 0.05) 22deg, rgb(255 214 170 / 0) 34deg)",
        }}
      />
      {/* Film grain, still. */}
      <svg aria-hidden="true" className="pointer-events-none absolute -z-10 h-full w-full opacity-[0.11] mix-blend-overlay">
        <filter id={`${id}-grain`}>
          <feTurbulence type="fractalNoise" baseFrequency="0.85" numOctaves={2} stitchTiles="stitch" />
        </filter>
        <rect width="100%" height="100%" filter={`url(#${id}-grain)`} />
      </svg>
      {/* Vignette and floor. */}
      <div
        aria-hidden="true"
        className="pointer-events-none absolute inset-0 -z-10"
        style={{
          background:
            "radial-gradient(ellipse at 50% 46%, rgb(0 0 0 / 0) 38%, rgb(12 9 7 / 0.74) 100%), linear-gradient(0deg, #191510 0%, rgb(23 20 16 / 0.3) 26%, rgb(0 0 0 / 0) 55%)",
        }}
      />
      {anim &&
        MOTES.map((m) => (
          <span
            key={m.left}
            aria-hidden="true"
            className="speed-mote pointer-events-none absolute rounded-full"
            style={{ left: m.left, top: m.top, width: m.size, height: m.size, background: "rgb(255 224 184 / 0.7)", animationDuration: m.dur, animationDelay: m.delay }}
          />
        ))}

      <div className="flex items-center justify-between gap-3 px-4 pt-3.5">
        <span className="inline-flex items-center gap-2 text-small transition-colors duration-300" style={{ color: stateColor }}>
          <span aria-hidden="true" className={`size-[7px] rounded-full ${anim ? "speed-blink" : ""}`} style={{ background: "currentColor", boxShadow: "0 0 9px currentColor" }} />
          {state}
        </span>
        <span className="font-mono text-cap tracking-[0.08em] text-zinc-400 uppercase">0–{scale.toLocaleString("en-US")} Mbps</span>
      </div>

      <div className="relative mx-auto aspect-[300/250] w-full max-w-[400px]">
        <svg viewBox="0 8 300 250" aria-hidden="true" className="absolute inset-0 h-full w-full overflow-visible">
          <defs>
            <linearGradient id={`${id}-arc`} gradientUnits="userSpaceOnUse" x1="40" y1="0" x2="260" y2="0">
              <stop offset="0" stopColor={c.dark} />
              <stop offset="0.55" stopColor={c.base} />
              <stop offset="0.8" stopColor={c.light} />
              <stop offset="1" stopColor={c.base} />
            </linearGradient>
          </defs>
          <path d="M 67.27 232.73 A 117 117 0 1 1 232.73 232.73" fill="none" stroke="rgb(176 145 117 / 0.3)" strokeWidth={1} />
          <path d={ARC} fill="none" stroke="color-mix(in oklab, var(--color-accent-500) 28%, #2e241d)" strokeWidth={6} strokeLinecap="round" />
          <path d={TICKS.minor} fill="none" stroke="rgb(176 145 117 / 0.45)" strokeWidth={0.8} />
          <path d={TICKS.major} fill="none" stroke="rgb(222 196 170 / 0.8)" strokeWidth={1.2} />
          {anim && (
            <g>
              <circle className="speed-ripple" cx="150" cy="150" r="82" fill="none" stroke={c.glow} strokeWidth={1.1} />
              <circle className="speed-ripple" cx="150" cy="150" r="82" fill="none" stroke={c.glow} strokeWidth={1.1} style={{ animationDelay: "0.8s" }} />
            </g>
          )}
          <path
            d={ARC}
            fill="none"
            stroke={`url(#${id}-arc)`}
            strokeWidth={6}
            strokeLinecap="round"
            strokeDasharray={`${dash.toFixed(1)} 600`}
            style={{ transition: "stroke-dasharray .2s ease-out", filter: f > 0 ? `drop-shadow(0 0 6px ${c.glow})` : "none" }}
          />
          <path
            d={ARC}
            fill="none"
            stroke="#fff1d9"
            strokeWidth={6}
            strokeLinecap="round"
            strokeDasharray={`0 ${Math.max(0, dash - 10).toFixed(1)} 10 600`}
            style={{ opacity: f > 0.01 ? 1 : 0, transition: "stroke-dasharray .2s ease-out, opacity .3s", filter: `drop-shadow(0 0 6px ${c.light})` }}
          />
          <g style={{ transform: `rotate(${(-135 + 270 * f).toFixed(1)}deg)`, transformBox: "view-box", transformOrigin: "150px 150px", transition: "transform .2s ease-out" }}>
            <line x1="150" y1="35" x2="150" y2="59" stroke={c.light} strokeWidth={2.1} strokeLinecap="round" style={{ filter: `drop-shadow(0 0 5px ${c.base})` }} />
          </g>
        </svg>
        {labels.map((l) => (
          <span
            key={l.text}
            aria-hidden="true"
            className="absolute -translate-x-1/2 -translate-y-1/2 font-mono text-cap text-[#d8beaa]"
            style={{ left: `${l.left}%`, top: `${l.top}%` }}
          >
            {l.text}
          </span>
        ))}
        <div
          className="absolute top-[57%] left-1/2 flex -translate-x-1/2 -translate-y-1/2 flex-col items-center gap-1.5 text-center whitespace-nowrap"
          style={{ textShadow: "0 2px 18px #170f07" }}
        >
          <span className="font-hero text-[clamp(44px,8vw,76px)] leading-[0.87] tracking-[-0.06em] text-zinc-50 tabular-nums">{big}</span>
          <span className="font-mono text-cap font-semibold tracking-[0.08em] uppercase" style={{ color: c.base }}>
            {unit}
          </span>
          <span className="text-cap text-zinc-300">{label}</span>
        </div>
      </div>

      <div className="flex flex-wrap items-center gap-x-4 gap-y-3 border-t px-4 py-3" style={{ borderColor: "rgb(255 224 184 / 0.1)", background: "rgb(20 16 13 / 0.85)" }}>
        {footer}
      </div>
    </div>
  );
}

/**
 * A half-second average around each 100 ms sample, so the line shows the
 * trend instead of 100 ms jitter. Drawing only: results use the raw samples.
 */
export function smooth(v: number[], k = 2): number[] {
  return v.map((_, i) => {
    let sum = 0;
    let n = 0;
    for (let j = Math.max(0, i - k); j <= Math.min(v.length - 1, i + k); j++) {
      sum += v[j];
      n++;
    }
    return sum / n;
  });
}

type P = readonly [number, number];

/**
 * A curve through the points (Catmull-Rom as cubic Béziers), kept inside 0..h.
 * `upTo` (live drawing) ends it part-way: the whole first n points, then
 * the next segment as far as the fraction, cut from the final curve so
 * nothing already drawn changes as it grows. Returns the path and its end.
 */
export function curve(pts: P[], h: number, upTo?: number): { d: string; end: P | null } {
  if (!pts.length) return { d: "", end: null };
  const last = upTo === undefined ? pts.length - 1 : Math.max(0, Math.min(pts.length - 1, upTo));
  const whole = Math.floor(last);
  const frac = last - whole;
  const f = (n: number) => n.toFixed(1);
  const cl = (n: number) => Math.max(0, Math.min(h, n));
  let d = `M ${f(pts[0][0])} ${f(cl(pts[0][1]))}`;
  let end: P = [pts[0][0], cl(pts[0][1])];
  const segs = frac > 0 ? whole + 1 : whole;
  for (let i = 0; i < segs; i++) {
    const [p0, p1, p2, p3] = [pts[i - 1] ?? pts[i], pts[i], pts[i + 1], pts[i + 2] ?? pts[i + 1]];
    let a: P = [p1[0] + (p2[0] - p0[0]) / 6, cl(p1[1] + (p2[1] - p0[1]) / 6)];
    let b: P = [p2[0] - (p3[0] - p1[0]) / 6, cl(p2[1] - (p3[1] - p1[1]) / 6)];
    let e: P = [p2[0], cl(p2[1])];
    if (i === whole) {
      // de Casteljau: the first `frac` of this segment.
      const t = frac;
      const lerp = (u: P, v: P): P => [u[0] + (v[0] - u[0]) * t, u[1] + (v[1] - u[1]) * t];
      const s: P = [p1[0], cl(p1[1])];
      const q0 = lerp(s, a);
      const q1 = lerp(a, b);
      const q2 = lerp(b, e);
      const r0 = lerp(q0, q1);
      const r1 = lerp(q1, q2);
      [a, b, e] = [q0, r0, lerp(r0, r1)];
    }
    d += ` C ${f(a[0])} ${f(a[1])} ${f(b[0])} ${f(b[1])} ${f(e[0])} ${f(e[1])}`;
    end = e;
  }
  return { d, end };
}

/** Samples kept behind the newest while live: the drawn curve's last segment
 * reaches two points ahead, and each point's half-second average needs two
 * more, so nothing drawn changes when the next sample comes. */
const LIVE_LAG = 4;

/**
 * While a phase runs (and motion is on): where the line ends, in samples,
 * moving every frame at the samples' own pace (10 a second) and a little
 * faster or slower to stay about one sample behind what has arrived, so a
 * late tick (two samples at once) doesn't make it jump or stall; and the
 * scale's top, easing to a new peak instead of jumping.
 */
function useLiveDraw(shown: number[], on: boolean): { upTo: number; top: number } | null {
  const [, redraw] = useState(0);
  const vals = useRef(shown);
  const st = useRef({ upTo: 0, top: 0, last: 0, len: 0 });
  useLayoutEffect(() => {
    vals.current = shown;
  });
  useEffect(() => {
    if (!on) return;
    st.current = { upTo: 0, top: 0, last: 0, len: 0 };
    let raf = 0;
    let drawn = { upTo: -1, top: -1 };
    const step = (now: number) => {
      const s = st.current;
      const v = vals.current;
      const dt = s.last ? Math.min(0.1, (now - s.last) / 1000) : 0;
      s.last = now;
      if (v.length < s.len) Object.assign(s, { upTo: 0, top: 0 }); // the next phase
      s.len = v.length;
      const end = Math.max(0, v.length - 1 - LIVE_LAG);
      const behind = end - s.upTo;
      s.upTo = Math.min(end, s.upTo + dt * 10 * Math.max(0.2, Math.min(4, behind)));
      let peak = 1;
      for (let i = 0; i <= Math.min(v.length - 1, Math.ceil(s.upTo)); i++) peak = Math.max(peak, v[i]);
      const want = peak * 1.25;
      s.top = s.top && Math.abs(want - s.top) > want * 0.001 ? s.top + (want - s.top) * (1 - Math.exp(-dt / 0.25)) : want;
      // Caught up and at rest (a stalled line, or the last sample in): nothing to redraw.
      if (Math.abs(s.upTo - drawn.upTo) > 0.001 || s.top !== drawn.top) {
        drawn = { upTo: s.upTo, top: s.top };
        redraw((n) => n + 1);
      }
      raf = requestAnimationFrame(step);
    };
    raf = requestAnimationFrame(step);
    return () => {
      cancelAnimationFrame(raf);
      st.current = { upTo: 0, top: 0, last: 0, len: 0 }; // the next live start begins clean
    };
  }, [on]);
  return on ? st.current : null;
}

/**
 * One phase's 100 ms samples over time: the faded band at the left is the
 * warm-up FX doesn't count, the lit band the steady ±5% window when there is
 * one. With `pings`, the idle pings as dots instead.
 */
export function Graph({
  samples,
  warmupS,
  spanS,
  tone,
  band,
  live,
  pings,
  title,
  note,
}: {
  samples: number[];
  warmupS: number;
  spanS: number;
  tone: Tone;
  /** The counted span (seconds into the phase) and its mean, when it was steady. */
  band: { mid: number; fromS: number; toS: number; label: string } | null;
  live: boolean;
  pings?: number[] | null;
  title: string;
  note: string;
}) {
  const id = useId().replace(/:/g, "");
  const motion = useMotionOn();
  const c = TONE[tone];
  const W = 600;
  const H = 200;
  const pingView = pings != null;
  const shown = smooth(samples);
  const drawing = useLiveDraw(shown, live && motion && !pingView);
  // Before the first live frame the eased top is still 0: use the plain one.
  const top = pingView ? Math.max(1, ...pings) * 1.4 : drawing && drawing.top > 0 ? drawing.top : Math.max(1, band?.mid ?? 0, ...shown) * 1.25;
  const y = (v: number) => H - (Math.min(v, top) / top) * (H - 16);
  const x = (i: number) => (Math.min((i + 1) / 10, spanS) / spanS) * W;
  const pts = shown.map((v, i) => [x(i), y(v)] as const);
  const { d: line, end: last } = curve(pts, H, drawing?.upTo);
  const area = line && last && last[0] > pts[0][0] ? `${line} L ${last[0].toFixed(1)} ${H} L ${pts[0][0].toFixed(1)} ${H} Z` : "";
  const warmW = pingView ? 0 : (Math.min(warmupS, spanS) / spanS) * W;
  const bandTop = band ? y(band.mid * 1.05) : 0;
  const bandBottom = band ? y(band.mid * 0.95) : 0;
  return (
    <div className="grid gap-2">
      <div className="flex flex-wrap items-baseline justify-between gap-x-3 gap-y-1 px-1">
        <span className="font-mono text-cap font-semibold tracking-[0.1em] text-zinc-200 uppercase">{title}</span>
        <span className="font-mono text-cap text-zinc-400">{note}</span>
      </div>
      <div className="relative h-44 overflow-hidden rounded-xl bg-black/25 inner-line">
        <svg viewBox={`0 0 ${W} ${H}`} preserveAspectRatio="none" aria-hidden="true" className="absolute inset-0 h-full w-full">
          <defs>
            <linearGradient id={`${id}-warm`} x1="0" y1="0" x2="1" y2="0">
              <stop offset="0" stopColor="#bcb1a2" stopOpacity={0.09} />
              <stop offset="1" stopColor="#bcb1a2" stopOpacity={0} />
            </linearGradient>
          </defs>
          {[50, 100, 150].map((g) => (
            <line key={g} x1="0" y1={g} x2={W} y2={g} stroke="rgb(255 255 255 / 0.05)" strokeWidth={1} vectorEffect="non-scaling-stroke" />
          ))}
          {warmW > 0 && (
            <>
              <rect x="0" y="0" width={warmW} height={H} fill={`url(#${id}-warm)`} />
              <line x1={warmW} y1="0" x2={warmW} y2={H} stroke="#5a5249" strokeWidth={1} strokeDasharray="3 4" vectorEffect="non-scaling-stroke" />
            </>
          )}
          {band && (
            <rect
              x={(Math.min(band.fromS, spanS) / spanS) * W}
              y={bandTop}
              width={Math.max(1, ((Math.min(band.toS, spanS) - Math.min(band.fromS, spanS)) / spanS) * W)}
              height={Math.max(1, bandBottom - bandTop)}
              fill={c.glow}
              opacity={0.16}
            />
          )}
          {!pingView && area && <path d={area} fill={c.glow} opacity={0.22} />}
          {/* The glow is a wider faint stroke under the line, not a filter, so redrawing it every frame stays cheap. */}
          {!pingView && line && <path d={line} fill="none" stroke={c.glow} strokeWidth={7} strokeOpacity={0.35} strokeLinejoin="round" vectorEffect="non-scaling-stroke" />}
          {!pingView && line && (
            <path data-graph-line d={line} fill="none" stroke={c.base} strokeWidth={2.2} strokeLinejoin="round" vectorEffect="non-scaling-stroke" />
          )}
        </svg>
        {warmW > 0 && <span className="absolute top-2 left-2 font-mono text-[10px] tracking-[0.06em] text-zinc-400 uppercase">Warm-up · not counted</span>}
        {band && (
          <span className="absolute right-2.5 font-mono text-[10px] tracking-[0.06em] uppercase" style={{ top: `calc(${(bandTop / H) * 100}% - 16px)`, color: c.base }}>
            {band.label}
          </span>
        )}
        {pingView &&
          pings.map((v, i) => (
            <span
              key={i}
              aria-hidden="true"
              className="absolute -mt-1 -ml-1 size-2 rounded-full"
              style={{ left: `${3 + (i / Math.max(1, pings.length - 1, 19)) * 94}%`, top: `${(y(v) / H) * 100}%`, background: c.base, boxShadow: `0 0 8px ${c.glow}` }}
            />
          ))}
        {live && last && !pingView && (
          <span data-graph-head aria-hidden="true" className="absolute size-2.5 -translate-x-1/2 -translate-y-1/2" style={{ left: `${(last[0] / W) * 100}%`, top: `${(last[1] / H) * 100}%` }}>
            <span className="absolute inset-0 rounded-full" style={{ background: c.base }} />
            {motion && <span className="absolute inset-0 animate-ping rounded-full border" style={{ borderColor: c.base }} />}
          </span>
        )}
        <span data-graph-scale className="absolute right-2.5 bottom-2 font-mono text-[10px] text-zinc-400">
          {pingView ? `0–${Math.round(top)} ms` : `0–${Math.round(top).toLocaleString("en-US")} Mbps · ${spanS} s`}
        </span>
      </div>
    </div>
  );
}
