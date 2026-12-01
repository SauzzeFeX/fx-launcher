//! Network lane: round-trip time, resends and pauses in incoming data for the
//! game's own connections, from Windows' own event tracing (ETW), in real
//! time. Works without admin for members of Performance Log Users (checked at
//! medium integrity; Kernel-Network, by contrast, needs admin, so incoming
//! data comes from TCPIP too). Only a few event types are let through (an
//! event-ID filter), and FX keeps numbers
//! only: no addresses, ports or packet contents are stored. If Windows
//! answers "access denied", the lane stays off for the rest of the run.

use std::collections::{HashMap, HashSet};
use std::ffi::c_void;
use std::mem::size_of;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;

use windows::core::{GUID, PCWSTR, PWSTR};
use windows::Win32::System::Diagnostics::Etw::{
    CloseTrace, ControlTraceW, EnableTraceEx2, OpenTraceW, ProcessTrace, StartTraceW, CONTROLTRACE_HANDLE, ENABLE_TRACE_PARAMETERS,
    ENABLE_TRACE_PARAMETERS_VERSION_2, EVENT_CONTROL_CODE_ENABLE_PROVIDER, EVENT_FILTER_DESCRIPTOR, EVENT_FILTER_TYPE_EVENT_ID, EVENT_RECORD,
    EVENT_TRACE_CONTROL_STOP, EVENT_TRACE_LOGFILEW, EVENT_TRACE_PROPERTIES, EVENT_TRACE_REAL_TIME_MODE,
    PROCESSTRACE_HANDLE, PROCESS_TRACE_MODE_EVENT_RECORD, PROCESS_TRACE_MODE_RAW_TIMESTAMP, PROCESS_TRACE_MODE_REAL_TIME,
    WNODE_FLAG_TRACED_GUID,
};
use windows::Win32::System::Performance::QueryPerformanceFrequency;

static DENIED: AtomicBool = AtomicBool::new(false);
/// A lane of this FX is running (so quitting stops its session).
static RUNNING: AtomicBool = AtomicBool::new(false);
const ERROR_ACCESS_DENIED: u32 = 5;
const ERROR_ALREADY_EXISTS: u32 = 183;
const SESSION: &str = "FX Launcher network lane";
const INVALID_TRACE: u64 = u64::MAX;
/// EVENT_CONTROL_CODE_CAPTURE_STATE: asks the provider to list connections
/// that already exist.
const CAPTURE_STATE: u32 = 2;
/// Connections remembered at most; the map is trimmed to the game's above it.
const MAX_TCBS: usize = 4096;
/// Pauses longer than this mean the game wasn't talking (a menu, a loading
/// screen, an idle connection), not a stall, so they aren't counted.
const MAX_GAP_SECS: i64 = 30;

const TCPIP: GUID = GUID::from_u128(0x2f07e2ee_15db_40f1_90ef_9d7ba282188a);
/// Connect completed (1033), connection exists (1300, the answer to
/// CAPTURE_STATE), RTT sample (1341), resend round (1077), TCP data received
/// (1074), UDP data delivered (1170).
const TCP_CONNECT: u16 = 1033;
const TCP_EXISTS: u16 = 1300;
const TCP_RTT: u16 = 1341;
const TCP_RESEND: u16 = 1077;
const TCP_RECV: u16 = 1074;
const UDP_RECV: u16 = 1170;
const TCPIP_IDS: [u16; 6] = [TCP_CONNECT, TCP_EXISTS, TCP_RTT, TCP_RESEND, TCP_RECV, UDP_RECV];
/// ConnectPath | ReceivePath | SendPath keywords; level 5 because the RTT
/// sample is verbose.
const TCPIP_KEYWORDS: u64 = 0x4_0000_0000 | 0x2_0000_0000 | 0x1_0000_0000;

/// One second (give or take one: events arrive in batches) of the lane.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Second {
    /// Highest smoothed round-trip time Windows reported for the game's TCP
    /// connections, in ms. None without a sample.
    pub rtt_ms: Option<u32>,
    /// Resend rounds on the game's TCP connections. None when none of the
    /// game's TCP connections was heard from (nothing to say either way).
    pub resends: Option<u32>,
    /// Longest pause between two pieces of incoming data for the game that
    /// ended in this second, in ms. None with fewer than two arrivals.
    pub gap_ms: Option<u32>,
}

