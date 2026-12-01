import { useLayoutEffect } from "react";
import { MotionConfig, useReducedMotion } from "motion/react";
import { useStore } from "./store";

/**
 * The one reduced-motion switch: false with Performance Mode on or Windows set
 * to reduce motion. Motion's own reduced-motion handling skips transforms only,
 * so effects that change size or draw (a panel's height, an SVG line's length)
 * check this themselves.
 */
export function useMotionOn() {
  const os = useReducedMotion();
  const perf = useStore((s) => s.settings.reducedMotion);
  return !perf && !os;
}

/**
 * Applies the switch to the whole main window: Motion animations skip
 * movement, and <html data-motion="off"> stops CSS transitions and pulses
 * (index.css).
 */
export function MotionRoot({ children }: { children: React.ReactNode }) {
  const on = useMotionOn();
  useLayoutEffect(() => {
    document.documentElement.dataset.motion = on ? "on" : "off";
  }, [on]);
  return <MotionConfig reducedMotion={on ? "never" : "always"}>{children}</MotionConfig>;
}
