import { useEffect, useState } from "react";
import { Eye, EyeOff, ImageDown, KeyRound, Palette, RefreshCw, RotateCcw } from "lucide-react";
import { getVersion } from "@tauri-apps/api/app";
import Logo from "../components/Logo";
import { BuildBadge } from "../components/BuildChip";
import { checkAppUpdate } from "../lib/appUpdate";
import { PAGE_PAD, Section, Toggle } from "../components/ui";
import DockSettings from "./DockSettings";
import { api, errorText } from "../lib/api";
import { useStore } from "../lib/store";

export default function SettingsView() {
  const settings = useStore((s) => s.settings);
  const save = useStore((s) => s.saveSettings);
  const appName = useStore((s) => s.appName);
  const toast = useStore((s) => s.toast);
  const items = useStore((s) => s.items);
  const set = useStore((s) => s.set);
  const [key, setKey] = useState(settings.steamgriddbKey);
  const [ignored, setIgnored] = useState<number | null>(null);
  const [version, setVersion] = useState("");
  const [checking, setChecking] = useState(false);
  useEffect(() => {
    getVersion().then(setVersion).catch(() => {});
  }, []);
  const hiddenCount = items.filter((i) => i.hidden).length;

  useEffect(() => setKey(settings.steamgriddbKey), [settings.steamgriddbKey]);
  useEffect(() => {
    api.ignoredCount().then(setIgnored).catch(() => setIgnored(null));
  }, []);

  const saveKey = async () => {
    if (key.trim() === settings.steamgriddbKey) return;
    await save({ steamgriddbKey: key.trim() });
    toast(key.trim() ? "SteamGridDB key saved." : "SteamGridDB key removed.", "success");
  };

  return (
    <div className={`min-h-0 flex-1 overflow-y-auto pb-10 ${PAGE_PAD}`}>
      <h1 className="font-display pt-2 pb-6 text-2xl font-semibold tracking-tight text-zinc-50">Settings</h1>
      <div className="grid max-w-2xl gap-8">
        <Section title="General">
          <Toggle
            checked={settings.autoScanOnStartup}
            onChange={(v) => save({ autoScanOnStartup: v })}
            label="Scan for new games on startup"
            find="scan-on-startup"
            detail="Runs quietly in the background and shows a badge when something new is found."
          />
          <Toggle
            checked={settings.minimizeToTray}
            onChange={(v) => save({ minimizeToTray: v })}
            label="Close to system tray"
            find="close-to-tray"
            detail="The close button hides the window. Quit from the tray icon."
          />
          <Toggle
            checked={settings.checkForUpdates}
            onChange={(v) => save({ checkForUpdates: v })}
            label="Tell me when a game has an update"
            find="game-updates"
            detail="Every couple of hours, compares your Battle.net games with Blizzard's public version list (only the game's code name is sent) and reads Steam's own update status. Other stores aren't checked."
          />
        </Section>

        <Section title="Appearance">
          <div className="flex items-center justify-between gap-3 rounded-xl bg-white/[0.03] p-4 inner-line">
            <p className="text-body text-zinc-300">Theme, colors, cards and Performance Mode have their own page, with a preview.</p>
            <button className="btn shrink-0" onClick={() => set({ view: "appearance" })}>
              <Palette size={15} /> Open Appearance
            </button>
          </div>
        </Section>

        <Section title="Origami dock" find="origami-dock">
          <DockSettings />
        </Section>

        <Section title="Artwork">
          <label className="grid gap-1.5 rounded-xl bg-white/[0.03] p-4 inner-line" data-find="steamgriddb-key">
            <span className="flex items-center gap-2 text-lead font-medium text-zinc-100">
              <KeyRound size={15} className="text-accent-300" /> SteamGridDB API key (optional)
            </span>
            <span className="text-small text-zinc-400">
              Unlocks community covers for non-Steam games. Get a free key at steamgriddb.com → Preferences → API. Stored locally only.
            </span>
            <input
              className="field mt-2 font-mono text-body"
              type="password"
              value={key}
              placeholder="Paste your key"
              onChange={(e) => setKey(e.target.value)}
              onBlur={saveKey}
              onKeyDown={(e) => e.key === "Enter" && saveKey()}
            />
          </label>
          <div className="flex flex-wrap gap-2">
            <button
              className="btn"
              data-find="fetch-artwork"
              onClick={async () => {
                try {
                  const n = await api.fillMissingArtwork();
                  toast(n ? `Fetching artwork for ${n} item${n === 1 ? "" : "s"}…` : "Every item already has artwork.", "info");
                } catch (e) {
                  toast(errorText(e), "error");
                }
              }}
            >
              <ImageDown size={15} /> Fetch missing artwork
            </button>
          </div>
        </Section>

        <Section title="Library" find="hidden-items">
          <div className="flex flex-wrap gap-2">
            <button
              className="btn"
              disabled={!hiddenCount}
              onClick={async () => {
                try {
                  await api.unhideAll();
                  set({ items: useStore.getState().items.map((i) => ({ ...i, hidden: false })) });
                  toast("All hidden items are visible again.", "success");
                } catch (e) {
                  toast(errorText(e), "error");
                }
              }}
            >
              <Eye size={15} /> Unhide {hiddenCount || ""} hidden item{hiddenCount === 1 ? "" : "s"}
            </button>
            <button
              className="btn"
              disabled={!ignored}
              onClick={async () => {
                try {
                  await api.clearIgnored();
                  setIgnored(0);
                  toast("Ignore list cleared. Ignored items will show up in the next scan.", "success");
                } catch (e) {
                  toast(errorText(e), "error");
                }
              }}
            >
              <RotateCcw size={15} /> Clear ignore list{ignored ? ` (${ignored})` : ""}
            </button>
            <button className="btn" disabled={!ignored} onClick={() => useStore.getState().runScan({ open: true, tab: "ignored" })}>
              <EyeOff size={15} /> Review ignored items
            </button>
          </div>
        </Section>

        <Section title="About">
          <div className="flex items-center gap-4 rounded-xl bg-white/[0.03] p-4 inner-line">
            <Logo size={40} />
            <div className="min-w-0 flex-1">
              <p className="flex items-center gap-2 text-lead font-semibold text-zinc-100">
                {appName} <BuildBadge />
              </p>
              <p className="text-small text-zinc-400">{version ? `Version ${version}` : ""} · Updates install automatically when you accept them.</p>
              <p className="text-small text-zinc-500">MIT licence. Includes Intel PresentMon (MIT) and other open-source software; see THIRD_PARTY_NOTICES.md in the install folder.</p>
            </div>
            <button
              className="btn"
              data-find="fx-updates"
              disabled={checking}
              onClick={async () => {
                setChecking(true);
                await checkAppUpdate();
                setChecking(false);
              }}
            >
              <RefreshCw size={15} className={checking ? "animate-spin" : ""} /> Check for updates
            </button>
          </div>
        </Section>
      </div>
    </div>
  );
}
