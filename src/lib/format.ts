export function formatPlaytime(seconds: number): string {
  if (seconds < 60) return seconds > 0 ? "<1m" : "";
  const h = Math.floor(seconds / 3600);
  const m = Math.floor((seconds % 3600) / 60);
  if (h === 0) return `${m}m`;
  if (h >= 100) return `${h}h`;
  return m ? `${h}h ${m}m` : `${h}h`;
}

export function formatRelative(unix: number | null): string {
  if (!unix) return "Never";
  const diff = Date.now() / 1000 - unix;
  if (diff < 60) return "Just now";
  if (diff < 3600) return `${Math.floor(diff / 60)}m ago`;
  if (diff < 86400) return `${Math.floor(diff / 3600)}h ago`;
  if (diff < 86400 * 30) return `${Math.floor(diff / 86400)}d ago`;
  return new Date(unix * 1000).toLocaleDateString();
}

/** When something happened: "3:05 PM" today, "Nov 27, 3:05 PM" this year, else with the year. Takes milliseconds. */
export function formatWhen(ms: number): string {
  const d = new Date(ms);
  const now = new Date(Date.now());
  const time = d.toLocaleTimeString([], { hour: "numeric", minute: "2-digit" });
  if (d.toDateString() === now.toDateString()) return time;
  const day = d.toLocaleDateString([], { month: "short", day: "numeric", year: d.getFullYear() === now.getFullYear() ? undefined : "numeric" });
  return `${day}, ${time}`;
}

/** Stable 32-bit hash for deterministic colors. */
export function hash(s: string): number {
  let h = 2166136261;
  for (let i = 0; i < s.length; i++) {
    h ^= s.charCodeAt(i);
    h = Math.imul(h, 16777619);
  }
  return h >>> 0;
}

export function hueFor(name: string): number {
  return hash(name) % 360;
}

export function monogram(name: string): string {
  const words = name
    .replace(/[^\p{L}\p{N}\s]/gu, " ")
    .split(/\s+/)
    .filter(Boolean);
  if (words.length === 0) return "?";
  if (words.length === 1) return words[0].slice(0, 2).toUpperCase();
  return (words[0][0] + words[1][0]).toUpperCase();
}

export const SOURCE_LABELS: Record<string, string> = {
  steam: "Steam",
  epic: "Epic",
  gog: "GOG",
  battlenet: "Battle.net",
  riot: "Riot",
  ubisoft: "Ubisoft",
  ea: "EA",
  startmenu: "Start Menu",
  folder: "Folder",
  manual: "Manual",
};
