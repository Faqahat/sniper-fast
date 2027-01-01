// =====================================================================================================================
// dip101 `--sl1-replay`: THE SHIPPED BINARY OVER A RECORDED HOUR (nothing is sent). The engine's own pre-send code (as `--paper-replay`: no
// sender thread, no send path, no RPC, no wallet, no env file; chain work is queued and thrown away) gets a tape's trades, creates, balances and the
// others' tries in chain order, either in real time (one slot in --sl1-replay-slot-ms) or as fast as it goes (0), and writes its whole journal.
//   snipe_engine --sl1-replay PREFIX --sl1-replay-tries GT.npy --sl1-replay-launches launches.jsonl --sl1-replay-ctl CTL.json --sl1-replay-out J.jsonl
//     --sl1-replay-from SLOT --sl1-replay-slots N [--sl1-replay-slot-ms 216] [--sl1-replay-flags "..."]
//   PREFIX.tr.bin / .keys.bin = the tape extract; CTL = a ledger control file; J.jsonl = every record, J.jsonl.log = every line
// Uses: (1) the golden check on the release binary (no key / "off" / "log": the same journal), (2) a real journal to try the health check and the
// comparison with the daily tool on, (3) memory and time of the arm inside the engine.
// dip102: --sl1-replay-live = SELLER's sending part too, in a DRY run (the real sender thread builds and signs, nothing is sent; ps101_sim.rs works out
// from the tape what the chain would have done); --sl1-replay-place N (40) = our place behind the tx that opens a coin-slot.
// dip108: --sl1-replay-late PCT (0) = the share of the coin-slots with "sl1_deadline_slots": 1 whose last try lands a slot late (ps101_sim.rs).
//         --sl1-replay-payers = every transaction has the fee payer the tape names (without it one made-up payer for all: BUNDLEBAIT then finds no launch run)
// dip103: --sl1-replay-epoch NS = the clock (unix ns) at the first slot: SEER's inputs hold the hour of the day (0, the default: slot x 216 ms, as before).
// With the record tap on (a "rec_*" / "sr1" key with its list) the listed rivals' tries of the tape go into it as well, by their kind: BOTH decides.
// dip106: THE DRY RUN WITH A REAL RUN'S LANES AND LEADERS (only with these options; without them nothing changes):
//   --sl1-replay-leaders FILE   who leads the tape's slots: lines "first_slot n_slots leader clientId". Fills the leader book a real start reads from the
//                               RPC, so the send plan's cells by leader client, the routes by leader class and GBX's "is this our leader" work
//   --sl1-replay-paths FILE     a config's [[send]] entries: the dry sender gets these lanes and the routes of --presend-live-routes (given in
//                               --sl1-replay-flags) instead of its one built-in lane. Nothing is sent on any of them (dry). An entry of kind
//                               gbx-bundle is a GBX lane: its list helper does ask its endpoint (a mock on this machine: examples/gbx_mock.rs)
// dip115: --sl1-replay-pools IN_PREFIX = the tape's PumpSwap pools for MARKHOR 2's pools part (ps121_rep.rs; IN_PREFIX: tools/mk2p_in.py)
// A holder's token account is made up here (his wallet's bytes turned round) and his balance is the sum of his trades: the tapes do not have either.
// =====================================================================================================================
//   --sl1-replay-crew-live      dip120, with --sl1-replay-live and --sl1-replay-paths: CREW's messages are taken as the engine's main loop takes them (ps127_crewdry.rs: the real
//                               fire_exec and fast sender on the dry lanes; made-up nonces; landings and sales played from the tape, MODELLED). --sl1-replay-crew-land N (a buy
//                               lands N slots behind its fire, default 1), --sl1-replay-crew-n N (the guard's N, default 1), --sl1-replay-crew-inflight N (--max-inflight, default 1),
//                               --sl1-replay-crew-routes SPEC (the reactive path's --route-by-client table over the dry lanes)
use super::*;
use arbx::dip::{CreateEvent, TradeEvent};
use std::io::Write as _;
#[path = "ps101_sim.rs"]
mod sim;
// dip120: a dry run only (--sl1-replay-crew-live): CREW's messages taken as the engine's main loop takes them
#[path = "ps127_crewdry.rs"]
mod crewdry;

struct Ev { idx: u32, t: Vec<TradeEvent>, c: Vec<CreateEvent>, mayhem: bool, fee: u32, pay: Pk }

