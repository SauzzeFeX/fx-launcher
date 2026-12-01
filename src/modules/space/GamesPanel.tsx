import { useEffect, useMemo, useState } from "react";
import { ExternalLink, Loader2, RefreshCw } from "lucide-react";
import { Chip, LoadError, Section } from "../../components/ui";
import { api, errorText } from "../../lib/api";
import { formatRelative } from "../../lib/format";
import { sizeText, spaceApi, type GameRow, type GameVia } from "../../lib/spaceApi";
import { useStore } from "../../lib/store";

/**
 * Free up space > Games. Backend: src-tauri/src/modules/space/games.rs.
 * FX never uninstalls a game itself: it opens the game's own launcher (or
 * Windows' Installed apps) and the player confirms there. The page sends a
 * row's id, never a path.
 */

const VIA: Record<GameVia, { button: string; opened: string }> = {
  steam: { button: "Uninstall in Steam", opened: "Steam asks you to confirm the uninstall." },
  epic: { button: "Open Epic Games", opened: "Uninstall the game from your library in the Epic Games Launcher." },
  settings: { button: "Open Installed apps", opened: "Find the game in Installed apps and uninstall it there." },
};

const RUNNING = "Close the game first, then uninstall it.";

type Sort = "size" | "played";

function sizeLabel(g: GameRow): string {
  if (g.bytes === null) return g.sizeFrom === "xbox" ? "" : "Size unknown";
  return g.partial ? `at least ${sizeText(g.bytes)}` : sizeText(g.bytes);
}

const FROM: Record<GameRow["sizeFrom"], string> = {
  steam: "Size from Steam.",
  epic: "Size from the Epic Games Launcher.",
  windows: "Size from Windows' estimate.",
  folder: "Size from adding up the game's folder.",
  xbox: "",
  unknown: "FX couldn't find this game's size.",
};

