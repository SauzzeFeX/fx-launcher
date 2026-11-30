import { useEffect, useId, useRef, type ReactNode } from "react";
import { AnimatePresence, motion } from "motion/react";
import { X } from "lucide-react";
import { glide, fast } from "../lib/motion";
import { trapTab, useFocusReturn } from "../lib/focus";

interface Props {
  open: boolean;
  onClose: () => void;
  title: ReactNode;
  subtitle?: ReactNode;
  width?: string;
  children: ReactNode;
  footer?: ReactNode;
}


export default function Modal({ open, onClose, title, subtitle, width = "max-w-2xl", children, footer }: Props) {
  const box = useRef<HTMLDivElement>(null);
  const titleId = useId();
  // Focus goes to the dialog itself, so a screen reader reads its title first.
  useFocusReturn(open, box, false);
  useEffect(() => {
    if (!open) return;
    const onKey = (e: KeyboardEvent) => e.key === "Escape" && onClose();
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [open, onClose]);

  return (
    <AnimatePresence>
      {open && (
        <motion.div
          className="fixed inset-0 z-50 grid place-items-center p-6"
          initial={{ opacity: 0 }}
          animate={{ opacity: 1 }}
          exit={{ opacity: 0 }}
          transition={{ duration: fast }}
        >
          <div className="absolute inset-0 bg-black/60" onClick={onClose} />
          <motion.div
            ref={box}
            role="dialog"
            aria-modal
            aria-labelledby={titleId}
            tabIndex={-1}
            onKeyDown={(e) => trapTab(e, box.current)}
            className={`glass relative outline-none flex max-h-full w-full ${width} flex-col overflow-hidden rounded-2xl shadow-2xl shadow-black/60`}
            initial={{ opacity: 0, scale: 0.94, y: 12 }}
            animate={{ opacity: 1, scale: 1, y: 0 }}
            exit={{ opacity: 0, scale: 0.96, y: 6 }}
            transition={glide}
          >
            <header className="flex items-start justify-between gap-4 border-b border-white/[0.06] px-6 py-4">
              <div className="min-w-0">
                <h2 id={titleId} className="font-display text-[17px] font-semibold text-zinc-50">{title}</h2>
                {subtitle && <p className="mt-0.5 text-body text-zinc-400">{subtitle}</p>}
              </div>
              <button className="rounded-md p-1 text-zinc-400 hover:bg-white/8 hover:text-zinc-100" onClick={onClose} aria-label="Close">
                <X size={18} />
              </button>
            </header>
            <div className="min-h-0 flex-1 overflow-y-auto">{children}</div>
            {footer && <footer className="flex items-center gap-2 border-t border-white/[0.06] px-6 py-3">{footer}</footer>}
          </motion.div>
        </motion.div>
      )}
    </AnimatePresence>
  );
}
