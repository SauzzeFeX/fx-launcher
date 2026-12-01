// Generates .github/assets/roadmap.svg, the animated roadmap in the README.
// Edit the lanes below (status: done | active | blocked | planned | proposed), then run:
//   node scripts/roadmap-svg.cjs
const fs = require('fs');
const path = require('path');
const out = process.argv[2] || path.join(__dirname, '..', '.github', 'assets', 'roadmap.svg');

const W = 1280, H = 690;
const X0 = 310, X1 = 1190;
const FONT = "Segoe UI, Inter, Helvetica, Arial, sans-serif";
const SERIF = "Georgia, 'Times New Roman', serif";
const MONO = "Cascadia Code, Consolas, ui-monospace, monospace";
const esc = s => s.replace(/&/g, '&amp;').replace(/</g, '&lt;');

// status: done | active | blocked | planned | proposed
const lanes = [
  { title: 'Interface', sub: '7 done · 1 proposed', frac: 7 / 8, y: 196, stops: [
    ['C1', 'done', 'Shared', 'building blocks'],
    ['C2', 'done', 'Four', 'performance tabs'],
    ['C3', 'done', 'Accessibility', '& clear states'],
    ['C4', 'done', 'Motion &', 'calm mode'],
    ['D1', 'done', 'Smoother', 'dock'],
    ['M', 'done', 'Marquee', 'redesign'],
    ['FIND', 'done', 'Search finds', 'settings'],
    ['NEXT', 'proposed', 'Interface', 'polish pass'],
  ]},
  { title: 'Performance insight', sub: '8 done · 1 proposed', frac: 8 / 9, y: 328, stops: [
    ['A1', 'done', 'Latency &', 'frame-gen label'],
    ['A3', 'done', 'Warm-up', '& drift'],
    ['A2', 'done', 'Change', 'ledger'],
    ['A7', 'done', 'Background', 'apps'],
    ['A4', 'done', 'Stutter', 'signs'],
    ['A5', 'done', 'Workload', 'types'],
    ['A6', 'done', 'Smoothness', 'budget'],
    ['PCS', 'done', 'PC speed', 'check'],
    ['NEXT', 'proposed', 'Per-frame', 'CPU vs GPU'],
  ]},
  { title: 'Network', sub: '5 done · 2 gathering data · 1 blocked', frac: 5.5 / 9, y: 460, stops: [
    ['W1', 'done', 'Wi-Fi', 'sensing'],
    ['W2', 'done', 'Connection', 'lane'],
    ['W0', 'done', 'Wi-Fi', 'self-test'],
    ['CONN', 'done', 'Your', 'connection'],
    ['SRV', 'done', 'Game server', 'status'],
    ['W3', 'active', 'Scans vs', 'stalls'],
    ['W4', 'active', 'Wi-Fi', 'scan hold'],
    ['NET', 'blocked', 'Speed', 'test'],
    ['W5', 'planned', 'Network', 'judge'],
  ]},
  { title: 'Learning from your play', sub: 'learning now · 4 waiting on it', frac: 0.5 / 5, y: 592, stops: [
    ['G0', 'active', 'Normal range', 'per game'],
    ['P2', 'planned', 'Regression', 'alerts'],
    ['P3', 'planned', 'Safe fixes,', 'auto-undo'],
    ['P4', 'planned', 'In-session', 'A/B tests'],
    ['P5', 'planned', 'Learns what', 'works for you'],
  ]},
];

