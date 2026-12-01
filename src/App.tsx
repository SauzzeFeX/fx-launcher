import { useEffect, useRef, useState } from "react";
import { AnimatePresence, motion } from "motion/react";
import { getName } from "@tauri-apps/api/app";
import { listen } from "@tauri-apps/api/event";
import { getCurrentWebview } from "@tauri-apps/api/webview";
import { ChevronLeft, FilePlus2 } from "lucide-react";
import TitleBar from "./components/TitleBar";
import TopBar from "./components/TopBar";
import Library from "./components/Library";
import AmbientBackdrop from "./components/AmbientBackdrop";
import ContextMenu from "./components/ContextMenu";
import DiscoveryModal from "./components/DiscoveryModal";
import ArtworkPicker from "./components/ArtworkPicker";
import CategoryDialog from "./components/CategoryDialog";
import LaunchProfileModal from "./components/LaunchProfileModal";
import Toasts from "./components/Toasts";
import { UpdatePrompt, VersionMenu } from "./components/GameVersions";
import SettingsView from "./views/SettingsView";
import AppearanceView from "./views/AppearanceView";
import { api, errorText, type AppSettings, type Item, type ItemInfo, type LaunchEvent, type PerfDone, type PerfLive, type UpdateAlert } from "./lib/api";
import { useStore, type View } from "./lib/store";
import { addPaths, applyInfo, launch, openStore, refreshInfo, storeName } from "./lib/actions";
import { applyTheme } from "./lib/theme";
import { checkAppUpdate } from "./lib/appUpdate";
import { moduleForRoute } from "./modules";
import { PAGE_PAD, PAGE_PAD_WIDE } from "./components/ui";
import { base } from "./lib/motion";
import { useCalmMode } from "./lib/calm";
import { useJump } from "./lib/jump";

