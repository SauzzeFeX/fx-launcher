// Records the README demo (.github/assets/demo.gif): a scripted tour of the fixture gallery in the Marquee theme,
// in headless Edge against the running Vite dev server (`npm run tauri dev`, or `npx vite`). Needs ffmpeg on PATH.
//   node scripts/demo-gif.mjs [out.gif]
// Each scene loads one gallery URL, waits for <html data-gallery="ready">, then plays its steps while frames are
// captured in real time. Frames keep their real timing; ffmpeg resamples them to a steady frame rate.
import { spawn, spawnSync } from "node:child_process";
import { existsSync, mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join, resolve } from "node:path";

const out = resolve(process.argv[2] ?? ".github/assets/demo.gif");
const base = process.env.GALLERY_URL ?? "http://localhost:1420/gallery.html";
const [W, H] = [1280, 800];
const OUT_W = 960;
const FPS = 12;

// [gallery query, steps]. Steps: ["wait", ms] ["click", button text] ["type", text] ["key", name] ["scroll", px].
const T = "&theme=marquee";
const scenes = [
  [`state=live&view=all${T}`, [["wait", 2200], ["click", "Find a game"], ["wait", 400], ["type", "tide"], ["wait", 1600], ["key", "Escape"], ["wait", 500]]],
  [`state=healthy&view=all${T}`, [["wait", 300], ["click", "PC Health"], ["wait", 1300], ["click", "Check my PC"], ["wait", 2000], ["scroll", 360], ["wait", 1400]]],
  [`state=healthy&view=optimizer&tab=sessions&report=101&expand=details${T}`, [["wait", 1800], ["scroll", 520], ["wait", 1400]]],
  [`state=healthy&view=module:debloat${T}`, [["wait", 2400]]],
  [`state=healthy&view=module:space&tab=map${T}`, [["wait", 2400]]],
  [`state=learning&view=optimizer&tab=network&scroll=speed-test${T}`, [["wait", 1800], ["scroll", 360], ["wait", 1400]]],
  [`state=healthy&view=optimizer&tab=servers${T}`, [["wait", 2200]]],
  [`state=healthy&view=all${T}`, [["wait", 300], ["click", "Find a game"], ["wait", 400], ["type", "performance mode"], ["wait", 1200], ["key", "Enter"], ["wait", 2600]]],
];

const sleep = (ms) => new Promise((r) => setTimeout(r, ms));
const edge = ["C:\\Program Files (x86)\\Microsoft\\Edge\\Application\\msedge.exe", "C:\\Program Files\\Microsoft\\Edge\\Application\\msedge.exe"].find(existsSync);
if (!edge) throw new Error("msedge.exe not found");
if (spawnSync("ffmpeg", ["-version"]).status !== 0) throw new Error("ffmpeg not found on PATH");

const work = mkdtempSync(join(tmpdir(), "fx-demo-"));
const profile = join(work, "profile");
spawn(edge, ["--headless=new", "--disable-gpu", "--hide-scrollbars", "--no-first-run", "--no-default-browser-check", "--disable-extensions",
  "--remote-debugging-port=0", `--user-data-dir=${profile}`, "about:blank"], { stdio: "ignore" });

let port = 0;
for (let t = 0; t < 30_000 && !port; t += 200) {
  await sleep(200);
  const f = join(profile, "DevToolsActivePort");
  if (existsSync(f)) port = Number(readFileSync(f, "utf8").split("\n")[0]);
}
if (!port) throw new Error("Edge did not start");
const http = `http://127.0.0.1:${port}`;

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
    send: (method, params = {}) => new Promise((ok, fail) => (waiting.set(++id, { ok, fail }), ws.send(JSON.stringify({ id, method, params })))),
    close: () => ws.close(),
  };
}

const target = await (await fetch(`${http}/json/new?about:blank`, { method: "PUT" })).json();
const cdp = await connect(target.webSocketDebuggerUrl);
await cdp.send("Emulation.setDeviceMetricsOverride", { width: W, height: H, deviceScaleFactor: 1, mobile: false });
const evaluate = async (expression) => (await cdp.send("Runtime.evaluate", { expression, returnByValue: true })).result.value;

const frames = []; // { file, t }
let n = 0;