const css = `
  .lane { animation: fadeUp .7s ease-out backwards; }
  .pop { transform-box: fill-box; transform-origin: center; animation: pop .55s cubic-bezier(.34,1.56,.64,1) backwards; }
  .lbl { animation: fade .6s ease-out backwards; }
  .bar { transform-box: fill-box; transform-origin: 0 50%; animation: grow 1.4s cubic-bezier(.22,1,.36,1) backwards; }
  .comet { stroke-dasharray: 90 1000; animation: comet 3.8s linear infinite; }
  .flow { animation: flow 1.1s linear infinite; }
  .pulse { transform-box: fill-box; transform-origin: center; animation: pulse 2.2s ease-out infinite; }
  .pulse.b { animation-delay: 1.1s; }
  .spin { transform-box: fill-box; transform-origin: center; animation: spin 9s linear infinite; }
  .breathe { animation: breathe 2.6s ease-in-out infinite; }
  .bob { animation: bob 2.6s ease-in-out infinite; }
  .drift { animation: drift 16s ease-in-out infinite alternate; }
  .shine { animation: shine 6s ease-in-out infinite; }
  @keyframes fadeUp { from { transform: translateY(6px); } }
  @keyframes fade { from { opacity: .45; } }
  @keyframes pop { from { opacity: .5; transform: scale(.55); } }
  @keyframes grow { from { transform: scaleX(.2); } }
  @keyframes comet { from { stroke-dashoffset: 90; } to { stroke-dashoffset: -1000; } }
  @keyframes flow { to { stroke-dashoffset: -28; } }
  @keyframes pulse { from { opacity: .75; transform: scale(1); } to { opacity: 0; transform: scale(2.7); } }
  @keyframes spin { to { transform: rotate(360deg); } }
  @keyframes breathe { 0%, 100% { opacity: .25; } 50% { opacity: .9; } }
  @keyframes bob { 0%, 100% { transform: translateY(0); } 50% { transform: translateY(-3px); } }
  @keyframes drift { to { transform: translate(260px, 60px); } }
  @keyframes shine { 0%, 100% { opacity: .55; } 50% { opacity: 1; } }
  @media (prefers-reduced-motion: reduce) {
    * { animation: none !important; }
    .comet { opacity: 0; }
  }`;

let s = '';
s += `<svg xmlns="http://www.w3.org/2000/svg" width="${W}" height="${H}" viewBox="0 0 ${W} ${H}" role="img" aria-labelledby="t d">\n`;
s += `<title id="t">FX Launcher roadmap</title>\n`;
s += `<desc id="d">Four tracks. Interface: 7 steps done, including the Marquee redesign and search that finds settings; a polish pass proposed. Performance insight: 8 steps done, including the PC speed check; per-frame CPU vs GPU proposed. Network: Wi-Fi sensing, connection lane, Wi-Fi self-test, Your connection and game server status done; scans vs stalls is gathering evidence; the scan hold is built, off by default, and gathering evidence through Wi-Fi logs players can share; the speed test is built but blocked, because Cloudflare's test server refuses its requests; network judge planned. Learning from your play: the per-game normal range is being learned now; regression alerts, safe fixes with auto-undo, A/B tests and learning what works wait on it.</desc>\n`;
s += `<style>${css}\n</style>\n<defs>
  <linearGradient id="g" x1="0" y1="0" x2="1" y2="1"><stop offset="0" stop-color="#f6d3b0"/><stop offset="1" stop-color="#c9814f"/></linearGradient>
  <linearGradient id="gt" gradientUnits="userSpaceOnUse" x1="${X0}" y1="0" x2="${X1}" y2="0"><stop offset="0" stop-color="#edb98b"/><stop offset="1" stop-color="#c9814f"/></linearGradient>
  <linearGradient id="gl" x1="0" y1="0" x2="1" y2="0"><stop offset="0" stop-color="#edb98b"/><stop offset="1" stop-color="#c9814f"/></linearGradient>
  <radialGradient id="glowA" cx="0.5" cy="0.5" r="0.5"><stop offset="0" stop-color="#edb98b" stop-opacity="0.16"/><stop offset="1" stop-color="#edb98b" stop-opacity="0"/></radialGradient>
  <radialGradient id="glowB" cx="0.5" cy="0.5" r="0.5"><stop offset="0" stop-color="#c9814f" stop-opacity="0.12"/><stop offset="1" stop-color="#c9814f" stop-opacity="0"/></radialGradient>
  <pattern id="grid" width="40" height="40" patternUnits="userSpaceOnUse"><path d="M40 0H0V40" fill="none" stroke="#ffffff" stroke-opacity="0.035"/></pattern>
  <filter id="soft" x="-50%" y="-50%" width="200%" height="200%"><feGaussianBlur stdDeviation="3"/></filter>
  <filter id="glow" x="-100%" y="-100%" width="300%" height="300%"><feGaussianBlur stdDeviation="5" result="b"/><feMerge><feMergeNode in="b"/><feMergeNode in="SourceGraphic"/></feMerge></filter>
  <clipPath id="frame"><rect width="${W}" height="${H}" rx="24"/></clipPath>
</defs>
<g clip-path="url(#frame)">
  <rect width="${W}" height="${H}" fill="#111110"/>
  <rect width="${W}" height="${H}" fill="url(#grid)"/>
  <g class="drift"><circle cx="220" cy="120" r="420" fill="url(#glowA)"/></g>
  <circle cx="1120" cy="640" r="380" fill="url(#glowB)"/>
`;

