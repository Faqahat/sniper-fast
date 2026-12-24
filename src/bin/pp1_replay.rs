// =====================================================================================================================
// dip95: THE POOL ARM ON THE RECORDED TAPE. Every tape tx goes through the engine's own decoder and the engine's own core (src/pool.rs):
// the decisions come out as the engine would make them, one row per candidate slot, for the comparison with the study's tables
// (ops/pp1/compare_pp1.py). Also: the pool state against the chain's own numbers at every trade.
//   pp1_replay --tape RUN_DIR --model pp1_model.json --list pp1_list.json --out DUMP.bin [--files N] [--threads 4] [--windows W.jsonl]
//              [--trades T.bin]           every trade of the followed pools with the pool after it (ops/pp1/stop_check.py)
//              [--paper paper_model.json]   the windows and the pools' trades through the engine's COMMON PAPER (src/paper_online.rs, arm "pp1")
// Offline: reads the tape (never writes it), no network. Build without the `offline-sim` feature.
// =====================================================================================================================
use arbx::pool::{Core, Dec, Keys, List, Model, Runs, Trade};
use arbx::tape95::{files, scan, Row, St};
use arbx::tx::{b58, pk};
use std::io::Write;
use std::sync::{mpsc, Arc, Mutex};
use std::time::Instant;

const OURS: [&str; 3] = ["8dhWiET8JZY57gnUNcpfdQJGHHRxvtKteTP2LJR2VCEA", "EPykqBmDben82cergeTnyhu78ernNeoJ3nhFFRnQYK4x", "G27GWaRgSQ8z2VbHDyPxCNaoM4zdXCnJGEC9vV9vc1Pn"];

/// this thread's CPU time: the work itself, not the waits of a shared, loaded machine
fn cpu_ns() -> u64 { let mut t = libc::timespec { tv_sec: 0, tv_nsec: 0 }; unsafe { libc::clock_gettime(libc::CLOCK_THREAD_CPUTIME_ID, &mut t) }; t.tv_sec as u64 * 1_000_000_000 + t.tv_nsec as u64 }

