// =====================================================================================================================
// dip99 engine tests: A SECOND EXECUTED STREAM (feeds/merge.rs)
//  * THE DOUBLE COUNT: every transaction delivered by two executed streams (the real protobuf messages, through the feed layer's own decoder and
//    `forward`, then the event loop's two calls): our pre-send buy, our sale, a failed try, someone else's trades; in both orders, 0 to 60 ms
//    and 5 s apart
// =====================================================================================================================
use super::*;
use super::ps93_both::dip93_both_tests as t93;
use arbx::dip::{CreateEvent, TradeEvent};
use arbx::feeds::grpc::{tx_stream_item, PbHeader, PbIx, PbMessage, PbMeta, PbTransaction, PbTxError, TxInfo, UpdateTx};
use arbx::feeds::merge::ExecMerge;
use arbx::feeds::{forward, Event, FeedCounters, Fwd, Interest};
use super::dip65_tests::{golden_ra_lines, ra_digest, CTL_R124ISH, DIP63_GOLDEN_RA};
use t93::{Ctx, Tk};

const USER: Pk = [0x5Au8; 32];
const S: u64 = 1_000_000_000;
const MS: u64 = 1_000_000;
const G: Pk = [0xA1u8; 32];
const X: Pk = [0xE1u8; 32];
const BAD: Pk = [0xBDu8; 32];
const RE_ON: [&str; 4] = ["--presend-live-rearm", "on", "--presend-live-rearm-size-sol", "0.3"];
/// the feeds as the config would have them: the shred feeds first, then the two executed streams
const MAIN: u16 = 2;
const BACK: u16 = 3;

fn b64(raw: &[u8]) -> String { use base64::Engine as _; base64::engine::general_purpose::STANDARD.encode(raw) }
pub fn raw_trade(e: &TradeEvent) -> Vec<u8> {
    let mut r = vec![0u8; 225];
    r[..8].copy_from_slice(&arbx::dip::TRADE_EVENT_DISC);
    r[8..40].copy_from_slice(&e.mint); r[40..48].copy_from_slice(&e.sol.to_le_bytes()); r[48..56].copy_from_slice(&e.tok.to_le_bytes()); r[56] = e.buy as u8; r[57..89].copy_from_slice(&e.user);
    r[97..105].copy_from_slice(&e.vsol.to_le_bytes()); r[105..113].copy_from_slice(&e.vtok.to_le_bytes()); r[161..169].copy_from_slice(&e.fbps.to_le_bytes()); r[209..217].copy_from_slice(&e.cbps.to_le_bytes());
    r
}
pub fn raw_create(e: &CreateEvent) -> Vec<u8> {
    let mut b = arbx::dip::CREATE_EVENT_DISC.to_vec();
    for s in ["Name", "SYM", "https://x/y.json"] { b.extend((s.len() as u32).to_le_bytes()); b.extend(s.as_bytes()); }
    for k in [e.mint, e.bonding_curve, e.user, e.creator] { b.extend(k); }
    b
}
/// one executed transaction as a yellowstone-tx stream delivers it. `err`: the encoded TransactionError of a failed one
pub fn update(sig: [u8; 64], payer: Pk, slot: u64, idx: u64, trades: &[TradeEvent], creates: &[CreateEvent], err: Option<Vec<u8>>) -> UpdateTx {
    let mut logs = vec!["Program 6EF8rrecthR5Dkzon8Nwu78hRvfCKubJ14M5uBEwF6P invoke [1]".to_string()];
    logs.extend(creates.iter().map(|e| format!("Program data: {}", b64(&raw_create(e)))));
    logs.extend(trades.iter().map(|e| format!("Program data: {}", b64(&raw_trade(e)))));
    let msg = PbMessage { header: Some(PbHeader { num_required_signatures: 1, ..Default::default() }), account_keys: vec![payer.to_vec(), arbx::snipe::PUMP.to_vec()], recent_blockhash: vec![7; 32],
        instructions: vec![PbIx { program_id_index: 1, accounts: vec![0], data: vec![9; 8] }], ..Default::default() };
    UpdateTx { slot, bank_id: 0, transaction: Some(TxInfo { signature: sig.to_vec(), is_vote: false, index: idx, transaction: Some(PbTransaction { signatures: vec![sig.to_vec()], message: Some(msg) }),
        meta: Some(PbMeta { fee: 5_000, err: err.map(|e| PbTxError { err: e }), log_messages: logs, compute_units_consumed: Some(90_000), ..Default::default() }) }) }
}
/// InstructionError(5, Custom(6002)): a buy's "too much SOL required"
fn custom(code: u32) -> Vec<u8> { let mut b = 8u32.to_le_bytes().to_vec(); b.push(5); b.extend(25u32.to_le_bytes()); b.extend(code.to_le_bytes()); b }

/// THE GOLDEN'S STREAMS (dip26_tests.rs golden_pass): off = its own arrivals as they are; else every transaction as the protobuf message of real
/// streams through `tx_stream_item` and `forward`: ONE stream; TWO streams (their second copies up to 30 transactions later, now one, now the
/// other first) through the gate; TWO without it
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Play { Off, One, Two, TwoNoGate }
/// a second copy still on its way: when it comes, its stream, the message, its receive time
type Late = (u64, u16, UpdateTx, u64);
struct Pl { play: Play, m: Option<ExecMerge>, n: u64, x: u64, late: std::collections::VecDeque<Late>, copies: u64,
    /// which stream is first, since which transaction, the last slot; what reached the engine of the others' transactions: how many, a digest of it in its order
    swap: bool, since: u64, slot: u64, out: u64, h: u64 }
