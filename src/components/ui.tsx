/** Shared building blocks, so every screen's switches, headings and menus look and behave the same. */
import { useRef } from "react";
import { AnimatePresence, motion } from "motion/react";
import { ChevronDown } from "lucide-react";
import { base, snap } from "../lib/motion";
import { useMotionOn } from "../lib/motionOn";
import type { FindId } from "../lib/features";

/** The on/off pill on its own: for rows that already show their own label. */
export function Switch({ checked, onChange, label }: { checked: boolean; onChange: (v: boolean) => void; label: string }) {
  return (
    <button
      role="switch"
      aria-checked={checked}
      aria-label={label}
      onClick={() => onChange(!checked)}
      className={`relative h-5 w-9 shrink-0 rounded-full transition-colors ${checked ? "bg-accent-400" : "bg-zinc-700"}`}
    >
      <Knob on={checked} />
    </button>
  );
}

function Knob({ on }: { on: boolean }) {
  return <span className={`absolute top-0.5 size-4 rounded-full bg-white shadow transition-[left] duration-200 ${on ? "left-[18px]" : "left-0.5"}`} />;
}

/** A card-sized setting: label, explanation and switch, all one click target. */
export function Toggle({
  checked,
  onChange,
  label,
  detail,
  icon,
  find,
}: {
  checked: boolean;
  onChange: (v: boolean) => void;
  label: string;
  detail?: string;
  icon?: React.ReactNode;
  /** Search can jump here (src/lib/features.ts). */
  find?: FindId;
}) {
  return (
    <button
      role="switch"
      aria-checked={checked}
      data-find={find}
      onClick={() => onChange(!checked)}
      className="flex w-full items-start gap-3 rounded-xl bg-white/[0.03] p-4 text-left inner-line hover:bg-white/[0.05]"
    >
      {icon && <span className="mt-0.5">{icon}</span>}
      <span className="flex-1">
        <span className="block text-lead font-medium text-zinc-100">{label}</span>
        {detail && <span className="mt-0.5 block text-small text-zinc-400">{detail}</span>}
      </span>
      <span className={`relative mt-0.5 h-5 w-9 shrink-0 rounded-full transition-colors ${checked ? "bg-accent-400" : "bg-zinc-700"}`}>
        <Knob on={checked} />
      </span>
    </button>
  );
}

/**
 * A page's side padding: at least 2rem, and on wide windows enough to centre a
 * 48rem column (64rem for WIDE) instead of leaving the right side empty.
 * Percent padding is of the parent's width, so the scrollbar stays at the edge.
 */
export const PAGE_PAD = "px-[max(2rem,(100%_-_48rem)/2)]";
export const PAGE_PAD_WIDE = "px-[max(2rem,(100%_-_64rem)/2)]";

/** Small all-caps label over a group of things: the one heading style for sections, lists and charts. */
export const EYEBROW = "text-cap font-semibold tracking-[0.08em] text-zinc-500 uppercase";
const HEADING = `px-1 ${EYEBROW}`;

export function Section({ title, children, find }: { title: string; children: React.ReactNode; find?: FindId }) {
  return (
    <section className="grid gap-3" data-find={find}>
      <h2 className={HEADING}>{title}</h2>
      {children}
    </section>
  );
}

/** A section heading that opens and closes what's under it. */
export function Disclosure({ open, onToggle, title, count }: { open: boolean; onToggle: () => void; title: string; count?: number }) {
  return (
    <button aria-expanded={open} className={`flex items-center gap-2 text-left ${HEADING}`} onClick={onToggle}>
      <ChevronDown size={14} className={`transition-transform ${open ? "" : "-rotate-90"}`} />
      {title}
      {count != null && <span className="font-normal text-zinc-500">({count})</span>}
    </button>
  );
}

/**
 * The part a Disclosure opens: slides open and shut instead of jumping.
 * Put spacing in `className` (e.g. "grid gap-2 pt-2"), not on the parent,
 * so the gap moves with it.
 */
export function Collapse({ open, className, children }: { open: boolean; className?: string; children: React.ReactNode }) {
  // Height isn't a transform, so reduced motion has to be checked here.
  const on = useMotionOn();
  return (
    <AnimatePresence initial={false}>
      {open && (
        <motion.div
          initial={{ height: 0, opacity: 0, overflow: "hidden" }}
          animate={{ height: "auto", opacity: 1, transitionEnd: { overflow: "visible" } }}
          exit={{ height: 0, opacity: 0, overflow: "hidden" }}
          transition={on ? { duration: base, ease: [0.2, 0, 0, 1] } : { duration: 0 }}
        >
          <div className={className}>{children}</div>
        </motion.div>
      )}
    </AnimatePresence>
  );
}