export default function App() {
  const view = useStore((s) => s.view);
  const perf = useStore((s) => s.settings.reducedMotion);
  const windowEffect = useStore((s) => s.windowEffect);
  useCalmMode();
  useJump();
  const [dragging, setDragging] = useState(false);
  const started = useRef(false);

  // One-time startup: load state, then the first-run or background scan.
  useEffect(() => {
    if (started.current) return;
    started.current = true;
    const s = useStore.getState();
    (async () => {
      try {
        const [items, settings, appName, effect, running, notices] = await Promise.all([
          api.getItems(),
          api.getSettings(),
          getName(),
          api.windowEffect(),
          api.runningItems(),
          api.startupNotices(),
        ]);
        s.set({
          items,
          settings,
          appName,
          windowEffect: effect,
          launch: Object.fromEntries(running.map((id) => [id, "running" as const])),
        });
        // A check may still be running if the window was reloaded.
        api.perfStatus().then((perfLive) => useStore.getState().set({ perfLive })).catch(() => {});
        refreshInfo();
        // Release builds only: dev builds aren't installed copies.
        if (!import.meta.env.DEV) setTimeout(() => checkAppUpdate(true), 8000);
        document.title = appName;
        notices.forEach((n) => s.toast(n, "info"));

        if (!settings.firstRunDone) {
          await useStore.getState().saveSettings({ firstRunDone: true });
          await useStore.getState().runScan({ open: true });
        } else if (settings.autoScanOnStartup) {
          await useStore.getState().runScan({ auto: true });
        }
      } catch (e) {
        s.toast(`Startup failed: ${errorText(e)}`, "error");
      }
    })();
  }, []);

  // Backend events.
  useEffect(() => {
    const offs: Promise<() => void>[] = [
      listen<LaunchEvent>("launch-state", ({ payload }) => {
        const st = useStore.getState();
        const item = st.items.find((i) => i.id === payload.id);
        if (payload.state === "exited" || payload.state === "untracked" || payload.state === "error") {
          const { [payload.id]: _, ...rest } = st.launch;
          st.set({ launch: rest });
          if (payload.state === "error") st.toast(payload.message ?? `${item?.name ?? "Item"} failed to launch.`, "error");
          else if (payload.state === "untracked" && payload.message) st.toast(payload.message, "info");
        } else {
          st.set({ launch: { ...st.launch, [payload.id]: payload.state } });
          if (payload.message) st.toast(payload.message, "info");
        }
      }),
      listen<number>("tray-launch", async ({ payload }) => {
        const item = useStore.getState().items.find((i) => i.id === payload);
        if (!item) return;
        const ok = await launch(item);
        // The update question (and, from the tray or dock, a failed launch's
        // message) needs the window to be seen.
        const st = useStore.getState();
        // Shown and focused by the backend, which never fakes key presses.
        if (st.updatePrompt?.id === item.id || !ok) await api.showMainWindow();
      }),
      // From the Origami dock: open the library on a page.
      listen<View>("dock-nav", async ({ payload }) => {
        useStore.getState().set({ view: payload });
        await api.showMainWindow();
      }),
      // The dock saves its own position/pin; keep our copy current so our
      // next save doesn't put the old values back. Only the dock part is
      // taken, so an edit in progress here is never overwritten.
      listen<AppSettings>("settings-changed", ({ payload }) => {
        const st = useStore.getState();
        if (payload.dock && JSON.stringify(payload.dock) !== JSON.stringify(st.settings.dock)) st.set({ settings: { ...st.settings, dock: payload.dock } });
      }),
      listen<Item>("item-updated", ({ payload }) => useStore.getState().upsertItem(payload)),
      listen<ItemInfo[]>("game-info", ({ payload }) => applyInfo(payload)),
      listen<UpdateAlert[]>("game-updates", ({ payload }) => {
        const st = useStore.getState();
        for (const a of payload) {
          const item = st.items.find((i) => i.id === a.itemId);
          const text =
            a.store === "steam"
              ? `${a.game} has an update queued in Steam.`
              : `Update available for ${a.game}${a.latest ? ` (version ${a.latest})` : ""}.`;
          st.toast(text, "info", item ? { label: `Open ${storeName(a.store)}`, run: () => openStore(item) } : undefined);
        }
      }),
      listen<PerfLive>("perf-live", ({ payload }) => useStore.getState().set({ perfLive: payload })),
      listen<PerfDone>("perf-done", ({ payload }) => {
        const st = useStore.getState();
        // A background skip can arrive while another check is running; leave
        // that check's live state alone.
        if (st.perfLive == null || st.perfLive.itemId === payload.itemId) st.set({ perfLive: null });
        st.set({ perfVersion: st.perfVersion + 1 });
        // Background sessions during normal play update the list quietly; a
        // skipped one leaves a note under the "Measure my games" toggle.
        if (payload.auto) {
          if (payload.reportId != null) st.set({ perfSkip: null });
          else if (payload.message) st.set({ perfSkip: { message: payload.message, at: Date.now() } });
          return;
        }
        if (payload.reportId != null) {
          const id = payload.reportId;
          if (st.view === "module:optimizer") st.set({ perfOpen: id });
          st.set({ sessionCard: id });
          // Only when the check hit its time cap; the card has the rest.
          if (payload.message) st.toast(payload.message, "info");
        } else if (payload.message) {
          st.toast(payload.message, "info");
        }
      }),
      getCurrentWebview().onDragDropEvent(({ payload }) => {
        if (payload.type === "enter" || payload.type === "over") setDragging(true);
        else if (payload.type === "leave") setDragging(false);
        else if (payload.type === "drop") {
          setDragging(false);
          addPaths(payload.paths);
        }
      }),
    ];
    return () => offs.forEach((p) => p.then((off) => off()));
  }, []);

  const settings = useStore((s) => s.settings);
  useEffect(() => applyTheme(settings, windowEffect), [settings, windowEffect]);

  const mod = view.startsWith("module:") ? moduleForRoute(view) : undefined;
  const ModuleView = mod?.uiComponent;
  const pageKey = view === "settings" || view === "appearance" ? view : mod ? mod.id : "library";

  return (
    <div className={`relative flex h-full flex-col overflow-hidden ${perf ? "perf" : ""}`}>
      <AmbientBackdrop />
      <TitleBar />
      <div className="relative flex min-h-0 flex-1">
        <main className="flex min-w-0 flex-1 flex-col">
          <TopBar />
          <AnimatePresence mode="wait" initial={false}>
            <motion.div
              key={pageKey}
              className="flex min-h-0 flex-1 flex-col"
              initial={{ opacity: 0, y: 8 }}
              animate={{ opacity: 1, y: 0 }}
              exit={{ opacity: 0, y: -4 }}
              transition={{ duration: base, ease: "easeOut" }}
            >
              {mod && mod.id !== "optimizer" && (
                // Debloat and Free up space live under PC Health; their pages are their own.
                <div className={`mb-1 ${mod.wide ? PAGE_PAD_WIDE : PAGE_PAD}`}>
                  <button
                    className="flex items-center gap-1 text-small text-zinc-400 hover:text-zinc-100"
                    onClick={() => useStore.getState().set({ view: "module:optimizer" })}
                  >
                    <ChevronLeft size={14} /> PC Health
                  </button>
                </div>
              )}
              {view === "settings" ? <SettingsView /> : view === "appearance" ? <AppearanceView /> : ModuleView ? <ModuleView /> : <Library />}
            </motion.div>
          </AnimatePresence>
        </main>
      </div>

      <AnimatePresence>
        {dragging && (
          <motion.div
            className="pointer-events-none fixed inset-3 z-[80] grid place-items-center rounded-2xl border-2 border-dashed border-accent-300/60 bg-accent-500/10"
            initial={{ opacity: 0 }}
            animate={{ opacity: 1 }}
            exit={{ opacity: 0 }}
          >
            <div className="flex items-center gap-3 text-lg font-medium text-accent-100">
              <FilePlus2 /> Drop .exe or shortcut files to add them
            </div>
          </motion.div>
        )}
      </AnimatePresence>

      <DiscoveryModal />
      <ArtworkPicker />
      <CategoryDialog />
      <LaunchProfileModal />
      <ContextMenu />
      <VersionMenu />
      <UpdatePrompt />
      <Toasts />
    </div>
  );
}
