// What the title-bar chip shows, from the build check (buildcheck.rs) and
// the app-update state. Kept free of imports so the mapping is easy to test.

/** The build_status command's answer; null until it arrives. */
export type BuildStatus = "official" | "unofficial" | "modified" | "unknown" | "dev";

export interface UpdateInfo {
  kind: "idle" | "uptodate" | "available" | "downloading" | "error";
  version?: string;
  percent?: number | null;
}

export interface Chip {
  tone: "green" | "amber" | "red" | "neutral";
  /** Short text on the chip itself. */
  label: string;
  /** The popover's heading (and the Settings badge). */
  title: string;
  /** One or two plain sentences for the popover. */
  detail: string;
  /** Red chip with an update waiting or downloading: a small amber dot on it. */
  updateDot: boolean;
  /** The popover's button. */
  action: "update" | "check" | null;
}

const GET = "Get FX Launcher from its GitHub releases page to be sure you have the real thing.";

export function chipState(build: BuildStatus | null, update: UpdateInfo): Chip | null {
  const available = update.kind === "available";
  const downloading = update.kind === "downloading";
  const action = available ? "update" : downloading ? null : "check";
  const v = update.version ? ` ${update.version}` : "";

  if (build === "modified")
    return {
      tone: "red",
      label: "Modified",
      title: "Modified build",
      detail: `This copy of FX Launcher was changed after it was released. ${GET}`,
      updateDot: available || downloading,
      action,
    };
  if (build === "unofficial")
    return {
      tone: "red",
      label: "Unofficial",
      title: "Unofficial build",
      detail: `This copy of FX Launcher wasn't signed by its release process, so it wasn't built from an official release. ${GET}`,
      updateDot: available || downloading,
      action,
    };
  // Said alongside an update, so an official copy still says so.
  const official = build === "official" ? " This copy is an official build." : "";
  if (downloading) {
    const label = update.percent == null ? "Updating…" : `Updating ${update.percent}%`;
    return {
      tone: "amber",
      label,
      title: label,
      detail: `Downloading FX Launcher${v}. It restarts by itself to finish.${official}`,
      updateDot: false,
      action: null,
    };
  }
  if (available)
    return {
      tone: "amber",
      label: "Update available",
      title: "Update available",
      detail: `FX Launcher${v} is ready to install. The app restarts to finish.${official}`,
      updateDot: false,
      action: "update",
    };
  if (build === "dev")
    return {
      tone: "neutral",
      label: "Dev",
      title: "Development build",
      detail: "Running from source. Development builds aren't signed or updated.",
      updateDot: false,
      action: null,
    };
  if (build === "official")
    return {
      tone: "green",
      label: "Official build",
      title: "Official build",
      // Only the program file is checked, so say only that.
      detail: "This copy's program file is signed by FX Launcher's release process and unchanged since release.",
      updateDot: false,
      action,
    };
  // Still checking, or the check couldn't run: say nothing rather than guess.
  return null;
}
