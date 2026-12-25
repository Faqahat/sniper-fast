//! dip104 `sz1_replay`: THE SIZER'S LOG ON RECORDED DATA. For the REAL fills of T2 / RE-ARM / BOTH in the journals of the given runs it works out, with the
//! engine's own code (src/sizer.rs: the names, the instruction's numbers, the program's pick, the paper), what "sz1": "log" writes on a fill: the
//! two named holders and their bags at signing, what the instruction would have read at the landing, the cell, the size, the paper result. The holders'
//! balances come from the day's tape extract as the study took them (sniper-mc3fix-1226 src/forward.py: the sum of a wallet's trades up to the signing
//! state; our own wallet left out; standard-curve coins only), because a journal does not hold them. Then the plan's table (sniper-famcheck-1226
//! PLAN.md 4.2 / 4.3) is printed from those records: so we know the engine sees what the study saw. READ ONLY on journals, tapes and lists.
//!
//!   sz1_replay --run 144:JOURNAL ... --tape NAME:PREFIX ... --ledger NAME:FILE ... --out RECORDS.jsonl [--last RUN:SLOT] [--top 0.75,1.0]
//!   PREFIX.tr.bin / .keys.bin = a tape day's extract (72-byte rows); FILE = that day's paid-dumper list (ledger_build.py); --last: fills of RUN
//!   after SLOT are left out (where the plan's table ended)
use arbx::sizer::{self as sz, Ledger, Sizes};
use arbx::tx::Pk;
use rustc_hash::{FxHashMap, FxHashSet};
use serde_json::{json, Value};
use std::io::{BufRead, Read, Write};

const OURW: &str = "G27GWaRgSQ8z2VbHDyPxCNaoM4zdXCnJGEC9vV9vc1Pn";
const K_STD: f64 = 30e9 * 1.073e15;
fn pk(s: &str) -> Option<Pk> { bs58::decode(s).into_vec().ok()?.try_into().ok() }
fn b58(k: &Pk) -> String { bs58::encode(k).into_string() }

#[derive(Clone, Copy)]
struct Row { s: u32, i: u16, buy: bool, user: u32, tok: u64, vsol: u64, vtok: u64 }
/// one coin's trades of a tape day, in block order, and its transactions (first row, last row)
#[derive(Default)]
struct Coin { rows: Vec<(u8, Row)>, tx: Vec<(usize, usize)>, bad: bool }
impl Coin {
    fn finish(&mut self) {
        self.rows.sort_by_key(|r| (r.1.s, r.1.i, r.0));
        let mut a = 0;
        for k in 1..=self.rows.len() { if k == self.rows.len() || (self.rows[k].1.s, self.rows[k].1.i) != (self.rows[a].1.s, self.rows[a].1.i) { self.tx.push((a, k - 1)); a = k; } }
    }
    fn pos(&self, k: usize) -> (u32, u16) { let r = &self.rows[self.tx[k].1].1; (r.s, r.i) }
    /// the curve after transaction k
    fn after(&self, k: usize) -> (u64, u64) { let r = &self.rows[self.tx[k].1].1; (r.vsol, r.vtok) }
    /// the last transaction strictly before (`left`) / at or before the block position; -1: none
    fn idx_at(&self, s: u64, i: u64, left: bool) -> i64 { self.tx.partition_point(|t| { let r = &self.rows[t.1].1; let p = (r.s as u64, r.i as u64); if left { p < (s, i) } else { p <= (s, i) } }) as i64 - 1 }
    /// every wallet's tokens from the coin's trades of rows a..=b
    fn sums(&self, a: usize, b: usize) -> FxHashMap<u32, i128> { let mut m = FxHashMap::default(); for (_, r) in &self.rows[a..=b] { *m.entry(r.user).or_insert(0i128) += if r.buy { r.tok as i128 } else { -(r.tok as i128) }; } m }
}
struct Tape { name: String, keys: Vec<Pk>, kid: FxHashMap<Pk, u32>, coins: FxHashMap<u32, Coin>, s0: u32, s1: u32 }
fn load_tape(name: &str, pre: &str, want: &FxHashSet<Pk>) -> anyhow::Result<Tape> {
    let keys: Vec<Pk> = std::fs::read(format!("{pre}.keys.bin"))?.chunks_exact(32).map(|c| c.try_into().unwrap()).collect();
    let kid: FxHashMap<Pk, u32> = keys.iter().enumerate().map(|(i, k)| (*k, i as u32)).collect();
    let ids: FxHashSet<u32> = want.iter().filter_map(|m| kid.get(m).copied()).collect();
    let mut coins: FxHashMap<u32, Coin> = FxHashMap::default();
    let mut f = std::io::BufReader::with_capacity(1 << 22, std::fs::File::open(format!("{pre}.tr.bin"))?);
    let (mut b, mut s0, mut s1) = ([0u8; 72], u32::MAX, 0u32);
    let u4 = |b: &[u8], o: usize| u32::from_le_bytes(b[o..o + 4].try_into().unwrap());
    let u8_ = |b: &[u8], o: usize| u64::from_le_bytes(b[o..o + 8].try_into().unwrap());
    while f.read_exact(&mut b).is_ok() {
        let s = u4(&b, 0);
        s0 = s0.min(s); s1 = s1.max(s);
        let m = u4(&b, 8);
        if !ids.contains(&m) { continue; }
        let r = Row { s, i: u16::from_le_bytes([b[4], b[5]]), buy: b[7] & 1 != 0, user: u4(&b, 12), tok: u8_(&b, 28), vsol: u8_(&b, 36), vtok: u8_(&b, 44) };
        let c = coins.entry(m).or_default();
        // a coin off the standard curve is not judged (the study's tapes drop it)
        if (r.vsol as f64 * r.vtok as f64 / K_STD - 1.0).abs() > 1e-6 { c.bad = true; }
        c.rows.push((b[6], r));
    }
    for c in coins.values_mut() { c.finish(); }
    Ok(Tape { name: name.into(), keys, kid, coins, s0, s1 })
}

