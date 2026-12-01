// The build-status chip in the title bar: green for a signed official build,
// amber when an update is available or downloading, red for an unofficial or
// modified copy. Click it for a short explanation and the update button.
import { useEffect, useLayoutEffect, useRef, useState } from "react";
import { AnimatePresence, motion } from "motion/react";
import { invoke } from "@tauri-apps/api/core";
import { getVersion } from "@tauri-apps/api/app";
import { CircleArrowDown, Loader2, RefreshCw, ShieldAlert, ShieldCheck, Wrench } from "lucide-react";
import { useStore } from "../lib/store";
import { checkAppUpdate, installAppUpdate } from "../lib/appUpdate";
import { chipState, type BuildStatus, type Chip } from "../lib/buildChip";
import { fast, pop, snap } from "../lib/motion";
import { useMotionOn } from "../lib/motionOn";
import { trapTab, useFocusReturn } from "../lib/focus";

// The answer can't change while the app runs, so ask once.
let statusOnce: Promise<BuildStatus> | null = null;
function loadStatus() {
  statusOnce ??= invoke<BuildStatus>("build_status").catch(() => "unknown" as const);
  return statusOnce;
}

function useChip(): Chip | null {
  const [build, setBuild] = useState<BuildStatus | null>(null);
  const update = useStore((s) => s.appUpdate);
  useEffect(() => {
    let live = true;
    loadStatus().then((b) => live && setBuild(b));
    return () => {
      live = false;
    };
  }, []);
  return chipState(build, update);
}

const PILL: Record<Chip["tone"], string> = {
  green: "text-emerald-400/70 hover:text-emerald-300",
  amber: "bg-amber-400/10 text-amber-200 ring-1 ring-amber-400/25 hover:bg-amber-400/15",
  red: "bg-rose-500/10 text-rose-200 ring-1 ring-rose-400/25 hover:bg-rose-500/15",
  neutral: "bg-white/[0.04] text-zinc-400 ring-1 ring-white/10 hover:bg-white/[0.07]",
};

const TITLE: Record<Chip["tone"], string> = {
  green: "text-emerald-300",
  amber: "text-amber-200",
  red: "text-rose-200",
  neutral: "text-zinc-200",
};

function ChipIcon({ chip, size }: { chip: Chip; size: number }) {
  if (chip.tone === "green") return <ShieldCheck size={size} strokeWidth={1.8} />;
  if (chip.tone === "red") return <ShieldAlert size={size} strokeWidth={1.8} />;
  if (chip.tone === "neutral") return <Wrench size={size - 1} strokeWidth={1.8} />;
  return chip.action === null ? <Loader2 size={size} strokeWidth={1.8} className="animate-spin" /> : <CircleArrowDown size={size} strokeWidth={1.8} />;
}

const BADGE: Record<Chip["tone"], string> = {
  green: "bg-emerald-400/10 text-emerald-300 ring-1 ring-emerald-400/20",
  amber: "bg-amber-400/10 text-amber-200 ring-1 ring-amber-400/25",
  red: "bg-rose-500/10 text-rose-200 ring-1 ring-rose-400/25",
  neutral: "bg-white/[0.04] text-zinc-400 ring-1 ring-white/10",
};

