// Cross-component actions that touch both the backend and the store.
import { open } from "@tauri-apps/plugin-dialog";
import { api, errorText, type Item, type ItemInfo } from "./api";
import { useStore } from "./store";
import { runBeforeLaunch } from "../modules";

/** `anyway`: skip the "update waiting" question. */
/** Resolves false only when the launch itself failed. */
export async function launch(item: Item, anyway = false): Promise<boolean> {
  const s = useStore.getState();
  const current = s.launch[item.id];
  if (current === "launching" || current === "optimizing" || current === "running") {
    s.toast(`${item.name} is already running.`, "info");
    return true;
  }
  // Battle.net won't let you on a server with an old build; ask first.
  // Steam updates the game itself when it starts, so no question there.
  if (!anyway && s.info[item.id]?.update?.store === "battlenet") {
    // Re-read local state first, so a just-finished update doesn't ask again.
    await refreshInfo();
    const st = useStore.getState();
    if (st.launch[item.id]) return true;
    if (st.info[item.id]?.update?.store === "battlenet") {
      st.set({ updatePrompt: item, menu: null, versionMenu: null });
      return true;
    }
  }
  const st = useStore.getState();
  st.set({ launch: { ...st.launch, [item.id]: "launching" } });
  await runBeforeLaunch({ item });
  try {
    const notice = await api.launchItem(item.id);
    if (notice) {
      useStore.getState().toast(notice, "info");
      refreshInfo();
    }
  } catch (e) {
    const st = useStore.getState();
    const { [item.id]: _, ...rest } = st.launch;
    st.set({ launch: rest });
    st.toast(`Couldn't launch ${item.name}: ${errorText(e)}`, "error");
    return false;
  }
  return true;
}

export async function toggleFavorite(item: Item) {
  await useStore.getState().updateItem(item.id, { favorite: !item.favorite });
}

export async function removeItem(item: Item) {
  const s = useStore.getState();
  try {
    await api.removeItem(item.id, true);
    s.removeLocal(item.id);
    s.toast(`Removed ${item.name}. It won't be suggested by scans again.`, "info");
  } catch (e) {
    s.toast(errorText(e), "error");
  }
}

export async function hideItem(item: Item) {
  await useStore.getState().updateItem(item.id, { hidden: true });
  useStore.getState().toast(`Hid ${item.name}. Unhide it from Settings.`, "info");
}

export async function openLocation(item: Item) {
  try {
    await api.openLocation(item.id);
  } catch (e) {
    useStore.getState().toast(errorText(e), "error");
  }
}

/** Adds .exe / .lnk files directly (picker or drag-and-drop). */
export async function addPaths(paths: string[]) {
  const s = useStore.getState();
  const accepted = paths.filter((p) => /\.(exe|lnk)$/i.test(p));
  if (accepted.length === 0) {
    if (paths.length) s.toast("Only .exe and .lnk files can be added.", "error");
    return;
  }
  for (const p of accepted) {
    try {
      const item = await api.addManual(p);
      useStore.getState().upsertItem(item);
      useStore.getState().toast(`Added ${item.name}.`, "success");
    } catch (e) {
      useStore.getState().toast(errorText(e), "error");
    }
  }
}

export async function pickAndAddApp() {
  const picked = await open({
    multiple: true,
    title: "Add a game or app",
    filters: [{ name: "Programs", extensions: ["exe", "lnk"] }],
  });
  if (!picked) return;
  await addPaths(Array.isArray(picked) ? picked : [picked]);
}

export async function scanCustomFolder() {
  const s = useStore.getState();
  const dir = await open({ directory: true, title: "Choose a folder to scan for games" });
  if (!dir || Array.isArray(dir)) return;
  s.set({ scanning: true });
  try {
    const found = await api.scanFolder(dir);
    if (found.length === 0) s.toast("No new executables found in that folder.", "info");
    else s.openDiscovery(found, "folder");
  } catch (e) {
    s.toast(`Folder scan failed: ${errorText(e)}`, "error");
  } finally {
    useStore.getState().set({ scanning: false });
  }
}

// ---------- game versions / updates ----------

export function storeName(store: string | undefined) {
  return store === "steam" ? "Steam" : "Battle.net";
}

/** Merges fresh version info from the backend into the store. */
export function applyInfo(list: ItemInfo[]) {
  useStore.getState().set({ info: Object.fromEntries(list.map((i) => [i.itemId, i])) });
}

export async function refreshInfo() {
  try {
    applyInfo(await api.gameInfo());
  } catch {
    // Version info is extra; the library works without it.
  }
}

export async function selectVariant(item: Item, product: string, name: string) {
  const s = useStore.getState();
  try {
    s.upsertItem(await api.setVariant(item.id, product));
    await refreshInfo();
    useStore.getState().toast(`${item.name} will start ${name}.`, "success");
  } catch (e) {
    s.toast(errorText(e), "error");
  }
}

export async function openStore(item: Item) {
  try {
    await api.openStore(item.id);
  } catch (e) {
    useStore.getState().toast(errorText(e), "error");
  }
}

export async function checkUpdates() {
  const s = useStore.getState();
  try {
    const r = await api.checkUpdatesNow();
    applyInfo(r.info);
    const st = useStore.getState();
    const n = r.info.filter((i) => i.update || i.variants.some((v) => v.updateTo)).length;
    if (!r.enabled) st.toast("Update checks are turned off in Settings.", "info");
    else if (n) st.toast(`${n} game${n > 1 ? "s have" : " has"} an update waiting.`, "info");
    else if (r.asked > 0 && r.failed === r.asked) st.toast("Couldn't reach Blizzard's update server. Check your connection and try again.", "error");
    else if (r.failed > 0) st.toast(`No updates found, but ${r.failed} Battle.net game${r.failed > 1 ? "s" : ""} couldn't be checked.`, "info");
    else st.toast("No updates found for your Battle.net and Steam games.", "success");
  } catch (e) {
    s.toast(`Couldn't check for updates: ${errorText(e)}`, "error");
  }
}
