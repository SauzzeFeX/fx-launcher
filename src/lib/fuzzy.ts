/**
 * Small fuzzy matcher: every query character must appear in order. Scores
 * favour consecutive runs and word starts. Returns -1 for no match.
 */
export function fuzzyScore(query: string, text: string): number {
  const q = query.trim().toLowerCase();
  if (!q) return 0;
  const t = text.toLowerCase();
  if (t.includes(q)) return 1000 - t.indexOf(q) * 2 - (t.length - q.length) * 0.1;
  let score = 0;
  let ti = 0;
  let run = 0;
  for (const ch of q) {
    if (ch === " ") continue;
    const idx = t.indexOf(ch, ti);
    if (idx === -1) return -1;
    const wordStart = idx === 0 || /[\s\-_:.]/.test(t[idx - 1]);
    run = idx === ti ? run + 1 : 0;
    score += 10 + run * 6 + (wordStart ? 12 : 0) - Math.min(idx - ti, 10);
    ti = idx + 1;
  }
  return score;
}

export function fuzzyFilter<T>(items: T[], query: string, text: (t: T) => string): T[] {
  if (!query.trim()) return items;
  return items
    .map((it) => ({ it, s: fuzzyScore(query, text(it)) }))
    .filter((x) => x.s >= 0)
    .sort((a, b) => b.s - a.s)
    .map((x) => x.it);
}
