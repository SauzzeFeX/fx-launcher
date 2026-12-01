//! "What FX can see on this PC": which of the bottleneck check's readings
//! work here, for a read-only card on PC health. It only looks: no trace is
//! started, nothing is installed and nothing asks for permission.

use serde::Serialize;

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct Sight {
    /// FPS, lows and stutters: the user may read graphics events
    /// ("Performance Log Users" in this sign-in session).
    pub frame_timing: bool,
    /// PresentMon is next to the app. Missing in development builds that
    /// skipped `scripts/fetch-presentmon.mjs`.
    pub presentmon: bool,
    /// Windows refused the network lane earlier in this run.
    pub lane_denied: bool,
    /// A Wi-Fi adapter is present (FX reads it only while measuring, and only
    /// when the game's traffic goes through it).
    pub wifi: bool,
}

/// Blocking (`whoami`, the WLAN API): call from a worker thread.
pub fn sight() -> Sight {
    Sight {
        frame_timing: super::frames::permission().in_token,
        presentmon: super::frames::presentmon_path().is_some(),
        lane_denied: crate::netlane::denied(),
        wifi: crate::wifi::adapter().is_some(),
    }
}
