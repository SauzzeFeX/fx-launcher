import { useCallback, useEffect, useState } from "react";
import { listen } from "@tauri-apps/api/event";
import { Gauge, Loader2, Square, Trash2 } from "lucide-react";
import { errorText, type HealthCheck } from "../../lib/api";
import { formatRelative } from "../../lib/format";
import { Collapse, Disclosure, LoadError, Section } from "../../components/ui";
import { PCSPEED_EVENT, pcspeedApi, type DriveClass, type PcSpeedPast, type PcSpeedPreflight, type PcSpeedRun, type PcSpeedStatus } from "../../lib/pcspeedApi";

const CLASS: Record<DriveClass, string> = {
  nvme: "NVMe",
  "sata-ssd": "SATA SSD",
  hdd: "hard drive",
  usb: "USB drive",
  unknown: "drive",
};

function speed(mbs: number): string {
  if (mbs >= 1000) return `${(mbs / 1000).toFixed(1)} GB/s`;
  if (mbs >= 10) return `${Math.round(mbs)} MB/s`;
  return `${mbs.toFixed(1)} MB/s`;
}

function minutes(seconds: number): string {
  const m = Math.max(1, Math.ceil(seconds / 60));
  return m === 1 ? "about a minute" : `about ${m} minutes`;
}

/**
 * PC health > Speed check: is this PC as fast as its own parts should be?
 * Optional and click-only. `card` renders a finding the same way as the
 * checks above it.
 */
