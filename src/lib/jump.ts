// Search finds features: open the page and tab a setting or tool lives on, then show it.
// openFeature() sets the store; useJump() (mounted once in App) waits for the element
// with data-find="<id>", scrolls it to the middle, focuses it and flashes it.
import { useEffect } from "react";
import { useStore, type DebloatTab, type PcTab, type SpaceTab, type View } from "./store";
import { featureById, type FindId } from "./features";

const WAIT_MS = 2000;
/** Longer while the page shows it's still loading (a spinner), e.g. Debloat reading Windows settings. */
const LOADING_MS = 10000;
const POLL_MS = 50;
const FLASH_MS = 1500;

let count = 0;

/** The store change that shows a feature's page and tab. Shared with the gallery's findcheck mode. */
export function targetState(id: FindId): { view: View; pcTab?: PcTab; debloatTab?: DebloatTab; spaceTab?: SpaceTab } {
  const { view, pcTab, tab } = featureById(id).target;
  if (view === "module:debloat") return { view, debloatTab: tab as DebloatTab };
  if (view === "module:space") return { view, spaceTab: tab as SpaceTab };
  return pcTab ? { view, pcTab } : { view };
}

/** Go to a setting or tool. A repeat pick of the same one fires again. */
export function openFeature(id: FindId) {
  useStore.getState().set({ ...targetState(id), jump: { id, n: ++count } });
}

export const findSelector = (id: FindId) => `[data-find="${id}"]`;

/** Puts back what the last flash changed; a new pick runs it first, so a quick repeat can't leave the outline on. */
let undoLast: (() => void) | null = null;

function show(el: HTMLElement) {
  undoLast?.();
  const motionOn = document.documentElement.dataset.motion !== "off";
  const behavior: ScrollBehavior = motionOn ? "smooth" : "auto";
  // Centre it, unless it's taller than most of the window: then its top (the heading) goes first.
  const centre = () => el.scrollIntoView({ block: el.getBoundingClientRect().height > window.innerHeight * 0.7 ? "start" : "center", behavior });
  centre();
  // Content above can load late (a scan, artwork) and push the target down; place it once more.
  const again = window.setTimeout(() => el.isConnected && centre(), 400);

  const made = !el.hasAttribute("tabindex") && el.tabIndex < 0;
  if (made) el.setAttribute("tabindex", "-1");
  el.focus({ preventScroll: true });

  const accent = getComputedStyle(document.documentElement).getPropertyValue("--color-accent-300").trim() || "currentColor";
  const prev = { outline: el.style.outline, offset: el.style.outlineOffset, radius: el.style.borderRadius };
  el.style.outline = `2px solid ${accent}`;
  el.style.outlineOffset = "4px";
  if (!prev.radius) el.style.borderRadius = "10px";
  // Web Animations ignore the CSS motion and calm rules, so the fade runs only when motion is on;
  // otherwise the outline holds still and goes.
  const anim =
    motionOn && typeof el.animate === "function"
      ? el.animate([{ outlineColor: accent }, { outlineColor: accent, offset: 0.6 }, { outlineColor: "transparent" }], { duration: FLASH_MS, easing: "ease-out", fill: "forwards" })
      : null;
  // A section or label made focusable only for this would keep the keyboard focus ring; hide it until focus moves on.
  const onBlur = () => {
    el.style.outline = prev.outline;
    el.removeEventListener("blur", onBlur);
  };
  const end = () => {
    window.clearTimeout(again);
    window.clearTimeout(timer);
    anim?.cancel();
    el.style.outlineOffset = prev.offset;
    el.style.borderRadius = prev.radius;
    if (made && document.activeElement === el) {
      el.style.outline = "none";
      el.addEventListener("blur", onBlur);
    } else el.style.outline = prev.outline;
    if (undoLast === end) undoLast = null;
  };
  const timer = window.setTimeout(end, FLASH_MS);
  undoLast = end;
}

/** Mount once. Shows the feature search asked for, or says why it isn't on screen. */
export function useJump() {
  const jump = useStore((s) => s.jump);
  useEffect(() => {
    if (!jump) return;
    const started = Date.now();
    let timer = 0;
    const done = () => {
      if (useStore.getState().jump === jump) useStore.getState().set({ jump: null });
    };
    const poll = () => {
      const el = document.querySelector<HTMLElement>(findSelector(jump.id));
      if (el) {
        show(el);
        done();
      } else if (Date.now() - started >= (document.querySelector(".animate-spin") ? LOADING_MS : WAIT_MS)) {
        const f = featureById(jump.id);
        useStore.getState().toast(f.missing ?? `${f.label} isn't showing right now. It lives under ${f.where}.`, "info");
        done();
      } else {
        timer = window.setTimeout(poll, POLL_MS);
      }
    };
    timer = window.setTimeout(poll, POLL_MS);
    // StrictMode runs this twice; the first run's poll stops here and the second starts fresh.
    return () => window.clearTimeout(timer);
  }, [jump]);
}
