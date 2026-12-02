// Fixture gallery: the real app on a mocked Tauri backend. Never in the app's `vite build`; `vite build --mode demo`
// builds it alone as the public web demo (Marquee and invented data by default, no debug banner, and anything that
// would change a PC fails with a plain "not in the web demo" message). With the dev server up:
//   http://localhost:1420/gallery.html?state=healthy&view=optimizer&tab=sessions&report=101&expand=details&perf=1
// state: empty|healthy|learning|worse|live|errors|history  view: all|games|apps|favorites|recent|settings|optimizer|module:space|module:debloat
// tab: health|sessions|changes|network|boost (view=optimizer), clean|map (module:space), settings|startup|apps|skip (module:debloat)  expand: good,details  window=dock (dock=closed, docklite=1)  perf=1: Performance Mode.
// docklite=1 on the main window: the dock's plain look is saved, so Settings offers the full look again.
// theme=<preset id>, e.g. marquee. search=<text>: the search dropdown open with that typed. card=<report id>: the card a finished check leaves. category=<item id>: the category dialog.
// sim=speed: a live download on the speed graph (pair with tab=network&scroll=speed-test) to judge its motion.
// Free up space: tab=games (module:space) shows the Games tab; the admin items sit at the end of tab=clean.
// Unmocked commands: red banner, <html data-unmocked>, console "[gallery] status". Shots: scripts/gallery-shots.mjs.
// Search finds features: findcheck=1 opens every setting and tool search knows (src/lib/features.ts), as search does, and fails on one that never shows.
import { StrictMode, type ComponentType } from "react";
import { createRoot } from "react-dom/client";
import { mockConvertFileSrc, mockIPC, mockWindows } from "@tauri-apps/api/mocks";
import type { Cmd, Fixture, GalleryState } from "./fixtures";
import type { View } from "../lib/store";

declare global {
  interface Window {
    __galleryUnmocked?: string[];
  }
}

const MARKER = "FX_GALLERY_MARKER";
const DEMO = import.meta.env.MODE === "demo";
const DEMO_REFUSAL = "Not in the web demo. Download FX Launcher to try it.";
const q = new URLSearchParams(location.search);
const isDock = q.get("window") === "dock";
const perf = q.get("perf") === "1";
const tab = q.get("tab");
const report = q.get("report");
const expand = (q.get("expand") ?? "").split(",").filter(Boolean);
const viewParam = q.get("view") ?? "all";
const view = viewParam === "optimizer" ? "module:optimizer" : viewParam;

// ---------- unmocked commands and page errors: banner + <html> attributes ----------

const unmocked: string[] = (window.__galleryUnmocked = []);
const errors: string[] = [];
const html = document.documentElement;
let banner: HTMLDivElement | null = null;

function refreshBanner() {
  html.dataset.unmocked = unmocked.join(",");
  html.dataset.galleryErrors = errors.join(" | ");
  if (DEMO || (!unmocked.length && !errors.length)) return;
  if (!banner) {
    // Inline styles only: Tailwind would pull classes used here into the app's CSS.
    banner = document.createElement("div");
    Object.assign(banner.style, {
      position: "fixed",
      left: "8px",
      bottom: "8px",
      zIndex: "2147483647",
      maxWidth: "60vw",
      padding: "6px 10px",
      borderRadius: "6px",
      background: "#b91c1c",
      color: "#fff",
      font: "12px/1.4 Consolas, monospace",
      pointerEvents: "none",
      whiteSpace: "pre-wrap",
    });
    document.body.appendChild(banner);
  }
  banner.textContent = [unmocked.length ? `Unmocked: ${unmocked.join(", ")}` : "", errors.length ? `Errors: ${errors.join(" | ")}` : ""]
    .filter(Boolean)
    .join("\n");
}
refreshBanner();
window.addEventListener("error", (e) => (errors.push(String(e.message)), refreshBanner()));
window.addEventListener("unhandledrejection", (e) => (errors.push(`unhandled: ${e.reason instanceof Error ? e.reason.message : String(e.reason)}`), refreshBanner()));

