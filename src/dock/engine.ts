// The Origami dock's scene: three nested paper strips that fold out from a
// screen edge on springs, game cards that flip down, and a paper-plane
// launch. Plain DOM + one requestAnimationFrame loop that stops as soon as
// everything has settled, so an idle dock costs nothing.
//
// Coordinates: the scene is laid out in "scene units" over the whole monitor
// work area (CSS px / size scale). The real window is usually much smaller
// (just the tab or the pinned strip, so it never blocks clicks elsewhere) and
// only grows to the work area while the dock is open. `place()` moves the
// window; the scene is shifted by the window's offset so nothing jumps.

export type Edge = "top" | "left" | "right";
export type Action = "library" | "pc" | "settings";

export interface DockGame {
  id: number;
  name: string;
  meta: string;
  art: string | null;
  running: boolean;
}

export interface DockConfig {
  edge: Edge;
  pos: number;
  pinned: boolean;
  minimal: boolean;
  /** 0.7..1.4 */
  size: number;
  sounds: boolean;
  reduced: boolean;
  /** Hide everything but a pinned strip (a game is running). */
  inGame: boolean;
  /** A game from FX is running: the dock's self-check pauses, so a busy game can't make it plain for good. */
  gameRunning: boolean;
}

export interface Tele {
  fps: number | null;
  gpu: number | null;
  cpu: number | null;
  ram: number | null;
  now: string;
}

/** CSS-px rectangle relative to the work area's top-left. */
export interface Rect {
  x: number;
  y: number;
  w: number;
  h: number;
}

export interface Callbacks {
  /** Move/resize the window. null hides it. */
  place(r: Rect | null): Promise<void>;
  launch(id: number): void;
  action(a: Action): void;
  /** The user dragged the dock or toggled the pin. */
  patch(p: { edge?: Edge; pos?: number; pinned?: boolean }): void;
  /** Keyboard focus on (hotkey open) / off (closed). */
  focus(on: boolean): void;
  /** Telemetry strip visible or not, to start/stop polling. */
  teleVisible(v: boolean): void;
  /** Two animations in a row ran slow. Without it the dock doesn't time itself. */
  slow?(): void;
}

/** A frame slower than this (about 30 FPS) counts as slow, at any refresh rate. */
const SLOW_MS = 34;
/** An animation is slow when more than this share of its frames were. */
const SLOW_SHARE = 0.25;

const clamp = (v: number, a: number, b: number) => Math.max(a, Math.min(b, v));
const lerp = (a: number, b: number, t: number) => a + (b - a) * t;
const rad = (d: number) => (d * Math.PI) / 180;
/** Share of the way to a target to move this frame, given the share per
 * 60 Hz frame: the same speed at any refresh rate or frame time. */
const ease = (k: number, dt: number) => 1 - Math.pow(1 - k, dt * 60);

/** Last value written per element and property. Writing an unchanged style
 * still costs the browser style work, and the frame loop writes every frame. */
const written = new WeakMap<HTMLElement, Record<string, string>>();
function put(el: HTMLElement, prop: string, v: string) {
  let w = written.get(el);
  if (!w) written.set(el, (w = {}));
  if (w[prop] === v) return;
  w[prop] = v;
  if (prop === "cssText") el.style.cssText = v;
  else if (prop === "text") el.textContent = v;
  else el.style.setProperty(prop, v);
}

class Spring {
  x: number;
  v = 0;
  t: number;
  q: { t: number; at: number; snd: boolean }[] = [];
  constructor(
    v: number,
    private k = 210,
    private c = 21,
  ) {
    this.x = v;
    this.t = v;
  }
  set(t: number, delay = 0, snd = false) {
    this.q.push({ t, at: performance.now() + delay, snd });
  }
  step(dt: number, reduced: boolean, onSnd: () => void) {
    const n = performance.now();
    while (this.q.length && this.q[0].at <= n) {
      const o = this.q.shift()!;
      if (o.snd && Math.abs(o.t - this.t) > 40) onSnd();
      this.t = o.t;
    }
    if (reduced) {
      this.x = this.t;
      this.v = 0;
      return;
    }
    const a = -this.k * (this.x - this.t) - this.c * this.v;
    this.v += a * dt;
    this.x += this.v * dt;
  }
  get settled() {
    return !this.q.length && Math.abs(this.x - this.t) < 0.05 && Math.abs(this.v) < 0.05;
  }
}

// Crinkly paper sounds from filtered noise.
class Crinkle {
  private ac: AudioContext | null = null;
  private buf: AudioBuffer | null = null;
  on = true;
  init() {
    if (this.ac || !this.on) return;
    try {
      this.ac = new AudioContext();
      const len = (this.ac.sampleRate * 0.6) | 0;
      this.buf = this.ac.createBuffer(1, len, this.ac.sampleRate);
      const d = this.buf.getChannelData(0);
      for (let i = 0; i < len; i++) d[i] = (Math.random() * 2 - 1) * Math.pow(Math.random(), 3);
    } catch {
      this.ac = null;
    }
  }
  play(v = 0.2, f0 = 2200, len = 0.18) {
    const ac = this.ac;
    if (!ac || !this.buf || !this.on) return;
    const s = ac.createBufferSource();
    s.buffer = this.buf;
    const f = ac.createBiquadFilter();
    f.type = "bandpass";
    f.frequency.value = f0 + Math.random() * 2500;
    f.Q.value = 0.8;
    const g = ac.createGain();
    const t = ac.currentTime;
    g.gain.setValueAtTime(0, t);
    g.gain.linearRampToValueAtTime(v, t + 0.01);
    g.gain.exponentialRampToValueAtTime(0.001, t + len);
    s.connect(f).connect(g).connect(ac.destination);
    s.start(t, Math.random() * 0.05);
    s.stop(t + len + 0.02);
  }
}

