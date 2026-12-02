import { memo, useCallback, useEffect, useRef, useState } from "react";
import { listen } from "@tauri-apps/api/event";
import { FileDown, Gauge, Loader2, RotateCcw, Square, Trash2 } from "lucide-react";
import { errorText } from "../../lib/api";
import { formatRelative } from "../../lib/format";
import { Chip, Collapse, Disclosure, EYEBROW, LoadError } from "../../components/ui";
import {
  SPEED_PROGRESS_EVENT,
  speedApi,
  type SpeedHistory,
  type SpeedLive,
  type SpeedMode,
  type SpeedPhase,
  type SpeedPreflight,
  type SpeedResult,
  type SpeedServer,
  type SpeedStatus,
  type Throughput,
} from "../../lib/speedApi";
import { Dial, Graph, TONE, type Tone } from "./SpeedDial";
import Connection from "./Connection";
import {
  LINK_WORD,
  bytes,
  connectionsVerdict,
  downloadTime,
  headline,
  isMlab,
  lagVerdict,
  linkSpeed,
  linkVerdict,
  loadedMs,
  mbps,
  mbs,
  ms,
  otherVerdict,
  pingRows,
  PING_FLOOR_MS,
  recentMedian,
  speedWords,
  steadiness,
  stoppedEarly,
} from "./speedText";

const HEADING = `px-1 ${EYEBROW}`;
const CARD = "rounded-xl bg-white/[0.03] px-4 py-3 inner-line";

const PHASE_WORDS: Record<SpeedPhase, string> = {
  prepare: "Finding the test server…",
  ping: "Measuring ping on a quiet line…",
  down1: "Downloading on 1 connection…",
  down6: "Downloading on 6 connections…",
  up: "Uploading on 4 connections…",
};
const ORDER: SpeedPhase[] = ["prepare", "ping", "down1", "down6", "up"];
const STEPS: Record<SpeedServer, { phase: SpeedPhase; label: string }[]> = {
  cloudflare: [
    { phase: "ping", label: "Idle ping" },
    { phase: "down1", label: "Download · 1" },
    { phase: "down6", label: "Download · 6" },
    { phase: "up", label: "Upload · 4" },
  ],
  // M-Lab's ndt7: one connection each way, no ping step.
  mlab: [
    { phase: "down1", label: "Download · 1" },
    { phase: "up", label: "Upload · 1" },
  ],
};
const SERVER_NAME: Record<SpeedServer, string> = { cloudflare: "Cloudflare", mlab: "M-Lab" };
const OTHER: Record<SpeedServer, SpeedServer> = { cloudflare: "mlab", mlab: "cloudflare" };
const ENDED = { stable: "steady for 3 s", time: "12 s limit", cap: "data limit" } as const;
/** A phase runs at most 12 s (run.rs). */
const PHASE_S = 12;
/** A finished test reads as "this test" for this long after it ends. */
const FRESH_S = 10 * 60;

type Shown = { result: SpeedResult; runId: number | null; label: string };

/**
 * PC Health → Network: the internet speed test, "Your connection" and the
 * test's history. Click only; one test at a time; refused while a game or a
 * bottleneck check runs (the backend says why, shown beside Start).
 */
