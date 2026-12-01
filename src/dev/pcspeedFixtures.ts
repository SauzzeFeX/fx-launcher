// Gallery fixtures for the PC speed check (PC Health > PC health). Invented hardware only.
import type { HealthCheck } from "../lib/api";
import type { PcSpeedPast, PcSpeedPreflight, PcSpeedRun, PcSpeedStatus } from "../lib/pcspeedApi";

const D = 86400;

export const PCSPEED_PREFLIGHT: PcSpeedPreflight = {
  steps: ["Graphics card link", "Memory", "Drive C:", "Drive D:", "Processor"],
  drives: [
    { drive: "C:", class: "nvme" },
    { drive: "D:", class: "hdd" },
  ],
  skipped: [{ drive: "E:", why: "E: has only 6 GB free. The check needs at least 10 GB and 10% free, so it leaves this drive alone." }],
  seconds: 110,
  text: "Writes 1 GB to each tested drive; fans will spin up.",
  blocked: null,
};

export const PCSPEED_IDLE: PcSpeedStatus = { state: "idle" };

function check(id: string, status: HealthCheck["status"], title: string, value: string, why: string, steps: string[] = [], link: HealthCheck["link"] = null): HealthCheck {
  return { id: `pcspeed-${id}`, category: "Speed check", title, value, status, why, fix: null, undo: null, link, steps };
}

/** 65 seconds of all-core work that drops by about a fifth after 40 seconds. */
const SERIES = Array.from({ length: 65 }, (_, i) => (i === 0 ? 610 : i < 40 ? 1240 - (i % 3) * 6 : 975 + (i % 4) * 5));

function run(at: number, power: PcSpeedRun["power"], memGbs: number, series: number[]): PcSpeedRun {
  return {
    v: 1,
    at,
    power,
    battery: false,
    gpu: [{ name: "Northwind Graphics N70", width: 8, maxWidth: 16, speed: 4, maxSpeed: 4 }],
    mem: { gbs: memGbs, sticks: 2, mts: 3200, kind: "ddr4", channels: 2, expectedGbs: 51.2, rated: 3200, threads: 8 },
    disks: [
      { drive: "C:", class: "nvme", writeMbs: 1620, readMbs: 2140, randomMbs: 41.5, writtenMb: 1073.7 },
      { drive: "D:", class: "hdd", writeMbs: 148, readMbs: 162, randomMbs: 0.6, writtenMb: 1073.7 },
    ],
    skipped: PCSPEED_PREFLIGHT.skipped,
    cpu: {
      threads: 12,
      single: 141,
      burst: 1236,
      series,
      perf: series.map((_, i) => (i < 40 ? 128 : 101)),
      held: series.map((_, i) => (i < 40 ? 0 : 18)),
      burstS: 5,
    },
    notes: [],
  };
}

const SPEED_STEPS = [
  "Clean the dust out of the fans and heatsinks (with the PC off and unplugged).",
  "Check that every fan spins, and that air can get in and out of the case.",
  "Laptops: plug in, and use it on a hard, flat surface so the vents stay open.",
  "Set the power mode to Best performance while you play.",
];

export function pcspeedHistory(now: number): PcSpeedPast[] {
  const latest = run(now - 2 * D, "ac", 22.8, SERIES);
  const older = run(now - 30 * D, "ac", 23.1, SERIES.map((v, i) => (i < 40 ? v : 1180)));
  return [
    {
      id: 12,
      at: latest.at,
      run: latest,
      findings: [
        check(
          "gpu-0",
          "warn",
          "Graphics card runs on 8 of its 16 lanes",
          "x8 of x16",
          "Northwind Graphics N70 is probably in a slot that gives it fewer lanes: a lower long slot, or one that shares its lanes with an M.2 drive. That can cost FPS, most of all on cards with little video memory.",
          [
            "Shut the PC down and unplug it.",
            "Move the card to the top long slot, closest to the processor (the manual often calls it PCIEX16_1 or PCIE1).",
            "If it's already there, check the manual: some boards halve that slot when certain M.2 slots are used.",
            "Run the speed check again.",
          ],
        ),
        check(
          "mem",
          "warn",
          "Memory runs like one channel",
          "23 GB/s of 51",
          "With 2 sticks the memory should run in two channels, but it moves data about as fast as one (45% of what it should). The sticks may be in two slots that share a channel. That can cost a lot of FPS.",
          [
            "Find the memory slot table in the motherboard manual. With two sticks it usually wants the 2nd and 4th slot from the processor (often called A2 and B2).",
            "Shut the PC down, unplug it, and move the sticks to those slots.",
            "Run the speed check again.",
          ],
        ),
        check("disk-C:", "good", "C: is as fast as an NVMe drive should be", "2.1 GB/s read", "Reads 2.1 GB/s in long runs and 42 MB/s in small pieces at random; writes 1.6 GB/s."),
        check(
          "disk-D:",
          "good",
          "D: is as fast as a hard drive should be",
          "162 MB/s read",
          "Reads 162 MB/s in long runs and 0.6 MB/s in small pieces at random; writes 148 MB/s. Games on an SSD load much faster.",
        ),
        check(
          "cpu",
          "warn",
          "Slows by 21% after 40 seconds: cooling or a power limit",
          "-21%",
          "Under full load on every core the processor did 21% less work by the end of the minute, and Windows reports it running slower: heat or a power limit held it back. Long gaming sessions feel this.",
          SPEED_STEPS,
          { label: "Show me", target: "ms-settings:powersleep" },
        ),
        check(
          "cpu-last",
          "warn",
          "17% slower than your last check",
          "-17%",
          "At full load for a minute it did 17% less work than in your previous check on the same power. Something changed: dust, a BIOS or Windows update, a power setting, or programs running in the background.",
          ["Run the check again with other programs closed, to rule them out.", "Clean the dust out of the fans and heatsinks (with the PC off and unplugged).", "If it started after an update, check the power mode in Settings."],
        ),
      ],
    },
    {
      id: 9,
      at: older.at,
      run: older,
      findings: [
        check("cpu", "good", "Holds its speed for a full minute", "steady", "Under full load on every core it stayed within 5% of its first seconds, so cooling and power keep up."),
      ],
    },
  ];
}
