import { useEffect, useLayoutEffect, useMemo, useRef, useState } from "react";
import { listen } from "@tauri-apps/api/event";
import { motion } from "motion/react";
import { ChevronRight, Loader2, Map as MapIcon, Square } from "lucide-react";
import { Select } from "../../components/ui";
import { errorText } from "../../lib/api";
import { useMotionOn } from "../../lib/motionOn";
import {
  SPACE_SCAN_EVENT,
  sizeText,
  spaceApi,
  type SpaceBlock,
  type SpaceCat,
  type SpaceDrive,
  type SpaceMapView,
  type SpaceScan,
} from "../../lib/spaceApi";

/**
 * "What's using space": a map of one drive, from folder listings only.
 * Backend: src-tauri/src/modules/space/map.rs. Nothing scans until the
 * button is pressed; the map lives in FX's memory only.
 */

const CATS: Record<SpaceCat, { label: string; fill: string; shell: string }> = {
  games: {
    label: "Games",
    fill: "bg-violet-500/55",
    shell: "bg-violet-500/20",
  },
  launchers: {
    label: "Game launchers",
    fill: "bg-indigo-400/50",
    shell: "bg-indigo-400/20",
  },
  apps: { label: "Apps", fill: "bg-sky-500/45", shell: "bg-sky-500/20" },
  yours: {
    label: "Your files",
    fill: "bg-emerald-500/45",
    shell: "bg-emerald-500/20",
  },
  videos: { label: "Videos", fill: "bg-teal-400/45", shell: "bg-teal-400/20" },
  cleanable: {
    label: "Can be cleaned",
    fill: "bg-amber-400/55",
    shell: "bg-amber-400/20",
  },
  windows: {
    label: "Windows",
    fill: "bg-zinc-400/40",
    shell: "bg-zinc-400/15",
  },
  other: { label: "Other", fill: "bg-zinc-600/50", shell: "bg-zinc-600/25" },
};

const HATCH = {
  backgroundImage: "repeating-linear-gradient(135deg, rgba(255,255,255,0.07) 0 6px, transparent 6px 12px)",
};

type Keyed = SpaceBlock & { key: string };

/** A key per block that holds across layouts: folders by id; "Smaller items" and "Not looked at" (one per place) by where they sit. */
function keyed(v: SpaceMapView): Keyed[] {
  const tops = v.blocks.filter((b) => b.depth === 1);
  const own = (b: SpaceBlock) => (b.id != null ? `n${b.id}` : b.kind);
  return v.blocks.map((b) => {
    if (b.id != null || b.depth === 1) return { ...b, key: own(b) };
    const p = tops.find((t) => inside(b, t));
    return { ...b, key: `${b.kind}:in:${p ? own(p) : `${b.x},${b.y}`}` };
  });
}
const count = (n: number) => n.toLocaleString("en-US");

