use std::path::Path;
use std::sync::Mutex;

use anyhow::{Context, Result};
use rusqlite::{params, Connection, OptionalExtension, Row};

use crate::models::{now_unix, AppSettings, Candidate, Item, ItemPatch};

pub struct Db {
    conn: Mutex<Connection>,
}

const SCHEMA: &str = r#"
CREATE TABLE IF NOT EXISTS items (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    dedupe_key TEXT NOT NULL UNIQUE,
    name TEXT NOT NULL,
    kind TEXT NOT NULL DEFAULT 'game',
    source TEXT NOT NULL,
    path TEXT,
    launch_uri TEXT,
    args TEXT,
    working_dir TEXT,
    install_dir TEXT,
    steam_appid INTEGER,
    artwork_path TEXT,
    icon_path TEXT,
    favorite INTEGER NOT NULL DEFAULT 0,
    hidden INTEGER NOT NULL DEFAULT 0,
    optimize_on_launch INTEGER NOT NULL DEFAULT 0,
    total_playtime_seconds INTEGER NOT NULL DEFAULT 0,
    last_played INTEGER,
    added_at INTEGER NOT NULL
);
CREATE TABLE IF NOT EXISTS ignored_paths (
    key TEXT PRIMARY KEY,
    ignored_at INTEGER NOT NULL
);
CREATE TABLE IF NOT EXISTS settings (
    key TEXT PRIMARY KEY,
    value TEXT NOT NULL
);
CREATE TABLE IF NOT EXISTS perf_reports (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    item_id INTEGER NOT NULL,
    created_at INTEGER NOT NULL,
    data TEXT NOT NULL
);
CREATE TABLE IF NOT EXISTS interventions (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    at INTEGER NOT NULL,
    item_id INTEGER,
    action TEXT NOT NULL,
    event TEXT NOT NULL,
    scope TEXT NOT NULL,
    authorization TEXT NOT NULL,
    reason TEXT NOT NULL,
    expected TEXT NOT NULL,
    rollback TEXT NOT NULL,
    outcome TEXT,
    experiment_id INTEGER
);
-- Internet speed test ('net') and PC speed check ('pc') results, newest 50 per
-- kind. `link` is 'cable' | 'wifi' | 'vpn' | 'other' for 'net', '' for 'pc'.
-- `data` never holds an IP address, provider, city or network name.
CREATE TABLE IF NOT EXISTS speed_runs (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    kind TEXT NOT NULL,
    at INTEGER NOT NULL,
    link TEXT NOT NULL,
    data TEXT NOT NULL
);
"#;

/// Speed results kept per kind (internet, PC).
pub const SPEED_KEEP: i64 = 50;

/// Longest category name kept, in characters.
const CATEGORY_MAX: usize = 24;

const ITEM_COLS: &str = "id, name, kind, source, path, launch_uri, args, working_dir, install_dir, \
    steam_appid, artwork_path, icon_path, favorite, hidden, optimize_on_launch, \
    total_playtime_seconds, last_played, added_at, hero_path, category";

fn row_to_item(r: &Row) -> rusqlite::Result<Item> {
    Ok(Item {
        id: r.get(0)?,
        name: r.get(1)?,
        kind: r.get(2)?,
        source: r.get(3)?,
        path: r.get(4)?,
        launch_uri: r.get(5)?,
        args: r.get(6)?,
        working_dir: r.get(7)?,
        install_dir: r.get(8)?,
        steam_appid: r.get(9)?,
        artwork_path: r.get(10)?,
        icon_path: r.get(11)?,
        favorite: r.get(12)?,
        hidden: r.get(13)?,
        optimize_on_launch: r.get(14)?,
        total_playtime_seconds: r.get(15)?,
        last_played: r.get(16)?,
        added_at: r.get(17)?,
        hero_path: r.get(18)?,
        category: r.get(19)?,
    })
}

