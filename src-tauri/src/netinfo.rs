//! "Your connection": what this PC's internet link looks like.
//!
//! - `connection()` reads Windows' own adapter tables. Nothing is sent.
//! - `public()` (on click only) asks Cloudflare which address and network
//!   the PC shows to the internet. The answer goes to the page and nowhere
//!   else: never stored, logged or written to a file.
//! - `hops()` (on click only) times the router with one ICMP echo, and the
//!   provider's first router with a short TTL trace.
//!
//! The adapter helpers here are shared with the speed test.

use std::ffi::c_void;
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr};
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};
use windows::Win32::NetworkManagement::IpHelper::{
    GetAdaptersAddresses, GetBestInterface, GetIfEntry2, IcmpCloseHandle, IcmpCreateFile, IcmpSendEcho2, GAA_FLAG_INCLUDE_GATEWAYS,
    GAA_FLAG_SKIP_ANYCAST, GAA_FLAG_SKIP_MULTICAST, ICMP_ECHO_REPLY, IP_ADAPTER_ADDRESSES_LH, IP_OPTION_INFORMATION, IP_SUCCESS,
    IP_TTL_EXPIRED_TRANSIT, MIB_IF_ROW2,
};
use windows::Win32::Networking::WinSock::SOCKET_ADDRESS;

// ---------- the adapter internet traffic leaves through ----------

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum LinkKind {
    Cable,
    Wifi,
    Vpn,
    Other,
}

impl LinkKind {
    /// As stored in `speed_runs.link`.
    pub fn as_str(self) -> &'static str {
        match self {
            LinkKind::Cable => "cable",
            LinkKind::Wifi => "wifi",
            LinkKind::Vpn => "vpn",
            LinkKind::Other => "other",
        }
    }
}

const IF_TYPE_ETHERNET: u32 = 6;
const IF_TYPE_PPP: u32 = 23;
const IF_TYPE_PROP_VIRTUAL: u32 = 53;
const IF_TYPE_IEEE80211: u32 = 71;
const IF_TYPE_TUNNEL: u32 = 131;
const IF_TYPE_WWAN: [u32; 2] = [243, 244];

/// Words in an adapter's name that mean a VPN, for virtual adapters that
/// call themselves Ethernet.
const VPN_WORDS: [&str; 10] = ["vpn", "wireguard", "tap-", "tap ", "tun", "openvpn", "wintun", "tailscale", "zerotier", "anyconnect"];

/// Cable, Wi-Fi, VPN or something else, from the adapter's type, whether
/// it's a real piece of hardware, and its name.
pub fn classify(if_type: u32, hardware: bool, description: &str) -> LinkKind {
    let d = description.to_ascii_lowercase();
    if VPN_WORDS.iter().any(|w| d.contains(w)) || matches!(if_type, IF_TYPE_PPP | IF_TYPE_PROP_VIRTUAL | IF_TYPE_TUNNEL) {
        return LinkKind::Vpn;
    }
    match if_type {
        IF_TYPE_IEEE80211 => LinkKind::Wifi,
        IF_TYPE_ETHERNET if hardware => LinkKind::Cable,
        // A software adapter that says it's Ethernet and isn't a known VPN
        // (a virtual switch, for example) stays "other".
        t if IF_TYPE_WWAN.contains(&t) => LinkKind::Other,
        _ => LinkKind::Other,
    }
}

/// The interface that traffic to `dest` (by default 1.1.1.1) leaves
/// through. Reads the routing table only.
pub fn route_index(dest: Option<Ipv4Addr>) -> Option<u32> {
    let ip = dest.unwrap_or(Ipv4Addr::new(1, 1, 1, 1));
    let mut idx = 0u32;
    (unsafe { GetBestInterface(u32::from_ne_bytes(ip.octets()), &mut idx) } == 0).then_some(idx)
}

pub fn if_row(index: u32) -> Option<MIB_IF_ROW2> {
    let mut row = MIB_IF_ROW2 { InterfaceIndex: index, ..Default::default() };
    (unsafe { GetIfEntry2(&mut row) }.0 == 0).then_some(row)
}

fn wide(s: &[u16]) -> String {
    String::from_utf16_lossy(&s[..s.iter().position(|&c| c == 0).unwrap_or(s.len())]).trim().to_string()
}