fn main() -> anyhow::Result<()> {
    let av: Vec<String> = std::env::args().collect();
    let arg = |k: &str| av.iter().position(|x| x == k).and_then(|i| av.get(i + 1)).cloned();
    let need = |k: &str| arg(k).ok_or_else(|| anyhow::anyhow!("{k} is missing"));
    let (tape, outp) = (need("--tape")?, need("--out")?);
    let model = Model::from_bytes(&std::fs::read(need("--model")?)?, None).map_err(|e| anyhow::anyhow!("model: {e}"))?;
    let list = List::from_bytes(&std::fs::read(need("--list")?)?).map_err(|e| anyhow::anyhow!("list: {e}"))?;
    let nth: usize = arg("--threads").and_then(|x| x.parse().ok()).unwrap_or(4);
    let max_win: u64 = arg("--split").and_then(|x| x.parse().ok()).unwrap_or(6);
    let mut fl = files(std::path::Path::new(&tape));
    if let Some(n) = arg("--files").and_then(|x| x.parse::<usize>().ok()) { fl.truncate(n); }
    println!("model {} {} ({} trees, {} self-test rows, thr {:e}) | list {} of {} ({} + {} wallets, {} experts) | {} files", model.name, &model.sha256[..16], model.trees(), model.rows, model.thr,
        &list.sha256[..16], list.run, list.main.len(), list.b.len(), list.experts.len(), fl.len());
    // the files parsed by `nth` threads, taken in order (at most nth + 2 waiting)
    let next = Arc::new(Mutex::new(0usize));
    let fl = Arc::new(fl);
    let mut rxs = Vec::new();
    let mut txs = Vec::new();
    for _ in 0..fl.len() { let (t, r) = mpsc::sync_channel::<(Vec<Row>, St)>(1); txs.push(Mutex::new(Some(t))); rxs.push(r); }
    let txs = Arc::new(txs);
    let done = Arc::new((Mutex::new(0usize), std::sync::Condvar::new()));
    for _ in 0..nth {
        let (next, fl, txs, done) = (next.clone(), fl.clone(), txs.clone(), done.clone());
        std::thread::spawn(move || loop {
            let i = { let mut n = next.lock().unwrap(); let i = *n; *n += 1; i };
            if i >= fl.len() { return; }
            { let mut d = done.0.lock().unwrap(); while i >= *d + nth + 2 { d = done.1.wait(d).unwrap(); } }
            let r = scan(&fl[i]);
            let t = txs[i].lock().unwrap().take().unwrap();
            let _ = t.send(r);
        });
    }
    let mut core = Core::new(Keys { ours: OURS.iter().map(|s| arbx::pool::id(&pk(s))).collect(), ..Default::default() });
    core.keep_trades = true;
    let mut runs = Runs::default();
    let mut out = std::io::BufWriter::new(std::fs::File::create(&outp)?);
    let mut wins = match arg("--windows") { Some(p) => Some(std::io::BufWriter::new(std::fs::File::create(p)?)), None => None };
    let mut trd = match arg("--trades") { Some(p) => Some(std::io::BufWriter::new(std::fs::File::create(p)?)), None => None };
    let (mut st, mut cur, mut n_win, mut n_on) = (St::default(), 0u64, 0u64, 0u64);
    let mut ex = Exact::default();
    // work per tx and per slot end, ns
    let (mut h_tx, mut h_slot): (Vec<u32>, Vec<u32>) = (Vec::new(), Vec::new());
    // listed tries by what they ran: PumpSwap itself, another program; for the coverage of a PumpSwap-only subscription
    let mut cov: Cov = Cov::default();
    let t0 = Instant::now();
    let mut pap = match arg("--paper") { Some(p) => Some(Pap::new(&p, max_win - 1)?), None => None };
    let mut dec: Vec<Dec> = Vec::new();
    let mut w_rows = 0u64;
    let mut end = |core: &mut Core, runs: &mut Runs, to: u64, ex: &mut Exact, h_slot: &mut Vec<u32>, pap: &mut Option<Pap>| -> anyhow::Result<()> {
        if core.closed == 0 { dec.clear(); core.close_to(to, &list, Some(&model), &mut dec); return Ok(()); }
        while core.closed < to {
            dec.clear();
            let t = cpu_ns();
            let s = core.closed + 1;
            core.close_to(s, &list, Some(&model), &mut dec);
            let done = runs.slot(s + 2, &dec, max_win);
            if !dec.is_empty() { h_slot.push((cpu_ns() - t).min(u32::MAX as u64) as u32); }
            for d in &dec {
                w_rows += 1;
                if d.on { n_on += 1; }
                out.write_all(&arbx::pool::id(&core.pools[d.pool as usize].mint).to_le_bytes())?;
                out.write_all(&d.slot.to_le_bytes())?; out.write_all(&d.score.to_le_bytes())?; out.write_all(&d.sum5.to_le_bytes())?; out.write_all(&(d.on as u64).to_le_bytes())?;
                for v in d.x { out.write_all(&v.to_le_bytes())?; }
            }
            for r in done {
                n_win += 1;
                if let Some(q) = pap.as_mut() { q.window(&b58(&core.pools[r.pool as usize].mint), r.lo, r.hi); }
                if let Some(w) = wins.as_mut() { let p = &core.pools[r.pool as usize]; writeln!(w, "{}", serde_json::json!({"mint": b58(&p.mint), "pool": b58(&p.pool), "lo": r.lo, "hi": r.hi, "part": r.part, "score": r.score, "best": r.best, "sum5": r.sum5}))?; }
            }
            if let Some(q) = pap.as_mut() { q.slot(core, s); }
            if let Some(f) = trd.as_mut() {
                for (s, i, _, p, t) in &core.out_trades {
                    let a = t.after();
                    f.write_all(&arbx::pool::id(&core.pools[*p as usize].mint).to_le_bytes())?; f.write_all(&s.to_le_bytes())?; f.write_all(&(*i as u64 * 2 + t.buy as u64).to_le_bytes())?;
                    f.write_all(&a.base.to_le_bytes())?; f.write_all(&(a.quote + a.vq).to_le_bytes())?; f.write_all(&(a.fee_bps()).to_le_bytes())?;
                }
            }
            for (_, _, _, p, t) in core.out_trades.drain(..) { ex.trade(p, &t); }
        }
        Ok(())
    };
    for (i, rx) in rxs.iter().enumerate() {
        let (rows, s) = rx.recv()?;
        { let mut d = done.0.lock().unwrap(); *d = i + 1; done.1.notify_all(); }
        st.files += 1; st.lines += s.lines; st.bad += s.bad;
        for r in rows {
            if r.tx.slot > cur { if cur != 0 { end(&mut core, &mut runs, r.tx.slot - 1, &mut ex, &mut h_slot, &mut pap)?; } cur = r.tx.slot; }
            for m in &r.launches { core.on_launch(m); }
            for m in &r.curve { core.on_curve(m, 1); }
            cov.note(&r, &core, &list);
            let t = cpu_ns();
            core.on_tx(r.tx, &list);
            if st.lines % 8 == 0 { h_tx.push((cpu_ns() - t).min(u32::MAX as u64) as u32); }
        }
        if i % 20 == 0 { eprintln!("  file {i} slot {cur} pools {} cands {} on {} | {:.0} s", core.pools.len(), core.n.cands, core.n.on, t0.elapsed().as_secs_f64()); }
    }
    end(&mut core, &mut runs, cur + 6, &mut ex, &mut h_slot, &mut pap)?;
    n_win += runs.finish().len() as u64;
    out.flush()?;
    if let Some(w) = wins.as_mut() { w.flush()?; }
    if let Some(f) = trd.as_mut() { f.flush()?; }
    let q = |v: &mut Vec<u32>, p: f64| -> f64 { if v.is_empty() { return 0.0; } v.sort_unstable(); v[((v.len() - 1) as f64 * p) as usize] as f64 / 1e3 };
    let mem = std::fs::read_to_string("/proc/self/status").ok().and_then(|s| s.lines().find(|l| l.starts_with("VmHWM")).map(|l| l.split_whitespace().nth(1).unwrap_or("0").to_string())).unwrap_or_default();
    println!("files {} lines {} bad {} | launches {} pools {} | {:?}", st.files, st.lines, st.bad, core.n_launches(), core.pools.len(), core.n);
    println!("rows {w_rows} on {n_on} windows {n_win} | CPU time per tx us p50 {:.2} p99 {:.2} max {:.0} | per slot end (with candidates) us p50 {:.1} p99 {:.1} max {:.0} | {:.0} s, peak {} kB", q(&mut h_tx, 0.5), q(&mut h_tx, 0.99), q(&mut h_tx, 1.0),
        q(&mut h_slot, 0.5), q(&mut h_slot, 0.99), q(&mut h_slot, 1.0), t0.elapsed().as_secs_f64(), mem);
    ex.print();
    cov.print();
    if let Some(q) = pap.as_mut() { q.print(); }
    Ok(())
}