impl Db {
    pub fn open(path: &Path) -> Result<Self> {
        let conn = Connection::open(path).with_context(|| format!("open db {}", path.display()))?;
        Self::init(conn)
    }

    #[cfg(test)]
    pub fn open_in_memory() -> Result<Self> {
        Self::init(Connection::open_in_memory()?)
    }

    fn init(conn: Connection) -> Result<Self> {
        conn.pragma_update(None, "journal_mode", "WAL")?;
        conn.execute_batch(SCHEMA)?;
        // v2: ignored entries keep their details so they can be listed and restored.
        let has_data: bool = conn
            .prepare("SELECT 1 FROM pragma_table_info('ignored_paths') WHERE name = 'data'")?
            .exists([])?;
        if !has_data {
            conn.execute_batch("ALTER TABLE ignored_paths ADD COLUMN data TEXT")?;
        }
        // v3: remember which covers FX picked itself, so only those get refreshed.
        let has_auto: bool = conn.prepare("SELECT 1 FROM pragma_table_info('items') WHERE name = 'art_auto'")?.exists([])?;
        if !has_auto {
            conn.execute_batch("ALTER TABLE items ADD COLUMN art_auto INTEGER NOT NULL DEFAULT 0")?;
        }
        // v4: wide art for the library reel, and a category per item.
        let has_hero: bool = conn.prepare("SELECT 1 FROM pragma_table_info('items') WHERE name = 'hero_path'")?.exists([])?;
        if !has_hero {
            conn.execute_batch("ALTER TABLE items ADD COLUMN hero_path TEXT; ALTER TABLE items ADD COLUMN category TEXT;")?;
        }
        Ok(Self { conn: Mutex::new(conn) })
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, Connection> {
        // A poisoned lock only means another thread panicked mid-query; the
        // connection itself is still usable.
        self.conn.lock().unwrap_or_else(|e| e.into_inner())
    }

    pub fn list_items(&self) -> Result<Vec<Item>> {
        let conn = self.lock();
        let mut stmt = conn.prepare(&format!("SELECT {ITEM_COLS} FROM items ORDER BY name COLLATE NOCASE"))?;
        let items = stmt.query_map([], row_to_item)?.collect::<rusqlite::Result<Vec<_>>>()?;
        Ok(items)
    }

    pub fn get_item(&self, id: i64) -> Result<Option<Item>> {
        let conn = self.lock();
        let item = conn
            .query_row(&format!("SELECT {ITEM_COLS} FROM items WHERE id = ?1"), [id], row_to_item)
            .optional()?;
        Ok(item)
    }

    /// Keys of everything already in the library.
    pub fn library_keys(&self) -> Result<std::collections::HashSet<String>> {
        let conn = self.lock();
        let mut stmt = conn.prepare("SELECT dedupe_key FROM items")?;
        let keys = stmt.query_map([], |r| r.get::<_, String>(0))?.collect::<rusqlite::Result<_>>()?;
        Ok(keys)
    }

    /// The ignore list, with the stored details when they were recorded
    /// (entries from before v2 only have a key).
    pub fn ignored_entries(&self) -> Result<std::collections::HashMap<String, Option<Candidate>>> {
        let conn = self.lock();
        let mut stmt = conn.prepare("SELECT key, data FROM ignored_paths")?;
        let rows = stmt.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, Option<String>>(1)?)))?;
        let mut out = std::collections::HashMap::new();
        for row in rows {
            let (key, data) = row?;
            let cand = data.and_then(|d| serde_json::from_str::<Candidate>(&d).ok()).map(|mut c| {
                c.key = key.clone();
                c.ignored = true;
                c
            });
            out.insert(key, cand);
        }
        Ok(out)
    }

    /// Inserts candidates; existing keys are skipped. Returns the new items.
    pub fn insert_candidates(&self, cands: &[Candidate]) -> Result<Vec<Item>> {
        let mut conn = self.lock();
        let tx = conn.transaction()?;
        let mut ids = Vec::new();
        {
            let mut stmt = tx.prepare(
                "INSERT OR IGNORE INTO items (dedupe_key, name, kind, source, path, launch_uri, args, \
                 working_dir, install_dir, steam_appid, added_at) \
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11)",
            )?;
            let now = now_unix();
            for c in cands {
                let n = stmt.execute(params![
                    c.key,
                    c.name,
                    c.kind,
                    c.source,
                    c.path,
                    c.launch_uri,
                    c.args,
                    c.working_dir,
                    c.install_dir,
                    c.steam_appid,
                    now
                ])?;
                if n > 0 {
                    ids.push(tx.last_insert_rowid());
                }
            }
            // Adding something un-ignores it.
            let mut del = tx.prepare("DELETE FROM ignored_paths WHERE key = ?1")?;
            for c in cands {
                del.execute([&c.key])?;
            }
        }
        tx.commit()?;
        drop(conn);
        let mut out = Vec::new();
        for id in ids {
            if let Some(i) = self.get_item(id)? {
                out.push(i);
            }
        }
        Ok(out)
    }

    pub fn ignore_candidates(&self, cands: &[Candidate]) -> Result<()> {
        let mut conn = self.lock();
        let tx = conn.transaction()?;
        {
            let mut stmt = tx.prepare("INSERT OR REPLACE INTO ignored_paths (key, ignored_at, data) VALUES (?1, ?2, ?3)")?;
            let now = now_unix();
            for c in cands {
                stmt.execute(params![c.key, now, serde_json::to_string(c)?])?;
            }
        }
        tx.commit()?;
        Ok(())
    }

    pub fn unignore_keys(&self, keys: &[String]) -> Result<()> {
        let mut conn = self.lock();
        let tx = conn.transaction()?;
        {
            let mut stmt = tx.prepare("DELETE FROM ignored_paths WHERE key = ?1")?;
            for k in keys {
                stmt.execute([k])?;
            }
        }
        tx.commit()?;
        Ok(())
    }

    pub fn clear_ignored(&self) -> Result<usize> {
        Ok(self.lock().execute("DELETE FROM ignored_paths", [])?)
    }

    pub fn ignored_count(&self) -> Result<i64> {
        Ok(self.lock().query_row("SELECT COUNT(*) FROM ignored_paths", [], |r| r.get(0))?)
    }

    pub fn update_item(&self, id: i64, p: &ItemPatch) -> Result<()> {
        let conn = self.lock();
        if let Some(v) = &p.name {
            conn.execute("UPDATE items SET name = ?1 WHERE id = ?2", params![v.trim(), id])?;
        }
        if let Some(v) = &p.kind {
            let kind = if v == "app" { "app" } else { "game" };
            conn.execute("UPDATE items SET kind = ?1 WHERE id = ?2", params![kind, id])?;
        }
        if let Some(v) = &p.args {
            conn.execute("UPDATE items SET args = ?1 WHERE id = ?2", params![v, id])?;
        }
        if let Some(v) = &p.working_dir {
            conn.execute("UPDATE items SET working_dir = ?1 WHERE id = ?2", params![v, id])?;
        }
        if let Some(v) = p.favorite {
            conn.execute("UPDATE items SET favorite = ?1 WHERE id = ?2", params![v, id])?;
        }
        if let Some(v) = p.hidden {
            conn.execute("UPDATE items SET hidden = ?1 WHERE id = ?2", params![v, id])?;
        }
        if let Some(v) = p.optimize_on_launch {
            conn.execute("UPDATE items SET optimize_on_launch = ?1 WHERE id = ?2", params![v, id])?;
        }
        if let Some(v) = &p.category {
            // Spaces tidied and the length capped; a name another item already
            // uses in other capitals keeps that spelling, so "work" joins "Work".
            // Compared in Rust because SQLite's lower() folds only ASCII ("École"
            // must join "école"); a spelling on a visible app wins.
            let capped: String = v.as_deref().unwrap_or("").split_whitespace().collect::<Vec<_>>().join(" ").chars().take(CATEGORY_MAX).collect();
            let name = capped.trim_end().to_string();
            let name = if name.is_empty() {
                None
            } else {
                let key = name.to_lowercase();
                let mut stmt = conn.prepare(
                    "SELECT DISTINCT category FROM items WHERE category IS NOT NULL AND id != ?1 \
                     ORDER BY (kind = 'app' AND hidden = 0) DESC",
                )?;
                let used = stmt.query_map(params![id], |r| r.get::<_, String>(0))?.collect::<Result<Vec<_>, _>>()?;
                Some(used.into_iter().find(|c| c.to_lowercase() == key).unwrap_or(name))
            };
            conn.execute("UPDATE items SET category = ?1 WHERE id = ?2", params![name, id])?;
        }
        Ok(())
    }

    /// Points an item at another program (used when switching game versions).
    pub fn set_target(&self, id: i64, path: &str, working_dir: Option<Option<&str>>) -> Result<()> {
        let conn = self.lock();
        conn.execute("UPDATE items SET path = ?1 WHERE id = ?2", params![path, id])?;
        if let Some(w) = working_dir {
            conn.execute("UPDATE items SET working_dir = ?1 WHERE id = ?2", params![w, id])?;
        }
        Ok(())
    }

    /// Rewrites cached artwork/icon paths after the data folder moved.
    pub fn rebase_paths(&self, old: &str, new: &str) -> Result<()> {
        let conn = self.lock();
        for col in ["artwork_path", "icon_path", "hero_path"] {
            conn.execute(
                &format!("UPDATE items SET {col} = ?2 || substr({col}, length(?1) + 1) WHERE substr({col}, 1, length(?1)) = ?1"),
                params![old, new],
            )?;
        }
        Ok(())
    }

    /// `auto`: FX picked this cover itself (it may be refreshed later); a
    /// cover the user chose is never replaced automatically.
    pub fn set_artwork(&self, id: i64, path: Option<&str>, auto: bool) -> Result<()> {
        self.lock()
            .execute("UPDATE items SET artwork_path = ?1, art_auto = ?2 WHERE id = ?3", params![path, auto, id])?;
        Ok(())
    }

    pub fn auto_art_ids(&self) -> Result<Vec<i64>> {
        let c = self.lock();
        let mut st = c.prepare("SELECT id FROM items WHERE art_auto = 1 AND artwork_path IS NOT NULL")?;
        let ids = st.query_map([], |r| r.get(0))?.collect::<rusqlite::Result<Vec<i64>>>()?;
        Ok(ids)
    }

    pub fn set_hero(&self, id: i64, path: Option<&str>) -> Result<()> {
        self.lock().execute("UPDATE items SET hero_path = ?1 WHERE id = ?2", params![path, id])?;
        Ok(())
    }

    pub fn set_icon(&self, id: i64, path: Option<&str>) -> Result<()> {
        self.lock().execute("UPDATE items SET icon_path = ?1 WHERE id = ?2", params![path, id])?;
        Ok(())
    }

    pub fn mark_played(&self, id: i64, at: i64) -> Result<()> {
        self.lock().execute("UPDATE items SET last_played = ?1 WHERE id = ?2", params![at, id])?;
        Ok(())
    }

    pub fn add_playtime(&self, id: i64, secs: i64) -> Result<()> {
        self.lock().execute(
            "UPDATE items SET total_playtime_seconds = total_playtime_seconds + ?1 WHERE id = ?2",
            params![secs.max(0), id],
        )?;
        Ok(())
    }

    /// Removes an item. When `ignore` is set its key goes on the ignore list so
    /// future scans do not offer it again.
    pub fn remove_item(&self, id: i64, ignore: bool) -> Result<Option<Item>> {
        let item = self.get_item(id)?;
        let conn = self.lock();
        if let (true, Some(it)) = (ignore, &item) {
            if let Ok(key) = conn.query_row("SELECT dedupe_key FROM items WHERE id = ?1", [id], |r| r.get::<_, String>(0)) {
                let cand = Candidate {
                    key: key.clone(),
                    name: it.name.clone(),
                    kind: it.kind.clone(),
                    source: it.source.clone(),
                    path: it.path.clone(),
                    launch_uri: it.launch_uri.clone(),
                    args: it.args.clone(),
                    working_dir: it.working_dir.clone(),
                    install_dir: it.install_dir.clone(),
                    steam_appid: it.steam_appid,
                    verified: false,
                    ignored: true,
                };
                conn.execute(
                    "INSERT OR REPLACE INTO ignored_paths (key, ignored_at, data) VALUES (?1, ?2, ?3)",
                    params![key, now_unix(), serde_json::to_string(&cand)?],
                )?;
            }
        }
        conn.execute("DELETE FROM items WHERE id = ?1", [id])?;
        Ok(item)
    }

    pub fn recent_items(&self, limit: usize) -> Result<Vec<Item>> {
        let conn = self.lock();
        let mut stmt = conn.prepare(&format!(
            "SELECT {ITEM_COLS} FROM items WHERE last_played IS NOT NULL AND hidden = 0 \
             ORDER BY last_played DESC LIMIT ?1"
        ))?;
        let items = stmt.query_map([limit as i64], row_to_item)?.collect::<rusqlite::Result<Vec<_>>>()?;
        Ok(items)
    }

    pub fn get_setting(&self, key: &str) -> Result<Option<String>> {
        Ok(self
            .lock()
            .query_row("SELECT value FROM settings WHERE key = ?1", [key], |r| r.get(0))
            .optional()?)
    }

    pub fn set_setting(&self, key: &str, value: &str) -> Result<()> {
        self.lock().execute(
            "INSERT INTO settings (key, value) VALUES (?1, ?2) ON CONFLICT(key) DO UPDATE SET value = excluded.value",
            params![key, value],
        )?;
        Ok(())
    }

    pub fn settings_with_prefix(&self, prefix: &str) -> Result<Vec<(String, String)>> {
        let conn = self.lock();
        let mut stmt = conn.prepare("SELECT key, value FROM settings WHERE substr(key, 1, length(?1)) = ?1")?;
        let rows = stmt
            .query_map([prefix], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)))?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        Ok(rows)
    }

    pub fn unhide_all(&self) -> Result<usize> {
        Ok(self.lock().execute("UPDATE items SET hidden = 0 WHERE hidden = 1", [])?)
    }

    /// Inserts (id None) or updates a performance report, keeping the newest `keep`.
    pub fn save_perf_report(&self, id: Option<i64>, item_id: i64, created_at: i64, data: &str, keep: usize) -> Result<i64> {
        let conn = self.lock();
        let id = match id {
            Some(id) if conn.execute("UPDATE perf_reports SET data = ?2 WHERE id = ?1", params![id, data])? > 0 => id,
            _ => {
                conn.execute(
                    "INSERT INTO perf_reports (item_id, created_at, data) VALUES (?1, ?2, ?3)",
                    params![item_id, created_at, data],
                )?;
                conn.last_insert_rowid()
            }
        };
        // Per game, so one game played a lot doesn't push out the others'
        // history; plus an overall cap.
        conn.execute(
            "DELETE FROM perf_reports WHERE id IN (SELECT id FROM (SELECT id, ROW_NUMBER() OVER \
             (PARTITION BY item_id ORDER BY id DESC) AS n FROM perf_reports) WHERE n > ?1)",
            [keep as i64],
        )?;
        conn.execute(
            "DELETE FROM perf_reports WHERE id NOT IN (SELECT id FROM perf_reports ORDER BY id DESC LIMIT ?1)",
            [(keep * 10) as i64],
        )?;
        Ok(id)
    }

    pub fn add_intervention(&self, e: &crate::interventions::Entry, keep: usize) -> Result<i64> {
        fn text<T: serde::Serialize>(v: &T) -> String {
            serde_json::to_value(v).ok().and_then(|v| v.as_str().map(String::from)).unwrap_or_default()
        }
        let conn = self.lock();
        conn.execute(
            "INSERT INTO interventions (at, item_id, action, event, scope, authorization, reason, expected, rollback, outcome, experiment_id) \
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11)",
            params![
                e.at,
                e.item_id,
                e.action,
                text(&e.event),
                text(&e.scope),
                text(&e.authorization),
                e.reason,
                e.expected,
                e.rollback,
                e.outcome,
                e.experiment_id
            ],
        )?;
        let id = conn.last_insert_rowid();
        conn.execute("DELETE FROM interventions WHERE id <= ?1", [id - keep as i64])?;
        Ok(id)
    }

    /// Newest first.
    pub fn interventions(&self, limit: usize) -> Result<Vec<crate::interventions::Entry>> {
        fn parse<T: serde::de::DeserializeOwned>(s: String) -> rusqlite::Result<T> {
            serde_json::from_value(serde_json::Value::String(s))
                .map_err(|e| rusqlite::Error::FromSqlConversionFailure(0, rusqlite::types::Type::Text, Box::new(e)))
        }
        let conn = self.lock();
        let mut stmt = conn.prepare(
            "SELECT id, at, item_id, action, event, scope, authorization, reason, expected, rollback, outcome, experiment_id \
             FROM interventions ORDER BY id DESC LIMIT ?1",
        )?;
        let rows = stmt
            .query_map([limit as i64], |r| {
                Ok(crate::interventions::Entry {
                    id: r.get(0)?,
                    at: r.get(1)?,
                    item_id: r.get(2)?,
                    action: r.get(3)?,
                    event: parse(r.get(4)?)?,
                    scope: parse(r.get(5)?)?,
                    authorization: parse(r.get(6)?)?,
                    reason: r.get(7)?,
                    expected: r.get(8)?,
                    rollback: r.get(9)?,
                    outcome: r.get(10)?,
                    experiment_id: r.get(11)?,
                })
            })?
            // A row this build can't read (e.g. written by a newer one) is skipped, not fatal.
            .filter_map(|r| r.ok())
            .collect();
        Ok(rows)
    }

    /// (id, json) newest first.
    pub fn perf_reports(&self) -> Result<Vec<(i64, String)>> {
        let conn = self.lock();
        let mut stmt = conn.prepare("SELECT id, data FROM perf_reports ORDER BY id DESC")?;
        let rows = stmt
            .query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        Ok(rows)
    }

    pub fn delete_perf_report(&self, id: i64) -> Result<()> {
        self.lock().execute("DELETE FROM perf_reports WHERE id = ?1", [id])?;
        Ok(())
    }

    /// Saves a speed result and keeps only the newest `SPEED_KEEP` of its kind.
    pub fn add_speed_run(&self, kind: &str, at: i64, link: &str, data: &str) -> Result<i64> {
        let conn = self.lock();
        conn.execute("INSERT INTO speed_runs (kind, at, link, data) VALUES (?1, ?2, ?3, ?4)", params![kind, at, link, data])?;
        let id = conn.last_insert_rowid();
        conn.execute(
            "DELETE FROM speed_runs WHERE kind = ?1 AND id NOT IN              (SELECT id FROM speed_runs WHERE kind = ?1 ORDER BY id DESC LIMIT ?2)",
            params![kind, SPEED_KEEP],
        )?;
        Ok(id)
    }

    /// (id, at, link, json) of one kind, newest first.
    pub fn speed_runs(&self, kind: &str) -> Result<Vec<(i64, i64, String, String)>> {
        let conn = self.lock();
        let mut stmt = conn.prepare("SELECT id, at, link, data FROM speed_runs WHERE kind = ?1 ORDER BY id DESC")?;
        let rows = stmt
            .query_map([kind], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)))?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        Ok(rows)
    }

    pub fn delete_speed_run(&self, id: i64) -> Result<()> {
        self.lock().execute("DELETE FROM speed_runs WHERE id = ?1", [id])?;
        Ok(())
    }

    pub fn delete_setting(&self, key: &str) -> Result<()> {
        self.lock().execute("DELETE FROM settings WHERE key = ?1", [key])?;
        Ok(())
    }

    pub fn app_settings(&self) -> AppSettings {
        self.get_setting("app")
            .ok()
            .flatten()
            .and_then(|s| serde_json::from_str(&s).ok())
            .unwrap_or_default()
    }

    pub fn save_app_settings(&self, s: &AppSettings) -> Result<()> {
        self.set_setting("app", &serde_json::to_string(s)?)
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn rebases_moved_paths() {
        let db = super::Db::open_in_memory().unwrap();
        let conn = db.lock();
        conn.execute("INSERT INTO items (name, kind, source, dedupe_key, artwork_path, icon_path, added_at) VALUES ('a','game','manual','k',?1,?2,0)",
            rusqlite::params![r"C:\R\com.nexuslaunch.apprtwork.jpg", r"D:\elsewhere.png"]).unwrap();
        drop(conn);
        db.rebase_paths(r"C:\R\com.nexuslaunch.app", r"C:\R\com.fxlauncher.app").unwrap();
        let (a, i): (String, String) = db.lock().query_row("SELECT artwork_path, icon_path FROM items", [], |r| Ok((r.get(0)?, r.get(1)?))).unwrap();
        assert_eq!(a, r"C:\R\com.fxlauncher.apprtwork.jpg");
        assert_eq!(i, r"D:\elsewhere.png");
    }

    use super::*;

    fn cand(key: &str) -> Candidate {
        Candidate {
            key: key.into(),
            name: "Game".into(),
            kind: "game".into(),
            source: "folder".into(),
            path: Some(key.into()),
            launch_uri: None,
            args: None,
            working_dir: None,
            install_dir: None,
            steam_appid: None,
            verified: false,
            ignored: false,
        }
    }

    #[test]
    fn insert_is_idempotent_and_ignore_roundtrips() {
        let db = Db::open_in_memory().unwrap();
        assert_eq!(db.insert_candidates(&[cand("a"), cand("b")]).unwrap().len(), 2);
        assert_eq!(db.insert_candidates(&[cand("a")]).unwrap().len(), 0);
        db.ignore_candidates(&[cand("c")]).unwrap();
        assert!(db.library_keys().unwrap().contains("a"));
        let ignored = db.ignored_entries().unwrap();
        let c = ignored["c"].as_ref().unwrap();
        assert!(c.ignored && c.name == "Game");
        // Importing an ignored key removes it from the ignore list.
        db.insert_candidates(&[cand("c")]).unwrap();
        assert_eq!(db.ignored_count().unwrap(), 0);
    }

    #[test]
    fn remove_with_ignore_keeps_details_and_can_be_restored() {
        let db = Db::open_in_memory().unwrap();
        let item = db.insert_candidates(&[cand("x")]).unwrap().remove(0);
        db.remove_item(item.id, true).unwrap();
        assert!(db.list_items().unwrap().is_empty());
        assert_eq!(db.ignored_entries().unwrap()["x"].as_ref().unwrap().path.as_deref(), Some("x"));
        db.unignore_keys(&["x".into()]).unwrap();
        assert_eq!(db.ignored_count().unwrap(), 0);
    }

    #[test]
    fn migration_adds_data_column_to_old_table() {
        let conn = Connection::open_in_memory().unwrap();
        conn.execute_batch("CREATE TABLE ignored_paths (key TEXT PRIMARY KEY, ignored_at INTEGER NOT NULL); INSERT INTO ignored_paths VALUES ('old', 1);")
            .unwrap();
        let db = Db::init(conn).unwrap();
        assert!(db.ignored_entries().unwrap()["old"].is_none());
    }

    #[test]
    fn hero_roundtrips_and_moves_with_the_data_folder() {
        let db = Db::open_in_memory().unwrap();
        let item = db.insert_candidates(&[cand("h")]).unwrap().remove(0);
        assert!(item.hero_path.is_none() && item.category.is_none());
        db.set_hero(item.id, Some(r"C:\old\artwork\1-hero.jpg")).unwrap();
        db.rebase_paths(r"C:\old", r"D:\new").unwrap();
        assert_eq!(db.get_item(item.id).unwrap().unwrap().hero_path.as_deref(), Some(r"D:\new\artwork\1-hero.jpg"));
    }

    #[test]
    fn category_is_tidied_and_joins_an_existing_spelling() {
        let db = Db::open_in_memory().unwrap();
        let items = db.insert_candidates(&[cand("a"), cand("b")]).unwrap();
        let (a, b) = (items[0].id, items[1].id);
        let set = |id, v: Option<&str>| db.update_item(id, &ItemPatch { category: Some(v.map(Into::into)), ..Default::default() }).unwrap();
        let get = |id| db.get_item(id).unwrap().unwrap().category;
        set(a, Some("  Work   tools "));
        assert_eq!(get(a).as_deref(), Some("Work tools"));
        set(b, Some("work TOOLS"));
        assert_eq!(get(b).as_deref(), Some("Work tools"));
        set(b, Some("x".repeat(40).as_str()));
        assert_eq!(get(b).map(|c| c.chars().count()), Some(CATEGORY_MAX));
        // A cut that lands on a space doesn't keep it.
        set(b, Some(&format!("{} tail", "y".repeat(CATEGORY_MAX - 1))));
        assert_eq!(get(b), Some("y".repeat(CATEGORY_MAX - 1)));
        // Capitals outside ASCII still join.
        set(a, Some("École"));
        set(b, Some("école"));
        assert_eq!(get(b).as_deref(), Some("École"));
        // When two spellings exist, a visible app's wins.
        let c = db.insert_candidates(&[cand("c")]).unwrap()[0].id;
        db.lock().execute("UPDATE items SET kind = 'app', category = 'Media' WHERE id = ?1", [c]).unwrap();
        db.lock().execute("UPDATE items SET category = 'MEDIA' WHERE id = ?1", [a]).unwrap();
        set(b, Some("media"));
        assert_eq!(get(b).as_deref(), Some("Media"));
        set(a, Some("   "));
        assert_eq!(get(a), None);
        set(b, None);
        assert_eq!(get(b), None);
        // Absent leaves it alone.
        set(a, Some("Media"));
        db.update_item(a, &ItemPatch { favorite: Some(true), ..Default::default() }).unwrap();
        assert_eq!(get(a).as_deref(), Some("Media"));
    }

    #[test]
    fn playtime_accumulates() {
        let db = Db::open_in_memory().unwrap();
        let item = db.insert_candidates(&[cand("p")]).unwrap().remove(0);
        db.add_playtime(item.id, 60).unwrap();
        db.add_playtime(item.id, 30).unwrap();
        assert_eq!(db.get_item(item.id).unwrap().unwrap().total_playtime_seconds, 90);
    }

    #[test]
    fn speed_runs_keep_the_newest_per_kind() {
        let db = Db::open_in_memory().unwrap();
        for i in 0..(SPEED_KEEP + 5) {
            db.add_speed_run("net", i, "cable", "{}").unwrap();
        }
        db.add_speed_run("pc", 1, "", "{}").unwrap();
        let net = db.speed_runs("net").unwrap();
        assert_eq!(net.len() as i64, SPEED_KEEP);
        assert_eq!(net[0].1, SPEED_KEEP + 4, "newest first");
        assert_eq!(db.speed_runs("pc").unwrap().len(), 1, "kinds are kept apart");
        db.delete_speed_run(net[0].0).unwrap();
        assert_eq!(db.speed_runs("net").unwrap().len() as i64, SPEED_KEEP - 1);
    }
}
