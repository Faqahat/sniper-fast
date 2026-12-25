// =====================================================================================================================
// dip100 SELLER (sl1): THE SECOND SCORER, agent N89's frozen tree_M49 (~/sniper-studies/sniper-onearm-1225/n89: SPEC.md, src/w4; the export
// with its README: /data/tapes/program-1224/onearm/n89/golden). Pure: no clock, no I/O, no feed type. Same feed and same clock as agent YOUNG's
// (src/seller.rs), its own records. The live rule asks for BOTH: a coin's landing slot counts when both models arm it.
//
// WHAT IT WATCHES  An EVENT = a wallet's buy, or his sale that leaves a bag, when the bag's full sale would move the price by >= 4.5%. It is
//   open until his next trade on the coin. From 2 to 60 slots after it every slot is a candidate when his record and his clock say so.
// HIS RECORD       every sale of his that ended an event >= 2 slots after it and took the price down >= 5%: what a 0.25 buy behind it paid at our
//   landing places (no costs) and how often it filled; older sales fade by 0.99 (0.8) a sale; counted from 13 slots after the sale.
// HIS CLOCK        his last 40 events of the same kind on all coins: after how many slots did he trade again, was it a sale.
// 43 INPUTS (`input_names`) at the end of slot s-2; six of them count RIVALS' TRIES (failed or do-nothing txs naming the coin) in slots s-2, s-3
//   and s-10..s-2: without that feed 60% of the armed slots are gone (measured), so the engine's tap for them must run.
// QUIRKS KEPT from the study (the trees learned them): a coin's first tx moves nothing (its buyer has no bag from it); after a sale the "cost" is
//   the one before it; vtok is taken as K / vsol; a wallet's cost shrinks with the share he sells.
// ONE THING THE STUDY KNEW AND A LIVE ENGINE CANNOT  an event still open counts in the clock until min(now, the coin's LAST trade). Live, "last" is
//   only known once the coin stays silent: `Quiet::Slots(q)` takes "now" while the coin traded in the last q slots, else its newest trade.
// =====================================================================================================================
use crate::seller::{id8, Named, Row, Scorer, KC};
use crate::seller_model::Model;
use crate::tx::Pk;
use rustc_hash::{FxHashMap, FxHashSet};

pub const NF: usize = 43;
/// armed over this many SOL: 2 x (8 tries x 9,750 lamports)
pub const THR: f64 = 1.56e-4;
const KMAX: usize = 60;
const WIND: usize = 40;
const SHR: f64 = 5.0;
const ALPHA: f64 = 2.0;
const LAG: u32 = 12;
const PV: f64 = -0.006;
const CAND: f64 = 3.6e-5;
const PDROP: f64 = 0.045;
/// slots of trades a coin keeps (the windows look 100 back)
const KEEP: u32 = 130;
/// a sale's value needs the trades until slot + 1 + 4
const DUE: u32 = 5;
const QQ: [i32; 13] = [3, 7, 12, 18, 26, 40, 60, 85, 130, 220, 350, -60, -200];
const L46: [f64; 13] = [0.0265, 0.0347, 0.0571, 0.0918, 0.1592, 0.1857, 0.1286, 0.0918, 0.0837, 0.0551, 0.0490, 0.0286, 0.0082];
/// prior(k) = the chance that an event ends in a sale exactly k slots after it, over all wallets, 6-15 Dec (golden/model/prior.txt)
const PRIOR: [f64; 82] = [0.01931447741550407, 0.030017053285040684, 0.02727832588427161, 0.025961796332969186, 0.021980289853252864, 0.02431167755106334, 0.017078094243361586, 0.014410208607777832,
    0.014665540516958559, 0.01891215309778915, 0.02173764533890779, 0.011787293776133068, 0.012328882952091502, 0.011113160519888868, 0.011934832832944687, 0.013180675510864425,
    0.0093819113025259, 0.008204829614473467, 0.009423126363191548, 0.010329199274510462, 0.015312450140934956, 0.008490073428247667, 0.007526464763306868, 0.008025497443615678,
    0.008167356976153554, 0.007922465501130165, 0.006848399010977328, 0.007078410559350194, 0.007354406177141918, 0.0069626980661003125, 0.007160006656048684, 0.006107057070388332,
    0.006080101036617306, 0.006069078927304024, 0.0056738443524154735, 0.005732630130703967, 0.0057974961212614836, 0.006167555059812317, 0.0062882386459537625, 0.00602466671784243,
    0.006188281594536672, 0.005579511285770556, 0.005247992875198093, 0.005217331669836279, 0.004977013844809591, 0.005135047333077539, 0.005240189955203308, 0.005474947270252831,
    0.0053984460012042055, 0.0049925270216571995, 0.004910781019028585, 0.004662222209840395, 0.004799349620845773, 0.004323819519682196, 0.004579578514155964, 0.004384787599803534,
    0.004564550762314448, 0.004401295246572235, 0.004248213076299244, 0.004183439892651354, 0.0045393740720596236, 0.00451206544935055, 0.003938150066280539, 0.003974171623786397,
    0.004079423196926524, 0.003958360107955276, 0.0038454231105369153, 0.0036590974022700155, 0.0037466755931724514, 0.003929236700243687, 0.0038056791966029698, 0.0037754562594444884,
    0.0037339051757380812, 0.0035347934571666206, 0.0035772002551525137, 0.004489989375441364, 0.0036949713199845163, 0.003462694053136439, 0.0034708314490600168, 0.0034073429863900988,
    0.003292481569437947, 0.0];