export default function SpeedTest() {
  const [pre, setPre] = useState<SpeedPreflight | null>(null);
  const [preErr, setPreErr] = useState<string | null>(null);
  const [status, setStatus] = useState<SpeedStatus>({ state: "idle" });
  const [history, setHistory] = useState<SpeedHistory | null>(null);
  const [histErr, setHistErr] = useState<string | null>(null);
  const [startErr, setStartErr] = useState<string | null>(null);
  const [starting, setStarting] = useState(false);
  // Set once from the backend's suggestion (Light on metered), then the user's.
  const [mode, setMode] = useState<SpeedMode | null>(null);
  // The user's pick, shown at once; the backend remembers it (preflight with a server).
  const [pickedServer, setPickedServer] = useState<SpeedServer | null>(null);
  // M-Lab's one-time question is on show.
  const [asking, setAsking] = useState(false);
  const [selected, setSelected] = useState<number | null>(null);
  const [heardDone, setHeardDone] = useState(false);

  // Polls can overlap: only the newest answer counts.
  const preSeq = useRef(0);
  // With a server: the user just picked it, and the backend remembers it.
  const loadPre = useCallback((server?: SpeedServer) => {
    const seq = ++preSeq.current;
    speedApi
      .preflight(server)
      .then((p) => {
        if (seq !== preSeq.current) return;
        setPre(p);
        setPreErr(null);
      })
      .catch((e) => seq === preSeq.current && setPreErr(errorText(e)));
  }, []);
  const loadHistory = useCallback(() => {
    speedApi
      .history()
      .then((h) => {
        setHistory(h);
        setHistErr(null);
      })
      .catch((e) => setHistErr(errorText(e)));
  }, []);

  useEffect(() => {
    let alive = true;
    let heard = false;
    // An event that lands first is newer than this answer.
    speedApi
      .status()
      .then((s) => {
        if (alive && !heard) setStatus(s);
      })
      .catch(() => {});
    loadPre();
    loadHistory();
    const off = listen<SpeedStatus>(SPEED_PROGRESS_EVENT, (e) => {
      heard = true;
      setStatus(e.payload);
      if (e.payload.state === "done") {
        setHeardDone(true);
        setSelected(null);
        loadHistory();
      }
      if (e.payload.state !== "running") loadPre();
    });
    off.catch(() => {});
    return () => {
      alive = false;
      off.then((f) => f()).catch(() => {});
    };
  }, [loadPre, loadHistory]);

  useEffect(() => {
    if (pre && mode == null) setMode(pre.suggested);
  }, [pre, mode]);

  const running = status.state === "running";
  // A game, a bottleneck check or the cooldown can change while the page is
  // open: look again so the reason beside Start stays true. Every second
  // while the cooldown counts down, else every 5 s; skipped while hidden.
  const cooling = (pre?.cooldownS ?? 0) > 0;
  useEffect(() => {
    if (running) return;
    const t = window.setInterval(
      () => {
        if (!document.hidden) loadPre();
      },
      cooling ? 1000 : 5000,
    );
    const onShow = () => {
      if (!document.hidden) loadPre();
    };
    document.addEventListener("visibilitychange", onShow);
    return () => {
      window.clearInterval(t);
      document.removeEventListener("visibilitychange", onShow);
    };
  }, [running, cooling, loadPre]);

  const chosen: SpeedMode = mode ?? pre?.suggested ?? "standard";
  const server: SpeedServer = pickedServer ?? pre?.server ?? "cloudflare";
  const pickServer = (s: SpeedServer) => {
    setPickedServer(s);
    setAsking(false);
    setStartErr(null);
    loadPre(s);
  };
  // `agreed`: the user just answered M-Lab's question.
  const start = async (agreed = false) => {
    setStartErr(null);
    if (server === "mlab" && !pre?.mlabConsent && !agreed) {
      setAsking(true);
      return;
    }
    setAsking(false);
    setStarting(true);
    setSelected(null);
    try {
      await speedApi.start(chosen, server);
    } catch (e) {
      setStartErr(errorText(e));
      loadPre();
    } finally {
      setStarting(false);
    }
  };
  const agreeing = useRef(false);
  const agree = async () => {
    if (agreeing.current) return;
    agreeing.current = true;
    try {
      await speedApi.mlabConsent(true);
      setPre((p) => (p ? { ...p, mlabConsent: true } : p));
      await start(true);
    } catch (e) {
      setStartErr(errorText(e));
    } finally {
      agreeing.current = false;
    }
  };
  const stop = () => {
    speedApi.stop().catch((e) => setStartErr(errorText(e)));
  };

  const remove = useCallback(
    async (id: number) => {
      try {
        await speedApi.remove(id);
      } catch (e) {
        setHistErr(errorText(e));
      }
      setSelected((s) => (s === id ? null : s));
      setStatus((s) => (s.state === "done" && s.runId === id ? { state: "idle" } : s));
      loadHistory();
    },
    [loadHistory],
  );
  const select = useCallback((id: number) => {
    setSelected((s) => (s === id ? null : id));
    document.querySelector('[data-find="speed-test"]')?.scrollIntoView({ block: "start" });
  }, []);

  // The backend keeps the last finished test until the next run, so on opening
  // the tab it may be old, or deleted since (then History no longer has it;
  // one heard finishing here is kept even before History reloads).
  // It counts as "this test" only when it finished while the page was open or
  // a few minutes ago.
  const done =
    status.state === "done" && (heardDone || status.runId == null || !history || history.runs.some((r) => r.id === status.runId)) ? status : null;
  const doneFresh = done != null && (heardDone || Date.now() / 1000 - done.result.at < FRESH_S);

  // Which result the page shows: one picked in History, else the test just
  // finished, else the newest saved one.
  let shown: Shown | null = null;
  const picked = selected != null ? history?.runs.find((r) => r.id === selected) : undefined;
  if (picked) shown = { result: picked.result, runId: picked.id, label: `Test from ${formatRelative(picked.result.at).toLowerCase()}` };
  else if (done)
    shown = {
      result: done.result,
      runId: done.runId,
      label: doneFresh ? "This test" : `Last test, ${formatRelative(done.result.at).toLowerCase()}`,
    };
  else if (!running && history?.runs[0]) {
    const r = history.runs[0];
    shown = { result: r.result, runId: r.id, label: `Last test, ${formatRelative(r.result.at).toLowerCase()}` };
  }

  const whyNot = starting
    ? "Starting…"
    : preErr && (!pre || pre.server !== server)
      ? "Can't start until FX can check your connection. Reopen this tab to try again."
      : !pre || pre.server !== server
        ? "Checking your connection…"
        : pre.canStart
          ? null
          : (pre.whyNot ?? "Can't start right now. Try again in a moment.");
  const again = shown != null || (history?.runs.length ?? 0) > 0;
  // One server turned the test away (or cut it short): offer the other one.
  const turnedAway: SpeedServer | null =
    status.state === "stopped"
      ? status.refusedBy
      : doneFresh && done?.result.cutShort
        ? isMlab(done.result)
          ? "mlab"
          : "cloudflare"
        : null;
  const offer = turnedAway && turnedAway === server ? OTHER[turnedAway] : null;

  return (
    <>
      <section data-find="speed-test" className="grid scroll-mt-4 gap-3">
        <h2 className={HEADING}>Speed test</h2>
        <p className="-mt-1 px-1 text-small text-zinc-500">
          Optional. Measures your download and upload speed and how much ping rises while the line is busy, against Cloudflare's or M-Lab's test server (pick
          below). It runs only when you click Start, never on its own.
        </p>

        <TestDial status={status} shown={running ? null : shown} fresh={doneFresh && shown?.result === done?.result}>
          <div className="grid min-w-0 flex-1 gap-1.5">
            {status.state === "running" ? (
              <>
                <span className="text-body text-zinc-100" aria-live="polite">
                  {status.phase === "up" && status.server === "mlab" ? "Uploading on 1 connection…" : PHASE_WORDS[status.phase]}
                </span>
                <span
                  className="h-1 overflow-hidden rounded-full bg-white/[0.08]"
                  role="progressbar"
                  aria-label="Test progress"
                  aria-valuenow={Math.round(status.progress)}
                  aria-valuemin={0}
                  aria-valuemax={100}
                >
                  <span className="block h-full rounded-full transition-[width] duration-300" style={{ width: `${status.progress}%`, background: TONE.down.base }} />
                </span>
                <span className="font-mono text-cap text-zinc-400">
                  {bytes(status.bytesUsed)}
                  {status.bytesPlanned != null ? ` of up to ${bytes(status.bytesPlanned)}` : ""} used · {SERVER_NAME[status.server]}
                  {status.site ? ` ${status.site}` : ""}
                </span>
              </>
            ) : (
              <>
                <span className="text-body text-zinc-200">{modeLine(pre, chosen, server)}</span>
                {whyNot && <span className="text-small text-zinc-400">{whyNot}</span>}
              </>
            )}
          </div>
          {running ? (
            <button className="btn" onClick={stop}>
              <Square size={13} /> Stop
            </button>
          ) : (
            <button className="btn btn-primary" onClick={() => start()} disabled={whyNot != null}>
              {starting ? <Loader2 size={15} className="animate-spin" /> : again ? <RotateCcw size={15} /> : <Gauge size={15} />}
              {again ? "Run again" : "Start"}
            </button>
          )}
        </TestDial>

        {asking && !running && <MlabConsent onAgree={agree} onCancel={() => setAsking(false)} onError={setStartErr} />}
        {!running && pre && <ServerPicker server={server} onChange={pickServer} />}
        {!running && pre && pre.server === server && pre.modes.length > 1 && <ModePicker pre={pre} mode={chosen} onChange={setMode} />}
        {preErr && <LoadError what="the speed test" error={preErr} />}
        {startErr && (
          <p role="alert" className="px-1 text-body text-rose-300">
            {startErr}
          </p>
        )}
        {status.state === "stopped" && <p className="px-1 text-body text-amber-300">{status.why}</p>}
        {offer && !running && (
          <div className="px-1">
            <button className="btn !py-1 text-small" onClick={() => pickServer(offer)}>
              Use {SERVER_NAME[offer]} instead
            </button>
          </div>
        )}

        {status.state === "running" ? <Live live={status} /> : shown && <Results shown={shown} onDelete={remove} />}
      </section>

      <Connection />

      <History history={history} error={histErr} selected={picked ? selected : null} onSelect={select} onDelete={remove} />
    </>
  );
}