/// What the event callback adds up between reads. Pure, so it's tested
/// without a trace.
#[derive(Debug, Default)]
pub struct Tally {
    pids: HashSet<u32>,
    /// TCP connection (its kernel address) -> owning process.
    tcbs: HashMap<u64, u32>,
    rtt: Option<u32>,
    resends: u32,
    /// One of the game's TCP connections was heard from since the last take.
    tcp_seen: bool,
    last_recv: Option<i64>,
    gap: Option<i64>,
    /// Timestamp ticks per second.
    freq: i64,
    pub events: u64,
}

impl Tally {
    pub fn new(freq: i64) -> Tally {
        Tally { freq: freq.max(1), ..Default::default() }
    }

    /// The game's processes. Connections of other processes stay mapped, so
    /// a game process seen late still gets its earlier connections.
    pub fn watch(&mut self, pids: &[u32]) {
        let new: HashSet<u32> = pids.iter().copied().collect();
        if new != self.pids {
            self.pids = new;
            self.last_recv = None;
        }
    }

    pub fn connection(&mut self, tcb: u64, pid: u32) {
        if self.tcbs.len() >= MAX_TCBS {
            let keep = &self.pids;
            self.tcbs.retain(|_, p| keep.contains(p));
        }
        if self.tcbs.len() < MAX_TCBS {
            self.tcbs.insert(tcb, pid);
        }
    }

    /// Whether `tcb` is the game's; notes that the game's TCP was heard from.
    fn game_tcb(&mut self, tcb: u64) -> bool {
        let game = self.tcbs.get(&tcb).is_some_and(|p| self.pids.contains(p));
        self.tcp_seen |= game;
        game
    }

    pub fn rtt(&mut self, tcb: u64, srtt_ms: u32) {
        if self.game_tcb(tcb) {
            self.rtt = Some(self.rtt.map_or(srtt_ms, |r| r.max(srtt_ms)));
        }
    }

    pub fn resend(&mut self, tcb: u64) {
        if self.game_tcb(tcb) {
            self.resends += 1;
        }
    }

    /// UDP data arrived for `pid` at `ts` (timestamp ticks).
    pub fn received(&mut self, pid: u32, ts: i64) {
        if self.pids.contains(&pid) {
            self.arrival(ts);
        }
    }

    /// TCP data arrived on connection `tcb` at `ts`.
    pub fn received_tcp(&mut self, tcb: u64, ts: i64) {
        if self.game_tcb(tcb) {
            self.arrival(ts);
        }
    }

    fn arrival(&mut self, ts: i64) {
        if let Some(last) = self.last_recv {
            let g = ts - last;
            if g > 0 && g <= MAX_GAP_SECS * self.freq {
                self.gap = Some(self.gap.map_or(g, |x| x.max(g)));
            }
        }
        self.last_recv = Some(self.last_recv.map_or(ts, |l| l.max(ts)));
    }

    /// Everything since the last take, then starts over.
    pub fn take(&mut self) -> Second {
        let resends = std::mem::take(&mut self.resends);
        Second {
            rtt_ms: self.rtt.take(),
            resends: std::mem::take(&mut self.tcp_seen).then_some(resends),
            gap_ms: self.gap.take().map(|g| (g as i128 * 1000 / self.freq as i128).min(u32::MAX as i128) as u32),
        }
    }
}

/// Reads little-endian fields from an event's data, failing on short data.
struct Fields<'a>(&'a [u8]);