pub fn input_names() -> Vec<&'static str> {
    vec!["bag", "pdrop", "since", "lastbuy", "nsell", "pnl", "hold0", "cost", "v", "age", "b1", "b3", "b10", "b30", "b100", "s1", "s3", "s10", "s30", "s100", "n1", "n3", "n10", "n30", "n100", "rmax", "r10", "r30", "r100", "big", "v0",
        "recn", "recv", "recf", "try_t2", "wal_t2", "try_t3", "wal_t3", "try_t10", "wal_t10", "hk", "nh", "nr"]
}

/// thirteen numbers added in numpy's order (the study's sums)
fn sum13(q: &[f64; 13]) -> f64 { let mut s = ((q[0] + q[1]) + (q[2] + q[3])) + ((q[4] + q[5]) + (q[6] + q[7])); for z in &q[8..] { s += z; } s }

// ---------------------------------------------------------------------------------------------------------------- the wallets
/// a clock entry: DONE | SALE | slots until his next trade (at most 61), or the number of an event still open
const DONE: u32 = 1 << 31;
const SALE: u32 = 1 << 30;
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Sold { pub slot: u32, pub p: f32, pub f: f32 }
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Wal {
    pub sv: f64, pub sf: f64, pub sv2: f64, pub sf2: f64, pub n: u32,
    /// after a sale / after a buy: the newest last, at most 40
    pub ring: [Vec<u32>; 2],
    /// sales too young to count (slot order)
    pub wait: Vec<Sold>,
}
impl Wal { pub fn is_empty(&self) -> bool { self.n == 0 && self.ring[0].is_empty() && self.ring[1].is_empty() && self.wait.is_empty() } }
#[derive(Default)]
pub struct Wals { ix: FxHashMap<u64, u32>, keys: Vec<u64>, pub w: Vec<Wal> }
impl Wals {
    pub fn id(&mut self, k: u64) -> u32 { let n = self.w.len() as u32; let g = *self.ix.entry(k).or_insert(n); if g == n { self.w.push(Wal::default()); self.keys.push(k); } g }
    pub fn len(&self) -> usize { self.w.len() }
    pub fn is_empty(&self) -> bool { self.w.is_empty() }
    pub fn iter(&self) -> impl Iterator<Item = (u64, &Wal)> { self.keys.iter().copied().zip(self.w.iter()) }
    pub fn bytes(&self) -> usize {
        self.ix.capacity() * 17 + self.keys.capacity() * 8 + self.w.capacity() * std::mem::size_of::<Wal>() + self.w.iter().map(|w| (w.ring[0].capacity() + w.ring[1].capacity()) * 4 + w.wait.capacity() * 12).sum::<usize>()
    }
}

// ---------------------------------------------------------------------------------------------------------------- the coins
#[derive(Clone, Copy, Debug)]
struct Tr { s: u32, i: u32, me: bool, v: f64, ds: f64, dt: f64 }
#[derive(Clone, Copy, Debug)]
struct Hol { w: u32, bal: f64, cost: f64, ns: u32, fb: u32, /// his open event + 1, its candidate + 1 (0: none)
    ev: u32, cand: u32 }
struct Coin { mint: Pk, no: u64, s0: u32, v0: f64, v: f64, ta: f64, last: u32, a: Vec<Tr>, h: Vec<Hol>, pk: Vec<Pk>, hx: FxHashMap<u64, u32> }
/// an event: whose, on which coin, when; `code` once it is over
#[derive(Clone, Copy, Debug)]
struct Ev { w: u32, c: u32, kind: u8, s: u32, code: u32 }
/// an event with candidate slots
struct Cand { c: u32, h: u32, s: u32, buy: bool, b: f64, cost: f64, ns: u32, fb: u32, rec: [f32; 3], nh: f32, hk: [f32; KMAX + 1], nr: [f32; KMAX + 1], ok: u64, over: bool }
/// a sale whose value is worked out DUE slots later
#[derive(Clone, Copy)]
struct Sale { due: u32, c: u32, w: u32, s: u32, i: u32, at: usize }

/// until when an event that is still open counts in the clock
pub enum Quiet { /// live: "now" while the coin's newest trade is at most this old, else that trade
    Slots(u32), /// tools: the coin's last slot on the tape (what the study took)
    Known(FxHashMap<u64, u32>) }

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Cnt {
    pub rows: u64, pub coins: u64, pub events: u64, pub cands: u64, pub sales: u64, pub scored: u64, pub armed: u64, pub tries: u64, pub nonstd: u64, pub mayhem: u64, pub stale: u64, pub breaks: u64, pub gaps: u64, pub idle: u64,
}

pub struct N89 {
    pub model: Option<Model>, pub w: Wals, own: Vec<u64>, wq: [f64; 13], pub quiet: Quiet,
    coins: Vec<Option<Box<Coin>>>, free: Vec<u32>, by: FxHashMap<Pk, u32>, off: FxHashSet<u64>, no: u64, ev: Vec<Ev>, ev_free: Vec<u32>, cand: Vec<Option<Box<Cand>>>, cand_free: Vec<u32>, live: Vec<u32>, due: std::collections::VecDeque<Sale>,
    tries: FxHashMap<u64, Tries>, buf: Vec<Row>, fresh: Vec<u32>,
    pub clock: u32, /// coins without a trade for this many slots are forgotten
    pub idle: u32, pub n: Cnt,
    /// the tools: every scored row's inputs
    pub keep_x: Option<Vec<[f32; NF]>>,
}
/// the others' tries on a coin, slot by slot (the newest 12)
#[derive(Clone, Debug, Default)]
struct Tries { s: [u32; 16], n: [u32; 16], w: [Vec<u64>; 16], newest: u32 }
const TR: usize = 16;

