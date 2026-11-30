// Samples a cover image's accent color on a tiny offscreen canvas. Results
// are cached per URL so hovering is free after the first time.
import { hueFor } from "./format";

const cache = new Map<string, string>();
const pending = new Map<string, Promise<string | null>>();
let canvas: HTMLCanvasElement | null = null;

function rgbToHsl(r: number, g: number, b: number): [number, number, number] {
  r /= 255;
  g /= 255;
  b /= 255;
  const max = Math.max(r, g, b);
  const min = Math.min(r, g, b);
  const l = (max + min) / 2;
  if (max === min) return [0, 0, l];
  const d = max - min;
  const s = l > 0.5 ? d / (2 - max - min) : d / (max + min);
  let h = 0;
  if (max === r) h = (g - b) / d + (g < b ? 6 : 0);
  else if (max === g) h = (b - r) / d + 2;
  else h = (r - g) / d + 4;
  return [h * 60, s, l];
}

function sample(img: HTMLImageElement): string | null {
  canvas ??= document.createElement("canvas");
  const w = 24;
  const h = 36;
  canvas.width = w;
  canvas.height = h;
  const ctx = canvas.getContext("2d", { willReadFrequently: true });
  if (!ctx) return null;
  ctx.drawImage(img, 0, 0, w, h);
  let data: Uint8ClampedArray;
  try {
    data = ctx.getImageData(0, 0, w, h).data;
  } catch {
    return null; // tainted canvas
  }
  // Weight pixels by saturation and mid-lightness so the accent wins over
  // black bars and white text.
  let tr = 0,
    tg = 0,
    tb = 0,
    tw = 0;
  for (let i = 0; i < data.length; i += 4) {
    const [r, g, b, a] = [data[i], data[i + 1], data[i + 2], data[i + 3]];
    if (a < 128) continue;
    const [, s, l] = rgbToHsl(r, g, b);
    const wgt = s * s * (1 - Math.abs(l - 0.5) * 1.6) + 0.002;
    if (wgt <= 0) continue;
    tr += r * wgt;
    tg += g * wgt;
    tb += b * wgt;
    tw += wgt;
  }
  if (tw === 0) return null;
  const [hh, ss] = rgbToHsl(tr / tw, tg / tw, tb / tw);
  // Normalise into a pleasant glow: keep the hue, clamp sat/lightness.
  const sat = Math.round(Math.min(90, Math.max(35, ss * 100)));
  return `hsl(${Math.round(hh)} ${sat}% 55%)`;
}

export function fallbackColor(name: string): string {
  return `hsl(${hueFor(name)} 70% 55%)`;
}

export function accentFor(url: string | null, name: string): Promise<string> {
  if (!url) return Promise.resolve(fallbackColor(name));
  const hit = cache.get(url);
  if (hit) return Promise.resolve(hit);
  let p = pending.get(url);
  if (!p) {
    p = new Promise<string | null>((resolve) => {
      const img = new Image();
      img.crossOrigin = "anonymous";
      img.decoding = "async";
      img.onload = () => resolve(sample(img));
      img.onerror = () => resolve(null);
      img.src = url;
    });
    pending.set(url, p);
  }
  return p.then((c) => {
    pending.delete(url);
    const color = c ?? fallbackColor(name);
    cache.set(url, color);
    return color;
  });
}