impl Fields<'_> {
    fn take(&mut self, n: usize) -> Option<&[u8]> {
        if self.0.len() < n {
            return None;
        }
        let (a, b) = self.0.split_at(n);
        self.0 = b;
        Some(a)
    }
    fn u32(&mut self) -> Option<u32> {
        self.take(4).map(|b| u32::from_le_bytes(b.try_into().unwrap()))
    }
    fn ptr(&mut self, wide: bool) -> Option<u64> {
        if wide {
            self.take(8).map(|b| u64::from_le_bytes(b.try_into().unwrap()))
        } else {
            self.u32().map(u64::from)
        }
    }
    /// A length-prefixed address (SOCKADDR_IN/IN6), skipped.
    fn skip_address(&mut self) -> Option<()> {
        self.loopback().map(|_| ())
    }
    /// A length-prefixed address: only whether it's this PC's loopback is
    /// looked at, and nothing of it is kept.
    fn loopback(&mut self) -> Option<bool> {
        let n = self.u32()? as usize;
        let a = self.take(n)?;
        Some(match a {
            [2, 0, _, _, 127, ..] => true,                                      // AF_INET 127.x
            [23, 0, _, _, _, _, _, _, ip @ ..] if ip.len() >= 16 => ip[..16] == [0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 1], // AF_INET6 ::1
            _ => false,
        })
    }
}

/// What one event means to the lane.
#[derive(Debug, PartialEq, Eq)]
pub enum Event {
    Connection { tcb: u64, pid: u32 },
    Rtt { tcb: u64, srtt_us: u32 },
    Resend { tcb: u64 },
    Received { pid: u32 },
    ReceivedTcp { tcb: u64 },
}

/// Parses the fields FX uses from a TCPIP event, by the layouts Windows
/// itself decodes (`Get-WinEvent` on a captured trace). Connections to this
/// PC itself (a launcher's local agent) are left out: they'd show a
/// near-zero RTT and data that never crossed the network.
pub fn parse(id: u16, data: &[u8], wide: bool) -> Option<Event> {
    let mut f = Fields(data);
    match id {
        // LocalAddressLength, LocalAddress, RemoteAddressLength, RemoteAddress, Status, ProcessId, Compartment, Tcb
        TCP_CONNECT => {
            f.skip_address()?;
            let remote_lo = f.loopback()?;
            let (_status, pid, _compartment) = (f.u32()?, f.u32()?, f.u32()?);
            let tcb = f.ptr(wide)?;
            (!remote_lo).then_some(Event::Connection { tcb, pid })
        }
        // Tcb, LocalAddressLength, LocalAddress, RemoteAddressLength, RemoteAddress, State, Pid
        TCP_EXISTS => {
            let tcb = f.ptr(wide)?;
            f.skip_address()?;
            let remote_lo = f.loopback()?;
            let _state = f.u32()?;
            let pid = f.u32()?;
            (!remote_lo).then_some(Event::Connection { tcb, pid })
        }
        // Tcb, RttSample, RttVar, SRTT; in microseconds (checked against
        // ping: 4-6 ms connections read 4000-6000, loopback ones 13-35).
        TCP_RTT => {
            let tcb = f.ptr(wide)?;
            let (_sample, _var) = (f.u32()?, f.u32()?);
            Some(Event::Rtt { tcb, srtt_us: f.u32()? })
        }
        // Tcb, ...
        TCP_RESEND => Some(Event::Resend { tcb: f.ptr(wide)? }),
        // Tcb, NumBytes, SeqNo, NumPkt
        TCP_RECV => Some(Event::ReceivedTcp { tcb: f.ptr(wide)? }),
        // Endpoint, NumMessages, NumBytes, LocalSockAddrLength, LocalSockAddr, RemoteSockAddrLength, RemoteSockAddr, Pid
        UDP_RECV => {
            let _endpoint = f.ptr(wide)?;
            let (_messages, _bytes) = (f.u32()?, f.u32()?);
            f.skip_address()?;
            let remote_lo = f.loopback()?;
            let pid = f.u32()?;
            (!remote_lo).then_some(Event::Received { pid })
        }
        _ => None,
    }
}

impl Tally {
    pub fn apply(&mut self, e: Event, ts: i64) {
        self.events += 1;
        match e {
            Event::Connection { tcb, pid } => self.connection(tcb, pid),
            Event::Rtt { tcb, srtt_us } => self.rtt(tcb, srtt_us.saturating_add(500) / 1000),
            Event::Resend { tcb } => self.resend(tcb),
            Event::Received { pid } => self.received(pid, ts),
            Event::ReceivedTcp { tcb } => self.received_tcp(tcb, ts),
        }
    }
}