impl N89 {
    pub fn new(model: Option<Model>, w: Wals, own: &[Pk]) -> N89 {
        let t = sum13(&L46);
        N89 { model, w, own: own.iter().map(id8).collect(), wq: L46.map(|x| x / t), quiet: Quiet::Slots(60), coins: Vec::new(), free: Vec::new(), by: FxHashMap::default(), off: FxHashSet::default(), no: 0, ev: Vec::new(), ev_free: Vec::new(),
            cand: Vec::new(), cand_free: Vec::new(), live: Vec::new(), due: Default::default(), tries: FxHashMap::default(), buf: Vec::new(), fresh: Vec::new(), clock: 0, idle: 100_000, n: Cnt::default(), keep_x: None }
    }
    pub fn mem_coins(&self) -> usize { self.by.len() }
    pub fn open(&self) -> usize { self.live.len() }
    /// every open event ends as "nothing more until the coin's newest trade", the coins are forgotten; the wallets' records stay
    pub fn forget(&mut self) {
        let end = std::mem::take(&mut self.due);
        for x in end { self.value(&x); }
        for c in 0..self.coins.len() { self.drop_coin(c as u32); }
        self.coins.clear(); self.free.clear(); self.by.clear(); self.ev.clear(); self.ev_free.clear(); self.cand.clear(); self.cand_free.clear(); self.live.clear(); self.tries.clear(); self.buf.clear(); self.fresh.clear();
    }
    pub fn new_tape(&mut self) { self.forget(); self.off.clear(); self.clock = 0; }
    fn drop_coin(&mut self, c: u32) {
        let Some(co) = self.coins[c as usize].take() else { return };
        for h in &co.h { if h.ev != 0 { let e = self.ev[h.ev as usize - 1]; self.over(h.ev - 1, (co.last - e.s).min(KMAX as u32 + 1) | DONE); } if h.cand != 0 { if let Some(q) = self.cand[h.cand as usize - 1].as_mut() { q.over = true; } } }
        self.by.remove(&co.mint);
        self.free.push(c);
        self.due.retain(|x| x.c != c);
    }
    /// event `e` ended: its clock entry gets its final value
    fn over(&mut self, e: u32, code: u32) {
        let v = &mut self.ev[e as usize];
        v.code = code;
        for x in self.w.w[v.w as usize].ring[v.kind as usize].iter_mut().rev() { if *x == e { *x = code; self.ev_free.push(e); return; } }
        // not in the clock yet (it began in this very slot): `judge` takes the code. Pushed out of the 40: only its number is free again
        if v.s != self.clock { self.ev_free.push(e); }
    }

    /// (tools: the study's golden slice) wallet `k`'s records as a file has them at the end of slot `t`: its sums, the sales with slot <= t - 5 (younger
    /// ones are worked out here), its events up to t: (a buy, slot, next slot or 0, that is a sale, the coin's last slot, still running on this tape)
    pub fn put(&mut self, k: u64, t: u32, sums: [f64; 4], n: u32, wait: Vec<Sold>, evs: &[(bool, u32, u32, bool, u32, bool)]) -> usize {
        let g = self.w.id(k) as usize;
        let mut miss = 0;
        let old = std::mem::take(&mut self.w.w[g].ring);
        let mut ring: [Vec<u32>; 2] = Default::default();
        for &(buy, s, nx, sale, last, here) in evs {
            if s > t { continue; }
            let code = if nx != 0 && nx <= t { (nx - s).min(KMAX as u32 + 1) | DONE | if sale { SALE } else { 0 } } else if !here { (last - s).min(KMAX as u32 + 1) | DONE } else {
                match old[buy as usize].iter().find(|x| **x & DONE == 0 && self.ev[**x as usize].s == s) { Some(x) => *x, None => { miss += 1; (last - s).min(KMAX as u32 + 1) | DONE } }
            };
            let r = &mut ring[buy as usize];
            if r.len() == WIND { r.remove(0); }
            r.push(code);
        }
        let mut w = Wal { sv: sums[0], sf: sums[1], sv2: sums[2], sf2: sums[3], n, ring, wait };
        w.wait.retain(|x| x.slot + DUE <= t);
        self.w.w[g] = w;
        miss
    }

    /// a rival's try on a coin: (its mint's first 8 bytes, the payer's)
    pub fn try_(&mut self, slot: u32, mint: u64, payer: u64) {
        if self.own.contains(&payer) || slot == 0 { return; }
        let t = self.tries.entry(mint).or_default();
        let k = slot as usize % TR;
        if t.s[k] != slot { if t.s[k] > slot { return; } t.s[k] = slot; t.n[k] = 0; t.w[k].clear(); }
        t.newest = t.newest.max(slot);
        t.n[k] += 1; self.n.tries += 1;
        if !t.w[k].contains(&payer) { t.w[k].push(payer); }
    }
    /// (tools) `n` tries of one wallet in one slot at once
    pub fn tries_n(&mut self, slot: u32, mint: u64, payer: u64, n: u32) {
        if n == 0 || self.own.contains(&payer) { return; }
        self.try_(slot, mint, payer);
        let t = self.tries.get_mut(&mint).unwrap();
        let k = slot as usize % TR;
        if t.s[k] == slot { t.n[k] += n - 1; }
        self.n.tries += n as u64 - 1;
    }
    fn tries_at(&self, m: u64, t: u32) -> [f32; 6] {
        let Some(x) = self.tries.get(&m) else { return [0.0; 6] };
        let at = |s: u32| { let k = s as usize % TR; if x.s[k] == s { (x.n[k] as f32, x.w[k].len() as f32) } else { (0.0, 0.0) } };
        let (a, b) = (at(t), at(t - 1));
        let (mut n, mut w) = (0.0, 0.0);
        for s in t - 8..=t { let q = at(s); n += q.0; w += q.1; }
        [a.0, a.1, b.0, b.1, n, w]
    }

