//! korrace: A MEASURING TOOL for one trial of a new entries stream ("Korona": decoded entries over gRPC, the Jito ShredStream interface
//! `/shredstream.ShredstreamProxy/SubscribeEntries`, plain http2, no key: the caller's IP is the pass). It is no part of the engine: it sends
//! no transaction, reads no key, no .env and no wallet, and writes two files only (FILE and FILE.log). It runs beside the engine on the same
//! machine and stamps with the same clock (CLOCK_REALTIME), so its file joins on the engine's journal (tools/korrace_cmp.py).
//!
//!   korrace --url URL --minutes N --out FILE [--name korona] [--skip-votes] [--idle-s 15]
//!
//! It subscribes ONCE (never more than one stream open), with the engine's own client for this interface (feeds/grpc.rs: the channel, the
//! request and the message; feeds/entries.rs: the entry walk). For every message it writes one line to FILE:
//!   <t> <slot> <entries> <txs> <sigs>
//!     t       CLOCK_REALTIME ns, taken the moment the message is read off the stream (user space, after the gRPC decode: the same place
//!             the engine stamps its own gRPC feeds)
//!     entries the number of entries in the message; txs: the number of transactions in them (all of them)
//!     sigs    for every transaction SEEN FOR THE FIRST TIME: the first 8 bytes of its first signature as 16 hex characters, joined with no
//!             separator ("-" if none is new). 8 bytes are enough to join: the engine's own records key on the same 8 bytes (race_tx `sig8`,
//!             the `sig8` of the landing records), and two of the ~200,000 transactions of any 2 minutes share them with a chance near 1e-9
//! and these marks (lines that start with '#'):
//!   #korrace 1 name=... start=<t> ...   a start of the tool (the file is appended to, never cut: a restart adds a new start line)
//!   #C <t>                              the stream is open (the server answered the call)
//!   #D <t> <why>                        the stream is gone (error, end, silence); a reconnect follows after a back-off (1, 2, 4, 8, 10 s;
//!                                       back to 1 s after a stream that lived a minute)
//!   #B <t> <slot> <bytes>               a message whose entries did not parse (counted, nothing else written)
//!   #E <t> <why>                        the tool ended (minutes | signal | write-error), the file is whole up to here
//! A line of counters every 60 s to stderr and to FILE.log. It ends cleanly at N minutes or on SIGINT / SIGTERM (the file is flushed every
//! second and at the end).
//!
//! Memory: the set of seen signatures forgets a transaction 2 minutes after its first sight and never holds more than 1,000,000 (then the
//! oldest go first, counted as seen_cut); one thread reads, one writes; the file's lines wait in a queue of at most 8,192.
use anyhow::{anyhow, bail, Context, Result};
use arbx::feeds::clock::real_ns;
use arbx::feeds::entries::parse_entries_poh;
use arbx::feeds::grpc::{channel, JitoEntry, SubscribeEntriesRequest};
use rustc_hash::FxHashSet;
use std::collections::VecDeque;
use std::io::Write;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering::Relaxed};
use std::sync::{mpsc, Arc, Mutex};
use std::time::{Duration, Instant};
use tonic::codec::ProstCodec;

#[cfg(test)]
mod mock;
#[cfg(test)]
mod tests;

/// a transaction is forgotten this long after its first sight
pub const FORGET_NS: u64 = 120_000_000_000;
/// the most signatures held at once
pub const SEEN_CAP: usize = 1_000_000;
const QUEUE: usize = 8_192;
const MAX_MSG: usize = 64 * 1024 * 1024;
const PATH: &str = "/shredstream.ShredstreamProxy/SubscribeEntries";