unsafe extern "system" fn on_event(rec: *mut EVENT_RECORD) {
    if rec.is_null() {
        return;
    }
    let r = unsafe { &*rec };
    if r.UserContext.is_null() || r.UserData.is_null() {
        return;
    }
    let h = &r.EventHeader;
    if h.ProviderId != TCPIP {
        return;
    }
    // EVENT_HEADER_FLAG_32_BIT_HEADER: pointers are 4 bytes.
    let wide = h.Flags & 0x20 == 0;
    let data = unsafe { std::slice::from_raw_parts(r.UserData as *const u8, r.UserDataLength as usize) };
    if let Some(e) = parse(h.EventDescriptor.Id, data, wide) {
        let tally = unsafe { &*(r.UserContext as *const Mutex<Tally>) };
        if let Ok(mut t) = tally.lock() {
            t.apply(e, h.TimeStamp);
        }
    }
}

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(Some(0)).collect()
}

/// EVENT_TRACE_PROPERTIES followed by the session name, as ETW wants it.
fn properties() -> Vec<u64> {
    let name = wide(SESSION);
    let bytes = size_of::<EVENT_TRACE_PROPERTIES>() + name.len() * 2;
    let mut buf = vec![0u64; bytes.div_ceil(8)];
    let p = buf.as_mut_ptr() as *mut EVENT_TRACE_PROPERTIES;
    unsafe {
        (*p).Wnode.BufferSize = bytes as u32;
        (*p).Wnode.Flags = WNODE_FLAG_TRACED_GUID;
        // Timestamps from the performance counter.
        (*p).Wnode.ClientContext = 1;
        (*p).LogFileMode = EVENT_TRACE_REAL_TIME_MODE;
        (*p).BufferSize = 64;
        (*p).MinimumBuffers = 4;
        (*p).MaximumBuffers = 32;
        (*p).FlushTimer = 1;
        (*p).LoggerNameOffset = size_of::<EVENT_TRACE_PROPERTIES>() as u32;
    }
    buf
}

fn stop_session() {
    let mut props = properties();
    let name = wide(SESSION);
    let _ = unsafe {
        ControlTraceW(CONTROLTRACE_HANDLE { Value: 0 }, PCWSTR(name.as_ptr()), props.as_mut_ptr() as *mut EVENT_TRACE_PROPERTIES, EVENT_TRACE_CONTROL_STOP)
    };
}

/// Turns on `provider` for the session, letting only `ids` through.
fn enable(session: CONTROLTRACE_HANDLE, provider: &GUID, level: u8, keywords: u64, ids: &[u16]) -> u32 {
    // EVENT_FILTER_EVENT_ID: FilterIn, Reserved, Count, then the ids.
    let mut filter: Vec<u8> = vec![1, 0];
    filter.extend_from_slice(&(ids.len() as u16).to_le_bytes());
    for id in ids {
        filter.extend_from_slice(&id.to_le_bytes());
    }
    let mut desc = EVENT_FILTER_DESCRIPTOR { Ptr: filter.as_ptr() as u64, Size: filter.len() as u32, Type: EVENT_FILTER_TYPE_EVENT_ID };
    let params = ENABLE_TRACE_PARAMETERS {
        Version: ENABLE_TRACE_PARAMETERS_VERSION_2,
        EnableFilterDesc: &mut desc,
        FilterDescCount: 1,
        ..Default::default()
    };
    unsafe { EnableTraceEx2(session, provider, EVENT_CONTROL_CODE_ENABLE_PROVIDER.0, level, keywords, 0, 0, Some(&params)) }.0
}

/// A running lane. Stops its trace session when dropped.
pub struct Lane {
    session: CONTROLTRACE_HANDLE,
    trace: PROCESSTRACE_HANDLE,
    tally: *const Mutex<Tally>,
    thread: Option<JoinHandle<()>>,
}

