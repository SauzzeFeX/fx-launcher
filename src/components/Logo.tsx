// FX Launcher mark. Same drawing as src-tauri/app-icon.svg (the app icon).
export default function Logo({ size = 16, className = "" }: { size?: number; className?: string }) {
  return (
    <svg viewBox="0 0 512 512" width={size} height={size} className={className} aria-hidden="true">
      <defs>
        <linearGradient id="fx-logo-g" x1="0" y1="0" x2="1" y2="1">
          <stop offset="0" stopColor="#a78bfa" />
          <stop offset="1" stopColor="#22d3ee" />
        </linearGradient>
      </defs>
      <rect x="16" y="16" width="480" height="480" rx="112" fill="#141320" />
      <rect x="16.5" y="16.5" width="479" height="479" rx="111.5" fill="none" stroke="#ffffff" strokeOpacity="0.14" />
      <g fill="none" stroke="url(#fx-logo-g)" strokeWidth="46" strokeLinecap="round" strokeLinejoin="round">
        <path d="M132 364V148h104M132 252h82" />
        <path d="M286 148l100 216M386 148L286 364" />
      </g>
    </svg>
  );
}