function modeLine(pre: SpeedPreflight | null, mode: SpeedMode, server: SpeedServer): string {
  // The modes' sizes are for pre.server; right after a pick they may be the other server's.
  const most = pre?.server === server ? pre.modes.find((m) => m.mode === mode)?.bytes : null;
  const name = `${SERVER_NAME[server]} · ${mode === "light" ? "Light" : "Standard"}`;
  return most ? `${name}: uses up to ${bytes(most)} of data. Takes under a minute.` : `${name}. Takes under a minute.`;
}

/** Which test server; the backend remembers the pick. */
function ServerPicker({
  server,
  onChange,
}: {
  server: SpeedServer;
  onChange: (s: SpeedServer) => void;
}) {
  const options: { s: SpeedServer; sub: string }[] = [
    {
      s: "cloudflare",
      sub: "One connection, then six at once, with ping. Measures the whole line.",
    },
    {
      s: "mlab",
      sub: "Open measurement project. One connection each way. Publishes each test's IP address and time.",
    },
  ];
  return (
    <div className="grid gap-1.5">
      <span className="px-1 text-small text-zinc-500">Test server</span>
      <div
        role="radiogroup"
        aria-label="Test server"
        className="grid grid-cols-2 gap-2"
      >
        {options.map(({ s, sub }) => {
          const on = s === server;
          return (
            <button
              key={s}
              role="radio"
              aria-checked={on}
              onClick={() => onChange(s)}
              className={`grid gap-0.5 rounded-xl px-4 py-2.5 text-left inner-line transition-colors ${on ? "bg-accent-400/10 ring-1 ring-accent-400/40" : "bg-white/[0.03] hover:bg-white/[0.05]"}`}
            >
              <span
                className={`text-body font-medium ${on ? "text-zinc-50" : "text-zinc-300"}`}
              >
                {SERVER_NAME[s]}
              </span>
              <span className="text-small text-zinc-400">{sub}</span>
            </button>
          );
        })}
      </div>
    </div>
  );
}

/** Asked once, before the first M-Lab test. */
function MlabConsent({
  onAgree,
  onCancel,
  onError,
}: {
  onAgree: () => void;
  onCancel: () => void;
  onError: (e: string) => void;
}) {
  const policy = () => {
    speedApi.mlabPrivacy().catch((e) => onError(errorText(e)));
  };
  return (
    <div
      role="group"
      aria-label="Before your first M-Lab test"
      className={`grid gap-2 ring-1 ring-amber-300/30 ${CARD}`}
    >
      <span className="text-body font-medium text-zinc-100">
        Before your first M-Lab test
      </span>
      <p className="text-small text-zinc-300">
        M-Lab is an open measurement project. It publishes every test it runs as
        open data that anyone can use, including your IP address and the time of
        the test, and keeps it indefinitely. FX sends M-Lab nothing beyond the
        test itself.
      </p>
      <p className="text-small text-zinc-400">
        If you'd rather not, pick Cloudflare.{" "}
        <button
          className="text-accent-300 underline underline-offset-2 hover:text-accent-200"
          onClick={policy}
        >
          Read M-Lab's privacy policy
        </button>
      </p>
      <div className="flex flex-wrap gap-2">
        <button className="btn btn-primary" onClick={onAgree}>
          Agree and start
        </button>
        <button className="btn" onClick={onCancel}>
          Cancel
        </button>
      </div>
    </div>
  );
}