// ---------- mocks (before any app module loads) ----------

let fx: Fixture | null = null;

/** Commands answered here rather than from fixtures.ts: echoes and no-ops. */
function special(cmd: string, args: Record<string, unknown>): { value: unknown } | null {
  switch (cmd) {
    case "save_settings":
      return { value: args.settings };
    case "optimizer_save_config":
      return { value: args.config };
    case "update_item": {
      const it = fx!.responses.get_items.find((i) => i.id === args.id);
      return { value: it ? { ...it, ...(args.patch as object) } : null };
    }
    case "dock_monitor":
      return { value: { name: "GALLERY-1", x: 0, y: 0, w: innerWidth, h: innerHeight, scale: 1 } };
    case "dock_place":
    case "dock_patch":
    case "dock_focus":
    case "show_main_window":
    case "health_apply_fix":
    case "health_undo_fix":
      return { value: null };
    case "plugin:app|name":
      return { value: "FX Launcher" };
    case "plugin:app|version":
      return { value: "1.0.0" };
  }
  if (cmd.startsWith("plugin:window|is_")) return { value: false };
  return null;
}

// The dock's self-check would trip on headless Edge's slow software frames; docklite=1 shows its plain look.
if (isDock) window.__fxDockGallery = { lite: q.get("docklite") === "1" };
mockWindows(isDock ? "dock" : "main");
mockConvertFileSrc("windows");
// Fixture art is served by Vite ("/src/dev/art/..."): pass those through; real paths still become asset URLs.
// (The demo build serves them as "./assets/..." resolved to full https URLs.)
const tauri = (window as unknown as { __TAURI_INTERNALS__: { convertFileSrc: (path: string, protocol?: string) => string } }).__TAURI_INTERNALS__;
const assetUrl = tauri.convertFileSrc;
tauri.convertFileSrc = (path, protocol) => (/^(\/|https?:|data:|blob:)/.test(path) ? path : assetUrl(path, protocol));
mockIPC(
  (cmd, payload) => {
    const args = (payload ?? {}) as Record<string, unknown>;
    if (fx!.reject.includes(cmd as Cmd)) throw new Error("Gallery: this load fails on purpose (errors state).");
    const s = special(cmd, args);
    if (s) return s.value;
    if (cmd in fx!.responses) return structuredClone(fx!.responses[cmd as Cmd]);
    console.error("[gallery] unmocked command:", cmd, args);
    if (!unmocked.includes(cmd)) unmocked.push(cmd);
    refreshBanner();
    // The demo refuses real actions through the app's own error message; window plugins (minimize...) just no-op.
    if (DEMO && !cmd.startsWith("plugin:")) throw new Error(DEMO_REFUSAL);
    return null;
  },
  { shouldMockEvents: true },
);

// Relative times ("2h ago") are measured from the fixtures' NOW; the clock still ticks.
function pinClock(nowS: number) {
  const real = Date.now.bind(Date);
  const offset = nowS * 1000 + 60_000 - real();
  Date.now = () => real() + offset;
}

const sleep = (ms: number) => new Promise((r) => setTimeout(r, ms));
async function waitFor<T>(get: () => T | null | undefined, ms = 4000): Promise<T | null> {
  for (let t = 0; t < ms; t += 50) {
    const v = get();
    if (v) return v;
    await sleep(50);
  }
  return null;
}
const button = (text: string) => [...document.querySelectorAll("button")].find((b) => b.textContent?.trim().startsWith(text)) ?? null;