export default function DiskMap({ drives }: { drives: SpaceDrive[] }) {
  const motionOn = useMotionOn();
  const [scan, setScan] = useState<SpaceScan | null>(null);
  const [picked, setPicked] = useState<string | null>(null);
  const [view, setView] = useState<SpaceMapView | null>(null);
  const [node, setNode] = useState(0);
  const [sel, setSel] = useState<string | null>(null);
  const [hover, setHover] = useState<string | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [starting, setStarting] = useState(false);
  const [size, setSize] = useState<{ w: number; h: number } | null>(null);
  const box = useRef<HTMLDivElement>(null);
  const refs = useRef(new Map<string, HTMLButtonElement>());
  const focusAfterLoad = useRef(false);

  useEffect(() => {
    let live = true;
    // An event that arrived first is newer than this answer.
    spaceApi
      .scanStatus()
      .then((s) => live && setScan((cur) => cur ?? s))
      .catch((e) => live && setError(errorText(e)));
    const off = listen<SpaceScan>(SPACE_SCAN_EVENT, (e) => setScan(e.payload));
    return () => {
      live = false;
      off.then((f) => f());
    };
  }, []);

  const scanDrive = scan && scan.state !== "idle" ? scan.drive : null;
  const drive = picked ?? scanDrive ?? drives.find((d) => d.mount === "C:")?.mount ?? drives[0]?.mount ?? "C:";
  const readyId = scan?.state === "ready" ? scan.id : null;

  // A new map starts at the top of the drive.
  useEffect(() => {
    setNode(0);
    setView(null);
    setSel(null);
  }, [readyId]);

  // The map's own size, settled for a moment before asking for a new layout.
  useLayoutEffect(() => {
    const el = box.current;
    if (!el) return;
    let t: ReturnType<typeof setTimeout> | undefined;
    const read = () =>
      setSize({
        w: Math.round(el.clientWidth),
        h: Math.round(el.clientHeight),
      });
    read();
    const ro = new ResizeObserver(() => {
      clearTimeout(t);
      t = setTimeout(read, 150);
    });
    ro.observe(el);
    return () => (clearTimeout(t), ro.disconnect());
  }, [readyId]);

  useEffect(() => {
    if (readyId == null || !size || size.w < 1 || size.h < 1) return;
    let live = true;
    spaceApi
      .layout(readyId, node, size.w, size.h)
      .then((v) => {
        if (!live) return;
        setView(v);
        setError(null);
        setSel((s) => (s && keyed(v).some((b) => b.key === s) ? s : null));
      })
      .catch((e) => {
        if (!live) return;
        focusAfterLoad.current = false;
        setError(errorText(e));
      });
    return () => {
      live = false;
    };
  }, [readyId, node, size]);

  const blocks = useMemo(() => (view ? keyed(view) : []), [view]);
  const tops = blocks.filter((b) => b.depth === 1);
  const current = sel ?? tops[0]?.key ?? null;
  const curBlock = blocks.find((b) => b.key === current) ?? null;
  // The top block the keyboard sits on: the selected one, or the one holding a selected inner block.
  const anchor = (curBlock && curBlock.depth === 2 ? tops.find((t) => inside(curBlock, t)) : curBlock) ?? tops[0] ?? null;

  useEffect(() => {
    if (!focusAfterLoad.current || !view || !current) return;
    focusAfterLoad.current = false;
    refs.current.get(current)?.focus();
  }, [view, current]);

  const start = async () => {
    setStarting(true);
    setError(null);
    try {
      await spaceApi.scanStart(drive);
    } catch (e) {
      setError(errorText(e));
    } finally {
      setStarting(false);
    }
  };

  const zoom = (b: SpaceBlock) => {
    if (!b.zoom || b.id == null) return;
    focusAfterLoad.current = true;
    setSel(null);
    setHover(null);
    setNode(b.id);
  };
  const up = (to?: number) => {
    if (!view || view.crumbs.length < 2) return;
    focusAfterLoad.current = true;
    // Come back to the folder just left.
    setSel(`n${view.node}`);
    setHover(null);
    setNode(to ?? view.crumbs[view.crumbs.length - 2].id);
  };

  const onKey = (e: React.KeyboardEvent) => {
    if (!tops.length || e.altKey || e.ctrlKey || e.metaKey) return;
    const i = Math.max(
      0,
      tops.findIndex((b) => b.key === anchor?.key),
    );
    const to = {
      ArrowRight: i + 1,
      ArrowDown: i + 1,
      ArrowLeft: i - 1,
      ArrowUp: i - 1,
      Home: 0,
      End: tops.length - 1,
    }[e.key];
    if (to != null) {
      e.preventDefault();
      const b = tops[Math.min(tops.length - 1, Math.max(0, to))];
      setSel(b.key);
      refs.current.get(b.key)?.focus();
    } else if (e.key === "Enter") {
      e.preventDefault();
      const b = curBlock?.zoom ? curBlock : anchor;
      if (b) zoom(b);
    } else if (e.key === "Escape" || e.key === "Backspace") {
      e.preventDefault();
      up();
    }
  };

  const shown = blocks.find((b) => b.key === (hover ?? current)) ?? null;
  const scanning = scan?.state === "scanning";
  const cats = [...new Set(tops.filter((b) => b.kind !== "unseen").map((b) => b.cat))];
  const scale = view && size ? { x: size.w / view.w, y: size.h / view.h } : { x: 1, y: 1 };

  return (
    <div className="grid gap-4" data-find="disk-map">
      <div className="flex flex-wrap items-center gap-2 rounded-xl bg-white/[0.03] p-3 inner-line">
        {drives.length > 1 && (
          <Select
            size="sm"
            aria-label="Drive to map"
            value={drive}
            disabled={scanning || starting}
            onChange={(e) => setPicked(e.target.value)}
          >
            {drives.map((d) => (
              <option key={d.mount} value={d.mount}>
                {d.mount}
              </option>
            ))}
          </Select>
        )}
        {scanning ? (
          <button className="btn !py-1 text-small" onClick={() => spaceApi.scanCancel().catch((e) => setError(errorText(e)))}>
            <Square size={12} /> Stop
          </button>
        ) : (
          <button className="btn !py-1 text-small" onClick={start} disabled={starting}>
            {starting ? <Loader2 size={14} className="animate-spin" /> : <MapIcon size={14} />}
            {scan?.state === "ready" && scan.drive === drive ? `Map ${drive} again` : `Map ${drive}`}
          </button>
        )}
        <ScanLine scan={scan} />
      </div>

      {error && <p className="text-body text-rose-300">{error}</p>}

      {(!scan || scan.state === "idle" || scan.state === "stopped") && (
        <p className="max-w-2xl text-small text-zinc-500">
          FX reads the drive's folder list to see what takes the most room. It opens no files and changes nothing, and the map stays in FX
          until you close it. Inside games it shows only their total size.
        </p>
      )}

      {readyId != null && (
        <>
          {view && view.crumbs.length > 1 && (
            <nav aria-label="Where you are" className="flex flex-wrap items-center gap-1 text-small">
              {view.crumbs.map((c, i) =>
                i < view.crumbs.length - 1 ? (
                  <span key={c.id} className="flex items-center gap-1">
                    <button className="text-accent-300 hover:underline" onClick={() => up(c.id)}>
                      {c.name}
                    </button>
                    <ChevronRight size={12} className="text-zinc-600" />
                  </span>
                ) : (
                  <span key={c.id} aria-current="location" className="text-zinc-300">
                    {c.name}
                  </span>
                ),
              )}
            </nav>
          )}

          <div
            ref={box}
            role="group"
            aria-label="Disk map. Arrow keys move between blocks, Enter looks inside, Escape goes back up."
            className="relative h-[clamp(240px,48vh,520px)] overflow-hidden rounded-xl bg-black/30 inner-line"
            onKeyDown={onKey}
            onMouseLeave={() => setHover(null)}
          >
            {view && (
              <motion.div
                key={view.node}
                className="absolute inset-0"
                initial={{ opacity: 0, scale: 0.97 }}
                animate={{ opacity: 1, scale: 1 }}
                transition={{ duration: motionOn ? 0.22 : 0 }}
              >
                {blocks.map((b) => (
                  <Block
                    key={b.key}
                    b={b}
                    view={view}
                    px={{ w: b.w * scale.x, h: b.h * scale.y }}
                    shell={b.depth === 1 && view.blocks.some((c) => c.depth === 2 && inside(c, b))}
                    selected={b.key === current}
                    tabbable={b.key === anchor?.key}
                    refCb={(el) => {
                      if (el) refs.current.set(b.key, el);
                      else refs.current.delete(b.key);
                    }}
                    onSelect={() => setSel(b.key)}
                    onHover={(on) => setHover(on ? b.key : null)}
                    onZoom={() => zoom(b)}
                  />
                ))}
              </motion.div>
            )}
            {!view && (
              <p className="absolute inset-0 flex items-center justify-center gap-2 text-body text-zinc-400">
                <Loader2 size={14} className="animate-spin" /> Drawing the map…
              </p>
            )}
          </div>

          <Detail b={shown} total={view?.bytes ?? 0} />

          {cats.length > 0 && (
            <ul aria-label="Colours" className="flex flex-wrap gap-x-4 gap-y-1 text-small text-zinc-400">
              {cats.map((c) => (
                <li key={c} className="flex items-center gap-1.5">
                  <span className={`size-2.5 rounded-sm ${CATS[c].fill}`} /> {CATS[c].label}
                </li>
              ))}
              {tops.some((b) => b.kind === "unseen") && (
                <li className="flex items-center gap-1.5">
                  <span className="size-2.5 rounded-sm bg-white/10" style={HATCH} /> Not looked at
                </li>
              )}
            </ul>
          )}

          {view && tops.length > 0 && (
            <section aria-label="Largest first" className="grid gap-1">
              <h3 className="text-small font-medium text-zinc-400">Largest first</h3>
              {tops.map((b) => (
                <div
                  key={b.key}
                  className={`flex items-center gap-2 rounded-lg px-2 py-1 ${b.key === anchor?.key ? "bg-white/[0.06]" : ""}`}
                  onMouseEnter={() => setHover(b.key)}
                  onMouseLeave={() => setHover(null)}
                >
                  <button
                    className="flex min-w-0 flex-1 items-center gap-2 text-left text-body text-zinc-200"
                    onClick={() => setSel(b.key)}
                  >
                    <span
                      className={`size-2.5 shrink-0 rounded-sm ${b.kind === "unseen" ? "bg-white/10" : CATS[b.cat].fill}`}
                      style={b.kind === "unseen" ? HATCH : undefined}
                    />
                    <span className="truncate">{b.name}</span>
                    <span className="ml-auto shrink-0 tabular-nums text-zinc-400">{sizeText(b.bytes)}</span>
                  </button>
                  {b.zoom ? (
                    <button
                      className="shrink-0 rounded p-0.5 text-zinc-400 hover:bg-white/[0.06] hover:text-zinc-100"
                      aria-label={`Look inside ${b.name}`}
                      onClick={() => zoom(b)}
                    >
                      <ChevronRight size={14} />
                    </button>
                  ) : (
                    <span className="w-[18px] shrink-0" />
                  )}
                </div>
              ))}
            </section>
          )}
        </>
      )}
    </div>
  );
}

