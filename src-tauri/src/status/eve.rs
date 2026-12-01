//! EVE Online's public server API (ESI `/status`).

use serde::Deserialize;

use super::{Level, Provider, Row};

pub const KEY: &str = "eve";

pub struct Eve;

#[derive(Deserialize)]
struct Status {
    #[serde(default)]
    players: Option<u64>,
    #[serde(default)]
    vip: Option<bool>,
}

impl Provider for Eve {
    fn id(&self) -> String {
        KEY.into()
    }
    fn who(&self) -> &'static str {
        "EVE Online's server API"
    }
    fn url(&self) -> String {
        "https://esi.evetech.net/status".into()
    }
    fn keys(&self) -> Vec<String> {
        vec![KEY.into()]
    }
    fn parse(&self, body: &[u8], _now: i64) -> Option<Vec<Row>> {
        let s: Status = serde_json::from_slice(body).ok()?;
        let (level, summary) = match (s.players, s.vip) {
            (Some(_), Some(true)) => (Level::Maintenance, "Only CCP staff can log in right now.".to_string()),
            (Some(n), _) => (Level::Ok, format!("Server is up. {n} pilots online.")),
            (None, _) => (Level::Unknown, "The server didn't say whether it's up.".to_string()),
        };
        Some(vec![Row { key: KEY.into(), title: "EVE Online".into(), level, summary, source: self.who().into(), ..Row::default() }])
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_status() {
        let up = r#"{"server_version":"1000001","players":12345,"vip":false,"start_time":"2026-12-01T11:05:00Z"}"#;
        let r = Eve.parse(up.as_bytes(), 0).unwrap().remove(0);
        assert_eq!(r.level, Level::Ok);
        assert_eq!(r.summary, "Server is up. 12345 pilots online.");
        let vip = r#"{"players":10,"vip":true}"#;
        assert_eq!(Eve.parse(vip.as_bytes(), 0).unwrap()[0].level, Level::Maintenance);
        let odd = r#"{"error":"something"}"#;
        assert_eq!(Eve.parse(odd.as_bytes(), 0).unwrap()[0].level, Level::Unknown);
        assert!(Eve.parse(b"oops", 0).is_none());
    }
}