/// the signatures seen in the last 2 minutes (their first 8 bytes), oldest first in `q`
#[derive(Default)]
pub struct Seen { set: FxHashSet<u64>, q: VecDeque<(u64, u64)>, pub cut: u64 }
impl Seen {
    /// true when `k` is seen for the first time (in the time it is remembered)
    pub fn first(&mut self, k: u64, now: u64) -> bool {
        if !self.set.insert(k) { return false; }
        self.q.push_back((now, k));
        if self.q.len() > SEEN_CAP { if let Some((_, old)) = self.q.pop_front() { self.set.remove(&old); self.cut += 1; } }
        true
    }
    pub fn expire(&mut self, now: u64) {
        while let Some(&(t, k)) = self.q.front() {
            if t + FORGET_NS > now { break; }
            self.q.pop_front();
            self.set.remove(&k);
        }
    }
    pub fn len(&self) -> usize { self.q.len() }
}

#[derive(Default)]
pub struct Counters {
    pub msgs: AtomicU64, pub slots: AtomicU64, pub txs: AtomicU64, pub new_txs: AtomicU64, pub dup: AtomicU64, pub votes_skipped: AtomicU64, pub bad: AtomicU64,
    pub connects: AtomicU64, pub reconnects: AtomicU64, pub bytes: AtomicU64, pub file_bytes: AtomicU64, pub last_slot: AtomicU64, pub seen: AtomicU64, pub seen_cut: AtomicU64,
    pub queue: AtomicU64, pub queue_full: AtomicU64, pub late_max_us: AtomicU64, pub late_max_us_all: AtomicU64, pub late_over_2ms: AtomicU64, pub last_msg_t: AtomicU64,
}

#[derive(Clone, Debug)]
pub struct Cfg {
    pub url: String, pub minutes: f64, pub out: PathBuf, pub name: String, pub skip_votes: bool, pub idle_s: f64, pub stats_s: f64,
    /// take SIGINT / SIGTERM as the order to end (the program; the tests end it through `stop`)
    pub signals: bool,
}

