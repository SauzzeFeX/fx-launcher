import { useEffect, useMemo, useRef, useState, type ReactNode } from "react";
import { ExternalLink, Loader2, Star } from "lucide-react";
import { Collapse, Disclosure, Section, Select, Toggle } from "../../components/ui";
import { errorText } from "../../lib/api";
import { toggleFavorite } from "../../lib/actions";
import { formatRelative } from "../../lib/format";
import { LEVEL_DOT, LEVEL_WORDS, startGameStatus, useGameStatus } from "../../lib/gameStatus";
import { LINKS, statusApi, type GameRow, type Level, type Overview, type RealmList, type StatusRow } from "../../lib/statusApi";
import { useStore } from "../../lib/store";

/**
 * The Servers tab: is a game's service up? Backend: src-tauri/src/status.
 * Checks are off until turned on here.
 */
export default function Servers() {
  const overview = useGameStatus((s) => s.overview);
  const setOverview = useGameStatus((s) => s.set);
  const toast = useStore((s) => s.toast);
  const [loadError, setLoadError] = useState<string | null>(null);

  useEffect(() => {
    startGameStatus();
    statusApi
      .overview()
      .then(setOverview)
      .catch((e) => setLoadError(errorText(e)));
    statusApi.setWatching(true).catch(() => {});
    return () => {
      statusApi.setWatching(false).catch(() => {});
    };
  }, [setOverview]);

  if (!overview) return loadError ? <p className="text-body text-rose-300">Couldn't load game status: {loadError}</p> : null;

  const run = (p: Promise<Overview>) => p.then(setOverview).catch((e) => toast(errorText(e), "error"));
  const wow = overview.bnet.installed.length > 0 || overview.bnet.hasKey;

  return (
    <>
      <Section title="Game servers" find="game-servers">
        <p className="-mt-1 text-small text-zinc-400">
          Shows whether your games' online services are working, from each company's public status page. Checks run every 5 minutes while
          this tab is open and every 15 minutes otherwise, and pause while a game that needs Strict mode is running. Each service sees an
          ordinary web request from your IP address, with no account details. Only the Battle.net key below, if you add one, goes to
          Blizzard.
        </p>
        <Toggle
          checked={overview.enabled}
          onChange={(on) => run(statusApi.setEnabled(on))}
          label="Check game servers"
          detail={overview.enabled ? "On. Results below update by themselves." : "Off. Nothing is checked until you turn it on."}
        />
        {overview.paused && <p className="text-small text-amber-300">{overview.paused}</p>}
      </Section>

      <Section title="Your games">
        {overview.games.length === 0 ? (
          <p className="text-body text-zinc-400">
            None of your games has a status source FX knows. FX matches games by their store id, never by name. Covered now: Fortnite,
            Rocket League, Fall Guys, League of Legends, VALORANT, EVE Online, Counter-Strike 2, Dota 2, World of Warcraft and Discord.
          </p>
        ) : (
          <>
            <p className="-mt-1 text-small text-zinc-500">Star a game to get a message in FX when its status changes.</p>
            <ul className="grid gap-2">
              {overview.games.map((g) => (
                <GameStatus key={g.row.key} g={g} onRegion={(game, region) => run(statusApi.setRegion(game, region))} />
              ))}
            </ul>
          </>
        )}
      </Section>

      {wow && <Realms overview={overview} onOverview={setOverview} />}
      {wow && <BnetKey overview={overview} onOverview={setOverview} />}
    </>
  );
}

function LevelDot({ level }: { level: Level }) {
  return <span aria-hidden className={`mt-1.5 size-2 shrink-0 rounded-full ${LEVEL_DOT[level]}`} />;
}

