// Screenshots of the dev-only fixture gallery (gallery.html, src/dev/gallery.tsx) in headless Edge, against the
// running Vite dev server (localhost:1420; GALLERY_URL overrides). Output dir defaults to <OS temp>/fx-gallery.
//   node scripts/gallery-shots.mjs [outDir] [--check]   (--check: no PNGs, one load per page, only the check)
// Drives one headless Edge over the DevTools protocol in real time (virtual time stalls animations), waits for
// <html data-gallery="ready">, and fails on <html data-unmocked> or data-gallery-errors.
import { spawn } from "node:child_process";
import { existsSync, mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { basename, join, resolve } from "node:path";

const args = process.argv.slice(2);
const checkOnly = args.includes("--check");
const out = resolve(args.find((a) => !a.startsWith("--")) ?? join(tmpdir(), "fx-gallery"));
const base = process.env.GALLERY_URL ?? "http://localhost:1420/gallery.html";

const edge = [
  "C:\\Program Files (x86)\\Microsoft\\Edge\\Application\\msedge.exe",
  "C:\\Program Files\\Microsoft\\Edge\\Application\\msedge.exe",
].find(existsSync);
if (!edge) {
  console.error("msedge.exe not found");
  process.exit(1);
}

const BIG = [1280, 800];
const SMALL = [900, 700];

// [name, query, sizes, perf modes]. Main views get both sizes and Performance Mode on.
const MAIN = [[BIG, SMALL], [false, true]];
const ONE = [[BIG], [false]];
const matrix = [
  ["empty-library", "state=empty&view=all", ...ONE],
  ["empty-pc-health", "state=empty&view=optimizer&tab=health", ...ONE],
  ["empty-sessions", "state=empty&view=optimizer&tab=sessions", ...ONE],
  ["healthy-library", "state=healthy&view=all", ...MAIN],
  ["healthy-pc-health", "state=healthy&view=optimizer&tab=health&expand=good", ...MAIN],
  ["healthy-sessions-report", "state=healthy&view=optimizer&tab=sessions&report=101&expand=details", ...MAIN],
  ["healthy-changes", "state=healthy&view=optimizer&tab=changes", ...ONE],
  ["healthy-network", "state=healthy&view=optimizer&tab=network", ...ONE],
  ["healthy-boost", "state=healthy&view=optimizer&tab=boost", ...ONE],
  ["healthy-settings", "state=healthy&view=settings", [BIG, SMALL], [false]],
  ["settings-dock-plain", "state=healthy&view=settings&docklite=1&expand=Try the full look again", [SMALL], [false]],
  ["learning-sessions", "state=learning&view=optimizer&tab=sessions", ...ONE],
  ["history-sessions", "state=history&view=optimizer&tab=sessions", [BIG, SMALL], [false]],
  ["worse-pc-health", "state=worse&view=optimizer&tab=health", ...ONE],
  ["worse-sessions-report", "state=worse&view=optimizer&tab=sessions&report=201&expand=details", [BIG, SMALL], [false]],
  ["worse-changes", "state=worse&view=optimizer&tab=changes", [BIG, SMALL], [false, true]],
  ["live-library", "state=live&view=all", ...ONE],
  ["live-sessions", "state=live&view=optimizer&tab=sessions", [BIG, SMALL], [false, true]],
  ["live-network", "state=live&view=optimizer&tab=network", ...ONE],
  ["errors-pc-health", "state=errors&view=optimizer&tab=health", ...ONE],
  ["errors-sessions", "state=errors&view=optimizer&tab=sessions", ...ONE],
  ["errors-changes", "state=errors&view=optimizer&tab=changes", ...ONE],
  ["empty-space", "state=empty&view=module:space", ...ONE],
  ["healthy-space", "state=healthy&view=module:space", ...MAIN],
  ["errors-space", "state=errors&view=module:space", ...ONE],
  ["healthy-space-map", "state=healthy&view=module:space&tab=map", ...MAIN],
  ["empty-space-map", "state=empty&view=module:space&tab=map", ...ONE],
  ["live-space-map", "state=live&view=module:space&tab=map", ...ONE],
  ["errors-space-map", "state=errors&view=module:space&tab=map", ...ONE],
  ["errors-network", "state=errors&view=optimizer&tab=network", ...ONE],
  ["healthy-debloat", "state=healthy&view=module:debloat&expand=Online speech recognition", ...MAIN],
  ["empty-debloat", "state=empty&view=module:debloat", ...ONE],
  ["worse-debloat", "state=worse&view=module:debloat", [BIG, SMALL], [false]],
  ["errors-debloat", "state=errors&view=module:debloat", ...ONE],
  ["healthy-debloat-startup", "state=healthy&view=module:debloat&tab=startup", ...ONE],
  ["worse-debloat-startup", "state=worse&view=module:debloat&tab=startup", ...ONE],
  ["healthy-debloat-apps", "state=healthy&view=module:debloat&tab=apps", ...ONE],
  ["errors-debloat-apps", "state=errors&view=module:debloat&tab=apps", ...ONE],
  ["healthy-debloat-skip", "state=healthy&view=module:debloat&tab=skip", ...ONE],
  ["dock-open", "state=healthy&window=dock", ...ONE],
  ["dock-live", "state=live&window=dock", ...ONE],
  ["dock-lite", "state=healthy&window=dock&docklite=1", ...ONE],
  // Free up space: games and admin items
  ["healthy-space-games", "state=healthy&view=module:space&tab=games", ...MAIN],
  ["empty-space-games", "state=empty&view=module:space&tab=games", ...ONE],
  ["live-space-games", "state=live&view=module:space&tab=games", ...ONE],
  ["errors-space-games", "state=errors&view=module:space&tab=games", ...ONE],
  // Game status
  ["healthy-servers", "state=healthy&view=optimizer&tab=servers", [BIG, SMALL], [false]],
  ["empty-servers", "state=empty&view=optimizer&tab=servers", ...ONE],
  ["learning-servers", "state=learning&view=optimizer&tab=servers", ...ONE],
  // Search finds features: every setting and tool search knows must show where it says (src/dev/gallery.tsx findCheck).
  ["findcheck", "state=healthy&findcheck=1", ...ONE],
  // Speed test UI: idle (metered, no history), running, done (+ details), stopped by the server, blocked by a game,
  // a rough Wi-Fi result, failed reads; then "Your connection" with the public address and times shown.
  ["empty-speed-test", "state=empty&view=optimizer&tab=network&scroll=speed-test", ...ONE],
  ["learning-speed-test", "state=learning&view=optimizer&tab=network&scroll=speed-test", [BIG, SMALL], [false, true]],
  ["healthy-speed-test", "state=healthy&view=optimizer&tab=network&scroll=speed-test", [BIG, SMALL], [false]],
  ["healthy-speed-details", "state=healthy&view=optimizer&tab=network&expand=Details%20and%20raw", ...ONE],
  ["history-speed-test", "state=history&view=optimizer&tab=network&scroll=speed-test", ...ONE],
  ["live-speed-test", "state=live&view=optimizer&tab=network&scroll=speed-test", ...ONE],
  ["live-speed-details", "state=live&view=optimizer&tab=network&expand=Details%20and%20raw", ...ONE],
  ["worse-speed-test", "state=worse&view=optimizer&tab=network&scroll=speed-test", ...ONE],
  ["errors-speed-test", "state=errors&view=optimizer&tab=network&scroll=speed-test", ...ONE],
  ["healthy-your-connection", "state=healthy&view=optimizer&tab=network&expand=Show%20my%20public,Measure%20router&scroll=your-connection", ...ONE],
  ["worse-your-connection", "state=worse&view=optimizer&tab=network&expand=Show%20my%20public,Measure%20router&scroll=your-connection", ...ONE],
  ["healthy-speed-history", "state=healthy&view=optimizer&tab=network&scroll=speed-history", ...ONE],
];

const sleep = (ms) => new Promise((r) => setTimeout(r, ms));

// ---------- one headless Edge, driven over the DevTools protocol ----------

mkdirSync(out, { recursive: true });
const profile = mkdtempSync(join(out, ".edge-profile-"));
spawn(
  edge,
  ["--headless=new", "--disable-gpu", "--hide-scrollbars", "--no-first-run", "--no-default-browser-check", "--disable-extensions",
    "--remote-debugging-port=0", `--user-data-dir=${profile}`, "about:blank"],
  { stdio: "ignore" },
).on("error", (e) => console.error(e.message));

/** Edge writes its DevTools port to <profile>/DevToolsActivePort once it listens. */
async function devtoolsPort() {
  const f = join(profile, "DevToolsActivePort");
  for (let t = 0; t < 30_000; t += 200) {
    if (existsSync(f)) {
      const port = Number(readFileSync(f, "utf8").split("\n")[0]);
      if (port) return port;
    }
    await sleep(200);
  }
  throw new Error("Edge did not start (no DevToolsActivePort)");
}

/** A tiny CDP client over one WebSocket. */
async function connect(wsUrl) {
  const ws = new WebSocket(wsUrl);
  await new Promise((ok, fail) => ((ws.onopen = ok), (ws.onerror = () => fail(new Error(`cannot connect ${wsUrl}`)))));
  let id = 0;
  const waiting = new Map();
  ws.onmessage = (m) => {
    const msg = JSON.parse(m.data);
    const w = waiting.get(msg.id);
    if (!w) return;
    waiting.delete(msg.id);
    msg.error ? w.fail(new Error(msg.error.message)) : w.ok(msg.result);
  };
  return {
    send: (method, params = {}) =>
      new Promise((ok, fail) => {
        waiting.set(++id, { ok, fail });
        ws.send(JSON.stringify({ id, method, params }));
      }),
    close: () => ws.close(),
  };
}

const port = await devtoolsPort();
const http = `http://127.0.0.1:${port}`;

/** Loads one URL in a fresh tab; resolves to { status, png }. status is null if the page never got ready. */
async function load(url, [w, h], shot) {
  const target = await (await fetch(`${http}/json/new?about:blank`, { method: "PUT" })).json();
  const cdp = await connect(target.webSocketDebuggerUrl);
  try {
    await cdp.send("Emulation.setDeviceMetricsOverride", { width: w, height: h, deviceScaleFactor: 1, mobile: false });
    await cdp.send("Page.navigate", { url });
    const read = async (expr) => (await cdp.send("Runtime.evaluate", { expression: expr, returnByValue: true })).result.value;
    let ready = false;
    for (let t = 0; t < 30_000 && !ready; t += 200) {
      await sleep(200);
      ready = (await read("document.documentElement.dataset.gallery")) === "ready";
    }
    if (!ready) return { status: null, png: null };
    // Let animations settle in real time (the dock's unfold takes longest).
    await sleep(url.includes("window=dock") ? 3000 : 1500);
    const status = await read(
      "({ unmocked: document.documentElement.dataset.unmocked || '', errors: document.documentElement.dataset.galleryErrors || '' })",
    );
    const png = shot ? Buffer.from((await cdp.send("Page.captureScreenshot", { format: "png" })).data, "base64") : null;
    return { status, png };
  } finally {
    cdp.close();
    await fetch(`${http}/json/close/${target.id}`).catch(() => {});
  }
}

/** "" when the page finished with nothing unmocked and no errors, else what went wrong. */
function problems(st) {
  if (!st) return "never ready (no data-gallery=ready)";
  return [st.unmocked && `unmocked=${st.unmocked}`, st.errors && `errors=${st.errors}`].filter(Boolean).join(" ");
}

const done = [];
let bad = 0;
try {
  for (const [name, query, sizes, perfs] of matrix) {
    if (checkOnly) {
      const p = problems((await load(`${base}?${query}`, BIG, false)).status);
      if (p) bad++;
      console.log(`${p ? "FAIL" : "ok  "} ${name} ${p}`);
      continue;
    }
    for (const size of sizes) {
      for (const perf of perfs) {
        const file = join(out, `${name}-${size[0]}x${size[1]}${perf ? "-perf" : ""}.png`);
        rmSync(file, { force: true });
        const { status, png } = await load(`${base}?${query}${perf ? "&perf=1" : ""}`, size, true);
        if (png) writeFileSync(file, png), done.push(file);
        else bad++, console.error(`no screenshot: ${file}`);
        const p = problems(status);
        if (p) bad++, console.error(`${basename(file)}: ${p}`);
      }
    }
  }
} finally {
  // Close the browser, then remove the temporary profile (its helpers hold files for a moment).
  try {
    const { webSocketDebuggerUrl } = await (await fetch(`${http}/json/version`)).json();
    const browser = await connect(webSocketDebuggerUrl);
    await browser.send("Browser.close").catch(() => {});
    browser.close();
  } catch {}
  for (let t = 0; t < 20_000; t += 500) {
    try {
      rmSync(profile, { recursive: true, force: true });
      break;
    } catch {
      await sleep(500);
    }
  }
  if (existsSync(profile)) console.error(`could not delete ${profile}`);
}

if (!checkOnly) {
  console.log(`${done.length} screenshots in ${out}`);
  for (const f of done) console.log(`  ${basename(f)}`);
}
process.exit(bad ? 1 : 0);