/// how the tool ended and what it counted
#[derive(Debug)]
pub struct Summary { pub why: &'static str, pub msgs: u64, pub txs: u64, pub new_txs: u64, pub dup: u64, pub bad: u64, pub connects: u64, pub reconnects: u64, pub slots: u64 }

/// FILE.log and stderr
#[derive(Clone)]
struct Log(Arc<Mutex<std::fs::File>>, String);
impl Log {
    fn say(&self, s: &str) {
        let line = format!("korrace {} {} {}\n", self.1, real_ns(), s);
        eprint!("{line}");
        let _ = self.0.lock().unwrap().write_all(line.as_bytes());
    }
}

const HEX: &[u8; 16] = b"0123456789abcdef";
/// one message's line
pub fn line(buf: &mut Vec<u8>, t: u64, slot: u64, entries: usize, txs: usize, new: &[u64]) {
    let _ = write!(buf, "{t} {slot} {entries} {txs} ");
    if new.is_empty() { buf.push(b'-'); }
    for k in new { for b in k.to_be_bytes() { buf.push(HEX[(b >> 4) as usize]); buf.push(HEX[(b & 15) as usize]); } }
    buf.push(b'\n');
}

fn rss_mb() -> f64 {
    let pages = std::fs::read_to_string("/proc/self/statm").ok().and_then(|s| s.split_whitespace().nth(1).and_then(|x| x.parse::<u64>().ok())).unwrap_or(0);
    // SAFETY: sysconf has no preconditions
    let page = unsafe { libc::sysconf(libc::_SC_PAGESIZE) }.max(0) as u64;
    (pages * page) as f64 / 1_048_576.0
}
fn cpu_s() -> f64 {
    // SAFETY: a zeroed rusage is valid, and the pointer is to it
    let mut r: libc::rusage = unsafe { std::mem::zeroed() };
    unsafe { libc::getrusage(libc::RUSAGE_SELF, &mut r) };
    let tv = |t: libc::timeval| t.tv_sec as f64 + t.tv_usec as f64 / 1e6;
    tv(r.ru_utime) + tv(r.ru_stime)
}

fn counters_line(c: &Counters, t0: Instant) -> String {
    let g = |a: &AtomicU64| a.load(Relaxed);
    let late = c.late_max_us.swap(0, Relaxed);
    let age = match g(&c.last_msg_t) { 0 => "-".to_string(), t => format!("{:.1}", real_ns().saturating_sub(t) as f64 / 1e9) };
    format!("up_s={:.0} msgs={} slots={} txs={} new_txs={} dup={} votes_skipped={} bad={} connects={} reconnects={} bytes={} file_bytes={} last_slot={} last_msg_age_s={} seen={} seen_cut={} queue={} queue_full={} wake_late_max_ms={:.3} wake_late_over_2ms={} rss_mb={:.1} cpu_s={:.2}",
        t0.elapsed().as_secs_f64(), g(&c.msgs), g(&c.slots), g(&c.txs), g(&c.new_txs), g(&c.dup), g(&c.votes_skipped), g(&c.bad), g(&c.connects), g(&c.reconnects), g(&c.bytes), g(&c.file_bytes),
        g(&c.last_slot), age, g(&c.seen), g(&c.seen_cut), g(&c.queue), g(&c.queue_full), late as f64 / 1e3, g(&c.late_over_2ms), rss_mb(), cpu_s())
}

/// the writer's thread: the lines in their order, flushed every second and at the end
fn writer(mut f: std::fs::File, rx: mpsc::Receiver<Vec<u8>>, c: Arc<Counters>, failed: Arc<AtomicBool>, log: Log) {
    let note = |r: std::io::Result<()>| { if let Err(e) = r { if !failed.swap(true, Relaxed) { log.say(&format!("WRITE ERROR: {e} (the tool ends)")); } } };
    {
        let mut w = std::io::BufWriter::with_capacity(256 * 1024, &mut f);
        let mut last = Instant::now();
        loop {
            match rx.recv_timeout(Duration::from_millis(250)) {
                Ok(b) => {
                    c.queue.fetch_sub(1, Relaxed);
                    if !failed.load(Relaxed) { note(w.write_all(&b)); c.file_bytes.fetch_add(b.len() as u64, Relaxed); }
                }
                Err(mpsc::RecvTimeoutError::Timeout) => {}
                Err(mpsc::RecvTimeoutError::Disconnected) => break,
            }
            if last.elapsed() >= Duration::from_secs(1) { note(w.flush()); last = Instant::now(); }
        }
        note(w.flush());
    }
    let _ = f.sync_all();
}

struct Out { tx: mpsc::SyncSender<Vec<u8>>, c: Arc<Counters> }
impl Out {
    /// hand a line to the writer; a full queue is waited for (counted), never dropped
    fn put(&self, b: Vec<u8>) {
        self.c.queue.fetch_add(1, Relaxed);
        match self.tx.try_send(b) {
            Ok(()) => {}
            Err(mpsc::TrySendError::Full(b)) => { self.c.queue_full.fetch_add(1, Relaxed); let _ = self.tx.send(b); }
            Err(mpsc::TrySendError::Disconnected(_)) => {}
        }
    }
    fn mark(&self, s: String) { self.put(s.into_bytes()); }
}

enum Gone { Stop(&'static str), Lost(anyhow::Error) }

struct State { seen: Seen, top_slot: u64, new: Vec<u64> }

/// one message: its line (or its #B mark)
fn on_msg(m: JitoEntry, t: u64, cfg: &Cfg, c: &Counters, st: &mut State, out: &Out) {
    c.msgs.fetch_add(1, Relaxed);
    c.bytes.fetch_add(m.entries.len() as u64, Relaxed);
    c.last_msg_t.store(t, Relaxed);
    if m.slot > st.top_slot { st.top_slot = m.slot; c.slots.fetch_add(1, Relaxed); c.last_slot.store(m.slot, Relaxed); }
    let Some((refs, ents, _)) = parse_entries_poh(&m.entries) else {
        c.bad.fetch_add(1, Relaxed);
        out.mark(format!("#B {t} {} {}\n", m.slot, m.entries.len()));
        return;
    };
    st.new.clear();
    let (mut dup, mut votes) = (0u64, 0u64);
    for r in &refs {
        if cfg.skip_votes && r.is_vote { votes += 1; continue; }
        let k = u64::from_be_bytes(r.sig[..8].try_into().unwrap());
        if st.seen.first(k, t) { st.new.push(k); } else { dup += 1; }
    }
    st.seen.expire(t);
    c.txs.fetch_add(refs.len() as u64, Relaxed);
    c.new_txs.fetch_add(st.new.len() as u64, Relaxed);
    c.dup.fetch_add(dup, Relaxed);
    c.votes_skipped.fetch_add(votes, Relaxed);
    c.seen.store(st.seen.len() as u64, Relaxed);
    c.seen_cut.store(st.seen.cut, Relaxed);
    let mut b = Vec::with_capacity(48 + 16 * st.new.len());
    line(&mut b, t, m.slot, ents.len(), refs.len(), &st.new);
    out.put(b);
}

/// one stream from its connect to its end. `Stop`: the order to end came; `Lost`: the stream is gone and the caller reconnects
async fn one_stream(cfg: &Cfg, c: &Counters, st: &mut State, out: &Out, stop: &mut tokio::sync::watch::Receiver<bool>, deadline: tokio::time::Instant, opened: &mut bool) -> Gone {
    let idle = Duration::from_secs_f64(cfg.idle_s);
    let open = async {
        let ch = channel(&cfg.url).await?;
        let mut grpc = tonic::client::Grpc::new(ch).max_decoding_message_size(MAX_MSG);
        grpc.ready().await.map_err(|e| anyhow!("service not ready: {e}"))?;
        let codec: ProstCodec<SubscribeEntriesRequest, JitoEntry> = ProstCodec::default();
        let s = grpc.server_streaming(tonic::Request::new(SubscribeEntriesRequest {}), http::uri::PathAndQuery::from_static(PATH), codec).await?.into_inner();
        Ok::<_, anyhow::Error>(s)
    };
    let mut s = tokio::select! {
        biased;
        _ = stop.changed() => return Gone::Stop("signal"),
        _ = tokio::time::sleep_until(deadline) => return Gone::Stop("minutes"),
        r = tokio::time::timeout(Duration::from_secs(20), open) => match r {
            Ok(Ok(s)) => s,
            Ok(Err(e)) => return Gone::Lost(e),
            Err(_) => return Gone::Lost(anyhow!("no answer to the call in 20 s")),
        },
    };
    *opened = true;
    c.connects.fetch_add(1, Relaxed);
    out.mark(format!("#C {}\n", real_ns()));
    let end = tokio::time::sleep_until(deadline);
    tokio::pin!(end);
    loop {
        // the stamp is taken inside the read, the moment the message comes off the stream
        let read = async { let m = s.message().await; (m, real_ns()) };
        tokio::select! {
            biased;
            _ = stop.changed() => return Gone::Stop("signal"),
            _ = &mut end => return Gone::Stop("minutes"),
            r = tokio::time::timeout(idle, read) => match r {
                Err(_) => return Gone::Lost(anyhow!("no message for {:.0} s", cfg.idle_s)),
                Ok((Err(e), _)) => return Gone::Lost(anyhow!("stream error: {e}")),
                Ok((Ok(None), _)) => return Gone::Lost(anyhow!("the server ended the stream")),
                Ok((Ok(Some(m)), t)) => on_msg(m, t, cfg, c, st, out),
            },
        }
    }
}

/// a stream error in one line, without line breaks
fn why_text(e: &anyhow::Error) -> String {
    let s = format!("{e:#}").replace(['\n', '\r', '\t'], " ");
    s.chars().take(200).collect()
}

pub async fn run_async(cfg: Cfg, stop_tx: tokio::sync::watch::Sender<bool>) -> Result<Summary> {
    if !(cfg.minutes > 0.0 && cfg.minutes <= 1440.0) { bail!("--minutes must be above 0 and at most 1440"); }
    if !(cfg.idle_s >= 0.5) { bail!("--idle-s must be at least 0.5"); }
    if !(cfg.url.starts_with("http://") || cfg.url.starts_with("https://")) { bail!("--url must start with http:// or https://"); }
    let log_path = PathBuf::from(format!("{}.log", cfg.out.display()));
    let lf = std::fs::OpenOptions::new().create(true).append(true).open(&log_path).with_context(|| format!("open {}", log_path.display()))?;
    let log = Log(Arc::new(Mutex::new(lf)), cfg.name.clone());
    let f = std::fs::OpenOptions::new().create(true).append(true).open(&cfg.out).with_context(|| format!("open {}", cfg.out.display()))?;
    let c = Arc::new(Counters::default());
    let failed = Arc::new(AtomicBool::new(false));
    let (tx, rx) = mpsc::sync_channel::<Vec<u8>>(QUEUE);
    let wh = { let (c, failed, log) = (c.clone(), failed.clone(), log.clone()); std::thread::Builder::new().name("korrace-write".into()).spawn(move || writer(f, rx, c, failed, log))? };
    let out = Out { tx, c: c.clone() };
    let t0 = Instant::now();
    let deadline = tokio::time::Instant::now() + Duration::from_secs_f64(cfg.minutes * 60.0);
    out.mark(format!("#korrace 1 name={} start={} minutes={} skip_votes={} sig=hex-of-the-first-8-bytes-of-the-first-signature t=CLOCK_REALTIME-ns-at-message-read line=t,slot,entries,txs,first-seen-sigs\n",
        cfg.name, real_ns(), cfg.minutes, cfg.skip_votes));
    log.say(&format!("START url={} minutes={} out={} idle_s={} skip_votes={} pid={}", cfg.url, cfg.minutes, cfg.out.display(), cfg.idle_s, cfg.skip_votes, std::process::id()));
    let mut stop = stop_tx.subscribe();
    if cfg.signals {
        use tokio::signal::unix::{signal, SignalKind};
        let (mut int, mut term) = (signal(SignalKind::interrupt())?, signal(SignalKind::terminate())?);
        let tx = stop_tx.clone();
        tokio::spawn(async move { tokio::select! { _ = int.recv() => {}, _ = term.recv() => {} } let _ = tx.send(true); });
    }
    // the tool's own lateness: a 50 ms timer, how late each wake-up is (tokio's timer rounds up to a millisecond by itself)
    let probe = { let c = c.clone(); tokio::spawn(async move {
        let mut iv = tokio::time::interval(Duration::from_millis(50));
        iv.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
        loop {
            let due = iv.tick().await;
            let late = tokio::time::Instant::now().saturating_duration_since(due).as_micros() as u64;
            c.late_max_us.fetch_max(late, Relaxed);
            c.late_max_us_all.fetch_max(late, Relaxed);
            if late > 2_000 { c.late_over_2ms.fetch_add(1, Relaxed); }
        }
    }) };
    let stats = { let (c, log, every) = (c.clone(), log.clone(), Duration::from_secs_f64(cfg.stats_s.max(0.05))); tokio::spawn(async move {
        let mut iv = tokio::time::interval_at(tokio::time::Instant::now() + every, every);
        loop { iv.tick().await; log.say(&counters_line(&c, t0)); }
    }) };

    let mut st = State { seen: Seen::default(), top_slot: 0, new: Vec::new() };
    let mut backoff = 1u64;
    let why = loop {
        if failed.load(Relaxed) { break "write-error"; }
        if *stop.borrow() { break "signal"; }
        let began = Instant::now();
        let mut opened = false;
        match one_stream(&cfg, &c, &mut st, &out, &mut stop, deadline, &mut opened).await {
            Gone::Stop(w) => break w,
            Gone::Lost(e) => {
                // the stream and its connection are dropped here, before the wait and the next connect: never two at once
                let w = why_text(&e);
                if opened { out.mark(format!("#D {} {}\n", real_ns(), w)); }
                c.reconnects.fetch_add(1, Relaxed);
                if opened && began.elapsed() >= Duration::from_secs(60) { backoff = 1; }
                log.say(&format!("{}: {w}; again in {backoff} s", if opened { "STREAM LOST" } else { "NO STREAM" }));
                let wait = tokio::time::sleep(Duration::from_secs(backoff));
                backoff = (backoff * 2).min(10);
                tokio::select! {
                    biased;
                    _ = stop.changed() => break "signal",
                    _ = tokio::time::sleep_until(deadline) => break "minutes",
                    _ = wait => {}
                }
            }
        }
    };
    probe.abort();
    stats.abort();
    out.mark(format!("#E {} {why}\n", real_ns()));
    let g = |a: &AtomicU64| a.load(Relaxed);
    drop(out);
    let _ = wh.join();
    let why = if failed.load(Relaxed) { "write-error" } else { why };
    log.say(&format!("END why={why} {} wake_late_max_ms_all={:.3}", counters_line(&c, t0), g(&c.late_max_us_all) as f64 / 1e3));
    Ok(Summary { why, msgs: g(&c.msgs), txs: g(&c.txs), new_txs: g(&c.new_txs), dup: g(&c.dup), bad: g(&c.bad), connects: g(&c.connects), reconnects: g(&c.reconnects), slots: g(&c.slots) })
}

/// the tool on its own one-thread runtime
pub fn run(cfg: Cfg, stop_tx: tokio::sync::watch::Sender<bool>) -> Result<Summary> {
    let rt = tokio::runtime::Builder::new_current_thread().enable_all().max_blocking_threads(2).build()?;
    let r = rt.block_on(run_async(cfg, stop_tx));
    rt.shutdown_timeout(Duration::from_millis(200));
    r
}

const USAGE: &str = "korrace --url URL --minutes N --out FILE [--name korona] [--skip-votes] [--idle-s 15]
  one stream of /shredstream.ShredstreamProxy/SubscribeEntries; writes FILE (a line a message) and FILE.log (counters every 60 s); ends at N minutes or on SIGINT / SIGTERM";

pub fn parse_args(args: &[String]) -> Result<Cfg> {
    let mut cfg = Cfg { url: String::new(), minutes: 0.0, out: PathBuf::new(), name: "korona".into(), skip_votes: false, idle_s: 15.0, stats_s: 60.0, signals: true };
    let mut it = args.iter();
    while let Some(a) = it.next() {
        let mut val = |k: &str| -> Result<String> { it.next().cloned().with_context(|| format!("{k} needs a value")) };
        match a.as_str() {
            "--url" => cfg.url = val("--url")?,
            "--minutes" => cfg.minutes = val("--minutes")?.parse().context("--minutes: a number")?,
            "--out" => cfg.out = PathBuf::from(val("--out")?),
            "--name" => cfg.name = val("--name")?,
            "--idle-s" => cfg.idle_s = val("--idle-s")?.parse().context("--idle-s: a number")?,
            "--stats-s" => cfg.stats_s = val("--stats-s")?.parse().context("--stats-s: a number")?,
            "--skip-votes" => cfg.skip_votes = true,
            x => bail!("unknown argument {x}\n{USAGE}"),
        }
    }
    if cfg.url.is_empty() || cfg.out.as_os_str().is_empty() || cfg.minutes == 0.0 { bail!("--url, --minutes and --out are needed\n{USAGE}"); }
    if cfg.name.is_empty() || cfg.name.chars().any(|c| c.is_whitespace()) { bail!("--name: one word"); }
    Ok(cfg)
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.iter().any(|a| a == "--help" || a == "-h") { println!("{USAGE}"); return; }
    let cfg = match parse_args(&args) { Ok(c) => c, Err(e) => { eprintln!("korrace: {e:#}"); std::process::exit(1); } };
    let (stop, _) = tokio::sync::watch::channel(false);
    match run(cfg, stop) {
        Ok(s) if s.why == "write-error" => std::process::exit(2),
        Ok(_) => {}
        Err(e) => { eprintln!("korrace: {e:#}"); std::process::exit(1); }
    }
}