/// Bits per second to Mbps; None when the driver doesn't say.
fn link_mbps(bps: u64) -> Option<f64> {
    (bps > 0 && bps < u64::MAX / 2).then(|| bps as f64 / 1e6)
}

/// The link the speed test runs over. Never holds a network name.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LinkInfo {
    pub kind: LinkKind,
    /// The adapter's model, for example "Intel(R) Ethernet Controller I225-V". Shown, never stored.
    pub adapter: Option<String>,
    /// What Windows calls it, for example "Ethernet 2". Shown, never stored.
    pub alias: Option<String>,
    /// Link speed the adapter reports, Mbps.
    pub down_mbps: Option<f64>,
    pub up_mbps: Option<f64>,
    /// Packet size, bytes.
    pub mtu: Option<u32>,
    /// Signal strength in dBm, on Wi-Fi.
    pub wifi_signal: Option<i32>,
    /// Interface index, for the counters. Not shown.
    #[serde(skip)]
    pub index: u32,
}

pub fn link_of(index: u32) -> Option<LinkInfo> {
    let row = if_row(index)?;
    let adapter = wide(&row.Description);
    let hardware = row.InterfaceAndOperStatusFlags._bitfield & 1 != 0;
    let kind = classify(row.Type, hardware, &adapter);
    let wifi_signal = if kind == LinkKind::Wifi { crate::wifi::signal_now() } else { None };
    let alias = wide(&row.Alias);
    Some(LinkInfo {
        kind,
        adapter: (!adapter.is_empty()).then_some(adapter),
        alias: (!alias.is_empty()).then_some(alias),
        down_mbps: link_mbps(row.ReceiveLinkSpeed),
        up_mbps: link_mbps(row.TransmitLinkSpeed),
        mtu: (row.Mtu > 0 && row.Mtu < 65536).then_some(row.Mtu),
        wifi_signal,
        index,
    })
}

/// The link traffic to `dest` (by default 1.1.1.1) uses.
pub fn link(dest: Option<Ipv4Addr>) -> Option<LinkInfo> {
    link_of(route_index(dest)?)
}

// ---------- addresses ----------

/// 100.64.0.0/10: shared with other customers by the provider (CGNAT).
pub fn is_cgnat(ip: IpAddr) -> bool {
    matches!(ip, IpAddr::V4(v) if v.octets()[0] == 100 && (64..128).contains(&v.octets()[1]))
}

/// Home and local addresses that never reach the internet.
pub fn is_private(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(v) => v.is_private() || v.is_loopback() || v.is_link_local(),
        IpAddr::V6(v) => v.is_loopback() || (v.segments()[0] & 0xfe00) == 0xfc00 || (v.segments()[0] & 0xffc0) == 0xfe80,
    }
}

/// A global IPv6 address (2000::/3).
fn is_global_v6(v: Ipv6Addr) -> bool {
    (v.segments()[0] & 0xe000) == 0x2000
}

fn sock_ip(sa: &SOCKET_ADDRESS) -> Option<IpAddr> {
    if sa.lpSockaddr.is_null() {
        return None;
    }
    let p = sa.lpSockaddr as *const u8;
    let len = sa.iSockaddrLength as usize;
    let family = unsafe { (p as *const u16).read_unaligned() };
    match family {
        2 if len >= 8 => {
            let mut b = [0u8; 4];
            unsafe { std::ptr::copy_nonoverlapping(p.add(4), b.as_mut_ptr(), 4) };
            Some(IpAddr::V4(Ipv4Addr::from(b)))
        }
        23 if len >= 24 => {
            let mut b = [0u8; 16];
            unsafe { std::ptr::copy_nonoverlapping(p.add(8), b.as_mut_ptr(), 16) };
            Some(IpAddr::V6(Ipv6Addr::from(b)))
        }
        _ => None,
    }
}