const inside = (c: SpaceBlock, p: SpaceBlock) => c.x >= p.x && c.y >= p.y && c.x + c.w <= p.x + p.w + 1e-6 && c.y + c.h <= p.y + p.h + 1e-6;

function ScanLine({ scan }: { scan: SpaceScan | null }) {
  if (!scan || scan.state === "idle") return <span className="text-small text-zinc-500">Shows which folders take the most room.</span>;
  if (scan.state === "scanning")
    return (
      <span role="status" className="flex items-center gap-2 text-small text-zinc-400">
        <Loader2 size={12} className="animate-spin" />
        Looking through {scan.drive} ({count(scan.folders)} folders, {sizeText(scan.bytes)} so far)
      </span>
    );
  if (scan.state === "stopped")
    return (
      <span role="status" className="text-small text-amber-300">
        {scan.why}
      </span>
    );
  return (
    <span role="status" className="text-small text-zinc-400">
      On {scan.drive}, {sizeText(scan.scanned)} counted of {sizeText(scan.used)} used.
      {scan.cloud >= 1024 ** 2 && ` ${sizeText(scan.cloud)} more is online only and isn't on this PC.`}
    </span>
  );
}

function Block({
  b,
  view,
  px,
  shell,
  selected,
  tabbable,
  refCb,
  onSelect,
  onHover,
  onZoom,
}: {
  b: SpaceBlock;
  view: SpaceMapView;
  px: { w: number; h: number };
  shell: boolean;
  selected: boolean;
  tabbable: boolean;
  refCb: (el: HTMLButtonElement | null) => void;
  onSelect: () => void;
  onHover: (on: boolean) => void;
  onZoom: () => void;
}) {
  const unseen = b.kind === "unseen";
  const tone = unseen ? "bg-white/[0.06]" : shell ? CATS[b.cat].shell : CATS[b.cat].fill;
  const label = px.w >= 56 && px.h >= 24;
  const top = b.depth === 1;
  return (
    <button
      ref={refCb}
      tabIndex={tabbable ? 0 : -1}
      aria-label={`${b.name}, ${sizeText(b.bytes)}${b.zoom ? ", has folders inside" : ""}`}
      className={`absolute flex flex-col items-stretch justify-start overflow-hidden text-left outline-none ${tone} ${top ? "rounded-md" : "rounded-sm"} ${
        selected ? "ring-2 ring-zinc-100/80 z-10" : top ? "ring-1 ring-black/40" : "ring-1 ring-black/30 hover:ring-zinc-200/50"
      } focus-visible:ring-2 focus-visible:ring-accent-300 ${top ? "" : "z-[5]"}`}
      style={{
        left: `${(b.x / view.w) * 100}%`,
        top: `${(b.y / view.h) * 100}%`,
        width: `${(b.w / view.w) * 100}%`,
        height: `${(b.h / view.h) * 100}%`,
        ...(unseen ? HATCH : {}),
      }}
      onClick={onSelect}
      onDoubleClick={onZoom}
      onMouseEnter={() => onHover(true)}
      onFocus={onSelect}
    >
      {label && (
        <span className={`block truncate px-1.5 ${top ? "pt-0.5 text-small leading-4 font-medium text-zinc-50" : "text-cap text-zinc-100"}`}>
          {b.name}
          {top && !shell && px.h >= 40 && <span className="block truncate font-normal text-zinc-300">{sizeText(b.bytes)}</span>}
        </span>
      )}
    </button>
  );
}

