// FX Launcher's own updates, from the GitHub Releases feed set in
// tauri.conf.json (plugins.updater). Updates are signature-checked.
// The state also feeds the title-bar chip (BuildChip.tsx).
import { check, type Update } from "@tauri-apps/plugin-updater";
import { relaunch } from "@tauri-apps/plugin-process";
import { errorText } from "./api";
import { useStore, type AppUpdateState } from "./store";

let installing = false;
let pending: Update | null = null;

const setUpdate = (appUpdate: AppUpdateState) => useStore.getState().set({ appUpdate });

async function install(update: Update) {
  if (installing) return;
  installing = true;
  const s = useStore.getState();
  s.toast(`Downloading FX Launcher ${update.version}…`, "info");
  setUpdate({ kind: "downloading", version: update.version, percent: null });
  let total = 0;
  let got = 0;
  let shown = -1;
  try {
    // Windows closes the app to run the installer, then it starts again.
    await update.downloadAndInstall((ev) => {
      if (ev.event === "Started") total = ev.data.contentLength ?? 0;
      else if (ev.event === "Progress") {
        got += ev.data.chunkLength;
        const pct = total > 0 ? Math.min(100, Math.floor((got / total) * 100)) : null;
        // Only touch the store when the whole-number percent changes.
        if (pct !== null && pct !== shown) {
          shown = pct;
          setUpdate({ kind: "downloading", version: update.version, percent: pct });
        }
      }
    });
    await relaunch();
  } catch (e) {
    installing = false;
    setUpdate({ kind: "available", version: update.version });
    useStore.getState().toast(`The update couldn't be installed: ${errorText(e)}`, "error");
  }
}

/** Installs the update found by the last check, if there is one. */
export function installAppUpdate() {
  if (pending) void install(pending);
}

/** `quiet`: only speak up when an update exists (startup check). */
export async function checkAppUpdate(quiet = false) {
  const s = useStore.getState();
  try {
    const update = await check();
    if (installing) {
      if (!quiet) s.toast("An update is already downloading.", "info");
      return;
    }
    if (!update) {
      pending = null;
      setUpdate({ kind: "uptodate" });
      if (!quiet) s.toast("You have the latest version of FX Launcher.", "success");
      return;
    }
    pending = update;
    setUpdate({ kind: "available", version: update.version });
    useStore.getState().toast(`FX Launcher ${update.version} is available.`, "info", { label: "Update now", run: () => install(update) });
  } catch (e) {
    // A failed check doesn't hide an update an earlier check already found.
    const k = useStore.getState().appUpdate.kind;
    if (k !== "available" && k !== "downloading") setUpdate({ kind: "error" });
    if (!quiet) s.toast(`Couldn't check for app updates: ${errorText(e)}`, "error");
  }
}
