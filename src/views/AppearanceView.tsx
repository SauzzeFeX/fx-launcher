// The Appearance page: theme presets and manual controls on the left, and a
// preview on the right built from your own library, so a change shows on a
// hero, a panel and cards without leaving the page.
import { EYEBROW, Section, Toggle } from "../components/ui";
import Cover from "../components/Cover";
import { HeroArt } from "../components/Reel";
import { SOURCE_LABELS } from "../lib/format";
import { useStore } from "../lib/store";
import AppearanceSettings from "./AppearanceSettings";

export default function AppearanceView() {
  const settings = useStore((s) => s.settings);
  const save = useStore((s) => s.saveSettings);
  return (
    <div className="@container min-h-0 flex-1 overflow-y-auto px-8 pb-10">
      <h1 className="font-display pt-2 pb-6 text-2xl font-semibold tracking-tight text-zinc-50">Appearance</h1>
      <div className="grid items-start gap-8 @3xl:grid-cols-[minmax(0,26rem)_minmax(0,1fr)]">
        <div className="grid gap-8">
          <Section title="Theme" find="theme">
            <AppearanceSettings />
          </Section>
          <Section title="Motion">
            <Toggle
              checked={settings.reducedMotion}
              onChange={(v) => save({ reducedMotion: v })}
              label="Reduced Motion / Performance Mode"
              find="performance-mode"
              detail="Turns off card tilt, ambient glow and background blur. Useful on older GPUs or while a game is running."
            />
          </Section>
        </div>
        <Preview />
      </div>
    </div>
  );
}

/** Not interactive: buttons here are pictures of buttons. */
function Preview() {
  const items = useStore((s) => s.items);
  const selected = useStore((s) => s.selected);
  const showTitles = useStore((s) => s.settings.appearance.showCardTitles);
  const games = items.filter((i) => !i.hidden && i.kind === "game");
  const lead = games.find((i) => i.id === selected) ?? games[0];
  const cards = games.slice(0, 3);

  return (
    <section aria-label="Preview" className="grid gap-3 @3xl:sticky @3xl:top-0 @3xl:col-start-2 @3xl:row-start-1">
      <p className={EYEBROW}>Preview</p>
      <div aria-hidden className="grid gap-3">
        <div className="relative isolate grid h-56 items-end overflow-hidden rounded-xl bg-zinc-950 inner-line">
          {lead && (
            <div className="absolute inset-0 -z-20">
              <HeroArt item={lead} />
            </div>
          )}
          <div className="hero-shade pointer-events-none absolute inset-0 -z-10" />
          <div className="grid max-w-[62%] gap-2.5 p-5">
            <span className="font-mono text-cap tracking-[0.14em] text-accent-200 uppercase">
              {lead ? `${SOURCE_LABELS[lead.source] ?? lead.source} · Game` : "Game"}
            </span>
            <span className="hero-title line-clamp-2 text-4xl text-[#fff4e4]">{lead?.name ?? "Your game"}</span>
            <span className="flex gap-2">
              <span className="btn btn-primary">Play now</span>
              <span className="btn">Favorite</span>
            </span>
          </div>
        </div>

        <div className="glass grid gap-1 rounded-xl p-4">
          <span className="text-body font-semibold text-zinc-100">A panel</span>
          <span className="text-small text-zinc-400">Secondary text, at the panel opacity and blur you set.</span>
          <span className="flex items-center gap-2 pt-2">
            <span className="kbd">Ctrl</span>
            <span className="kbd">K</span>
            <span className="text-small font-semibold text-accent-300">An accent link ›</span>
          </span>
        </div>

        {cards.length > 0 && (
          <div className="grid grid-cols-[repeat(auto-fill,minmax(var(--card-min),1fr))] gap-x-4 gap-y-3">
            {cards.map((g) => (
              <div key={g.id} className="grid gap-1.5">
                <div className="relative aspect-[2/3] overflow-hidden rounded-[var(--card-radius)] bg-zinc-900 shadow-lg shadow-black/40">
                  <Cover item={g} />
                </div>
                {showTitles && <span className="truncate px-0.5 text-small font-medium text-zinc-200">{g.name}</span>}
              </div>
            ))}
          </div>
        )}
      </div>
    </section>
  );
}
