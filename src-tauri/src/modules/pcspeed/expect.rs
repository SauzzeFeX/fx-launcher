//! Findings: what a run's numbers mean, as PC health cards. Worked out each
//! time a run is shown, so stored runs follow any change here.
//!
//! Every threshold in this file is a first guess, not yet checked against
//! enough real PCs; the page says so under Details. They should be revisited
//! as hand checks on known hardware come in.

use crate::modules::health::{Action, HealthCheck};

use super::cpu::CpuResult;
use super::disk::{Class, DiskResult};
use super::mem::{Kind, MemResult};
use super::{gpu, Run};

const CAT: &str = "Speed check";

/// Lowest speeds (MB/s) a healthy drive of each kind should reach in this
/// check (one request at a time, 4 MB sequential, 4 KB random). First guesses.
pub struct Floor {
    pub read: f64,
    pub random: f64,
}

pub const NVME: Floor = Floor { read: 1000.0, random: 25.0 };
pub const SATA_SSD: Floor = Floor { read: 300.0, random: 12.0 };
pub const HDD: Floor = Floor { read: 60.0, random: 0.2 };

/// A full-load slowdown of this share or more is a finding. First guess.
const SLOWDOWN: f64 = 0.10;
/// "% Processor Performance" under this at the end of the minute: running
/// below rated speed, which a healthy processor doesn't under load. First guess.
const BELOW_RATED: f64 = 95.0;
/// Windows reports a performance limit of more than this many points. First guess.
const HELD: f64 = 5.0;
/// Slower than the last check on the same power by this share: a finding. First guess.
const VS_LAST: f64 = 0.15;
/// Measured memory traffic under this share of channels × speed × 8 bytes
/// looks like one channel where two were expected. First guess: one channel
/// gives about half of what two do, and a copy rarely reaches the theory.
const ONE_CHANNEL: f64 = 0.42;

fn card(id: &str, title: &str, value: impl Into<String>, status: &str, why: impl Into<String>) -> HealthCheck {
    HealthCheck {
        id: format!("pcspeed-{id}"),
        category: CAT.into(),
        title: title.into(),
        value: value.into(),
        status: status.into(),
        why: why.into(),
        fix: None,
        undo: None,
        link: None,
        steps: Vec::new(),
    }
}

fn with_steps(mut c: HealthCheck, steps: &[&str]) -> HealthCheck {
    c.steps = steps.iter().map(|s| s.to_string()).collect();
    c
}

fn with_link(mut c: HealthCheck, label: &str, target: &str) -> HealthCheck {
    debug_assert!(crate::modules::health::link_allowed(target));
    c.link = Some(Action { label: label.into(), target: target.into() });
    c
}

/// "3.1 GB/s", "420 MB/s", "1.4 MB/s".
pub fn speed_text(mbs: f64) -> String {
    if mbs >= 1000.0 {
        format!("{:.1} GB/s", mbs / 1000.0)
    } else if mbs >= 10.0 {
        format!("{mbs:.0} MB/s")
    } else {
        format!("{mbs:.1} MB/s")
    }
}

fn pct(share: f64) -> String {
    format!("{:.0}%", share * 100.0)
}

fn mean(v: impl Iterator<Item = f64>) -> Option<f64> {
    let (n, sum) = v.fold((0usize, 0.0), |(n, s), x| (n + 1, s + x));
    (n > 0).then(|| sum / n as f64)
}

/// All findings for `run`; `older` are the runs before it, newest first.
pub fn findings(run: &Run, older: &[&Run]) -> Vec<HealthCheck> {
    let mut out = Vec::new();
    out.extend(run.gpu.iter().enumerate().map(|(i, l)| gpu_card(i, l, run.battery)));
    if let Some(m) = &run.mem {
        out.extend(mem_cards(m));
    }
    out.extend(run.disks.iter().map(disk_card));
    if let Some(c) = &run.cpu {
        out.extend(cpu_cards(c, run, older));
    }
    out
}

// ---------- graphics card ----------