    /// one tx on a coin (in the study's order: coin by coin, then its place in the block)
    fn apply(&mut self, c: u32, x: &Row, t: u32) {
        let own = self.own.contains(&id8(&x.user));
        let co = self.coins[c as usize].as_mut().unwrap();
        if let Some(l) = co.a.last() { if (x.slot, x.idx) <= (l.s, l.i) { self.n.stale += 1; return; } }
        let first = co.a.is_empty();
        if !first && (x.pre - co.v).abs() >= 2e6 { self.n.breaks += 1; }
        let (va, ta) = (x.vsol as f64, x.vtok as f64);
        let vb = co.v;
        let (ds, dt) = if first { (0.0, 0.0) } else { (va - vb, ta - co.ta) };
        // (the study's own number for the drop: price before and after, as f32)
        let drop = if first { f32::NAN } else { (1.0 - (va / ta) / (vb / co.ta)) as f32 };
        if first { co.s0 = x.slot; co.v0 = va; }
        co.v = va; co.ta = ta; co.last = x.slot;
        co.a.push(Tr { s: x.slot, i: x.idx, me: own, v: va, ds, dt });
        let k = id8(&x.user);
        let y = match co.hx.get(&k) { Some(&y) => y as usize, None => { let y = co.h.len(); co.hx.insert(k, y as u32); co.h.push(Hol { w: u32::MAX, bal: 0.0, cost: 0.0, ns: 0, fb: x.slot, ev: 0, cand: 0 }); co.pk.push(x.user); y } };
        let h = &mut co.h[y];
        let b = h.bal - dt;
        let (c0, n0) = (h.cost, h.ns);
        if dt < 0.0 { h.bal -= dt; h.cost += ds.max(0.0); } else if dt > 0.0 { let z = dt.min(h.bal); h.cost *= if h.bal > 0.0 { 1.0 - z / h.bal } else { 1.0 }; h.bal -= z; h.ns += 1; }
        let (e, cd) = (h.ev, h.cand);
        h.ev = 0; h.cand = 0;
        // his event before this one ends here
        if e != 0 {
            let v = self.ev[e as usize - 1];
            let sale = dt >= 0.0;
            self.over(e - 1, (x.slot - v.s).min(KMAX as u32 + 1) | DONE | if sale { SALE } else { 0 });
            if cd != 0 { if let Some(q) = self.cand[cd as usize - 1].as_mut() { q.over = true; } }
            if sale && x.slot - v.s >= 2 && drop >= 0.05 { self.n.sales += 1; let at = self.coins[c as usize].as_ref().unwrap().a.len() - 1; self.due.push_back(Sale { due: x.slot + DUE, c, w: v.w, s: x.slot, i: x.idx, at }); }
        }
        if own || b <= 1e9 { return; }
        let vt = KC / va;
        let q = vt / (vt + b);
        if 1.0 - q * q < PDROP { return; }
        // a new event; it is judged when the whole slot is in
        self.n.events += 1;
        let w = self.w.id(k);
        let buy = dt < 0.0;
        let v = Ev { w, c, kind: buy as u8, s: t, code: 0 };
        let e = match self.ev_free.pop() { Some(e) => { self.ev[e as usize] = v; e } None => { self.ev.push(v); self.ev.len() as u32 - 1 } };
        let h = &mut self.coins[c as usize].as_mut().unwrap().h[y];
        h.w = w; h.ev = e + 1;
        self.fresh.push(e);
        // (what a candidate needs from here: bag, cost and sales as the study wrote them)
        let cd = Box::new(Cand { c, h: y as u32, s: t, buy, b, cost: c0 + if buy { ds.max(0.0) } else { 0.0 }, ns: n0 + !buy as u32, fb: h.fb, rec: [0.0; 3], nh: 0.0, hk: [0.0; KMAX + 1], nr: [0.0; KMAX + 1], ok: 0, over: false });
        let z = match self.cand_free.pop() { Some(z) => { self.cand[z as usize] = Some(cd); z } None => { self.cand.push(Some(cd)); self.cand.len() as u32 - 1 } };
        h.cand = z + 1;
        self.live.push(z);
    }

    /// what a 0.25 buy behind this sale paid (no costs) and how often it filled
    fn value(&mut self, x: &Sale) {
        let Some(co) = self.coins[x.c as usize].as_ref() else { return };
        // the trades in front may have been cut since: look the sale up by its place
        let a = &co.a;
        let d = if a.get(x.at).is_some_and(|q| (q.s, q.i) == (x.s, x.i)) { x.at } else { let p = a.partition_point(|q| (q.s, q.i) < (x.s, x.i)); if a.get(p).is_none_or(|q| (q.s, q.i) != (x.s, x.i)) { return; } p };
        let r = a.partition_point(|q| q.s < x.s - 1);
        if r == 0 { return; }
        let (rf, xin) = (a[r - 1].v, 0.25e9 / 1.0125);
        let lim = rf * (1.0f64 - 0.05).sqrt();
        let (mut p, mut f) = ([0f32; 13], [false; 13]);
        for k in 0..13 {
            let (sl, ix) = if QQ[k] < 0 { (x.s + 1, -QQ[k] as u32) } else { (x.s, x.i + QQ[k] as u32) };
            let (mut v, mut c) = (a[d].v, d + 1);
            let go = |v: &mut f64, q: &Tr| if !q.me { if q.ds > 0.0 { *v += q.ds; } else if q.dt > 0.0 { *v = KC / (KC / *v + q.dt); } };
            while c < a.len() && (a[c].s < sl || (a[c].s == sl && a[c].i <= ix)) { go(&mut v, &a[c]); c += 1; }
            if v > lim * (1.0 + 1e-12) { continue; }
            f[k] = true;
            let v1 = v + xin;
            let t = KC / v - KC / v1;
            let (mut w, es) = (v1, sl + 4);
            while c < a.len() && (a[c].s < es || (a[c].s == es && a[c].i < ix)) { go(&mut w, &a[c]); c += 1; }
            p[k] = (((w - KC / (KC / w + t)) * 0.9875 - xin * 1.0125) / 1e9) as f32;
        }
        // a try that does not pass is followed by the later ones
        for k in (0..12).rev() { if !f[k] { p[k] = p[k + 1]; f[k] = f[k + 1]; } }
        let (fv, pv) = (sum13(&std::array::from_fn(|k| if f[k] { self.wq[k] } else { 0.0 })) as f32, sum13(&std::array::from_fn(|k| p[k] as f64 * self.wq[k])) as f32);
        self.w.w[x.w as usize].wait.push(Sold { slot: x.s, p: pv, f: fv });
    }