const PIN = '<svg viewBox="0 0 24 24" width="17" height="17" aria-hidden="true"><path d="M9 3h6l-1 6 3 3v2h-4v6l-1 1-1-1v-6H7v-2l3-3z" fill="currentColor"/></svg>';
const ICONS: Record<string, string> = {
  check: '<path d="m5 12 4 4 10-10" fill="none" stroke="currentColor" stroke-width="2.6"/>',
  grid: '<path d="M4 4h7v7H4zM13 4h7v7h-7zM4 13h7v7H4zM13 13h7v7h-7z"/>',
  gear: '<circle cx="12" cy="12" r="3.4" fill="none" stroke="currentColor" stroke-width="2.4"/><path d="M12 2v4M12 18v4M2 12h4M18 12h4M5 5l3 3M16 16l3 3M5 19l3-3M16 8l3-3" stroke="currentColor" stroke-width="2.2"/>',
  x: '<path d="M6 6l12 12M18 6 6 18" stroke="currentColor" stroke-width="2.4"/>',
};
const ACTIONS: [string, string, Action | "close"][] = [
  ["grid", "Library", "library"],
  ["check", "Performance", "pc"],
  ["gear", "Settings", "settings"],
  ["x", "Close", "close"],
];

const esc = (s: string) => s.replace(/[&<>"']/g, (c) => `&#${c.charCodeAt(0)};`);

/** A painted cover for items without artwork. */
function paintCover(name: string, hue: number): string {
  const cv = document.createElement("canvas");
  cv.width = 240;
  cv.height = 320;
  const o = cv.getContext("2d");
  if (!o) return "";
  const gr = o.createLinearGradient(0, 0, 240, 320);
  gr.addColorStop(0, `hsl(${hue} 70% 45%)`);
  gr.addColorStop(1, `hsl(${(hue + 40) % 360} 60% 14%)`);
  o.fillStyle = gr;
  o.fillRect(0, 0, 240, 320);
  o.globalAlpha = 0.18;
  o.strokeStyle = "#fff";
  o.lineWidth = 2;
  for (let r = 16; r < 200; r += 18) {
    o.beginPath();
    o.arc(200, 60, r, 0, 6.283);
    o.stroke();
  }
  o.globalAlpha = 1;
  const sh = o.createLinearGradient(0, 170, 0, 320);
  sh.addColorStop(0, "rgba(0,0,0,0)");
  sh.addColorStop(1, "rgba(0,0,0,.8)");
  o.fillStyle = sh;
  o.fillRect(0, 170, 240, 150);
  o.fillStyle = "#fff";
  o.font = "700 26px 'Segoe UI Variable Display','Segoe UI',sans-serif";
  const words = name.toUpperCase().split(/\s+/);
  const lines: string[] = [];
  for (const w of words) {
    const l = lines.length ? lines[lines.length - 1] : null;
    if (l !== null && o.measureText(`${l} ${w}`).width < 208) lines[lines.length - 1] = `${l} ${w}`;
    else lines.push(w);
  }
  lines.slice(-3).forEach((l, i, a) => o.fillText(l, 16, 300 - (a.length - 1 - i) * 30, 208));
  return cv.toDataURL();
}

function hue(name: string) {
  let h = 2166136261;
  for (let i = 0; i < name.length; i++) {
    h ^= name.charCodeAt(i);
    h = Math.imul(h, 16777619);
  }
  return (h >>> 0) % 360;
}

export function createDock(host: HTMLElement, cb: Callbacks) {
  const root = document.createElement("div");
  root.className = "ori e-top";
  root.innerHTML =
    '<canvas class="o-trail"></canvas><div class="o-psh"></div><div class="o-dock"><div class="o-tilt"></div></div>' +
    '<div class="o-tab" role="button" aria-label="Open FX Launcher dock"><span>FX</span></div><div class="o-lab"><b></b><span></span></div>' +
    '<div class="o-flash"><div><small>TAKING OFF</small><b></b></div></div>';
  host.appendChild(root);
  const q = <T extends Element>(s: string) => root.querySelector(s) as T;
  const trailCv = q<HTMLCanvasElement>(".o-trail");
  const tc = trailCv.getContext("2d")!;
  const psh = q<HTMLElement>(".o-psh");
  const dock = q<HTMLElement>(".o-dock");
  const tilt = q<HTMLElement>(".o-tilt");
  const tab = q<HTMLElement>(".o-tab");
  const lab = q<HTMLElement>(".o-lab");
  const flash = q<HTMLElement>(".o-flash");
  const labName = lab.querySelector("b") as HTMLElement;
  const labMeta = lab.querySelector("span") as HTMLElement;
  const snd = new Crinkle();
  const crinkle = (v?: number, f?: number, l?: number) => snd.play(v, f, l);

  let cfg: DockConfig = { edge: "top", pos: 0.5, pinned: false, minimal: false, size: 1, sounds: true, reduced: false, inGame: false, gameRunning: false };
  let games: DockGame[] = [];
  let covers: string[] = [];
  /** Work area in CSS px. */
  let W = 1280;
  let H = 720;
  // Scene size in scene units.
  let SW = W;
  let SH = H;

  const st = { mode: "idle" as "idle" | "open" | "launch", peek: false, hover: -1, viaKey: false };
  let strips: HTMLElement[] = [];
  let cards: HTMLElement[] = [];
  /** Per strip: front shade, back shade, crease. Per card: sheen, lifted shadow. */
  let folds: HTMLElement[][] = [];
  let sheens: HTMLElement[] = [];
  let lifts: HTMLElement[] = [];
  let pops: Spring[] = [];
  let popWant: number[] = [];
  let hv: number[] = [];
  let T: Record<string, HTMLElement> = {};
  let hoverRect: DOMRect | null = null;
  let lastClient: { x: number; y: number } | null = null;
  let kb = false;
  let press: { x: number; y: number } | null = null;
  let drag = false;
  let ptr = { x: -999, y: -999 };
  let tiltA = 0;
  let tiltB = 0;
  let tabH = 0;
  let hiddenCard = -1;
  let plane: HTMLElement | null = null;
  let trail: { x: number; y: number; t: number }[] = [];
  /** Area the trail drew last frame (scene units): x0, y0, x1, y1. */
  let trailBox: [number, number, number, number] | null = null;
  let flashUntil = 0;
  const spark: number[] = [];
  let sparkKind: "ft" | "cpu" = "cpu";
  let tele: Tele = { fps: null, gpu: null, cpu: null, ram: null, now: "Desktop" };
  const sp = [new Spring(90), new Spring(180), new Spring(180)];

  // Current window rect (CSS px, work-area relative).
  let win: Rect | null = null;
  let placing = false;
  let placeAgain = false;
  let teleOn = false;

  const side = () => cfg.edge !== "top";
  function dims() {
    const n = Math.max(1, games.length);
    const min = cfg.pinned && cfg.minimal;
    if (!side()) {
      const cards = n * 116 + (n - 1) * 18 + 64;
      const len = Math.min(SW - 28, Math.max(min ? 560 : 720, cards));
      const k = Math.min(1, (len - 64 - (n - 1) * 18) / (n * 116));
      return { a: min ? 44 : 60, b: 184, c: 56, len, card: [116 * k, 156 * k] as const };
    }
    const cards = n * 108 + (n - 1) * 16 + 64;
    const len = Math.min(SH - 28, Math.max(560, cards));
    const k = Math.min(1, (len - 64 - (n - 1) * 16) / (n * 108));
    return { a: min ? 70 : 86, b: 188, c: 64, len, card: [156, 108 * k] as const };
  }
  function anchor() {
    const d = dims();
    const span = side() ? SH : SW;
    const x0 = clamp(cfg.pos * span - d.len / 2, 14, span - d.len - 14);
    return { x0, mid: x0 + d.len / 2 };
  }
  const rot = (f: number) => (cfg.edge === "top" ? `rotateX(${f}deg)` : cfg.edge === "left" ? `rotateY(${-f}deg)` : `rotateY(${f}deg)`);

  function build() {
    const e = cfg.edge;
    const d = dims();
    root.className = `ori e-${e}${cfg.pinned && cfg.minimal ? " min" : ""}${lite ? " lite" : ""}`;
    const face = (cls: string, inner: string) =>
      `<div class="face front paper ${cls}">${inner}<div class="crease"></div><div class="shade"></div></div><div class="face back paper"><div class="shade"></div></div>`;
    const sideW = side();
    const teleH =
      `<div class="in tele"><div class="mark">FX</div><div class="who"><small>now</small><b data-t="who">Desktop</b></div>` +
      `<div class="num"><b data-t="f">—</b><small>fps</small></div><div class="num"><b data-t="g">—</b><small>gpu</small></div>` +
      `<div class="num"><b data-t="c">—</b><small>cpu</small></div><div class="num"><b data-t="r">—</b><small>ram</small></div>` +
      `<canvas data-t="s" width="${sideW ? 128 : 300}" height="${sideW ? 88 : 68}"></canvas>` +
      `<button class="pin" aria-pressed="${cfg.pinned}" title="Keep telemetry visible (T)">${PIN}</button></div>`;
    const [cw, ch] = d.card;
    const cardsH = games.length
      ? games
          .map(
            (g, k) =>
              `<div class="ocard" data-k="${k}" title="${esc(g.name)}" style="width:${cw}px;height:${ch}px;background-image:url(&quot;${cssUrl(covers[k])}&quot;)"><i class="lift"></i><i class="gloss"><i class="sheen"></i></i>${g.running ? '<i class="run"></i>' : ""}</div>`,
          )
          .join("")
      : '<p class="empty">No games yet. Open the library to add some.</p>';
    const acts = ACTIONS.map(
      ([i, t, a]) =>
        `<button class="act${a === "close" ? " right" : ""}" data-a="${a}" title="${t}"><svg viewBox="0 0 24 24" width="16" height="16" fill="currentColor" aria-hidden="true">${ICONS[i]}</svg><span>${t}</span></button>`,
    ).join("");
    tilt.innerHTML = `<div class="s s1">${face("p1", teleH)}<div class="s s2">${face("p2 cards", `<div class="in">${cardsH}</div>`)}<div class="s s3">${face("p3", `<div class="in acts">${acts}</div>`)}</div></div></div>`;
    strips = [...tilt.querySelectorAll<HTMLElement>(".s")];
    cards = [...tilt.querySelectorAll<HTMLElement>(".ocard")];
    folds = strips.map((el) => {
      const [front, back] = [el.children[0], el.children[1]];
      return [front.querySelector(":scope>.shade"), back.firstElementChild, front.querySelector(":scope>.crease")] as HTMLElement[];
    });
    sheens = cards.map((c) => c.querySelector(".sheen") as HTMLElement);
    lifts = cards.map((c) => c.querySelector(".lift") as HTMLElement);
    const set = (el: HTMLElement, o: Record<string, number>) => Object.entries(o).forEach(([k, v]) => el.style.setProperty(k, `${v}px`));
    if (e === "top") {
      set(strips[0], { left: 0, top: 0, width: d.len, height: d.a });
      set(strips[1], { left: 0, top: d.a, width: d.len, height: d.b });
      set(strips[2], { left: 0, top: d.b, width: d.len, height: d.c });
    } else if (e === "left") {
      set(strips[0], { left: 0, top: 0, width: d.a, height: d.len });
      set(strips[1], { left: d.a, top: 0, width: d.b, height: d.len });
      set(strips[2], { left: d.b, top: 0, width: d.c, height: d.len });
    } else {
      set(strips[0], { left: 0, top: 0, width: d.a, height: d.len });
      set(strips[1], { left: -d.b, top: 0, width: d.b, height: d.len });
      set(strips[2], { left: -d.c, top: 0, width: d.c, height: d.len });
    }
    const og = e === "top" ? "50% 0" : e === "left" ? "0 50%" : "100% 50%";
    strips.forEach((s) => (s.style.transformOrigin = og));
    tilt.style.transformOrigin = og;
    pops = games.map(() => new Spring(90, 260, 20));
    popWant = games.map(() => 90);
    hv = games.map(() => 0);
    T = {};
    tilt.querySelectorAll<HTMLElement>("[data-t]").forEach((el) => (T[el.dataset.t!] = el));
    drawTele();
    kick();
  }

  // ---------- modes ----------
  function setAll(t: number[], del: number[], sndOn = true) {
    sp.forEach((s, i) => {
      s.q = [];
      s.set(t[i], del[i], sndOn);
    });
  }
  function applyState(closing = false) {
    if (st.mode !== "idle") setAll([0, 0, 0], [0, 120, 240]);
    else {
      const t = cfg.pinned ? [0, 180, 180] : [st.peek ? 54 : 90, 180, 180];
      setAll(t, closing ? [260, 130, 0] : [0, 0, 0], closing);
    }
    kick();
  }
  function open(viaKey = false) {
    if (st.mode !== "idle") return;
    snd.init();
    st.mode = "open";
    st.peek = false;
    st.hover = viaKey ? 0 : -1;
    st.viaKey = viaKey;
    kb = viaKey;
    applyState();
    if (viaKey) cb.focus(true);
  }
  function close() {
    if (st.mode !== "open" && st.mode !== "launch") return;
    st.mode = "idle";
    st.hover = -1;
    applyState(true);
    cb.focus(false);
    st.viaKey = false;
  }
  function togglePin() {
    cfg = { ...cfg, pinned: !cfg.pinned };
    tilt.querySelectorAll(".pin").forEach((b) => b.setAttribute("aria-pressed", String(cfg.pinned)));
    cb.patch({ pinned: cfg.pinned });
    root.classList.toggle("min", cfg.pinned && cfg.minimal);
    if (st.mode === "idle") applyState(true);
    kick();
  }

  function launch(k: number) {
    if (st.mode !== "open" || !games[k]) return;
    st.mode = "launch";
    st.hover = -1;
    const el = cards[k];
    const r = el.getBoundingClientRect();
    const { x: ox, y: oy } = win ?? { x: 0, y: 0 };
    const s = cfg.size;
    const x = (r.left + ox) / s;
    const y = (r.top + oy) / s;
    const w = r.width / s;
    const h = r.height / s;
    hiddenCard = k;
    const pl = document.createElement("div");
    pl.className = "plane";
    pl.style.cssText = `left:${x}px;top:${y}px;width:${w}px;height:${h}px;background-image:url("${cssUrl(covers[k])}")`;
    root.appendChild(pl);
    plane = pl;
    trail = [];
    const n = cfg.edge === "top" ? [0, 1] : cfg.edge === "left" ? [1, 0] : [-1, 0];
    const l = cfg.edge === "top" ? [x + w / 2 > SW / 2 ? -1 : 1, 0] : [0, y + h / 2 > SH / 2 ? -1 : 1];
    const P = [
      [0, 0],
      [n[0] * 40, n[1] * 40],
      [n[0] * 230 + l[0] * 90, n[1] * 230 + l[1] * 90],
      [n[0] * 420 + l[0] * 380, n[1] * 420 + l[1] * 380],
      [n[0] * 400 + l[0] * 820, n[1] * 400 + l[1] * 820],
      [n[0] * 160 + l[0] * 1500, n[1] * 160 + l[1] * 1500],
    ];
    const ang = (a: number[], b: number[]) => (Math.atan2(b[1] - a[1], b[0] - a[0]) * 180) / Math.PI + 90;
    const RECT = "polygon(0% 0%,100% 0%,100% 100%,0% 100%)";
    const HALF = "polygon(20% 0%,80% 0%,100% 100%,0% 100%)";
    const PL = "polygon(50% 0%,100% 100%,50% 78%,0% 100%)";
    const a1 = ang(P[1], P[2]);
    let prev = a1;
    const A = [0, a1];
    for (let i = 2; i < P.length; i++) {
      let a = ang(P[i - 1], P[i]);
      while (a - prev > 180) a -= 360;
      while (a - prev < -180) a += 360;
      A.push(a);
      prev = a;
    }
    const tr = (i: number, sc: number) => `translate(${P[i][0]}px,${P[i][1]}px) rotate(${A[i]}deg) scale(${sc})`;
    // Reduced motion: the card just fades, so a launch still shows.
    if (cfg.reduced) pl.animate([{ opacity: 1 }, { opacity: 0 }], { duration: 250, easing: "ease-out", fill: "forwards" });
    else {
      pl.animate(
        [
          { transform: tr(0, 1), clipPath: RECT, offset: 0 },
          { transform: `translate(0,${-n[1] * 6}px) scale(.85)`, clipPath: HALF, offset: 0.1 },
          { transform: tr(1, 0.6), clipPath: PL, offset: 0.24, easing: "ease-in" },
          { transform: tr(2, 0.55), clipPath: PL, offset: 0.42 },
          { transform: tr(3, 0.5), clipPath: PL, offset: 0.6 },
          { transform: tr(4, 0.42), clipPath: PL, offset: 0.8 },
          { transform: tr(5, 0.3), clipPath: PL, offset: 1 },
        ],
        { duration: 2100, easing: "linear", fill: "forwards" },
      );
    }
    crinkle(0.25, 1800, 0.12);
    const id = games[k].id;
    const name = games[k].name;
    setTimeout(() => crinkle(0.18, 600, 0.6), 550);
    setTimeout(() => {
      if (cfg.reduced) return;
      flash.querySelector("b")!.textContent = name;
      flash.classList.remove("go");
      void flash.offsetWidth;
      flash.classList.add("go");
      flashUntil = performance.now() + 2000;
      kick();
    }, 500);
    setTimeout(() => cb.launch(id), cfg.reduced ? 0 : 450);
    setTimeout(() => close(), cfg.reduced ? 0 : 800);
    setTimeout(
      () => {
        pl.remove();
        if (plane === pl) plane = null;
        hiddenCard = -1;
        kick();
      },
      cfg.reduced ? 300 : 2200,
    );
    kick();
  }

  // ---------- window rect ----------
  function wantRect(f0: number): Rect | null {
    const s = cfg.size;
    const full = { x: 0, y: 0, w: W, h: H };
    const d = dims();
    const { x0, mid } = anchor();
    const moving = !sp.every((x) => x.settled);
    const busy = st.mode !== "idle" || press || plane || performance.now() < flashUntil;
    // Pinned strip: hovering doesn't change it (no peek), so the window keeps
    // its size and origin; it only grows in depth while a fold animates.
    const small = !!win && win.w < W * s - 2 && win.h < H * s - 2;
    if (cfg.pinned && f0 < 1 && !busy && (small || !moving)) {
      const depth = (moving ? d.a + d.b + 60 : d.a) * s;
      if (!side()) return { x: x0 * s, y: 0, w: d.len * s, h: depth };
      return { x: cfg.edge === "left" ? 0 : SW * s - depth, y: x0 * s, w: depth, h: d.len * s };
    }
    if (busy || st.peek || moving) return full;
    if (cfg.inGame && !cfg.pinned) return null;
    // Just the corner tab.
    const tw = 120;
    const td = 56;
    if (!side()) return { x: (mid - tw / 2) * s, y: 0, w: tw * s, h: td * s };
    return { x: cfg.edge === "left" ? 0 : (SW - td) * s, y: (mid - tw / 2) * s, w: td * s, h: tw * s };
  }
  const same = (a: Rect | null, b: Rect | null) =>
    a === b || (!!a && !!b && Math.round(a.x) === Math.round(b.x) && Math.round(a.y) === Math.round(b.y) && Math.round(a.w) === Math.round(b.w) && Math.round(a.h) === Math.round(b.h));

  let placedAt = 0;
  async function syncRect(r: Rect | null) {
    if (same(r, win)) return;
    if (placing) {
      placeAgain = true;
      return;
    }
    placing = true;
    // Hide for the frame where window and content disagree (only when the
    // content has to move; a right-edge strip grows leftwards so it moves too).
    const shifts = !win || !r || Math.round(r.x) !== win.x || Math.round(r.y) !== win.y;
    if (shifts) root.style.visibility = "hidden";
    placedAt = performance.now();
    try {
      await cb.place(r);
    } catch (e) {
      console.warn("dock place failed", e);
    }
    placedAt = performance.now();
    win = r ? { x: Math.round(r.x), y: Math.round(r.y), w: Math.round(r.w), h: Math.round(r.h) } : null;
    positionRoot();
    requestAnimationFrame(() => {
      root.style.visibility = "";
      placing = false;
      if (placeAgain) {
        placeAgain = false;
        kick();
      }
    });
  }
  function positionRoot() {
    const o = win ?? { x: 0, y: 0 };
    root.style.width = `${SW}px`;
    root.style.height = `${SH}px`;
    root.style.transform = `translate(${-o.x}px,${-o.y}px) scale(${cfg.size})`;
  }

  // ---------- input ----------
  const pt = (e: { clientX: number; clientY: number }) => {
    const o = win ?? { x: 0, y: 0 };
    return { x: (e.clientX + o.x) / cfg.size, y: (e.clientY + o.y) / cfg.size };
  };
  function snapTo(p: { x: number; y: number }) {
    const d: Record<Edge, number> = { top: p.y, left: p.x, right: SW - p.x };
    const e = (Object.keys(d) as Edge[]).reduce((a, b) => (d[a] <= d[b] ? a : b));
    const pos = clamp(e === "top" ? p.x / SW : p.y / SH, 0, 1);
    const rebuild = e !== cfg.edge;
    cfg = { ...cfg, edge: e, pos };
    if (rebuild) build();
  }

  const onDown = (e: PointerEvent) => {
    snd.init();
    const p = pt(e);
    const tg = e.target as Element;
    if (tg.closest(".pin")) {
      togglePin();
      return;
    }
    if (st.mode === "idle" && (tg.closest(".o-tab") || tg.closest(".s1"))) {
      press = p;
      drag = false;
      root.setPointerCapture(e.pointerId);
      kick();
      return;
    }
    if (st.mode === "open") {
      const c = tg.closest<HTMLElement>(".ocard");
      if (c) {
        launch(+c.dataset.k!);
        return;
      }
      const a = tg.closest<HTMLElement>(".act");
      if (a) {
        crinkle(0.12, 3000, 0.08);
        const what = a.dataset.a as Action | "close";
        if (what !== "close") cb.action(what);
        close();
        return;
      }
      if (!tg.closest(".o-dock")) close();
      return;
    }
    // Idle, full window (peeking) and the click missed the dock: get out of the way.
    if (st.mode === "idle" && !tg.closest(".o-dock")) {
      st.peek = false;
      ptr = { x: -999, y: -999 };
      applyState();
    }
  };
  const onMove = (e: PointerEvent) => {
    const p = pt(e);
    ptr = p;
    lastClient = { x: e.clientX, y: e.clientY };
    kb = false;
    kick();
    if (press) {
      if (!drag && Math.hypot(p.x - press.x, p.y - press.y) > 6) {
        drag = true;
        st.peek = false;
      }
      if (drag) snapTo(p);
      return;
    }
    const c = (e.target as Element).closest?.(".ocard") as HTMLElement | null;
    const h = st.mode === "open" && c ? +c.dataset.k! : -1;
    if (h !== st.hover) {
      st.hover = h;
      hoverRect = h >= 0 ? cards[h].getBoundingClientRect() : null;
      if (h >= 0) crinkle(0.05, 4200, 0.05);
    }
  };
  const onUp = () => {
    if (press && !drag) open(false);
    if (drag) {
      cb.patch({ edge: cfg.edge, pos: cfg.pos });
      applyState(false);
    }
    press = null;
    drag = false;
    kick();
  };
  const onLeave = (e: MouseEvent) => {
    // Resizing the window under the cursor fires a spurious leave.
    if (e.relatedTarget || press || performance.now() - placedAt < 250) return;
    ptr = { x: -999, y: -999 };
    if (st.mode === "open") st.hover = -1;
    kick();
  };
  const onKey = (e: KeyboardEvent) => {
    if (e.key === "Escape" && st.mode === "open") close();
    if ((e.key === "t" || e.key === "T") && !e.altKey && !e.ctrlKey && !e.metaKey) togglePin();
    if (st.mode === "open" && /^Arrow/.test(e.key) && games.length) {
      e.preventDefault();
      kb = true;
      const d = /Right|Down/.test(e.key) ? 1 : -1;
      const n = games.length;
      st.hover = st.hover < 0 ? (d > 0 ? 0 : n - 1) : (st.hover + d + n) % n;
      crinkle(0.05, 4200, 0.05);
    }
    if (st.mode === "open" && e.key === "Enter" && st.hover >= 0) {
      e.preventDefault();
      launch(st.hover);
    }
    kick();
  };
  const onBlur = () => {
    // Opened with the hotkey and the user clicked away: fold up.
    if (st.mode === "open" && st.viaKey) close();
  };
  root.addEventListener("pointerdown", onDown);
  window.addEventListener("pointermove", onMove);
  root.addEventListener("pointerup", onUp);
  window.addEventListener("mouseout", onLeave);
  window.addEventListener("keydown", onKey);
  window.addEventListener("blur", onBlur);

  // ---------- telemetry ----------
  function drawTele() {
    if (!T.f) return;
    const n = (v: number | null, suf = "%") => (v == null ? "—" : `${Math.round(v)}${suf}`);
    T.who.textContent = tele.now;
    T.f.textContent = n(tele.fps, "");
    T.g.textContent = n(tele.gpu);
    T.c.textContent = n(tele.cpu);
    T.r.textContent = n(tele.ram);
    const cv = T.s as unknown as HTMLCanvasElement;
    const o = cv.getContext("2d");
    if (!o) return;
    const Wc = cv.width;
    const Hc = cv.height;
    o.clearRect(0, 0, Wc, Hc);
    const ink = getComputedStyle(root).getPropertyValue("--o-ink1").trim() || "#1d2230";
    o.globalAlpha = 0.18;
    o.strokeStyle = ink;
    o.lineWidth = 1;
    o.beginPath();
    o.moveTo(0, Hc - 1);
    o.lineTo(Wc, Hc - 1);
    o.stroke();
    o.globalAlpha = 1;
    if (spark.length < 2) return;
    const max = sparkKind === "ft" ? Math.max(...spark, 20) : 100;
    o.strokeStyle = getComputedStyle(root).getPropertyValue("--o-accent").trim() || "#ff7a59";
    o.lineWidth = 3;
    o.lineJoin = "round";
    o.beginPath();
    spark.forEach((v, i) => {
      const x = (i / 39) * Wc;
      const y = Hc - 4 - (v / max) * (Hc - 10);
      if (i) o.lineTo(x, y);
      else o.moveTo(x, y);
    });
    o.stroke();
    o.globalAlpha = 0.55;
    o.fillStyle = ink;
    o.font = `500 ${side() ? 16 : 17}px Consolas, monospace`;
    o.textAlign = "right";
    o.textBaseline = "top";
    o.fillText(sparkKind === "ft" ? "frame ms" : "cpu", Wc - 2, 2);
    o.globalAlpha = 1;
  }

  const cssUrl = (u?: string | null) => (u ?? "").replace(/["'\()\s]/g, (c) => "%" + c.charCodeAt(0).toString(16).padStart(2, "0"));

  // ---------- frame ----------
  let raf = 0;
  let last = performance.now();
  let inFrame = false;
  let frames = 0;
  let watchdog = 0;
  /** Self-check: frames timed in this animation, how many were slow, slow animations in a row. */
  let run = { n: 0, slow: 0, skip: 2 };
  let slowRuns = 0;
  let lite = false;
  /** Asks for a frame. From inside the loop `last` is kept, so the next step
   * covers the whole frame interval, not just the time after this frame's work. */
  function kick() {
    if (raf) return;
    if (!inFrame) last = performance.now();
    raf = requestAnimationFrame(frame);
    // rAF is paused while the window is hidden; make sure a frame runs anyway.
    if (!watchdog) {
      const at = frames;
      watchdog = window.setTimeout(() => {
        watchdog = 0;
        if (raf && frames === at) {
          cancelAnimationFrame(raf);
          raf = 0;
          // A forced frame's gap is the watchdog's delay; the run starts
          // over, so the check errs toward keeping the full look.
          run = { n: 0, slow: 0, skip: 2 };
          frame(performance.now(), true);
        }
      }, 120);
    }
  }
  function frame(now: number, forced = false) {
    raf = 0;
    frames++;
    const gap = now - last;
    inFrame = true;
    try {
      step(now);
    } finally {
      inFrame = false;
    }
    selfCheck(gap, forced);
  }
  /** Times the dock's own animations. The first frames of each one and frames
   * while hidden don't count; when two animations in a row are slow, `cb.slow`. */
  function selfCheck(gap: number, forced: boolean) {
    if (!cb.slow || lite || cfg.reduced) return;
    if (cfg.gameRunning) {
      run = { n: 0, slow: 0, skip: 2 };
      slowRuns = 0;
      return;
    }
    if (forced || document.hidden) run = { n: 0, slow: 0, skip: 2 };
    else if (run.skip > 0) run.skip--;
    else {
      run.n++;
      if (gap > SLOW_MS) run.slow++;
    }
    if (raf) return; // still animating
    if (run.n >= 20) {
      slowRuns = run.slow / run.n > SLOW_SHARE ? slowRuns + 1 : 0;
      if (slowRuns >= 2) cb.slow();
    }
    run = { n: 0, slow: 0, skip: 2 };
  }
  function step(now: number) {
    const dt = clamp((now - last) / 1000, 0, 0.033);
    last = now;
    const reduced = cfg.reduced;
    const d = dims();
    const sd = side();
    const { x0, mid } = anchor();
    const o = win ?? { x: 0, y: 0 };
    // Read layout before this frame writes any style: a read after a write
    // makes the browser lay the page out twice in one frame.
    const hovR = st.mode === "open" && st.hover >= 0 && cards[st.hover] ? cards[st.hover].getBoundingClientRect() : null;
    const planeR = plane && !reduced ? plane.getBoundingClientRect() : null;
    put(dock, "cssText", !sd ? `left:${x0}px;top:0;width:${d.len}px;height:${d.a}px` : `left:${cfg.edge === "left" ? 0 : SW - d.a}px;top:${x0}px;width:${d.a}px;height:${d.len}px`);
    sp.forEach((s) => s.step(dt, reduced, () => crinkle()));
    const f = sp.map((s) => s.x);
    const vis = [f[0] < 89.5, f[0] < 89.5 && f[1] < 178.5, f[0] < 89.5 && f[1] < 178.5 && f[2] < 178.5];
    strips.forEach((el, i) => {
      put(el, "transform", rot(f[i]));
      put(el, "visibility", vis[i] ? "visible" : "hidden");
      const s = Math.abs(Math.sin(rad(f[i])));
      const [shade, backShade, crease] = folds[i];
      put(shade, "opacity", (s * 0.85).toFixed(3));
      put(backShade, "opacity", (s * 0.5 + (f[i] > 90 ? 0.1 : 0)).toFixed(3));
      put(crease, "opacity", (s * 0.9).toFixed(3));
    });
    const c0 = Math.max(0, Math.cos(rad(f[0])));
    const c1 = Math.max(0, Math.cos(rad(f[1])));
    const c2 = Math.max(0, Math.cos(rad(f[2])));
    const vd = vis[0] ? d.a * c0 + (vis[1] ? d.b * c1 + (vis[2] ? d.c * c2 : 0) : 0) : 0;

    // Telemetry polling only while the strip shows.
    const tv = vis[0] && f[0] < 60;
    if (tv !== teleOn) {
      teleOn = tv;
      cb.teleVisible(tv);
    }

    // Peek: the cursor is near the tab. Never when pinned: lifting the next
    // panel there folds its blank back over the telemetry.
    if (st.mode === "idle" && !press && ptr.x > -900) {
      const along = sd ? ptr.y : ptr.x;
      const depth = cfg.edge === "top" ? ptr.y : cfg.edge === "left" ? ptr.x : SW - ptr.x;
      const near = !cfg.pinned && Math.abs(along - mid) < 95 && depth < 100;
      if (near !== st.peek) {
        st.peek = near;
        applyState(false);
        if (near) crinkle(0.07, 3500, 0.08);
      }
    } else if (st.mode === "idle" && ptr.x <= -900 && st.peek) {
      st.peek = false;
      applyState(false);
    }

    // Tilt toward the cursor.
    const ta = !reduced && st.mode === "open" && ptr.x > -900 ? clamp(((sd ? ptr.y : ptr.x) - mid) / d.len, -1, 1) * 6 : 0;
    const tb = !reduced && st.mode === "open" && ptr.x > -900 ? clamp(((cfg.edge === "top" ? ptr.y : cfg.edge === "left" ? ptr.x : SW - ptr.x) - 200) / 400, -1, 1) * -3 : 0;
    tiltA = reduced ? ta : lerp(tiltA, ta, ease(0.08, dt));
    tiltB = reduced ? tb : lerp(tiltB, tb, ease(0.08, dt));
    put(
      tilt,
      "transform",
      cfg.edge === "top" ? `rotateY(${tiltA}deg) rotateX(${tiltB}deg)` : `rotateX(${cfg.edge === "left" ? -tiltA : tiltA}deg) rotateY(${cfg.edge === "left" ? -tiltB : tiltB}deg)`,
    );

    // Cast shadow.
    const so = (Math.min(1, vd / 40) * 0.6).toFixed(3);
    if (cfg.edge === "top") put(psh, "cssText", `opacity:${so};left:${x0 + 10}px;top:0;width:${d.len - 20}px;height:${vd}px;transform:translateY(14px)`);
    else
      put(
        psh,
        "cssText",
        `opacity:${so};top:${x0 + 10}px;height:${d.len - 20}px;width:${vd}px;left:${cfg.edge === "left" ? 0 : SW - vd}px;transform:translateX(${cfg.edge === "left" ? 14 : -14}px)`,
      );

    // Cards flip down one after another.
    let cardsBusy = false;
    cards.forEach((el, k) => {
      const want = st.mode !== "idle" && f[1] < 50 ? 0 : 90;
      if (want !== popWant[k]) {
        popWant[k] = want;
        pops[k].q = [];
        pops[k].set(want, want === 0 ? k * 65 : 0);
      }
      pops[k].step(dt, reduced, () => {});
      const hvT = st.mode === "open" && st.hover === k ? 1 : 0;
      hv[k] = reduced ? hvT : lerp(hv[k], hvT, ease(0.18, dt));
      if (!pops[k].settled || Math.abs(hv[k] - hvT) > 0.01) cardsBusy = true;
      const h = hv[k];
      let tx = 0;
      let ty = 0;
      if (h > 0.01 && !kb && hoverRect && lastClient && st.hover === k && !reduced) {
        ty = clamp((lastClient.x - (hoverRect.left + hoverRect.width / 2)) / (hoverRect.width / 2), -1, 1) * 14 * h;
        tx = -clamp((lastClient.y - (hoverRect.top + hoverRect.height / 2)) / (hoverRect.height / 2), -1, 1) * 10 * h;
      }
      put(el, "transform", `rotateX(${-pops[k].x}deg) translateZ(${h * 36}px) rotateX(${tx}deg) rotateY(${ty}deg) scale(${1 + h * 0.06})`);
      // The lifted shadow fades in on its own layer: animating a blurred
      // box-shadow would repaint the card every frame.
      put(lifts[k], "opacity", h.toFixed(3));
      put(el, "visibility", pops[k].x > 88 || f[1] > 85 || hiddenCard === k ? "hidden" : "visible");
      // The sheen is 2.6x the card's width; this matches the old
      // background-position of (100 - h * 60 - ty * 2)%.
      put(sheens[k], "transform", `translateX(${(-(100 - h * 60 - ty * 2) * (1.6 / 2.6)).toFixed(2)}%)`);
    });

    // Hover label (moved with a transform, so it never triggers layout).
    if (hovR) {
      const cx = Math.round(((hovR.left + hovR.width / 2 + o.x) / cfg.size) * 10) / 10;
      const cy = Math.round(((hovR.top + hovR.height / 2 + o.y) / cfg.size) * 10) / 10;
      const sum = d.a + d.b + d.c;
      put(labName, "text", games[st.hover].name);
      put(labMeta, "text", games[st.hover].meta);
      put(lab, "opacity", "1");
      put(
        lab,
        "transform",
        cfg.edge === "top"
          ? `translate(${cx}px,${sum + 16}px) translateX(-50%)`
          : cfg.edge === "left"
            ? `translate(${sum + 16}px,${cy}px) translateY(-50%)`
            : `translate(${SW - sum - 16}px,${cy}px) translate(-100%,-50%)`,
      );
    } else put(lab, "opacity", "0");

    // Corner tab (never shown while pinned: the strip is the handle).
    const showTab = st.mode === "idle" && !cfg.pinned && !(cfg.inGame && !st.peek);
    const tabT = (st.peek || drag) && st.mode === "idle" ? 1 : 0;
    tabH = reduced ? tabT : lerp(tabH, tabT, ease(0.15, dt));
    const off = st.mode === "idle" ? d.a * (vis[0] ? c0 : 0) : 0;
    const ax = cfg.edge === "top" ? mid : cfg.edge === "left" ? 0 : SW;
    const ay = cfg.edge === "top" ? 0 : mid;
    const rr = cfg.edge === "top" ? 0 : cfg.edge === "left" ? -90 : 90;
    put(tab, "transform", `translate(${ax}px,${ay}px) rotate(${rr}deg) translate(0,${off - 4 + tabH * 8}px) scale(${1 + tabH * 0.22}) translate(-48px,0)`);
    put(tab, "opacity", showTab ? "1" : "0");
    put(tab, "pointer-events", showTab ? "auto" : "none");

    // Paper-plane trail.
    const trailBusy = !!plane || trail.length > 0;
    if (trailBusy) {
      // Clear only where the last frame drew, not the whole work area.
      if (trailBox) tc.clearRect(trailBox[0] - 8, trailBox[1] - 8, trailBox[2] - trailBox[0] + 16, trailBox[3] - trailBox[1] + 16);
      trailBox = null;
      if (planeR) trail.push({ x: (planeR.left + planeR.width / 2 + o.x) / cfg.size, y: (planeR.top + planeR.height / 2 + o.y) / cfg.size, t: now });
      trail = trail.filter((p) => now - p.t < 1300);
      if (trail.length > 1) {
        const xs = trail.map((p) => p.x);
        const ys = trail.map((p) => p.y);
        trailBox = [Math.min(...xs), Math.min(...ys), Math.max(...xs), Math.max(...ys)];
        tc.setLineDash([7, 9]);
        tc.lineWidth = 2.5;
        tc.lineCap = "round";
        for (let i = 1; i < trail.length; i++) {
          const a = 1 - (now - trail[i].t) / 1300;
          tc.strokeStyle = `rgba(243,237,226,${(a * 0.7).toFixed(3)})`;
          tc.beginPath();
          tc.moveTo(trail[i - 1].x, trail[i - 1].y);
          tc.lineTo(trail[i].x, trail[i].y);
          tc.stroke();
        }
        tc.setLineDash([]);
      }
    }

    syncRect(wantRect(f[0]));

    const busy =
      !sp.every((s) => s.settled) ||
      cardsBusy ||
      Math.abs(tabH - tabT) > 0.005 ||
      Math.abs(tiltA - ta) > 0.01 ||
      Math.abs(tiltB - tb) > 0.01 ||
      trailBusy ||
      now < flashUntil ||
      !!press ||
      placing;
    if (busy) kick();
  }

  function layout() {
    SW = W / cfg.size;
    SH = H / cfg.size;
    trailCv.width = Math.ceil(SW);
    trailCv.height = Math.ceil(SH);
    trailCv.style.width = `${SW}px`;
    trailCv.style.height = `${SH}px`;
    flash.style.width = `${SW}px`;
    flash.style.height = `${SH}px`;
    positionRoot();
  }

  return {
    /** Work area size in CSS px. */
    setArea(w: number, h: number) {
      W = w;
      H = h;
      win = null; // force a re-place
      layout();
      build();
    },
    setConfig(c: DockConfig) {
      const rebuild = c.edge !== cfg.edge || c.minimal !== cfg.minimal || c.pinned !== cfg.pinned || c.size !== cfg.size;
      const pinChanged = c.pinned !== cfg.pinned;
      // While dragging, the dock owns edge/pos.
      cfg = drag ? { ...c, edge: cfg.edge, pos: cfg.pos } : c;
      snd.on = c.sounds;
      if (rebuild) {
        layout();
        build();
      }
      if (pinChanged && st.mode === "idle") applyState(true);
      kick();
    },
    setGames(g: DockGame[]) {
      const changed = g.length !== games.length || g.some((x, i) => x.id !== games[i]?.id || x.art !== games[i]?.art || x.running !== games[i]?.running || x.name !== games[i]?.name);
      games = g;
      if (!changed) return;
      covers = g.map((x) => x.art ?? paintCover(x.name, hue(x.name)));
      if (st.mode === "launch") return; // rebuild after the plane leaves
      build();
    },
    setTele(t: Tele) {
      tele = t;
      const ft = t.fps && t.fps > 0 ? 1000 / t.fps : null;
      const kind = ft != null ? "ft" : "cpu";
      if (kind !== sparkKind) spark.length = 0;
      sparkKind = kind;
      spark.push(ft ?? t.cpu ?? 0);
      while (spark.length > 40) spark.shift();
      drawTele();
    },
    toggle() {
      if (st.mode === "idle") open(true);
      else close();
    },
    repaint() {
      drawTele();
      kick();
    },
    /** Without the costly touches: paper texture, card sheen, blurred cast shadow. */
    setLite(on: boolean) {
      lite = on;
      root.classList.toggle("lite", on);
      if (!on) {
        run = { n: 0, slow: 0, skip: 2 };
        slowRuns = 0;
      }
    },
    destroy() {
      cancelAnimationFrame(raf);
      clearTimeout(watchdog);
      root.removeEventListener("pointerdown", onDown);
      window.removeEventListener("pointermove", onMove);
      root.removeEventListener("pointerup", onUp);
      window.removeEventListener("mouseout", onLeave);
      window.removeEventListener("keydown", onKey);
      window.removeEventListener("blur", onBlur);
      root.remove();
    },
  };
}

export type Dock = ReturnType<typeof createDock>;