/// Who runs a DNS server, from a short table of public ones.
pub fn dns_label(ip: IpAddr, gateway: Option<IpAddr>) -> &'static str {
    if Some(ip) == gateway {
        return "Your router";
    }
    let s = ip.to_string();
    const TABLE: [(&str, &[&str]); 7] = [
        ("Cloudflare", &["1.1.1.1", "1.0.0.1", "1.1.1.2", "1.0.0.2", "1.1.1.3", "1.0.0.3", "2606:4700:4700::1111", "2606:4700:4700::1001"]),
        ("Google", &["8.8.8.8", "8.8.4.4", "2001:4860:4860::8888", "2001:4860:4860::8844"]),
        ("Quad9", &["9.9.9.9", "149.112.112.112", "9.9.9.10", "9.9.9.11", "2620:fe::fe", "2620:fe::9"]),
        ("OpenDNS", &["208.67.222.222", "208.67.220.220", "2620:119:35::35", "2620:119:53::53"]),
        ("AdGuard", &["94.140.14.14", "94.140.15.15", "2a10:50c0::ad1:ff", "2a10:50c0::ad2:ff"]),
        ("Control D", &["76.76.2.0", "76.76.10.0"]),
        ("CleanBrowsing", &["185.228.168.9", "185.228.169.9"]),
    ];
    if let Some((name, _)) = TABLE.iter().find(|(_, ips)| ips.contains(&s.as_str())) {
        return name;
    }
    if is_private(ip) {
        "On your network"
    } else {
        "Not a public one FX knows; often your provider's"
    }
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Dns {
    pub address: String,
    pub label: String,
}

/// The local side of the connection. Nothing here is sent anywhere.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Connection {
    /// None when Windows has no route to the internet.
    pub link: Option<LinkInfo>,
    /// The router's address on this network, for example "192.168.1.1".
    pub gateway: Option<String>,
    pub dns: Vec<Dns>,
    /// The adapter has a global IPv6 address (`public()` says whether it works).
    pub ipv6: bool,
    /// Always None: the band can't be read without the network's details,
    /// which FX doesn't read. The page says "band unknown".
    pub wifi_band: Option<String>,
}

pub fn connection() -> Connection {
    let index = route_index(None);
    let link = index.and_then(link_of);
    let mut out = Connection { link, gateway: None, dns: Vec::new(), ipv6: false, wifi_band: None };
    let Some(index) = index else { return out };
    let flags = GAA_FLAG_INCLUDE_GATEWAYS | GAA_FLAG_SKIP_ANYCAST | GAA_FLAG_SKIP_MULTICAST;
    let mut size = 16 * 1024u32;
    let mut buf: Vec<u64> = Vec::new();
    for _ in 0..3 {
        buf = vec![0u64; size as usize / 8 + 1];
        let code = unsafe { GetAdaptersAddresses(0, flags, None, Some(buf.as_mut_ptr() as *mut IP_ADAPTER_ADDRESSES_LH), &mut size) };
        match code {
            0 => break,
            111 => continue, // ERROR_BUFFER_OVERFLOW: `size` now says how much
            _ => return out,
        }
    }
    let mut a = buf.as_ptr() as *const IP_ADAPTER_ADDRESSES_LH;
    while !a.is_null() {
        let ad = unsafe { &*a };
        let idx = unsafe { ad.Anonymous1.Anonymous.IfIndex };
        if idx == index || ad.Ipv6IfIndex == index {
            let mut gws = Vec::new();
            let mut g = ad.FirstGatewayAddress;
            while !g.is_null() {
                let gw = unsafe { &*g };
                gws.extend(sock_ip(&gw.Address));
                g = gw.Next;
            }
            let gateway = gws.iter().find(|i| i.is_ipv4()).or(gws.first()).copied();
            out.gateway = gateway.map(|g| g.to_string());
            let mut d = ad.FirstDnsServerAddress;
            while !d.is_null() {
                let ds = unsafe { &*d };
                if let Some(ip) = sock_ip(&ds.Address) {
                    // fec0:0:0:ffff::1-3 are Windows' "none set" placeholders.
                    let placeholder = matches!(ip, IpAddr::V6(v) if (v.segments()[0] & 0xffc0) == 0xfec0);
                    if !placeholder && out.dns.len() < 8 {
                        out.dns.push(Dns { address: ip.to_string(), label: dns_label(ip, gateway).into() });
                    }
                }
                d = ds.Next;
            }
            let mut u = ad.FirstUnicastAddress;
            while !u.is_null() {
                let ua = unsafe { &*u };
                if matches!(sock_ip(&ua.Address), Some(IpAddr::V6(v)) if is_global_v6(v)) {
                    out.ipv6 = true;
                }
                u = ua.Next;
            }
            break;
        }
        a = ad.Next;
    }
    out
}

