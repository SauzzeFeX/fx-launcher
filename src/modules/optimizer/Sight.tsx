import { useEffect, useState } from "react";
import { CheckCircle2, Circle } from "lucide-react";
import { api, type PerfSight, type WowAddonStatus } from "../../lib/api";
import { Section } from "../../components/ui";

interface Line {
  name: string;
  what: string;
  on: boolean;
  /** Said when it's off: why, and how to turn it on. */
  off: string;
}

/** "What FX can see on this PC": which readings a measured session gets here. Read-only: starts nothing, asks for nothing. */
export function SightCard() {
  const [sight, setSight] = useState<PerfSight | null>(null);
  const [wow, setWow] = useState<WowAddonStatus[]>([]);
  useEffect(() => {
    let alive = true;
    api
      .perfSight()
      .then((s) => alive && setSight(s))
      .catch(() => {});
    api
      .wowAddonStatus()
      .then((w) => alive && setWow(w))
      .catch(() => {});
    return () => {
      alive = false;
    };
  }, []);
  if (!sight) return null;

  const lines: Line[] = [
    {
      name: "Frame timing",
      what: "FPS, 1% lows and stutters, and what each slow frame was waiting on.",
      on: sight.frameTiming && sight.presentmon,
      off: !sight.presentmon
        ? "A file it needs (PresentMon) is missing from this copy of FX. Reinstalling FX puts it back."
        : "Turn it on with Check my PC: Windows asks once, then sign out and back in.",
    },
    {
      name: "Game connection",
      what: "Round trip and pauses in the game's incoming data, for the game's own connections. Numbers only: no addresses or contents. Windows can still refuse it when a session starts.",
      on: sight.frameTiming && !sight.laneDenied,
      off: sight.laneDenied ? "Windows refused it this time. FX tries again after it restarts." : "Comes with frame timing.",
    },
    {
      name: "Wi-Fi readings",
      what: "Signal, resends and background network searches, when the game's traffic goes over Wi-Fi. Never the network's name.",
      on: sight.wifi,
      off: "No Wi-Fi adapter found, so there's nothing to read.",
    },
  ];
  if (wow.length > 0)
    lines.push({
      name: "WoW addon",
      what: "How much time each addon takes per frame, from WoW's own profiler, and the kind of place you were in (never its name).",
      on: wow.some((w) => w.state === "installed" || w.state === "outdated"),
      off: wow.some((w) => w.state === "foreign")
        ? "Another addon already uses the FXLauncher folder name, so FX leaves it alone."
        : "Not installed. Game sessions offers it when you pick a WoW game.",
    });

  return (
    <Section title="What FX can see on this PC" find="what-fx-sees">
      <p className="-mt-1 text-small text-zinc-500">What a measured game session can include on this PC. Nothing here changes a setting.</p>
      <ul className="grid gap-2.5 rounded-xl bg-white/[0.03] px-4 py-3 inner-line">
        {lines.map((l) => (
          <li key={l.name} className="flex gap-3">
            {l.on ? (
              <CheckCircle2 size={16} className="mt-0.5 shrink-0 text-emerald-400" aria-hidden />
            ) : (
              <Circle size={16} className="mt-0.5 shrink-0 text-zinc-600" aria-hidden />
            )}
            <div className="min-w-0 text-body">
              <span className="font-medium text-zinc-100">{l.name}</span>
              <span className="text-zinc-400">{l.on ? ": available" : ": not available"}</span>
              <div className="text-small text-zinc-400">{l.what}</div>
              {!l.on && <div className="text-small text-zinc-500">{l.off}</div>}
            </div>
          </li>
        ))}
      </ul>
    </Section>
  );
}
