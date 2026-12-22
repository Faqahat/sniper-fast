// dip90 BOUNCER: THE OFFLINE TOOLS (they read files; nothing is sent, no RPC, no key): the tape cache, the LEDGER SEED TOOL and the
// PARITY REPLAY. All of them run the ENGINE's code: the events decoded by the engine's decoders (arbx::dip), the tokens followed by the
// engine's detector (arbx::presend_live::Detector), BOUNCER's pure core (arbx::bouncer + arbx::dumpled + arbx::slotarm), fed exactly
// as ps90_bn1.rs feeds it (the slot clock first, then the tx's creates, then its trade events grouped per token).
//
// usage (run on the research host; every command under `systemd-run --user --scope -p MemoryMax=5G`):
//   bn1_replay extract --cache DIR [--tape /data/tapes/collect] [--from run_YYYYMMDD_HHMM] [--to run_..] [--workers 6]
//       the cache of the tape files of those runs (only new / changed tape files are decoded)
//   bn1_replay seed --cache DIR --out /path/bn1_ledger.json [--days 7] [--warm-days 1] [--workers 6] [--tape ..] [--to run_..]
//       THE SEED TOOL: extract (the last days + warm-days + 1 runs), then the 7-day ledger as of the tape's newest slot -> the file the
//       engine preloads ("bn1_preload"). The warm-up days only let the detector see the creates of tokens that dump inside the 7 days.
//       Written atomically (.new + rename). Prints its counts and seconds.
//   bn1_replay replay --cache DIR --out DIR [--from run_..] [--to run_..] [--lo SLOT] [--hi SLOT] [--bots LIST.json]
//                     [--arms wide,core] [--preload LEDGER.json] [--events-from SLOT]
//       the parity replay: per arm (wide = the defaults; core = hold 8.0 + bots_min 1 + cap 3) every window and paper dump; the
//       ledger's events from --events-from on; the ledger at the end. Every ON state with no window opens one (no gate, no position).
//   bn1_replay slice --cache DIR --out FILE.json --mints A,B,.. [--from ..] [--to ..] [--lo SLOT] [--hi SLOT]
//       the cached txs that touch those mints (a test fixture)
use arbx::bouncer::{self as bn, Core, Out, Params, Row};
use arbx::dumpled::{Ledger, O0};
use arbx::presend_live as pl;
use arbx::tape90::{self as tp, b58, pk_of, CTx, Feed};
use arbx::tx::Pk;
use rustc_hash::{FxHashMap, FxHashSet};
use std::io::Write;

fn arg(a: &[String], k: &str) -> Option<String> { a.iter().position(|x| x == k).and_then(|i| a.get(i + 1)).cloned() }
fn argn(a: &[String], k: &str, d: u64) -> u64 { arg(a, k).map_or(d, |x| x.parse().unwrap_or_else(|_| panic!("{k}: a number"))) }
fn now_ns() -> u64 { std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_nanos() as u64) }

/// the list source of the engine's BOT DEPTH (psbd::Book): per mint each listed wallet's latest trade slot; depth = the wallets with
/// a trade in [slot - 100, slot]
#[derive(Default)]
struct Bots { set: FxHashSet<Pk>, m: FxHashMap<Pk, Vec<(Pk, u64)>>, pruned: u64 }
impl Bots {
    fn load(path: &str) -> Bots {
        let v: serde_json::Value = serde_json::from_slice(&std::fs::read(path).expect("bots list")).expect("bots list JSON");
        Bots { set: v.as_array().expect("a JSON array of wallets").iter().filter_map(|x| x.as_str().and_then(pk_of)).collect(), ..Default::default() }
    }
    fn add(&mut self, mint: Pk, w: Pk, slot: u64) {
        let v = self.m.entry(mint).or_default();
        match v.iter_mut().find(|e| e.0 == w) { Some(e) => e.1 = e.1.max(slot), None => v.push((w, slot)) }
    }
    fn depth(&self, mint: &Pk, slot: u64) -> u32 {
        let lo = slot.saturating_sub(100);
        self.m.get(mint).map_or(0, |v| v.iter().filter(|e| e.1 >= lo && e.1 <= slot).count() as u32)
    }
    fn prune(&mut self, slot: u64) {
        if slot < self.pruned + 512 { return; }
        self.pruned = slot;
        let lo = slot.saturating_sub(200);
        self.m.retain(|_, v| { v.retain(|e| e.1 >= lo); !v.is_empty() });
    }
}