// ---------- public address (on click) ----------

/// What the internet sees. Returned to the page only. Debug hides the
/// addresses, so a stray `{:?}` can't put them in a log.
#[derive(Clone, Default, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Public {
    pub ipv4: Option<String>,
    pub ipv6: Option<String>,
    /// Two-letter country code.
    pub country: Option<String>,
    /// Filled only when Cloudflare's /meta answered.
    pub provider: Option<String>,
    pub asn: Option<u32>,
    pub city: Option<String>,
    /// The Cloudflare site that answered, a three-letter airport code.
    pub site: Option<String>,
    /// false: only the address and country could be read.
    pub full: bool,
}

#[derive(Debug, Default, PartialEq)]
pub struct Trace {
    pub ip: Option<IpAddr>,
    pub country: Option<String>,
    pub site: Option<String>,
}

/// Reads `ip=`, `loc=` and `colo=` from a `cdn-cgi/trace` answer and drops the rest.
pub fn parse_trace(text: &str) -> Trace {
    let mut t = Trace::default();
    for line in text.lines() {
        match line.split_once('=') {
            Some(("ip", v)) => t.ip = v.trim().parse().ok(),
            Some(("loc", v)) => t.country = country(v),
            Some(("colo", v)) => t.site = site_code(v),
            _ => {}
        }
    }
    t
}

/// A site code: three capital letters (an airport code), or nothing.
pub fn site_code(v: &str) -> Option<String> {
    let v = v.trim();
    (v.len() == 3 && v.bytes().all(|b| b.is_ascii_uppercase())).then(|| v.to_string())
}

fn country(v: &str) -> Option<String> {
    let v = v.trim();
    (v.len() == 2 && v.bytes().all(|b| b.is_ascii_uppercase())).then(|| v.to_string())
}

/// Short plain text from the internet, or nothing.
fn clean(v: Option<String>) -> Option<String> {
    let v: String = v?.chars().filter(|c| !c.is_control()).take(80).collect();
    let v = v.trim().to_string();
    (!v.is_empty()).then_some(v)
}

#[derive(Deserialize)]
struct Meta {
    asn: Option<u32>,
    #[serde(rename = "asOrganization")]
    as_organization: Option<String>,
    country: Option<String>,
    city: Option<String>,
    colo: Option<MetaColo>,
}

#[derive(Deserialize)]
struct MetaColo {
    iata: Option<String>,
}

const UA: &str = "FXLauncher (connection info)";

async fn trace(client: &reqwest::Client, url: &str) -> Option<Trace> {
    let resp = client.get(url).send().await.ok()?;
    if !resp.status().is_success() {
        return None;
    }
    let body = crate::artwork::read_capped(resp, 4096).await.ok()?;
    Some(parse_trace(&String::from_utf8_lossy(&body)))
}

async fn meta(client: &reqwest::Client) -> Option<Meta> {
    let resp = client.get("https://speed.cloudflare.com/meta").header("Origin", "https://speed.cloudflare.com").send().await.ok()?;
    if !resp.status().is_success() {
        return None;
    }
    serde_json::from_slice(&crate::artwork::read_capped(resp, 16 * 1024).await.ok()?).ok()
}

