// Downloads Intel's PresentMon (MIT licence) into src-tauri/binaries so Tauri
// can bundle it as a sidecar for frame-time capture. The version and SHA-256
// are pinned: a file that doesn't match is deleted and the build stops.
// Run: node scripts/fetch-presentmon.mjs
import { createHash } from "node:crypto";
import { existsSync, mkdirSync, readFileSync, writeFileSync, rmSync } from "node:fs";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";

const VERSION = "2.6.0";
const SHA256 = "b2a706bc6ad475749e3b7e3409263aa1e6906d45bdcf993f6dbc0f660188f1af";
const URL = `https://github.com/GameTechDev/PresentMon/releases/download/v${VERSION}/PresentMon-${VERSION}-x64.exe`;

const root = join(dirname(fileURLToPath(import.meta.url)), "..");
const out = join(root, "src-tauri", "binaries", "presentmon-x86_64-pc-windows-msvc.exe");
const sha = (buf) => createHash("sha256").update(buf).digest("hex");

if (existsSync(out) && sha(readFileSync(out)) === SHA256) {
  console.log(`PresentMon ${VERSION} already present.`);
  process.exit(0);
}

console.log(`Downloading PresentMon ${VERSION}...`);
const res = await fetch(URL);
if (!res.ok) throw new Error(`download failed: HTTP ${res.status}`);
const buf = Buffer.from(await res.arrayBuffer());
const got = sha(buf);
if (got !== SHA256) {
  rmSync(out, { force: true });
  throw new Error(`PresentMon hash mismatch: expected ${SHA256}, got ${got}`);
}
mkdirSync(dirname(out), { recursive: true });
writeFileSync(out, buf);
console.log(`Saved ${out}`);