/// the engine's feeding of one tx (ps90_bn1.rs bn1_exec), for N cores at once
struct Run {
    det: pl::Detector,
    cores: Vec<Core>,
    bots: Option<Bots>,
    clock: u64,
    last_retire: u64,
    outs: Vec<Vec<Out>>,
    n_tx: u64, n_rows: u64, n_creates: u64, n_mayhem: u64, n_gone: u64,
    /// --probe: what became of a token (1 followed at its create, 2 a mayhem launch, 3 the detector excluded it: a non-standard curve)
    fate: Option<FxHashMap<Pk, u8>>,
}
impl Run {
    fn new(cores: Vec<Core>, bots: Option<Bots>) -> Run {
        let n = cores.len();
        Run { det: pl::Detector::new(6.0), cores, bots, clock: 0, last_retire: 0, outs: (0..n).map(|_| Vec::new()).collect(), n_tx: 0, n_rows: 0, n_creates: 0, n_mayhem: 0, n_gone: 0, fate: None }
    }
    /// -> true when the slot clock moved (the caller reads `outs`)
    fn tx(&mut self, t: &CTx) {
        self.n_tx += 1;
        if t.slot > self.clock {
            self.clock = t.slot;
            let bots = &self.bots;
            for (c, o) in self.cores.iter_mut().zip(self.outs.iter_mut()) { c.clock(t.slot, &mut |m, s| bots.as_ref().map(|b| b.depth(m, s)), o); }
            // the engine: the detector forgets tokens idle for 6 h (every 2048 slots); the core follows it
            self.det.retire(t.slot, |_| false);
            if t.slot >= self.last_retire + 2048 {
                self.last_retire = t.slot;
                let det = &self.det;
                for c in self.cores.iter_mut() { c.retire(|m| det.followed(m)); c.led.prune(t.slot); }
            }
            if let Some(b) = self.bots.as_mut() { b.prune(t.slot); }
        }
        for c in &t.creates {
            self.n_creates += 1;
            if t.mayhem { self.n_mayhem += 1; }
            self.det.create(c.mint, t.slot, c.creator, c.user, t.mayhem);
            if let Some(f) = self.fate.as_mut() { f.entry(c.mint).or_insert(if t.mayhem { 2 } else { 1 }); }
            if self.det.followed(&c.mint) { for k in self.cores.iter_mut() { k.create(c.mint); } }
        }
        if t.rows.is_empty() { return; }
        let mut evs: Vec<pl::Det> = Vec::new();
        for (j, r) in t.rows.iter().enumerate() {
            self.n_rows += 1;
            if let Some(b) = self.bots.as_mut() { if b.set.contains(&r.user) { b.add(r.mint, r.user, t.slot); } }
            let tr = pl::Trade { mint: r.mint, s: t.slot, i: t.idx, j: j as i32, sig: [0u8; 64], user: r.user, buy: r.buy, sol: r.sol, tok: r.tok, vsol: r.vsol, vtok: r.vtok, fbps: 0, cbps: 0, t_rx: 0 };
            self.det.trade(&tr, &mut evs);
            evs.clear();
        }
        // the tx's events per token, in the tx's order
        let mut done: Vec<Pk> = Vec::new();
        let mut rows: Vec<Row> = Vec::new();
        for r in &t.rows {
            if done.contains(&r.mint) { continue; }
            done.push(r.mint);
            if !self.det.followed(&r.mint) {
                for (c, o) in self.cores.iter_mut().zip(self.outs.iter_mut()) { if c.tracked(&r.mint) { c.drop_mint(&r.mint, o); self.n_gone += 1; if let Some(f) = self.fate.as_mut() { f.insert(r.mint, 3); } } }
                continue;
            }
            rows.clear();
            rows.extend(t.rows.iter().filter(|x| x.mint == r.mint).map(|x| Row { user: x.user, buy: x.buy, tok: x.tok, vsol: x.vsol, vtok: x.vtok, fbps: 0, cbps: 0 }));
            for (c, o) in self.cores.iter_mut().zip(self.outs.iter_mut()) { c.tx(&r.mint, t.slot, t.idx, &rows, o); }
        }
    }
}

fn runs_of(a: &[String], tape: &str) -> Vec<String> { tp::runs(tape, arg(a, "--from").as_deref(), arg(a, "--to").as_deref()) }