/// Asks Cloudflare, over IPv4 and IPv6 separately (by connecting to 1.1.1.1
/// and its IPv6 twin), which public addresses this PC has, and its /meta
/// page for the provider and city. Without /meta: address and country only.
pub async fn public() -> Result<Public, &'static str> {
    const NO: &str = "FX couldn't reach Cloudflare to look up your public address. Check your connection and try again.";
    let client = reqwest::Client::builder()
        .user_agent(UA)
        .timeout(Duration::from_secs(5))
        .connect_timeout(Duration::from_secs(3))
        .redirect(reqwest::redirect::Policy::none())
        .build()
        .map_err(|_| NO)?;
    let (v4, v6, m) = tokio::join!(
        trace(&client, "https://1.1.1.1/cdn-cgi/trace"),
        trace(&client, "https://[2606:4700:4700::1111]/cdn-cgi/trace"),
        meta(&client)
    );
    let v4 = v4.unwrap_or_default();
    let v6 = v6.unwrap_or_default();
    let mut out = Public {
        ipv4: v4.ip.filter(IpAddr::is_ipv4).map(|i| i.to_string()),
        ipv6: v6.ip.filter(IpAddr::is_ipv6).map(|i| i.to_string()),
        country: v4.country.or(v6.country),
        site: v4.site.or(v6.site),
        ..Default::default()
    };
    if let Some(m) = m {
        out.full = true;
        out.provider = clean(m.as_organization);
        out.asn = m.asn.filter(|a| *a > 0);
        out.city = clean(m.city);
        out.country = m.country.as_deref().and_then(country).or(out.country);
        out.site = m.colo.and_then(|c| c.iata).as_deref().and_then(site_code).or(out.site);
    }
    if out.ipv4.is_none() && out.ipv6.is_none() && !out.full {
        return Err(NO);
    }
    Ok(out)
}

// ---------- router and provider times (on click) ----------

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum HopKind {
    /// Your own network.
    Home,
    /// The provider's shared-address network (100.64.0.0/10).
    Shared,
    Internet,
    /// No answer at this step.
    Silent,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Hop {
    pub ttl: u8,
    pub kind: HopKind,
    pub ms: Option<f64>,
}

/// Hop addresses beyond the router aren't returned: they'd name the provider.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Hops {
    /// One DNS question to the first DNS server Windows uses, ms.
    pub dns_ms: Option<f64>,
    /// The router's address on this network.
    pub router: Option<String>,
    pub router_ms: Option<f64>,
    /// The first router out on the internet (usually the provider's).
    pub provider_ms: Option<f64>,
    pub hops: Vec<Hop>,
    /// A hop sits in 100.64.0.0/10: the provider shares one public address
    /// between customers (CGNAT).
    pub cgnat: bool,
}

pub fn hop_kind(ip: Option<IpAddr>) -> HopKind {
    match ip {
        None => HopKind::Silent,
        Some(i) if is_cgnat(i) => HopKind::Shared,
        Some(i) if is_private(i) => HopKind::Home,
        Some(_) => HopKind::Internet,
    }
}

/// The provider's first router: the first hop out on the internet.
pub fn provider_ms(hops: &[Hop]) -> Option<f64> {
    hops.iter().find(|h| h.kind == HopKind::Internet).and_then(|h| h.ms)
}

struct Icmp(windows::Win32::Foundation::HANDLE);

impl Drop for Icmp {
    fn drop(&mut self) {
        let _ = unsafe { IcmpCloseHandle(self.0) };
    }
}

impl Icmp {
    fn open() -> Option<Icmp> {
        unsafe { IcmpCreateFile() }.ok().filter(|h| !h.is_invalid()).map(Icmp)
    }

    /// One echo to `dest` with `ttl`: who answered and how long it took.
    /// Times come from `Instant`, since Windows reports whole milliseconds.
    fn echo(&self, dest: Ipv4Addr, ttl: u8, timeout_ms: u32) -> Option<(Ipv4Addr, f64, bool)> {
        let data = [0x46u8; 32];
        let opts = IP_OPTION_INFORMATION { Ttl: ttl, ..Default::default() };
        let mut reply = [0u64; 64];
        let started = Instant::now();
        let n = unsafe {
            IcmpSendEcho2(
                self.0,
                None,
                None,
                None,
                u32::from_ne_bytes(dest.octets()),
                data.as_ptr() as *const c_void,
                data.len() as u16,
                Some(&opts),
                reply.as_mut_ptr() as *mut c_void,
                std::mem::size_of_val(&reply) as u32,
                timeout_ms,
            )
        };
        let ms = started.elapsed().as_secs_f64() * 1000.0;
        let r = unsafe { (reply.as_ptr() as *const ICMP_ECHO_REPLY).read_unaligned() };
        let from = Ipv4Addr::from(r.Address.to_ne_bytes());
        match r.Status {
            IP_SUCCESS if n > 0 => Some((from, ms, true)),
            IP_TTL_EXPIRED_TRANSIT if !from.is_unspecified() => Some((from, ms, false)),
            _ => None,
        }
    }
}