/// the engine's common paper on the tape: what ps70_paper's thread does with the arm's messages (one per tx; the windows' records), twice:
/// with the arm's own budgets (a run stops at 100 expected fills / 0.60 / 0.50 SOL) and without them
struct Pap { on: [arbx::paper_online::Online; 2], model: arbx::paper_model::Model, exit: u64, n: [(u64, f64, f64, f64, f64); 2] }
impl Pap {
    fn new(f: &str, exit: u64) -> anyhow::Result<Pap> {
        let on = [false, true].map(|no_budgets| arbx::paper_online::Online::new(arbx::paper_online::OnlineCfg { synth_clock: true, no_budgets, ..Default::default() }));
        Ok(Pap { on, model: arbx::paper_model::Model::load(f).map_err(|e| anyhow::anyhow!("paper model: {e}"))?, exit, n: Default::default() })
    }
    fn window(&mut self, mint: &str, lo: u64, hi: u64) {
        let v = serde_json::json!({"ev": "pp1_window_end", "mint": mint, "mode": "log", "w": null, "lo": lo, "hi": hi, "k": 10, "size": 490_000_000u64, "drop": 0.12, "exit": self.exit});
        for o in &mut self.on { o.on_rec(&v); }
    }
    fn slot(&mut self, core: &Core, s: u64) {
        let v = &core.out_trades;
        let mut i = 0;
        while i < v.len() {
            let mut j = i;
            let mut tr = Vec::new();
            while j < v.len() && (v[j].0, v[j].1) == (v[i].0, v[i].1) {
                let (p, t) = (&core.pools[v[j].3 as usize], &v[j].4);
                let st = t.after();
                tr.push(arbx::paper_online::FeedTrade { mint: b58(&p.mint), user: b58(&t.user), buy: t.buy, sol: t.q, tok: t.base, vs: st.quote.saturating_add(st.vq), vt: st.base });
                j += 1;
            }
            for o in &mut self.on { o.on_pool_trades(v[i].0, v[i].1 as u64, 0, &tr); }
            i = j;
        }
        for o in &mut self.on { o.on_slot(s); }
        if s % 16 == 0 { self.poll(false); }
    }
    fn poll(&mut self, all: bool) {
        for k in 0..2 {
            for x in self.on[k].poll(&self.model, all).into_iter().filter(|x| x.kind == "pp1") {
                let (n, Some(p)) = (&mut self.n[k], x.out.as_ref()) else { continue };
                n.0 += 1; n.1 += p.f; n.2 += p.e_net; n.3 += p.bill; n.4 += p.var;
            }
        }
    }
    fn print(&mut self) {
        self.poll(true);
        for (k, w) in ["with its budgets", "without budgets"].iter().enumerate() {
            let n = self.n[k];
            println!("common paper {} ({w}): {} windows, {:.1} expected fills, net {:+.4} SOL (+/- {:.4}), of it failed tries -{:.4} | exit {} slots, 0.49 SOL, 10 tries a slot, the CURVE's landing borrowed, fee 1.25 % a side", self.model.version, n.0, n.1, n.2 / 1e9, n.4.sqrt() / 1e9, n.3 / 1e9, self.exit);
        }
    }
}

