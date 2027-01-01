//! korrace's tests: a mock of the entries stream on this machine. A plain HTTP/2 server (h2) that answers
//! `/shredstream.ShredstreamProxy/SubscribeEntries` with a script per call: messages at set times, then an end (held open, ended, a gRPC
//! error, a stream reset, the connection cut). The messages are encoded here by hand from Jito's shredstream.proto
//! (`message Entry { uint64 slot = 1; bytes entries = 2; }`), not with the client's structs, and the entries with the layout of the
//! decoder's own tests (feeds/entries.rs). It stamps each message with CLOCK_REALTIME just before it is handed to the connection, and
//! counts the streams open at once. Included by the tool's tests and by examples/korrace_mock.rs (the load for the measurement).
#![allow(dead_code)]
use std::sync::atomic::{AtomicUsize, Ordering::SeqCst};
use std::sync::{Arc, Mutex};
use std::time::Duration;

pub const PATH: &str = "/shredstream.ShredstreamProxy/SubscribeEntries";
pub const VOTE_PROGRAM: [u8; 32] = [7, 97, 72, 29, 53, 116, 116, 187, 124, 77, 118, 36, 235, 211, 189, 179, 216, 53, 94, 115, 209, 16, 67, 252, 13, 163, 83, 128, 0, 0, 0, 0];

/// CLOCK_REALTIME in ns (the clock the tool stamps with)
pub fn now_ns() -> u64 { std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos() as u64 }

fn short_vec(b: &mut Vec<u8>, mut n: usize) {
    loop { let x = (n & 0x7f) as u8; n >>= 7; if n == 0 { b.push(x); break; } b.push(x | 0x80); }
}
fn varint(b: &mut Vec<u8>, mut n: u64) {
    loop { let x = (n & 0x7f) as u8; n >>= 7; if n == 0 { b.push(x); break; } b.push(x | 0x80); }
}

/// a legacy transaction with one signature, one instruction of `prog` and `data` bytes of instruction data
pub fn legacy_tx(sig: &[u8; 64], prog: [u8; 32], data: usize) -> Vec<u8> {
    let mut t = vec![1u8];
    t.extend(sig);
    t.extend([1, 0, 1]);
    t.push(2);
    t.extend([9u8; 32]);
    t.extend(prog);
    t.extend([7u8; 32]);
    t.push(1);
    t.push(1);
    t.push(1);
    t.push(0);
    short_vec(&mut t, data);
    t.extend(std::iter::repeat(0xAB).take(data));
    t
}

/// a v1 transaction (SIMD-0385): its signature at the end
pub fn v1_tx(sig: &[u8; 64]) -> Vec<u8> {
    let mut t = vec![0x81, 1, 0, 1];
    t.extend((0b11u32 | 1 << 2).to_le_bytes());
    t.extend([5u8; 32]);
    t.push(1);
    t.push(2);
    t.extend([9u8; 32]);
    t.extend([8u8; 32]);
    t.extend([0u8; 12]);
    t.extend([1, 1, 2, 0]);
    t.extend([0, 0xAA, 0xBB]);
    t.extend(sig);
    t
}

/// a serialized Vec<Entry>: (num_hashes, transactions) per entry; an entry with no transaction is a tick
pub fn entries(ents: &[(u64, Vec<Vec<u8>>)]) -> Vec<u8> {
    let mut b = (ents.len() as u64).to_le_bytes().to_vec();
    for (h, txs) in ents {
        b.extend(h.to_le_bytes());
        b.extend([0x5Au8; 32]);
        b.extend((txs.len() as u64).to_le_bytes());
        for t in txs { b.extend(t); }
    }
    b
}

/// the first 8 bytes of a signature as the tool keys it
pub fn k8(sig: &[u8]) -> u64 { u64::from_be_bytes(sig[..8].try_into().unwrap()) }

/// one gRPC frame with one `Entry { slot = 1, entries = 2 }`
pub fn grpc_frame(slot: u64, entries: &[u8]) -> bytes::Bytes {
    let mut m = Vec::with_capacity(entries.len() + 24);
    if slot != 0 { m.push(0x08); varint(&mut m, slot); }
    if !entries.is_empty() { m.push(0x12); varint(&mut m, entries.len() as u64); m.extend(entries); }
    let mut f = Vec::with_capacity(m.len() + 5);
    f.push(0);
    f.extend((m.len() as u32).to_be_bytes());
    f.extend(m);
    f.into()
}

/// one message of a script: sent `at_ms` after its stream opened. `keys`: the first 8 bytes of each transaction's first signature, in order
pub struct Step { pub at_ms: u64, pub slot: u64, pub entries: Vec<u8>, pub n_entries: usize, pub keys: Vec<u64> }
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum End {
    /// nothing more is sent, the stream stays open until the caller goes
    Hold,
    /// the server ends the stream (grpc-status 0)
    Ended,
    /// the server ends the stream with this gRPC status
    Status(u32),
    /// the stream is reset (RST_STREAM)
    Reset,
    /// the whole connection is cut
    DropConn,
}
pub struct Conn { pub steps: Box<dyn Iterator<Item = Step> + Send>, pub end: End }
impl Conn {
    pub fn of(steps: Vec<Step>, end: End) -> Conn { Conn { steps: Box::new(steps.into_iter()), end } }
}
/// one message as it was sent
#[derive(Clone, Debug)]
pub struct Sent { pub t: u64, pub call: usize, pub step: usize, pub slot: u64, pub n_entries: usize, pub keys: Vec<u64> }
/// the script of the n-th call (0 first); None: the call is held open and silent
pub type Plan = Arc<dyn Fn(usize) -> Option<Conn> + Send + Sync>;

