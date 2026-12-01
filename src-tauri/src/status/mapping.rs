//! Which library items have a status source. By store id or launcher
//! product only, never by guessing from names.

use std::path::Path;

use super::riot::Game;
use super::{eve, valve, Config};
use crate::models::Item;

/// What an item is linked to.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Link {
    /// A row key from a fetched source.
    Row(String),
    /// A Riot game whose region the user hasn't picked yet.
    RiotUnset(Game),
    /// A World of Warcraft edition (product code); its status comes from
    /// the user's starred realms.
    Wow(String),
}

/// Steam app id -> row key, checked against Steam's store data.
const STEAM: &[(u32, &str)] = &[(252950, "epic:rocketleague"), (1097150, "epic:fallguys"), (8500, eve::KEY)];

pub fn link(item: &Item, cfg: &Config) -> Option<Link> {
    if item.hidden {
        return None;
    }
    if let Some(app) = item.steam_appid {
        if let Some((_, k)) = STEAM.iter().find(|(a, _)| *a == app) {
            return Some(Link::Row((*k).into()));
        }
        if valve::title(app).is_some() {
            return Some(Link::Row(valve::key(app)));
        }
    }
    match item.source.as_str() {
        "epic" => epic_app(item.launch_uri.as_deref()?).filter(|(ns, app)| ns == "fn" && app == "Fortnite").map(|_| Link::Row("epic:fortnite".into())),
        "riot" => {
            let game = riot_game(item.args.as_deref()?)?;
            Some(match cfg.regions.get(game.code()) {
                Some(r) if super::riot::Riot::new(game, r).is_some() => Link::Row(super::riot::key(game, r)),
                _ => Link::RiotUnset(game),
            })
        }
        "battlenet" => {
            let dir = Path::new(item.path.as_deref()?).parent()?;
            let product = crate::versions::flavor_product(dir)?;
            super::bnet::flavor_label(&product).map(|_| Link::Wow(product))
        }
        _ => is_discord(item).then(|| Link::Row("discord".into())),
    }
}

/// (namespace, app name) from an Epic launch link
/// `com.epicgames.launcher://apps/{ns}%3A{id}%3A{app}?action=launch`.
fn epic_app(uri: &str) -> Option<(String, String)> {
    let rest = uri.strip_prefix("com.epicgames.launcher://apps/")?;
    let rest = rest.split('?').next()?.replace("%3A", ":").replace("%3a", ":");
    let parts: Vec<&str> = rest.split(':').collect();
    (parts.len() == 3).then(|| (parts[0].to_string(), parts[2].to_string()))
}

fn riot_game(args: &str) -> Option<Game> {
    let product = args.split_whitespace().find_map(|a| a.strip_prefix("--launch-product="))?;
    match product {
        "league_of_legends" => Some(Game::Lol),
        "valorant" => Some(Game::Val),
        _ => None,
    }
}

fn is_discord(item: &Item) -> bool {
    let Some(path) = item.path.as_deref() else { return false };
    let file = Path::new(path).file_name().map(|f| f.to_string_lossy().to_ascii_lowercase()).unwrap_or_default();
    match file.as_str() {
        "discord.exe" => true,
        "update.exe" => {
            let args = item.args.as_deref().unwrap_or("").to_ascii_lowercase();
            args.split_whitespace().collect::<Vec<_>>().windows(2).any(|w| w[0] == "--processstart" && w[1].trim_matches('"') == "discord.exe")
        }
        _ => false,
    }
}

/// The Epic Games Store row is listed when the library has Epic games.
pub fn wants_epic_store(items: &[Item]) -> bool {
    items.iter().any(|i| !i.hidden && i.source == "epic")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn item(source: &str) -> Item {
        Item {
            id: 1,
            name: "Invented".into(),
            kind: "game".into(),
            source: source.into(),
            path: None,
            launch_uri: None,
            args: None,
            working_dir: None,
            install_dir: None,
            steam_appid: None,
            artwork_path: None,
            icon_path: None,
            hero_path: None,
            category: None,
            favorite: false,
            hidden: false,
            optimize_on_launch: false,
            total_playtime_seconds: 0,
            last_played: None,
            added_at: 0,
        }
    }

    #[test]
    fn steam_ids() {
        let cfg = Config::default();
        let mut i = item("steam");
        i.steam_appid = Some(252950);
        assert_eq!(link(&i, &cfg), Some(Link::Row("epic:rocketleague".into())));
        i.steam_appid = Some(730);
        assert_eq!(link(&i, &cfg), Some(Link::Row("valve:730".into())));
        i.steam_appid = Some(440);
        assert_eq!(link(&i, &cfg), None);
        i.steam_appid = Some(8500);
        i.hidden = true;
        assert_eq!(link(&i, &cfg), None);
    }

    #[test]
    fn epic_fortnite_only() {
        let cfg = Config::default();
        let mut i = item("epic");
        i.launch_uri = Some("com.epicgames.launcher://apps/fn%3Aabc123%3AFortnite?action=launch&silent=true".into());
        assert_eq!(link(&i, &cfg), Some(Link::Row("epic:fortnite".into())));
        i.launch_uri = Some("com.epicgames.launcher://apps/xx%3Aabc123%3ASomethingElse?action=launch".into());
        assert_eq!(link(&i, &cfg), None);
        assert!(wants_epic_store(&[i]));
    }

    #[test]
    fn riot_needs_a_region() {
        let mut cfg = Config::default();
        let mut i = item("riot");
        i.args = Some("--launch-product=valorant --launch-patchline=live".into());
        assert_eq!(link(&i, &cfg), Some(Link::RiotUnset(Game::Val)));
        cfg.regions.insert("val".into(), "eu".into());
        assert_eq!(link(&i, &cfg), Some(Link::Row("riot:val:eu".into())));
        cfg.regions.insert("val".into(), "zz".into());
        assert_eq!(link(&i, &cfg), Some(Link::RiotUnset(Game::Val)));
        i.args = Some("--launch-product=other --launch-patchline=live".into());
        assert_eq!(link(&i, &cfg), None);
    }

    #[test]
    fn discord_by_program() {
        let cfg = Config::default();
        let mut i = item("startmenu");
        i.path = Some(r"C:\Example\Discord\Update.exe".into());
        i.args = Some("--processStart Discord.exe".into());
        assert_eq!(link(&i, &cfg), Some(Link::Row("discord".into())));
        i.args = Some("--processStart Other.exe".into());
        assert_eq!(link(&i, &cfg), None);
        // A name alone is never enough.
        let mut n = item("manual");
        n.name = "Discord".into();
        n.path = Some(r"C:\Example\chat.exe".into());
        assert_eq!(link(&n, &cfg), None);
    }
}
