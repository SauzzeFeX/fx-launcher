import { useEffect, type ReactNode } from "react";
import { AnimatePresence, motion } from "motion/react";
import { X } from "lucide-react";

interface Props {
  open: boolean;
  onClose: () => void;
  title: ReactNode;
  subtitle?: ReactNode;
  width?: string;
  children: ReactNode;
  footer?: ReactNode;
}

export const popSpring = { type: "spring", stiffness: 420, damping: 32, mass: 0.8 } as const;

export default function Modal({ open, onClose, title, subtitle, width = "max-w-2xl", children, footer }: Props) {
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
          transition={{ duration: 0.15 }}
        >
          <div className="absolute inset-0 bg-black/60" onClick={onClose} />
          <motion.div
            role="dialog"
            aria-modal
            className={`glass relative flex max-h-full w-full ${width} flex-col overflow-hidden rounded-2xl shadow-2xl shadow-black/60`}
            initial={{ opacity: 0, scale: 0.94, y: 12 }}
            animate={{ opacity: 1, scale: 1, y: 0 }}
            exit={{ opacity: 0, scale: 0.96, y: 6 }}
            transition={popSpring}
          >
            <header className="flex items-start justify-between gap-4 border-b border-white/[0.06] px-6 py-4">
              <div className="min-w-0">
                <h2 className="font-display text-[17px] font-semibold text-zinc-50">{title}</h2>
                {subtitle && <p className="mt-0.5 text-[13px] text-zinc-400">{subtitle}</p>}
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