export default function GamesPanel() {
  const toast = useStore((s) => s.toast);
  const [games, setGames] = useState<GameRow[] | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [loading, setLoading] = useState(false);
  const [picked, setPicked] = useState<Set<string>>(new Set());
  const [sort, setSort] = useState<Sort>("size");
  const [opening, setOpening] = useState<string | null>(null);

  const load = async () => {
    setLoading(true);
    try {
      const g = await spaceApi.games();
      setGames(g);
      setError(null);
      setPicked((p) => new Set(g.filter((x) => p.has(x.id)).map((x) => x.id)));
    } catch (e) {
      setError(errorText(e));
    } finally {
      setLoading(false);
    }
  };

  useEffect(() => {
    load();
  }, []);

  const sorted = useMemo(() => {
    if (!games) return [];
    if (sort === "size") return games;
    // Longest since played first; games nobody recorded a date for go last.
    return [...games].sort((a, b) => (a.lastPlayed === null ? (b.lastPlayed === null ? 0 : 1) : b.lastPlayed === null ? -1 : a.lastPlayed - b.lastPlayed));
  }, [games, sort]);

  const chosen = games?.filter((g) => picked.has(g.id)) ?? [];
  const total = chosen.reduce((n, g) => n + (g.bytes ?? 0), 0);
  const noSize = chosen.filter((g) => g.bytes === null).length;

  const pick = (id: string, on: boolean) =>
    setPicked((p) => {
      const n = new Set(p);
      if (on) n.add(id);
      else n.delete(id);
      return n;
    });

  const uninstall = async (g: GameRow) => {
    setOpening(g.id);
    try {
      await spaceApi.gameUninstall(g.id);
      toast(VIA[g.via].opened, "info");
    } catch (e) {
      toast(errorText(e), "error");
    } finally {
      setOpening(null);
    }
  };

  return (
    <div className="grid gap-6" data-find="space-games">
      <div className="grid gap-2">
        <p className="max-w-2xl text-body text-zinc-400">
          How much room each installed game takes. FX never uninstalls a game itself: it opens the game's own launcher, and you confirm there.
        </p>
        <div className="flex flex-wrap items-center gap-3">
          <button className="inline-flex items-center gap-1 text-small text-zinc-400 hover:text-zinc-200 disabled:opacity-50" onClick={load} disabled={loading}>
            <RefreshCw size={12} className={loading ? "animate-spin" : ""} /> Check again
          </button>
          {games && games.length > 1 && (
            <label className="inline-flex items-center gap-2 text-small text-zinc-400">
              Sort by
              <select className="rounded-md bg-white/[0.06] px-2 py-0.5 text-zinc-200" value={sort} onChange={(e) => setSort(e.target.value as Sort)}>
                <option value="size">Size</option>
                <option value="played">Longest since played</option>
              </select>
            </label>
          )}
        </div>
      </div>

      {error && !games && <LoadError what="your games" error={error} />}
      {!games && !error && (
        <p className="flex items-center gap-2 text-body text-zinc-400">
          <Loader2 size={14} className="animate-spin" /> Adding up your games…
        </p>
      )}
      {games && games.length === 0 && <p className="text-body text-zinc-400">FX didn't find any installed games.</p>}

      {games && games.length > 0 && (
        <Section title="Installed games">
          <div className="grid gap-2">
            {sorted.map((g) => (
              <div key={g.id} className="flex flex-wrap items-center gap-3 rounded-xl bg-white/[0.03] p-3 inner-line">
                <input
                  type="checkbox"
                  className="size-4 shrink-0 cursor-pointer accent-accent-400"
                  aria-label={`Count ${g.name}`}
                  checked={picked.has(g.id)}
                  onChange={(e) => pick(g.id, e.target.checked)}
                />
                <div className="min-w-0 flex-1">
                  <p className="flex flex-wrap items-center gap-2 text-body font-medium text-zinc-100">
                    <span className="truncate">{g.name}</span>
                    <Chip>{g.store}</Chip>
                    {g.running && <Chip tone="warn">Running</Chip>}
                  </p>
                  <p className="text-small text-zinc-500">
                    {[g.lastPlayed ? `Last played ${formatRelative(g.lastPlayed).toLowerCase()}${g.playedViaFx ? " (from FX)" : ""}.` : "", FROM[g.sizeFrom]]
                      .filter(Boolean)
                      .join(" ")}
                  </p>
                  {g.running && <p className="text-small text-amber-300">{RUNNING}</p>}
                </div>
                <div className="flex shrink-0 flex-wrap items-center justify-end gap-2">
                  {g.sizeFrom === "xbox" ? (
                    <button
                      className="inline-flex items-center gap-1 text-small text-accent-300 hover:underline"
                      onClick={() => api.healthOpenLink("ms-settings:appsfeatures").catch((e) => toast(errorText(e), "error"))}
                    >
                      Size in Windows Settings <ExternalLink size={12} />
                    </button>
                  ) : (
                    <span className="min-w-20 text-right text-body tabular-nums text-zinc-200">{sizeLabel(g)}</span>
                  )}
                  <button className="btn !py-1 text-small" onClick={() => uninstall(g)} disabled={g.running || opening === g.id} title={g.running ? RUNNING : undefined}>
                    {opening === g.id ? <Loader2 size={14} className="animate-spin" /> : <ExternalLink size={14} />}
                    {VIA[g.via].button}
                  </button>
                </div>
              </div>
            ))}
          </div>
          <p className="rounded-xl bg-white/[0.03] p-3 text-body text-zinc-300 inner-line" role="status">
            {chosen.length === 0
              ? "Tick games to see how much removing them would free."
              : `Removing ${chosen.length === 1 ? "this game" : "these games"} would free about ${sizeText(total)}.`}
            {noSize > 0 && (noSize === 1 ? " One of them has no size FX can see, so it isn't counted." : ` ${noSize} of them have no size FX can see, so they aren't counted.`)}
          </p>
        </Section>
      )}
    </div>
  );
}