fn gpu_card(i: usize, l: &gpu::Link, battery: bool) -> HealthCheck {
    let id = format!("gpu-{i}");
    let gen = gpu::gen_text(l.speed).map(|g| format!(", {g} right now")).unwrap_or_default();
    if l.width >= l.max_width {
        return card(&id, "Graphics card uses all its lanes", format!("x{}", l.width), "good",
            format!("{} is linked with every lane it can use (x{}{gen}). The link's speed drops while the card idles to save power, which is normal.", l.name, l.width));
    }
    let value = format!("x{} of x{}", l.width, l.max_width);
    if battery {
        return card(&id, "Graphics card link", value, "info",
            format!("{} uses {} of its {} lanes. Laptops are often wired this way, so there's nothing to change.", l.name, l.width, l.max_width));
    }
    with_steps(
        card(&id, &format!("Graphics card runs on {} of its {} lanes", l.width, l.max_width), value, "warn",
            format!("{} is probably in a slot that gives it fewer lanes: a lower long slot, or one that shares its lanes with an M.2 drive. That can cost FPS, most of all on cards with little video memory.", l.name)),
        &[
            "Shut the PC down and unplug it.",
            "Move the card to the top long slot, closest to the processor (the manual often calls it PCIEX16_1 or PCIE1).",
            "If it's already there, check the manual: some boards halve that slot when certain M.2 slots are used.",
            "Run the speed check again.",
        ],
    )
}

// ---------- memory ----------

const XMP_STEPS: &[&str] = &[
    "Restart the PC and press the BIOS key as it starts (usually Delete or F2; it's shown briefly on screen).",
    "Look for a setting called XMP, DOCP, EXPO or \"Memory profile\" (often on the main page or under \"Ai Tweaker\" / \"OC\").",
    "Set it to Profile 1, then save and exit (usually F10).",
    "If the PC fails to start, it will usually reset itself after a few tries. Then leave the setting off.",
];

fn mem_cards(m: &MemResult) -> Vec<HealthCheck> {
    let measured = format!("{:.0} GB/s", m.gbs);
    if m.expected_gbs <= 0.0 {
        return vec![card("mem", "Memory speed", measured, "info", "Windows didn't say how fast the memory runs, so FX can't compare it with what it should carry.")];
    }
    let ratio = m.gbs / m.expected_gbs;
    let value = format!("{measured} of {:.0}", m.expected_gbs);
    let mut out = Vec::new();
    if m.kind == Some(Kind::Lpddr) {
        out.push(card("mem", "Memory speed", measured, "info",
            "This memory is soldered to the board (laptop memory), and its channels can't be read, so FX shows the speed without judging it."));
        return out;
    }
    let ok = ratio >= ONE_CHANNEL || m.channels < 2;
    if m.channels < 2 {
        out.push(card("mem", "Memory speed", value, "info",
            format!("Moves {measured}, about what one stick in one channel carries at {} MT/s. A second matching stick would double it (see \"Single memory stick\" under Check my PC).", m.mts)));
    } else if ok {
        out.push(card("mem", "Memory runs in two channels", value, "good",
            format!("Moves {measured}, in line with {} sticks at {} MT/s in two channels.", m.sticks, m.mts)));
    } else if m.sticks >= 4 {
        out.push(card("mem", "Memory is slower than expected", value, "info",
            format!("Moves {measured}, {} of what {} sticks at {} MT/s should carry. With four or more sticks FX can't tell why. Run the check again when the PC is quiet.", pct(ratio), m.sticks, m.mts)));
    } else {
        out.push(with_steps(
            card("mem", "Memory runs like one channel", value, "warn",
                format!("With {} sticks the memory should run in two channels, but it moves data about as fast as one ({} of what it should). The sticks may be in two slots that share a channel. That can cost a lot of FPS.", m.sticks, pct(ratio))),
            &[
                "Find the memory slot table in the motherboard manual. With two sticks it usually wants the 2nd and 4th slot from the processor (often called A2 and B2).",
                "Shut the PC down, unplug it, and move the sticks to those slots.",
                "Run the speed check again.",
            ],
        ));
    }
    // Rated speed unknown (health.rs compares it when the part number parses):
    // say what the speed means when the copy confirms the sticks deliver it.
    if m.rated.is_none() && m.mts > 0 && ok {
        let (standard_top, standard_low) = match m.kind {
            Some(Kind::Ddr3) => (1600, 1333),
            Some(Kind::Ddr4) => (3200, 2666),
            Some(Kind::Ddr5) => (5600, 4800),
            _ => (0, 0),
        };
        if standard_top > 0 && m.mts > standard_top {
            out.push(card("xmp", "Memory runs at its XMP speed", format!("{} MT/s", m.mts), "good",
                "That's faster than the standard speed for this kind of memory, so XMP (or EXPO) is on, and the measured speed shows the memory delivers it."));
        } else if standard_low > 0 && m.mts <= standard_low {
            out.push(with_steps(
                card("xmp", "Memory runs at the standard speed", format!("{} MT/s", m.mts), "info",
                    format!("FX couldn't read the memory's rated speed from its part number. If it's sold as faster than {} MT/s (the box or the sticker on the stick says), switch on XMP in the BIOS for a noticeable FPS boost.", m.mts)),
                XMP_STEPS,
            ));
        }
    }
    out
}