/// dip115 --sl1-replay-savers: the old arms' savers as in a live run: every ten minutes of the tape seven new threads, each with a copy of its ledger, that build its text (rows as in FRA's files of 29 Dec) and end; one that stays and writes the
/// largest (predl7); 26 threads that only wait and now and then ask for a little (the lanes' readers and keep-alives). Only for looking at what the allocator keeps
struct Savers { m: Vec<std::collections::HashMap<Pk, [f64; 4]>>, big: crossbeam_channel::Sender<()>, dir: String }
fn save_text(m: &std::collections::HashMap<Pk, [f64; 4]>, p: &str) { let h: serde_json::Map<String, serde_json::Value> = m.iter().map(|(k, v)| (b58(k), serde_json::json!([v[0] as u32, v[1], v[2], v[3]]))).collect(); let _ = std::fs::write(p, serde_json::json!({"v": 1, "h": h}).to_string()); }
impl Savers {
    fn new(dir: String) -> Savers {
        let mk = |rows: usize, z: u64| (0..rows as u64).map(|i| { let mut k = [0u8; 32]; for (j, c) in k.chunks_exact_mut(8).enumerate() { c.copy_from_slice(&(i * 4 + j as u64 + z).wrapping_mul(0x9E37_79B9_7F4A_7C15).to_le_bytes()); } (k, [i as f64, i as f64 / 7.0, i as f64 / 3e4, -(i as f64) / 11.0]) }).collect::<std::collections::HashMap<_, _>>();
        for i in 0..26 { let _ = std::thread::Builder::new().name(format!("lane-{i}")).spawn(move || { let mut v: Vec<u8> = vec![1; 64 << 10]; let _a: Vec<u8> = vec![1; 32 << 10]; let _b: Vec<u8> = vec![2; 32 << 10]; loop { std::thread::sleep(Duration::from_millis(5)); v.push(1); if v.len() > 80 << 10 { v = vec![1; 64 << 10]; } let s = format!("POST / HTTP/1.1 {i}{}", v.len()); std::hint::black_box(&s); } }); }
        let big = mk(170_000, 99); let (tx, rx) = crossbeam_channel::unbounded(); let p = format!("{dir}.saver-big"); let _ = std::thread::Builder::new().name("pd7-save".into()).spawn(move || { while rx.recv().is_ok() { save_text(&big, &p); } });
        Savers { m: [8_000, 4_000, 10_500, 25_000, 13_000, 19_000, 8_500].iter().enumerate().map(|(i, n)| mk(*n, i as u64 * 7)).collect(), big: tx, dir }
    }
    fn go(&self) { for (i, m) in self.m.iter().enumerate() { let (m, p) = (m.clone(), format!("{}.saver{i}", self.dir)); std::thread::spawn(move || save_text(&m, &p)); } let _ = self.big.send(()); }
}

/// what the process holds (MB): resident, asked for from the allocator, kept free by it, pieces that stand alone
fn mem_now(i: u32, s: u32) -> String { format!("after {i} slots (slot {s}): {}", arbx::memsay::now()) }
/// CPU seconds of the threads by name, resident MB, its high mark
fn usage() -> serde_json::Value {
    let mut m: BTreeMap<String, f64> = BTreeMap::new();
    for t in std::fs::read_dir("/proc/self/task").into_iter().flatten().flatten() {
        let r = |f: &str| std::fs::read_to_string(t.path().join(f)).unwrap_or_default();
        *m.entry(r("comm").trim().to_string()).or_default() += r("schedstat").split(' ').next().and_then(|x| x.parse::<f64>().ok()).unwrap_or(0.0) / 1e9;
    }
    let st = std::fs::read_to_string("/proc/self/status").unwrap_or_default();
    let mb = |k: &str| st.lines().find(|l| l.starts_with(k)).and_then(|l| l.split_whitespace().nth(1)).and_then(|x| x.parse::<u64>().ok()).unwrap_or(0) >> 10;
    serde_json::json!({"cpu_s": m, "rss_mb": mb("VmRSS:"), "rss_max_mb": mb("VmHWM:")})
}

type Hand = (crossbeam_channel::Sender<(Vec<(usize, Ev)>, usize)>, crossbeam_channel::Receiver<(Vec<(usize, Ev)>, Vec<Vec<Vec<u8>>>)>);
/// the pieces of one decoded tx that is not ours to keep: its keys, its instructions, its log lines
fn pieces(k: usize) -> Vec<Vec<u8>> { (0..24).map(|_| vec![k as u8; 32]).chain((0..8).map(|j| vec![k as u8; 40 + 30 * j])).chain((0..20).map(|j| vec![k as u8; 60 + 13 * j])).collect() }
fn hand(k: usize) -> Hand {
    let (a, rx) = crossbeam_channel::bounded::<(Vec<(usize, Ev)>, usize)>(2); let (tx, b) = crossbeam_channel::bounded(2);
    let _ = std::thread::Builder::new().name(format!("hand-{k}")).spawn(move || { while let Ok((v, n)) = rx.recv() { let w: Vec<(usize, Ev)> = v.iter().map(|(i, e)| (*i, Ev { idx: e.idx, t: e.t.clone(), c: e.c.clone(), mayhem: e.mayhem, fee: e.fee, pay: e.pay })).collect(); let j = (0..w.len() + n).map(pieces).collect(); drop(v); if tx.send((w, j)).is_err() { return; } } }); (a, b)
}
/// a slot's txs through the hands' threads and back in their order; the pieces are dropped here
fn through(h: &[Hand], v: Vec<Ev>, tries: usize) -> Vec<Ev> {
    let n = h.len(); let mut g: Vec<Vec<(usize, Ev)>> = (0..n).map(|_| Vec::new()).collect(); let l = v.len(); for (i, e) in v.into_iter().enumerate() { g[i % n].push((i, e)); }
    for (h, g) in h.iter().zip(g) { let _ = h.0.send((g, tries / n)); } let mut o: Vec<Option<Ev>> = (0..l).map(|_| None).collect(); for h in h { if let Ok((w, j)) = h.1.recv() { for (i, e) in w { o[i] = Some(e); } drop(j); } } o.into_iter().flatten().collect()
}

/// this thread: CPU ns so far, times it was taken off the CPU against its will, page faults (a slow tx: our code, or the machine?)
fn thread_cost() -> (u64, i64, i64) {
    unsafe {
        let mut t: libc::timespec = std::mem::zeroed(); libc::clock_gettime(libc::CLOCK_THREAD_CPUTIME_ID, &mut t);
        let mut r: libc::rusage = std::mem::zeroed(); libc::getrusage(libc::RUSAGE_THREAD, &mut r);
        (t.tv_sec as u64 * 1_000_000_000 + t.tv_nsec as u64, r.ru_nivcsw, r.ru_minflt + r.ru_majflt)
    }
}

