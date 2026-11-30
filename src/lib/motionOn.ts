import { useReducedMotion } from "motion/react";
import { useStore } from "./store";

/**
 * False with Performance Mode on or Windows set to reduce motion. Motion's
 * own reduced-motion handling skips transforms only, so effects that change
 * size or draw (a panel's height, an SVG line's length) check this themselves.
 */
export function useMotionOn() {
  const os = useReducedMotion();
  const perf = useStore((s) => s.settings.reducedMotion);
  return !perf && !os;
}
