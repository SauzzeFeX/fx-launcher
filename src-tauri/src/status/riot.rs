//! Riot's status feed for League of Legends and VALORANT.
//!
//! Undocumented: the files the Riot client and status site read. Shown as
//! "unofficial". Only regions that answered a live check are offered.
//! Riot's messages never make a game "down" here: problems show as
//! "having problems" with Riot's own titles, and small notes stay notes.

use serde::Deserialize;

use super::{Level, Provider, Row};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Game {
    Lol,
    Val,
}

impl Game {
    pub fn code(self) -> &'static str {
        match self {
            Game::Lol => "lol",
            Game::Val => "val",
        }
    }
    pub fn from_code(c: &str) -> Option<Game> {
        match c {
            "lol" => Some(Game::Lol),
            "val" => Some(Game::Val),
            _ => None,
        }
    }
    pub fn title(self) -> &'static str {
        match self {
            Game::Lol => "League of Legends",
            Game::Val => "VALORANT",
        }
    }
    /// Regions checked against a live answer: (id, label).
    pub fn regions(self) -> &'static [(&'static str, &'static str)] {
        match self {
            Game::Lol => &[("na1", "North America"), ("euw1", "Europe West")],
            Game::Val => &[("na", "North America"), ("eu", "Europe")],
        }
    }
    fn host(self) -> &'static str {
        match self {
            Game::Lol => "lol.secure.dyn.riotcdn.net",
            Game::Val => "valorant.secure.dyn.riotcdn.net",
        }
    }
}

pub fn key(game: Game, region: &str) -> String {
    format!("riot:{}:{region}", game.code())
}

pub struct Riot {
    pub game: Game,
    /// One of `game.regions()`.
    pub region: &'static str,
}

impl Riot {
    pub fn new(game: Game, region: &str) -> Option<Riot> {
        game.regions().iter().find(|(id, _)| *id == region).map(|(id, _)| Riot { game, region: id })
    }
}

/// Small notes older than this are left out; Riot keeps some for months.
const NOTE_DAYS: i64 = 3;

/// Both lists are required: an answer without them isn't this feed.
#[derive(Deserialize)]
struct Feed {
    maintenances: Vec<Entry>,
    incidents: Vec<Entry>,
}

#[derive(Deserialize)]
struct Entry {
    #[serde(default)]
    created_at: Option<String>,
    #[serde(default)]
    updated_at: Option<String>,
    #[serde(default)]
    archive_at: Option<String>,
    #[serde(default)]
    titles: Vec<Text>,
    #[serde(default)]
    updates: Vec<Update>,
    #[serde(default)]
    platforms: Vec<String>,
    #[serde(default)]
    maintenance_status: Option<String>,
    #[serde(default)]
    incident_severity: Option<String>,
}

#[derive(Deserialize)]
struct Text {
    #[serde(default)]
    locale: String,
    #[serde(default)]
    content: String,
}

#[derive(Deserialize)]
struct Update {
    #[serde(default)]
    created_at: Option<String>,
    #[serde(default)]
    updated_at: Option<String>,
}

impl Entry {
    fn title(&self) -> String {
        let t = self.titles.iter().find(|t| t.locale == "en_US").or(self.titles.first());
        t.map(|t| t.content.trim().to_string()).filter(|s| !s.is_empty()).unwrap_or_else(|| "Message from Riot".into())
    }
    /// For Windows, or for every platform.
    fn on_pc(&self) -> bool {
        self.platforms.is_empty() || self.platforms.iter().any(|p| p.eq_ignore_ascii_case("windows"))
    }
    fn archived(&self, now: i64) -> bool {
        self.archive_at.as_deref().and_then(super::parse_time).is_some_and(|t| t <= now)
    }
    fn last_activity(&self) -> Option<i64> {
        let times = [self.created_at.as_deref(), self.updated_at.as_deref()]
            .into_iter()
            .chain(self.updates.iter().flat_map(|u| [u.created_at.as_deref(), u.updated_at.as_deref()]));
        times.flatten().filter_map(super::parse_time).max()
    }
}