/** The dial, fed from the live test or the result on show. */
function TestDial({ status, shown, fresh, children }: { status: SpeedStatus; shown: Shown | null; fresh: boolean; children: React.ReactNode }) {
  if (status.state === "running") {
    const up = status.phase === "up";
    const pinging = status.phase === "prepare" || status.phase === "ping";
    const ping = status.idleMs ?? recentMedian(status.idlePings);
    return (
      <Dial
        value={pinging ? 0 : status.mbps}
        scale={up ? 50 : 1000}
        tone={up ? "up" : "down"}
        big={pinging ? (ping != null ? String(Math.round(ping)) : "–") : mbps(status.mbps)}
        unit={pinging ? (status.server === "mlab" ? "" : "ms ping") : "Mbps"}
        label={
          pinging
            ? status.server === "mlab"
              ? "Finding the test server"
              : "Idle ping"
            : up
              ? status.server === "mlab"
                ? "Upload · 1 connection"
                : "Upload · 4 connections"
              : status.phase === "down1"
                ? "Download · 1 connection"
                : "Download · 6 connections"
        }
        state="Testing"
        stateTone="live"
        live
        footer={children}
      />
    );
  }
  const r = shown?.result;
  const down = r ? headline(r) : null;
  return (
    <Dial
      value={down ? down.mbps : 0}
      scale={1000}
      tone="down"
      big={down ? mbps(down.mbps) : "0"}
      unit={down?.atLeast ? "Mbps · at least" : "Mbps"}
      label={r ? (fresh ? (r.down6 ? "Download · whole line" : "Download · 1 connection") : "Last test · download") : "Download speed shows here"}
      state={status.state === "stopped" ? "Stopped" : fresh ? "Done" : "Ready"}
      stateTone={status.state === "stopped" ? "stopped" : fresh ? "done" : "ready"}
      live={false}
      footer={children}
    />
  );
}

function ModePicker({ pre, mode, onChange }: { pre: SpeedPreflight; mode: SpeedMode; onChange: (m: SpeedMode) => void }) {
  // Light first on a metered connection.
  const modes = [...pre.modes].sort((a, b) => (pre.metered ? (a.mode === "light" ? -1 : b.mode === "light" ? 1 : 0) : 0));
  return (
    <div className="grid gap-1.5">
      <span className="px-1 text-small text-zinc-500">Data</span>
      <div role="radiogroup" aria-label="How much data the test may use" className="grid grid-cols-2 gap-2">
        {modes.map((m) => {
          const on = m.mode === mode;
          return (
            <button
              key={m.mode}
              role="radio"
              aria-checked={on}
              onClick={() => onChange(m.mode)}
              className={`grid gap-0.5 rounded-xl px-4 py-2.5 text-left inner-line transition-colors ${on ? "bg-accent-400/10 ring-1 ring-accent-400/40" : "bg-white/[0.03] hover:bg-white/[0.05]"}`}
            >
              <span className={`text-body font-medium ${on ? "text-zinc-50" : "text-zinc-300"}`}>{m.mode === "light" ? "Light" : "Standard"}</span>
              <span className="text-small text-zinc-400">
                {m.mode === "light"
                  ? `About ${m.bytes != null ? bytes(m.bytes) : "a little"}. For metered or capped plans; fast lines read "at least".`
                  : m.bytes != null
                    ? `Up to ${bytes(m.bytes)}. The most accurate.`
                    : "About 10 s each way; the data depends on your speed. The most accurate."}
              </span>
            </button>
          );
        })}
      </div>
      {pre.metered && <p className="px-1 text-small text-zinc-400">Windows says this connection is metered, so Light comes first.</p>}
    </div>
  );
}