// The raw pointer is to a Mutex, shared on purpose with the trace thread.
unsafe impl Send for Lane {}

impl Lane {
    /// Starts watching `pids` (the game's processes). None when Windows
    /// refuses (not in Performance Log Users) or the session can't start. A
    /// refusal keeps the lane off for the run.
    pub fn start(pids: &[u32]) -> Option<Lane> {
        if DENIED.load(Ordering::SeqCst) {
            return None;
        }
        let mut freq = 0i64;
        unsafe { QueryPerformanceFrequency(&mut freq) }.ok()?;
        let name = wide(SESSION);
        let mut session = CONTROLTRACE_HANDLE::default();
        let mut code = ERROR_ALREADY_EXISTS;
        for _ in 0..2 {
            let mut props = properties();
            code = unsafe { StartTraceW(&mut session, PCWSTR(name.as_ptr()), props.as_mut_ptr() as *mut EVENT_TRACE_PROPERTIES) }.0;
            if code != ERROR_ALREADY_EXISTS {
                break;
            }
            // A session left over from a crash: stop it and try once more.
            stop_session();
        }
        if code == ERROR_ACCESS_DENIED {
            DENIED.store(true, Ordering::SeqCst);
        }
        if code != 0 {
            return None;
        }
        let enabled = enable(session, &TCPIP, 5, TCPIP_KEYWORDS, &TCPIP_IDS);
        if enabled != 0 {
            if enabled == ERROR_ACCESS_DENIED {
                DENIED.store(true, Ordering::SeqCst);
            }
            stop_session();
            return None;
        }
        let mut t = Tally::new(freq);
        // Before the rundown below, so the game's existing connections count.
        t.watch(pids);
        let tally = Arc::into_raw(Arc::new(Mutex::new(t)));
        let mut logger = wide(SESSION);
        let mut log = EVENT_TRACE_LOGFILEW { LoggerName: PWSTR(logger.as_mut_ptr()), Context: tally as *mut c_void, ..Default::default() };
        log.Anonymous1.ProcessTraceMode = PROCESS_TRACE_MODE_REAL_TIME | PROCESS_TRACE_MODE_EVENT_RECORD | PROCESS_TRACE_MODE_RAW_TIMESTAMP;
        log.Anonymous2.EventRecordCallback = Some(on_event);
        let trace = unsafe { OpenTraceW(&mut log) };
        if trace.Value == INVALID_TRACE {
            stop_session();
            drop(unsafe { Arc::from_raw(tally) });
            return None;
        }
        let handle = trace.Value;
        let thread = std::thread::Builder::new()
            .name("fx-netlane".into())
            .spawn(move || {
                // Returns when the session stops; at once if Windows refuses
                // the consumer, which read() then notices.
                let code = unsafe { ProcessTrace(&[PROCESSTRACE_HANDLE { Value: handle }], None, None) }.0;
                if code == ERROR_ACCESS_DENIED {
                    DENIED.store(true, Ordering::SeqCst);
                }
            })
            .ok();
        let lane = Lane { session, trace, tally, thread };
        // On None, Drop stops the session and frees the tally.
        lane.thread.as_ref()?;
        // Connections that already exist (the game may have connected first).
        let _ = unsafe { EnableTraceEx2(session, &TCPIP, CAPTURE_STATE, 5, TCPIP_KEYWORDS, 0, 0, None) };
        RUNNING.store(true, Ordering::SeqCst);
        Some(lane)
    }

    fn tally(&self) -> &Mutex<Tally> {
        unsafe { &*self.tally }
    }

    /// Which processes are the game.
    pub fn watch(&self, pids: &[u32]) {
        if let Ok(mut t) = self.tally().lock() {
            t.watch(pids);
        }
    }

    /// The lane since the last read. None once its trace thread has ended
    /// (the session was stopped from outside, or Windows refused the reader).
    pub fn read(&self) -> Option<Second> {
        if self.thread.as_ref().is_none_or(|t| t.is_finished()) {
            return None;
        }
        self.tally().lock().ok().map(|mut t| t.take())
    }