// ---------- drives ----------

fn floor(c: Class) -> Option<(&'static Floor, &'static str)> {
    match c {
        Class::Nvme => Some((&NVME, "NVMe drive")),
        Class::SataSsd => Some((&SATA_SSD, "SATA SSD")),
        Class::Hdd => Some((&HDD, "hard drive")),
        Class::Usb | Class::Unknown => None,
    }
}

fn disk_card(d: &DiskResult) -> HealthCheck {
    let id = format!("disk-{}", d.drive);
    let numbers = format!(
        "Reads {} in long runs and {} in small pieces at random; writes {}.",
        speed_text(d.read_mbs),
        speed_text(d.random_mbs),
        speed_text(d.write_mbs)
    );
    let value = format!("{} read", speed_text(d.read_mbs));
    let Some((f, name)) = floor(d.class) else {
        let what = if d.class == Class::Usb { "This is a USB drive" } else { "Windows doesn't say what kind of drive this is" };
        return card(&id, &format!("Speed of {}", d.drive), value, "info", format!("{numbers} {what}, so FX shows the numbers without judging them."));
    };
    let steps: &[&str] = match d.class {
        Class::Nvme => &[
            "Keep at least 15% of the drive free: many drives slow down when nearly full.",
            "Check which M.2 slot it's in: the motherboard manual lists slots that run slower or share lanes with other parts.",
            "A hot drive slows itself down: make sure air reaches it, or fit the heatsink that came with the board.",
            "Check the drive's health and firmware with its maker's free tool.",
        ],
        Class::SataSsd => &[
            "Keep at least 15% of the drive free: many drives slow down when nearly full.",
            "Plug it into a SATA port on the motherboard itself, and try another SATA cable.",
            "Check the drive's health and firmware with its maker's free tool.",
        ],
        _ => &[
            "Hard drives slow down as they fill up: keep at least 15% free.",
            "Check its health with the maker's free tool: a failing drive often slows down first.",
        ],
    };
    if d.read_mbs < f.read {
        let like = if d.class == Class::Nvme && d.read_mbs >= SATA_SSD.read {
            "reads like a SATA drive"
        } else if d.class != Class::Hdd && d.read_mbs < SATA_SSD.read {
            "reads like a hard drive"
        } else {
            "reads slower than it should"
        };
        return with_steps(
            card(&id, &format!("This {name} {like}"), format!("{} {}", d.drive, value), "warn",
                format!("{numbers} A healthy {name} reads at least {} in this check, so games on {} load slower than they could.", speed_text(f.read), d.drive)),
            steps,
        );
    }
    if d.random_mbs < f.random {
        return with_steps(
            card(&id, &format!("{} is slow at small reads", d.drive), format!("{} random", speed_text(d.random_mbs)), "warn",
                format!("{numbers} A healthy {name} reads small pieces at least at {}. Games load many small files, so they load slower here.", speed_text(f.random))),
            steps,
        );
    }
    let extra = if d.class == Class::Hdd { " Games on an SSD load much faster." } else { "" };
    let a_name = if d.class == Class::Nvme { "an NVMe drive".to_string() } else { format!("a {name}") };
    card(&id, &format!("{} is as fast as {a_name} should be", d.drive), value, "good", format!("{numbers}{extra}"))
}

// ---------- processor ----------

/// Work per second over the last ten seconds (or the last third, if shorter).
pub fn end_of(c: &CpuResult) -> Option<f64> {
    let s = &c.series;
    let n = 10.min(s.len().div_ceil(3)).max(1);
    mean(s.iter().rev().take(n).copied()).filter(|_| s.len() > c.burst_s as usize)
}

/// Seconds from the start of the all-thread burst until the rolling 3 s
/// throughput fell halfway from the burst to the end.
fn slowed_at(c: &CpuResult, end: f64) -> usize {
    let mark = c.burst - (c.burst - end) / 2.0;
    let s = &c.series;
    (2..s.len()).find(|&i| (s[i - 2] + s[i - 1] + s[i]) / 3.0 < mark).map_or(s.len(), |i| i + 1)
}