/// a fill of the journal, as the plan's table took it (plan/src/fills.py)
#[derive(Clone, Debug)]
struct Fl { run: u32, mint: String, w: u64, kind: String, sig: String, slot: u64, idx: u64, t: u64, sol_in: u64, tokens: u64, p_pre: f64, p_post: f64, p_sign: f64, lim: f64, pnl: Option<f64>, nbuys: usize, sell: Option<u64>,
    att: Option<(u64, u64, (u64, u64), f64)> }
fn journal(run: u32, path: &str) -> anyhow::Result<Vec<Fl>> {
    let f = std::io::BufReader::with_capacity(1 << 22, std::fs::File::open(path)?);
    let (mut fills, mut order): (FxHashMap<(String, u64), Fl>, Vec<(String, u64)>) = (FxHashMap::default(), Vec::new());
    let (mut rz, mut sells, mut atts): (FxHashMap<(String, u64), (Option<f64>, usize)>, FxHashMap<(String, u64), u64>, FxHashMap<String, (u64, u64, (u64, u64), f64)>) = Default::default();
    for l in f.split(b'\n') {
        let l = l?;
        let has = |p: &[u8]| memchr::memmem::find(&l, p).is_some();
        let (a, b, c, d) = (has(b"\"ev\":\"presend_live_fill\""), has(b"\"ev\":\"presend_live_realized\""), has(b"\"ev\":\"presend_live_sell_land\""), has(b"\"ev\":\"presend_attempt\""));
        if !(a || b || c || d) { continue; }
        let Ok(v) = serde_json::from_slice::<Value>(&l) else { continue };
        let k = (v["mint"].as_str().unwrap_or("").to_string(), v["w"].as_u64().unwrap_or(0));
        if a {
            if fills.contains_key(&k) { continue; }
            let kind = v["kind"].as_str().unwrap_or("t2").to_string();
            if !["t2", "rearm", "sr1"].contains(&kind.as_str()) { continue; }
            order.push(k.clone());
            fills.insert(k.clone(), Fl { run, mint: k.0, w: k.1, kind, sig: v["sig"].as_str().unwrap_or("").into(), slot: v["slot"].as_u64().unwrap_or(0), idx: v["idx"].as_u64().unwrap_or(0), t: v["t"].as_u64().unwrap_or(0), sol_in: v["sol_in"].as_u64().unwrap_or(0),
                tokens: v["tokens"].as_u64().unwrap_or(0), p_pre: v["p_entry_pre"].as_f64().unwrap_or(0.0), p_post: v["p_entry_post"].as_f64().unwrap_or(0.0), p_sign: v["p_sign"].as_f64().unwrap_or(0.0), lim: v["lim"].as_f64().unwrap_or(0.0), pnl: None, nbuys: 0, sell: None, att: None });
        } else if b { rz.insert(k, (v["pnl"].as_i64().map(|p| p as f64 / 1e9), v["buys"].as_array().map_or(0, |x| x.len()))); }
        else if c { if let Some(s) = v["sol"].as_u64() { sells.entry(k).or_insert(s); } }
        else if let (Some(sig), Some(vs), Some(vt)) = (v["sig"].as_str(), v["vsol"].as_u64(), v["vtok"].as_u64()) {
            let p = v["pos"].as_array().map(|p| (p[0].as_u64().unwrap_or(0), p[1].as_u64().unwrap_or(0))).unwrap_or((v["slot"].as_u64().unwrap_or(0), 0));
            atts.insert(sig.to_string(), (vs, vt, p, v["p"].as_f64().unwrap_or(0.0)));
        }
    }
    Ok(order.into_iter().map(|k| { let mut f = fills.remove(&k).unwrap(); if let Some(z) = rz.get(&k) { (f.pnl, f.nbuys) = *z; } f.sell = sells.get(&k).copied(); f.att = atts.get(&f.sig).copied(); f }).collect())
}