function RowBody({ row }: { row: StatusRow }) {
  const toast = useStore((s) => s.toast);
  return (
    <div className="min-w-0 flex-1 text-body">
      <div className="flex flex-wrap items-center gap-x-2 gap-y-1">
        <span className="font-medium text-zinc-100">{row.title}</span>
        <span className="text-zinc-400">{LEVEL_WORDS[row.level]}</span>
        {row.unofficial && (
          <span title="Read from a feed the company uses but doesn't document. It can change or stop without notice." className="rounded-full bg-white/[0.06] px-2 py-0.5 text-cap text-zinc-300">
            Unofficial
          </span>
        )}
        {row.fromPc && (
          <span title="Measured from this PC. It shows whether your connection reaches the network, not what the company says." className="rounded-full bg-white/[0.06] px-2 py-0.5 text-cap text-zinc-300">
            From your PC
          </span>
        )}
      </div>
      <div className="text-small text-zinc-400">{row.summary}</div>
      {row.notes.length > 0 && (
        <ul className="mt-0.5 list-disc pl-4 text-small text-zinc-400">
          {row.notes.map((n, i) => (
            <li key={i}>{n}</li>
          ))}
        </ul>
      )}
      {row.error && (
        <div className="mt-0.5 text-small text-amber-300">
          {row.error}
          {row.checkedAt ? " Showing the last known state." : ""}
        </div>
      )}
      <div className="mt-0.5 flex flex-wrap items-center gap-x-3 text-cap text-zinc-500">
        {row.checkedAt && <span>Checked {formatRelative(row.checkedAt).toLowerCase()}</span>}
        {row.source && <span>Source: {row.source}</span>}
        {row.link && (
          <button className="inline-flex items-center gap-1 text-zinc-400 hover:text-zinc-200" onClick={() => statusApi.openLink(row.link!).catch((e) => toast(errorText(e), "error"))}>
            <ExternalLink size={11} /> Status page
          </button>
        )}
      </div>
    </div>
  );
}

function GameStatus({ g, onRegion }: { g: GameRow; onRegion: (game: string, region: string) => void }) {
  const items = useStore((s) => s.items);
  return (
    <li className="flex gap-3 rounded-xl bg-white/[0.03] px-4 py-3 inner-line">
      <LevelDot level={g.row.level} />
      <div className="grid min-w-0 flex-1 gap-1.5">
        <RowBody row={g.row} />
        {g.region && (
          <label className="flex items-center gap-2 text-small text-zinc-400">
            Region
            <Select size="sm" value={g.region.value ?? ""} onChange={(e) => onRegion(g.region!.game, e.target.value)}>
              {g.region.value == null && <option value="">Pick one</option>}
              {g.region.choices.map((c) => (
                <option key={c.id} value={c.id}>
                  {c.label}
                </option>
              ))}
            </Select>
          </label>
        )}
      </div>
      <div className="flex shrink-0 flex-col items-end gap-1">
        {g.items.map((ref) => {
          const item = items.find((i) => i.id === ref.id);
          if (!item) return null;
          const many = g.items.length > 1;
          return (
            <button
              key={ref.id}
              aria-pressed={item.favorite}
              aria-label={item.favorite ? `Unstar ${item.name}` : `Star ${item.name}`}
              title={item.favorite ? "Starred: FX tells you when this changes. Click to unstar." : "Star to hear when this changes."}
              onClick={() => toggleFavorite(item)}
              className={`flex items-center gap-1 rounded-md px-1.5 py-1 text-small hover:bg-white/[0.06] ${item.favorite ? "text-amber-300" : "text-zinc-500 hover:text-zinc-300"}`}
            >
              <Star size={14} fill={item.favorite ? "currentColor" : "none"} />
              {many && <span className="max-w-32 truncate">{item.name}</span>}
            </button>
          );
        })}
      </div>
    </li>
  );
}

function parseRealmKey(key: string) {
  const [, region, flavor, id] = key.split(":");
  return { region, flavor, id: Number(id) };
}

const SHOWN = 60;