export default function BuildChip() {
  const chip = useChip();
  const update = useStore((s) => s.appUpdate);
  const motionOn = useMotionOn();
  const [open, setOpen] = useState(false);
  const [checking, setChecking] = useState(false);
  const [version, setVersion] = useState("");
  const [pos, setPos] = useState({ right: 8, top: 40 });
  const btn = useRef<HTMLButtonElement>(null);
  const box = useRef<HTMLDivElement>(null);
  useFocusReturn(open, box);

  useEffect(() => {
    getVersion().then(setVersion).catch(() => {});
  }, []);

  useLayoutEffect(() => {
    if (!open || !btn.current) return;
    const r = btn.current.getBoundingClientRect();
    setPos({ right: Math.max(8, document.documentElement.clientWidth - r.right), top: r.bottom + 6 });
  }, [open]);

  useEffect(() => {
    if (!open) return;
    const close = () => setOpen(false);
    const onDown = (e: MouseEvent) => {
      const t = e.target as Node;
      if (!box.current?.contains(t) && !btn.current?.contains(t)) close();
    };
    const onKey = (e: KeyboardEvent) => e.key === "Escape" && close();
    window.addEventListener("mousedown", onDown);
    window.addEventListener("keydown", onKey);
    window.addEventListener("blur", close);
    window.addEventListener("resize", close);
    return () => {
      window.removeEventListener("mousedown", onDown);
      window.removeEventListener("keydown", onKey);
      window.removeEventListener("blur", close);
      window.removeEventListener("resize", close);
    };
  }, [open]);

  // Nothing to say (still checking, or the check couldn't run).
  useEffect(() => {
    if (!chip) setOpen(false);
  }, [chip]);
  if (!chip) return null;

  const green = chip.tone === "green";
  const ariaLabel = `${chip.title}${chip.updateDot ? ", update available" : ""}. Show details`;

  return (
    <>
      <motion.button
        ref={btn}
        initial={motionOn ? { opacity: 0, scale: 0.85 } : false}
        animate={{ opacity: 1, scale: 1 }}
        transition={pop}
        aria-label={ariaLabel}
        aria-expanded={open}
        aria-haspopup="dialog"
        onClick={() => setOpen((o) => !o)}
        className={`group relative mr-2 flex h-6 items-center gap-1.5 self-center rounded-full px-2 text-cap font-medium outline-none transition-colors focus-visible:ring-2 focus-visible:ring-accent-400/60 ${PILL[chip.tone]}`}
      >
        <ChipIcon chip={chip} size={13} />
        {green ? (
          // Quiet when all is well: the words slide out on hover or focus only.
          <span
            className={`overflow-hidden whitespace-nowrap ${
              open
                ? "max-w-[7rem] opacity-100"
                : "max-w-0 opacity-0 group-hover:max-w-[7rem] group-hover:opacity-100 group-focus-visible:max-w-[7rem] group-focus-visible:opacity-100"
            } ${motionOn ? "transition-[max-width,opacity] duration-200 ease-out" : ""}`}
          >
            {chip.label}
          </span>
        ) : (
          <span className="whitespace-nowrap tabular-nums">{chip.label}</span>
        )}
        {chip.updateDot && (
          <span className="absolute -top-0.5 -right-0.5 h-2 w-2 rounded-full bg-amber-400 ring-2 ring-zinc-950" aria-hidden />
        )}
      </motion.button>

      <AnimatePresence>
        {open && (
          <motion.div
            ref={box}
            initial={motionOn ? { opacity: 0, scale: 0.95, y: -4 } : { opacity: 0 }}
            animate={{ opacity: 1, scale: 1, y: 0 }}
            exit={{ opacity: 0, scale: 0.97, transition: { duration: fast } }}
            transition={snap}
            style={{ right: pos.right, top: pos.top, transformOrigin: "top right" }}
            className="glass fixed z-[60] w-72 rounded-xl p-3 shadow-2xl shadow-black/60 outline-none"
            tabIndex={-1}
            role="dialog"
            aria-label={chip.title}
            onKeyDown={(e) => trapTab(e, box.current)}
          >
            <p className={`flex items-center gap-2 text-body font-semibold ${TITLE[chip.tone]}`}>
              <ChipIcon chip={chip} size={15} />
              {chip.title}
            </p>
            <p className="mt-1.5 text-small leading-snug text-zinc-400">{chip.detail}</p>
            {chip.updateDot && update.version && (
              <p className="mt-1.5 text-small leading-snug text-amber-200/90">FX Launcher {update.version} is available from the official releases.</p>
            )}
            {version && <p className="mt-2 text-cap text-zinc-500">Installed version {version}</p>}
            {chip.action && (
              <button
                className="btn mt-3 w-full justify-center text-body"
                disabled={checking}
                onClick={async () => {
                  if (chip.action === "update") {
                    setOpen(false);
                    installAppUpdate();
                    return;
                  }
                  setChecking(true);
                  await checkAppUpdate();
                  setChecking(false);
                }}
              >
                {chip.action === "update" ? (
                  <>
                    <CircleArrowDown size={15} /> Update now
                  </>
                ) : (
                  <>
                    <RefreshCw size={15} className={checking ? "animate-spin" : ""} /> Check for updates
                  </>
                )}
              </button>
            )}
          </motion.div>
        )}
      </AnimatePresence>
    </>
  );
}

/** The same status as a small static badge, for Settings > About. */
export function BuildBadge() {
  const chip = useChip();
  if (!chip) return null;
  return (
    <span className={`inline-flex h-5 items-center gap-1 rounded-full px-2 text-cap font-medium ${BADGE[chip.tone]}`}>
      <ChipIcon chip={chip} size={12} />
      {chip.title}
    </span>
  );
}
