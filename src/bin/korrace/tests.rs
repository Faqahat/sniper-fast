//! korrace's tests: the tool against the mock stream (mock.rs) on this machine. Nothing here touches an outside endpoint.
use super::mock::{self, Conn, End, Mock, Step};
use super::*;
use std::path::{Path, PathBuf};
use std::sync::atomic::Ordering::SeqCst;

/// a place for a test's files: under the build's own directory (never /tmp)
fn dir(name: &str) -> PathBuf {
    let d = std::env::current_exe().unwrap().parent().unwrap().join("korrace-test-tmp").join(format!("{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}

fn cfg(url: &str, out: &Path, minutes: f64, idle_s: f64) -> Cfg {
    Cfg { url: url.into(), minutes, out: out.into(), name: "mock".into(), skip_votes: false, idle_s, stats_s: 0.3, signals: false }
}

/// the tool on its own thread and runtime, as the program runs it
fn tool(c: Cfg) -> (tokio::sync::watch::Sender<bool>, std::thread::JoinHandle<Result<Summary>>) {
    let (tx, _) = tokio::sync::watch::channel(false);
    let tx2 = tx.clone();
    (tx, std::thread::spawn(move || run(c, tx2)))
}

async fn wait(what: &str, ms: u64, f: impl Fn() -> bool) {
    let t = Instant::now();
    while !f() {
        assert!(t.elapsed() < Duration::from_millis(ms), "waited {ms} ms for: {what}");
        tokio::time::sleep(Duration::from_millis(5)).await;
    }
}

#[derive(Debug, Clone, PartialEq)]
struct Line { t: u64, slot: u64, entries: usize, txs: usize, keys: Vec<u64> }
struct File { lines: Vec<Line>, marks: Vec<String>, all: Vec<String> }

fn read(out: &Path) -> File {
    let text = std::fs::read_to_string(out).unwrap();
    assert!(text.ends_with('\n'), "the file ends on a whole line");
    let (mut lines, mut marks, mut all) = (Vec::new(), Vec::new(), Vec::new());
    for l in text.lines() {
        all.push(l.to_string());
        if l.starts_with('#') { marks.push(l.to_string()); continue; }
        let f: Vec<&str> = l.split(' ').collect();
        assert_eq!(f.len(), 5, "a message line has five fields: {l}");
        let keys = if f[4] == "-" { Vec::new() } else {
            assert_eq!(f[4].len() % 16, 0, "16 hex characters a transaction: {l}");
            (0..f[4].len() / 16).map(|i| u64::from_str_radix(&f[4][i * 16..i * 16 + 16], 16).unwrap()).collect()
        };
        lines.push(Line { t: f[0].parse().unwrap(), slot: f[1].parse().unwrap(), entries: f[2].parse().unwrap(), txs: f[3].parse().unwrap(), keys });
    }
    File { lines, marks, all }
}

fn sig_of(seed: u64) -> [u8; 64] {
    let mut s = [0u8; 64];
    let mut x = seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) ^ 0xD1B5_4A32_D192_ED03;
    for c in s.chunks_mut(8) { x ^= x << 13; x ^= x >> 7; x ^= x << 17; c.copy_from_slice(&x.to_le_bytes()); }
    s
}

/// a message of `slot` with one tick and the given transactions, two to an entry
fn step(at_ms: u64, slot: u64, txs: Vec<(Vec<u8>, u64)>) -> Step {
    let keys: Vec<u64> = txs.iter().map(|t| t.1).collect();
    let mut ents: Vec<(u64, Vec<Vec<u8>>)> = vec![(12_500, Vec::new())];
    for pair in txs.chunks(2) { ents.push((3, pair.iter().map(|t| t.0.clone()).collect())); }
    Step { at_ms, slot, n_entries: ents.len(), entries: mock::entries(&ents), keys }
}
fn plain(seed: u64) -> (Vec<u8>, u64) { let s = sig_of(seed); (mock::legacy_tx(&s, [3u8; 32], 40), mock::k8(&s)) }

/// The stretch of run ams_r154 (testdata/korrace/stretch.tsv: real slots, real signatures, their real spacing, played 15 times faster)
/// as messages: the transactions of a slot that came within 2 ms of each other share a message. The bodies are made up around the real
/// signatures (legacy, every 7th a v1 transaction, every 11th a vote), and the first message also carries the repo's real wire
/// transaction (tests/fixtures/create_v2.b64, two signatures)
fn stretch() -> Vec<Step> {
    use base64::Engine;
    let real = base64::engine::general_purpose::STANDARD.decode(include_str!("../../../tests/fixtures/create_v2.b64").trim()).unwrap();
    let mut groups: Vec<(u64, u64, Vec<(Vec<u8>, u64)>)> = Vec::new();   // (dt_us of its first, slot, txs)
    for (i, l) in include_str!("../../../testdata/korrace/stretch.tsv").lines().filter(|l| !l.starts_with('#') && !l.is_empty()).enumerate() {
        let f: Vec<&str> = l.split('\t').collect();
        let (slot, dt): (u64, u64) = (f[0].parse().unwrap(), f[2].parse().unwrap());
        let sig: [u8; 64] = bs58::decode(f[1]).into_vec().unwrap().try_into().expect("a 64-byte signature");
        let tx = if i % 7 == 3 { mock::v1_tx(&sig) } else if i % 11 == 5 { mock::legacy_tx(&sig, mock::VOTE_PROGRAM, 60) } else { mock::legacy_tx(&sig, [3u8; 32], 24 + i % 200) };
        match groups.last_mut() {
            Some(g) if g.1 == slot && dt - g.0 <= 2_000 => g.2.push((tx, mock::k8(&sig))),
            _ => groups.push((dt, slot, vec![(tx, mock::k8(&sig))])),
        }
    }
    groups[0].2.push((real.clone(), mock::k8(&real[1..65])));
    groups.into_iter().map(|(dt, slot, txs)| step(dt / 1000 / 15, slot, txs)).collect()
}

/// Every transaction of the replayed stretch is in the file once, in its message's line, with the message's slot, entry and transaction
/// counts, and a time at or just after the moment the mock sent it
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn the_file_holds_every_transaction_once_with_its_time() {
    let steps = stretch();
    let n_steps = steps.len();
    let n_txs: usize = steps.iter().map(|s| s.keys.len()).sum();
    assert_eq!(n_txs, 148, "147 of the stretch and the real wire transaction");
    assert!(n_steps > 100, "{n_steps} messages");
    let m = mock::start(vec![Conn::of(steps, End::Hold)]).await;
    let d = dir("stretch");
    let out = d.join("k.txt");
    let (stop, h) = tool(cfg(&m.url, &out, 5.0, 15.0));
    wait("the script played", 20_000, || m.played.load(SeqCst) == 1).await;
    wait("every message in the file", 5_000, || std::fs::read_to_string(&out).map_or(0, |t| t.lines().filter(|l| !l.starts_with('#')).count()) == n_steps).await;
    stop.send(true).unwrap();
    let s = h.join().unwrap().unwrap();
    let sent = m.sent.lock().unwrap().clone();
    let f = read(&out);
    assert_eq!((sent.len(), f.lines.len()), (n_steps, n_steps));
    let mut lag: Vec<f64> = Vec::new();
    for (x, l) in sent.iter().zip(&f.lines) {
        assert_eq!((l.slot, l.entries, l.txs, &l.keys), (x.slot, x.n_entries, x.keys.len(), &x.keys), "the line of message {}", x.step);
        assert!(l.t >= x.t, "read before it was sent? {} < {}", l.t, x.t);
        lag.push((l.t - x.t) as f64 / 1e6);
    }
    lag.sort_by(|a, b| a.partial_cmp(b).unwrap());
    eprintln!("korrace test: {n_steps} messages, {n_txs} txs; the tool's stamp after the mock's send: median {:.3} ms, max {:.3} ms", lag[lag.len() / 2], lag[lag.len() - 1]);
    assert!(lag[lag.len() - 1] < 100.0, "a stamp {:.1} ms after the send", lag[lag.len() - 1]);
    assert!(lag[lag.len() / 2] < 10.0, "the median stamp {:.1} ms after the send", lag[lag.len() / 2]);
    let mut all: Vec<u64> = f.lines.iter().flat_map(|l| l.keys.clone()).collect();
    assert_eq!(all.len(), n_txs);
    all.sort();
    all.dedup();
    assert_eq!(all.len(), n_txs, "every transaction once");
    assert!(f.all[0].starts_with("#korrace 1 name=mock start="), "{}", f.all[0]);
    assert!(f.all[1].starts_with("#C "), "{}", f.all[1]);
    let last = f.all.last().unwrap();
    assert!(last.starts_with("#E ") && last.ends_with(" signal"), "{last}");
    assert_eq!((s.why, s.msgs as usize, s.txs as usize, s.new_txs as usize, s.dup, s.bad, s.connects, s.reconnects), ("signal", n_steps, n_txs, n_txs, 0, 0, 1, 0));
    assert_eq!(s.slots as usize, { let mut top = 0; sent.iter().filter(|x| { let up = x.slot > top; top = top.max(x.slot); up }).count() });
    wait("the tool's stream closed at the server", 2_000, || m.open.load(SeqCst) == 0).await;
    assert_eq!(m.max_open.load(SeqCst), 1);
    let log = std::fs::read_to_string(format!("{}.log", out.display())).unwrap();
    assert!(log.contains(" START ") && log.contains(" END why=signal ") && log.contains("rss_mb=") && log.contains("reconnects=0"), "{log}");
    let _ = std::fs::remove_dir_all(d);
}

/// A lost stream is opened again after a back-off (1, 2, 4 s), whatever way it was lost (reset, a gRPC error, the connection cut); a
/// message the server sends again after the reconnect adds no transaction twice; never two streams at once
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_lost_stream_is_reconnected_and_nothing_is_written_twice() {
    let msg = |at, slot, seeds: &[u64]| step(at, slot, seeds.iter().map(|s| plain(*s)).collect());
    let m = mock::start(vec![
        Conn::of(vec![msg(0, 100, &[1, 2, 3]), msg(20, 100, &[4]), msg(40, 101, &[5, 6])], End::Reset),
        Conn::of(vec![msg(0, 101, &[5, 6]), msg(20, 101, &[6, 7]), msg(40, 102, &[8])], End::Status(14)),
        Conn::of(vec![msg(0, 102, &[8]), msg(20, 103, &[9, 10])], End::DropConn),
        Conn::of(vec![msg(0, 103, &[11])], End::Hold),
    ]).await;
    let d = dir("reconnect");
    let out = d.join("k.txt");
    let (stop, h) = tool(cfg(&m.url, &out, 5.0, 15.0));
    wait("the fourth script played", 20_000, || m.played.load(SeqCst) == 4).await;
    wait("the last message in the file", 5_000, || std::fs::read_to_string(&out).is_ok_and(|t| t.contains(&format!("{:016x}", plain(11).1)))).await;
    stop.send(true).unwrap();
    let s = h.join().unwrap().unwrap();
    let f = read(&out);
    let k = |seeds: &[u64]| -> Vec<u64> { seeds.iter().map(|s| plain(*s).1).collect() };
    let got: Vec<(u64, usize, Vec<u64>)> = f.lines.iter().map(|l| (l.slot, l.txs, l.keys.clone())).collect();
    assert_eq!(got, vec![(100, 3, k(&[1, 2, 3])), (100, 1, k(&[4])), (101, 2, k(&[5, 6])),
        (101, 2, vec![]), (101, 2, k(&[7])), (102, 1, k(&[8])),
        (102, 1, vec![]), (103, 2, k(&[9, 10])),
        (103, 1, k(&[11]))]);
    assert_eq!((s.connects, s.reconnects, s.dup, s.new_txs, s.txs), (4, 3, 4, 11, 15));
    let kinds: Vec<&str> = f.marks.iter().map(|x| &x[..2]).collect();
    assert_eq!(kinds, vec!["#k", "#C", "#D", "#C", "#D", "#C", "#D", "#C", "#E"], "{:?}", f.marks);
    // the marks stand where it happened: #C before a stream's first line, #D after its last
    let pos = |p: &str, n: usize| f.all.iter().enumerate().filter(|(_, l)| l.starts_with(p)).nth(n).unwrap().0;
    assert_eq!((pos("#C", 0), pos("#D", 0), pos("#C", 1), pos("#D", 1), pos("#C", 2), pos("#D", 2), pos("#C", 3)), (1, 5, 6, 10, 11, 14, 15));
    assert_eq!(m.max_open.load(SeqCst), 1, "never two streams at once");
    // the back-off: 1 s, 2 s, 4 s between a stream's end and the next call
    let (calls, overs) = (m.call_t.lock().unwrap().clone(), m.over_t.lock().unwrap().clone());
    assert_eq!(calls.len(), 4);
    for (i, want) in [1.0f64, 2.0, 4.0].iter().enumerate() {
        let gap = (calls[i + 1] as f64 - overs[i] as f64) / 1e9;
        assert!(gap > want - 0.1 && gap < want + 0.8, "reconnect {i}: {gap:.2} s after the loss, {want} s asked");
    }
    let _ = std::fs::remove_dir_all(d);
}

/// A stream that stays open but says nothing is given up after --idle-s and opened again: the old one is closed first (the server sees one
/// stream at a time)
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_silent_stream_is_closed_and_opened_again() {
    let m = mock::start(vec![
        Conn::of(vec![step(0, 7, vec![plain(1)])], End::Hold),
        // the second stream keeps talking (a message every 200 ms), so it is kept
        Conn::of((0..40u64).map(|i| step(i * 200, 9, vec![plain(2 + i)])).collect(), End::Hold),
    ]).await;
    let d = dir("silent");
    let out = d.join("k.txt");
    let (stop, h) = tool(cfg(&m.url, &out, 5.0, 1.0));
    wait("the second call", 10_000, || m.calls.load(SeqCst) == 2).await;
    wait("its message in the file", 5_000, || std::fs::read_to_string(&out).is_ok_and(|t| t.contains(&format!("{:016x}", plain(2).1)))).await;
    assert_eq!((m.max_open.load(SeqCst), m.open.load(SeqCst), m.calls.load(SeqCst)), (1, 1, 2));
    let (calls, overs) = (m.call_t.lock().unwrap().clone(), m.over_t.lock().unwrap().clone());
    assert!(overs[0] < calls[1], "the silent stream was closed {} ns before the next call", calls[1] as i64 - overs[0] as i64);
    let silent = (overs[0] - calls[0]) as f64 / 1e9;
    assert!(silent > 0.95 && silent < 1.8, "given up after {silent:.2} s of silence, 1 s asked");
    stop.send(true).unwrap();
    let s = h.join().unwrap().unwrap();
    assert_eq!((s.connects, s.reconnects, s.dup), (2, 1, 0));
    assert!(s.new_txs >= 2 && s.new_txs == s.msgs, "{s:?}");
    let f = read(&out);
    assert_eq!(f.marks.iter().filter(|x| x.starts_with("#D ")).count(), 1, "{:?}", f.marks);
    assert!(f.marks.iter().any(|x| x.starts_with("#D ") && x.ends_with("no message for 1 s")), "{:?}", f.marks);
    wait("no stream left open", 2_000, || m.open.load(SeqCst) == 0).await;
    let _ = std::fs::remove_dir_all(d);
}

/// It ends by itself at its minutes with the file whole; a message that is not a list of entries is marked and counted, the stream goes on
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn it_ends_at_its_minutes_and_marks_a_message_it_cannot_read() {
    let mut steps: Vec<Step> = (0..400u64).map(|i| step(i * 10, 50 + i / 40, vec![plain(1000 + i), plain(5000 + i)])).collect();
    steps[3] = Step { at_ms: 30, slot: 50, entries: vec![0xFF; 77], n_entries: 0, keys: Vec::new() };
    let m = mock::start(vec![Conn::of(steps, End::Hold)]).await;
    let d = dir("minutes");
    let out = d.join("k.txt");
    let t = Instant::now();
    let (_stop, h) = tool(cfg(&m.url, &out, 0.025, 15.0));
    let s = tokio::task::spawn_blocking(move || h.join().unwrap().unwrap()).await.unwrap();
    let took = t.elapsed().as_secs_f64();
    assert!(took > 1.45 && took < 2.5, "0.025 minutes asked, ended after {took:.2} s");
    let f = read(&out);
    assert_eq!(s.why, "minutes");
    assert!(f.all.last().unwrap().ends_with(" minutes"), "{:?}", f.all.last());
    assert_eq!(s.bad, 1);
    assert_eq!(f.marks.iter().filter(|x| x.starts_with("#B ")).map(|x| x.split(' ').skip(2).collect::<Vec<_>>().join(" ")).collect::<Vec<_>>(), vec!["50 77"]);
    assert_eq!(f.lines.len() as u64 + 1, s.msgs, "every message read has its line (one was the unreadable one)");
    assert!(s.msgs > 100 && s.msgs < 200, "{} messages in 1.5 s at 100 a second", s.msgs);
    assert!(f.lines.iter().all(|l| l.keys.len() == 2 && l.entries == 2));
    assert!(f.lines.windows(2).all(|w| w[0].t <= w[1].t), "the lines are in the order they were read");
    let log = std::fs::read_to_string(format!("{}.log", out.display())).unwrap();
    assert!(log.lines().filter(|l| l.contains(" up_s=") && !l.contains(" END ")).count() >= 3, "counter lines every 0.3 s:\n{log}");
    wait("no stream left open", 2_000, || m.open.load(SeqCst) == 0).await;
    let _ = std::fs::remove_dir_all(d);
}

/// No server at the address: it keeps trying with its back-off, writes no stream mark, and ends on the order
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn no_server_is_tried_again_not_hammered() {
    let port = { let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap(); l.local_addr().unwrap().port() };
    let d = dir("noserver");
    let out = d.join("k.txt");
    let (stop, h) = tool(cfg(&format!("http://127.0.0.1:{port}"), &out, 5.0, 15.0));
    tokio::time::sleep(Duration::from_millis(3_500)).await;
    stop.send(true).unwrap();
    let s = h.join().unwrap().unwrap();
    // tries at 0, 1 and 3 s (the next would be at 7 s)
    assert_eq!((s.connects, s.reconnects, s.msgs), (0, 3, 0));
    let f = read(&out);
    assert_eq!(f.marks.iter().map(|x| &x[..2]).collect::<Vec<_>>(), vec!["#k", "#E"]);
    let _ = std::fs::remove_dir_all(d);
}

#[test]
fn the_seen_set_forgets_after_two_minutes_and_is_bounded() {
    let mut s = Seen::default();
    let sec = 1_000_000_000u64;
    assert!(s.first(1, 0) && s.first(2, 10 * sec) && !s.first(1, 20 * sec) && !s.first(2, 20 * sec));
    s.expire(119 * sec);
    assert!(!s.first(1, 119 * sec), "still remembered at 119 s");
    s.expire(121 * sec);
    assert_eq!(s.len(), 1, "the first is forgotten after 120 s, the second (10 s younger) not yet");
    assert!(s.first(1, 121 * sec) && !s.first(2, 121 * sec));
    s.expire(500 * sec);
    assert_eq!((s.len(), s.cut), (0, 0));
    // the bound: more than SEEN_CAP at once drops the oldest
    let mut s = Seen::default();
    for k in 0..(SEEN_CAP as u64 + 5) { assert!(s.first(k + 10, sec)); }
    assert_eq!((s.len(), s.cut), (SEEN_CAP, 5));
    assert!(s.first(10, sec), "the oldest was dropped");
    assert!(!s.first(SEEN_CAP as u64 + 14, sec));
    assert_eq!(s.set.len(), s.q.len());
}

#[test]
fn the_line_and_the_arguments() {
    let mut b = Vec::new();
    line(&mut b, 1_798_777_469_592_755_839, 488_458_965, 3, 2, &[0x0102_0304_0506_0708, 0xFFEE_DDCC_BBAA_9988]);
    line(&mut b, 5, 6, 1, 0, &[]);
    assert_eq!(String::from_utf8(b).unwrap(), "1798777469592755839 488458965 3 2 0102030405060708ffeeddccbbaa9988\n5 6 1 0 -\n");
    // the key is the signature's first 8 bytes in their order: what the engine's records print (race_tx sig8 = hex of the same bytes)
    let sig: [u8; 64] = bs58::decode("2HfFWuEDqnucD31twh53DG17VTYnJ2m2oh9rrKD3t9fe8ovJWi7SEq8uLHVpQ73sFEPevMQTrH8kXU5ZRJCm3vdu").into_vec().unwrap().try_into().unwrap();
    let mut b = Vec::new();
    line(&mut b, 1, 2, 1, 1, &[u64::from_be_bytes(sig[..8].try_into().unwrap())]);
    let hex: String = sig[..8].iter().map(|x| format!("{x:02x}")).collect();
    assert_eq!(String::from_utf8(b).unwrap(), format!("1 2 1 1 {hex}\n"));
    let a = |s: &str| parse_args(&s.split(' ').map(str::to_string).collect::<Vec<_>>());
    let c = a("--url http://h:1 --minutes 180 --out /x/k.txt").unwrap();
    assert_eq!((c.url.as_str(), c.minutes, c.out.to_str().unwrap(), c.name.as_str(), c.skip_votes, c.idle_s, c.stats_s, c.signals), ("http://h:1", 180.0, "/x/k.txt", "korona", false, 15.0, 60.0, true));
    assert!(a("--url http://h:1 --minutes 180").is_err() && a("--url http://h:1 --minutes 180 --out f --what").is_err() && a("--url http://h:1 --out f --minutes").is_err());
    assert!(a("--url http://h:1 --minutes 3 --out f --name k2 --skip-votes --idle-s 5").is_ok_and(|c| c.skip_votes && c.name == "k2" && c.idle_s == 5.0));
}

/// --skip-votes: the votes are counted in the line's transaction count and left out of its signatures
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn votes_can_be_left_out() {
    let (a, v, b) = (sig_of(1), sig_of(2), sig_of(3));
    let txs = vec![(mock::legacy_tx(&a, [3u8; 32], 10), mock::k8(&a)), (mock::legacy_tx(&v, mock::VOTE_PROGRAM, 10), mock::k8(&v)), (mock::v1_tx(&b), mock::k8(&b))];
    let m = mock::start(vec![Conn::of(vec![step(0, 5, txs)], End::Hold)]).await;
    let d = dir("votes");
    let out = d.join("k.txt");
    let mut c = cfg(&m.url, &out, 5.0, 15.0);
    c.skip_votes = true;
    let (stop, h) = tool(c);
    wait("the message in the file", 5_000, || std::fs::read_to_string(&out).is_ok_and(|t| t.lines().any(|l| !l.starts_with('#')))).await;
    stop.send(true).unwrap();
    let s = h.join().unwrap().unwrap();
    let f = read(&out);
    assert_eq!(f.lines.iter().map(|l| (l.slot, l.entries, l.txs, l.keys.clone())).collect::<Vec<_>>(), vec![(5, 3, 3, vec![mock::k8(&a), mock::k8(&b)])]);
    assert_eq!((s.txs, s.new_txs), (3, 2));
    let _ = std::fs::remove_dir_all(d);
}

/// THE BUILT PROGRAM (KORRACE_BIN=path, run after the release build): SIGINT and SIGTERM end it with exit code 0 and a whole file, also
/// when it was started with SIGINT ignored (as a shell starts a background job)
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[ignore]
async fn the_program_ends_cleanly_on_a_signal() {
    use std::os::unix::process::CommandExt;
    let bin = std::env::var("KORRACE_BIN").expect("KORRACE_BIN=the built korrace");
    for (sig, ignore_int) in [(libc::SIGINT, false), (libc::SIGTERM, false), (libc::SIGINT, true), (libc::SIGTERM, true)] {
        let steps: Vec<Step> = (0..3_000u64).map(|i| step(i * 5, 50 + i / 80, vec![plain(sig as u64 * 100_000 + i), plain(7_000_000 + sig as u64 * 100_000 + i)])).collect();
        let m: Mock = mock::start(vec![Conn::of(steps, End::Hold)]).await;
        let d = dir(&format!("signal{sig}{ignore_int}"));
        let out = d.join("k.txt");
        let mut cmd = std::process::Command::new(&bin);
        cmd.args(["--url", &m.url, "--minutes", "5", "--out", out.to_str().unwrap(), "--name", "sig"]).stderr(std::process::Stdio::null());
        // SAFETY: only async-signal-safe calls between fork and exec
        if ignore_int { unsafe { cmd.pre_exec(|| { libc::signal(libc::SIGINT, libc::SIG_IGN); Ok(()) }); } }
        let mut child = cmd.spawn().unwrap();
        wait("200 messages sent", 10_000, || m.sent.lock().unwrap().len() >= 200).await;
        // SAFETY: a signal to the child this test started
        unsafe { libc::kill(child.id() as i32, sig) };
        let t_sig = mock::now_ns();
        let t = Instant::now();
        let st = tokio::task::spawn_blocking(move || child.wait().unwrap()).await.unwrap();
        assert!(st.success(), "signal {sig} (SIGINT ignored at start: {ignore_int}): {st:?}");
        assert!(t.elapsed() < Duration::from_secs(2), "ended {:?} after the signal", t.elapsed());
        let f = read(&out);
        assert!(f.all.last().unwrap().ends_with(" signal"), "{:?}", f.all.last());
        let sent = m.sent.lock().unwrap().clone();
        // everything sent up to 50 ms before the signal is in the file (a message in flight at the signal need not be)
        let before = sent.iter().filter(|x| x.t + 50_000_000 < t_sig).count();
        assert!(before >= 150 && f.lines.len() >= before && f.lines.len() <= sent.len(), "{} lines, {before} messages sent 50 ms before the signal, {} in all", f.lines.len(), sent.len());
        assert!(f.lines.iter().all(|l| l.keys.len() == 2));
        for (x, l) in sent.iter().zip(&f.lines) { assert_eq!((&l.keys, l.slot), (&x.keys, x.slot)); assert!(l.t >= x.t && l.t - x.t < 100_000_000); }
        let log = std::fs::read_to_string(format!("{}.log", out.display())).unwrap();
        assert!(log.contains(" END why=signal "), "{log}");
        wait("no stream left open", 2_000, || m.open.load(SeqCst) == 0).await;
        let _ = std::fs::remove_dir_all(d);
    }
}