    /// a new event: his record, his clock, which later slots are candidates
    fn judge(&mut self, e: u32, z: u32, t: u32) {
        let v = self.ev[e as usize];
        let w = &mut self.w.w[v.w as usize];
        let m = w.wait.iter().take_while(|x| x.slot + LAG < t).count();
        for x in w.wait.drain(..m) { let (p, f) = (x.p as f64, x.f as f64); w.sv = w.sv * 0.99 + p; w.sf = w.sf * 0.99 + f; w.sv2 = w.sv2 * 0.8 + p; w.sf2 = w.sf2 * 0.8 + f; w.n += 1; }
        let rv = (w.sv + SHR * PV) / (w.sf + SHR);
        let q = self.cand[z as usize].as_mut().unwrap();
        q.rec = [w.n as f32, rv as f32, ((w.sv2 + 2.0 * PV) / (w.sf2 + 2.0)) as f32];
        if w.n >= 3 && rv > -0.002 && v.code == 0 {
            let (mut h, mut r) = ([0f64; KMAX + 2], [0f64; KMAX + 2]);
            for &x in &w.ring[v.kind as usize] {
                let d = if x & DONE != 0 { let d = (x & 0xFF) as usize; if x & SALE != 0 && d <= KMAX { h[d] += 1.0; } d } else {
                    let o = self.ev[x as usize];
                    let co = self.coins[o.c as usize].as_ref().unwrap();
                    let last = match &self.quiet { Quiet::Slots(n) => if t - co.last <= *n { t } else { co.last }, Quiet::Known(m) => m.get(&id8(&co.mint)).copied().unwrap_or(co.last) };
                    (t.min(last) - o.s) as usize
                };
                r[d.min(KMAX + 1)] += 1.0;
            }
            let mut risk = 0.0;
            for k in (0..KMAX + 2).rev() { risk += r[k]; r[k] = risk; }
            for k in 2..=KMAX {
                let num = h[k] + 0.5 * (h[k - 1] + if k < KMAX { h[k + 1] } else { 0.0 });
                let hk = (num / 2.0 + ALPHA * PRIOR[k]) / (r[k] + ALPHA);
                q.hk[k] = hk as f32; q.nr[k] = r[k] as f32;
                if hk * rv.max(0.002) > CAND { q.ok |= 1 << k; }
            }
            q.nh = w.ring[v.kind as usize].len() as f32;
            if q.ok != 0 { self.n.cands += 1; }
        }
        let r = &mut w.ring[v.kind as usize];
        if r.len() == WIND {
            // the oldest leaves; an open one is free again when it ends
            r.remove(0);
        }
        r.push(if v.code != 0 { v.code } else { e });
        if v.code != 0 { self.ev_free.push(e); }
        if self.cand[z as usize].as_ref().is_some_and(|q| q.ok == 0) { self.end_cand(z); }
    }
    fn end_cand(&mut self, z: u32) {
        if let Some(q) = self.cand[z as usize].take() { if let Some(co) = self.coins[q.c as usize].as_mut() { if let Some(h) = co.h.get_mut(q.h as usize) { if h.cand == z + 1 { h.cand = 0; } } } self.cand_free.push(z); }
    }

