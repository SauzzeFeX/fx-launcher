//! Atlassian Statuspage summaries (`/api/v2/summary.json`).
//!
//! Component names repeat across groups ("Login", "Matchmaking"), so games
//! are matched by component or group id, read from the live pages.

use serde::Deserialize;

use super::{summary_for, worst, Level, Part, Provider, Row};

pub struct Target {
    pub key: &'static str,
    pub title: &'static str,
    /// Component ids; a group id stands for all its children.
    pub ids: &'static [&'static str],
}

pub struct Page {
    pub id: &'static str,
    pub who: &'static str,
    pub url: &'static str,
    pub link: &'static str,
    pub targets: &'static [Target],
}

pub const EPIC: Page = Page {
    id: "epic",
    who: "Epic Games' status page",
    url: "https://status.epicgames.com/api/v2/summary.json",
    link: "https://status.epicgames.com",
    targets: &[
        Target { key: "epic:fortnite", title: "Fortnite", ids: &["wf1ys2kx4pxc"] },
        Target { key: "epic:rocketleague", title: "Rocket League", ids: &["d4t23tydt16z"] },
        Target { key: "epic:fallguys", title: "Fall Guys", ids: &["dht2phs32530"] },
        Target { key: "epic:store", title: "Epic Games Store", ids: &["khtrdkxhxjd9"] },
    ],
};

pub const DISCORD: Page = Page {
    id: "discord",
    who: "Discord's status page",
    url: "https://discordstatus.com/api/v2/summary.json",
    link: "https://discordstatus.com",
    // API, Gateway and the Voice group (its regions are the children).
    targets: &[Target { key: "discord", title: "Discord", ids: &["rhznvxg4v7yh", "x7rnz0t7dpnp", "jk03xttfcz9b"] }],
};

#[derive(Deserialize)]
struct Summary {
    components: Vec<Component>,
    #[serde(default)]
    incidents: Vec<Posted>,
    #[serde(default)]
    scheduled_maintenances: Vec<Posted>,
}

#[derive(Deserialize)]
struct Component {
    id: String,
    name: String,
    #[serde(default)]
    status: String,
    #[serde(default)]
    group_id: Option<String>,
    #[serde(default)]
    group: bool,
}

#[derive(Deserialize)]
struct Posted {
    #[serde(default)]
    name: String,
    #[serde(default)]
    status: String,
    #[serde(default)]
    components: Vec<Ref>,
}

#[derive(Deserialize)]
struct Ref {
    id: String,
}

fn level(status: &str) -> Level {
    match status {
        "operational" => Level::Ok,
        "degraded_performance" | "partial_outage" => Level::Degraded,
        "major_outage" => Level::Outage,
        "under_maintenance" => Level::Maintenance,
        _ => Level::Unknown,
    }
}

impl Page {
    fn row(&self, t: &Target, s: &Summary) -> Row {
        let base = Row { key: t.key.into(), title: t.title.into(), source: self.who.into(), link: Some(self.link.into()), ..Row::default() };
        // The listed components, with groups replaced by their children.
        let mut ids: Vec<&str> = Vec::new();
        let mut parts = Vec::new();
        for id in t.ids {
            let Some(c) = s.components.iter().find(|c| c.id == *id) else { continue };
            ids.push(&c.id);
            if c.group {
                for ch in s.components.iter().filter(|ch| ch.group_id.as_deref() == Some(*id)) {
                    ids.push(&ch.id);
                    parts.push(Part { name: ch.name.clone(), level: level(&ch.status) });
                }
            } else {
                parts.push(Part { name: c.name.clone(), level: level(&c.status) });
            }
        }
        if ids.is_empty() {
            return Row { summary: "No longer listed on the status page.".into(), ..base };
        }
        let lvl = worst(parts.iter().map(|p| p.level));
        let touches = |p: &Posted| p.components.iter().any(|r| ids.contains(&r.id.as_str()));
        let mut notes: Vec<String> = s
            .incidents
            .iter()
            .filter(|i| i.status != "resolved" && i.status != "postmortem" && touches(i))
            .map(|i| i.name.clone())
            .collect();
        notes.extend(
            s.scheduled_maintenances
                .iter()
                .filter(|m| m.status != "completed" && touches(m))
                .map(|m| if m.status == "scheduled" { format!("Planned: {}", m.name) } else { m.name.clone() }),
        );
        // A part FX can't read is never counted as working.
        let unread: Vec<&str> = parts.iter().filter(|p| p.level == Level::Unknown).map(|p| p.name.as_str()).collect();
        if lvl == Level::Ok && !unread.is_empty() {
            let summary = format!("Working, but FX couldn't read: {}.", unread.join(", "));
            return Row { level: Level::Notice, summary, parts, notes, ..base };
        }
        let lvl = if lvl == Level::Ok && !notes.is_empty() { Level::Notice } else { lvl };
        Row { level: lvl, summary: summary_for(lvl, &parts), parts, notes, ..base }
    }
}

