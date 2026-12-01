//! Backend side of the module system. A module can hook into launches:
//! `on_before_launch` returns opaque state that is persisted to SQLite before
//! the game starts, and handed back to `on_after_exit` so the change can be
//! reverted, even if the launcher crashed in between.

pub mod debloat;
pub mod gameflags;
pub mod health;
pub mod jobs;
pub mod optimizer;
pub mod perfcheck;
pub mod proof;
pub mod space;
pub mod wifihold;
// Speed test
pub mod speedtest;
// PC speed check
pub mod pcspeed;

use std::collections::HashMap;
use std::sync::Arc;

use serde_json::Value;

use crate::db::Db;
use crate::models::Item;

pub trait LaunchHook: Send + Sync {
    fn id(&self) -> &'static str;
    /// Applies the module's changes. The returned value must contain
    /// everything needed to revert them.
    fn on_before_launch(&self, db: &Db, item: &Item) -> anyhow::Result<Value>;
    /// Reverts the changes described by `state`.
    fn on_after_exit(&self, db: &Db, item: Option<&Item>, state: &Value) -> anyhow::Result<()>;
}

pub struct HookRegistry {
    hooks: Vec<Arc<dyn LaunchHook>>,
}

const PENDING_PREFIX: &str = "pending_revert:";

impl HookRegistry {
    pub fn new() -> Self {
        Self { hooks: vec![Arc::new(optimizer::Optimizer), Arc::new(wifihold::ScanHold)] }
    }

    /// Runs every hook's before-launch step and persists the revert state.
    /// Errors are collected rather than aborting the launch.
    pub fn before_launch(&self, db: &Db, item: &Item) -> (HashMap<String, Value>, Vec<String>) {
        let mut states = HashMap::new();
        let mut errors = Vec::new();
        for h in &self.hooks {
            match h.on_before_launch(db, item) {
                Ok(v) => {
                    states.insert(h.id().to_string(), v);
                    // Persist after each hook so a crash mid-way still reverts
                    // what was already applied.
                    let _ = persist(db, item.id, &states);
                }
                Err(e) => errors.push(format!("{}: {e:#}", h.id())),
            }
        }
        (states, errors)
    }

    pub fn after_exit(&self, db: &Db, item_id: i64, item: Option<&Item>, states: &HashMap<String, Value>) -> Vec<String> {
        let mut errors = Vec::new();
        let mut failed = HashMap::new();
        for h in &self.hooks {
            if let Some(st) = states.get(h.id()) {
                if let Err(e) = h.on_after_exit(db, item, st) {
                    errors.push(format!("{}: {e:#}", h.id()));
                    failed.insert(h.id().to_string(), st.clone());
                }
            }
        }
        // Keep only the reverts that failed so the next startup retries them.
        if failed.is_empty() {
            let _ = db.delete_setting(&format!("{PENDING_PREFIX}{item_id}"));
        } else {
            let _ = persist(db, item_id, &failed);
        }
        errors
    }

    /// Reverts anything left pending by a previous run (crash, forced quit).
    pub fn revert_all_pending(&self, db: &Db) -> Vec<String> {
        let mut errors = Vec::new();
        for (key, value) in db.settings_with_prefix(PENDING_PREFIX).unwrap_or_default() {
            let Ok(id) = key[PENDING_PREFIX.len()..].parse::<i64>() else {
                let _ = db.delete_setting(&key);
                continue;
            };
            let states: HashMap<String, Value> = serde_json::from_str(&value).unwrap_or_default();
            let item = db.get_item(id).ok().flatten();
            errors.extend(self.after_exit(db, id, item.as_ref(), &states));
        }
        errors
    }
}

fn persist(db: &Db, item_id: i64, states: &HashMap<String, Value>) -> anyhow::Result<()> {
    db.set_setting(&format!("{PENDING_PREFIX}{item_id}"), &serde_json::to_string(states)?)
}