async function main() {
  const fixtures = await import("./fixtures");
  const state = (fixtures.STATES as readonly string[]).includes(q.get("state") ?? "") ? (q.get("state") as GalleryState) : "healthy";
  fx = fixtures.getFixture(state, perf);
  // ?theme=<preset id>, as if picked on the Appearance page (a preset's own background comes with it).
  const theme = q.get("theme") ?? (DEMO ? "marquee" : null);
  if (theme) {
    const { DEFAULT_APPEARANCE, THEME_PRESETS } = await import("../lib/theme");
    const s = fx.responses.get_settings;
    const bg = THEME_PRESETS.find((p) => p.id === theme)?.bg;
    s.theme = theme;
    s.appearance = { ...DEFAULT_APPEARANCE, ...s.appearance, ...(bg ? { background: bg } : {}) };
  }
  pinClock(fixtures.NOW);
  // One Edge runs every shot and keeps localStorage: set or clear the saved plain look each time.
  if (!isDock) {
    const lite = await import("../dock/lite");
    if (q.get("docklite") === "1") {
      lite.markLite();
      // The row sits in the dock's settings, which show only while the dock is on.
      const { DEFAULT_DOCK } = await import("../dock/paper");
      const s = fx.responses.get_settings;
      s.dock = { ...DEFAULT_DOCK, ...s.dock, enabled: true };
    } else lite.clearLite();
  }

  // Same imports and order as main.tsx.
  const [{ MotionRoot }, { emit }, { default: App }, { default: DockApp }, { useStore }] = await Promise.all([
    import("../lib/motionOn"),
    import("@tauri-apps/api/event"),
    import("../App"),
    import("../dock/DockApp"),
    import("../lib/store"),
  ]);
  await import("../index.css");

  const Root = () => (
    <MotionRoot>
      <App />
    </MotionRoot>
  );

  if (!isDock) useStore.getState().set({ view: view as View, perfOpen: report ? Number(report) : null });
  const Top: ComponentType = isDock ? DockApp : Root;
  createRoot(document.getElementById("root")!).render(
    <StrictMode>
      <Top />
    </StrictMode>,
  );

  if (isDock) {
    await sleep(400);
    if (q.get("dock") !== "closed") await emit("dock-toggle");
  } else {
    // Startup is done once the app name has arrived.
    await waitFor(() => useStore.getState().appName);
    for (const e of fx.events) await emit(e.event, e.payload);
    if (view === "module:optimizer") await drivePcPage(state);
    // Other modules' tabs are <Tabs name=<module>>: ids like space-tab-map, debloat-tab-apps.
    else if (view.startsWith("module:") && tab) (await waitFor(() => document.getElementById(`${view.slice(7)}-tab-${tab}`)))?.click();
    // ?card=<report id> shows the card a finished check leaves.
    const card = q.get("card");
    if (card) useStore.getState().set({ sessionCard: Number(card) });
    // ?category=<item id> opens the category dialog for that app.
    const catFor = q.get("category");
    if (catFor) useStore.getState().set({ categoryFor: useStore.getState().items.find((i) => i.id === Number(catFor)) ?? null });
    const search = q.get("search");
    if (search !== null) {
      useStore.getState().set({ paletteOpen: true });
      const field = await waitFor(() => document.querySelector<HTMLInputElement>('[role="combobox"]'));
      if (field && search) {
        // React tracks the value itself; set it the native way so onChange fires.
        Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, "value")!.set!.call(field, search);
        field.dispatchEvent(new Event("input", { bubbles: true }));
      }
    }
    for (const what of expand) {
      const b = await waitFor(() => button(what === "good" ? "Looking good" : what === "details" ? "Details" : what));
      if (b?.getAttribute("aria-expanded") === "false") b.click();
      // Bring what was opened into view (an opened report often sits below the fold).
      b?.scrollIntoView({ block: "start" });
    }
    // Search finds features
    if (!DEMO && q.get("findcheck") === "1") await findCheck();
    // Speed test UI: ?scroll=<data-find id> (speed-test, your-connection, speed-history) brings that section to the top.
    const scrollTo = q.get("scroll");
    if (scrollTo) {
      const el = await waitFor(() => document.querySelector(`[data-find="${CSS.escape(scrollTo)}"]`));
      await sleep(400); // let the fixtures' answers render first, so the page is its full height
      el?.scrollIntoView({ block: "start" });
    }
    // ?sim=speed: a live download every 100 ms, late now and then (two samples in one event), as the backend sends them.
    if (!DEMO && q.get("sim") === "speed") {
      const { simSpeed } = await import("./speedFixtures");
      let tick = 0;
      window.setInterval(() => {
        tick += tick % 17 === 16 ? 2 : 1;
        void emit("speed-progress", simSpeed(tick));
      }, 100);
    }
  }
  if (DEMO) demoLabel();
  await sleep(300);
  html.dataset.gallery = "ready";
  refreshBanner();
  console.info(`[gallery] status ${JSON.stringify({ marker: MARKER, state, unmocked, errors })}`);
}