const PL0: Pl = Pl { play: Play::Off, m: None, n: 0, x: 88_172_645_463_325_252, late: std::collections::VecDeque::new(), copies: 0, swap: false, since: 0, slot: 0, out: 0, h: 0 };
thread_local! { static PLAY: std::cell::RefCell<Pl> = const { std::cell::RefCell::new(PL0) }; }
/// from now on; -> (copies sent, arrivals that reached the engine, their digest)
pub fn play(p: Play) -> (u64, u64, u64) { PLAY.with(|c| { let mut c = c.borrow_mut(); let r = (c.copies, c.out, c.h); *c = Pl { play: p, m: gate(p == Play::Two), ..PL0 }; r }) }
/// a new golden pass has the tape's signatures again: a new gate
pub fn new_pass() { PLAY.with(|c| { let mut c = c.borrow_mut(); if let Some(m) = &c.m { println!("dip99 gate {}", m.record(0)); } c.m = gate(c.play == Play::Two); c.late.clear(); (c.swap, c.since, c.slot) = (false, c.n, 0); }) }
fn gate(on: bool) -> Option<ExecMerge> { if !on { return None; } Some(ExecMerge::new(vec![(MAIN, "kaldera-tx".into()), (BACK, "erpc-grpc-ams".into())], USER).unwrap()) }
/// one copy through the feed layer as `feed_once` does it -> what reaches the engine
fn feed_layer(m: Option<&ExecMerge>, feed: u16, u: UpdateTx, t: u64, recent: &mut arbx::rec::exec::Recent, ct: &FeedCounters, interest: &Interest) -> Vec<arbx::feeds::Arrival> {
    let (out, rx) = crossbeam_channel::unbounded();
    let rec = arbx::rec::Rec::off();
    let pass = |u: UpdateTx| match tx_stream_item(u, t, &rec, None, recent) { Some(it) => forward(feed, interest, &out, ct, None, &rec, &Fwd::default(), it), None => true };
    let mut pass = pass;
    assert!(match m { None => pass(u), Some(m) => m.take(feed, u, t, ct, pass) });
    rx.try_iter().filter_map(|e| if let Event::Tx(a) = e { Some(a) } else { None }).collect()
}
/// `fail`: a failed try of ours: (index, fee, error)
pub fn streams(a: arbx::feeds::Arrival, fail: Option<(u64, u64, &[u8])>) -> Vec<arbx::feeds::Arrival> {
    PLAY.with(|c| {
        let c = &mut *c.borrow_mut();
        if c.play == Play::Off { if let Some((i, fee, e)) = fail { arbx::feeds::own_fail_note(&a.tx.sig, Some(&a.tx.keys[0][..]), a.slot, i, fee, e); } return vec![a]; }
        // the tape gives every launch without a trade the signature 1111..: here each has its own (and its old one again on the way out)
        let sg = if a.tx.sig == [1; 64] { let mut g = [1u8; 64]; g[..8].copy_from_slice(&a.slot.to_be_bytes()); g[8..16].copy_from_slice(&a.exec.as_ref().unwrap().index.to_be_bytes()); g } else { a.tx.sig };
        let u = match (&a.exec, fail) {
            (Some(x), _) => { let mut u = update(sg, a.tx.keys[0], a.slot, x.index, &x.trades, &x.creates, None); let m = u.transaction.as_mut().unwrap().meta.as_mut().unwrap(); m.fee = x.fee; if x.mayhem { m.log_messages.push("Program log: Instruction: InitializeMayhemState".into()); } u }
            (None, Some((i, fee, e))) => { let mut u = update(a.tx.sig, a.tx.keys[0], a.slot, i, &[], &[], Some(e.to_vec())); u.transaction.as_mut().unwrap().meta.as_mut().unwrap().fee = fee; u }
            _ => unreachable!(),
        };
        let (interest, ct) = (arbx::snipe::pump_interest(), FeedCounters::default());
        let mut r = Default::default();
        c.n += 1;
        let mut v = Vec::new();
        // the second copies that are due, in each stream's own order
        while fail.is_none() && a.tx.keys[0] != USER && c.late.front().is_some_and(|l| l.0 <= c.n) { let l = c.late.pop_front().unwrap(); c.copies += 1; v.extend(feed_layer(c.m.as_ref(), l.1, l.2, l.3, &mut r, &ct, &interest)); }
        c.x ^= c.x << 13; c.x ^= c.x >> 7; c.x ^= c.x << 17;
        // the streams change places every 64 transactions, at a new slot (the golden gives our own transactions the made-up index 50 / 60 in the
        // middle of a slot's order; within a slot the gate compares the index of two streams' trades of one token)
        if a.slot > c.slot { c.slot = a.slot; if c.n >= c.since + 64 { (c.swap, c.since) = (!c.swap, c.n); } }
        let (first, second) = if c.swap { (BACK, MAIN) } else { (MAIN, BACK) };
        c.copies += 1;
        if c.play != Play::One { let due = (c.n + c.x % 30).max(c.late.back().map_or(0, |l| l.0)); c.late.push_back((due, second, u.clone(), a.t_rx + c.x % 60_000_000)); }
        v.extend(feed_layer(c.m.as_ref(), first, u, a.t_rx, &mut r, &ct, &interest));
        for a in v.iter_mut() { if a.tx.sig[16..] == [1; 48] { a.tx.sig = [1; 64]; } }
        for a in v.iter().filter(|a| a.tx.keys[0] != USER) {
            use std::hash::{Hash, Hasher};
            let mut h = std::collections::hash_map::DefaultHasher::new();
            (c.h, a.tx.sig.as_slice(), a.slot, &a.tx.keys, a.executed).hash(&mut h);
            if let Some(x) = &a.exec { (x.index, x.fee, x.ok, x.mayhem).hash(&mut h); for e in &x.trades { (e.mint, e.user, e.sol, e.tok, e.buy, e.vsol, e.vtok, e.fbps, e.cbps).hash(&mut h); } for e in &x.creates { (e.mint, e.user, e.creator).hash(&mut h); } }
            c.h = h.finish(); c.out += 1;
        }
        v
    })
}

/// the feed layer and the event loop's part for executed transactions (dipmode.rs: slot_now, on_arrival, then on_exec for an OK tx with pump events)
pub struct Rig { pub c: Ctx, pub m: Option<ExecMerge>, recent: Vec<arbx::rec::exec::Recent>, interest: Interest, ct: Vec<FeedCounters>,
    pub slot_now: u64, pub seen: u64, pub seq: u64 }
