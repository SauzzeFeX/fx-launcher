/** Shared building blocks, so every screen's switches, headings and menus look and behave the same. */
import { ChevronDown } from "lucide-react";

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
}: {
  checked: boolean;
  onChange: (v: boolean) => void;
  label: string;
  detail?: string;
  icon?: React.ReactNode;
}) {
  return (
    <button
      role="switch"
      aria-checked={checked}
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

const HEADING = "px-1 text-cap font-semibold tracking-[0.08em] text-zinc-500 uppercase";

export function Section({ title, children }: { title: string; children: React.ReactNode }) {
  return (
    <section className="grid gap-3">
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
      {count != null && <span className="font-normal text-zinc-600">({count})</span>}
    </button>
  );
}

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