/** While a test runs: the phases, the samples so far, each connection and the busy-line ping. */
function Live({ live }: { live: SpeedLive }) {
  const at = ORDER.indexOf(live.phase);
  const pinging = live.phase === "prepare" || live.phase === "ping";
  const tone: Tone = live.phase === "up" ? "up" : "down";
  const lanesTop = Math.max(1, ...live.lanes);
  const busy = recentMedian(live.loadedPings);
  const mlab = live.server === "mlab";
  const steps = STEPS[live.server];
  const stepValue = (p: SpeedPhase): string | null => {
    if (p === "ping") return live.idleMs != null ? ms(live.idleMs) : null;
    if (p === "down1") return live.down1Mbps != null ? `${mbps(live.down1Mbps)} Mbps` : null;
    if (p === "down6") return live.down6Mbps != null ? `${mbps(live.down6Mbps)} Mbps` : null;
    return null;
  };
  return (
    <div className="grid gap-3">
      <ol
        className={`grid grid-cols-2 gap-2 ${steps.length > 2 ? "sm:grid-cols-4" : ""}`}
      >
        {steps.map((s) => {
          const i = ORDER.indexOf(s.phase);
          const state = i < at ? "done" : i === at ? "now" : "later";
          const v = state === "now" && s.phase !== "ping" ? `${mbps(live.mbps)} Mbps` : stepValue(s.phase);
          return (
            <li key={s.phase} className={`grid gap-0.5 ${CARD} ${state === "now" ? "ring-1 ring-accent-400/30" : ""}`}>
              <span className={`font-mono text-cap tracking-[0.06em] uppercase ${state === "later" ? "text-zinc-600" : "text-zinc-400"}`}>{s.label}</span>
              <span className={`text-body tabular-nums ${state === "later" ? "text-zinc-600" : "text-zinc-100"}`}>{state === "later" ? "Waiting" : (v ?? "…")}</span>
            </li>
          );
        })}
      </ol>
      <Graph
        samples={pinging ? [] : live.samples}
        pings={pinging ? live.idlePings : null}
        warmupS={live.warmupS}
        spanS={PHASE_S}
        tone={tone}
        band={null}
        live
        title={pinging ? (mlab ? "Finding the test server" : "Idle ping") : (steps.find((s) => s.phase === live.phase)?.label ?? "")}
        note={pinging ? (mlab ? "" : `${live.idlePings.length} pings`) : `${live.phaseS.toFixed(1)} s`}
      />
      {!pinging && (
        <div className="grid gap-3 sm:grid-cols-2">
          <div className={`grid content-start gap-2 ${CARD}`}>
            <span className={EYEBROW}>Connections · Mbps each</span>
            {live.lanes.map((l, i) => (
              <div key={i} className="flex items-center gap-3 text-small">
                <span className="w-4 text-zinc-500 tabular-nums">{i + 1}</span>
                <span className="h-1.5 flex-1 overflow-hidden rounded-full bg-white/[0.06]">
                  <span className="block h-full rounded-full transition-[width] duration-200" style={{ width: `${(l / lanesTop) * 100}%`, background: TONE[tone].base }} />
                </span>
                <span className="w-14 text-right text-zinc-300 tabular-nums">{mbps(l)}</span>
              </div>
            ))}
          </div>
          <div className={`grid content-start gap-1 ${CARD}`}>
            <span className={EYEBROW}>{mlab ? "Round trip while the line is busy" : "Ping while the line is busy"}</span>
            <span className="text-lead text-zinc-100 tabular-nums">{busy != null ? loadedMs(busy) : mlab && live.phase === "up" ? "–" : "Measuring…"}</span>
            <span className="text-small text-zinc-400">
              {mlab
                ? live.phase === "up"
                  ? "M-Lab measures it during the download only."
                  : "Measured by M-Lab's server during the download."
                : live.idleMs != null
                  ? `${ms(live.idleMs)} when the line was quiet.`
                  : "Compared with the quiet line once both are in."}
            </span>
          </div>
        </div>
      )}
    </div>
  );
}

/** A finished test: headline numbers, plain verdicts, the graph and the raw numbers. */
function Results({ shown, onDelete }: { shown: Shown; onDelete: (id: number) => void }) {
  const r = shown.result;
  const lag = lagVerdict(r);
  const link = linkVerdict(r);
  const down = headline(r);
  const busy = down.loaded ?? null;
  const other = otherVerdict(down);
  const lagCard = r.lagDown == null || !busy ? "–" : busy.p50 >= PING_FLOOR_MS ? "3 s or more" : `+${Math.max(0, Math.round(r.lagDown))} ms`;
  return (
    <div className="grid gap-3">
      <div className="flex flex-wrap items-baseline justify-between gap-x-3 px-1">
        <span className={EYEBROW}>Results</span>
        <span className="text-small text-zinc-500">
          {shown.label} · {r.server} · {LINK_WORD[r.link]} · {r.mode === "light" ? "Light" : "Standard"}
        </span>
      </div>
      <div className="grid grid-cols-2 gap-2 lg:grid-cols-4">
        <Stat
          label="Download"
          value={speedWords(down)}
          sub={`${mbs(down.mbps)} MB/s · ${r.down6 ? steadiness(down) : isMlab(r) ? `${steadiness(down)} · 1 connection` : "1 connection only"}`}
        />
        {r.up ? (
          <Stat label="Upload" value={speedWords(r.up)} sub={`${mbs(r.up.mbps)} MB/s · ${steadiness(r.up)}`} />
        ) : (
          <Stat label="Upload" value="–" sub="Not measured: the test stopped early" />
        )}
        {r.idle ? (
          <Stat label="Ping, quiet line" value={ms(r.idle.p50)} sub={`Jitter ${ms(r.idle.jitter)}`} />
        ) : (
          <Stat label="Ping, lowest" value={r.minRttMs != null ? ms(r.minRttMs) : "–"} sub="The lowest round trip M-Lab's server saw" />
        )}
        <Stat
          label="Busy-line lag"
          value={lagCard}
          sub={busy ? `${loadedMs(busy.p50)} while downloading` : "Not measured"}
          warn={r.sqmHint}
        />
      </div>

      <ul className={`grid gap-1.5 text-body text-zinc-200 ${CARD}`}>
        {r.cutShort && <li className="text-amber-200">{r.cutShort}</li>}
        <li>
          A 60 GB game: {downloadTime(60, down.mbps)}
          {down.atLeast || stoppedEarly(r) ? " or less" : ""}.
        </li>
        <li>{connectionsVerdict(r)}</li>
        {lag && <li>{lag}</li>}
        {r.sqmHint && (
          <li className="text-amber-200">
            A router setting called SQM or Smart Queue (sometimes under QoS) usually fixes this. Look for it in your router's settings page; it may cost a little top speed.
          </li>
        )}
        <li className="text-small text-zinc-400">Ping is to the test server, not your game's server. Packet loss isn't measured.</li>
      </ul>

      <div className="grid gap-2 sm:grid-cols-3">
        {link && <Fact title="Your link" head={link.head} sub={link.sub} />}
        <Fact title="Other traffic" head={other.head} sub={other.sub} />
        <Fact
          title="Data used"
          head={`${bytes(r.bytesTotal)} in ${Math.round(r.secondsTotal)} s`}
          sub={
            isMlab(r)
              ? `Server: M-Lab${r.site ? `, site ${r.site}` : ""}. M-Lab publishes your IP address and the test time; FX keeps only the site code.`
              : `Server: ${r.server}${r.site ? `, site ${r.site}` : ""}. FX keeps the site code, not your address.`
          }
        />
      </div>

      <PhaseGraph r={r} />
      <Details r={r} />

      <div className="flex flex-wrap items-center gap-x-3 gap-y-2 px-1">
        {shown.runId != null ? (
          <>
            <SaveButton id={shown.runId} label="Save results (JSON)" />
            <DeleteButton label="Delete this result" onDelete={() => onDelete(shown.runId as number)} />
          </>
        ) : (
          <span className="text-small text-zinc-400">This result couldn't be added to History, so it can't be saved to a file or deleted. It goes away when you leave.</span>
        )}
      </div>
    </div>
  );
}