/// the pool state against the chain: the state after a trade = the next trade's own "before" (vaults and virtual quote, to the unit), and
/// what the state says our own instruction would get = what the trader got
#[derive(Default)]
struct Exact { last: std::collections::HashMap<u32, arbx::gd::PoolSt>, n: u64, base: u64, quote: u64, vq: u64, buys: u64, buy_ok: u64, sells: u64, sell_ok: u64, worst: f64, sum: u64, gap: u64 }
impl Exact {
    fn trade(&mut self, p: u32, t: &Trade) {
        if let Some(l) = self.last.get(&p) {
            self.n += 1;
            if l.base == t.pool_base { self.base += 1; }
            if l.quote == t.pool_quote { self.quote += 1; }
            if l.vq as i64 == t.virt { self.vq += 1; }
            // what sets the price is real + virtual: the program itself moves ~1 % of some trades' size from one to the other
            let d = (l.quote as i128 + l.vq as i128 - t.pool_quote as i128 - t.virt as i128).abs();
            if d <= 2 { self.sum += 1; } else if l.base == t.pool_base { self.gap += 1; }
        }
        let b = t.before();
        if t.buy {
            // an exact-in buy: the whole debit in -> tokens out
            if let Some(out) = b.buy_out(t.q + ((t.q as u128 * b.fee_bps() as u128).div_ceil(10_000)) as u64) { self.buys += 1; let e = (out as f64 - t.base as f64).abs() / t.base.max(1) as f64; if e < 1e-6 { self.buy_ok += 1; } else { self.worst = self.worst.max(e.min(1.0)); } }
        } else if let Some(out) = b.sell_out(t.base) { self.sells += 1; let e = (out as f64 - t.user_quote as f64).abs() / t.user_quote.max(1) as f64; if e < 1e-6 { self.sell_ok += 1; } else { self.worst = self.worst.max(e.min(1.0)); } }
        self.last.insert(p, t.after());
    }
    fn print(&self) {
        let pc = |a: u64, b: u64| 100.0 * a as f64 / b.max(1) as f64;
        println!("pool state: {} trades after another one: base {:.4} % quote {:.4} % virtual {:.4} % equal to the unit; real + virtual (the price) within 2 lamports {:.4} %, off with the base intact {}", self.n, pc(self.base, self.n), pc(self.quote, self.n), pc(self.vq, self.n), pc(self.sum, self.n), self.gap);
        println!("pool maths: buys {} of {} ({:.3} %), sells {} of {} ({:.3} %) within 1e-6 of the trader's own fill", self.buy_ok, self.buys, pc(self.buy_ok, self.buys), self.sell_ok, self.sells, pc(self.sell_ok, self.sells));
    }
}
/// the listed wallets' tries on followed pools: did the tx run PumpSwap, or a program that is seen trading pools
#[derive(Default)]
struct Cov { listed: u64, pamm: u64, v: f64, v_pamm: f64, by: std::collections::HashMap<arbx::tx::Pk, (u64, f64)>, trades: std::collections::HashMap<arbx::tx::Pk, u64>, none: u64, v_none: f64 }
impl Cov {
    fn note(&mut self, r: &Row, core: &Core, list: &List) {
        let traded = r.tx.evs.iter().any(|(_, e)| arbx::pool::is_trade(e));
        if traded { if let Some(p) = r.prog { *self.trades.entry(p).or_default() += 1; } return; }
        let Some(q) = list.main.get(&arbx::pool::id(&r.tx.signer)) else { return };
        if !r.tx.keys.iter().any(|k| core.pool_of_mint(k).is_some()) { return; }
        self.listed += 1; self.v += q;
        if r.pamm { self.pamm += 1; self.v_pamm += q; } else if let Some(p) = r.prog { let e = self.by.entry(p).or_default(); e.0 += 1; e.1 += q; } else { self.none += 1; self.v_none += q; }
    }
    fn print(&self) {
        println!("listed tries {} (value {:.2}): ran PumpSwap {} ({:.1} % of the value), no program {} ({:.1} %)", self.listed, self.v, self.pamm, 100.0 * self.v_pamm / self.v, self.none, 100.0 * self.v_none / self.v);
        let mut v: Vec<_> = self.by.iter().collect();
        v.sort_by(|a, b| b.1 .1.total_cmp(&a.1 .1));
        let seen: f64 = v.iter().filter(|(p, _)| self.trades.get(*p).copied().unwrap_or(0) > 0).map(|(_, x)| x.1).sum();
        println!("  other programs: {:.1} % of the value; of it {:.1} points on programs that also traded a pool on this tape", 100.0 * v.iter().map(|x| x.1 .1).sum::<f64>() / self.v, 100.0 * seen / self.v);
        for (p, x) in v.iter().take(12) { println!("    {} tries {} value {:.1} % | pool trades by it {}", b58(p), x.0, 100.0 * x.1 / self.v, self.trades.get(*p).copied().unwrap_or(0)); }
    }
}
