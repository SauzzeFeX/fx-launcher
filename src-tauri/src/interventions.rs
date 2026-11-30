//! Intervention log: every change FX makes (or deliberately doesn't make) to
//! the PC, with why, what it should achieve, who authorized it, how it is
//! undone, and what happened. Append-only; the user can read it in the app.
//!
//! Rows hold no file paths; the only identifier is the library item id.

use serde::{Deserialize, Serialize};

use crate::db::Db;
use crate::models::now_unix;

/// Oldest rows are dropped past this.
pub const KEEP: usize = 2000;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Event {
    Applied,
    Reverted,
    /// Deliberately not done (e.g. blocked by the compatibility policy).
    Skipped,
    Failed,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Scope {
    /// Undone automatically when the game closes.
    Session,
    /// Stays until the user undoes it.
    Persistent,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Authorization {
    /// A setting the user turned on (e.g. game boost).
    Setting,
    /// The user clicked a fix.
    Click,
    /// FX's own compatibility policy (only ever used to skip things).
    Policy,
}

#[derive(Debug, Clone, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Entry {
    pub id: i64,
    pub at: i64,
    pub item_id: Option<i64>,
    /// "power_plan", "before_command", "after_command", "user_commands", "fix:<id>".
    pub action: String,
    pub event: Event,
    pub scope: Scope,
    pub authorization: Authorization,
    pub reason: String,
    pub expected: String,
    pub rollback: String,
    /// What happened, when known (exit code, error, "restored").
    pub outcome: Option<String>,
    /// The "did it help?" comparison measuring this change, if any.
    pub experiment_id: Option<i64>,
}

impl Entry {
    pub fn new(action: &str, event: Event, scope: Scope, authorization: Authorization) -> Self {
        Entry {
            id: 0,
            at: now_unix(),
            item_id: None,
            action: action.into(),
            event,
            scope,
            authorization,
            reason: String::new(),
            expected: String::new(),
            rollback: String::new(),
            outcome: None,
            experiment_id: None,
        }
    }
    pub fn item(mut self, id: i64) -> Self {
        self.item_id = Some(id);
        self
    }
    pub fn why(mut self, reason: &str, expected: &str, rollback: &str) -> Self {
        (self.reason, self.expected, self.rollback) = (reason.into(), expected.into(), rollback.into());
        self
    }
    pub fn outcome(mut self, o: impl Into<String>) -> Self {
        self.outcome = Some(o.into());
        self
    }
    pub fn experiment(mut self, id: Option<i64>) -> Self {
        self.experiment_id = id;
        self
    }
}

/// Bookkeeping must never break the change it records, so errors are dropped.
pub fn log(db: &Db, e: Entry) {
    let _ = db.add_intervention(&e, KEEP);
}

pub fn list(db: &Db, limit: usize) -> Vec<Entry> {
    db.interventions(limit).unwrap_or_default()
}

// ---------- descriptions shared by the call sites ----------

pub const POWER_PLAN_WHY: (&str, &str, &str) = (
    "Game boost is on for this game.",
    "Steadier processor speed while you play.",
    "Your previous power plan is put back when the game closes, or when FX next starts if it was closed first.",
);

pub const COMMAND_WHY: (&str, &str, &str) = (
    "Your own command, set in Advanced tools.",
    "Whatever your command does; FX can't see inside it.",
    "Your after command, if you set one.",
);

/// Reason, expected benefit and how to undo for a Health fix.
pub fn fix_why(id: &str) -> (&'static str, &'static str, &'static str) {
    let undo = "Undo in PC health puts the previous setting back.";
    match id {
        "gamemode" => ("PC health found Game Mode off.", "Windows gives the game priority over background work.", undo),
        "gamedvr" => ("PC health found background recording on.", "No constant video capture while you play.", undo),
        "gpupref" => ("PC health found games without a graphics card preference.", "Games use the faster graphics card.", undo),
        "mouseaccel" => ("PC health found mouse acceleration on.", "Mouse movement that doesn't depend on speed.", undo),
        "frametiming" => (
            "You asked for frame timing.",
            "Performance checks can measure frame times.",
            "Undo in PC health removes you from Performance Log Users (needs admin).",
        ),
        _ => ("You applied a PC health fix.", "See the fix's description.", undo),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn logs_newest_first_and_trims() {
        let db = Db::open_in_memory().unwrap();
        for i in 0..5 {
            let e = Entry::new("power_plan", Event::Applied, Scope::Session, Authorization::Setting).item(i).outcome("ok");
            db.add_intervention(&e, 3).unwrap();
        }
        let v = list(&db, 10);
        assert_eq!(v.len(), 3);
        assert_eq!(v[0].item_id, Some(4));
        assert_eq!(v[0].event, Event::Applied);
        assert_eq!(v[0].outcome.as_deref(), Some("ok"));
        assert!(v[0].id > v[1].id);
    }

    #[test]
    fn every_fix_has_a_reason_and_rollback() {
        for id in ["gamemode", "gamedvr", "gpupref", "mouseaccel", "frametiming", "other"] {
            let (r, e, u) = fix_why(id);
            assert!(!r.is_empty() && !e.is_empty() && !u.is_empty());
        }
    }
}