    /// THE END OF SLOT t: the trades, what is known by now, the scores for landing slot t + 2
    pub fn close(&mut self, t: u32, out: &mut Vec<Named>) {
        if self.clock > 0 && t <= self.clock { return; }
        if self.clock > 0 && t > self.clock + 1 {
            if t - self.clock > crate::seller::GAP_MAX { self.n.gaps += 1; let b = std::mem::take(&mut self.buf); self.forget(); self.buf = b; }
            else { for s in self.clock + 1..t { let l = out.len(); self.close1(s, out); out.truncate(l); if let Some(k) = self.keep_x.as_mut() { k.truncate(l); } } }
        }
        self.close1(t, out);
    }
    fn close1(&mut self, t: u32, out: &mut Vec<Named>) {
        self.clock = t;
        if !self.buf.is_empty() {
            let mut b = std::mem::take(&mut self.buf);
            let mut late = Vec::new();
            b.retain(|r| if r.slot <= t { true } else { late.push(*r); false });
            b.sort_by_key(|r| (r.slot, r.idx));
            // coins get their number at their first trade; the study walks a slot coin by coin
            let mut o: Vec<(u64, u32, usize)> = Vec::with_capacity(b.len());
            for (z, r) in b.iter().enumerate() {
                let mk = id8(&r.mint);
                if self.off.contains(&mk) { continue; }
                let c = match self.by.get(&r.mint) { Some(&c) => c, None => {
                    if !r.std { self.n.nonstd += 1; self.off.insert(mk); continue; }
                    self.n.coins += 1; self.no += 1;
                    let co = Some(Box::new(Coin { mint: r.mint, no: self.no, s0: r.slot, v0: 0.0, v: 0.0, ta: 0.0, last: r.slot, a: Vec::with_capacity(32), h: Vec::with_capacity(16), pk: Vec::with_capacity(16), hx: FxHashMap::default() }));
                    let c = match self.free.pop() { Some(c) => { self.coins[c as usize] = co; c } None => { self.coins.push(co); self.coins.len() as u32 - 1 } };
                    self.by.insert(r.mint, c); c
                } };
                if !r.std { self.n.nonstd += 1; self.off.insert(mk); self.drop_coin(c); continue; }
                o.push((self.coins[c as usize].as_ref().unwrap().no, c, z));
            }
            o.sort_by_key(|x| (x.0, x.2));
            for (_, c, z) in o { if self.coins[c as usize].is_some() { self.apply(c, &b[z], t); } }
            b.clear();
            self.buf = if late.is_empty() { b } else { late };
        }
        while self.due.front().is_some_and(|x| x.due <= t) { let x = self.due.pop_front().unwrap(); self.value(&x); }
        // the slot's new events, in order; `live`'s newest entries are theirs
        if !self.fresh.is_empty() {
            let f = std::mem::take(&mut self.fresh);
            let l = self.live.split_off(self.live.len() - f.len());
            for (e, z) in f.iter().zip(&l) { self.judge(*e, *z, t); if self.cand[*z as usize].is_some() { self.live.push(*z); } }
            self.fresh = f; self.fresh.clear();
        }
        self.rows(t, out);
        if t % 256 == 0 { self.sweep(t); }
    }
    fn rows(&mut self, t: u32, out: &mut Vec<Named>) {
        let s = t + 2;
        let mut z = 0;
        while z < self.live.len() {
            let q = self.cand[self.live[z] as usize].as_ref().unwrap();
            let k = (s - q.s) as usize;
            if q.over || k > KMAX || q.ok >> k == 0 { let y = self.live.swap_remove(z); self.end_cand(y); continue; }
            z += 1;
            if q.ok >> k & 1 == 0 { continue; }
            let co = self.coins[q.c as usize].as_ref().unwrap();
            let mut x = [0f32; NF];
            let pd = inputs(co, q, k, t, &mut x);
            x[34..40].copy_from_slice(&self.tries_at(id8(&co.mint), t));
            let pv = self.model.as_ref().map_or(Default::default(), |m| m.eval(&x));
            self.n.scored += 1;
            if pv.p * pv.v > THR { self.n.armed += 1; }
            if let Some(kx) = self.keep_x.as_mut() { kx.push(x); }
            let pk = co.pk[q.h as usize];
            out.push(Named { mint: co.mint, slot: s, rank: k as u8, holder: id8(&pk), holder_pk: pk, bag: q.b, xd: pd, v: co.v, age: s - co.s0, pv, broken: false });
        }
    }
    /// the trades nobody looks at any more, the coins that fell asleep, old tries
    fn sweep(&mut self, t: u32) {
        for c in 0..self.coins.len() {
            let Some(co) = self.coins[c].as_mut() else { continue };
            if t - co.last > self.idle { self.n.idle += 1; self.drop_coin(c as u32); continue; }
            // (the newest trade before the kept slots stays: a sale's price before it can be old)
            let n = co.a.partition_point(|x| x.s + KEEP < t);
            if n > 1 { co.a.drain(..n - 1); }
        }
        self.tries.retain(|_, x| x.newest + 32 > t);
    }
}
impl Scorer for N89 {
    fn name(&self) -> &'static str { "N89" }
    fn create(&mut self, mint: &Pk, _: u32, _: &Pk, mayhem: bool) { if mayhem { self.n.mayhem += 1; self.off.insert(id8(mint)); } }
    fn trade(&mut self, r: &Row) { self.n.rows += 1; self.buf.push(*r); }
    fn close(&mut self, t: u32, out: &mut Vec<Named>) { N89::close(self, t, out) }
}

/// inputs 0-33 and 40-42 of candidate `q` at the end of slot t (landing slot t + 2 = k slots after his event). -> the price drop of his full sale
fn inputs(co: &Coin, q: &Cand, k: usize, t: u32, x: &mut [f32; NF]) -> f64 {
    let (a, j) = (&co.a, co.a.len() - 1);
    let (va, ta) = (a[j].v, KC / a[j].v);
    let w = ta / (ta + q.b);
    let pd = 1.0 - w * w;
    let mut n = 0;
    let mut p = |v: f64| { x[n] = v as f32; n += 1; };
    p(q.b / 1e12); p(pd); p(k as f64); p(q.buy as u8 as f64); p(q.ns as f64); p(if q.cost > 0.0 { (va / ta) * q.b / q.cost.max(1.0) } else { f64::NAN }); p((q.s + k as u32 - q.fb) as f64); p(q.cost / 1e9); p(va / 1e9); p((t - co.s0) as f64);
    const BW: [u32; 5] = [1, 3, 10, 30, 100];
    let (mut b, mut s, mut c) = ([0f64; 5], [0f64; 5], [0f64; 5]);
    let (mut mx, mut v10, mut v30, mut v100, mut big) = (va, va, va, va, 0f64);
    for r in a[..=j].iter().rev() {
        if r.s + 100 <= t { break; }
        let w = t - r.s;
        if !r.me {
            for z in 0..5 { if w < BW[z] { if r.ds > 0.0 { b[z] += r.ds; } else { s[z] -= r.ds; } c[z] += 1.0; } }
            if r.ds > big { big = r.ds; }
        }
        if r.v > mx { mx = r.v; }
        if w >= 10 && v10 == va { v10 = r.v; }
        if w >= 30 && v30 == va { v30 = r.v; }
        v100 = r.v;
    }
    for y in b { p(y / 1e9); }
    for y in s { p(y / 1e9); }
    for y in c { p(y); }
    p(va / mx); p(va / v10); p(va / v30); p(va / v100); p(big / 1e9); p(co.v0 / 1e9);
    p(q.rec[0] as f64); p(q.rec[1] as f64); p(q.rec[2] as f64);
    x[40] = q.hk[k]; x[41] = q.nh; x[42] = q.nr[k];
    pd
}

