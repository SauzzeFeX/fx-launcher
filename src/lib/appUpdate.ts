// FX Launcher's own updates, from the GitHub Releases feed set in
// tauri.conf.json (plugins.updater). Updates are signature-checked.
import { check, type Update } from "@tauri-apps/plugin-updater";
import { relaunch } from "@tauri-apps/plugin-process";
import { errorText } from "./api";
import { useStore } from "./store";

let installing = false;

async function install(update: Update) {
  if (installing) return;
  installing = true;
  const s = useStore.getState();
  s.toast(`Downloading FX Launcher ${update.version}…`, "info");
  try {
    // Windows closes the app to run the installer, then it starts again.
    await update.downloadAndInstall();
    await relaunch();
  } catch (e) {
    installing = false;
    useStore.getState().toast(`The update couldn't be installed: ${errorText(e)}`, "error");
  }
}

/** `quiet`: only speak up when an update exists (startup check). */
export async function checkAppUpdate(quiet = false) {
  const s = useStore.getState();
  try {
    const update = await check();
    if (!update) {
      if (!quiet) s.toast("You have the latest version of FX Launcher.", "success");
      return;
    }
    useStore.getState().toast(`FX Launcher ${update.version} is available.`, "info", { label: "Update now", run: () => install(update) });
  } catch (e) {
    if (!quiet) s.toast(`Couldn't check for app updates: ${errorText(e)}`, "error");
  }
}