fn main() -> anyhow::Result<()> {
    let argv: Vec<String> = std::env::args().collect();
    let all = |k: &str| -> Vec<(String, String)> { argv.iter().enumerate().filter(|(_, x)| *x == k).filter_map(|(i, _)| argv.get(i + 1)).filter_map(|x| x.split_once(':')).map(|(a, b)| (a.to_string(), b.to_string())).collect() };
    let one = |k: &str| argv.iter().position(|x| x == k).and_then(|i| argv.get(i + 1)).cloned();
    let (runs, tapes, leds, last) = (all("--run"), all("--tape"), all("--ledger"), all("--last"));
    if runs.is_empty() || tapes.is_empty() { anyhow::bail!("usage: sz1_replay --run 144:JOURNAL ... --tape NAME:PREFIX ... --ledger NAME:FILE ... --out RECORDS.jsonl [--last RUN:SLOT] [--top 0.75,1.0]"); }
    let tops: Vec<f64> = one("--top").map_or(vec![0.75, 1.0], |s| s.split(',').filter_map(|x| x.parse().ok()).collect());
    let mut out = one("--out").map(|p| std::fs::File::create(p).map(std::io::BufWriter::new)).transpose()?;
    // ---- the fills
    let mut fl: Vec<Fl> = Vec::new();
    for (r, p) in &runs { let run: u32 = r.parse()?; let v = journal(run, p)?; println!("r{run}: {} real T2 / RE-ARM / BOTH fills in the journal ({} with a result, {} with a sale record)", v.len(), v.iter().filter(|f| f.pnl.is_some()).count(), v.iter().filter(|f| f.sell.is_some()).count()); fl.extend(v); }
    for (r, s) in &last { let (r, s): (u32, u64) = (r.parse()?, s.parse()?); let n = fl.len(); fl.retain(|f| !(f.run == r && f.slot > s)); println!("r{r}: {} fills after slot {s} left out (where the plan's table ended)", n - fl.len()); }
    let want: FxHashSet<Pk> = fl.iter().filter_map(|f| pk(&f.mint)).collect();
    // ---- the tapes and the lists
    let mut tp: Vec<Tape> = Vec::new();
    for (n, p) in &tapes { let t = load_tape(n, p, &want)?; println!("tape {n}: slots {}..{}, {} of the fills' coins on it ({} off the standard curve)", t.s0, t.s1, t.coins.len(), t.coins.values().filter(|c| c.bad).count()); tp.push(t); }
    let mut ld: FxHashMap<String, Ledger> = FxHashMap::default();
    for (n, p) in &leds { let l = Ledger::parse(&std::fs::read(p)?).map_err(|e| anyhow::anyhow!("{p}: {e}"))?; println!("list of {n}: {} paid dumpers of {} sellers, built from {}..{}", l.paid.len(), l.n_sellers, l.from.first().map_or("", |s| s), l.from.last().map_or("", |s| s)); ld.insert(n.clone(), l); }
    // our wallet of a run on a tape: the wallet of a fill's own transaction
    let mut ours: FxHashMap<(usize, u32), u32> = FxHashMap::default();
    let day_of = |slot: u64| tp.iter().position(|t| t.s0 as u64 + 50 <= slot && slot <= t.s1 as u64 - 3);
    for f in &fl {
        let (Some(d), Some(m)) = (day_of(f.slot), pk(&f.mint)) else { continue };
        if ours.contains_key(&(d, f.run)) { continue; }
        let Some(c) = tp[d].kid.get(&m).and_then(|i| tp[d].coins.get(i)).filter(|c| !c.bad) else { continue };
        let k = c.idx_at(f.slot, f.idx, false);
        if k >= 0 && c.pos(k as usize) == (f.slot as u32, f.idx as u16) { ours.insert((d, f.run), c.rows[c.tx[k as usize].1].1.user); }
    }
    // ---- every fill
    let sizes = |top: f64| Sizes([(top * 1e9).round() as u64, sz::MID, sz::LOW]);
    let base = sizes(0.49);
    // per name (top, paid) and run: [TOP, MIDDLE, LOW] -> (fills, wins, sum); the paper per top size: (plain, cautious) of the whole table
    let mut tab: FxHashMap<(usize, u32), [(u32, u32, f64); 3]> = FxHashMap::default();
    let mut paper: Vec<[[f64; 2]; 2]> = vec![[[0.0; 2]; 2]; tops.len()];
    let (mut why, mut real, mut n_ok, mut differ, mut pd_any): (FxHashMap<&str, u32>, f64, u32, [u32; 2], [(u32, f64); 2]) = (FxHashMap::default(), 0.0, 0, [0; 2], [(0, 0.0); 2]);
    // the same fills by THE INSTRUCTION'S OWN PICK: [name][TOP, MIDDLE, LOW, no name]
    let mut chain = [[(0u32, 0u32, 0.0f64); 4]; 2];
    for f in &fl {
        let mut no = |w: &'static str| { *why.entry(w).or_default() += 1; };
        // the plan's fill set
        let (Some(pnl), Some(sell)) = (f.pnl, f.sell) else { no("no result / no sale record in the journal"); continue };
        if f.nbuys != 1 { no("more than one buy in the position"); continue; }
        let Some((v, d)) = sz::depth_of_fill(f.sol_in, f.p_pre, f.p_post, f.lim).filter(|_| f.tokens > 0) else { no("no entry prices in the fill record"); continue };
        let Some(di) = day_of(f.slot) else { no("no tape covers its slot"); continue };
        let t = &tp[di];
        let Some(led) = ld.get(&t.name) else { no("no list for its tape day"); continue };
        let Some(c) = pk(&f.mint).and_then(|m| t.kid.get(&m)).and_then(|i| t.coins.get(i)).filter(|c| !c.bad && !c.tx.is_empty()) else { no("coin not on the tape (not a standard curve)"); continue };
        let n = c.tx.len() as i64;
        let e = c.idx_at(f.slot, f.idx, true);
        // the signing state on the tape: the curve the try's record names, near its position; else the price it was signed at
        let mut sg: Option<i64> = None;
        if let Some((vs, vt, p, _)) = f.att {
            let s0 = c.idx_at(p.0, p.1, false);
            let mut k = (s0 + 3).min(n - 1);
            while k >= (s0 - 40).max(0) { if c.after(k as usize) == (vs, vt) { sg = Some(k); break; } k -= 1; }
        }
        let psig = f.att.map(|a| a.3).filter(|p| *p > 0.0).unwrap_or(f.p_sign);
        if sg.is_none() && psig > 0.0 {
            let mut k = e.min(n - 1);
            while k >= (e - 400).max(0) { let (a, b) = c.after(k as usize); if (a as f64 / b as f64 / psig - 1.0).abs() < 2e-6 { sg = Some(k); break; } k -= 1; }
        }
        let Some(sg) = sg.filter(|s| e >= 0 && *s <= e) else { no("the signing state is not on the tape"); continue };
        let (sg, e) = (sg as usize, e as usize);
        // HIS BAG: every wallet's tokens from the coin's trades up to the signing state; ours left out; the 16 biggest
        let our = ours.get(&(di, f.run)).copied().or_else(|| pk(OURW).and_then(|k| t.kid.get(&k).copied()));
        let mut h: Vec<(u32, u64)> = c.sums(0, c.tx[sg].1).into_iter().filter(|x| Some(x.0) != our && x.1 > 0).map(|x| (x.0, x.1 as u64)).collect();
        h.sort_by(|a, b| b.1.cmp(&a.1).then(a.0.cmp(&b.0)));
        h.truncate(sz::TOP_N);
        let net = if c.tx[e].1 > c.tx[sg].1 { c.sums(c.tx[sg].1 + 1, c.tx[e].1) } else { FxHashMap::default() };
        let (vs, vt) = c.after(sg);
        let hk: Vec<(Pk, u64)> = h.iter().map(|x| (t.keys[x.0 as usize], x.1)).collect();
        let nm = sz::name(&hk, vs, vt, Some(led), sz::PUSH);
        let held = |i: usize| (h[i].1 as i128 + net.get(&h[i].0).copied().unwrap_or(0)).max(0) as u64;
        // a paid dumper among them who sold (any of them: the study's first flag)
        let any = (0..h.len()).any(|i| led.is_paid(&hk[i].0) && sz::push_sol(vs, vt, h[i].1) >= sz::PUSH && held(i) as f64 / h[i].1.max(1) as f64 <= sz::LEFT);
        // THE INSTRUCTION'S NUMBERS as a sending build would write them at signing, and its pick at the landing
        let (svs, svt) = f.att.map_or((vs, vt), |a| (a.0, a.1));
        let vl = sz::vl_of(f.lim, svs, svt);
        let vsol_now = (v * 1e9).round() as u64;
        let mut rec = json!({"ev": "sz1_fill", "run": f.run, "w": f.w, "mint": f.mint, "kind": f.kind, "slot": f.slot, "idx": f.idx, "t": f.t, "tape": t.name, "sol_in": f.sol_in, "pnl": pnl, "v": v, "D": d, "vl": vl, "vsol": vsol_now, "holders": h.len(), "pd_n": nm.pd_n, "pd_sold": any});
        real += pnl; n_ok += 1;
        pd_any[any as usize].0 += 1; pd_any[any as usize].1 += pnl;
        for (w, (key, who)) in [("top", nm.top), ("paid", nm.paid)].into_iter().enumerate() {
            // (no paid dumper among the 16: the study's flag is "not sold"; the engine sends such a try as today, cell NONE)
            let (sold, pair_ix) = match who {
                Some(i) => {
                    let left = held(i) as f64 / h[i].1.max(1) as f64;
                    let sold = left <= sz::LEFT;
                    let a = sz::args(h[i].1, vl, &base, sz::min_outs(vl, svs, svt, &base, sz::FEE));
                    let pick = a.map(|a| sz::pick(&a, held(i), vsol_now));
                    rec[key] = json!({"wallet": b58(&hk[i].0), "bag": h[i].1, "held": held(i), "left": left, "sold": sold, "c": pick.map(|p| p.0), "cell": pick.map(|p| sz::CELLS[p.1.min(2) as usize])});
                    (sold, pick.map(|p| p.1))
                }
                None => (false, None),
            };
            let plan = sz::cell_of(sold, d);
            rec[format!("cell_plan_{key}")] = sz::CELLS[plan as usize].into();
            if who.is_some() { differ[w] += (pair_ix != Some(plan)) as u32; }
            { let x = &mut chain[w][pair_ix.map_or(3, |p| p.min(2) as usize)]; x.0 += 1; x.1 += (pnl > 0.0) as u32; x.2 += pnl; }
            let x = &mut tab.entry((w, f.run)).or_insert([(0, 0, 0.0); 3])[plan as usize];
            x.0 += 1; x.1 += (pnl > 0.0) as u32; x.2 += pnl;
            // the paper at the table's size
            let fill = sz::Fill { s: f.sol_in as f64 / 1e9, tok: f.tokens as f64, v, sell: sell as f64 / 1e9, pnl };
            for (ti, top) in tops.iter().enumerate() { let p = sz::pnl_at(&fill, sizes(*top).0[plan as usize] as f64 / 1e9); paper[ti][w][0] += p.0; paper[ti][w][1] += p.1; if w == 0 { rec[format!("paper_top_{top}")] = json!([p.0, p.1]); } }
        }
        if let Some(o) = out.as_mut() { writeln!(o, "{rec}")?; }
    }
    if let Some(o) = out.as_mut() { o.flush()?; }
    // ---- the tables
    let line = |x: &(u32, u32, f64)| format!("{:3} fills, {:3} wins, {:+.3}, {:+6.1} a fill", x.0, x.1, x.2, if x.0 > 0 { 1000.0 * x.2 / x.0 as f64 } else { 0.0 });
    let mut rl: Vec<u32> = runs.iter().filter_map(|r| r.0.parse().ok()).collect(); rl.sort();
    println!("\n{n_ok} fills judged, real {real:+.3} SOL. A fill, in thousandths of a SOL. Not judged: {why:?}");
    let mut tot = [[(0u32, 0u32, 0.0f64); 3]; 2];
    for (w, name) in [(0usize, "THE BIGGEST HOLDER as the one name (the column the plan's table used)"), (1, "THE BIGGEST PAID DUMPER (>= 1 SOL of push) as the one name")] {
        println!("\n{name}:");
        for r in &rl {
            let x = tab.get(&(w, *r)).copied().unwrap_or([(0, 0, 0.0); 3]);
            println!("  r{r}  TOP {} | MIDDLE {} | LOW {}", line(&x[0]), line(&x[1]), line(&x[2]));
            for i in 0..3 { tot[w][i].0 += x[i].0; tot[w][i].1 += x[i].1; tot[w][i].2 += x[i].2; }
        }
        println!("  ALL   TOP {} | MIDDLE {} | LOW {}", line(&tot[w][0]), line(&tot[w][1]), line(&tot[w][2]));
        println!("        BY THE INSTRUCTION'S OWN PICK (the program's function on the 30 bytes a try would carry; the ceiling in whole tokens, rounded up): TOP {} | MIDDLE {} | LOW {} | no such name (sent as today) {}", line(&chain[w][0]), line(&chain[w][1]), line(&chain[w][2]), line(&chain[w][3]));
        println!("        it differs from the plan's formula on {} of the fills with that name (holders who sold exactly a quarter: the study's fraction puts them on either side of 0.75 by less than one raw token unit; the instruction reads them all as sold)", differ[w]);
        for (ti, top) in tops.iter().enumerate() { println!("        the table's paper with top {top}: cautious {:+.2}, plain {:+.2} (real {real:+.2})", paper[ti][w][1], paper[ti][w][0]); }
    }
    println!("\na paid dumper among the 16 biggest had sold: YES {} fills {:+.3} | NO {} fills {:+.3}", pd_any[1].0, pd_any[1].1, pd_any[0].0, pd_any[0].1);
    println!("\nPLAN.md's table, r144-r147: TOP / MIDDLE / LOW = 33 / 57 / 51 fills, +0.933 / +0.413 / -0.352");
    let ok = |w: usize, n: [u32; 3], s: [f64; 3]| (0..3).all(|i| tot[w][i].0 == n[i] && (tot[w][i].2 - s[i]).abs() <= 0.0015);
    println!("THIS REPLAY, the biggest holder:   {} / {} / {} fills, {:+.3} / {:+.3} / {:+.3} -> {}", tot[0][0].0, tot[0][1].0, tot[0][2].0, tot[0][0].2, tot[0][1].2, tot[0][2].2, if ok(0, [33, 57, 51], [0.933, 0.413, -0.352]) { "THE SAME" } else { "DIFFERENT" });
    println!("THIS REPLAY, the biggest paid dumper: {} / {} / {} fills, {:+.3} / {:+.3} / {:+.3} -> {} (the study's own count with that name: 25 / 62 / 54, +0.611 / +0.572 / -0.189)", tot[1][0].0, tot[1][1].0, tot[1][2].0, tot[1][0].2, tot[1][1].2, tot[1][2].2,
        if ok(1, [25, 62, 54], [0.611, 0.572, -0.189]) { "THE SAME" } else { "DIFFERENT" });
    Ok(())
}