impl Rig {
    pub fn new(tag: &str, on: bool) -> Rig { Rig::with(tag, on, &RE_ON) }
    pub fn with(tag: &str, on: bool, extra: &[&str]) -> Rig {
        arbx::feeds::own_fail_watch(USER);
        Rig { c: Ctx::new(tag, extra), m: gate(on), recent: (0..4).map(|_| Default::default()).collect(), interest: arbx::snipe::pump_interest(),
            ct: ["kaldera", "turbo-kaldera", "kaldera-tx", "erpc-grpc-ams"].iter().map(|n| FeedCounters::named(n, "yellowstone-tx")).collect(), slot_now: 0, seen: 0, seq: 0 }
    }
    /// one copy from stream `feed`, received at `t`
    pub fn copy(&mut self, feed: u16, u: UpdateTx, t: u64) { for a in feed_layer(self.m.as_ref(), feed, u, t, &mut self.recent[feed as usize], &self.ct[feed as usize], &self.interest) { self.step(a); } }
    pub fn step(&mut self, a: arbx::feeds::Arrival) {
        self.seen += 1;
        self.slot_now = self.slot_now.max(a.slot);
        self.c.p.on_arrival(&a, self.slot_now);
        if let Some(x) = a.exec.clone().filter(|x| x.ok) { let ls = self.c.launches.clone(); self.c.p.on_exec(&a, &x, self.slot_now, move |m: &Pk| ls.get(m).cloned(), &|_| false, None); }
        self.c.drain();
    }
    pub fn sig(&mut self, slot: u64) -> [u8; 64] { self.seq += 1; let mut s = [0u8; 64]; s[..8].copy_from_slice(&self.seq.to_be_bytes()); s[8] = 0x99; s[9..17].copy_from_slice(&slot.to_be_bytes()); s }
    /// a transaction that both streams deliver at once (the others' trades that only set the scene: one stream)
    pub fn tx(&mut self, slot: u64, idx: u64, trades: Vec<TradeEvent>, creates: Vec<CreateEvent>) { let s = self.sig(slot); self.copy(MAIN, update(s, [0x77; 32], slot, idx, &trades, &creates, None), slot * 216 * MS + idx * 1_000); }
    pub fn token(&mut self, k: u8, s0: u64, ins: &[(Pk, f64)]) -> Tk {
        let mut tk = Tk::new(k);
        self.c.launches.insert(tk.mint, tk.launch.clone());
        let dev = tk.buy([0xC1u8; 32], S / 2);
        self.tx(s0, 1, vec![dev], vec![tk.create()]);
        for (n, (w, x)) in ins.iter().enumerate() { let e = tk.buy_tok(*w, t93::pct(*x)); self.tx(s0, 2 + n as u64, vec![e], vec![]); }
        tk
    }
    pub fn clock(&mut self, z: &mut Tk, from: u64, to: u64) { for s in from..=to { let e = z.buy([0x2F; 32], 1_000_000); self.tx(s, 900, vec![e], vec![]); } }
    /// a re-arm window on token `k`: G holds 8 %, BAD's 7 % dump in slot s0 + 2, armed in s0 + 5
    pub fn window(&mut self, k: u8, z: &mut Tk, s0: u64) -> (Tk, u64) {
        let mut t = self.token(k, s0, &[(BAD, 7.0), (G, 8.0)]);
        let d = t.sell_tok(BAD, t93::pct(7.0));
        self.tx(s0 + 2, 5, vec![d], vec![]);
        self.clock(z, s0 + 3, s0 + 5);
        let w = *self.c.p.armed.get(&t.mint).unwrap_or_else(|| panic!("no window: {:?}", self.c.recs.iter().rev().take(6).collect::<Vec<_>>()));
        (t, w)
    }
    fn sells(&self, m: &Pk) -> Vec<(u32, Option<u64>)> { self.c.cmds.iter().filter_map(|c| match c { Cmd::Sell { mint, round, known, .. } if mint == m => Some((*round, *known)), _ => None }).collect() }
}

/// OUR PRE-SEND BUY, landed once, delivered by both executed streams, `gap` ms apart, `first` first; other trades run between the two copies.
/// (tokens bought, tokens the position holds, buys booked, fills counted, fill records, the sales asked for)
fn our_buy(tag: &str, on: bool, first: u16, gap: u64) -> (u64, Option<u64>, usize, u64, usize, Vec<(u32, Option<u64>)>, Vec<String>) {
    let mut r = Rig::new(tag, on);
    let mut z = r.token(90, 1000, &[]);
    let (mut t, w) = r.window(3, &mut z, 1010);
    let sg = r.c.attempt(w, t.mint, 1015);
    let e = t.buy(USER, 290_000_000);
    let u = update(sg, USER, 1016, 4, &[e.clone()], &[], None);
    let t0 = 1016 * 216 * MS;
    let second = if first == MAIN { BACK } else { MAIN };
    r.copy(first, u.clone(), t0);
    // what the chain does between the two copies: one trade every 15 ms, a slot every 216 ms
    let mut k = 0;
    while (k + 1) * 15 <= gap { k += 1; let s = 1016 + k * 15 / 216; let e = z.buy([0x2F; 32], 1_000_000); r.tx(s, 10 + k, vec![e], vec![]); r.c.p.tick(r.slot_now, None); }
    r.copy(second, u, t0 + gap * MS);
    r.clock(&mut z, 1016 + gap / 216 + 1, 1016 + gap / 216 + 8);
    r.c.p.tick(r.slot_now, None); r.c.drain();
    let p = r.c.p.pos.get(&t.mint);
    let odd = r.c.lines.iter().filter(|l| l.contains("MERGED") || l.contains("AFTER THE EXIT")).cloned().collect();
    (e.tok, p.map(|p| p.tokens), p.map_or(0, |p| p.buys.len()), r.c.p.st.fills, r.c.evm("presend_live_fill", &t.mint).len(), r.sells(&t.mint), odd)
}

/// one landed buy = one fill, one position, one sale of the tokens bought, whichever stream is first and however far apart the copies are: with the
/// gate, and (defence in depth, `fill`) without it too
#[test]
fn dip99_our_buy_counts_once() {
    let _acct = ACCT_TESTS.lock().unwrap_or_else(|e| e.into_inner());
    let mut bad = Vec::new();
    for on in [true, false] {
        for gap in [0u64, 1, 10, 30, 60, 5_000] {
            for (first, n) in [(MAIN, "main first"), (BACK, "backup first")] {
                let (bought, held, buys, fills, recs, sells, odd) = our_buy(&format!("d99buy{on}{gap}{first}"), on, first, gap);
                let sold: u64 = sells.iter().map(|s| s.1.unwrap_or(0)).sum();
                println!("dip99 buy, gate {}, {n}, copies {gap} ms apart: bought {bought}, position {held:?} in {buys} buy(s), fills counted {fills}, fill records {recs}, sales asked {sells:?} = {:.2}x the tokens{}", if on { "on" } else { "OFF" },
                    sold as f64 / bought as f64, if odd.is_empty() { String::new() } else { format!(" | {}", odd.join(" | ").trim()) });
                if (buys, fills, recs, sold, odd.len()) != (1, 1, 1, bought, 0) { bad.push(format!("gate {on} {n} {gap} ms")); }
            }
        }
    }
    assert!(bad.is_empty(), "counted more than once: {bad:?}");
}