// ---------------------------------------------------------------------------------------------------------------- the start file
//   b"SL1N\x01\0\0\0", u32 length of the JSON head {slot, made_t, n, ..}, n x (u64 wallet, 4 x f64 sums, u32 sales, u8 entries after a sale, u8 after a
//   buy, u16 young sales, then the entries (u8: slots, +128 = a sale) and the young sales (u32 slot, f32 value, f32 fill)), u64 xxh3 of all before it.
//   Events still open are written as "nothing more until the coin's newest trade" (a new run knows no coin, like the start of a tape).
use std::io::Write;
pub const MAGIC: [u8; 8] = *b"SL1N\x01\0\0\0";
impl N89 {
    fn code(&self, x: u32) -> u8 {
        let c = if x & DONE != 0 { x } else { let o = self.ev[x as usize]; let co = self.coins[o.c as usize].as_ref().unwrap(); (self.clock.min(co.last) - o.s).min(KMAX as u32 + 1) };
        (c & 0x7F) as u8 | if c & SALE != 0 { 128 } else { 0 }
    }
    /// write to `path` (over `path`.tmp and a rename) -> (wallets, bytes)
    pub fn save(&self, path: &str, slot: u32, made_t: u64, more: serde_json::Value) -> std::io::Result<(usize, usize)> {
        let n = self.w.w.iter().filter(|w| !w.is_empty()).count();
        let mut h = serde_json::json!({"slot": slot, "made_t": made_t, "n": n});
        if let Some(o) = more.as_object() { for (k, v) in o { h[k] = v.clone(); } }
        let h = serde_json::to_vec(&h)?;
        let tmp = format!("{path}.tmp");
        let mut f = std::fs::File::create(&tmp)?;
        let (mut x, mut b, mut total) = (xxhash_rust::xxh3::Xxh3::new(), Vec::with_capacity(1 << 20), 0usize);
        b.extend_from_slice(&MAGIC); b.extend_from_slice(&(h.len() as u32).to_le_bytes()); b.extend_from_slice(&h);
        for (k, w) in self.w.iter().filter(|x| !x.1.is_empty()) {
            b.extend_from_slice(&k.to_le_bytes());
            for v in [w.sv, w.sf, w.sv2, w.sf2] { b.extend_from_slice(&v.to_le_bytes()); }
            b.extend_from_slice(&w.n.to_le_bytes());
            let nq = w.wait.len().min(65_535);
            b.push(w.ring[0].len() as u8); b.push(w.ring[1].len() as u8); b.extend_from_slice(&(nq as u16).to_le_bytes());
            for r in &w.ring { for e in r { b.push(self.code(*e)); } }
            for q in &w.wait[..nq] { b.extend_from_slice(&q.slot.to_le_bytes()); b.extend_from_slice(&q.p.to_le_bytes()); b.extend_from_slice(&q.f.to_le_bytes()); }
            if b.len() > 1 << 20 { x.update(&b); f.write_all(&b)?; total += b.len(); b.clear(); }
        }
        x.update(&b); f.write_all(&b)?; total += b.len();
        f.write_all(&x.digest().to_le_bytes())?;
        f.sync_all()?;
        drop(f);
        std::fs::rename(&tmp, path)?;
        Ok((n, total + 8))
    }
}
#[derive(Clone, Debug)]
pub struct Head { pub slot: u32, pub made_t: u64, pub n: usize, pub j: serde_json::Value }
pub fn load(path: &str) -> Result<(Wals, Head), String> {
    let b = std::fs::read(path).map_err(|e| format!("{path}: {e}"))?;
    from_bytes(&b).map_err(|e| format!("{path}: {e}"))
}
pub fn from_bytes(b: &[u8]) -> Result<(Wals, Head), String> {
    if b.len() < 20 || b[..8] != MAGIC { return Err("not an SL1N file".into()); }
    let (body, sum) = b.split_at(b.len() - 8);
    if xxhash_rust::xxh3::xxh3_64(body) != u64::from_le_bytes(sum.try_into().unwrap()) { return Err("damaged (its check sum does not fit)".into()); }
    let mut o = 8usize;
    let mut take = |n: usize| -> Result<&[u8], String> { let s = body.get(o..o + n).ok_or("ends too early")?; o += n; Ok(s) };
    let hl = u32::from_le_bytes(take(4)?.try_into().unwrap()) as usize;
    let j: serde_json::Value = serde_json::from_slice(take(hl)?).map_err(|e| format!("head: {e}"))?;
    let (n, slot) = (j["n"].as_u64().ok_or("no n")? as usize, j["slot"].as_u64().ok_or("no slot")? as u32);
    let mut w = Wals::default();
    w.w.reserve(n.min(10_000_000) + n / 8); w.keys.reserve(n.min(10_000_000) + n / 8); w.ix.reserve(n.min(10_000_000));
    for _ in 0..n {
        let r = take(48)?;
        let f = |i: usize| f64::from_le_bytes(r[8 + i * 8..16 + i * 8].try_into().unwrap());
        let (k, a) = (u64::from_le_bytes(r[..8].try_into().unwrap()), [f(0), f(1), f(2), f(3)]);
        if a.iter().any(|v| !v.is_finite()) { return Err("a record that is no number".into()); }
        let (ns, r0, r1, nq) = (u32::from_le_bytes(r[40..44].try_into().unwrap()), r[44] as usize, r[45] as usize, u16::from_le_bytes([r[46], r[47]]) as usize);
        if r0 > WIND || r1 > WIND { return Err("a clock of more than 40 events".into()); }
        let mut ring = |n: usize| -> Result<Vec<u32>, String> { Ok(take(n)?.iter().map(|e| DONE | if e & 128 != 0 { SALE } else { 0 } | (*e as u32 & 0x7F).min(KMAX as u32 + 1)).collect()) };
        let ring = [ring(r0)?, ring(r1)?];
        let wait = take(nq * 12)?.chunks_exact(12).map(|c| Sold { slot: u32::from_le_bytes(c[..4].try_into().unwrap()), p: f32::from_le_bytes(c[4..8].try_into().unwrap()), f: f32::from_le_bytes(c[8..].try_into().unwrap()) }).collect();
        let g = w.id(k);
        w.w[g as usize] = Wal { sv: a[0], sf: a[1], sv2: a[2], sf2: a[3], n: ns, ring, wait };
    }
    if o != body.len() { return Err("bytes left over".into()); }
    Ok((w, Head { slot, made_t: j["made_t"].as_u64().unwrap_or(0), n, j }))
}

