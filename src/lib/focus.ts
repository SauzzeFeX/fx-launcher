/** Keyboard focus for dialogs and pop-up menus. */
import { useEffect, type RefObject } from "react";

const FOCUSABLE = ['button:not([disabled])', '[href]', 'input:not([disabled])', 'select:not([disabled])', 'textarea:not([disabled])', '[tabindex]']
  .map((s) => `${s}:not([tabindex="-1"])`)
  .join(", ");

/**
 * While `open`, moves focus into `ref` (its first control, or the box itself
 * when `first` is false) and, on close, back to where it was. Focus a child
 * already took (autoFocus) is kept; focus the user moved elsewhere isn't taken back.
 * If focus drops out to the page (a focused button got disabled), Tab brings it back.
 */
export function useFocusReturn(open: boolean, ref: RefObject<HTMLElement | null>, first = true) {
  useEffect(() => {
    if (!open) return;
    const before = document.activeElement as HTMLElement | null;
    const box = ref.current;
    if (box && !box.contains(document.activeElement)) {
      ((first && box.querySelector<HTMLElement>(FOCUSABLE)) || box).focus({ preventScroll: true });
    }
    const onKey = (e: KeyboardEvent) => {
      const at = document.activeElement;
      if (e.key !== "Tab" || !box || (at && at !== document.body)) return;
      e.preventDefault();
      (box.querySelector<HTMLElement>(FOCUSABLE) || box).focus({ preventScroll: true });
    };
    document.addEventListener("keydown", onKey);
    return () => {
      document.removeEventListener("keydown", onKey);
      const now = document.activeElement;
      if (before?.isConnected && (now == null || now === document.body || box?.contains(now))) before.focus({ preventScroll: true });
    };
  }, [open, ref, first]);
}

/** Keeps Tab and Shift+Tab inside `box`. Use as its onKeyDown. */
export function trapTab(e: React.KeyboardEvent, box: HTMLElement | null) {
  if (e.key !== "Tab" || !box) return;
  const els = [...box.querySelectorAll<HTMLElement>(FOCUSABLE)].filter((el) => el.getClientRects().length > 0);
  if (els.length === 0) {
    e.preventDefault();
    return;
  }
  const at = document.activeElement;
  const [head, tail] = [els[0], els[els.length - 1]];
  if (e.shiftKey && (at === head || at === box)) {
    e.preventDefault();
    tail.focus();
  } else if (!e.shiftKey && at === tail) {
    e.preventDefault();
    head.focus();
  }
}