/// without the gate a second copy leaves its own line and record; a fill that a status read opened (the feed was blind) is closed for a third copy too
#[test]
fn dip99_a_signature_is_booked_once_without_the_gate() {
    let _acct = ACCT_TESTS.lock().unwrap_or_else(|e| e.into_inner());
    let mut r = Rig::new("d99guard", false);
    let mut z = r.token(90, 1000, &[]);
    let (mut t, w) = r.window(3, &mut z, 1010);
    let sg = r.c.attempt(w, t.mint, 1015);
    let e = t.buy(USER, 290_000_000);
    // the same signature in three slots (a dropped block), one stream
    for (s, i) in [(1016, 4), (1017, 40), (1018, 2)] { r.copy(MAIN, update(sg, USER, s, i, &[e.clone()], &[], None), s * 216 * MS); }
    let p = r.c.p.pos.get(&t.mint).unwrap();
    assert_eq!((p.tokens, p.buys.len(), p.merged, p.land.0, r.c.p.st.fills, r.c.evm("presend_live_fill", &t.mint).len(), r.c.evm("presend_live_fill_again", &t.mint).len()), (e.tok, 1, 0, 1016, 1, 1, 2));
    assert!(r.c.lines.iter().any(|l| l.contains("PRESEND LIVE FILL AGAIN")));
}

/// TWO DIFFERENT signatures that both fill are two buys: merged as ever, with the gate and without it
#[test]
fn dip99_two_real_fills_still_merge() {
    let _acct = ACCT_TESTS.lock().unwrap_or_else(|e| e.into_inner());
    for on in [true, false] {
        let mut r = Rig::new(&format!("d99two{on}"), on);
        let mut z = r.token(90, 1000, &[]);
        let (mut t, w) = r.window(3, &mut z, 1010);
        let (s1, s2) = (r.c.attempt(w, t.mint, 1015), r.c.attempt(w, t.mint, 1015));
        let (e1, e2) = (t.buy(USER, 290_000_000), t.buy(USER, 290_000_000));
        let t0 = 1016 * 216 * MS;
        let (u1, u2) = (update(s1, USER, 1016, 4, &[e1.clone()], &[], None), update(s2, USER, 1016, 9, &[e2.clone()], &[], None));
        r.copy(MAIN, u1.clone(), t0); r.copy(MAIN, u2.clone(), t0 + MS); r.copy(BACK, u1, t0 + 2 * MS); r.copy(BACK, u2, t0 + 3 * MS);
        let p = r.c.p.pos.get(&t.mint).unwrap();
        assert_eq!((p.tokens, p.buys.len(), p.merged, r.c.p.st.fills, r.c.lines.iter().filter(|l| l.contains("FILL MERGED")).count()), (e1.tok + e2.tok, 2, 1, 2, 1), "gate {on}");
        r.clock(&mut z, 1017, 1025); r.c.p.tick(r.slot_now, None); r.c.drain();
        assert_eq!(r.sells(&t.mint), [(1, Some(e1.tok + e2.tok))]);
    }
}

/// OUR SALE, a FAILED TRY, SOMEONE ELSE'S TRADES and OUR FAILED BUY of another window kind: once, in both orders, 0 to 60 ms and 5 s apart
#[test]
fn dip99_our_sale_failed_tries_and_others_trades_count_once() {
    let _acct = ACCT_TESTS.lock().unwrap_or_else(|e| e.into_inner());
    // (sale landings booked, their records, curve P&L), (tries landed, their records, fees), the token balance of the other wallet, the trades on our tape
    type Got = ((usize, usize, i64), (u64, usize, u64), i64, usize);
    let run = |on: bool, copies: &[u16], gap: u64| -> Got {
        let mut r = Rig::new(&format!("d99rest{on}{gap}{}", copies.iter().map(|c| c.to_string()).collect::<String>()), on);
        let mut z = r.token(90, 1000, &[]);
        let (mut t, w) = r.window(3, &mut z, 1010);
        let both = |r: &mut Rig, u: UpdateTx, z: &mut Tk| {
            let t0 = u.slot * 216 * MS;
            r.copy(copies[0], u.clone(), t0);
            if gap >= 1_000 { r.clock(z, u.slot + 1, u.slot + gap / 216); }
            for f in &copies[1..] { r.copy(*f, u.clone(), t0 + gap * MS); }
        };
        // a try of ours fails; one that fills; a stranger buys 5 % right behind; our sale
        let (s1, s2) = (r.c.attempt(w, t.mint, 1015), r.c.attempt(w, t.mint, 1015));
        let mut u = update(s1, USER, 1016, 3, &[], &[], Some(custom(6002))); u.transaction.as_mut().unwrap().meta.as_mut().unwrap().fee = 12_345;
        both(&mut r, u, &mut z);
        let s = 1016 + if gap >= 1_000 { 24 } else { 0 };
        let e = t.buy(USER, 290_000_000);
        // (the fill itself: one copy, its own test is above)
        r.copy(copies[0], update(s2, USER, s, 5, &[e.clone()], &[], None), s * 216 * MS + MS);
        let other = t.buy_tok(X, t93::pct(5.0));
        let sg = r.sig(s); both(&mut r, update(sg, X, s, 6, &[other], &[], None), &mut z);
        let s = s + if gap >= 1_000 { 24 } else { 1 };
        let sale = t.sell_tok(USER, e.tok); let sg = r.sig(s); both(&mut r, update(sg, USER, s, 7, &[sale], &[], None), &mut z);
        r.c.drain();
        let p = r.c.p.pos.get(&t.mint).expect("the position waits for the sale's answer");
        ((p.sell_lands.len(), r.c.evm("presend_live_sell_land", &t.mint).len(), p.curve_pnl().unwrap()),
         (r.c.p.st.landed.values().sum(), r.c.evm("presend_attempt_land", &t.mint).iter().filter(|x| x["res"] != "ok").count(), r.c.p.st.fees), r.c.p.det.bal(&t.mint, &X),
         r.c.evm("presend_live_tape", &t.mint).len())
    };
    for gap in [0u64, 1, 10, 30, 60, 5_000] {
        let one = run(false, &[MAIN], gap);
        assert_eq!((one.0 .0, one.0 .1, one.2, one.3), (1, 1, t93::pct(5.0) as i64, 3), "one stream: {one:?}");
        for c in [[MAIN, BACK], [BACK, MAIN]] {
            let two = run(true, &c, gap);
            assert_eq!(two, one, "{c:?} {gap} ms");
        }
        let raw = run(false, &[MAIN, BACK], gap);
        println!("dip99 rest, {gap} ms: one stream {one:?} = two with the gate; two WITHOUT it {raw:?}");
        assert!(raw.0 .0 == 2 && raw.0 .2 != one.0 .2 && raw.2 == 2 * one.2, "what the gate is for: {raw:?}");
    }
}