/** Shown in place of a list that failed to load, so it doesn't read as empty. */
export function LoadError({ what, error }: { what: string; error: string }) {
  return (
    <p role="alert" className="px-1 text-body text-rose-300">
      Couldn't load {what}: {error}
    </p>
  );
}

/** A small rounded label, e.g. a confidence or a status. */
export function Chip({ children, tone }: { children: React.ReactNode; tone?: "warn" }) {
  return (
    <span className={`rounded-full px-2 py-0.5 text-cap ${tone === "warn" ? "bg-amber-400/10 text-amber-300" : "bg-white/[0.06] text-zinc-300"}`}>{children}</span>
  );
}

/**
 * A row of tabs. Arrow keys, Home and End move between them; only the
 * chosen tab is in the Tab order. Give the panel `{...tabPanel(name, id)}`.
 */
export function Tabs<T extends string>({
  name,
  tabs,
  value,
  onChange,
  label,
  className = "",
}: {
  name: string;
  tabs: readonly { id: T; label: string }[];
  value: T;
  onChange: (t: T) => void;
  label: string;
  className?: string;
}) {
  const refs = useRef(new Map<T, HTMLButtonElement>());
  const onKey = (e: React.KeyboardEvent) => {
    if (e.altKey || e.ctrlKey || e.metaKey) return;
    const i = tabs.findIndex((t) => t.id === value);
    const to = { ArrowRight: i + 1, ArrowLeft: i - 1 + tabs.length, Home: 0, End: tabs.length - 1 }[e.key];
    if (to == null) return;
    e.preventDefault();
    const next = tabs[to % tabs.length].id;
    onChange(next);
    refs.current.get(next)?.focus();
  };
  return (
    <div role="tablist" aria-label={label} className={`flex flex-wrap gap-1 ${className}`} onKeyDown={onKey}>
      {tabs.map((t) => {
        const on = t.id === value;
        return (
          <button
            key={t.id}
            ref={(el) => {
              if (el) refs.current.set(t.id, el);
              else refs.current.delete(t.id);
            }}
            role="tab"
            id={`${name}-tab-${t.id}`}
            aria-controls={`${name}-panel-${t.id}`}
            aria-selected={on}
            tabIndex={on ? 0 : -1}
            onClick={() => onChange(t.id)}
            className={`relative rounded-md px-3 py-1.5 text-body font-medium outline-none transition-colors focus-visible:ring-2 focus-visible:ring-accent-400/50 ${
              on ? "text-zinc-100" : "text-zinc-500 hover:bg-white/[0.04] hover:text-zinc-300"
            }`}
          >
            {on && <motion.span layoutId={`${name}-tab`} transition={snap} className="absolute inset-0 rounded-md bg-white/[0.08]" />}
            <span className="relative">{t.label}</span>
          </button>
        );
      })}
    </div>
  );
}

/** Props for the panel a tab controls. */
export const tabPanel = (name: string, id: string) =>
  ({ role: "tabpanel", id: `${name}-panel-${id}`, "aria-labelledby": `${name}-tab-${id}` }) as const;

const SELECT_SIZE = {
  sm: "rounded-md px-2 py-1 text-small text-zinc-300",
  md: "rounded-md px-2 py-1.5 text-body text-zinc-200",
  lg: "rounded-lg px-3 py-2 text-body text-zinc-100",
};

/**
 * A native dropdown with the app's look and a visible keyboard focus ring.
 * Size goes through `size`; `className` is for layout only (a conflicting
 * padding or text class there wouldn't reliably win).
 */
export function Select({
  size = "md",
  className = "",
  ...rest
}: Omit<React.SelectHTMLAttributes<HTMLSelectElement>, "size"> & { size?: keyof typeof SELECT_SIZE }) {
  return (
    <select
      {...rest}
      className={`bg-black/40 outline-none inner-line focus-visible:ring-2 focus-visible:ring-accent-400/50 ${SELECT_SIZE[size]} ${className}`}
    />
  );
}