function Stat({ label, value, sub, warn }: { label: string; value: string; sub: string; warn?: boolean }) {
  return (
    <div className={`grid content-start gap-0.5 ${CARD}`}>
      <span className="font-mono text-cap tracking-[0.06em] text-zinc-400 uppercase">{label}</span>
      <span className={`font-hero text-[26px] leading-tight tabular-nums ${warn ? "text-amber-200" : "text-zinc-50"}`}>{value}</span>
      <span className="text-small text-zinc-400">{sub}</span>
    </div>
  );
}

function Fact({ title, head, sub }: { title: string; head: string; sub: string }) {
  return (
    <div className={`grid content-start gap-0.5 ${CARD}`}>
      <span className="font-mono text-cap tracking-[0.06em] text-zinc-400 uppercase">{title}</span>
      <span className="text-body text-zinc-100">{head}</span>
      <span className="text-small text-zinc-400">{sub}</span>
    </div>
  );
}

type PhaseKey = "down1" | "down6" | "up";
const PHASES: { key: PhaseKey; label: string; tone: Tone }[] = [
  { key: "down1", label: "Download · 1", tone: "down" },
  { key: "down6", label: "Download · 6", tone: "down" },
  { key: "up", label: "Upload · 4", tone: "up" },
];
const MLAB_PHASES: typeof PHASES = [
  { key: "down1", label: "Download · 1", tone: "down" },
  { key: "up", label: "Upload · 1", tone: "up" },
];

/** The parts this result's server measures. */
function phasesOf(r: SpeedResult): typeof PHASES {
  return isMlab(r) ? MLAB_PHASES : PHASES;
}

function PhaseGraph({ r }: { r: SpeedResult }) {
  const [phase, setPhase] = useState<PhaseKey>("down6");
  const have = phasesOf(r).filter((x) => r[x.key]);
  const p = have.find((x) => x.key === phase) ?? have.find((x) => x.key === "down6") ?? have[0];
  const t: Throughput = r[p.key] ?? r.down1;
  const span = Math.max(1, Math.ceil(t.samples.length / 10));
  return (
    <div className="grid gap-2">
      <div className="flex flex-wrap gap-1 px-1" role="group" aria-label="Which part of the test to graph">
        {have.map((x) => (
          <button
            key={x.key}
            aria-pressed={x.key === p.key}
            onClick={() => setPhase(x.key)}
            className={`rounded-md px-3 py-1 text-small transition-colors ${x.key === p.key ? "bg-white/[0.08] text-zinc-100" : "text-zinc-500 hover:bg-white/[0.04] hover:text-zinc-300"}`}
          >
            {x.label}
          </button>
        ))}
      </div>
      <Graph
        samples={t.samples}
        warmupS={t.warmupS}
        spanS={span}
        tone={p.tone}
        band={t.steady ? { mid: t.mbps, fromS: t.fromS, toS: t.toS, label: "Steady · within 5%" } : null}
        live={false}
        title={`${p.label} · ${speedWords(t)}`}
        note={`${steadiness(t)} · counted ${t.fromS.toFixed(1)}–${t.toS.toFixed(1)} s`}
      />
    </div>
  );
}