/// TRIES OF OTHER KINDS: a T2 window's and BOTH's (SEER + the rivals' record), each filled once and booked once in its own arm's counts
#[test]
fn dip99_other_kinds_tries_count_once() {
    let _acct = ACCT_TESTS.lock().unwrap_or_else(|e| e.into_inner());
    let run = |on: bool, copies: &[u16]| -> (u64, u64, usize, usize, Option<u64>, u64) {
        let mut r = Rig::new(&format!("d99both{on}{}", copies.len() * 10 + copies[0] as usize), on);
        r.c.live(r#""sr1_cooldown": 0"#);
        let mut z = r.token(90, 1000, &[]);
        let mut t = r.token(3, 1010, &[(BAD, 7.0), (G, 8.0)]);
        r.clock(&mut z, 1011, 1013); r.c.both(&t.mint, 1013); r.clock(&mut z, 1014, 1014); r.c.yes(&t.mint, 1013); r.clock(&mut z, 1015, 1015);
        let w = *r.c.p.armed.get(&t.mint).unwrap_or_else(|| panic!("no window: {:?}", r.c.recs.iter().rev().take(8).collect::<Vec<_>>()));
        let sg = r.c.attempt(w, t.mint, 1015);
        let e = t.buy(USER, 480_000_000);
        for (k, f) in copies.iter().enumerate() { r.copy(*f, update(sg, USER, 1016, 4, &[e.clone()], &[], None), 1016 * 216 * MS + k as u64 * 5 * MS); }
        r.c.drain();
        let p = r.c.p.pos.get(&t.mint).unwrap();
        (r.c.p.st.fills, r.c.x().n.fills, r.c.evm("presend_live_fill", &t.mint).len(), p.buys.len(), Some(p.tokens), e.tok)
    };
    let one = run(false, &[MAIN]);
    assert_eq!((one.2, one.3, one.4), (1, 1, Some(one.5)), "{one:?}");
    for c in [[MAIN, BACK], [BACK, MAIN]] { assert_eq!(run(true, &c), one); }
    assert_eq!(run(false, &[MAIN, BACK]), one, "without the gate: the guard in `fill`");
}

/// THE GOLDEN PLAYED THROUGH THE STREAMS: 312 recorded tokens with our fills and failed tries; every line, record, chain command, shadow record and total
///  * one stream, as real protobuf messages: dip63's digest (so the messages are true to the arrivals the golden makes itself)
///  * TWO streams through the gate, second copies up to 30 transactions late, the streams changing places: THE SAME DIGEST
///  * two streams without the gate: another one (the test sees a double count)
#[test]
fn dip99_golden_two_streams_equal_one() {
    let _acct = ACCT_TESTS.lock().unwrap_or_else(|e| e.into_inner());
    arbx::feeds::own_fail_watch(USER);
    let rt = tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap();
    let _g = rt.enter();
    let mut got = Vec::new();
    for p in [Play::Off, Play::One, Play::Two, Play::TwoNoGate] {
        // the engine's 30 ms stops of a window run on the wall clock: with the streams' work between two transactions of a debug build one of them can
        // fall inside the pass. So up to 5 passes until one is the golden's (a double count or a lost transaction never makes the same digest)
        for n in 1..=if p == Play::TwoNoGate || cfg!(debug_assertions) { 1 } else { 5 } {
            play(p);
            let l = golden_ra_lines(CTL_R124ISH).expect("testdata/presend_parity.json");
            let (copies, out, h) = play(Play::Off);
            let (d, lines, arms, fills) = ra_digest(&l);
            println!("dip99 golden {p:?}, pass {n}: {lines} lines, {arms} re-arm arms, {fills} re-arm fills, sha256 {} | {copies} copies sent, {out} of others reached the engine, their digest {h:016x}", &d[..16]);
            if let Ok(dir) = std::env::var("DIP99_DUMP") { for (t, x) in &l { let _ = std::fs::write(format!("{dir}/g99_{p:?}_{t}.txt"), x.join("\n")); } }
            // (whatever the clock did: the others' transactions, each once, in the tape's order)
            if n > 1 { assert_eq!((got.pop().map(|g: (String, u64, u64, u64)| (g.1, g.3))), Some((h, out))); }
            let ok = d == DIP63_GOLDEN_RA;
            got.push((d, h, copies, out));
            if ok { break; }
        }
    }
    assert_eq!((got[2].1, got[2].3), (got[1].1, got[1].3), "two streams through the gate: the same arrivals in the same order");
    assert!(got[2].2 > 190_000 && got[3].3 > got[1].3 * 3 / 2, "{got:?}");
    assert_ne!(got[3].0, DIP63_GOLDEN_RA);
    if cfg!(debug_assertions) { return; } // (too slow for the 30 ms stops: `cargo test --release`)
    assert_eq!(got[0].0, DIP63_GOLDEN_RA, "the hook is off: the golden's own arrivals");
    assert_eq!(got[1].0, DIP63_GOLDEN_RA, "one stream as messages");
    assert_eq!(got[2].0, DIP63_GOLDEN_RA, "two streams through the gate");
}

// ---- every executed stream dead: an open position, tries on their way --------------------------------------------------------------------------
/// THE CHAIN behind a local HTTP JSON-RPC, the sender included (`sendTransaction`): a sale lands `LAND_MS` after it was handed over; no stream shows it
struct Chain { held: AtomicU64, slot: AtomicU64, sent: Mutex<Vec<(Instant, arbx::tx::Tx, Vec<u8>)>>, asked: Mutex<Vec<String>>, refuse: AtomicU64 }
const LAND_MS: u128 = 250;
impl Chain {
    async fn serve(held: u64, slot: u64) -> (Arc<Chain>, String) {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        let c = Arc::new(Chain { held: AtomicU64::new(held), slot: AtomicU64::new(slot), sent: Default::default(), asked: Default::default(), refuse: AtomicU64::new(0) });
        let l = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = format!("http://{}", l.local_addr().unwrap());
        let me = c.clone();
        tokio::spawn(async move { while let Ok((mut s, _)) = l.accept().await { let me = me.clone(); tokio::spawn(async move {
            let (mut buf, mut tmp) = (Vec::new(), [0u8; 8192]);
            loop {
                let n = s.read(&mut tmp).await.unwrap_or(0); if n == 0 { return; }
                buf.extend_from_slice(&tmp[..n]);
                let Some(h) = buf.windows(4).position(|w| w == b"\r\n\r\n") else { continue };
                let len = String::from_utf8_lossy(&buf[..h]).to_ascii_lowercase().lines().find_map(|l| l.strip_prefix("content-length:").map(|v| v.trim().parse::<usize>().unwrap_or(0))).unwrap_or(0);
                if buf.len() < h + 4 + len { continue; }
                let q: serde_json::Value = serde_json::from_slice(&buf[h + 4..h + 4 + len]).unwrap_or_default();
                buf.drain(..h + 4 + len);
                let b = me.answer(q["method"].as_str().unwrap_or(""), &q["params"], &q["id"]).to_string();
                if s.write_all(format!("HTTP/1.1 200 OK\r\ncontent-type: application/json\r\ncontent-length: {}\r\n\r\n{b}", b.len()).as_bytes()).await.is_err() { return; }
            }
        }); } });
        (c, url)
    }
    /// sales that landed: the first one took everything
    fn landed(&self) -> bool { self.sent.lock().unwrap().iter().any(|s| s.0.elapsed().as_millis() >= LAND_MS) }
    fn answer(&self, m: &str, p: &serde_json::Value, id: &serde_json::Value) -> serde_json::Value {
        use base64::Engine as _;
        self.asked.lock().unwrap().push(m.to_string());
        let slot = self.slot.fetch_add(1, Ordering::SeqCst);
        let ctx = serde_json::json!({"slot": slot});
        let r = match m {
            "sendTransaction" => {
                if self.refuse.load(Ordering::SeqCst) > 0 { self.refuse.fetch_sub(1, Ordering::SeqCst); return serde_json::json!({"jsonrpc": "2.0", "id": id, "error": {"code": -32000, "message": "the lane is down"}}); }
                let raw = base64::engine::general_purpose::STANDARD.decode(p[0].as_str().unwrap()).unwrap();
                let tx = arbx::tx::parse_wire(&raw).unwrap().0;
                let sig = bs58::encode(tx.sig).into_string();
                self.sent.lock().unwrap().push((Instant::now(), tx, raw));
                serde_json::json!(sig)
            }
            "getAccountInfo" => { let n = if self.landed() { 0 } else { self.held.load(Ordering::SeqCst) };
                serde_json::json!({"context": ctx, "value": {"data": [base64::engine::general_purpose::STANDARD.encode(n.to_le_bytes()), "base64"], "owner": "x", "lamports": 1, "executable": false}}) }
            "getSignatureStatuses" => { let ok = self.landed(); serde_json::json!({"context": ctx, "value": [if ok { serde_json::json!({"slot": slot, "err": null, "confirmationStatus": "processed"}) } else { serde_json::Value::Null }]}) }
            "getTransaction" => serde_json::json!({"slot": slot, "meta": {"err": null, "fee": 5000, "preBalances": [1_000_000_000u64], "postBalances": [1_250_000_000u64]}}),
            _ => serde_json::Value::Null,
        };
        serde_json::json!({"jsonrpc": "2.0", "id": id, "result": r})
    }
}
/// the run's own chain work instead of the tests' queue: its sell path = the fake sender, its RPC = the fake chain
async fn real_work(r: &mut Rig, url: &str) -> tokio::sync::mpsc::UnboundedReceiver<Msg> {
    let c: arbx::config::SendPath = toml::from_str(&format!("name = \"staked-rpc\"\nkind = \"rpc\"\nurl = \"{url}\"\n")).unwrap();
    let (paths, notes) = send::Paths::new(&[c], send::PathsOpts::default(), arbx::rec::Rec::off(), false).await.unwrap();
    assert!(notes.is_empty(), "{notes:?}");
    let (mtx, mrx) = tokio::sync::mpsc::unbounded_channel();
    let p = &mut r.c.p;
    (p.path, p.rpc, p.mtx, p.q) = (Some(paths.list[0].clone()), Arc::new(rpc::Rpc::new(url.into())), mtx, None);
    mrx
}
/// the event loop without a single message of any stream, `ms` long or until `done`; `slots`: the slot clock goes on (another company's stream), else it
/// stands still. -> how long it ran
async fn silent_loop(r: &mut Rig, mrx: &mut tokio::sync::mpsc::UnboundedReceiver<Msg>, ms: u64, slots: bool, done: impl Fn(&Rig) -> bool) -> u64 {
    let (t, s0) = (Instant::now(), r.slot_now);
    while (t.elapsed().as_millis() as u64) < ms && !done(r) {
        while let Ok(m) = mrx.try_recv() { if let Msg::Ps(m) = m { r.c.p.on_msg(m, &|_| false); } }
        blockhash();
        if slots { r.slot_now = s0 + t.elapsed().as_millis() as u64 / 216; }
        r.c.p.tick(r.slot_now, None);
        r.c.drain();
        tokio::time::sleep(Duration::from_millis(2)).await;
    }
    t.elapsed().as_millis() as u64
}
struct Globals<'a>(#[allow(dead_code)] std::sync::MutexGuard<'a, ()>, #[allow(dead_code)] std::sync::MutexGuard<'a, ()>);
impl Drop for Globals<'_> { fn drop(&mut self) { *BLOCKHASH_CACHE.lock().unwrap() = None; } }
fn globals() -> Globals<'static> {
    let g = Globals(crate::audit_tests::BH_GLOBALS.lock().unwrap_or_else(|e| e.into_inner()), ACCT_TESTS.lock().unwrap_or_else(|e| e.into_inner()));
    blockhash();
    g
}
/// what the run's refresher does over RPC all the time, whatever the streams do
fn blockhash() { *BLOCKHASH_CACHE.lock().unwrap() = Some(([7u8; 32], Instant::now(), 1_000)); }
/// what the sale's instruction sells: (its amount), and that its accounts name the token
fn sells_of(tx: &arbx::tx::Tx, mint: &Pk) -> Option<u64> {
    let i = tx.ixs.iter().find(|i| tx.keys[i.program as usize] == *arbx::snipe::PUMP)?;
    if !i.accounts.iter().any(|a| tx.keys[*a as usize] == *mint) { return None; }
    Some(u64::from_le_bytes(i.data[8..16].try_into().unwrap()))
}