pub fn replay_main(argv: &[String]) -> anyhow::Result<()> {
    let arg = |k: &str| argv.iter().position(|x| x == k).and_then(|i| argv.get(i + 1)).cloned();
    let need = |k: &str| arg(k).ok_or_else(|| anyhow::anyhow!("{k} is missing (src/bin/snipe_engine/ps100_replay.rs has the usage)"));
    for k in ["--live-send", "--fast-send", "--env-file"] { if argv.iter().any(|x| x == k) { anyhow::bail!("{k}: the replay never sends and reads no env file"); } }
    let (pre, ctl, outp) = (need("--sl1-replay")?, need("--sl1-replay-ctl")?, need("--sl1-replay-out")?);
    let (from, n): (u32, u32) = (need("--sl1-replay-from")?.parse()?, need("--sl1-replay-slots")?.parse()?);
    let epoch: u64 = arg("--sl1-replay-epoch").map_or(Ok(0), |x| x.parse())?;
    let slot_ms: f64 = arg("--sl1-replay-slot-ms").map_or(Ok(216.0), |x| x.parse())?;
    // ---- the tape's rows of these slots
    let u4 = |b: &[u8], o: usize| u32::from_le_bytes(b[o..o + 4].try_into().unwrap());
    let u8_ = |b: &[u8], o: usize| u64::from_le_bytes(b[o..o + 8].try_into().unwrap());
    let payers = argv.iter().any(|x| x == "--sl1-replay-payers");
    let keys: Vec<Pk> = std::fs::read(format!("{pre}.keys.bin"))?.chunks_exact(32).map(|c| c.try_into().unwrap()).collect();
    let by: FxHashMap<u64, u32> = keys.iter().enumerate().map(|(i, k)| (sl::id8(k), i as u32)).collect();
    let full = |h: u64| by.get(&h).map(|i| keys[*i as usize]).unwrap_or_else(|| { let mut k = [0u8; 32]; k[..8].copy_from_slice(&h.to_le_bytes()); k });
    let mut rows: Vec<(u32, u16, u8, [u8; 72])> = Vec::new();
    {
        use std::io::Read;
        let mut f = std::io::BufReader::with_capacity(1 << 22, std::fs::File::open(format!("{pre}.tr.bin"))?);
        let mut b = [0u8; 72];
        while f.read_exact(&mut b).is_ok() { let s = u4(&b, 0); if s >= from && s < from + n { rows.push((s, u16::from_le_bytes([b[4], b[5]]), b[6], b)); } }
    }
    rows.sort_by_key(|r| (r.0, r.1, r.2));
    let mut launches: Vec<_> = arbx::seller_tape::launches(&need("--sl1-replay-launches")?)?.into_iter().filter(|l| l.2 >= from && l.2 < from + n).collect();
    launches.sort_by_key(|l| l.2);
    let mut slots: Vec<Vec<Ev>> = (0..n).map(|_| Vec::new()).collect();
    for r in &rows {
        let b = &r.3;
        let t = TradeEvent { mint: keys[u4(b, 8) as usize], user: keys[u4(b, 12) as usize], buy: b[7] & 1 != 0, sol: u8_(b, 20), tok: u8_(b, 28), vsol: u8_(b, 36), vtok: u8_(b, 44), fbps: 95, cbps: 30 };
        let v = &mut slots[(r.0 - from) as usize];
        match v.last_mut() { Some(e) if e.idx == r.1 as u32 => e.t.push(t), _ => v.push(Ev { idx: r.1 as u32, t: vec![t], c: vec![], mayhem: false, fee: u4(b, 60), pay: if payers { keys[u4(b, 16) as usize] } else { [0xC1; 32] } }) }
    }
    drop(rows);
    for l in &launches {
        let v = &mut slots[(l.2 - from) as usize];
        let c = CreateEvent { mint: full(l.0), bonding_curve: [0; 32], user: full(l.1), creator: full(l.1) };
        // the create goes with the coin's first trade of that slot (the launch list has no place in the block)
        match v.iter_mut().find(|e| e.t.iter().any(|t| t.mint == c.mint)) { Some(e) => { e.c.push(c); e.mayhem |= l.3; } None => v.insert(0, Ev { idx: 0, t: vec![], c: vec![c], mayhem: l.3, fee: 5_000, pay: if payers { full(l.1) } else { [0xC1; 32] } }) }
    }
    // ---- the others' tries: (payer, coin) as often as the tape counted them
    let mut tries: Vec<Vec<(u64, u64)>> = (0..n).map(|_| Vec::new()).collect();
    // (payer, coin, kinds: 1 do-nothing, 2 failed before any instruction, 4 a failed buy), once a slot: for the record tap
    let mut rtries: Vec<Vec<(u64, u64, u8)>> = (0..n).map(|_| Vec::new()).collect();
    {
        let g = std::fs::read(need("--sl1-replay-tries")?)?;
        let o = 10 + u16::from_le_bytes([g[8], g[9]]) as usize;
        let z = if String::from_utf8_lossy(&g[..o]).contains("'prog'") { 40 } else { 24 };
        for b in g[o..].chunks_exact(z) { let s = u4(b, 0); if s >= from && s < from + n { if epoch > 0 { rtries[(s - from) as usize].push((u8_(b, 16), u8_(b, 8), b[6])); } for _ in 0..u16::from_le_bytes([b[4], b[5]]) { tries[(s - from) as usize].push((u8_(b, 16), u8_(b, 8))); } } }
    }
    let (n_ev, n_try): (usize, usize) = (slots.iter().map(|v| v.len()).sum(), tries.iter().map(|v| v.len()).sum());
    eprintln!("sl1 replay: slots {from}..{} of {pre}: {n_ev} txs, {} creates, {n_try} tries of others, {slot_ms} ms a slot", from + n - 1, launches.len());
    // ---- the engine, as --paper-replay makes it
    let mut a: Vec<String> = ["snipe_engine", "--dip", "--live", "--presend-shadow", "--presend-live", "--presend-live-routes", "default=helius-ps", "--presend-live-size-sol", "0.49", "--presend-live-ledger-control", &ctl, "--presend-live-ms", "50",
        "--presend-live-tbal", "on", "--presend-live-fam-log"].iter().map(|s| s.to_string()).collect();
    if let Some(f) = arg("--sl1-replay-flags") {
        let fl: Vec<String> = f.split_whitespace().map(String::from).collect();
        // dip106: the flags' own routes stand in the place of the one built-in lane
        if fl.iter().any(|x| x == "--presend-live-routes") { if let Some(i) = a.iter().position(|x| x == "--presend-live-routes") { a.drain(i..i + 2); } }
        a.extend(fl);
    }
    let dry = argv.iter().any(|x| x == "--sl1-replay-live");
    if dry { a.push("--presend-live-dry".into()); }
    let whale: f64 = a.iter().position(|x| x == "--presend-whale-pct").and_then(|i| a.get(i + 1)).and_then(|x| x.parse().ok()).unwrap_or(6.0);
    let cfg = Cfg::from_argv(&a, &arbx::presend::Params { whale_pct: whale, tp: 0.20, sl: 0.20, ..Default::default() }, true, 1_000_000_000)?.ok_or_else(|| anyhow::anyhow!("no pre-send config"))?;
    // dip106: with a run's lanes the helpers (GBX's list keeper) need a runtime that runs by itself; without them: as before
    let paths_f = arg("--sl1-replay-paths");
    let rt = match &paths_f { Some(_) => tokio::runtime::Builder::new_multi_thread().worker_threads(2).enable_all().build()?, None => tokio::runtime::Builder::new_current_thread().enable_all().build()? };
    let _g = rt.enter();
    let key = SigningKey::from_bytes(&[0x7A; 32]);
    if let Some(f) = arg("--sl1-replay-leaders") { let n = crate::lat::replay_book(&std::fs::read_to_string(&f)?).map_err(|e| anyhow::anyhow!("--sl1-replay-leaders {f}: {e}"))?; eprintln!("sl1 replay: the leaders of {n} slots from {f}"); }
    if let Some(l) = arg(ps116_more::FLAG) { ps116_more::open(ps116_more::asked(&l).map_err(anyhow::Error::msg)?); }
    ps119_sl3live::open(arg(ps119_sl3live::FLAG).as_deref()).map_err(anyhow::Error::msg)?; ps122_mk2plive::open(arg(ps122_mk2plive::FLAG).as_deref()).map_err(anyhow::Error::msg)?; ps124_mk2live::open(arg(ps124_mk2live::FLAG).as_deref()).map_err(anyhow::Error::msg)?;
    // dip118: CREW's start option, for a dry run
    ps126_crewlive::open(arg(ps126_crewlive::FLAG).as_deref()).map_err(anyhow::Error::msg)?;
    // dip122: CV's, for a dry run with its model of a chain (ps131_cvdry.rs)
    ps129_cvlive::open(arg(ps129_cvlive::FLAG).as_deref()).map_err(anyhow::Error::msg)?;
    // the run's lanes are built before the engine (its parts look for their lanes at their first read of the control file)
    let lanes = match &paths_f {
        Some(f) => {
            if !dry { anyhow::bail!("--sl1-replay-paths needs --sl1-replay-live (the dry sender)"); }
            #[derive(serde::Deserialize)]
            struct F { send: Vec<arbx::config::SendPath> }
            let pcs = toml::from_str::<F>(&std::fs::read_to_string(f)?).map_err(|e| anyhow::anyhow!("--sl1-replay-paths {f}: {e}"))?.send;
            let (paths, notes) = rt.block_on(crate::send::Paths::new(&pcs, crate::send::PathsOpts { payer: Some(key.verifying_key().to_bytes()), ..Default::default() }, arbx::rec::Rec::off(), false))?;
            for n in notes { eprintln!("sl1 replay: {n}"); }
            let _ = crate::ALL_PATHS.set(paths.clone());
            Some(paths)
        }
        None => None,
    };
    let (mut p, atx, orx) = PsLive::for_test(cfg.clone(), if dry { key.verifying_key().to_bytes() } else { [0x7A; 32] });
    // the book of real balances, as d43_start opens it at a real start with --presend-live-tbal on (for_test has none: no holder would have a balance)
    if p.cfg.c43.tbal { arbx::feeds::tbal_on(); p.d43.book = Some(arbx::ps43_book::TBook::new()); }
    let (mut out, mut lg) = (std::io::BufWriter::new(std::fs::File::create(&outp)?), std::io::BufWriter::new(std::fs::File::create(format!("{outp}.log"))?));
    let mut n_rec = 0u64;
    let place: u32 = arg("--sl1-replay-place").map_or(Ok(40), |x| x.parse())?;
    let late: u64 = arg("--sl1-replay-late").map_or(Ok(0), |x| x.parse())?;
    // dip102: the sending part, dry
    let mut sm = dry.then(|| { let mut s = sim::Sim::new(place); s.epoch = (epoch, from as u64); s.late.0 = late; s });
    let (crew_lanes, crew_key) = (lanes.clone(), key.clone());
    let snd = if dry {
        p.x90.dry_live = true;
        *BLOCKHASH_CACHE.lock().unwrap() = Some(([0x5A; 32], Instant::now(), 1));
        // (a replay has no --dip-log; its first read of the control file was before this path was there: read again)
        let f = format!("{outp}.sl1caps");
        // --sl1-replay-caps-on: a second start in the same run (the caps file is there and goes on)
        if !argv.iter().any(|x| x == "--sl1-replay-caps-on") { let _ = std::fs::remove_file(&f); }
        p.sl1.lv.caps_path = Some(f);
        // dip111: SELLER2's beside it
        let f2 = format!("{outp}.sl2caps");
        if !argv.iter().any(|x| x == "--sl1-replay-caps-on") { let _ = std::fs::remove_file(&f2); }
        p.sl2.lv.caps_path = Some(f2);
        // dip112: SWEEP's
        let f3 = format!("{outp}.sw1caps");
        if !argv.iter().any(|x| x == "--sl1-replay-caps-on") { let _ = std::fs::remove_file(&f3); }
        p.sw1.lv.caps_path = Some(f3);
        // dip114: SELLER 3's
        let f4 = format!("{outp}.sl3caps");
        if !argv.iter().any(|x| x == "--sl1-replay-caps-on") { let _ = std::fs::remove_file(&f4); }
        p.sl3.lv.caps_path = Some(f4);
        // dip115: MARKHOR 2's curve part's
        let f5 = format!("{outp}.mk2caps"); if !argv.iter().any(|x| x == "--sl1-replay-caps-on") { let _ = std::fs::remove_file(&f5); } p.mk2.lv.caps_path = Some(f5);
        // and its pools part's
        let f6 = format!("{outp}.mk2pcaps"); if !argv.iter().any(|x| x == "--sl1-replay-caps-on") { let _ = std::fs::remove_file(&f6); } p.mk2p.lv.caps_path = Some(f6);
        // dip107: GBX's caps file likewise, beside the replay's journal (a dry run with "gbx": "live" against an endpoint on this machine)
        let g = format!("{outp}.gbxcaps");
        if !argv.iter().any(|x| x == "--sl1-replay-caps-on") { let _ = std::fs::remove_file(&g); }
        p.bh90.gbx.caps_path = Some(g);
        // dip107: in a replay no transaction of ours is on chain (the tape has none of them): what the chain says of a copy's signature,
        // asked before its fee is given back, is "not known". (A real run asks its read RPC.)
        p.bh90.gbx.probe.reader = Some(Arc::new(|s, _| (Some(0), Some(vec![None; s.len()]))));
        // (dip109: that node stands where the tape stands: "not known" counts from a copy's slot + 150 on)
        { let sh = p.sh.clone(); p.bh90.gbx.probe.ctx = Some(Arc::new(move || Some(sh.cur_slot()))); }
        // the slot time a real start reads from the RPC
        if slot_ms > 0.0 { arbx::feeds::entries::set_slot_us((slot_ms * 1e3) as u64); }
        p.sl1_ctl_check(true);
        p.sl2_ctl_check(true);
        p.sw1_ctl_check(true);
        Some(rt.block_on(sim::sender_dry(&p, key, cfg, lanes))?)
    } else { None };
    // dip120 --sl1-replay-crew-live: CREW's pump (nothing without the flag)
    let mut crew_dry = match (argv.iter().any(|x| x == "--sl1-replay-crew-live"), crew_lanes.as_ref()) { (false, _) => None, (true, Some(l)) => Some(crewdry::Dry::start(&mut p, &crew_key, l, &outp, argv)?), (true, None) => anyhow::bail!("--sl1-replay-crew-live needs --sl1-replay-live and --sl1-replay-paths") };
    // dip122 --sl1-replay-cv-live: CV's questions for a coin are taken as the main loop takes them, its transactions are played on a small model of a chain (ps131_cvdry.rs)
    let mut cv_dry = match (argv.iter().any(|x| x == "--sl1-replay-cv-live"), crew_lanes.as_ref()) { (false, _) => None, (true, _) if crew_dry.is_some() => anyhow::bail!("--sl1-replay-cv-live and --sl1-replay-crew-live: one at a time"), (true, Some(l)) => Some(ps131_cvdry::Pump::start(&mut p, l, &outp, argv)?), (true, None) => anyhow::bail!("--sl1-replay-cv-live needs --sl1-replay-live and --sl1-replay-paths") };
    let mut keep = |out: &mut std::io::BufWriter<std::fs::File>, sm: &mut Option<sim::Sim>| -> std::io::Result<()> {
        if let Some(m) = sm { return m.take(&orx, out, &mut lg, &mut n_rec); }
        for o in orx.try_iter() { match o { Out::Rec(v) => { n_rec += 1; writeln!(out, "{v}")? } Out::Line(l) => writeln!(lg, "{l}")? } } lg.flush() };
    // dip112 --sl1-replay-refuse FILE: these coins (one address a line) have a launch the live gate refuses
    let refuse: FxHashSet<Pk> = match argv.iter().position(|x| x == "--sl1-replay-refuse").and_then(|i| argv.get(i + 1)) { Some(f) => std::fs::read_to_string(f)?.split_whitespace().map(arbx::tx::pk).collect(), None => FxHashSet::default() };
    let refuse = &refuse;
    let launch = |m: &Pk| -> Option<Launch> { let mut l = snipe_build::launch_from_target(*m, *m); l.is_mayhem = refuse.contains(m); Some(l) };
    let mut bal: FxHashMap<(Pk, Pk), u64> = FxHashMap::default();
    /* dip115: how many slots SELLER2 may lie behind at 0 ms a slot (1 with "sl2_grace_ms" 0: its picks are in time, SELLER 3 sees them) */ let slack: u64 = arg("--sl1-replay-slack").map_or(Ok(40), |x| x.parse())?; let mut stuck = u64::MAX; let mem_every: u32 = arg("--sl1-replay-mem").map_or(Ok(0), |x| x.parse())?; let trim_every: u32 = arg("--sl1-replay-trim").map_or(Ok(0), |x| x.parse())?; let mut trim = (0u32, 0f32, 0f32); #[cfg(feature = "memprof")] let mem_out = outp.clone();
    let (mut us, t0, mut last_say) = (Vec::with_capacity(n_ev), Instant::now(), 0u64);
    let (mut cpu, mut slow): (Vec<f32>, Vec<serde_json::Value>) = (Vec::with_capacity(n_ev), vec![]);
    let mut n_gbx = 0u64;
    p.mk2p.no_stream = true; p.mk2p_start();
    let mut ptape = match arg("--sl1-replay-pools") { Some(f) => { let t = ps121_rep::Tape::open(&f, from, from + n, &full)?; eprintln!("sl1 replay: {} txs of the pools from {f}", t.len()); Some(t) } None => None };
    writeln!(out, "{}", serde_json::json!({"ev": "sl1_replay_start", "tape": pre, "from": from, "slots": n, "slot_ms": slot_ms, "t": now_ns(), "use": usage()}))?;
    // dip115: --sl1-replay-hands N: the txs come from N threads, as from the feeds' readers in a live run (each event is made by one of them, with the pieces a decoded tx has, and let go by the main loop): what that does to the allocator's heaps
    let hands: Option<Vec<Hand>> = arg("--sl1-replay-hands").map(|x| x.parse::<usize>()).transpose()?.filter(|n| *n > 0).map(|n| (0..n).map(hand).collect());
    let arrivals = argv.iter().any(|x| x == "--sl1-replay-arrivals");
    let savers = argv.iter().any(|x| x == "--sl1-replay-savers").then(|| Savers::new(format!("{outp}")));
    for i in 0..n as usize {
        let s = from as u64 + i as u64;
        if let Some(v) = savers.as_ref() { if i % 2_770 == 2_769 { v.go(); } }
        if let (Some(t), Some(f)) = (ptape.as_mut(), p.mk2p.feed_tx.as_ref()) { if slot_ms == 0.0 { t.send(s as u32, f, true); } }
        let (v, tr) = (std::mem::take(&mut slots[i]), std::mem::take(&mut tries[i]));
        let (rt, mut zr) = (std::mem::take(&mut rtries[i]), 0usize);
        let v = match hands.as_ref() { None => v, Some(h) => through(h, v, tr.len()) };
        let top = v.last().map_or(1_500, |e| e.idx + 1).max(1_500) as f64;
        // the slot's events by their place in the block; the tries spread evenly over it
        let mut z = 0usize;
        let mut wait = |p: &mut PsLive, c: &mut Option<crewdry::Dry>, part: f64| { if slot_ms > 0.0 { loop { let due = (i as f64 + part) * slot_ms / 1e3; let d = due - t0.elapsed().as_secs_f64(); if d <= 0.0 { break; }
            // (with CREW's pump the 5 ms of a wait are slept in pieces of 0.2 ms, its messages looked at between them: a pick does not wait for the tape's next tx)
            match c.as_mut() { None if cv_dry.is_some() => { let v = cv_dry.as_mut().unwrap(); let end = Instant::now() + Duration::from_secs_f64(d.min(0.005)); while Instant::now() < end { std::thread::sleep(Duration::from_micros(100)); v.msgs(p); } } None => std::thread::sleep(Duration::from_secs_f64(d.min(0.005))), Some(c) => { let end = Instant::now() + Duration::from_secs_f64(d.min(0.005)); while Instant::now() < end { std::thread::sleep(Duration::from_micros(200)); c.msgs(p); } } }
            p.tick(s - (part == 0.0) as u64, None); if let Some(c) = c.as_mut() { c.pump(p, s - (part == 0.0) as u64); } } } };
        wait(&mut p, &mut crew_dry, 0.0);
        if let (Some(t), Some(f)) = (ptape.as_mut(), p.mk2p.feed_tx.as_ref()) { if slot_ms > 0.0 { t.send(s as u32, f, false); } }
        for e in v.into_iter().map(Some).chain([None]) {
            let part = e.as_ref().map_or(1.0, |e| e.idx as f64 / top);
            while z < tr.len() && z as f64 / tr.len() as f64 <= part {
                if slot_ms > 0.0 && z % 16 == 0 { wait(&mut p, &mut crew_dry, z as f64 / tr.len() as f64); }
                let (w, m) = tr[z]; z += 1;
                let k = |h: u64| { let mut k = vec![0u8; 32]; k[..8].copy_from_slice(&h.to_le_bytes()); k };
                if arbx::feeds::try_taps_on() { arbx::feeds::try_tap_note(s, 100_000 + z as u64, true, false, &[], &[k(w), k(m)], (&[], &[]), std::iter::empty()); }
            }
            while zr < rt.len() && zr as f64 / rt.len() as f64 <= part {
                let (w, m, kinds) = rt[zr]; zr += 1;
                if !arbx::feeds::rec_tap_on() { continue; }
                let mut k = vec![0u8; 32]; k[..8].copy_from_slice(&w.to_le_bytes());
                for (bit, ok, log) in [(1u8, true, ""), (2, false, ""), (4, false, "Program log: Instruction: Buy")] {
                    if kinds & bit != 0 { arbx::feeds::rec_tap_note(s, 100_000 + zr as u64, now_ns(), ok, false, &if log.is_empty() { vec![] } else { vec![log.to_string()] }, &[k.clone(), full(m).to_vec()], (&[], &[]), std::iter::empty()); }
                }
            }
            let Some(mut e) = e else { break };
            wait(&mut p, &mut crew_dry, part);
            if sm.is_some() { keep(&mut out, &mut sm)?; let m = sm.as_mut().unwrap(); m.before(&mut p, &atx, s, e.idx, &bal, &launch); m.shift(&mut e.t); }
            let mut sig = [0u8; 64]; sig[..8].copy_from_slice(&s.to_be_bytes()); sig[8..12].copy_from_slice(&e.idx.to_be_bytes()); sig[12] = 0x71;
            let mut tb: Vec<arbx::feeds::TokBal> = Vec::new();
            for t in &e.t {
                let b = bal.entry((t.mint, t.user)).or_default();
                *b = if t.buy { *b + t.tok } else { b.saturating_sub(t.tok) };
                let mut acct = t.user; acct.reverse();
                tb.retain(|x| (x.mint, x.owner) != (t.mint, t.user));
                tb.push(arbx::feeds::TokBal { mint: t.mint, owner: t.user, acct, amount: *b });
            }
            arbx::feeds::tbal_note(&sig, tb);
            let t = if epoch > 0 { epoch + i as u64 * 216_000_000 } else { s * 216_000_000 } + e.idx as u64 * 100_000;
            let idx = e.idx;
            let x = arbx::feeds::ExecInfo { index: e.idx as u64, fee: e.fee as u64, ok: true, trades: e.t, creates: e.c, mayhem: e.mayhem };
            let a = arbx::feeds::Arrival { feed: 0, slot: s, t_rx: t, t_decoded: t, executed: Some(true), tx: arbx::tx::Tx { sig, keys: vec![e.pay], ..Default::default() }, poh: None, raw: arbx::feeds::RawTx::None, exec: Some(Arc::new(x.clone())) };
            let c1 = thread_cost();
            let t1 = Instant::now();
            // dip115 --sl1-replay-arrivals: the arrival's hooks too, as a run has them (the old arms' slot clock hangs on them: without it BT never lets a coin go and its memory grows all day)
            if arrivals { p.on_arrival(&a, s); }
            p.on_exec(&a, &x, s, launch, &|k| crew_dry.as_ref().is_some_and(|c| c.holds(k)), None);
            if let Some(c) = crew_dry.as_mut() { c.trades(&x.trades); c.pump(&mut p, s); }
            ps131_cvdry::trades(&x.trades);
            let u = t1.elapsed().as_nanos() as f32 / 1e3;
            let c2 = thread_cost();
            us.push(u); cpu.push((c2.0 - c1.0) as f32 / 1e3);
            // the slow ones by name: wall us, CPU us (a little of the clock itself in it), taken off the CPU, page faults
            if u > 200.0 { slow.push(serde_json::json!({"slot": s, "idx": idx, "us": u, "cpu_us": (c2.0 - c1.0) as f32 / 1e3, "off_cpu": c2.1 - c1.1, "faults": c2.2 - c1.2, "trades": x.trades.len(), "creates": x.creates.len(), "mint": x.trades.first().map(|t| b58(&t.mint))})); }
            if let Some(m) = sm.as_mut() { m.after(s, idx, &x.trades, &bal); m.cmds(&mut p, s, idx); }
        }
        if let Some(m) = sm.as_mut() { m.before(&mut p, &atx, s, u32::MAX, &bal, &launch); m.end_slot(&mut p, s); }
        // dip107: a GBX copy whose bundle went to an endpoint on this machine IS a try the main loop must know, as in a real run (its end
        // here: dropped). Any other try registered by the dry sender is the error it always was
        if let Some((_, arx)) = snd.as_ref() { for a in arx.try_iter() { if a.wst == ps105_gbx::WST { n_gbx += 1; let _ = atx.send(a); } else { anyhow::bail!("a try was registered as sent in a dry run"); } } }
        if s % 20 == 0 && has("--sl1-replay-table") { ps121_rep::Tables::read(&p, s as u64); }
        p.tick(s, None);
        if let Some(c) = crew_dry.as_mut() { c.pump(&mut p, s); }
        if let Some(v) = cv_dry.as_mut() { v.keep_up(&mut p); }
        if let Some(m) = sm.as_mut() { m.cmds(&mut p, s + 1, 0); if let Some(b) = BLOCKHASH_CACHE.lock().unwrap().as_mut() { b.1 = Instant::now(); } }
        let _ = p.take_cmds();
        // as fast as it goes: the arm's thread keeps up with the tape (else its queues overflow, which 216 ms a slot never do)
        if slot_ms == 0.0 { let trx = arbx::feeds::try_tap_rx(); while p.sl1.tap.iter().chain(p.sl2.tap.iter()).any(|t| !t.is_empty() || !trx.is_empty()) || p.sw1.tap.as_ref().is_some_and(|t| !t.is_empty()) { std::thread::sleep(Duration::from_micros(20)); } if let Some(f) = p.mk2p.feed_tx.as_ref() { while !f.is_empty() || p.mk2p.tap.as_ref().is_some_and(|t| !t.is_empty()) { std::thread::sleep(Duration::from_micros(20)); } } if p.sl2.tap.is_some() { let t = Instant::now(); let lim = Duration::from_millis(if slack < 8 { 8 } else { 2_000 }); loop { let c = p.sl2.sh.closed.load(Ordering::Acquire); if c == 0 || c + slack >= s || c == stuck { break; } if t.elapsed() >= lim { stuck = c; break; } std::thread::sleep(Duration::from_micros(20)); } } /* (SELLER2's thread has a queue of its own behind SELLER's: it must not fall 65,536 messages behind) */ if p.mk2.tap.is_some() { let t2 = arbx::feeds::try_tap2_rx(); while p.mk2.tap.as_ref().is_some_and(|t| !t.is_empty() || !t2.is_empty()) { std::thread::sleep(Duration::from_micros(20)); } } }
        // dip115: as fast as it goes, a tape is an hour further on before MARKHOR 2's start files are read (a second or two); every pool that opened by then would be missing: the first slot waits for them
        if i == 0 && slot_ms == 0.0 { let w = Instant::now(); let (a, b) = (p.mk2p.on && p.mk2p.k.state.path.is_some() && p.mk2p.k.model.path.is_some(), p.mk2.on && p.mk2.k.state.path.is_some() && p.mk2.k.model.path.is_some());
            while ((a && !p.mk2p.sh.ready.load(Ordering::Acquire)) || (b && !p.mk2.sh.ready.load(Ordering::Acquire))) && w.elapsed() < Duration::from_secs(90) { p.tick(s, None); std::thread::sleep(Duration::from_millis(2)); }
            if a || b { eprintln!("sl1 replay: the first slot waited {:.1} s for MARKHOR 2's files (ready: pools {}, curve {})", w.elapsed().as_secs_f64(), p.mk2p.sh.ready.load(Ordering::Acquire), p.mk2.sh.ready.load(Ordering::Acquire)); } }
        keep(&mut out, &mut sm)?;
        // dip115: --sl1-replay-mem N: every N slots what the process holds, what the allocator keeps free, and what each arm says of its own records
        if trim_every > 0 && (i as u32 + 1) % trim_every == 0 { let (t1, c) = (Instant::now(), std::thread::Builder::new().name("mem-trim".into()).spawn(|| { unsafe { libc::malloc_trim(0); } })?); let _ = c.join(); let x = t1.elapsed().as_secs_f32() * 1e3; trim.0 += 1; trim.1 += x; trim.2 = trim.2.max(x); }
        if mem_every > 0 && (i as u32 + 1) % mem_every == 0 { let r = mem_now(i as u32 + 1, s as u32); eprintln!("sl1 replay mem: {r}; given back {} times, {:.1} ms each, longest {:.1}{}", trim.0, trim.1 / trim.0.max(1) as f32, trim.2, arbx::memsay::heaps()); #[cfg(feature = "memprof")] { std::fs::write(format!("{}.heap{}", mem_out, i as u32 + 1), arbx::memprof::dump().to_string())?; } }
        if t0.elapsed().as_secs() >= last_say + 300 { last_say = t0.elapsed().as_secs(); let u = usage(); eprintln!("sl1 replay: slot {} of {n}, {} MB", i + 1, u["rss_mb"]); writeln!(out, "{}", serde_json::json!({"ev": "sl1_replay_use", "slot": s, "use": u, "t": now_ns()}))?; }
    }
    let end = from as u64 + n as u64;
    let u = usage();
    if let Some(c) = crew_dry.as_mut() { c.pump(&mut p, end); c.finish(&mut p); }
    p.tick(end + 100, None);
    let fin = p.finish(end + 200, None);
    let _ = p.take_cmds();
    if let Some((h, arx)) = snd {
        p.sh.stop.store(true, Ordering::SeqCst);
        let _ = h.join();
        if arx.try_iter().any(|a| a.wst != ps105_gbx::WST) { anyhow::bail!("a try was registered as sent in a dry run"); }
        if n_gbx > 0 { eprintln!("sl1 replay: {n_gbx} GBX copies were registered as tries (their bundles went to an endpoint on this machine)"); }
    }
    keep(&mut out, &mut sm)?;
    if let Some(m) = &sm { let j = m.json(); eprintln!("sl1 replay, SELLER dry: {} coin-slots, {} fills, net {:+.4} SOL, fees {:.4} | {}", m.ends.values().sum::<u64>(), j["fills"], j["net"].as_f64().unwrap_or(0.0), j["fees"].as_f64().unwrap_or(0.0), j["coin_slots"]); if let Some(t) = j.get("sl2") { eprintln!("sl1 replay, SELLER2 dry: {t}"); } if let Some(t) = j.get("sw1") { eprintln!("sl1 replay, SWEEP dry: {t}"); } if let Some(t) = j.get("sl3") { eprintln!("sl1 replay, SELLER 3 dry: {t}"); } writeln!(out, "{j}")?; }
    let z = us.len().max(1);
    us.sort_by(|a, b| a.total_cmp(b)); cpu.sort_by(|a, b| a.total_cmp(b));
    let q = |p: f64| us.get(((z - 1) as f64 * p) as usize).copied().unwrap_or(0.0);
    let qc = |p: f64| cpu.get(((z - 1) as f64 * p) as usize).copied().unwrap_or(0.0);
    writeln!(out, "{}", serde_json::json!({"ev": "sl1_replay_end", "fin": fin, "use": u, "on_exec_us": [q(0.5), q(0.99), q(0.999), q(1.0)], "on_exec_cpu_us": [qc(0.5), qc(0.99), qc(0.999), qc(1.0)], "slow": slow, "txs": n_ev, "tries": n_try, "wall_s": t0.elapsed().as_secs_f64(), "t": now_ns()}))?;
    out.flush()?;
    eprintln!("sl1 replay: {n_rec} records -> {outp} in {:.0} s; on_exec us p50 {:.1} p99 {:.1}; {u}", t0.elapsed().as_secs_f64(), q(0.5), q(0.99));
    Ok(())
}