// header
s += `  <g class="lane">
    <text x="48" y="76" font-family="${SERIF}" font-size="40" fill="#f7f0e4" letter-spacing="-0.5">Roadmap</text>
    <text x="50" y="104" font-family="${FONT}" font-size="17" fill="#bcb1a2">What's done, what's being built now, and what's next.</text>
  </g>\n`;

// legend
// Only statuses that appear on the map are listed.
const used = new Set(lanes.flatMap(L => L.stops.map(st => st[1])));
const legend = [['done', 'Done'], ['active', 'In progress'], ['blocked', 'Blocked'], ['planned', 'Planned'], ['proposed', 'Awaiting OK']].filter(([st]) => used.has(st));
let lx = 1232 - legend.reduce((w, [, name]) => w + 40 + name.length * 7.4, 0) + 10;
s += `  <g class="lane" style="animation-delay:.15s" font-family="${FONT}" font-size="14" fill="#e3d9ca">\n`;
for (const [st, name] of legend) {
  s += `    <g transform="translate(${lx} 84)">${dot(st, 7, false)}<text x="14" y="5">${name}</text></g>\n`;
  lx += 40 + name.length * 7.4;
}
s += `  </g>\n`;

let delay = 0.25;
for (const [li, L] of lanes.entries()) {
  const n = L.stops.length;
  const xs = L.stops.map((_, i) => Math.round(X0 + (i * (X1 - X0)) / (n - 1)));
  const y = L.y;
  const laneDelay = 0.2 + li * 0.18;
  s += `  <g class="lane" style="animation-delay:${laneDelay.toFixed(2)}s">\n`;
  s += `    <rect x="24" y="${y - 60}" width="${W - 48}" height="120" rx="18" fill="#ffffff" fill-opacity="0.022" stroke="#ffffff" stroke-opacity="0.06"/>\n`;
  s += `    <text x="48" y="${y - 6}" font-family="${FONT}" font-size="18" font-weight="650" fill="#f7f0e4">${esc(L.title)}</text>\n`;
  s += `    <text x="48" y="${y + 17}" font-family="${FONT}" font-size="13" fill="#bcb1a2">${esc(L.sub)}</text>\n`;
  s += `    <rect x="48" y="${y + 28}" width="180" height="5" rx="2.5" fill="#ffffff" fill-opacity="0.08"/>\n`;
  s += `    <rect class="bar" style="animation-delay:${(laneDelay + 0.3).toFixed(2)}s" x="48" y="${y + 28}" width="${Math.max(6, Math.round(180 * L.frac))}" height="5" rx="2.5" fill="url(#gl)"/>\n`;

  // track: solid up to the last done/active stop reached in order, dashed after
  let reach = -1;
  for (let i = 0; i < n; i++) { if (L.stops[i][1] === 'done' || L.stops[i][1] === 'active') reach = i; else break; }
  if (reach > 0) {
    s += `    <line x1="${xs[0]}" y1="${y}" x2="${xs[reach]}" y2="${y}" stroke="url(#gt)" stroke-width="4" stroke-linecap="round" class="shine"/>\n`;
    s += `    <path class="comet" pathLength="1000" d="M${xs[0]} ${y}H${xs[reach]}" stroke="#ffffff" stroke-width="4" stroke-linecap="round" fill="none" filter="url(#soft)" style="animation-delay:${(li * 0.9).toFixed(1)}s"/>\n`;
  }
  const from = Math.max(reach, 0);
  if (from < n - 1) {
    const nextProposed = L.stops[from + 1][1] === 'proposed';
    s += `    <line class="flow" x1="${xs[from]}" y1="${y}" x2="${xs[n - 1]}" y2="${y}" stroke="${nextProposed ? '#d9cbb5' : '#5a5249'}" stroke-opacity="${nextProposed ? 0.7 : 1}" stroke-width="3" stroke-dasharray="6 8" stroke-linecap="round"/>\n`;
  }

  for (const [i, [code, st, l1, l2]] of L.stops.entries()) {
    const x = xs[i];
    const d = (delay += 0.07);
    s += `    <g transform="translate(${x} ${y})">\n`;
    if (st === 'active') {
      s += `      <circle class="pulse" r="12" fill="none" stroke="#6ee7b7" stroke-width="2"/><circle class="pulse b" r="12" fill="none" stroke="#6ee7b7" stroke-width="2"/>\n`;
    }
    if (st === 'blocked') s += `      <circle class="breathe" r="19" fill="#ef4444" fill-opacity="0.25" filter="url(#soft)"/>\n`;
    if (st === 'proposed') s += `      <circle class="spin" r="17" fill="none" stroke="#d9cbb5" stroke-opacity="0.8" stroke-width="1.5" stroke-dasharray="4 5"/>\n`;
    s += `      <g class="pop" style="animation-delay:${d.toFixed(2)}s">${dot(st, 12, true)}</g>\n`;
    s += `    </g>\n`;
    // code label / NOW pill
    if (st === 'active') {
      const label = `${code} · NOW`;
      const w = 18 + label.length * 7.2;
      s += `    <g transform="translate(${x} ${y - 36})"><g class="bob"><rect x="${-w / 2}" y="-12" width="${w}" height="20" rx="10" fill="#065f46" stroke="#6ee7b7" stroke-opacity="0.6" filter="url(#glow)"/><text y="3" text-anchor="middle" font-family="${FONT}" font-size="11.5" font-weight="700" fill="#ffffff" letter-spacing="0.6">${label}</text></g></g>\n`;
    } else {
      const col = st === 'blocked' ? '#fca5a5' : st === 'proposed' ? '#f7f0e4' : '#7d7266';
      s += `    <text class="lbl" style="animation-delay:${d.toFixed(2)}s" x="${x}" y="${y - 26}" text-anchor="middle" font-family="${MONO}" font-size="11.5" fill="${col}" letter-spacing="0.5">${code}</text>\n`;
    }
    const nameCol = st === 'planned' ? '#bcb1a2' : '#ede4d6';
    s += `    <text class="lbl" style="animation-delay:${(d + 0.1).toFixed(2)}s" x="${x}" y="${y + 33}" text-anchor="middle" font-family="${FONT}" font-size="13.5" fill="${nameCol}"><tspan x="${x}">${esc(l1)}</tspan><tspan x="${x}" dy="17">${esc(l2)}</tspan></text>\n`;
  }
  s += `  </g>\n`;
}