/// AN OPEN POSITION, then every stream dead (not one message, the slot clock stands): the 125 ms timer sells at once, the sale goes out with the
/// cached blockhash and is confirmed over RPC alone; also when the sender refuses it twice
#[tokio::test(flavor = "multi_thread", worker_threads = 3)]
async fn dip99_blind_with_an_open_position() {
    let _g = globals();
    for refuse in [0u64, 2] {
        let mut r = Rig::with(&format!("d99blind{refuse}"), true, &["--presend-live-rearm", "on", "--presend-live-rearm-size-sol", "0.3", "--presend-live-exit-ms", "125"]);
        let mut z = r.token(90, 1000, &[]);
        let (mut t, w) = r.window(3, &mut z, 1010);
        let sg = r.c.attempt(w, t.mint, 1015);
        let e = t.buy(USER, 290_000_000);
        let (c, url) = Chain::serve(e.tok, 1_020).await;
        c.refuse.store(refuse, Ordering::SeqCst);
        let mut mrx = real_work(&mut r, &url).await;
        let t0 = Instant::now();
        r.copy(BACK, update(sg, USER, 1016, 4, &[e.clone()], &[], None), 1016 * 216 * MS);
        assert_eq!(r.c.p.pos[&t.mint].tokens, e.tok);
        // ... and now nothing comes any more
        let m = t.mint;
        let ms = silent_loop(&mut r, &mut mrx, 15_000, false, |r| !r.c.p.pos.contains_key(&m)).await;
        let sent = c.sent.lock().unwrap();
        let exit = r.c.last("presend_live_exit", &m);
        println!("dip99 blind, open position, the sender refuses {refuse} time(s): exit {} , the first sale handed over {} ms after the fill, {} sale(s) sent, the position closed after {ms} ms; RPC asked {:?}",
            exit["why"], sent.first().map_or(0, |s| s.0.duration_since(t0).as_millis()), sent.len(), { let mut a = c.asked.lock().unwrap().clone(); a.sort(); a.dedup(); a });
        assert!(!r.c.p.pos.contains_key(&m), "still open after {ms} ms: {:?}", r.c.lines.iter().rev().take(5).collect::<Vec<_>>());
        assert_eq!((sent.len(), sells_of(&sent[0].1, &m)), (1, Some(e.tok)), "one sale, of the tokens bought");
        assert_eq!(exit["why"], "time-ms");
        let first = sent[0].0.duration_since(t0).as_millis() as u64;
        assert!((125..if refuse == 0 { 400 } else { 2_500 }).contains(&first) && ms < 6_000, "sent after {first} ms, closed after {ms} ms");
        assert_eq!((r.c.p.st.fills, r.c.p.st.unsold), (1, 0));
    }
}