function Realms({ overview, onOverview }: { overview: Overview; onOverview: (o: Overview) => void }) {
  const toast = useStore((s) => s.toast);
  const { bnet } = overview;
  const [region, setRegion] = useState(bnet.region);
  const [flavor, setFlavor] = useState(bnet.installed[0] ?? "wow");
  const [list, setList] = useState<RealmList | null>(null);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [query, setQuery] = useState("");
  // Only the latest request may fill the list: an older, slower answer is dropped.
  const latest = useRef(0);

  const load = (r = region, f = flavor) => {
    const n = ++latest.current;
    setBusy(true);
    setError(null);
    statusApi
      .realms(r, f)
      .then((l) => n === latest.current && setList(l))
      .catch((e) => {
        if (n !== latest.current) return;
        setList(null);
        setError(errorText(e));
      })
      .finally(() => n === latest.current && setBusy(false));
  };

  const starred = new Set(overview.realms.map((r) => r.key));
  const star = (id: number, name: string, on: boolean, r = region, f = flavor) =>
    statusApi
      .starRealm(r, f, id, name, on)
      .then(onOverview)
      .catch((e) => toast(errorText(e), "error"));

  const shown = useMemo(() => {
    const q = query.trim().toLowerCase();
    return (list?.realms ?? []).filter((r) => !q || r.name.toLowerCase().includes(q));
  }, [list, query]);

  const why = !bnet.hasKey ? "Add your Battle.net key below first." : overview.paused ? "Realm lists wait while a game that needs Strict mode is running." : null;

  return (
    <Section title="World of Warcraft realms" find="wow-realms">
      <p className="-mt-1 text-small text-zinc-400">
        Blizzard's realm list, read with your own key. Star realms to follow them in the World of Warcraft row above.
      </p>
      {overview.realms.length > 0 && (
        <ul className="grid gap-2">
          {overview.realms.map((r) => {
            const k = parseRealmKey(r.key);
            return (
              <li key={r.key} className="flex gap-3 rounded-xl bg-white/[0.03] px-4 py-3 inner-line">
                <LevelDot level={r.level} />
                <RowBody row={r} />
                <button
                  aria-label={`Unstar ${r.title}`}
                  title="Unstar"
                  className="self-start rounded-md p-1 text-amber-300 hover:bg-white/[0.06]"
                  onClick={() => star(k.id, r.title, false, k.region, k.flavor)}
                >
                  <Star size={14} fill="currentColor" />
                </button>
              </li>
            );
          })}
        </ul>
      )}
      <div className="grid gap-3 rounded-xl bg-white/[0.03] px-4 py-3 inner-line">
        <div className="flex flex-wrap items-center gap-2">
          <Select
            size="sm"
            aria-label="Region"
            value={region}
            onChange={(e) => {
              setRegion(e.target.value);
              if (list) load(e.target.value, flavor);
            }}
          >
            {bnet.regions.map((c) => (
              <option key={c.id} value={c.id}>
                {c.label}
              </option>
            ))}
          </Select>
          <Select
            size="sm"
            aria-label="Game version"
            value={flavor}
            onChange={(e) => {
              setFlavor(e.target.value);
              if (list) load(region, e.target.value);
            }}
          >
            {bnet.flavors.map((c) => (
              <option key={c.id} value={c.id}>
                {c.label}
              </option>
            ))}
          </Select>
          <button className="btn !py-1 text-small" disabled={busy || why != null} onClick={() => load()}>
            {busy && <Loader2 size={13} className="animate-spin" />} {list ? "Refresh" : "Show realms"}
          </button>
        </div>
        {why && <p className="text-small text-zinc-500">{why}</p>}
        {error && <p role="alert" className="text-small text-rose-300">{error}</p>}
        {list && (
          <>
            <input className="field text-body" placeholder="Search realms" aria-label="Search realms" value={query} onChange={(e) => setQuery(e.target.value)} />
            <p className="text-cap text-zinc-500">
              {list.realms.length} realms, checked {formatRelative(list.checkedAt).toLowerCase()}.
              {shown.length > SHOWN ? ` Showing ${SHOWN} of ${shown.length}. Type to narrow.` : ""}
            </p>
            <ul className="grid gap-1">
              {shown.slice(0, SHOWN).map((r) => {
                const on = starred.has(`realm:${list.region}:${list.flavor}:${r.id}`);
                return (
                  <li key={r.id} className="flex items-center gap-2 text-body">
                    <span aria-hidden className={`size-2 shrink-0 rounded-full ${LEVEL_DOT[r.level]}`} />
                    <span className="min-w-0 flex-1 truncate text-zinc-200">{r.name}</span>
                    <span className="text-small text-zinc-400">
                      {LEVEL_WORDS[r.level]}
                      {r.population ? `, ${r.population}` : ""}
                      {r.queue ? ", login queue" : ""}
                    </span>
                    <button
                      aria-pressed={on}
                      aria-label={on ? `Unstar ${r.name}` : `Star ${r.name}`}
                      className={`rounded-md p-1 hover:bg-white/[0.06] ${on ? "text-amber-300" : "text-zinc-500 hover:text-zinc-300"}`}
                      onClick={() => star(r.id, r.name, !on, list.region, list.flavor)}
                    >
                      <Star size={14} fill={on ? "currentColor" : "none"} />
                    </button>
                  </li>
                );
              })}
            </ul>
          </>
        )}
      </div>
    </Section>
  );
}

