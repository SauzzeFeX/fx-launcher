//! Known overlay, capture and background apps seen while a game ran.
//!
//! Read from the process list FX already takes each second (names only: no
//! handles, nothing opened, nothing in the game). Only names on the fixed
//! list below are kept, as fixed labels, so no free text from the PC ends up
//! in a report. Running isn't proof of harm: the list is shown, and "Did it
//! help?" judges sessions after one was closed (`proof::noticed_apps`).

use std::collections::{BTreeSet, HashMap};

/// Seconds an app must be seen alongside the game to be listed, so one
/// opened for a moment doesn't count.
pub const MIN_SEEN_S: u32 = 60;

/// (program file name, lowercase; label). One label can have several
/// programs. Overlays draw inside games; the others run beside them.
const KNOWN: &[(&str, &str)] = &[
    // Overlays and capture
    ("gameoverlayui.exe", "Steam overlay"),
    ("gameoverlayui64.exe", "Steam overlay"),
    ("discord.exe", "Discord"),
    ("nvidia overlay.exe", "NVIDIA overlay"),
    ("radeonsoftware.exe", "AMD Software"),
    ("amdrsserv.exe", "AMD Software"),
    ("rtss.exe", "RivaTuner Statistics Server"),
    ("msiafterburner.exe", "MSI Afterburner"),
    ("overwolf.exe", "Overwolf"),
    ("medal.exe", "Medal"),
    ("obs64.exe", "OBS"),
    ("obs32.exe", "OBS"),
    ("streamlabs obs.exe", "Streamlabs"),
    ("gamebar.exe", "Xbox Game Bar"),
    ("igoproxy64.exe", "EA app overlay"),
    ("igoproxy.exe", "EA app overlay"),
    ("razercortex.exe", "Razer Cortex"),
    // Lighting, peripherals, audio effects
    ("icue.exe", "Corsair iCUE"),
    ("lghub.exe", "Logitech G HUB"),
    ("lghub_agent.exe", "Logitech G HUB"),
    ("razer synapse 3.exe", "Razer Synapse"),
    ("razerappengine.exe", "Razer Synapse"),
    ("signalrgb.exe", "SignalRGB"),
    ("openrgb.exe", "OpenRGB"),
    ("nzxt cam.exe", "NZXT CAM"),
    ("steelseriesgg.exe", "SteelSeries GG"),
    ("nahimicsvc64.exe", "Nahimic audio"),
    // Animated wallpapers
    ("wallpaper32.exe", "Wallpaper Engine"),
    ("wallpaper64.exe", "Wallpaper Engine"),
    ("lively.exe", "Lively Wallpaper"),
];

/// The label for a program name (any case), if it's on the list.
pub fn label(name: &str) -> Option<&'static str> {
    let n = name.to_ascii_lowercase();
    KNOWN.iter().find(|(exe, _)| *exe == n).map(|(_, l)| *l)
}

/// Counts, per label, the seconds an app on the list was running.
#[derive(Debug, Clone, Default)]
pub struct Seen {
    by_label: HashMap<&'static str, u32>,
    /// Seconds with a process list at all.
    seconds: u32,
}

impl Seen {
    /// One second's process names. A label counts once a second however many
    /// of its programs run.
    pub fn add<'a>(&mut self, names: impl IntoIterator<Item = &'a str>) {
        self.seconds += 1;
        let now: BTreeSet<&'static str> = names.into_iter().filter_map(label).collect();
        for l in now {
            *self.by_label.entry(l).or_default() += 1;
        }
    }

    /// Labels seen for at least `MIN_SEEN_S`, sorted. None when FX read the
    /// process list for less than that, so "none ran" isn't claimed unseen.
    pub fn list(&self) -> Option<Vec<String>> {
        if self.seconds < MIN_SEEN_S {
            return None;
        }
        let mut v: Vec<String> = self.by_label.iter().filter(|(_, s)| **s >= MIN_SEEN_S).map(|(l, _)| l.to_string()).collect();
        v.sort();
        Some(v)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_known_apps_seen_long_enough_are_listed() {
        let mut s = Seen::default();
        for i in 0..90 {
            let mut names = vec!["Discord.exe", "discord.exe", "chrome.exe", "LGHUB.exe", "lghub_agent.exe"];
            if i < 30 {
                names.push("obs64.exe");
            }
            s.add(names);
        }
        // Discord's several processes count once a second; chrome isn't on
        // the list; OBS ran for only 30 seconds.
        assert_eq!(s.list().unwrap(), ["Discord", "Logitech G HUB"]);
        assert_eq!(s.by_label.get("Discord"), Some(&90));
        // The boundary: 59 seconds isn't listed, 60 is.
        let mut s = Seen::default();
        for i in 0..60 {
            s.add(if i < 59 { vec!["obs64.exe", "medal.exe"] } else { vec!["medal.exe"] });
        }
        assert_eq!(s.list().unwrap(), ["Medal"]);
        // Too few seconds with a process list: unknown, not "none".
        let mut s = Seen::default();
        s.add(["discord.exe"]);
        assert_eq!(s.list(), None);
        assert_eq!(label("Wallpaper64.exe"), Some("Wallpaper Engine"));
        assert_eq!(label("notepad.exe"), None);
    }
}
