import { AnimatePresence, motion } from "motion/react";
import { CheckCircle2, Info, TriangleAlert, X } from "lucide-react";
import { useStore } from "../lib/store";

export default function Toasts() {
  const toasts = useStore((s) => s.toasts);
  const dismiss = useStore((s) => s.dismissToast);
  return (
    <div className="pointer-events-none fixed right-5 bottom-5 z-[70] flex w-80 flex-col gap-2">
      <AnimatePresence initial={false}>
        {toasts.map((t) => (
          <motion.div
            key={t.id}
            layout
            initial={{ opacity: 0, x: 40, scale: 0.96 }}
            animate={{ opacity: 1, x: 0, scale: 1 }}
            exit={{ opacity: 0, x: 40, transition: { duration: 0.15 } }}
            transition={{ type: "spring", stiffness: 500, damping: 36 }}
            className="glass pointer-events-auto flex items-start gap-3 rounded-xl px-4 py-3 shadow-xl shadow-black/50"
          >
            <span className="mt-0.5">
              {t.tone === "error" ? (
                <TriangleAlert size={16} className="text-red-400" />
              ) : t.tone === "success" ? (
                <CheckCircle2 size={16} className="text-emerald-400" />
              ) : (
                <Info size={16} className="text-accent-300" />
              )}
            </span>
            <div className="min-w-0 flex-1">
              <p className="text-[13px] leading-snug break-words text-zinc-200">{t.text}</p>
              {t.action && (
                <button
                  className="mt-1.5 text-[12px] font-semibold text-accent-300 hover:text-accent-200"
                  onClick={() => {
                    t.action!.run();
                    dismiss(t.id);
                  }}
                >
                  {t.action.label}
                </button>
              )}
            </div>
            <button className="text-zinc-500 hover:text-zinc-200" onClick={() => dismiss(t.id)} aria-label="Dismiss">
              <X size={14} />
            </button>
          </motion.div>
        ))}
      </AnimatePresence>
    </div>
  );
}
