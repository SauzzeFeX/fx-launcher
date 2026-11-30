// Publishes a new version: `npm run release -- 0.2.0`
// Sets the version everywhere, commits, tags and pushes. GitHub Actions then
// builds the installer and the release that installed copies update from.
import { execSync } from "node:child_process";
import { readFileSync, writeFileSync } from "node:fs";

const version = process.argv[2]?.replace(/^v/, "");
if (!version || !/^\d+\.\d+\.\d+$/.test(version)) {
  console.error("Usage: npm run release -- <major.minor.patch>   e.g. npm run release -- 0.2.0");
  process.exit(1);
}

const run = (cmd) => execSync(cmd, { stdio: "inherit" });
const dirty = execSync("git status --porcelain").toString().trim();
if (dirty) {
  console.error("Commit or stash your changes first:\n" + dirty);
  process.exit(1);
}
if (execSync(`git tag --list v${version}`).toString().trim()) {
  console.error(`v${version} already exists. Pick a higher version.`);
  process.exit(1);
}

const edit = (file, fn) => writeFileSync(file, fn(readFileSync(file, "utf8")));
edit("package.json", (s) => s.replace(/"version": "[^"]+"/, `"version": "${version}"`));
edit("src-tauri/tauri.conf.json", (s) => s.replace(/"version": "[^"]+"/, `"version": "${version}"`));
edit("src-tauri/Cargo.toml", (s) => s.replace(/^version = "[^"]+"/m, `version = "${version}"`));

run("npm install --package-lock-only --ignore-scripts");
run("cargo update -p fx-launcher --manifest-path src-tauri/Cargo.toml --offline");
run("git add package.json package-lock.json src-tauri/tauri.conf.json src-tauri/Cargo.toml src-tauri/Cargo.lock");
run(`git commit -m "Release v${version}"`);
run(`git tag v${version}`);
run("git push");
run(`git push origin v${version}`);
console.log(`\nv${version} pushed. The installer appears on the GitHub Releases page in about 15 minutes.`);