    /// Events handled so far, and events Windows dropped (buffers full).
    #[cfg(test)]
    pub fn counts(&self) -> (u64, u32) {
        use windows::Win32::System::Diagnostics::Etw::EVENT_TRACE_CONTROL_QUERY;
        let events = self.tally().lock().map(|t| t.events).unwrap_or(0);
        let mut props = properties();
        let ok = unsafe { ControlTraceW(self.session, PCWSTR::null(), props.as_mut_ptr() as *mut EVENT_TRACE_PROPERTIES, EVENT_TRACE_CONTROL_QUERY) }.0 == 0;
        let lost = if ok { unsafe { (*(props.as_ptr() as *const EVENT_TRACE_PROPERTIES)).EventsLost } } else { 0 };
        (events, lost)
    }
}

impl Drop for Lane {
    fn drop(&mut self) {
        let mut props = properties();
        let _ = unsafe { ControlTraceW(self.session, PCWSTR::null(), props.as_mut_ptr() as *mut EVENT_TRACE_PROPERTIES, EVENT_TRACE_CONTROL_STOP) };
        let _ = unsafe { CloseTrace(self.trace) };
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
        drop(unsafe { Arc::from_raw(self.tally) });
        RUNNING.store(false, Ordering::SeqCst);
    }
}

/// Windows refused the lane earlier in this run, so it stays off until FX
/// restarts.
pub fn denied() -> bool {
    DENIED.load(Ordering::SeqCst)
}

