// Typed wrappers around the PC speed check commands in src-tauri/src/modules/pcspeed/cmds.rs.
import { invoke } from "@tauri-apps/api/core";
import type { HealthCheck } from "./api";

export type DriveClass = "nvme" | "sata-ssd" | "hdd" | "usb" | "unknown";

export interface PcSpeedSkipped {
  drive: string;
  why: string;
}

export interface PcSpeedPreflight {
  /** The steps the check runs, in order. */
  steps: string[];
  drives: { drive: string; class: DriveClass }[];
  skipped: PcSpeedSkipped[];
  /** About how long it takes. */
  seconds: number;
  /** "Writes 1 GB to each tested drive; fans will spin up." */
  text: string;
  /** Why it can't start right now. */
  blocked: string | null;
}

export type PcSpeedStatus =
  | { state: "idle" }
  | { state: "running"; steps: string[]; step: number; part: number; label: string }
  | { state: "done"; id: number }
  | { state: "stopped"; why: string };

export interface GpuLink {
  name: string;
  width: number;
  maxWidth: number;
  /** PCIe generation now and at most; 0 when unknown. */
  speed: number;
  maxSpeed: number;
}

export interface MemResult {
  gbs: number;
  sticks: number;
  mts: number;
  kind: "ddr3" | "ddr4" | "ddr5" | "lpddr" | "other" | null;
  channels: number;
  expectedGbs: number;
  rated: number | null;
  threads: number;
}

export interface DiskResult {
  drive: string;
  class: DriveClass;
  writeMbs: number;
  readMbs: number;
  randomMbs: number;
  writtenMb: number;
}

export interface CpuResult {
  threads: number;
  single: number;
  burst: number;
  series: number[];
  perf: (number | null)[];
  held: (number | null)[];
  burstS: number;
}

export interface PcSpeedRun {
  v: number;
  at: number;
  power: "ac" | "battery" | "unknown";
  battery: boolean;
  gpu: GpuLink[];
  mem: MemResult | null;
  disks: DiskResult[];
  skipped: PcSpeedSkipped[];
  cpu: CpuResult | null;
  notes: string[];
}

export interface PcSpeedPast {
  id: number;
  at: number;
  run: PcSpeedRun;
  findings: HealthCheck[];
}

export const PCSPEED_EVENT = "pcspeed-progress";

export const pcspeedApi = {
  preflight: () => invoke<PcSpeedPreflight>("pcspeed_preflight"),
  start: () => invoke<void>("pcspeed_start"),
  stop: () => invoke<void>("pcspeed_stop"),
  status: () => invoke<PcSpeedStatus>("pcspeed_status"),
  history: () => invoke<PcSpeedPast[]>("pcspeed_history"),
  remove: (id: number) => invoke<void>("pcspeed_delete", { id }),
};