/** Every number behind the verdicts. */
function Details({ r }: { r: SpeedResult }) {
  const [open, setOpen] = useState(false);
  const facts: [string, string][] = [
    ["Mode", r.mode === "light" ? "Light" : "Standard"],
    ["Server", `${r.server}${r.site ? `, site ${r.site}` : ""}`],
    ["Name lookup (DNS)", r.dnsMs != null ? ms(r.dnsMs) : "Not measured"],
    ["Connecting", r.connectMs != null ? ms(r.connectMs) : "Not measured"],
    ...(r.minRttMs != null ? [["Lowest round trip", ms(r.minRttMs)] as [string, string]] : []),
    ["Link", `${LINK_WORD[r.link]}${r.linkMbps ? ` at ${linkSpeed(r.linkMbps)}` : ""}`],
  ];
  if (r.wifiSignal != null) facts.push(["Wi-Fi signal", `${r.wifiSignal} dBm`]);
  facts.push(["Total", `${bytes(r.bytesTotal)} (${r.bytesTotal.toLocaleString("en-US")} bytes) in ${r.secondsTotal.toFixed(1)} s`]);
  facts.push(["Not measured", "Packet loss"]);
  return (
    <section className="px-1">
      <Disclosure open={open} onToggle={() => setOpen(!open)} title="Details and raw numbers" />
      <Collapse open={open} className="grid gap-3 pt-2">
        <div className={`overflow-x-auto ${CARD}`}>
          <table className="w-full text-left text-small tabular-nums">
            <thead className="text-zinc-500">
              <tr>
                <th className="py-1 pr-4 font-normal">Part</th>
                <th className="py-1 pr-4 font-normal">Result</th>
                <th className="py-1 pr-4 font-normal">MB/s</th>
                <th className="py-1 pr-4 font-normal">p10 / p50 / p90</th>
                <th className="py-1 pr-4 font-normal">Data</th>
                <th className="py-1 pr-4 font-normal">Time</th>
                <th className="py-1 pr-4 font-normal">Counted</th>
                <th className="py-1 font-normal">Ended by</th>
              </tr>
            </thead>
            <tbody className="text-zinc-200 select-text">
              {phasesOf(r).map((p) => {
                const t = r[p.key];
                if (!t)
                  return (
                    <tr key={p.key} className="border-t border-white/[0.05]">
                      <td className="py-1 pr-4 whitespace-nowrap text-zinc-400">{p.label}</td>
                      <td colSpan={7} className="py-1 text-zinc-500">
                        Not measured: the test stopped early
                      </td>
                    </tr>
                  );
                return (
                  <tr key={p.key} className="border-t border-white/[0.05]">
                    <td className="py-1 pr-4 whitespace-nowrap text-zinc-400">
                      {p.label} ({t.conns})
                    </td>
                    <td className="py-1 pr-4 whitespace-nowrap">
                      {speedWords(t)}, {steadiness(t)}
                    </td>
                    <td className="py-1 pr-4">{mbs(t.mbps)}</td>
                    <td className="py-1 pr-4 whitespace-nowrap">
                      {mbps(t.p10)} / {mbps(t.p50)} / {mbps(t.p90)}
                    </td>
                    <td className="py-1 pr-4 whitespace-nowrap">{t.bytes.toLocaleString("en-US")} bytes</td>
                    <td className="py-1 pr-4">{t.seconds.toFixed(1)} s</td>
                    <td className="py-1 pr-4 whitespace-nowrap">
                      {t.fromS.toFixed(1)}–{t.toS.toFixed(1)} s
                    </td>
                    <td className="py-1 whitespace-nowrap">{ENDED[t.ended]}</td>
                  </tr>
                );
              })}
            </tbody>
          </table>
          <p className="pt-2 text-small text-zinc-500">
            Counted: seconds into each part; the first {r.down1.warmupS} s are warm-up and not counted. Data includes the warm-up. MB/s is Mbps divided by 8.
          </p>
        </div>

        <div className={`overflow-x-auto ${CARD}`}>
          <table className="w-full text-left text-small tabular-nums">
            <thead className="text-zinc-500">
              <tr>
                <th className="py-1 pr-4 font-normal">Ping</th>
                {["min", "p50", "p90", "p95", "p99", "max", "jitter", "pings"].map((h) => (
                  <th key={h} className="py-1 pr-4 font-normal">
                    {h}
                  </th>
                ))}
              </tr>
            </thead>
            <tbody className="text-zinc-200 select-text">
              {pingRows(r).map(([label, s, loaded]) => {
                const f = loaded ? loadedMs : ms;
                return (
                  <tr key={label} className="border-t border-white/[0.05]">
                    <td className="py-1 pr-4 whitespace-nowrap text-zinc-400">{label}</td>
                    {[s.min, s.p50, s.p90, s.p95, s.p99, s.max].map((v, i) => (
                      <td key={i} className="py-1 pr-4 whitespace-nowrap">
                        {f(v)}
                      </td>
                    ))}
                    <td className="py-1 pr-4 whitespace-nowrap">{ms(s.jitter)}</td>
                    <td className="py-1 pr-4">{s.n}</td>
                  </tr>
                );
              })}
            </tbody>
          </table>
          <p className="pt-2 text-small text-zinc-500">
            {isMlab(r)
              ? "Round trips measured by M-Lab's server on the test connection during the download. M-Lab has no separate ping step."
              : `Times to Cloudflare's server, with its own processing time taken off. A ping that got no answer within 3 s counts as "3 s or more".`}
          </p>
        </div>

        <div className={`grid gap-2 ${CARD}`}>
          <span className={EYEBROW}>Each second, Mbps</span>
          {phasesOf(r).map((p) => {
            const t = r[p.key];
            if (!t) return null;
            return (
              <div key={p.key} className="grid gap-0.5 text-small">
                <span className="text-zinc-400">
                  {p.label}
                  {t.perConn.length > 1 ? ` · each connection ${t.perConn.map(mbps).join(", ")}` : ""}
                </span>
                <span className="text-zinc-200 tabular-nums select-text">{t.perSecond.map(mbps).join(", ") || "None"}</span>
              </div>
            );
          })}
        </div>

        <dl className={`grid grid-cols-[auto_1fr] gap-x-6 gap-y-1.5 text-body ${CARD}`}>
          {facts.map(([k, v]) => (
            <div key={k} className="contents">
              <dt className="text-zinc-500">{k}</dt>
              <dd className="text-zinc-200 select-text">{v}</dd>
            </div>
          ))}
        </dl>
      </Collapse>
    </section>
  );
}