#[derive(Clone, Default)]
pub struct Mock {
    pub url: String,
    pub sent: Arc<Mutex<Vec<Sent>>>,
    /// streams open now / the most at once / calls taken / scripts played to their end
    pub open: Arc<AtomicUsize>, pub max_open: Arc<AtomicUsize>, pub calls: Arc<AtomicUsize>, pub played: Arc<AtomicUsize>,
    /// when each call came and when each stream was over (CLOCK_REALTIME ns)
    pub call_t: Arc<Mutex<Vec<u64>>>, pub over_t: Arc<Mutex<Vec<u64>>>,
    /// keep `sent` (off for a long load: only the counters)
    pub keep: bool,
}

pub fn plan_of(conns: Vec<Conn>) -> Plan {
    let v: Mutex<Vec<Option<Conn>>> = Mutex::new(conns.into_iter().map(Some).collect());
    Arc::new(move |n| v.lock().unwrap().get_mut(n).and_then(|c| c.take()))
}

/// wait until the caller is gone from this stream (it reset it, or its connection went)
async fn gone(out: &mut h2::SendStream<bytes::Bytes>) { let _ = std::future::poll_fn(|cx| out.poll_reset(cx)).await; }

async fn serve(req: http::Request<h2::RecvStream>, mut respond: h2::server::SendResponse<bytes::Bytes>, kill: Arc<tokio::sync::Notify>, m: Mock, plan: Plan) {
    let path = req.uri().path().to_string();
    let mut body = req.into_body();
    while let Some(Ok(c)) = body.data().await { let _ = body.flow_control().release_capacity(c.len()); }
    let head = |status: Option<u32>, respond: &mut h2::server::SendResponse<bytes::Bytes>| {
        let mut b = http::Response::builder().status(200).header("content-type", "application/grpc");
        if let Some(s) = status { b = b.header("grpc-status", s.to_string()); }
        respond.send_response(b.body(()).unwrap(), status.is_some())
    };
    if path != PATH { let _ = head(Some(12), &mut respond); return; }
    let n = m.calls.fetch_add(1, SeqCst);
    m.call_t.lock().unwrap().push(now_ns());
    m.max_open.fetch_max(m.open.fetch_add(1, SeqCst) + 1, SeqCst);
    let over = |m: &Mock| { m.over_t.lock().unwrap().push(now_ns()); m.open.fetch_sub(1, SeqCst); };
    let Ok(mut out) = head(None, &mut respond) else { over(&m); return };
    let (steps, end) = match plan(n) { Some(c) => (c.steps, c.end), None => (Box::new(std::iter::empty()) as Box<dyn Iterator<Item = Step> + Send>, End::Hold) };
    let t0 = tokio::time::Instant::now();
    for (i, s) in steps.enumerate() {
        tokio::select! {
            _ = tokio::time::sleep_until(t0 + Duration::from_millis(s.at_ms)) => {}
            _ = gone(&mut out) => { over(&m); return; }
        }
        let f = grpc_frame(s.slot, &s.entries);
        let t = now_ns();
        if out.send_data(f, false).is_err() { over(&m); return; }
        if m.keep { m.sent.lock().unwrap().push(Sent { t, call: n, step: i, slot: s.slot, n_entries: s.n_entries, keys: s.keys }); }
    }
    m.played.fetch_add(1, SeqCst);
    let trailers = |code: u32, out: &mut h2::SendStream<bytes::Bytes>| {
        let mut t = http::HeaderMap::new();
        t.insert("grpc-status", code.to_string().parse().unwrap());
        if code != 0 { t.insert("grpc-message", "mock".parse().unwrap()); }
        let _ = out.send_trailers(t);
    };
    match end {
        End::Hold => gone(&mut out).await,
        End::Ended => trailers(0, &mut out),
        End::Status(c) => trailers(c, &mut out),
        End::Reset => { tokio::time::sleep(Duration::from_millis(30)).await; out.send_reset(h2::Reason::INTERNAL_ERROR); }
        End::DropConn => { tokio::time::sleep(Duration::from_millis(30)).await; kill.notify_one(); }
    }
    over(&m);
}

/// start the server on 127.0.0.1 (a free port, or `port`), on the current runtime
pub async fn start_on(port: u16, plan: Plan, keep: bool) -> Mock {
    let l = tokio::net::TcpListener::bind(("127.0.0.1", port)).await.unwrap();
    let m = Mock { url: format!("http://{}", l.local_addr().unwrap()), keep, ..Default::default() };
    let m2 = m.clone();
    tokio::spawn(async move {
        loop {
            let Ok((sock, _)) = l.accept().await else { return };
            let _ = sock.set_nodelay(true);
            let (m, plan) = (m2.clone(), plan.clone());
            tokio::spawn(async move {
                let Ok(mut conn) = h2::server::handshake(sock).await else { return };
                let kill = Arc::new(tokio::sync::Notify::new());
                loop {
                    tokio::select! {
                        _ = kill.notified() => return,
                        a = conn.accept() => {
                            let Some(Ok((req, respond))) = a else { return };
                            tokio::spawn(serve(req, respond, kill.clone(), m.clone(), plan.clone()));
                        }
                    }
                }
            });
        }
    });
    m
}
pub async fn start(conns: Vec<Conn>) -> Mock { start_on(0, plan_of(conns), true).await }
