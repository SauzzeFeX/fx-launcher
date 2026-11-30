/** Shared animation timing, so the whole app moves with one feel. */

/** Menus, popovers, highlights and indicators: quick, no overshoot. */
export const snap = { type: "spring", stiffness: 600, damping: 38 } as const;
/** Panels, dialogs and cards: a little softer. */
export const glide = { type: "spring", stiffness: 420, damping: 32, mass: 0.8 } as const;
/** Small badges that pop in: a deliberate bounce. */
export const pop = { type: "spring", stiffness: 600, damping: 20 } as const;

/** Fades, in seconds. */
export const fast = 0.12;
export const base = 0.18;