/// TRIES ON THEIR WAY, then every executed stream dead: one of them landed and nobody saw it
///  * the slot clock of another company's stream goes on (24 Dec): 3 slots past their deadline they are "unseen", the token account is read over RPC,
///    the tokens found are sold; nothing landed: nothing is sold
///  * NOTHING goes on, not even slots: "unseen" after 6 s, but the window ends by slots only: the account is read, and the tokens sold, once any
///    stream brings a new slot
#[tokio::test(flavor = "multi_thread", worker_threads = 3)]
async fn dip99_blind_with_tries_on_their_way() {
    let _g = globals();
    for (slots, landed) in [(true, true), (true, false), (false, true)] {
        let mut r = Rig::with(&format!("d99way{slots}{landed}"), true, &["--presend-live-rearm", "on", "--presend-live-rearm-size-sol", "0.3", "--presend-live-exit-ms", "125"]);
        let mut z = r.token(90, 1000, &[]);
        let (mut t, w) = r.window(3, &mut z, 1010);
        let sg = [r.c.attempt(w, t.mint, 1015), r.c.attempt(w, t.mint, 1015), r.c.attempt(w, t.mint, 1015)];
        let e = t.buy(USER, 290_000_000);
        let (c, url) = Chain::serve(if landed { e.tok } else { 0 }, 1_020).await;
        let mut mrx = real_work(&mut r, &url).await;
        let m = t.mint;
        let sales = |c: &Chain| -> Vec<(Instant, Option<u64>)> { c.sent.lock().unwrap().iter().map(|s| (s.0, sells_of(&s.1, &m))).filter(|s| s.1.is_some()).collect() };
        let done = |r: &Rig| r.c.p.st.orphans == 1 && !r.c.p.pos.contains_key(&m);
        let t0 = Instant::now();
        let mut ms = silent_loop(&mut r, &mut mrx, 9_000, slots, |r| landed && done(r)).await;
        let unseen = r.c.evm("presend_attempt_land", &m).iter().filter(|x| x["res"] == "unseen").count();
        assert_eq!((unseen, r.c.p.pos.len()), (3, 0), "slots {slots}");
        if !slots {
            println!("dip99 blind, not even a slot: 3 unseen after 6 s, sales after 9 s: {}; now a stream comes back", sales(&c).len());
            assert!(sales(&c).is_empty() && r.c.p.st.orphans == 0);
            let s = 1015 + 9_000 / 216; c.slot.store(s + 2, Ordering::SeqCst); r.clock(&mut z, s, s);
            ms = 9_000 + silent_loop(&mut r, &mut mrx, 5_000, true, done).await;
        }
        let sold = sales(&c);
        println!("dip99 blind, 3 tries on their way, one landed: {landed}, the slot clock goes on: {slots}: {unseen} unseen, orphans {}, sales {:?}, over after {ms} ms", r.c.p.st.orphans,
            sold.iter().map(|s| (s.0.duration_since(t0).as_millis(), s.1)).collect::<Vec<_>>());
        if !landed { assert!(sold.is_empty() && r.c.p.st.orphans == 0); continue; }
        assert_eq!((r.c.p.st.orphans, sold.len(), sold[0].1, r.c.p.pos.len()), (1, 1, Some(e.tok), 0));
        if slots {
            // THE STREAM COMES BACK and first tells of the buy that was found and sold meanwhile (an own landing still counts 12 slots back), from both:
            // booked once. (As with one stream before dip99: its tokens are sold once more, a sale that can only fail on the chain)
            let at = r.slot_now * 216 * MS;
            r.copy(BACK, update(sg[1], USER, r.slot_now - 5, 4, &[e.clone()], &[], None), at);
            r.copy(MAIN, update(sg[1], USER, r.slot_now - 5, 4, &[e.clone()], &[], None), at + 3 * MS);
            silent_loop(&mut r, &mut mrx, 3_000, true, |_| false).await;
            let rz: Vec<_> = r.c.evm("presend_live_realized", &m);
            println!("dip99 blind, the buy is told late: fills {}, open {}, sales {}, realized {:?}", r.c.p.st.fills, r.c.p.pos.len(), sales(&c).len(), rz.iter().map(|x| (x["pid"].clone(), x["pnl"].clone(), x["buys_found"].clone())).collect::<Vec<_>>());
            assert!(r.c.p.pos.is_empty() && r.c.p.st.fills == 1 && sales(&c).len() <= 2);
        }
    }
}