/// On quitting: a lane's thread may not get to drop, so stop its session
/// here rather than leave it registered until the next check. Only when
/// this FX started one, so another FX's lane isn't stopped.
pub fn stop_on_exit() {
    if RUNNING.load(Ordering::SeqCst) {
        stop_session();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn connect(addr_len: u32, pid: u32, tcb: u64) -> Vec<u8> {
        let mut v = vec![];
        for _ in 0..2 {
            v.extend(addr_len.to_le_bytes());
            v.extend(vec![7u8; addr_len as usize]);
        }
        v.extend(0u32.to_le_bytes());
        v.extend(pid.to_le_bytes());
        v.extend(1u32.to_le_bytes());
        v.extend(tcb.to_le_bytes());
        v.extend(99u64.to_le_bytes()); // v1's ProcessStartKey
        v
    }

    #[test]
    fn parses_the_published_layouts() {
        assert_eq!(parse(TCP_CONNECT, &connect(16, 4242, 0xdead), true), Some(Event::Connection { tcb: 0xdead, pid: 4242 }));
        assert_eq!(parse(TCP_CONNECT, &connect(28, 7, 1), true), Some(Event::Connection { tcb: 1, pid: 7 }));
        let mut exists = 0xbeefu64.to_le_bytes().to_vec();
        for _ in 0..2 {
            exists.extend(16u32.to_le_bytes());
            exists.extend([0u8; 16]);
        }
        exists.extend(5u32.to_le_bytes());
        exists.extend(31u32.to_le_bytes());
        assert_eq!(parse(TCP_EXISTS, &exists, true), Some(Event::Connection { tcb: 0xbeef, pid: 31 }));
        let mut rtt = 9u64.to_le_bytes().to_vec();
        rtt.extend([12u32, 3, 25].iter().flat_map(|x| x.to_le_bytes()));
        assert_eq!(parse(TCP_RTT, &rtt, true), Some(Event::Rtt { tcb: 9, srtt_us: 25 }));
        // Connections and UDP data from this PC to itself are left out.
        let mut lo4 = connect(16, 1, 2);
        lo4[24..32].copy_from_slice(&[2, 0, 1, 187, 127, 0, 0, 1]); // remote 127.0.0.1
        assert_eq!(parse(TCP_CONNECT, &lo4, true), None);
        let mut lo6 = connect(28, 1, 2);
        lo6[36..64].copy_from_slice(&[[23u8, 0, 1, 187, 0, 0, 0, 0].as_slice(), &[0; 15], &[1], &[0; 4]].concat()); // remote ::1
        assert_eq!(parse(TCP_CONNECT, &lo6, true), None);
        let mut v4 = connect(16, 1, 2);
        v4[24..32].copy_from_slice(&[2, 0, 1, 187, 93, 184, 216, 34]);
        assert_eq!(parse(TCP_CONNECT, &v4, true), Some(Event::Connection { tcb: 2, pid: 1 }));
        let mut tcp_recv = 0x77u64.to_le_bytes().to_vec();
        tcp_recv.extend([1200u32, 5, 1].iter().flat_map(|x| x.to_le_bytes()));
        assert_eq!(parse(TCP_RECV, &tcp_recv, true), Some(Event::ReceivedTcp { tcb: 0x77 }));
        // 32-bit header: pointers are 4 bytes.
        let r32: Vec<u8> = [0x77u32, 1200, 5, 1].iter().flat_map(|x| x.to_le_bytes()).collect();
        assert_eq!(parse(TCP_RECV, &r32, false), Some(Event::ReceivedTcp { tcb: 0x77 }));
        let mut udp = 3u64.to_le_bytes().to_vec();
        udp.extend([1u32, 512].iter().flat_map(|x| x.to_le_bytes()));
        for n in [16u32, 28] {
            udp.extend(n.to_le_bytes());
            udp.extend(vec![0u8; n as usize]);
        }
        let mut udp_lo = udp.clone();
        udp_lo[40..48].copy_from_slice(&[23, 0, 0, 53, 0, 0, 0, 0]);
        udp_lo[63] = 1; // remote ::1
        udp.extend(55u32.to_le_bytes());
        udp.extend(8u64.to_le_bytes()); // ProcessStartKey
        assert_eq!(parse(UDP_RECV, &udp, true), Some(Event::Received { pid: 55 }));
        assert_eq!(parse(1169, &udp, true), None, "sends aren't receives");
        assert_eq!(parse(UDP_RECV, &udp_lo, true), None);
        // Short or hostile data fails instead of reading past the end.
        assert_eq!(parse(TCP_RTT, &rtt[..10], true), None);
        assert_eq!(parse(TCP_CONNECT, &u32::MAX.to_le_bytes(), true), None);
        assert_eq!(parse(UDP_RECV, &udp[..30], true), None);
    }

    #[test]
    fn counts_only_the_games_connections_and_data() {
        let mut t = Tally::new(1000); // 1 tick = 1 ms
        t.watch(&[10]);
        t.apply(Event::Connection { tcb: 1, pid: 10 }, 0);
        t.apply(Event::Connection { tcb: 2, pid: 20 }, 0);
        t.apply(Event::Rtt { tcb: 1, srtt_us: 30_000 }, 0);
        t.apply(Event::Rtt { tcb: 1, srtt_us: 44_600 }, 0);
        t.apply(Event::Rtt { tcb: 2, srtt_us: 900_000 }, 0);
        t.apply(Event::Resend { tcb: 1 }, 0);
        t.apply(Event::Resend { tcb: 2 }, 0);
        for ts in [100, 150] {
            t.apply(Event::Received { pid: 10 }, ts);
        }
        for ts in [900, 950] {
            t.apply(Event::ReceivedTcp { tcb: 1 }, ts);
        }
        t.apply(Event::Received { pid: 20 }, 5000);
        t.apply(Event::ReceivedTcp { tcb: 2 }, 5000);
        t.apply(Event::ReceivedTcp { tcb: 404 }, 5000);
        assert_eq!(t.take(), Second { rtt_ms: Some(45), resends: Some(1), gap_ms: Some(750) });
        // Starts over, but a pause spanning reads still counts when it ends.
        assert_eq!(t.take(), Second::default());
        t.apply(Event::Received { pid: 10 }, 3000);
        assert_eq!(t.take().gap_ms, Some(2050));
        // Only UDP heard from: resends are unknown, not "never".
        t.apply(Event::Received { pid: 10 }, 3100);
        assert_eq!(t.take(), Second { rtt_ms: None, resends: None, gap_ms: Some(100) });
        // A pause over 30 s is the game being quiet, not a stall.
        t.apply(Event::Received { pid: 10 }, 3100 + 31_000);
        assert_eq!(t.take().gap_ms, None);
        // A connection made before the game's process was known still counts.
        t.apply(Event::Connection { tcb: 3, pid: 30 }, 0);
        t.watch(&[10, 30]);
        t.apply(Event::Rtt { tcb: 3, srtt_us: 60_000 }, 0);
        assert_eq!(t.take().rtt_ms, Some(60));
        // Out-of-order arrivals never make a negative pause.
        t.apply(Event::Received { pid: 10 }, 2000);
        assert_eq!(t.take().gap_ms, None);
    }

    #[test]
    fn the_connection_map_stays_bounded() {
        let mut t = Tally::new(1000);
        t.watch(&[1]);
        t.connection(0, 1);
        for i in 1..(MAX_TCBS as u64 * 2) {
            t.connection(i, 2);
        }
        assert!(t.tcbs.len() <= MAX_TCBS);
        assert!(t.game_tcb(0), "the game's own connections survive trimming");
    }

    /// System-wide busy and total time, in 100 ns units.
    fn system_times() -> (u64, u64) {
        use windows::Win32::Foundation::FILETIME;
        use windows::Win32::System::Threading::GetSystemTimes;
        let [mut idle, mut kernel, mut user] = [FILETIME::default(); 3];
        let _ = unsafe { GetSystemTimes(Some(&mut idle), Some(&mut kernel), Some(&mut user)) };
        let t = |f: FILETIME| (f.dwHighDateTime as u64) << 32 | f.dwLowDateTime as u64;
        // Kernel time includes idle time.
        (t(kernel) + t(user) - t(idle), t(kernel) + t(user))
    }

    fn curl(args: &[&str]) -> std::process::Child {
        std::process::Command::new("curl.exe").args(args).stdout(std::process::Stdio::null()).spawn().expect("curl")
    }

    /// Run by hand at medium integrity (not from an elevated shell):
    /// `cargo test netlane::tests::live_lane -- --ignored --nocapture`.
    /// Watches a connection that started before the lane (as a game's
    /// connection would), then compares system CPU with the lane off and on
    /// during full-speed downloads (off, on, on, off).
    #[test]
    #[ignore]
    fn live_lane() {
        // Small requests, 4 a second, on one kept-alive connection: it
        // sends, as a game does, so Windows has acks to time (a plain
        // download sends almost nothing and gives no round-trip samples).
        let mut args = vec!["-s", "--max-time", "12", "--rate", "4/s", "-r", "0-0"];
        for _ in 0..40 {
            args.extend(["-o", "NUL", "https://ash-speed.hetzner.com/100MB.bin"]);
        }
        let mut slow = curl(&args);
        std::thread::sleep(std::time::Duration::from_secs(3));
        let Some(lane) = Lane::start(&[slow.id()]) else {
            println!("lane didn't start (denied: {})", DENIED.load(Ordering::SeqCst));
            let _ = slow.kill();
            let _ = slow.wait();
            return;
        };
        for _ in 0..6 {
            std::thread::sleep(std::time::Duration::from_secs(1));
            println!("{:?}", lane.read());
        }
        let _ = slow.wait();
        println!("events, lost: {:?}", lane.counts());
        let mut lane = Some(lane);
        for on in [false, true, true, false] {
            if on && lane.is_none() {
                lane = Lane::start(&[]);
            } else if !on {
                lane = None;
            }
            let (e0, (b0, t0)) = (lane.as_ref().map_or(0, |l| l.counts().0), system_times());
            let _ = curl(&["-s", "-o", "NUL", "--max-time", "8", "https://ash-speed.hetzner.com/1GB.bin"]).wait();
            let (b1, t1) = system_times();
            let (e1, lost) = lane.as_ref().map_or((0, 0), |l| l.counts());
            println!("lane {}: system busy {:.1}%, {:.0} events/s, lost {lost}", if on { "on " } else { "off" }, (b1 - b0) as f64 * 100.0 / (t1 - t0) as f64, (e1 - e0) as f64 / 8.0);
        }
    }
}