function Link({ url, children }: { url: string; children: ReactNode }) {
  return (
    <button
      className="inline-flex items-center gap-0.5 text-accent-300 hover:underline"
      onClick={() => statusApi.openLink(url).catch((e) => useStore.getState().toast(errorText(e), "error"))}
    >
      {children} <ExternalLink size={11} />
    </button>
  );
}

/** A client name nobody else has (names are unique across all developers). */
function clientName() {
  const a = new Uint8Array(4);
  crypto.getRandomValues(a);
  return `FX-realms-${Array.from(a, (b) => b.toString(16).padStart(2, "0")).join("")}`;
}

const INTENDED_USE = "Shows the status of my own World of Warcraft realms in my game launcher, on my PC only.";

/** Strips spaces, line breaks and quotes from pasted values (the backend does too). */
const clean = (s: string) => s.replace(/[\s"'`]/g, "");

function BnetKey({ overview, onOverview }: { overview: Overview; onOverview: (o: Overview) => void }) {
  const toast = useStore((s) => s.toast);
  const { bnet } = overview;
  const [open, setOpen] = useState(!bnet.hasKey);
  const [id, setId] = useState("");
  const [secret, setSecret] = useState("");
  const [region, setRegion] = useState(bnet.region);
  const [busy, setBusy] = useState(false);
  const [result, setResult] = useState<{ ok: boolean; text: string } | null>(null);
  const [name] = useState(clientName);

  useEffect(() => setOpen(!bnet.hasKey), [bnet.hasKey]);

  const pasted = id.trim() !== "" || secret.trim() !== "";
  const test = () => {
    setBusy(true);
    setResult(null);
    statusApi
      .bnetTest(pasted ? clean(id) : null, pasted ? clean(secret) : null, region)
      .then((text) => {
        setResult({ ok: true, text });
        setId("");
        setSecret("");
        return statusApi.overview().then(onOverview);
      })
      .catch((e) => setResult({ ok: false, text: errorText(e) }))
      .finally(() => setBusy(false));
  };
  const remove = () =>
    statusApi
      .bnetRemove()
      .then((o) => {
        onOverview(o);
        setResult(null);
        toast("Key removed from this PC. Delete the client on Blizzard's portal too if you won't use it again.", "info");
      })
      .catch((e) => toast(errorText(e), "error"));

  return (
    <section className="grid gap-3" data-find="battlenet-key">
      <Disclosure open={open} onToggle={() => setOpen(!open)} title={bnet.hasKey ? "Battle.net key: saved" : "Battle.net key"} />
      {bnet.hasKey && !open && (
        <p className="-mt-1 text-small text-zinc-500">
          Client ID {bnet.clientId}, secret hidden. Open to test or remove it.
        </p>
      )}
      <Collapse open={open} className="grid gap-3">
        <div className="grid gap-3 rounded-xl bg-white/[0.03] px-4 py-3 text-body text-zinc-300 inner-line">
          <p className="text-small text-zinc-400">
            Realm status needs a free key from Blizzard. It stays on this PC: the secret is locked to your Windows account, and FX only uses
            the key to ask Blizzard for realm lists.
          </p>
          {bnet.hasKey ? (
            <div className="grid gap-1">
              <div>
                Client ID <span className="font-mono">{bnet.clientId}</span>, secret <span className="font-mono">••••••••</span>
              </div>
              <p className="text-small text-zinc-500">To change it, paste a new Client ID and secret below and test them. Nothing changes unless they work.</p>
            </div>
          ) : (
            <ol className="grid list-decimal gap-2 pl-5">
              <li>
                Sign in to Blizzard's developer portal: <Link url={LINKS.portal}>Open the portal</Link>. No Battle.net account?{" "}
                <Link url={LINKS.account}>Create one</Link>. The portal also needs an authenticator on your account:{" "}
                <Link url={LINKS.authenticator}>how to add one</Link>.
              </li>
              <li>
                Click Create New Client and fill in:
                <ul className="mt-1 grid gap-1 text-small text-zinc-400">
                  <li>
                    Client name: <span className="font-mono text-zinc-200 select-all">{name}</span> (names must be unique, so this one is random)
                  </li>
                  <li>Redirect URIs: leave empty. If the portal asks for one, enter https://localhost</li>
                  <li>Service URL: tick the box that says you don't have one.</li>
                  <li>
                    Intended use: <span className="text-zinc-200 select-all">{INTENDED_USE}</span>
                  </li>
                </ul>
                Then click Create.
              </li>
              <li>Open the new client and copy its Client ID and Client secret.</li>
              <li>Paste both here and click Test key.</li>
            </ol>
          )}
          <div className="grid gap-2 sm:grid-cols-2">
            <label className="grid gap-1 text-small text-zinc-400">
              Client ID
              <input className="field font-mono text-body" autoComplete="off" spellCheck={false} value={id} onChange={(e) => setId(e.target.value)} />
            </label>
            <label className="grid gap-1 text-small text-zinc-400">
              Client secret
              <input
                className="field font-mono text-body"
                type="password"
                autoComplete="off"
                spellCheck={false}
                value={secret}
                onChange={(e) => setSecret(e.target.value)}
              />
            </label>
          </div>
          <div className="flex flex-wrap items-center gap-2">
            <Select size="sm" aria-label="Region to test" value={region} onChange={(e) => setRegion(e.target.value)}>
              {bnet.regions.map((c) => (
                <option key={c.id} value={c.id}>
                  {c.label}
                </option>
              ))}
            </Select>
            <button className="btn btn-primary !py-1 text-small" disabled={busy || (!pasted && !bnet.hasKey)} onClick={test}>
              {busy && <Loader2 size={13} className="animate-spin" />} Test key
            </button>
            {bnet.hasKey && (
              <button className="btn !py-1 text-small" disabled={busy} onClick={remove}>
                Remove key
              </button>
            )}
          </div>
          {!pasted && !bnet.hasKey && <p className="text-small text-zinc-500">Paste the Client ID and secret to test them.</p>}
          <p className="text-small text-zinc-500">
            To delete the key, click Remove key here, then delete the client on the portal. Blizzard's API terms apply:{" "}
            <Link url={LINKS.terms}>read them</Link>.
          </p>
        </div>
      </Collapse>
      {/* Outside the fold: a good key closes it, and the answer must stay visible. */}
      {result && (
        <p role="status" className={`mt-2 text-small ${result.ok ? "text-emerald-300" : "text-rose-300"}`}>
          {result.text}
        </p>
      )}
    </section>
  );
}