function SaveButton({ id, label }: { id?: number; label: string }) {
  const [busy, setBusy] = useState(false);
  const [msg, setMsg] = useState<{ text: string; bad: boolean } | null>(null);
  const save = async () => {
    setBusy(true);
    setMsg(null);
    try {
      const name = await speedApi.exportJson(id);
      setMsg(name ? { text: `Saved as ${name}.`, bad: false } : { text: "Cancelled. Nothing was saved.", bad: false });
    } catch (e) {
      setMsg({ text: `Couldn't save: ${errorText(e)}`, bad: true });
    } finally {
      setBusy(false);
    }
  };
  return (
    <>
      <button className="btn !py-1 text-small" onClick={save} disabled={busy}>
        {busy ? <Loader2 size={13} className="animate-spin" /> : <FileDown size={13} />} {busy ? "Choose where to save…" : label}
      </button>
      {msg && (
        <span role={msg.bad ? "alert" : "status"} className={`text-small ${msg.bad ? "text-rose-300" : "text-zinc-400"}`}>
          {msg.text}
        </span>
      )}
    </>
  );
}

function DeleteButton({ label, onDelete }: { label: string; onDelete: () => void }) {
  const [sure, setSure] = useState(false);
  return (
    <button className="btn !py-1 text-small" onClick={sure ? onDelete : () => setSure(true)} onBlur={() => setSure(false)}>
      <Trash2 size={13} /> {sure ? "Click again to delete" : label}
    </button>
  );
}

/** Past tests, newest first, with patterns found in them. Memo: the live test re-renders its parent 10 times a second. */
const History = memo(function History({
  history,
  error,
  selected,
  onSelect,
  onDelete,
}: {
  history: SpeedHistory | null;
  error: string | null;
  selected: number | null;
  onSelect: (id: number) => void;
  onDelete: (id: number) => void;
}) {
  const runs = history?.runs ?? [];
  const cable = runs.find((r) => r.result.link === "cable");
  const wifi = runs.find((r) => r.result.link === "wifi");
  const top = Math.max(1, ...runs.map((r) => headline(r.result).mbps));
  return (
    <section data-find="speed-history" className="grid gap-3">
      <h2 className={HEADING}>Speed test history</h2>
      {error && <LoadError what="past speed tests" error={error} />}
      {history && runs.length === 0 && <p className="px-1 text-body text-zinc-400">No tests yet. Each test you run is kept here so you can compare.</p>}
      {history?.patterns.map((p) => (
        <div key={p.kind} className={`flex items-start gap-3 text-body text-zinc-200 ${CARD}`}>
          <Chip tone="warn">Pattern</Chip>
          <span>{p.text}</span>
        </div>
      ))}
      {cable && wifi && (
        <p className="px-1 text-body text-zinc-300">
          Latest on cable: {speedWords(headline(cable.result))} down. Latest on Wi-Fi: {speedWords(headline(wifi.result))} down.
        </p>
      )}
      {runs.length > 0 && (
        <ul className="grid gap-1.5">
          {runs.map(({ id, result: r }) => (
            <li key={id} className="flex items-center gap-2">
              <button
                aria-pressed={selected === id}
                onClick={() => onSelect(id)}
                className={`grid flex-1 grid-cols-[minmax(5.5rem,auto)_6.5rem_1fr] items-center gap-x-3 gap-y-1 rounded-xl px-4 py-2 text-left text-small inner-line sm:grid-cols-[6.5rem_6.5rem_1fr_5.5rem_4.5rem_5.5rem] ${
                  selected === id ? "bg-accent-400/10" : "bg-white/[0.03] hover:bg-white/[0.05]"
                }`}
              >
                <span className="text-zinc-200">{formatRelative(r.at)}</span>
                <span className="text-zinc-400">
                  {LINK_WORD[r.link]}
                  {isMlab(r) ? " · M-Lab" : ""}
                </span>
                <span className="flex items-center gap-2">
                  <span className="hidden h-1.5 flex-1 overflow-hidden rounded-full bg-white/[0.06] sm:block">
                    <span className="block h-full rounded-full" style={{ width: `${(headline(r).mbps / top) * 100}%`, background: TONE.down.base }} />
                  </span>
                  <span className="text-zinc-100 tabular-nums">
                    {headline(r).atLeast || stoppedEarly(r) ? "≥ " : ""}
                    {mbps(headline(r).mbps)} down
                  </span>
                </span>
                <span className="hidden text-zinc-300 tabular-nums sm:block">
                  {r.up ? `${r.up.atLeast ? "≥ " : ""}${mbps(r.up.mbps)} up` : "– up"}
                </span>
                <span className="hidden text-zinc-300 tabular-nums sm:block">{r.idle ? ms(r.idle.p50) : r.minRttMs != null ? ms(r.minRttMs) : "–"}</span>
                <span className={`hidden tabular-nums sm:block ${r.sqmHint ? "text-amber-300" : "text-zinc-400"}`}>
                  {(headline(r).loaded?.p50 ?? 0) >= PING_FLOOR_MS ? "lag 3 s+" : r.lagDown != null ? `lag +${Math.max(0, Math.round(r.lagDown))}` : ""}
                </span>
              </button>
              <DeleteButton label="Delete" onDelete={() => onDelete(id)} />
            </li>
          ))}
        </ul>
      )}
      {history && (
        <div className="flex flex-wrap items-center gap-x-3 gap-y-2 px-1">
          <span className="text-small text-zinc-500">
            FX keeps the newest {history.keep} results on this PC: the numbers, the link kind and the server's site code. Never your address or provider.
          </span>
          {runs.length > 0 && <SaveButton label="Save all (JSON)" />}
        </div>
      )}
    </section>
  );
});
