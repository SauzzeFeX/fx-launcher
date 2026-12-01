// Checks a build signature the way the app does (src-tauri/src/buildcheck.rs),
// against the updater public key in tauri.conf.json. Used by sign-build.mjs
// right after signing, and by the release workflow on the published installer.
//
//   node scripts/verify-build.mjs "<FX Launcher.exe>" <build.sig>
//
// Exit code 0 only when the result is "official".
import { createHash, createPublicKey, verify as edVerify } from "node:crypto";
import { readFileSync } from "node:fs";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";

const root = join(dirname(fileURLToPath(import.meta.url)), "..");
const fromB64 = (s) => Buffer.from(s.trim(), "base64");
const lines = (b64) => fromB64(b64).toString("utf8").split(/\r?\n/);
const SPKI_ED25519 = Buffer.from("302a300506032b6570032100", "hex");

export function updaterPubkey() {
  const conf = JSON.parse(readFileSync(join(root, "src-tauri", "tauri.conf.json"), "utf8"));
  return conf.plugins.updater.pubkey;
}

/** "official" | "unofficial" | "modified", as the app would say. */
export function verifyBuild(exe, sigText, pubkeyB64 = updaterPubkey()) {
  const sig = (sigText ?? "").trim();
  if (!sig || sig === "unsigned") return "unofficial";
  const pk = fromB64(lines(pubkeyB64)[1]);
  const key = createPublicKey({ key: Buffer.concat([SPKI_ED25519, pk.subarray(10, 42)]), format: "der", type: "spki" });
  let l;
  try {
    l = lines(sig);
  } catch {
    return "unofficial";
  }
  const s = l[1] ? fromB64(l[1]) : Buffer.alloc(0);
  const trusted = (l[2] ?? "").replace(/^trusted comment: /, "");
  const global = l[3] ? fromB64(l[3]) : Buffer.alloc(0);
  if (s.length !== 74 || global.length !== 64) return "unofficial";
  if (!s.subarray(2, 10).equals(pk.subarray(2, 10))) return "unofficial"; // another key
  const alg = s.subarray(0, 2).toString("latin1");
  const msg = alg === "ED" ? createHash("blake2b512").update(exe).digest() : exe;
  const sigOk = edVerify(null, msg, key, s.subarray(10, 74));
  const globalOk = edVerify(null, Buffer.concat([s.subarray(10, 74), Buffer.from(trusted, "utf8")]), key, global);
  return sigOk && globalOk ? "official" : "modified";
}

if (process.argv[1] && fileURLToPath(import.meta.url) === process.argv[1]) {
  const [exePath, sigPath] = process.argv.slice(2);
  if (!exePath || !sigPath) {
    console.error('usage: node scripts/verify-build.mjs "<FX Launcher.exe>" <build.sig>');
    process.exit(2);
  }
  const result = verifyBuild(readFileSync(exePath), readFileSync(sigPath, "utf8"));
  console.log(`build check: ${result}`);
  process.exit(result === "official" ? 0 : 1);
}