impl Provider for Page {
    fn id(&self) -> String {
        self.id.into()
    }
    fn who(&self) -> &'static str {
        self.who
    }
    fn url(&self) -> String {
        self.url.into()
    }
    fn keys(&self) -> Vec<String> {
        self.targets.iter().map(|t| t.key.to_string()).collect()
    }
    fn parse(&self, body: &[u8], _now: i64) -> Option<Vec<Row>> {
        let s: Summary = serde_json::from_slice(body).ok()?;
        Some(self.targets.iter().map(|t| self.row(t, &s)).collect())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // Invented page in the live shape: a group with children, a plain
    // component, an incident on one child.
    const PAGE: &str = r#"{
      "page": {"id": "x", "name": "Example"},
      "status": {"indicator": "minor", "description": "Partial System Outage"},
      "components": [
        {"id": "grp1", "name": "Game One", "status": "operational", "group_id": null, "group": true, "components": ["c1", "c2"]},
        {"id": "c1", "name": "Login", "status": "partial_outage", "group_id": "grp1", "group": false},
        {"id": "c2", "name": "Matchmaking", "status": "operational", "group_id": "grp1", "group": false},
        {"id": "c3", "name": "Login", "status": "major_outage", "group_id": "grp2", "group": false},
        {"id": "c4", "name": "Store", "status": "under_maintenance", "group_id": null, "group": false}
      ],
      "incidents": [{"name": "Login trouble", "status": "investigating", "components": [{"id": "c1"}]}],
      "scheduled_maintenances": []
    }"#;

    const TARGETS: &[Target] = &[
        Target { key: "a", title: "Game One", ids: &["grp1"] },
        Target { key: "b", title: "Store", ids: &["c4"] },
        Target { key: "c", title: "Gone", ids: &["nope"] },
    ];
    const TEST: Page = Page { id: "t", who: "Test", url: "https://example.invalid", link: "https://example.invalid", targets: TARGETS };

    #[test]
    fn matches_by_group_id_not_name() {
        let rows = TEST.parse(PAGE.as_bytes(), 0).unwrap();
        // The other group's "Login" is down; Game One only has a partial outage.
        assert_eq!(rows[0].level, Level::Degraded);
        assert_eq!(rows[0].parts.len(), 2);
        assert_eq!(rows[0].summary, "Some problems: Login.");
        assert_eq!(rows[0].notes, vec!["Login trouble".to_string()]);
        assert_eq!(rows[1].level, Level::Maintenance);
        assert_eq!(rows[2].level, Level::Unknown);
    }

    #[test]
    fn odd_shapes_are_unknown_not_ok() {
        assert!(TEST.parse(b"{}", 0).is_none());
        assert!(TEST.parse(b"<html>", 0).is_none());
        let odd = r#"{"components":[{"id":"c4","name":"Store","status":"weird"}]}"#;
        assert_eq!(TEST.parse(odd.as_bytes(), 0).unwrap()[1].level, Level::Unknown);
    }

    #[test]
    fn unread_part_is_never_all_working() {
        let mixed = r#"{"components":[
          {"id":"grp1","name":"Game One","status":"operational","group_id":null,"group":true},
          {"id":"c1","name":"Login","status":"operational","group_id":"grp1","group":false},
          {"id":"c2","name":"Matchmaking","status":"weird","group_id":"grp1","group":false}
        ],"incidents":[],"scheduled_maintenances":[]}"#;
        let r = &TEST.parse(mixed.as_bytes(), 0).unwrap()[0];
        assert_eq!(r.level, Level::Notice);
        assert_eq!(r.summary, "Working, but FX couldn't read: Matchmaking.");
    }
}
