import type { Item } from "./api";

/** The categories visible apps use, A to Z, each with how many apps have it. */
export function appCategories(items: Item[]): [string, number][] {
  const counts = new Map<string, number>();
  for (const i of items) {
    if (i.kind === "app" && !i.hidden && i.category) counts.set(i.category, (counts.get(i.category) ?? 0) + 1);
  }
  return [...counts].sort(([a], [b]) => a.localeCompare(b));
}