/// Times the router (one echo) and the first few hops towards 1.1.1.1 (one
/// echo each, at most 8 steps of 0.8 s), stopping at the first hop out on
/// the internet. Blocking: run it off the async workers.
pub fn hops() -> Hops {
    let gateway = connection().gateway.and_then(|g| g.parse::<Ipv4Addr>().ok());
    let mut out = Hops { dns_ms: None, router: gateway.map(|g| g.to_string()), router_ms: None, provider_ms: None, hops: Vec::new(), cgnat: false };
    let Some(icmp) = Icmp::open() else { return out };
    if let Some(g) = gateway {
        out.router_ms = icmp.echo(g, 64, 1000).filter(|(_, _, reached)| *reached).map(|(_, ms, _)| ms);
    }
    for ttl in 1..=8u8 {
        let got = icmp.echo(Ipv4Addr::new(1, 1, 1, 1), ttl, 800);
        let kind = hop_kind(got.map(|(ip, _, _)| IpAddr::V4(ip)));
        out.hops.push(Hop { ttl, kind, ms: got.map(|(_, ms, _)| ms) });
        if kind == HopKind::Internet || got.is_some_and(|(_, _, reached)| reached) {
            break;
        }
    }
    out.cgnat = out.hops.iter().any(|h| h.kind == HopKind::Shared);
    out.provider_ms = provider_ms(&out.hops);
    out
}

/// The router and provider times (blocking ICMP, off the async workers)
/// and the DNS lookup time, together.
pub async fn times() -> Hops {
    let dns = tokio::task::spawn_blocking(|| dns_target(&connection())).await.ok().flatten();
    let lookup = async {
        match dns {
            Some(s) => dns_ms(s, "speed.cloudflare.com").await,
            None => None,
        }
    };
    let (hops, dns_ms) = tokio::join!(tokio::task::spawn_blocking(hops), lookup);
    let mut out = hops.unwrap_or(Hops { dns_ms: None, router: None, router_ms: None, provider_ms: None, hops: Vec::new(), cgnat: false });
    out.dns_ms = dns_ms;
    out
}

impl std::fmt::Debug for Public {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Public")
            .field("ipv4", &self.ipv4.as_ref().map(|_| "hidden"))
            .field("ipv6", &self.ipv6.as_ref().map(|_| "hidden"))
            .field("country", &self.country)
            .field("asn", &self.asn)
            .field("site", &self.site)
            .field("full", &self.full)
            .finish_non_exhaustive()
    }
}

// ---------- DNS lookup time ----------

/// The DNS server to time: the first one Windows uses, skipping link-local
/// IPv6 ones, which can't be reached without a scope id.
pub fn dns_target(c: &Connection) -> Option<IpAddr> {
    c.dns.iter().filter_map(|d| d.address.parse::<IpAddr>().ok()).find(|ip| !matches!(ip, IpAddr::V6(v) if v.is_unicast_link_local()))
}

/// A DNS question for `name`'s IPv4 address, recursion wanted.
pub fn dns_query(id: u16, name: &str) -> Vec<u8> {
    let mut q = Vec::with_capacity(18 + name.len());
    q.extend_from_slice(&id.to_be_bytes());
    q.extend_from_slice(&[0x01, 0x00, 0, 1, 0, 0, 0, 0, 0, 0]);
    for label in name.trim_end_matches('.').split('.').filter(|l| !l.is_empty() && l.len() < 64) {
        q.push(label.len() as u8);
        q.extend_from_slice(label.as_bytes());
    }
    q.extend_from_slice(&[0, 0, 1, 0, 1]);
    q
}

