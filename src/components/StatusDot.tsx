import { useEffect } from "react";
import { formatRelative } from "../lib/format";
import { LEVEL_DOT, LEVEL_WORDS, startGameStatus, useGameStatus } from "../lib/gameStatus";

/**
 * Server status on a library card. Shows only once a check has run
 * (Servers tab in PC Health); nothing at all otherwise.
 */
export default function StatusDot({ itemId, text = false }: { itemId: number; text?: boolean }) {
  useEffect(startGameStatus, []);
  const dot = useGameStatus((s) => s.overview?.dots.find((d) => d.itemId === itemId));
  if (!dot) return null;
  const words = LEVEL_WORDS[dot.level];
  const from = dot.fromPc ? " Measured from your PC, not said by the company." : dot.unofficial ? " From an unofficial source." : "";
  const label = `${dot.title}: ${words}. ${dot.summary} Checked ${formatRelative(dot.checkedAt).toLowerCase()}.${from}`;
  if (text)
    return (
      <span title={label} className="flex h-8 items-center gap-1.5 px-1 text-small text-zinc-300">
        <span aria-hidden className={`size-2 rounded-full ${LEVEL_DOT[dot.level]}`} />
        <span className="sr-only">{label}</span>
        <span aria-hidden>{dot.fromPc ? (dot.level === "ok" ? "Relays reachable" : "Relays: no answer") : `Servers: ${words.toLowerCase()}`}</span>
      </span>
    );
  return (
    <span role="img" aria-label={label} title={label} className="grid size-6 place-items-center rounded-md bg-black/55 backdrop-blur-sm">
      <span className={`size-2 rounded-full ${LEVEL_DOT[dot.level]}`} />
    </span>
  );
}