/** The demo's label in the empty middle of the title bar. Inline styles, like the banner. */
function demoLabel() {
  document.title = "FX Launcher web demo";
  const label = document.createElement("div");
  Object.assign(label.style, {
    position: "fixed",
    top: "7px",
    left: "50%",
    transform: "translateX(-50%)",
    zIndex: "2147483647",
    padding: "3px 10px",
    borderRadius: "999px",
    background: "rgba(30, 28, 25, 0.92)",
    boxShadow: "inset 0 0 0 1px #38332d",
    color: "#bcb1a2",
    font: '11px/1.5 "Segoe UI Variable Text", "Segoe UI", system-ui, sans-serif',
    whiteSpace: "nowrap",
  });
  // Narrow windows get the short form, so the label stays clear of the app's name.
  label.append(innerWidth < 640 ? "Web demo · " : "Web demo · invented games and data · ");
  const link = document.createElement("a");
  link.href = "https://github.com/SauzzeFeX/fx-launcher/releases/latest";
  link.target = "_blank";
  link.rel = "noopener";
  link.textContent = "Get FX Launcher";
  Object.assign(link.style, { color: "#edb98b", textDecoration: "none", fontWeight: "600" });
  label.append(link);
  document.body.appendChild(label);
}

/** Reach the PC page's tab and health check by clicking through it, the way a person would. */
async function drivePcPage(state: GalleryState) {
  const tabBtn = (id: string) => document.getElementById(`pc-tab-${id}`);
  const wantsReport = fx!.autoCheck && (tab === "health" || tab === "network" || (!tab && !report && state !== "live"));
  if (wantsReport) {
    (await waitFor(() => tabBtn("health")))?.click();
    const check = await waitFor(() => button("Check my PC"));
    if (check && !(check as HTMLButtonElement).disabled) {
      check.click();
      await waitFor(() => button("Check again"), 2500);
    }
  }
  if (tab) (await waitFor(() => tabBtn(tab)))?.click();
}

// Search finds features: open each setting and tool the way search does and check its data-find element shows.
// Entries with `missing` text may be absent (they show only in some states); they're listed in the console, not failed.
async function findCheck() {
  const [{ FEATURES }, { findSelector, openFeature, targetState }, { useStore }] = await Promise.all([
    import("../lib/features"),
    import("../lib/jump"),
    import("../lib/store"),
  ]);
  // Health cards show only after Check my PC.
  useStore.getState().set({ view: "module:optimizer", pcTab: "health" });
  const check = await waitFor(() => button("Check my PC"));
  if (check && !(check as HTMLButtonElement).disabled) {
    check.click();
    await waitFor(() => button("Check again"), 2500);
  }
  // One visit per page and tab; the first entry on each waits for the page to load.
  const groups = new Map<string, (typeof FEATURES)[number][]>();
  for (const f of FEATURES) {
    const key = JSON.stringify(targetState(f.id));
    groups.set(key, [...(groups.get(key) ?? []), f]);
  }
  const absent: string[] = [];
  for (const list of groups.values()) {
    let first = true;
    for (const f of list) {
      openFeature(f.id);
      // A card in the closed "Looking good" group needs a moment to open.
      const found = await waitFor(() => document.querySelector(findSelector(f.id)), first ? 4000 : "card" in f ? 1500 : 600);
      first = false;
      if (found) continue;
      if ("missing" in f) absent.push(f.id);
      else errors.push(`findcheck: "${f.id}" isn't on ${f.where}`);
    }
  }
  console.info(`[gallery] findcheck: ${FEATURES.length} entries; absent in this state: ${absent.join(", ") || "none"}`);
}

main().catch((e) => {
  errors.push(`gallery: ${e instanceof Error ? e.message : String(e)}`);
  refreshBanner();
});
