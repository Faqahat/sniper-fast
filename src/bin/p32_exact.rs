// =====================================================================================================================
// P32'S PRICES AGAINST THE REAL CHAIN (dip98, 24 Dec): every trade of the pools the arm follows (its own core decides which), read by the arm's
// own decoder. For each trade: what the arm's own formulas say from (a) the trade's own "before" numbers and (b) the state the arm would hold
// after the trade before it, against what the trader really got. To the lamport / token unit.
//   p32_exact --tape RUN_DIR [--files N] [--first K] [--threads 4]
// Offline: reads the tape, no network. Build without the `offline-sim` feature.
// =====================================================================================================================
use arbx::gd::PoolSt;
use arbx::pool::{event, Core, Ev, Keys, List};
use arbx::tape95::{files, scan, Row, St};
use std::collections::{BTreeMap, HashMap, HashSet};
use std::sync::{mpsc, Arc, Mutex};

/// the event's fields the arm does not read: the instruction's name, its limit, cashback, holder rewards, "v2" (no protocol recipient named)
struct X { ix: String, limit: u64, cb: u64, hr: u64, hrf: u64, crf: u64, v2: bool }
fn extra(r: &[u8]) -> Option<X> {
    let u = |o: usize| r.get(o..o + 8).map(|b| u64::from_le_bytes(b.try_into().unwrap()));
    let buy = r[..8] == arbx::gd::EV_BUY;
    let (ix, t) = if buy { let l = u32::from_le_bytes(r.get(401..405)?.try_into().unwrap()) as usize; (String::from_utf8_lossy(r.get(405..405 + l)?).into_owned(), 405 + l) } else { ("sell".to_string(), 360) };
    Some(X { ix, limit: u(24)?, cb: u(t)?, hr: u(t + 48 + 9).unwrap_or(0), hrf: u(t + 48 + 17).unwrap_or(0), crf: u(352)?, v2: r[248..280] == [0u8; 32] })
}
#[derive(Default)]
struct C { n: u64, ok: u64, own_ok: u64, none: u64, worst: f64, hist: BTreeMap<i64, u64> }
#[derive(Default)]
struct Tab { by: BTreeMap<String, C>, state: BTreeMap<&'static str, u64>, last: HashMap<u32, (PoolSt, i64, u64)>, neg: HashMap<u32, (u64, i64)>, low: u64, n: u64, bad: u64, pools: HashSet<u32>, fees: BTreeMap<(u64, u64, u64, u64, u64), u64>, cr: HashMap<u32, arbx::tx::Pk>, crn: u64, show: u32, made: HashMap<arbx::tx::Pk, (bool, bool, u64)>, cb: u64, to_new: BTreeMap<String, u64>, v1: u64, brk: u64 }
impl Tab {
    fn trade(&mut self, p: u32, slot: u64, raw: &[u8]) {
        let (Some(Ev::Trade(t)), Some(x)) = (event(raw), extra(raw)) else { self.bad += 1; return };
        self.n += 1; self.pools.insert(p);
        if x.cb > 0 { self.cb += 1; }
        if !x.v2 { self.v1 += 1; let to: arbx::tx::Pk = raw[248..280].try_into().unwrap(); if !arbx::gd::Recipients::default().protocol.contains(&to) { *self.to_new.entry(format!("{}{}", arbx::tx::b58(&to), if self.made.get(&t.pool).is_some_and(|m| m.0) { " (mayhem pool)" } else { "" })).or_default() += 1; } }
        *self.fees.entry((t.lp_bps, t.proto_bps, t.cr_bps, x.cb, x.hr)).or_default() += 1;
        if self.cr.insert(p, t.coin_creator).is_some_and(|c| c != t.coin_creator) { self.crn += 1; }
        if t.virt < 0 { let e = self.neg.entry(p).or_default(); e.0 += 1; e.1 = e.1.min(t.virt); }
        if t.virt < 1_000_000_000 { self.low += 1; }
        // what the arm predicts for exactly this trade
        let f = |s: &PoolSt| if t.buy { s.buy_out(x.limit) } else { s.sell_out(t.base) };
        let act = if t.buy { t.base } else { t.user_quote };
        let exact = !t.buy || x.ix.starts_with("buy_exact_quote_in");
        let last = self.last.get(&p).copied();
        let mut why = "";
        if let Some((l, virt, ls)) = last {
            let mut s = |k| *self.state.entry(k).or_default() += 1;
            s("pairs");
            // (a negative virtual part is already in the state's quote)
            let same_sum = l.quote as i128 + l.vq as i128 == t.pool_quote as i128 + t.virt as i128;
            if l.base == t.pool_base { s("base equal"); }
            if virt == t.virt { s("virtual equal"); }
            if same_sum { s("quote + virtual equal"); }
            if (l.lp, l.proto, l.cr) == (t.lp_bps, t.proto_bps, t.cr_bps) { s("fees equal"); } else { why = "fee changed"; }
            if l.base != t.pool_base || !same_sum { why = "state moved between"; if ls == slot { s("moved, same slot"); } }
        }
        if exact {
            let key = format!("{}{} | {}{}", x.ix, if x.v2 && !x.ix.ends_with("v2") { " (v2)" } else { "" }, if t.virt < 0 { "virtual < 0" } else { "virtual >= 0" }, if x.hr > 0 { ", holder rewards" } else { "" });
            let c = self.by.entry(key).or_default();
            c.n += 1;
            match f(&t.before()) { Some(o) if o == act => c.own_ok += 1, Some(o) => { let e = (o as f64 - act as f64) / act.max(1) as f64; if e.abs() > c.worst.abs() { c.worst = e; }
                if self.show < 12 { self.show += 1; println!("  differs: {} base {} limit {} act {act} pred {o} before {:?} virt {} fees {:?}", x.ix, t.base, x.limit, t.before(), t.virt, (x.cb, x.hr, x.hrf, x.crf)); } }, None => { c.none += 1; if self.show < 24 { self.show += 1; println!("  refused by the formula: {} base {} limit {} act {act} before {:?} virt {}", x.ix, t.base, x.limit, t.before(), t.virt); } } }
            if let Some((l, ..)) = last {
                match f(&l) { Some(o) if o == act => c.ok += 1, Some(o) => { let e = (o as f64 - act as f64) / act.max(1) as f64 * 1e4; *c.hist.entry(e.round() as i64).or_default() += 1; if why.is_empty() { *self.state.entry("differs without a reason").or_default() += 1; } } None => {} }
            } else { c.ok += 1; }
        }
        self.last.insert(p, (t.after(), t.virt, slot));
    }
    fn print(&self, core: &Core) {
        println!("trades {} on {} followed pools, unreadable {}, virtual < 1 SOL in {} trades; negative on {} pools: {:?}", self.n, self.pools.len(), self.bad, self.low, self.neg.len(), { let mut v: Vec<_> = self.neg.values().collect(); v.sort(); v.reverse(); v.truncate(12); v });
        let canon = core.pools.iter().filter(|p| p.pool == arbx::gd::canonical_pool(&p.mint)).count();
        println!("followed pools {}: {} of them the pool pump itself makes for the token; token program known for {}", core.pools.len(), canon, core.pools.iter().filter(|p| p.base_prog.is_some()).count());
        for (p, (n, v)) in &self.neg { let q = &core.pools[*p as usize]; println!("  negative virtual reserve: {} mint {} in {n} of {} trades, down to {:.3} SOL, opened slot {}", arbx::tx::b58(&q.pool), arbx::tx::b58(&q.mint), q.trades, *v as f64 / 1e9, q.slot); }
        let m = |f: fn(&(bool, bool, u64)) -> bool| self.made.values().filter(|x| f(x)).count();
        println!("pools made with WSOL on the tape: {}, mayhem {}, holder reward {}, own creator fee {} | cashback in {} trades | v1 trades {} of them paying a protocol recipient the arm does not have built in: {:?}", self.made.len(), m(|x| x.0), m(|x| x.1), m(|x| x.2 > 0), self.cb, self.v1, self.to_new);
        println!("coin creator changed between two trades of a pool: {}", self.crn);
        println!("state after a trade against the next trade's 'before': {:?}", self.state);
        for (k, c) in &self.by {
            let (mut a, mut b) = (0u64, 0u64); for (e, n) in &c.hist { if e.abs() <= 1 { a += n } else { b += n } }
            println!("  {k}: {} trades | from its own 'before': equal to the unit {} , refused by the formula {}, worst error {:.6} | from the state before it: equal {} , off by <= 1 bp {a}, more {b}", c.n, c.own_ok, c.none, c.worst, c.ok);
        }
        let mut f: Vec<_> = self.fees.iter().collect(); f.sort_by_key(|x| std::cmp::Reverse(*x.1)); f.truncate(16);
        println!("fees (lp, protocol, creator, cashback, holder rewards) bps: {f:?}");
    }
}
type Key = (u64, u32, arbx::tx::Pk, u64, u64, bool);
fn key(s: u64, i: u32, t: &arbx::pool::Trade) -> Key { (s, i, t.pool, t.pool_base, t.base, t.buy) }
fn main() -> anyhow::Result<()> {
    let av: Vec<String> = std::env::args().collect();
    let arg = |k: &str| av.iter().position(|x| x == k).and_then(|i| av.get(i + 1)).cloned();
    let num = |k: &str, d: usize| arg(k).and_then(|x| x.parse().ok()).unwrap_or(d);
    let tape = arg("--tape").ok_or_else(|| anyhow::anyhow!("--tape is missing"))?;
    let mut fl: Vec<_> = files(std::path::Path::new(&tape)).into_iter().skip(num("--first", 0)).collect();
    fl.truncate(num("--files", usize::MAX));
    let (nth, fl, next) = (num("--threads", 4), Arc::new(fl), Arc::new(Mutex::new(0usize)));
    let done = Arc::new((Mutex::new(0usize), std::sync::Condvar::new()));
    let (mut rxs, mut txs) = (Vec::new(), Vec::new());
    for _ in 0..fl.len() { let (t, r) = mpsc::sync_channel::<(Vec<Row>, St)>(1); txs.push(Mutex::new(Some(t))); rxs.push(r); }
    let txs = Arc::new(txs);
    for _ in 0..nth {
        let (next, fl, txs, done) = (next.clone(), fl.clone(), txs.clone(), done.clone());
        std::thread::spawn(move || loop {
            let i = { let mut n = next.lock().unwrap(); let i = *n; *n += 1; i };
            if i >= fl.len() { return; }
            { let mut d = done.0.lock().unwrap(); while i >= *d + nth + 2 { d = done.1.wait(d).unwrap(); } }
            let r = scan(&fl[i]);
            let _ = txs[i].lock().unwrap().take().unwrap().send(r);
        });
    }
    let mut core = Core::new(Keys::default());
    core.keep_trades = true;
    let list = List::default();
    let (mut tab, mut raws, mut cur, mut st) = (Tab::default(), HashMap::<Key, Vec<u8>>::new(), 0u64, St::default());
    let end = |tab: &mut Tab, core: &mut Core, raws: &mut HashMap<Key, Vec<u8>>, to: u64| {
        core.close_to(to, &list, None, &mut Vec::new());
        for (s, i, _, p, t) in core.out_trades.drain(..) { match raws.get(&key(s, i, &t)) { Some(r) => tab.trade(p, s, r), None => tab.bad += 1 } }
        raws.retain(|k, _| k.0 > to);
    };
    for (i, rx) in rxs.iter().enumerate() {
        let (rows, s) = rx.recv()?;
        { let mut d = done.0.lock().unwrap(); *d = i + 1; done.1.notify_all(); }
        st.files += 1; st.lines += s.lines; st.bad += s.bad;
        for r in rows {
            if r.tx.slot > cur { if cur != 0 { end(&mut tab, &mut core, &mut raws, r.tx.slot - 1); } cur = r.tx.slot; }
            for m in &r.launches { core.on_launch(m); }
            for m in &r.curve { core.on_curve(m, 1); }
            for (_, raw) in &r.tx.evs {
                match event(raw) {
                    Some(Ev::Trade(t)) => { raws.insert(key(r.tx.slot, r.tx.idx, &t), raw.clone()); }
                    Some(Ev::Create(c)) if c.quote_mint == *arbx::gd::WSOL && c.quote > 50_000_000_000 => { tab.made.insert(c.pool, (c.mayhem(), c.tail.get(10) == Some(&1), c.tail.get(1..9).map_or(0, |b| u64::from_le_bytes(b.try_into().unwrap())))); }
                    _ => {}
                }
            }
            core.on_tx(r.tx, &list);
        }
        if i % 20 == 0 { eprintln!("  file {i} slot {cur} pools {}", core.pools.len()); }
    }
    end(&mut tab, &mut core, &mut raws, cur + 6);
    println!("{tape}: files {} lines {} bad {} | launches {} pools {}", st.files, st.lines, st.bad, core.n_launches(), core.pools.len());
    tab.print(&core);
    Ok(())
}
