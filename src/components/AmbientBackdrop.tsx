import { AnimatePresence, motion } from "motion/react";
import { useStore } from "../lib/store";

/**
 * Low-opacity radial glow tinted by the hovered/selected cover. Colors are
 * crossfaded by opacity (cheap) rather than animating blur.
 */
export default function AmbientBackdrop() {
  const hovered = useStore((s) => s.ambient);
  const perf = useStore((s) => s.settings.reducedMotion);
  // Marquee keeps the glow but holds it still, in its own accent.
  const still = useStore((s) => s.settings.theme === "marquee");
  const ambient = still ? "var(--color-accent-400)" : hovered;
  if (perf) return null;
  return (
    <div className="pointer-events-none absolute inset-0 overflow-hidden opacity-[var(--ambient-strength)]" aria-hidden>
      <AnimatePresence>
        {ambient && (
          <motion.div
            key={ambient}
            className="absolute inset-0"
            initial={{ opacity: 0 }}
            animate={{ opacity: 1 }}
            exit={{ opacity: 0 }}
            transition={{ duration: 0.6, ease: "easeOut" }}
            style={{
              background: `radial-gradient(60% 55% at 60% 30%, color-mix(in oklab, ${ambient} 22%, transparent), transparent 70%),
                           radial-gradient(40% 40% at 15% 90%, color-mix(in oklab, ${ambient} 10%, transparent), transparent 70%)`,
            }}
          />
        )}
      </AnimatePresence>
    </div>
  );
}