fn main() {
    let a: Vec<String> = std::env::args().collect();
    let cmd = a.get(1).map(String::as_str).unwrap_or("");
    let tape = arg(&a, "--tape").unwrap_or_else(|| tp::TAPE.to_string());
    let t0 = std::time::Instant::now();
    let log = |s: String| eprintln!("[{:6.0}s] {s}", t0.elapsed().as_secs_f64());
    match cmd {
        "extract" => {
            let cache = arg(&a, "--cache").expect("--cache DIR");
            let rs = runs_of(&a, &tape);
            log(format!("extract: {} runs {} .. {}", rs.len(), rs.first().cloned().unwrap_or_default(), rs.last().cloned().unwrap_or_default()));
            let st = tp::extract(&tape, &cache, &rs, argn(&a, "--workers", 6) as usize, &log);
            log(format!("extract DONE: {st:?}"));
        }
        "seed" => {
            let cache = arg(&a, "--cache").expect("--cache DIR");
            let outp = arg(&a, "--out").expect("--out FILE");
            let (days, warm) = (argn(&a, "--days", 7), argn(&a, "--warm-days", 1));
            let all = tp::runs(&tape, None, arg(&a, "--to").as_deref());
            let n = (days + warm + 1) as usize;
            let rs: Vec<String> = all[all.len().saturating_sub(n)..].to_vec();
            log(format!("seed: runs {} .. {} ({})", rs.first().cloned().unwrap_or_default(), rs.last().cloned().unwrap_or_default(), rs.len()));
            let st = tp::extract(&tape, &cache, &rs, argn(&a, "--workers", 6) as usize, &log);
            log(format!("seed: extract {st:?}"));
            // the newest slot on the tape: the last cache file with a tx
            let mut newest = 0u64;
            'f: for r in rs.iter().rev() { for f in tp::files(&tape, r).iter().rev() { if let Ok((t, _, hi)) = tp::read_cache(&tp::cache_path(&cache, r, f)) { if !t.is_empty() { newest = hi; break 'f; } } } }
            let per_day = arbx::dumpled::LOOK_BACK / 7;
            let lo = newest.saturating_sub(arbx::dumpled::LOOK_BACK + warm * per_day);
            let mut run = Run::new(vec![Core::new([0u8; 32], Params::default(), Ledger::default())], None);
            let fs = Feed { tape: tape.clone(), cache: cache.clone(), runs: rs.clone(), lo, hi: u64::MAX }.run(&mut |t| { run.tx(t); for o in run.outs.iter_mut() { for x in o.drain(..) { if let Out::Cand { mint, .. } = x { run.cores[0].open(&mint); } } } });
            let c = &mut run.cores[0];
            c.led.advance(newest);
            c.led.prune(newest);
            let s = c.led.to_json(now_ns());
            let tmp = format!("{outp}.new");
            std::fs::write(&tmp, &s).expect("write");
            std::fs::rename(&tmp, &outp).expect("rename");
            // read back: the file must load
            let back = Ledger::from_json(&std::fs::read(&outp).unwrap()).expect("the written file loads");
            let lo7 = newest.saturating_sub(arbx::dumpled::LOOK_BACK);
            let in7: usize = back.iter().map(|(_, v)| v.iter().filter(|e| e.slot >= lo7).count()).sum();
            log(format!("seed DONE: {outp} | newest slot {newest} | feed {fs:?} | txs {} rows {} creates {} (mayhem {}) | events seen {} | in the file: {} wallets, {} events of the last 7 days ({} bounced), {} good wallets now | pending (unresolved, not in the file) {} | overflow wallets {} events {} | chain breaks {} not from the initial curve {} | {} bytes",
                run.n_tx, run.n_rows, run.n_creates, run.n_mayhem, c.n.events, back.wallets(), in7, back.iter().map(|(_, v)| v.iter().filter(|e| e.slot >= lo7 && e.fl & O0 != 0).count()).sum::<usize>(), back.n_good(newest + 2),
                c.led.pend.len(), c.led.st.ovf_wallets, c.led.st.ovf_events, c.n.breaks, c.n.init_bad, s.len()));
        }
        "replay" => {
            let cache = arg(&a, "--cache").expect("--cache DIR");
            let outd = arg(&a, "--out").expect("--out DIR");
            std::fs::create_dir_all(&outd).expect("out dir");
            let rs = runs_of(&a, &tape);
            let (lo, hi, ev_from) = (argn(&a, "--lo", 0), argn(&a, "--hi", u64::MAX), argn(&a, "--events-from", 0));
            let arms: Vec<String> = arg(&a, "--arms").unwrap_or_else(|| "wide,core".into()).split(',').map(|s| s.trim().to_string()).collect();
            let bots = arg(&a, "--bots").map(|p| Bots::load(&p));
            let pre = arg(&a, "--preload");
            let cores: Vec<Core> = arms.iter().map(|n| {
                let p = match n.as_str() { "wide" => Params::default(), "core" => Params::core(), x => panic!("--arms: {x} (wide | core)") };
                let mut l = match &pre { Some(f) => Ledger::from_json(&std::fs::read(f).expect("preload")).expect("preload"), None => Ledger::default() };
                l.log = Some(Vec::new());
                Core::new([0u8; 32], p, l)
            }).collect();
            log(format!("replay: runs {} .. {} ({}), slots {lo}..{hi}, arms {arms:?}, bots {}", rs.first().cloned().unwrap_or_default(), rs.last().cloned().unwrap_or_default(), rs.len(), bots.as_ref().map_or(0, |b| b.set.len())));
            let mut run = Run::new(cores, bots);
            let mk = |n: &str, h: &str| { let mut f = std::io::BufWriter::new(std::fs::File::create(format!("{outd}/{n}")).unwrap()); writeln!(f, "{h}").unwrap(); f };
            let mut fw: Vec<_> = arms.iter().map(|n| mk(&format!("windows_{n}.csv"), "mint,wid,dec_slot,dec_idx,armed_slot,end_slot,why,states,last_on,papers,holder,pct,led_n,led_b,first,bots,read_slot,n_hold")).collect();
            let mut fp: Vec<_> = arms.iter().map(|n| mk(&format!("papers_{n}.csv"), "mint,wid,slot,idx,seller,drop,sold_pct,vpre,vpost,seller_is_holder,holder,seller_n,seller_b,open_slot,st1,st2,lag2,nth,single,cum_drop,sell_drop,sells2,sellers2,sold2")).collect();
            let mut fs_: Vec<_> = arms.iter().map(|n| mk(&format!("states_{n}.csv"), "mint,wid,slot,idx,holder,pct,led_n,led_b,first,bots")).collect();
            let mut fe = mk("events.csv", "mint,seller,slot,idx,drop,va,vend,bounced,glued,f3,o3,one,b32,hold");
            // an open window's first state (for the windows file)
            let mut first: Vec<FxHashMap<Pk, bn::State>> = arms.iter().map(|_| FxHashMap::default()).collect();
            let mut last_log = 0u64;
            // --trace MINT,..: every tx of those mints and the token's state after it (stderr of the tool's log file trace.txt)
            let trace: FxHashSet<Pk> = arg(&a, "--trace").map(|s| s.split(',').filter_map(pk_of).collect()).unwrap_or_default();
            let mut ft = mk("trace.txt", "# mint slot idx | rows | detector followed | core state after the tx");
            // --probe FILE (lines mint,slot,idx): what the replay knows of that tx's token right BEFORE the tx (probe.csv)
            let probe: FxHashSet<(Pk, u64, u32)> = arg(&a, "--probe").map(|f| std::fs::read_to_string(f).expect("probe file").lines().filter_map(|l| { let v: Vec<&str> = l.split(',').collect(); Some((pk_of(v.first()?)?, v.get(1)?.parse().ok()?, v.get(2)?.parse().ok()?)) }).collect()).unwrap_or_default();
            if !probe.is_empty() { run.fate = Some(FxHashMap::default()); }
            let mut fq = mk("probe.csv", "mint,slot,idx,fate,followed,tracked,full,rows,tx_drop,dtok_pos,last_row_drop,full_after");
            let mut pq: Vec<(Pk, String)> = Vec::new();
            let feed = Feed { tape: tape.clone(), cache: cache.clone(), runs: rs.clone(), lo, hi };
            let fst = feed.run(&mut |t| {
                if !probe.is_empty() {
                    let mut seen: Vec<Pk> = Vec::new();
                    for r in &t.rows { if !seen.contains(&r.mint) && probe.contains(&(r.mint, t.slot, t.idx)) { seen.push(r.mint);
                        let rows: Vec<&tp::CRow> = t.rows.iter().filter(|x| x.mint == r.mint).collect();
                        let (r0, re) = (rows[0], rows[rows.len() - 1]);
                        let pre = |x: &tp::CRow| if x.buy { ((x.vsol as f64 - x.sol as f64), (x.vtok as f64 + x.tok as f64)) } else { ((x.vsol as f64 + x.sol as f64), (x.vtok as f64 - x.tok as f64)) };
                        let (v0, t0_) = pre(r0); let (v1, t1) = pre(re);
                        let drop = 1.0 - (re.vsol as f64 / re.vtok as f64) / (v0 / t0_);
                        let ldrop = 1.0 - (re.vsol as f64 / re.vtok as f64) / (v1 / t1);
                        pq.push((r.mint, format!("{},{},{},{},{},{},{},{},{drop},{},{ldrop}", b58(&r.mint), t.slot, t.idx, run.fate.as_ref().and_then(|f| f.get(&r.mint)).copied().unwrap_or(0), run.det.followed(&r.mint) as u8,
                            run.cores[0].tracked(&r.mint) as u8, run.cores[0].full(&r.mint).map_or(-1, |x| x as i32), rows.len(), (re.vtok as f64 > t0_) as u8))); } }
                }
                run.tx(t);
                for (m, l) in pq.drain(..) { writeln!(fq, "{l},{}", run.cores[0].full(&m).map_or(-1, |x| x as i32)).unwrap(); }
                if !trace.is_empty() {
                    for c in &t.creates { if trace.contains(&c.mint) { writeln!(ft, "{} {} {} | CREATE mayhem {} | followed {}", b58(&c.mint), t.slot, t.idx, t.mayhem, run.det.followed(&c.mint)).unwrap(); } }
                    let mut seen: Vec<Pk> = Vec::new();
                    for r in &t.rows { if trace.contains(&r.mint) && !seen.contains(&r.mint) { seen.push(r.mint);
                        let rs: Vec<String> = t.rows.iter().filter(|x| x.mint == r.mint).map(|x| format!("{}{}:{:.4}%:v{}:t{}", if x.buy { "B" } else { "S" }, &b58(&x.user)[..8], x.tok as f64 / 1e13, x.vsol, x.vtok)).collect();
                        writeln!(ft, "{} {} {} | {} | followed {} | {}", b58(&r.mint), t.slot, t.idx, rs.join(" "), run.det.followed(&r.mint), run.cores[0].dbg(&r.mint).unwrap_or_else(|| "NOT TRACKED".into())).unwrap(); } }
                }
                for k in 0..run.cores.len() {
                    if run.outs[k].is_empty() { continue; }
                    let outs: Vec<Out> = run.outs[k].drain(..).collect();
                    for x in outs {
                        match x {
                            Out::Cand { mint, st } => {
                                if let Some(w) = run.cores[k].open(&mint) {
                                    first[k].insert(mint, st);
                                    let (n, b) = st.st.counts();
                                    writeln!(fs_[k], "{},{},{},{},{},{},{n},{b},{},{}", b58(&mint), w.id, st.slot, st.idx, b58(&st.holder), st.pct, st.first, st.bots.map_or(-1, |x| x as i64)).unwrap();
                                }
                            }
                            Out::Stay { mint, id, st, .. } => {
                                let (n, b) = st.st.counts();
                                writeln!(fs_[k], "{},{id},{},{},{},{},{n},{b},{},{}", b58(&mint), st.slot, st.idx, b58(&st.holder), st.pct, st.first, st.bots.map_or(-1, |x| x as i64)).unwrap();
                            }
                            Out::End { mint, win, why, slot } => {
                                let st = first[k].remove(&mint);
                                let (n, b) = st.map_or((0, 0), |s| s.st.counts());
                                writeln!(fw[k], "{},{},{},{},{},{slot},{why},{},{},{},{},{},{n},{b},{},{},{},{}", b58(&mint), win.id, win.open_slot, win.open_idx, win.armed_slot, win.states, win.last_on, win.papers,
                                    st.map_or(String::new(), |s| b58(&s.holder)), st.map_or(0.0, |s| s.pct), st.map_or(0, |s| s.first), st.and_then(|s| s.bots).map_or(-1, |x| x as i64), st.map_or(0, |s| s.read_slot), st.map_or(0, |s| s.n_hold)).unwrap();
                            }
                            Out::Paper(p) => {
                                writeln!(fp[k], "{},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{}", b58(&p.mint), p.w, p.slot, p.idx, b58(&p.seller), p.drop, p.sold_pct, p.vpre, p.vpost, p.seller_is_holder as u8, b58(&p.holder),
                                    p.seller_n, p.seller_b, p.open_slot, p.st1, p.st2.map_or(-1, |x| x as i64), p.lag2 as u8, p.nth, p.single as u8, p.cum_drop, p.behind.sell_drop, p.behind.sells2, p.behind.sellers2, p.behind.sold2).unwrap();
                            }
                        }
                    }
                }
                // the first core's resolved events
                if let Some(l) = run.cores[0].led.log.as_mut() {
                    for (p, fl, b32) in l.drain(..) {
                        if p.d.slot < ev_from { continue; }
                        let drop = 1.0 - (p.d.va as f64 / p.d.ta as f64) / p.d.pb;
                        writeln!(fe, "{},{},{},{},{drop},{},{},{},{},{},{},{},{b32},{}", b58(&p.d.mint), b58(&p.d.seller), p.d.slot, p.d.idx, p.d.va, p.vend, fl & 1, (fl >> 1) & 1, (fl >> 2) & 1, (fl >> 3) & 1, (fl >> 4) & 1, p.d.hold).unwrap();
                    }
                }
                for c in run.cores.iter_mut().skip(1) { if let Some(l) = c.led.log.as_mut() { l.clear(); } }
                if run.clock >= last_log + 100_000 { last_log = run.clock; log(format!("replay: slot {} txs {} tokens {} followed {} events {} windows {:?}", run.clock, run.n_tx, run.cores[0].tokens(), run.det.tokens(), run.cores[0].n.events, run.cores.iter().map(|c| c.n.windows).collect::<Vec<_>>())); }
            });
            // the windows still open at the end
            for k in 0..run.cores.len() {
                let mut o = Vec::new();
                run.cores[k].end_all("replay_end", &mut o);
                for x in o { if let Out::End { mint, win, why, slot } = x {
                    let st = first[k].remove(&mint);
                    let (n, b) = st.map_or((0, 0), |s| s.st.counts());
                    writeln!(fw[k], "{},{},{},{},{},{slot},{why},{},{},{},{},{},{n},{b},{},{},{},{}", b58(&mint), win.id, win.open_slot, win.open_idx, win.armed_slot, win.states, win.last_on, win.papers,
                        st.map_or(String::new(), |s| b58(&s.holder)), st.map_or(0.0, |s| s.pct), st.map_or(0, |s| s.first), st.and_then(|s| s.bots).map_or(-1, |x| x as i64), st.map_or(0, |s| s.read_slot), st.map_or(0, |s| s.n_hold)).unwrap();
                } }
            }
            for f in fw.iter_mut().chain(fp.iter_mut()).chain(fs_.iter_mut()) { f.flush().unwrap(); }
            fe.flush().unwrap(); ft.flush().unwrap(); fq.flush().unwrap();
            std::fs::write(format!("{outd}/ledger_end.json"), run.cores[0].led.to_json(0)).unwrap();
            let stats = serde_json::json!({"feed": format!("{fst:?}"), "txs": run.n_tx, "rows": run.n_rows, "creates": run.n_creates, "mayhem_creates": run.n_mayhem, "gone": run.n_gone,
                "detector": {"creates": run.det.st.creates, "mayhem": run.det.st.mayhem, "trades": run.det.st.trades, "no_hist": run.det.st.no_hist, "excluded": run.det.st.excluded, "retired": run.det.st.retired},
                "arms": arms.iter().zip(run.cores.iter()).map(|(n, c)| serde_json::json!({"arm": n, "params": format!("{:?}", c.p), "counts": format!("{:?}", c.n), "ledger": format!("{:?}", c.led.st), "wallets": c.led.wallets(),
                    "events_kept": c.led.events(), "good_now": c.led.n_good(run.clock)})).collect::<Vec<_>>(), "seconds": t0.elapsed().as_secs_f64()});
            std::fs::write(format!("{outd}/stats.json"), serde_json::to_string_pretty(&stats).unwrap()).unwrap();
            log(format!("replay DONE: {stats}"));
        }
        "slice" => {
            let cache = arg(&a, "--cache").expect("--cache DIR");
            let outp = arg(&a, "--out").expect("--out FILE");
            let mints: FxHashSet<Pk> = arg(&a, "--mints").expect("--mints A,B").split(',').filter_map(pk_of).collect();
            let rs = runs_of(&a, &tape);
            let mut out: Vec<serde_json::Value> = Vec::new();
            let fst = Feed { tape: tape.clone(), cache, runs: rs, lo: argn(&a, "--lo", 0), hi: argn(&a, "--hi", u64::MAX) }.run(&mut |t| {
                if !(t.creates.iter().any(|c| mints.contains(&c.mint)) || t.rows.iter().any(|r| mints.contains(&r.mint))) { return; }
                out.push(serde_json::json!({"s": t.slot, "i": t.idx, "mh": t.mayhem as u8, "p": b58(&t.payer),
                    "c": t.creates.iter().filter(|c| mints.contains(&c.mint)).map(|c| serde_json::json!([b58(&c.mint), b58(&c.creator), b58(&c.user)])).collect::<Vec<_>>(),
                    "r": t.rows.iter().filter(|r| mints.contains(&r.mint)).map(|r| serde_json::json!([b58(&r.mint), b58(&r.user), r.buy as u8, r.sol, r.tok, r.vsol, r.vtok])).collect::<Vec<_>>()}));
            });
            std::fs::write(&outp, serde_json::to_string(&out).unwrap()).unwrap();
            log(format!("slice DONE: {} txs of {} mints -> {outp} ({fst:?})", out.len(), mints.len()));
        }
        // part 4: the "behind" tag of real fills, recomputed from the tape: --points FILE (lines mint,slot,idx = our buy's block position)
        "behind" => {
            let cache = arg(&a, "--cache").expect("--cache DIR");
            let outp = arg(&a, "--out").expect("--out FILE");
            let pts: FxHashSet<(Pk, u64, u32)> = std::fs::read_to_string(arg(&a, "--points").expect("--points FILE")).expect("points file").lines().filter_map(|l| { let v: Vec<&str> = l.split(',').collect(); Some((pk_of(v.first()?)?, v.get(1)?.parse().ok()?, v.get(2)?.parse().ok()?)) }).collect();
            let rs = runs_of(&a, &tape);
            let mut book = arbx::behind::Book::default();
            let mut f = std::io::BufWriter::new(std::fs::File::create(&outp).unwrap());
            writeln!(f, "mint,slot,idx,buyer,sell_drop,sells2,sellers2,sold2,cum_drop").unwrap();
            let mut n = 0usize;
            let fst = Feed { tape: tape.clone(), cache, runs: rs, lo: argn(&a, "--lo", 0), hi: argn(&a, "--hi", u64::MAX) }.run(&mut |t| {
                for r in &t.rows {
                    let (v0, t0_) = if r.buy { (r.vsol.saturating_sub(r.sol), r.vtok.saturating_add(r.tok)) } else { (r.vsol.saturating_add(r.sol), r.vtok.saturating_sub(r.tok)) };
                    if t0_ == 0 || r.vtok == 0 { continue; }
                    // a point: the tag BEFORE this tx goes into the ring (the engine reads it at the fill, before the fill's own tx is fed)
                    if r.buy && pts.contains(&(r.mint, t.slot, t.idx)) {
                        let g = book.tag(&r.mint, t.slot, t.idx, v0 as f64 / t0_ as f64, &r.user).unwrap_or_default();
                        writeln!(f, "{},{},{},{},{},{},{},{},{}", b58(&r.mint), t.slot, t.idx, b58(&r.user), g.sell_drop, g.sells2, g.sellers2, g.sold2, g.cum_drop).unwrap();
                        n += 1;
                    }
                }
                for r in &t.rows {
                    let (v0, t0_) = if r.buy { (r.vsol.saturating_sub(r.sol), r.vtok.saturating_add(r.tok)) } else { (r.vsol.saturating_add(r.sol), r.vtok.saturating_sub(r.tok)) };
                    if t0_ == 0 || r.vtok == 0 { continue; }
                    book.push(&r.mint, arbx::behind::Tr { slot: t.slot, idx: t.idx, user: r.user, buy: r.buy, sol: r.sol, p0: v0 as f64 / t0_ as f64, p1: r.vsol as f64 / r.vtok as f64 });
                }
                book.sweep(t.slot);
            });
            f.flush().unwrap();
            log(format!("behind DONE: {n} of {} points tagged -> {outp} ({fst:?})", pts.len()));
        }
        _ => { eprintln!("usage: bn1_replay extract | seed | replay | slice | behind (see the head of src/bin/bn1_replay.rs)"); std::process::exit(2); }
    }
}