async function step([kind, arg]) {
  if (kind === "wait") return sleep(arg);
  if (kind === "click") {
    const ok = await evaluate(`(() => { const b = [...document.querySelectorAll("button")].find((b) => b.textContent.trim().startsWith(${JSON.stringify(arg)})); b?.click(); return !!b; })()`);
    if (!ok) throw new Error(`no button "${arg}"`);
    return;
  }
  if (kind === "type") {
    for (const ch of arg) await cdp.send("Input.insertText", { text: ch }), await sleep(140);
    return;
  }
  if (kind === "key") {
    for (const type of ["keyDown", "keyUp"]) await cdp.send("Input.dispatchKeyEvent", { type, key: arg, code: arg, windowsVirtualKeyCode: { Escape: 27, Enter: 13 }[arg] ?? 0 });
    return;
  }
  if (kind === "scroll") {
    // Small wheel steps, so the page glides rather than jumps.
    for (let done = 0; done < arg; done += 60) {
      await cdp.send("Input.dispatchMouseEvent", { type: "mouseWheel", x: W / 2, y: H / 2, deltaX: 0, deltaY: 60 });
      await sleep(45);
    }
    return;
  }
  throw new Error(`unknown step ${kind}`);
}

try {
  for (const [query, steps] of scenes) {
    await cdp.send("Page.navigate", { url: `${base}?${query}` });
    let ready = false;
    for (let t = 0; t < 30_000 && !ready; t += 200) await sleep(200), (ready = (await evaluate("document.documentElement.dataset.gallery")) === "ready");
    if (!ready) throw new Error(`never ready: ${query}`);
    const problems = await evaluate("(document.documentElement.dataset.unmocked || '') + (document.documentElement.dataset.galleryErrors || '')");
    if (problems) throw new Error(`${query}: ${problems}`);
    await sleep(1200); // let the page settle

    let recording = true;
    const capture = (async () => {
      while (recording) {
        const t = performance.now();
        const { data } = await cdp.send("Page.captureScreenshot", { format: "jpeg", quality: 92 });
        const file = join(work, `f${String(n++).padStart(5, "0")}.jpg`);
        writeFileSync(file, Buffer.from(data, "base64"));
        frames.push({ file, t });
      }
    })();
    for (const s of steps) await step(s);
    recording = false;
    await capture;
    frames.push({ cut: true });
  }

  // Each frame lasts until the next one in its scene; the last frame of a scene gets one frame's time.
  let list = "";
  for (let i = 0; i < frames.length; i++) {
    const f = frames[i];
    if (f.cut) continue;
    const next = frames[i + 1];
    const dur = next && !next.cut ? (next.t - f.t) / 1000 : 1 / FPS;
    list += `file '${f.file.replace(/\\/g, "/")}'\nduration ${dur.toFixed(3)}\n`;
  }
  const last = frames.filter((f) => !f.cut).at(-1);
  list += `file '${last.file.replace(/\\/g, "/")}'\n`;
  writeFileSync(join(work, "list.txt"), list);
  mkdirSync(resolve(out, ".."), { recursive: true });
  const filter = `fps=${FPS},scale=${OUT_W}:-1:flags=lanczos,split[a][b];[a]palettegen=max_colors=192:stats_mode=diff[p];[b][p]paletteuse=dither=sierra2_4a:diff_mode=rectangle`;
  const ff = spawnSync("ffmpeg", ["-y", "-loglevel", "error", "-f", "concat", "-safe", "0", "-i", join(work, "list.txt"), "-filter_complex", filter, "-loop", "0", out], { stdio: "inherit" });
  if (ff.status !== 0) throw new Error("ffmpeg failed");
  console.log(`${frames.filter((f) => !f.cut).length} frames -> ${out}`);
} finally {
  cdp.close();
  try {
    const { webSocketDebuggerUrl } = await (await fetch(`${http}/json/version`)).json();
    const browser = await connect(webSocketDebuggerUrl);
    await browser.send("Browser.close").catch(() => {});
    browser.close();
  } catch {}
  for (let t = 0; t < 20_000; t += 500) {
    try {
      rmSync(work, { recursive: true, force: true });
      break;
    } catch {
      await sleep(500);
    }
  }
}