export default function PcSpeed({ card }: { card: (c: HealthCheck, i: number) => React.ReactNode }) {
  const [pre, setPre] = useState<PcSpeedPreflight | null>(null);
  const [preErr, setPreErr] = useState<string | null>(null);
  const [status, setStatus] = useState<PcSpeedStatus>({ state: "idle" });
  const [history, setHistory] = useState<PcSpeedPast[] | null>(null);
  const [histErr, setHistErr] = useState<string | null>(null);
  const [startErr, setStartErr] = useState<string | null>(null);
  const [starting, setStarting] = useState(false);

  const loadPre = useCallback(() => {
    pcspeedApi
      .preflight()
      .then((p) => {
        setPre(p);
        setPreErr(null);
      })
      .catch((e) => setPreErr(errorText(e)));
  }, []);
  const loadHistory = useCallback(() => {
    pcspeedApi
      .history()
      .then((h) => {
        setHistory(h);
        setHistErr(null);
      })
      .catch((e) => setHistErr(errorText(e)));
  }, []);

  useEffect(() => {
    let alive = true;
    pcspeedApi
      .status()
      .then((s) => alive && setStatus(s))
      .catch(() => {});
    loadPre();
    loadHistory();
    const off = listen<PcSpeedStatus>(PCSPEED_EVENT, (e) => {
      setStatus(e.payload);
      if (e.payload.state === "done") loadHistory();
      if (e.payload.state !== "running") loadPre();
    });
    return () => {
      alive = false;
      off.then((f) => f());
    };
  }, [loadPre, loadHistory]);

  const running = status.state === "running";
  // A game or a bottleneck check can start or end while the page is open:
  // look again every few seconds so the button's reason stays true. Preflight
  // only reads (it writes nothing), so this is cheap; skipped while hidden.
  useEffect(() => {
    if (running) return;
    const t = window.setInterval(() => {
      if (!document.hidden) loadPre();
    }, 5000);
    return () => window.clearInterval(t);
  }, [running, loadPre]);

  const start = async () => {
    setStartErr(null);
    setStarting(true);
    try {
      await pcspeedApi.start();
    } catch (e) {
      setStartErr(errorText(e));
      loadPre();
    } finally {
      setStarting(false);
    }
  };

  const remove = async (id: number) => {
    try {
      await pcspeedApi.remove(id);
    } catch (e) {
      setHistErr(errorText(e));
    }
    loadHistory();
  };

  const latest = history?.[0] ?? null;
  const disabledWhy = starting ? "Starting…" : !pre ? (preErr ? null : "Checking which drives it can test…") : pre.blocked;

  return (
    <Section title="Speed check" find="pc-speed">
      <p className="-mt-1 text-small text-zinc-500">
        Optional. Measures whether your graphics card link, memory, drives and processor are as fast as their own parts should be, and compares the processor with its own
        past checks. Nothing on the PC is changed. You don't need to run it.
      </p>

      <div className="grid gap-3 rounded-xl bg-white/[0.03] px-4 py-3 inner-line">
        {running ? (
          <Progress status={status} />
        ) : (
          <>
            {pre && (
              <div className="grid gap-1 text-body">
                <span className="text-zinc-200">
                  Takes {minutes(pre.seconds)}. {pre.text}
                </span>
                <span className="text-zinc-400">
                  {pre.drives.length > 0
                    ? `Drives it tests: ${pre.drives.map((d) => `${d.drive} (${CLASS[d.class]})`).join(", ")}. It writes only its own test file, which deletes itself, never game files.`
                    : "No drive can be tested right now, so it checks the rest."}
                </span>
                {pre.skipped.map((s) => (
                  <span key={s.drive} className="text-small text-zinc-500">
                    {s.why}
                  </span>
                ))}
                <span className="text-small text-zinc-500">Close games and big downloads first for numbers you can trust.</span>
              </div>
            )}
            {preErr && <LoadError what="the speed check" error={preErr} />}
            <div className="flex flex-wrap items-center gap-x-4 gap-y-2">
              <button className="btn" onClick={start} disabled={starting || disabledWhy != null || !pre}>
                {starting ? <Loader2 size={15} className="animate-spin" /> : <Gauge size={15} />}
                {latest ? "Run the speed check again" : "Run the speed check"}
              </button>
              {disabledWhy && <span className="text-body text-zinc-400">{disabledWhy}</span>}
              {preErr && !pre && <span className="text-body text-zinc-400">Can't start until FX knows which drives it can test. Reopen this tab to try again.</span>}
            </div>
            {startErr && (
              <p role="alert" className="text-body text-rose-300">
                {startErr}
              </p>
            )}
            {status.state === "stopped" && <p className="text-body text-amber-300">{status.why}</p>}
          </>
        )}
      </div>

      {histErr && <LoadError what="past speed checks" error={histErr} />}
      {latest && (
        <div className="grid gap-2">
          <span className="px-1 text-small text-zinc-500">
            Last check {formatRelative(latest.at).toLowerCase()}
            {latest.run.power === "battery" ? ", on battery" : ""}
          </span>
          {latest.findings.map((c, i) => card(c, i))}
          <Details run={latest.run} />
          <DeleteButton label="Delete this check" onDelete={() => remove(latest.id)} />
        </div>
      )}
      {history && history.length > 1 && <Past runs={history.slice(1)} card={card} onDelete={remove} />}
    </Section>
  );
}

function Progress({ status }: { status: Extract<PcSpeedStatus, { state: "running" }> }) {
  return (
    <div className="grid gap-3">
      <ol className="grid gap-1.5 text-body">
        {status.steps.map((s, i) => (
          <li key={s} className="flex items-center gap-3">
            <span className={`w-36 shrink-0 ${i === status.step ? "text-zinc-100" : i < status.step ? "text-zinc-500" : "text-zinc-600"}`}>{s}</span>
            <span className="h-1.5 flex-1 overflow-hidden rounded-full bg-white/[0.06]">
              <span
                className="block h-full rounded-full bg-accent2-400 transition-[width] duration-300"
                style={{ width: `${i < status.step ? 100 : i === status.step ? Math.round(status.part * 100) : 0}%` }}
              />
            </span>
          </li>
        ))}
      </ol>
      <div className="flex flex-wrap items-center gap-x-4 gap-y-2">
        <button className="btn" onClick={() => pcspeedApi.stop().catch(() => {})}>
          <Square size={13} /> Stop
        </button>
        <span className="text-body text-zinc-400" aria-live="polite">
          {status.label}
        </span>
      </div>
    </div>
  );
}

/** The raw numbers behind the findings. */
function Details({ run }: { run: PcSpeedRun }) {
  const [open, setOpen] = useState(false);
  const rows: { label: string; value: string }[] = [];
  for (const g of run.gpu) {
    const gen = g.speed > 0 ? `, PCIe ${g.speed}.0 now (up to ${g.maxSpeed}.0)` : "";
    rows.push({ label: "Graphics link", value: `${g.name}: x${g.width} of x${g.maxWidth}${gen}` });
  }
  if (run.mem) {
    const m = run.mem;
    const expect = m.expectedGbs > 0 ? ` of about ${m.expectedGbs.toFixed(1)} GB/s expected` : "";
    rows.push({
      label: "Memory",
      value: `${m.gbs.toFixed(1)} GB/s measured${expect} (${m.sticks} ${m.sticks === 1 ? "stick" : "sticks"}${m.mts ? ` at ${m.mts} MT/s` : ""}, ${m.channels} ${m.channels === 1 ? "channel" : "channels"})`,
    });
  }
  for (const d of run.disks) {
    rows.push({
      label: `Drive ${d.drive}`,
      value: `${CLASS[d.class]}: reads ${speed(d.readMbs)}, small random reads ${speed(d.randomMbs)}, writes ${speed(d.writeMbs)} (${Math.round(d.writtenMb)} MB written)`,
    });
  }
  if (run.cpu) {
    const c = run.cpu;
    const tail = c.series.slice(-Math.max(1, Math.min(10, Math.ceil(c.series.length / 3))));
    const end = tail.length > 0 ? `, ${Math.round(tail.reduce((a, b) => a + b, 0) / tail.length)} at the end` : "";
    const perf = c.perf.filter((p): p is number => p != null);
    rows.push({ label: "Processor", value: `${c.threads} threads. One core ${Math.round(c.single)}, all cores ${Math.round(c.burst)} at first${end} (million steps a second)` });
    if (perf.length > 0) rows.push({ label: "Processor speed", value: `Windows reported ${Math.round(Math.min(...perf))}% to ${Math.round(Math.max(...perf))}% of its rated speed` });
  }
  rows.push({ label: "Power", value: run.power === "ac" ? "Plugged in" : run.power === "battery" ? "On battery" : "Unknown" });
  for (const s of run.skipped) rows.push({ label: `Drive ${s.drive}`, value: s.why });
  for (const n of run.notes) rows.push({ label: "Not measured", value: n });

  return (
    <section className="px-1">
      <Disclosure open={open} onToggle={() => setOpen(!open)} title="Details" />
      <Collapse open={open} className="grid gap-2 pt-2">
        <div className="grid grid-cols-[auto_1fr] gap-x-6 gap-y-1.5 rounded-xl bg-white/[0.03] px-4 py-3 text-body inner-line">
          {rows.map((r, i) => (
            <div key={i} className="contents">
              <span className="text-zinc-500">{r.label}</span>
              <span className="text-zinc-200 select-text">{r.value}</span>
            </div>
          ))}
        </div>
        <p className="text-small text-zinc-500">
          The limits used to judge these numbers are first guesses and will be tuned. Drives are read one request at a time, so they show less than the maker's figures.
          Processor numbers only compare with this PC's own checks.
        </p>
      </Collapse>
    </section>
  );
}

function Past({ runs, card, onDelete }: { runs: PcSpeedPast[]; card: (c: HealthCheck, i: number) => React.ReactNode; onDelete: (id: number) => void }) {
  const [open, setOpen] = useState(false);
  const [shown, setShown] = useState<number | null>(null);
  return (
    <section>
      <Disclosure open={open} onToggle={() => setOpen(!open)} title="Earlier checks" count={runs.length} />
      <Collapse open={open} className="grid gap-2 pt-2">
        {runs.map((r) => {
          const need = r.findings.filter((f) => f.status === "warn" || f.status === "critical").length;
          return (
            <div key={r.id} className="grid gap-2">
              <button
                className="flex items-baseline justify-between gap-3 rounded-xl bg-white/[0.03] px-4 py-2.5 text-left text-body inner-line"
                aria-expanded={shown === r.id}
                onClick={() => setShown(shown === r.id ? null : r.id)}
              >
                <span className="text-zinc-200">
                  {formatRelative(r.at)}
                  {r.run.power === "battery" ? ", on battery" : ""}
                </span>
                <span className="text-small text-zinc-400">{need === 0 ? "Nothing to fix" : `${need} to look at`}</span>
              </button>
              {shown === r.id && (
                <div className="grid gap-2 pl-3">
                  {r.findings.map((c, i) => card(c, i))}
                  <Details run={r.run} />
                  <DeleteButton label="Delete this check" onDelete={() => onDelete(r.id)} />
                </div>
              )}
            </div>
          );
        })}
      </Collapse>
    </section>
  );
}

function DeleteButton({ label, onDelete }: { label: string; onDelete: () => void }) {
  const [sure, setSure] = useState(false);
  return (
    <div className="px-1">
      <button className="btn !py-1 text-small" onClick={sure ? onDelete : () => setSure(true)} onBlur={() => setSure(false)}>
        <Trash2 size={13} /> {sure ? "Click again to delete" : label}
      </button>
    </div>
  );
}