/// Times one question straight to `server`, so Windows' own cache can't
/// answer it. The question names the test server, nothing about this PC.
pub async fn dns_ms(server: IpAddr, name: &str) -> Option<f64> {
    let bind = if server.is_ipv4() { "0.0.0.0:0" } else { "[::]:0" };
    let sock = tokio::net::UdpSocket::bind(bind).await.ok()?;
    sock.connect((server, 53)).await.ok()?;
    let id = (std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap_or_default().subsec_nanos() >> 8) as u16;
    let started = Instant::now();
    sock.send(&dns_query(id, name)).await.ok()?;
    let mut buf = [0u8; 512];
    let answered = tokio::time::timeout(Duration::from_millis(1500), async {
        loop {
            let n = sock.recv(&mut buf).await.ok()?;
            if n >= 12 && buf[..2] == id.to_be_bytes() && buf[2] & 0x80 != 0 {
                // An error answer (SERVFAIL, REFUSED...) isn't a lookup time.
                return Some(buf[3] & 0x0f == 0);
            }
        }
    })
    .await;
    matches!(answered, Ok(Some(true))).then(|| (started.elapsed().as_secs_f64() * 10_000.0).round() / 10.0)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ip(s: &str) -> IpAddr {
        s.parse().unwrap()
    }

    #[test]
    fn site_codes() {
        assert_eq!(site_code("TST"), Some("TST".into()));
        assert_eq!(site_code(" iad"), None);
        assert_eq!(site_code("LONDON"), None);
    }

    #[test]
    fn link_kinds() {
        assert_eq!(classify(6, true, "Realtek PCIe 2.5GbE Family Controller"), LinkKind::Cable);
        assert_eq!(classify(71, true, "Intel(R) Wi-Fi 6E AX211 160MHz"), LinkKind::Wifi);
        assert_eq!(classify(6, false, "TAP-Windows Adapter V9"), LinkKind::Vpn);
        assert_eq!(classify(53, false, "WireGuard Tunnel"), LinkKind::Vpn);
        assert_eq!(classify(131, false, "Something"), LinkKind::Vpn);
        assert_eq!(classify(6, false, "Hyper-V Virtual Ethernet Adapter"), LinkKind::Other);
        assert_eq!(classify(243, true, "Mobile Broadband"), LinkKind::Other);
        assert_eq!(LinkKind::Wifi.as_str(), "wifi");
    }

    #[test]
    fn address_kinds() {
        assert!(is_cgnat(ip("100.64.0.1")) && is_cgnat(ip("100.127.255.254")));
        assert!(!is_cgnat(ip("100.128.0.1")) && !is_cgnat(ip("100.63.255.255")));
        assert!(is_private(ip("192.168.1.1")) && is_private(ip("10.0.0.1")) && is_private(ip("fd00::1")) && is_private(ip("fe80::1")));
        assert!(!is_private(ip("203.0.113.7")) && !is_private(ip("2001:db8::1")));
        assert_eq!(hop_kind(None), HopKind::Silent);
        assert_eq!(hop_kind(Some(ip("192.168.0.1"))), HopKind::Home);
        assert_eq!(hop_kind(Some(ip("100.70.1.1"))), HopKind::Shared);
        assert_eq!(hop_kind(Some(ip("198.51.100.1"))), HopKind::Internet);
        let hops = vec![
            Hop { ttl: 1, kind: HopKind::Home, ms: Some(0.4) },
            Hop { ttl: 2, kind: HopKind::Silent, ms: None },
            Hop { ttl: 3, kind: HopKind::Internet, ms: Some(6.2) },
        ];
        assert_eq!(provider_ms(&hops), Some(6.2));
    }

    #[test]
    fn dns_labels() {
        let gw = Some(ip("192.168.1.1"));
        assert_eq!(dns_label(ip("192.168.1.1"), gw), "Your router");
        assert_eq!(dns_label(ip("1.1.1.1"), gw), "Cloudflare");
        assert_eq!(dns_label(ip("2001:4860:4860::8888"), gw), "Google");
        assert_eq!(dns_label(ip("9.9.9.9"), gw), "Quad9");
        assert_eq!(dns_label(ip("208.67.222.222"), gw), "OpenDNS");
        assert_eq!(dns_label(ip("94.140.14.14"), gw), "AdGuard");
        assert_eq!(dns_label(ip("192.168.1.2"), gw), "On your network");
        assert_eq!(dns_label(ip("198.51.100.53"), gw), "Not a public one FX knows; often your provider's");
    }

    #[test]
    fn dns_target_skips_link_local() {
        let d = |a: &str| Dns { address: a.into(), label: String::new() };
        let mut c = Connection { link: None, gateway: None, dns: vec![d("fe80::1"), d("192.168.1.1")], ipv6: false, wifi_band: None };
        assert_eq!(dns_target(&c), Some(ip("192.168.1.1")));
        c.dns = vec![d("fe80::1")];
        assert_eq!(dns_target(&c), None);
    }

    #[test]
    fn debug_hides_the_address() {
        let p = Public { ipv4: Some("203.0.113.9".into()), ipv6: Some("2001:db8::9".into()), ..Default::default() };
        let s = format!("{p:?}");
        assert!(!s.contains("203.0.113.9") && !s.contains("2001:db8::9") && s.contains("hidden"));
    }

    #[test]
    fn trace_keeps_only_address_country_and_site() {
        let t = parse_trace("fl=1f1\nh=1.1.1.1\nip=203.0.113.47\nts=1.2\nuag=x\ncolo=TST\nloc=US\ntls=TLSv1.3\n");
        assert_eq!(t, Trace { ip: Some(ip("203.0.113.47")), country: Some("US".into()), site: Some("TST".into()) });
        assert_eq!(parse_trace("ip=not an ip\nloc=USA\n"), Trace::default());
    }

    #[test]
    fn text_from_the_internet_is_trimmed() {
        assert_eq!(clean(Some("  Northwind\u{0}Fiber ".into())), Some("NorthwindFiber".into()));
        assert_eq!(clean(Some("   ".into())), None);
        assert_eq!(clean(Some("x".repeat(200))).map(|s| s.len()), Some(80));
    }

    #[test]
    fn meta_reads_only_what_it_needs() {
        let m: Meta = serde_json::from_str(
            r#"{"hostname":"h","clientIp":"203.0.113.47","asn":64512,"asOrganization":"Northwind Fiber","country":"US","city":"Springfield","latitude":"1","colo":{"iata":"TST","lat":1.0}}"#,
        )
        .unwrap();
        assert_eq!((m.asn, m.as_organization.as_deref(), m.city.as_deref()), (Some(64512), Some("Northwind Fiber"), Some("Springfield")));
        assert_eq!(m.colo.and_then(|c| c.iata).as_deref(), Some("TST"));
    }

    /// Live, local only: prints the link kind and what the adapter reports,
    /// never addresses. `cargo test --no-default-features -- --ignored live_connection --nocapture`
    #[test]
    #[ignore]
    fn live_connection() {
        let c = connection();
        let l = c.link.as_ref();
        println!("kind {:?}, link {:?} Mbps, mtu {:?}", l.map(|l| l.kind), l.and_then(|l| l.down_mbps), l.and_then(|l| l.mtu));
        println!("gateway found: {}, dns labels: {:?}, ipv6 address: {}", c.gateway.is_some(), c.dns.iter().map(|d| &d.label).collect::<Vec<_>>(), c.ipv6);
    }

    #[test]
    fn dns_question_bytes() {
        let q = dns_query(0x1234, "speed.cloudflare.com");
        assert_eq!(&q[..12], &[0x12, 0x34, 1, 0, 0, 1, 0, 0, 0, 0, 0, 0]);
        assert_eq!(&q[12..18], b"speed");
        assert_eq!(&q[q.len() - 5..], &[0, 0, 1, 0, 1]);
        assert_eq!(q.len(), 12 + 22 + 4);
    }

    /// Live, a few ICMP echoes and one DNS question: prints hop kinds and times, never addresses.
    #[test]
    #[ignore]
    fn live_hops() {
        let h = tokio::runtime::Runtime::new().unwrap().block_on(times());
        println!("dns {:?} ms, router {:?} ms, provider {:?} ms, cgnat {}", h.dns_ms, h.router_ms, h.provider_ms, h.cgnat);
        for hop in &h.hops {
            println!("  ttl {} {:?} {:?}", hop.ttl, hop.kind, hop.ms);
        }
    }

    /// Live, three tiny requests to Cloudflare: prints which parts came back, never their values.
    #[test]
    #[ignore]
    fn live_public() {
        let rt = tokio::runtime::Runtime::new().unwrap();
        let p = rt.block_on(public()).unwrap();
        println!(
            "v4 {} v6 {} country {} provider {} asn {} city {} site {} full {}",
            p.ipv4.is_some(),
            p.ipv6.is_some(),
            p.country.is_some(),
            p.provider.is_some(),
            p.asn.is_some(),
            p.city.is_some(),
            p.site.is_some(),
            p.full
        );
    }
}
