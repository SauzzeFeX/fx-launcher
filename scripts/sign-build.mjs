// Signs the app's exe with the updater key, so the installed app can tell it
// is an official build (the chip in the title bar). Runs as tauri.conf.json's
// build.beforeBundleCommand: after the last compile, before the installer is
// made. The release workflow builds with --no-binary-patching, so the exe in
// the installer is byte for byte the one signed here.
//
// Anything that changes the exe later (Authenticode signing through
// bundle.windows.signCommand, for example) must run before this, or every
// release shows as modified.
//
// Without a signing key (local builds) it does nothing: build.sig keeps its
// "unsigned" placeholder and the build shows as unofficial.
import { execFileSync } from "node:child_process";
import { existsSync, readFileSync, rmSync, statSync, writeFileSync } from "node:fs";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";
import { verifyBuild } from "./verify-build.mjs";

const root = join(dirname(fileURLToPath(import.meta.url)), "..");
const env = process.env;

if (!env.TAURI_SIGNING_PRIVATE_KEY && !env.TAURI_SIGNING_PRIVATE_KEY_PATH) {
  console.log("sign-build: no signing key, so this build stays unofficial.");
  process.exit(0);
}
if (env.TAURI_ENV_DEBUG === "true") {
  console.log("sign-build: debug build, not signed.");
  process.exit(0);
}

const target = env.CARGO_TARGET_DIR || join(root, "src-tauri", "target");
const dirs = [env.TAURI_ENV_TARGET_TRIPLE && join(target, env.TAURI_ENV_TARGET_TRIPLE, "release"), join(target, "release")].filter(Boolean);
const exe = dirs
  .map((d) => join(d, "FX Launcher.exe"))
  .filter(existsSync)
  .sort((a, b) => statSync(b).mtimeMs - statSync(a).mtimeMs)[0];
if (!exe) throw new Error(`sign-build: FX Launcher.exe not found in ${dirs.join(", ")}`);

const cli = join(root, "node_modules", "@tauri-apps", "cli", "tauri.js");
execFileSync(process.execPath, [cli, "signer", "sign", exe], { stdio: ["ignore", "ignore", "inherit"] });
const sig = readFileSync(`${exe}.sig`, "utf8").trim();
rmSync(`${exe}.sig`);

// Refuse to ship a signature the app would reject (wrong key, for example).
const result = verifyBuild(readFileSync(exe), sig);
if (result !== "official") throw new Error(`sign-build: the new signature checks as "${result}", not "official"`);

// The bundler may take resources from the source path or from the copy
// tauri-build made next to the exe; write both.
writeFileSync(join(root, "src-tauri", "official", "build.sig"), `${sig}\n`);
writeFileSync(join(dirname(exe), "build.sig"), `${sig}\n`);
console.log(`sign-build: signed ${exe}`);