impl Provider for Riot {
    fn id(&self) -> String {
        key(self.game, self.region)
    }
    fn who(&self) -> &'static str {
        "Riot's status feed"
    }
    fn url(&self) -> String {
        format!("https://{}/channels/public/x/status/{}.json", self.game.host(), self.region)
    }
    fn keys(&self) -> Vec<String> {
        vec![self.id()]
    }
    fn parse(&self, body: &[u8], now: i64) -> Option<Vec<Row>> {
        let feed: Feed = serde_json::from_slice(body).ok()?;
        let mut level = Level::Ok;
        let mut raise = |l: Level| {
            if super::worst([level, l]) == l {
                level = l;
            }
        };
        let mut notes = Vec::new();
        for m in feed.maintenances.iter().filter(|m| m.on_pc() && !m.archived(now)) {
            match m.maintenance_status.as_deref() {
                Some("in_progress") => {
                    raise(Level::Maintenance);
                    notes.push(format!("Maintenance: {}", m.title()));
                }
                Some("scheduled") => {
                    raise(Level::Notice);
                    notes.push(format!("Planned: {}", m.title()));
                }
                _ => {}
            }
        }
        for i in feed.incidents.iter().filter(|i| i.on_pc() && !i.archived(now)) {
            match i.incident_severity.as_deref() {
                Some("critical" | "warning") => {
                    raise(Level::Degraded);
                    notes.push(i.title());
                }
                // "info" and anything new: a note, and only while recent.
                _ => {
                    if i.last_activity().is_some_and(|t| now - t <= NOTE_DAYS * 86_400) {
                        raise(Level::Notice);
                        notes.push(i.title());
                    }
                }
            }
        }
        let region = self.game.regions().iter().find(|(id, _)| *id == self.region).map(|(_, l)| *l).unwrap_or(self.region);
        let summary = match level {
            Level::Ok => "Nothing reported.".to_string(),
            Level::Notice => "Working. Riot has posted a notice.".to_string(),
            Level::Maintenance => "Maintenance in progress.".to_string(),
            _ => "Riot reports problems.".to_string(),
        };
        Some(vec![Row {
            key: self.id(),
            title: format!("{} ({region})", self.game.title()),
            level,
            summary,
            notes,
            source: self.who().into(),
            unofficial: true,
            ..Row::default()
        }])
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const NOW: i64 = 1_796_083_200; // 2026-12-01

    fn feed(incidents: &str, maintenances: &str) -> String {
        format!(r#"{{"id":"XX","name":"Test","locales":["en_US"],"maintenances":[{maintenances}],"incidents":[{incidents}]}}"#)
    }

    fn entry(sev: &str, created: &str, platforms: &str, title: &str) -> String {
        format!(
            r#"{{"id":1,"created_at":"{created}","updated_at":null,"archive_at":null,
               "titles":[{{"locale":"de_DE","content":"Andere"}},{{"locale":"en_US","content":"{title}"}}],
               "updates":[{{"id":2,"created_at":"{created}","updated_at":"{created}","publish":true,"author":"x","translations":[],"publish_locations":["riotstatus"]}}],
               "platforms":[{platforms}],"incident_severity":"{sev}","maintenance_status":null}}"#
        )
    }

    fn parse(body: &str) -> Row {
        Riot::new(Game::Val, "na").unwrap().parse(body.as_bytes(), NOW).unwrap().remove(0)
    }

    #[test]
    fn empty_feed_is_ok_and_unofficial() {
        let r = parse(&feed("", ""));
        assert_eq!(r.level, Level::Ok);
        assert!(r.unofficial);
        assert_eq!(r.title, "VALORANT (North America)");
    }

    #[test]
    fn critical_is_problems_never_down() {
        let r = parse(&feed(&entry("critical", "2026-11-30T10:00:00+00:00", r#""windows""#, "Login Issues"), ""));
        assert_eq!(r.level, Level::Degraded);
        assert_eq!(r.notes, vec!["Login Issues".to_string()]);
    }

    #[test]
    fn old_info_and_console_only_are_ignored() {
        let old = entry("info", "2026-06-01T10:00:00+00:00", r#""windows""#, "Old note");
        let console = entry("critical", "2026-11-30T10:00:00+00:00", r#""ps5""#, "Console only");
        let r = parse(&feed(&format!("{old},{console}"), ""));
        assert_eq!(r.level, Level::Ok);
        let fresh = entry("info", "2026-11-30T10:00:00+00:00", "", "Fresh note");
        assert_eq!(parse(&feed(&fresh, "")).level, Level::Notice);
    }

    #[test]
    fn maintenance_in_progress() {
        let m = r#"{"id":3,"created_at":"2026-11-30T10:00:00+00:00","archive_at":null,"titles":[{"locale":"en_US","content":"Patch"}],
                    "updates":[],"platforms":["windows"],"maintenance_status":"in_progress","incident_severity":null}"#;
        let r = parse(&feed("", m));
        assert_eq!(r.level, Level::Maintenance);
        assert_eq!(r.notes, vec!["Maintenance: Patch".to_string()]);
    }

    #[test]
    fn only_checked_regions() {
        assert!(Riot::new(Game::Lol, "kr").is_none());
        assert!(Riot::new(Game::Lol, "euw1").is_some());
        let p = Riot::new(Game::Val, "na").unwrap();
        assert!(p.parse(b"{}", NOW).is_none());
        assert!(p.parse(br#"{"error":"x"}"#, NOW).is_none());
    }
}