s += `  <text x="${W - 40}" y="${H - 18}" text-anchor="end" font-family="${FONT}" font-size="12" fill="#5a5249">Updated ${new Date().toLocaleDateString('en-GB', { day: 'numeric', month: 'short', year: 'numeric' })} · details below</text>\n`;
s += `</g>\n<rect x="0.5" y="0.5" width="${W - 1}" height="${H - 1}" rx="23.5" fill="none" stroke="#ffffff" stroke-opacity="0.08"/>\n</svg>\n`;

function dot(st, r, big) {
  const k = r / 12;
  switch (st) {
    case 'done':
      return `<circle r="${r}" fill="url(#g)"/><path d="M${-5 * k} ${0.5 * k}l${3.5 * k} ${3.5 * k}l${6.5 * k} ${-7 * k}" fill="none" stroke="#111110" stroke-width="${2.6 * k}" stroke-linecap="round" stroke-linejoin="round"/>`;
    case 'active':
      return `<circle r="${r}" fill="#064e3b" stroke="#6ee7b7" stroke-width="${2.5 * k}"/><circle r="${4 * k}" fill="#a7f3d0"/>`;
    case 'blocked':
      return `<circle r="${r}" fill="#450a0a" stroke="#f87171" stroke-width="${2.5 * k}"/><path d="M0 ${-5 * k}V${1 * k}" stroke="#fecaca" stroke-width="${2.6 * k}" stroke-linecap="round"/><circle cy="${5 * k}" r="${1.5 * k}" fill="#fecaca"/>`;
    case 'planned':
      return `<circle r="${r}" fill="#1e1c19" stroke="#7d7266" stroke-width="${2.2 * k}"/>`;
    case 'proposed':
      return `<circle r="${r}" fill="#2a2620" stroke="#d9cbb5" stroke-width="${2.2 * k}"/><circle r="${3 * k}" fill="#f7f0e4"/>`;
  }
}

fs.writeFileSync(out, s);
console.log('wrote', out, s.length, 'bytes');
