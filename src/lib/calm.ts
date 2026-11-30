/**
 * Calm mode: looping CSS animations (spinners, pulses, shimmer) pause while
 * FX is hidden, or while a game it launched runs and FX's window isn't
 * focused, so FX spends nothing on drawing beside the game. Sets
 * `data-calm` on <html>; the pause itself is one CSS rule in index.css.
 * Motion's JS loops aren't covered: the only one (a card's launch pulse)
 * runs just while a game is starting.
 */
import { useEffect } from "react";
import { getCurrentWindow } from "@tauri-apps/api/window";
import { useStore } from "./store";

export function useCalmMode() {
  const gameOn = useStore((s) => Object.values(s.launch).includes("running"));
  useEffect(() => {
    const root = document.documentElement;
    // The window's focus, from Tauri: the page's own focus can lag after Alt+Tab.
    let focused = document.hasFocus();
    const update = () => root.toggleAttribute("data-calm", document.hidden || (gameOn && !focused));
    const onFocus = (f: boolean) => () => ((focused = f), update());
    const [inF, outF] = [onFocus(true), onFocus(false)];
    update();
    const off = getCurrentWindow().onFocusChanged(({ payload }) => {
      focused = payload;
      update();
    });
    window.addEventListener("focus", inF);
    window.addEventListener("blur", outF);
    document.addEventListener("visibilitychange", update);
    return () => {
      off.then((f) => f()).catch(() => {});
      window.removeEventListener("focus", inF);
      window.removeEventListener("blur", outF);
      document.removeEventListener("visibilitychange", update);
      root.removeAttribute("data-calm");
    };
  }, [gameOn]);
}