/// THE STREAMS' WATCH in the engine: the records it writes, with what is open and on its way
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn dip99_the_watch_writes_its_records() {
    let _g = globals();
    let feed = |n: &str, k: &str, u: &str| -> arbx::config::Feed { toml::from_str(&format!("name = \"{n}\"\nkind = \"{k}\"\nurl = \"{u}\"\nenabled = true\n")).unwrap() };
    let feeds = vec![feed("kaldera", "yellowstone-deshred", "http://a.ck.test:1"), feed("kaldera-tx", "yellowstone-tx", "http://a.ck.test:1"), feed("erpc", "jito-entries", "http://s.other.test:1"), feed("erpc-grpc-ams", "yellowstone-tx", "http://g.other.test:1")];
    let (tx, _rx) = crossbeam_channel::unbounded();
    let f = arbx::feeds::start_merged(&feeds, Arc::new(arbx::snipe::pump_interest()), tx, Arc::new(AtomicBool::new(true)), &tokio::runtime::Handle::current(), &arbx::rec::Rec::off(), None, USER).unwrap();
    let m = f.merge.clone().unwrap();
    let mut r = Rig::new("d99watch", true);
    let mut z = r.token(90, 1000, &[]);
    let (t, w) = r.window(3, &mut z, 1010);
    let _ = r.c.attempt(w, t.mint, 1015);
    let p = std::env::temp_dir().join(format!("dip99_watch_{}.jsonl", std::process::id()));
    let _ = std::fs::remove_file(&p);
    let log = DipLog::open(Some(p.display().to_string())).unwrap();
    let t0 = arbx::feeds::clock::now_ns();
    let mut wt = arbx::feeds::watch::Watch::new(&feeds, t0).unwrap();
    let mut n = 0u64;
    for ms in (0..12_000u64).step_by(20) {
        let now = t0 + ms * MS;
        // Constant-K's two streams are silent from 3 s to 8 s, everything from 9 s to 11 s
        let (ck, other) = (!(3_000..8_000).contains(&ms) && !(9_000..11_000).contains(&ms), !(9_000..11_000).contains(&ms));
        for (i, on) in [(0, ck), (2, other)] { if on { f.counters[i].last_msg_ns.store(now, Ordering::Relaxed); } }
        for (i, on) in [(1u16, ck), (3, other)] { if on { n += 1; assert!(m.take(i, update(r.sig(n), [0x77; 32], 2_000 + ms / 216, n, &[], &[], None), now, &f.counters[i as usize], |_| true)); } }
        pslive::ps43::feed_round99(&mut wt, &f, Some(&r.c.p), &log, now);
    }
    log.w(m.record(t0));
    drop(log);
    let v: Vec<serde_json::Value> = std::fs::read_to_string(&p).unwrap().lines().map(|l| serde_json::from_str(l).unwrap()).collect();
    let _ = std::fs::remove_file(&p);
    for x in &v { println!("dip99 record {x}"); }
    let k = |x: &serde_json::Value| format!("{} {} {}", x["phase"].as_str().unwrap_or("-"), x["kind"].as_str().unwrap_or("-"), x["executed_by"].as_str().unwrap_or("-"));
    assert_eq!(v.iter().filter(|x| x["ev"] == "presend_live_feed_stall").map(k).collect::<Vec<_>>(), ["start backup_only erpc-grpc-ams", "start company_silent erpc-grpc-ams", "end backup_only kaldera-tx",
        "end company_silent kaldera-tx", "start exec_none -", "end exec_none kaldera-tx"]);
    assert_eq!((v[0]["armed"].as_u64(), v[0]["tries_in_flight"].as_u64(), v[0]["open"].as_u64(), v[0]["who"].as_str()), (Some(1), Some(1), Some(0), Some("kaldera-tx")));
    assert!((1_500..1_560).contains(&v[0]["silent_ms"].as_u64().unwrap()) && (5_000..5_060).contains(&v[2]["dur_ms"].as_u64().unwrap()));
    assert_eq!(v.last().unwrap()["ev"], "exec_merge");
}

/// THE CONFIG: the lines of BUILD.md in the run's own config format. The backup on: the gate and the watch exist; off (today): neither, also with
/// the second shred location on; P32, GD and the gate all take the first executed stream as the main one
#[test]
fn dip99_config_lines() {
    let today = r#"
[[feed]]
name = "kaldera"
kind = "yellowstone-deshred"
url = "https://kaldera-amsterdam.constant-k.com:8443"
token_env = "KALDERA_TOKEN"
token_header = "x-token"
account_include = ["6EF8rrecthR5Dkzon8Nwu78hRvfCKubJ14M5uBEwF6P"]

[[feed]]
name = "kaldera-tx"
kind = "yellowstone-tx"
url = "https://kaldera-amsterdam.constant-k.com:8443"
token_env = "KALDERA_TOKEN"
token_header = "x-token"
account_include = ["6EF8rrecthR5Dkzon8Nwu78hRvfCKubJ14M5uBEwF6P"]

[[feed]]
name    = "erpc-grpc-ams"
enabled = ENABLED
kind    = "yellowstone-tx"
url     = "https://grpc-ams1.erpc.global"
account_include = ["6EF8rrecthR5Dkzon8Nwu78hRvfCKubJ14M5uBEwF6P"]
"#;
    let fra = r#"
[[feed]]
name = "kaldera-fra"
enabled = true
kind = "yellowstone-deshred"
url = "https://kaldera-frankfurt.constant-k.com:8443"
token_env = "KALDERA_TOKEN"
token_header = "x-token"
account_include = ["6EF8rrecthR5Dkzon8Nwu78hRvfCKubJ14M5uBEwF6P"]
"#;
    for (backup, second) in [(false, false), (false, true), (true, false), (true, true)] {
        let f: crate::Probe = toml::from_str(&format!("{}{}", today.replace("ENABLED", if backup { "true" } else { "false" }), if second { fra } else { "" })).unwrap();
        let ex: Vec<(u16, String)> = f.feeds.iter().filter(|f| f.enabled).enumerate().filter(|(_, f)| f.kind == arbx::config::FeedKind::YellowstoneTx).map(|(i, f)| (i as u16, f.name.clone())).collect();
        assert_eq!((ExecMerge::new(ex.clone(), USER).is_some(), arbx::feeds::watch::Watch::new(&f.feeds, 1).is_some()), (backup, backup));
        assert_eq!(ex[0], (1, "kaldera-tx".to_string()));
    }
}