#[cfg(test)]
mod tests {
    use super::*;
    const M: Pk = [0x31; 32];
    fn w(k: u8) -> Pk { [k; 32] }
    fn row(v: &mut f64, slot: u32, idx: u32, user: Pk, dv: f64) -> Row { let pre = *v; *v += dv; Row { slot, idx, mint: M, user, fee: 5_000, vsol: *v as u64, vtok: (KC / *v) as u64, pre, std: true } }
    /// a wallet buys, sells 5 slots later with a drop: his event, its end, the sale's value, the clock entry; the file carries it over
    #[test]
    fn sl1_n89_event_clock_record_and_file() {
        let mut n = N89::new(None, Wals::default(), &[w(9)]);
        let (mut v, mut out) = (30e9, vec![]);
        for s in 100..=140u32 {
            let mut r = vec![];
            if s == 100 { r.push(row(&mut v, s, 1, w(1), 2e9)); }
            if s == 102 { r.push(row(&mut v, s, 1, w(2), 6e9)); }
            if s == 107 { r.push(row(&mut v, s, 3, w(2), -6e9)); r.push(row(&mut v, s, 60, w(3), 4e9)); }
            if s == 109 { r.push(row(&mut v, s, 3, w(9), 9e9)); }
            if s == 130 { r.push(row(&mut v, s, 1, w(2), 6e9)); }
            for x in &r { Scorer::trade(&mut n, x); }
            n.close(s, &mut out);
        }
        let g = n.w.id(id8(&w(2)));
        let x = n.w.w[g as usize].clone();
        assert_eq!(n.n.events, 3, "wallet 2's first buy, wallet 3's, wallet 2's second buy; the first tx of a coin gives no bag, a sale that empties the bag no event, ours (9) never");
        assert_eq!(n.n.sales, 1);
        // the second event (slot 130) saw the sale of slot 107 (older than 12 slots): it is in the sums now, no longer waiting
        assert!(x.n == 1 && x.wait.is_empty() && x.sf > 0.9 && x.sf == x.sf2, "{x:?}");
        assert_eq!(x.ring[1].len(), 2);
        assert_eq!(x.ring[1][0], DONE | SALE | 5, "bought in 102, sold in 107");
        assert!(x.ring[1][1] & DONE == 0, "still open");
        let p = std::env::temp_dir().join(format!("sl1_n89_{}.sl1n", std::process::id())).display().to_string();
        assert_eq!(n.save(&p, 140, 7, serde_json::json!({"x": 1})).unwrap().0, 2);
        let (q, h) = load(&p).unwrap();
        assert_eq!((h.slot, h.made_t, h.n, h.j["x"].as_u64()), (140, 7, 2, Some(1)));
        let y = q.iter().find(|y| y.0 == id8(&w(2))).unwrap().1.clone();
        // the open one is written as "nothing more until the coin's newest trade" (slot 130: 0 slots)
        assert_eq!(y, Wal { ring: [vec![], vec![DONE | SALE | 5, DONE]], ..x });
        // a damaged file is refused
        let mut b = std::fs::read(&p).unwrap();
        let l = b.len(); b[l / 2] ^= 1;
        assert!(from_bytes(&b).err().unwrap().contains("damaged"));
        assert!(from_bytes(&b[..10]).is_err());
        let _ = std::fs::remove_file(&p);
    }
    #[test]
    fn sl1_n89_tries_window() {
        let mut n = N89::new(None, Wals::default(), &[w(9)]);
        let m = id8(&M);
        n.tries_n(100, m, 1, 3); n.try_(100, m, 2); n.try_(99, m, 1); n.try_(93, m, 5); n.try_(91, m, 5); n.try_(100, m, id8(&w(9)));
        // slot 100 (s-2), slot 99, slots 92..100: ours never count, a wallet counts once a slot
        assert_eq!(n.tries_at(m, 100), [4.0, 2.0, 1.0, 1.0, 6.0, 4.0]);
        assert_eq!(n.tries_at(7, 100), [0.0; 6]);
        // a late one still finds its slot; one that is 16 slots old never overwrites a newer
        n.try_(99, m, 7); n.try_(84, m, 7);
        assert_eq!(n.tries_at(m, 100), [4.0, 2.0, 2.0, 2.0, 7.0, 5.0]);
    }
}
