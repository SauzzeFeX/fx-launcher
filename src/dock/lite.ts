// The dock's plain look: set when the dock found its own animations slow.
// Shared by the dock window and Settings (same origin, so same localStorage).
// It stores when that happened and lapses after RECHECK_DAYS, so the dock
// quietly tries the full look again; Settings can also clear it right away.

const KEY = "fx-dock-lite";
const RECHECK_DAYS = 30;
/** Emitted by Settings when the user asks for the full look again. */
export const LITE_RESET_EVENT = "dock-lite-reset";

/** True while a recent slow check stands. Old saves ("1") count as lapsed. */
export function savedLite(): boolean {
  try {
    const at = Number(localStorage.getItem(KEY));
    const now = Date.now();
    return at > 0 && at <= now && now - at < RECHECK_DAYS * 86_400_000;
  } catch {
    return false;
  }
}

export function markLite() {
  try {
    localStorage.setItem(KEY, String(Date.now()));
  } catch {
    // Still plain for this run.
  }
}

export function clearLite() {
  try {
    localStorage.removeItem(KEY);
  } catch {
    // Nothing saved to clear.
  }
}