fn cpu_cards(c: &CpuResult, run: &Run, older: &[&Run]) -> Vec<HealthCheck> {
    let mut out = Vec::new();
    let Some(end) = end_of(c).filter(|_| c.burst > 0.0) else { return out };
    let drop = (1.0 - end / c.burst).max(0.0);
    let burst_n = c.burst_s as usize;
    let tail_n = 10.min(c.series.len().div_ceil(3)).max(1);
    let avg = |v: &[Option<f64>], from: usize, to: usize| mean(v.get(from..to.min(v.len())).unwrap_or(&[]).iter().flatten().copied());
    let perf_burst = avg(&c.perf, 1, burst_n);
    let perf_end = avg(&c.perf, c.perf.len().saturating_sub(tail_n), c.perf.len());
    let held_end = avg(&c.held, c.held.len().saturating_sub(tail_n), c.held.len());

    // Against the last check on the same power.
    let last = older.iter().find(|r| r.power == run.power).and_then(|r| r.cpu.as_ref()).and_then(end_of);
    let vs_last = last.map(|l| end / l - 1.0);
    let same_as_last = match vs_last {
        Some(v) if v.abs() < VS_LAST => " About the same as your last check.",
        _ => "",
    };

    if drop >= SLOWDOWN {
        let at = slowed_at(c, end);
        let title = format!("Slows by {} after {at} seconds", pct(drop));
        let held = held_end.is_some_and(|h| h > HELD);
        let below_rated = perf_end.is_some_and(|e| e < BELOW_RATED);
        let settled = match (perf_burst, perf_end) {
            (Some(b), Some(e)) => e < b * 0.92,
            _ => false,
        };
        if held || below_rated {
            out.push(with_link(
                with_steps(
                    card("cpu", &format!("{title}: cooling or a power limit"), format!("-{}", pct(drop)), "warn",
                        format!("Under full load on every core the processor did {} less work by the end of the minute, and Windows reports it running slower: heat or a power limit held it back. Long gaming sessions feel this.{same_as_last}", pct(drop))),
                    &[
                        "Clean the dust out of the fans and heatsinks (with the PC off and unplugged).",
                        "Check that every fan spins, and that air can get in and out of the case.",
                        "Laptops: plug in, and use it on a hard, flat surface so the vents stay open.",
                        "Set the power mode to Best performance while you play.",
                    ],
                ),
                "Show me",
                "ms-settings:powersleep",
            ));
        } else if settled {
            out.push(card("cpu", &format!("{title}: settles at its long-run speed"), format!("-{}", pct(drop)), "info",
                format!("Under full load it did {} less work by the end of the minute, but it still ran at about its rated speed or faster: it boosts for a while, then settles where its maker set it for long loads. That's normal for many processors.{same_as_last}", pct(drop))));
        } else if perf_end.is_none() && held_end.is_none() {
            out.push(card("cpu", &title, format!("-{}", pct(drop)), "info",
                format!("Under full load the processor did {} less work by the end of the minute. Windows didn't report the processor's speed, so FX can't tell whether heat, a power limit or another program caused it.{same_as_last}", pct(drop))));
        } else {
            out.push(card("cpu", &title, format!("-{}", pct(drop)), "info",
                format!("Under full load it did {} less work by the end of the minute, but the processor kept its speed, so something else on the PC probably used it during the check (an update, a scan or another program). Run it again when the PC is quiet.", pct(drop))));
        }
    } else {
        out.push(card("cpu", "Holds its speed for a full minute", "steady", "good",
            format!("Under full load on every core it stayed within {} of its first seconds, so cooling and power keep up.{same_as_last}", pct(drop.max(0.01)))));
    }

    if let Some(v) = vs_last.filter(|v| *v <= -VS_LAST) {
        out.push(with_steps(
            card("cpu-last", &format!("{} slower than your last check", pct(-v)), format!("-{}", pct(-v)), "warn",
                format!("At full load for a minute it did {} less work than in your previous check on the same power. Something changed: dust, a BIOS or Windows update, a power setting, or programs running in the background.", pct(-v))),
            &[
                "Run the check again with other programs closed, to rule them out.",
                "Clean the dust out of the fans and heatsinks (with the PC off and unplugged).",
                "If it started after an update, check the power mode in Settings.",
            ],
        ));
    }

    if run.power == "battery" {
        let plugged = older.iter().find(|r| r.power == "ac").and_then(|r| r.cpu.as_ref()).and_then(end_of);
        let why = match plugged {
            Some(p) if p > 0.0 && end < p => format!("On battery it did {} less work than plugged in. That's normal: laptops save power on battery. Plug in to play.", pct(1.0 - end / p)),
            _ => "Laptops slow down on battery to save power. Run it plugged in for numbers that match gaming.".into(),
        };
        out.push(card("cpu-battery", "Measured on battery", "battery", "info", why));
    } else if let Some(p) = perf_burst.filter(|p| *p < 80.0 && run.power == "ac") {
        out.push(with_link(
            card("cpu-rated", "Runs below its rated speed under load", format!("{p:.0}%"), "info",
                format!("Windows reports the processor at about {p:.0}% of its rated speed even in the first seconds of full load. A power-saving mode or a limit set in the BIOS usually does this.")),
            "Show me",
            "ms-settings:powersleep",
        ));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cpu(series: Vec<f64>, perf: Vec<Option<f64>>, held: Vec<Option<f64>>) -> CpuResult {
        let burst = super::super::cpu::burst_of(&series, 5);
        CpuResult { threads: 8, single: 10.0, burst, series, perf, held, burst_s: 5 }
    }

    fn run_with(c: CpuResult, power: &str) -> Run {
        Run { v: 1, power: power.into(), cpu: Some(c), ..Default::default() }
    }

    /// 65 seconds: steady at 100, then down to `low` from second `from`.
    fn throttling(from: usize, low: f64) -> Vec<f64> {
        (0..65).map(|i| if i < from { 100.0 } else { low }).collect()
    }

    #[test]
    fn slowdown_with_counters_moving_is_cooling_or_power() {
        let s = throttling(40, 78.0);
        let perf = (0..65).map(|i| Some(if i < 40 { 120.0 } else { 90.0 })).collect();
        let f = findings(&run_with(cpu(s, perf, vec![Some(0.0); 65]), "ac"), &[]);
        let c = f.iter().find(|c| c.id == "pcspeed-cpu").unwrap();
        assert_eq!(c.status, "warn");
        assert!(c.title.starts_with("Slows by 22% after 4"), "{}", c.title);
        assert!(c.title.ends_with("cooling or a power limit"));
        assert!(c.link.is_some() && !c.steps.is_empty());
    }

    #[test]
    fn boost_settling_at_rated_speed_is_not_a_warning() {
        let s = throttling(40, 80.0);
        let perf = (0..65).map(|i| Some(if i < 40 { 128.0 } else { 101.0 })).collect();
        let f = findings(&run_with(cpu(s, perf, vec![Some(0.0); 65]), "ac"), &[]);
        let c = f.iter().find(|c| c.id == "pcspeed-cpu").unwrap();
        assert_eq!(c.status, "info");
        assert!(c.title.ends_with("settles at its long-run speed"), "{}", c.title);
        let held = (0..65).map(|i| Some(if i < 40 { 0.0 } else { 12.0 })).collect();
        let perf = (0..65).map(|i| Some(if i < 40 { 128.0 } else { 101.0 })).collect();
        let f = findings(&run_with(cpu(throttling(40, 80.0), perf, held), "ac"), &[]);
        assert_eq!(f.iter().find(|c| c.id == "pcspeed-cpu").unwrap().status, "warn", "Windows reports a limit");
    }

    #[test]
    fn slowdown_without_counters_moving_blames_other_programs() {
        let s = throttling(30, 70.0);
        let f = findings(&run_with(cpu(s, vec![Some(110.0); 65], vec![Some(0.0); 65]), "ac"), &[]);
        let c = f.iter().find(|c| c.id == "pcspeed-cpu").unwrap();
        assert_eq!(c.status, "info");
        assert!(c.why.contains("something else"));
    }

    #[test]
    fn steady_processor_and_history() {
        let now = run_with(cpu(vec![100.0; 65], vec![Some(110.0); 65], vec![Some(0.0); 65]), "ac");
        let f = findings(&now, &[]);
        assert_eq!(f.iter().find(|c| c.id == "pcspeed-cpu").unwrap().status, "good");
        assert!(!f.iter().any(|c| c.id == "pcspeed-cpu-last"));

        let before = run_with(cpu(vec![130.0; 65], vec![Some(110.0); 65], vec![Some(0.0); 65]), "ac");
        let on_battery = run_with(cpu(vec![200.0; 65], vec![], vec![]), "battery");
        let f = findings(&now, &[&on_battery, &before]);
        let last = f.iter().find(|c| c.id == "pcspeed-cpu-last").expect("compared with the last run on the same power");
        assert!(last.title.starts_with("23% slower"), "{}", last.title);

        let batt = run_with(cpu(vec![60.0; 65], vec![], vec![]), "battery");
        let f = findings(&batt, &[&now]);
        let b = f.iter().find(|c| c.id == "pcspeed-cpu-battery").unwrap();
        assert!(b.why.contains("40% less work than plugged in"), "{}", b.why);
    }

    fn mem(gbs: f64, sticks: u32, mts: u32, kind: Kind, rated: Option<u32>) -> MemResult {
        let channels = if sticks <= 1 { 1 } else { 2 };
        MemResult { gbs, sticks, mts, kind: Some(kind), channels, expected_gbs: f64::from(channels * mts) * 8.0 / 1000.0, rated, threads: 8 }
    }

    #[test]
    fn memory_findings() {
        let f = mem_cards(&mem(34.0, 2, 3200, Kind::Ddr4, Some(3200)));
        assert_eq!((f.len(), f[0].status.as_str()), (1, "good"));
        let f = mem_cards(&mem(18.0, 2, 3200, Kind::Ddr4, Some(3200)));
        assert_eq!(f[0].title, "Memory runs like one channel");
        let f = mem_cards(&mem(18.0, 4, 3200, Kind::Ddr4, None));
        assert_eq!(f[0].status, "info", "no shared-channel claim with four sticks");
        let f = mem_cards(&mem(40.0, 2, 3600, Kind::Ddr4, None));
        assert_eq!(f[1].title, "Memory runs at its XMP speed");
        let f = mem_cards(&mem(30.0, 2, 2400, Kind::Ddr4, None));
        assert_eq!(f[1].title, "Memory runs at the standard speed");
        assert!(!f[1].steps.is_empty());
        let f = mem_cards(&mem(30.0, 2, 2400, Kind::Ddr4, Some(3600)));
        assert_eq!(f.len(), 1, "health.rs already compares a parsed rated speed");
        let f = mem_cards(&mem(15.0, 1, 3200, Kind::Ddr4, None));
        assert_eq!(f[0].status, "info");
        let f = mem_cards(&mem(30.0, 1, 6400, Kind::Lpddr, None));
        assert_eq!((f.len(), f[0].status.as_str()), (1, "info"));
    }

    fn disk(class: Class, read: f64, random: f64) -> DiskResult {
        DiskResult { drive: "D:".into(), class, write_mbs: 900.0, read_mbs: read, random_mbs: random, written_mb: 1073.7 }
    }

    #[test]
    fn drive_findings() {
        assert_eq!(disk_card(&disk(Class::Nvme, 420.0, 40.0)).title, "This NVMe drive reads like a SATA drive");
        assert_eq!(disk_card(&disk(Class::Nvme, 150.0, 40.0)).title, "This NVMe drive reads like a hard drive");
        assert_eq!(disk_card(&disk(Class::SataSsd, 150.0, 20.0)).title, "This SATA SSD reads like a hard drive");
        assert_eq!(disk_card(&disk(Class::Hdd, 40.0, 1.0)).title, "This hard drive reads slower than it should");
        assert_eq!(disk_card(&disk(Class::Nvme, 2500.0, 5.0)).title, "D: is slow at small reads");
        let good = disk_card(&disk(Class::Nvme, 2500.0, 50.0));
        assert_eq!((good.status.as_str(), good.value.as_str()), ("good", "2.5 GB/s read"));
        assert_eq!(disk_card(&disk(Class::Usb, 30.0, 1.0)).status, "info");
    }

    #[test]
    fn graphics_link_findings() {
        let l = |w, m| gpu::Link { name: "Invented GX 7700".into(), width: w, max_width: m, speed: 1, max_speed: 4 };
        assert_eq!(gpu_card(0, &l(16, 16), false).status, "good");
        assert_eq!(gpu_card(0, &l(8, 8), false).status, "good", "an x8 card in any slot is fine");
        let w = gpu_card(0, &l(4, 16), false);
        assert_eq!((w.status.as_str(), w.title.as_str()), ("warn", "Graphics card runs on 4 of its 16 lanes"));
        assert_eq!(gpu_card(0, &l(8, 16), true).status, "info", "laptops get numbers only");
    }

    #[test]
    fn links_are_allowed() {
        assert!(crate::modules::health::link_allowed("ms-settings:powersleep"));
    }
}