function Detail({ b, total }: { b: SpaceBlock | null; total: number }) {
  if (!b) return <p className="min-h-10 text-small text-zinc-500">Point at a block to see what it is.</p>;
  const unseen = b.kind === "unseen";
  const share = !unseen && total > 0 ? Math.round((b.bytes / total) * 100) : null;
  return (
    <div aria-live="polite" className="grid min-h-10 gap-0.5 text-small">
      <p className="flex flex-wrap items-center gap-x-2 text-body text-zinc-100">
        <span className={`size-2.5 rounded-sm ${unseen ? "bg-white/10" : CATS[b.cat].fill}`} style={unseen ? HATCH : undefined} />
        <span className="font-medium">{b.name}</span>
        <span className="tabular-nums text-zinc-300">{sizeText(b.bytes)}</span>
        {share != null && share > 0 && <span className="text-zinc-500">{share}% of this view</span>}
        {!unseen && <span className="text-zinc-500">{CATS[b.cat].label}</span>}
      </p>
      {b.hint && <p className="text-zinc-400">{b.hint}</p>}
      {b.denied && <p className="text-amber-300">Windows wouldn't let FX look inside part of this, so it may be bigger.</p>}
      {b.zoom && <p className="text-zinc-500">Double-click it or press Enter to look inside.</p>}
    </div>
  );
}
