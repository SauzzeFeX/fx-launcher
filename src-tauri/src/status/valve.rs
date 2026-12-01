//! "From your PC": can this PC reach Valve's relay network?
//!
//! Valve publishes the relay sites each game uses (`GetSDRConfig`). FX
//! pings one relay per site from this PC. This is about the path from the
//! PC to Valve's relays, not about the game's own servers, and a firewall
//! that blocks ping makes it unknown rather than down.
//! Only CS2 and Dota 2: their relay lists differ from the default list
//! other app ids get back, so the list really is theirs.

use std::net::Ipv4Addr;

use serde::Deserialize;

use super::{FetchErr, Level, Row};

/// (Steam app id, title).
pub const APPS: &[(u32, &str)] = &[(730, "Counter-Strike 2"), (570, "Dota 2")];

pub fn key(app: u32) -> String {
    format!("valve:{app}")
}

pub fn title(app: u32) -> Option<&'static str> {
    APPS.iter().find(|(a, _)| *a == app).map(|(_, t)| *t)
}

#[derive(Debug, Clone, PartialEq)]
pub struct Site {
    pub desc: String,
    pub ip: Ipv4Addr,
}

#[derive(Deserialize)]
struct Config {
    #[serde(default)]
    pops: std::collections::BTreeMap<String, Pop>,
}

#[derive(Deserialize)]
struct Pop {
    #[serde(default)]
    desc: Option<String>,
    #[serde(default)]
    relays: Vec<Relay>,
}

#[derive(Deserialize)]
struct Relay {
    ipv4: String,
}

/// One relay per site that lists any. Addresses that aren't public IPv4
/// are dropped.
pub fn parse_sites(body: &[u8]) -> Option<Vec<Site>> {
    let c: Config = serde_json::from_slice(body).ok()?;
    let sites: Vec<Site> = c
        .pops
        .into_iter()
        .filter_map(|(code, p)| {
            let ip: Ipv4Addr = p.relays.first()?.ipv4.parse().ok()?;
            let public = !(ip.is_private() || ip.is_loopback() || ip.is_unspecified() || ip.is_link_local() || ip.is_broadcast() || ip.is_multicast());
            public.then(|| Site { desc: p.desc.filter(|d| !d.trim().is_empty()).unwrap_or(code), ip })
        })
        .collect();
    (!sites.is_empty()).then_some(sites)
}

pub async fn fetch_sites(client: &reqwest::Client, app: u32) -> Result<Vec<Site>, FetchErr> {
    let url = format!("https://api.steampowered.com/ISteamApps/GetSDRConfig/v1/?appid={app}");
    let body = super::fetch(client.get(url)).await?;
    parse_sites(&body).ok_or(FetchErr::Bad)
}

/// One ICMP echo; round trip in ms, or None when nothing came back.
fn ping(ip: Ipv4Addr, timeout_ms: u32) -> Option<u32> {
    use windows::Win32::NetworkManagement::IpHelper::{IcmpCloseHandle, IcmpCreateFile, IcmpSendEcho, ICMP_ECHO_REPLY};
    let data = [0x46u8; 32];
    let mut reply = vec![0u8; std::mem::size_of::<ICMP_ECHO_REPLY>() + data.len() + 64];
    // IPAddr is in network byte order: the address bytes as they sit in memory.
    let dest = u32::from_ne_bytes(ip.octets());
    // SAFETY: the handle is closed below; buffers outlive the call and their
    // sizes are passed exactly.
    unsafe {
        let h = IcmpCreateFile().ok()?;
        let n = IcmpSendEcho(h, dest, data.as_ptr().cast(), data.len() as u16, None, reply.as_mut_ptr().cast(), reply.len() as u32, timeout_ms);
        let _ = IcmpCloseHandle(h);
        if n == 0 {
            return None;
        }
        let r: ICMP_ECHO_REPLY = std::ptr::read_unaligned(reply.as_ptr().cast());
        (r.Status == 0).then_some(r.RoundTripTime)
    }
}

/// Pings every site at once and builds the row.
pub fn probe(app: u32, sites: &[Site]) -> Row {
    let times: Vec<Option<u32>> = std::thread::scope(|s| {
        let jobs: Vec<_> = sites.iter().map(|site| s.spawn(move || ping(site.ip, 1000))).collect();
        jobs.into_iter().map(|j| j.join().ok().flatten()).collect()
    });
    row(app, sites, &times)
}

fn row(app: u32, sites: &[Site], times: &[Option<u32>]) -> Row {
    let answered: Vec<(&Site, u32)> = sites.iter().zip(times).filter_map(|(s, t)| t.map(|t| (s, t))).collect();
    let best = answered.iter().min_by_key(|(_, t)| *t);
    // Fewer than half answering is worth a word, not a green light.
    let few = answered.len() * 2 < sites.len();
    let (level, summary) = match best {
        Some((site, ms)) => (
            if few { Level::Notice } else { Level::Ok },
            format!(
                "Reached {}{} of {} relay sites. Nearest: {}, {ms} ms.",
                if few { "only " } else { "" },
                answered.len(),
                sites.len(),
                site.desc
            ),
        ),
        None => (
            Level::Unknown,
            "No relay site answered a ping. Your network may block ping; this doesn't mean the game is down.".to_string(),
        ),
    };
    Row {
        key: key(app),
        title: format!("{}: Valve relay network", title(app).unwrap_or("Steam game")),
        level,
        summary,
        source: "Ping from your PC".into(),
        from_pc: true,
        ..Row::default()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // Invented config in the live shape, with documentation-range addresses.
    const CFG: &str = r#"{"revision":1,"pops":{
        "aaa":{"desc":"Example City A","geo":[0,0],"partners":1,"tier":1,"relays":[{"ipv4":"192.0.2.10","port_range":[27015,27060]}]},
        "bbb":{"desc":"Example City B","relays":[{"ipv4":"198.51.100.20","port_range":[27015,27060]}]},
        "ccc":{"desc":"No relays","relays":[]},
        "ddd":{"desc":"Private","relays":[{"ipv4":"10.0.0.1"}]}
    },"certs":[],"success":true}"#;

    #[test]
    fn reads_sites() {
        let s = parse_sites(CFG.as_bytes()).unwrap();
        assert_eq!(s.len(), 2);
        assert_eq!(s[0], Site { desc: "Example City A".into(), ip: "192.0.2.10".parse().unwrap() });
        assert!(parse_sites(br#"{"pops":{}}"#).is_none());
    }

    #[test]
    fn row_is_unknown_when_nothing_answers() {
        let s = parse_sites(CFG.as_bytes()).unwrap();
        let r = row(730, &s, &[None, Some(42)]);
        assert_eq!(r.level, Level::Ok);
        assert_eq!(r.summary, "Reached 1 of 2 relay sites. Nearest: Example City B, 42 ms.");
        assert!(r.from_pc);
        assert_eq!(row(730, &s, &[None, None]).level, Level::Unknown);
        let three = [s[0].clone(), s[1].clone(), s[0].clone()];
        let r = row(730, &three, &[None, Some(42), None]);
        assert_eq!(r.level, Level::Notice);
        assert_eq!(r.summary, "Reached only 1 of 3 relay sites. Nearest: Example City B, 42 ms.");
    }
}
