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
use arbx::feeds::{forward, Event, FeedCounters, Fwd, Interest};
use t93::{Ctx, Tk};

const USER: Pk = [0x5Au8; 32];
const S: u64 = 1_000_000_000;
const MS: u64 = 1_000_000;
const G: Pk = [0xA1u8; 32];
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

/// the feed layer and the event loop's part for executed transactions (dipmode.rs: slot_now, on_arrival, then on_exec for an OK tx with pump events)
pub struct Rig { pub c: Ctx, rec: arbx::rec::Rec, recent: Vec<arbx::rec::exec::Recent>, interest: Interest, ct: Vec<FeedCounters>, out: crossbeam_channel::Sender<Event>, rx: crossbeam_channel::Receiver<Event>,
    pub slot_now: u64, pub seen: u64, pub seq: u64 }
impl Rig {
    pub fn new(tag: &str) -> Rig {
        arbx::feeds::own_fail_watch(USER);
        let (out, rx) = crossbeam_channel::unbounded();
        Rig { c: Ctx::new(tag, &RE_ON), rec: arbx::rec::Rec::off(), recent: (0..4).map(|_| Default::default()).collect(), interest: arbx::snipe::pump_interest(),
            ct: ["kaldera", "turbo-kaldera", "kaldera-tx", "erpc-grpc-ams"].iter().map(|n| FeedCounters::named(n, "yellowstone-tx")).collect(), out, rx, slot_now: 0, seen: 0, seq: 0 }
    }
    /// one copy from stream `feed`, received at `t`
    pub fn copy(&mut self, feed: u16, u: UpdateTx, t: u64) {
        if let Some(it) = tx_stream_item(u, t, &self.rec, None, &mut self.recent[feed as usize]) { forward(feed, &self.interest, &self.out, &self.ct[feed as usize], None, &self.rec, &Fwd::default(), it); }
        let evs: Vec<Event> = self.rx.try_iter().collect();
        for ev in evs { if let Event::Tx(a) = ev { self.step(a); } }
    }
    fn step(&mut self, a: arbx::feeds::Arrival) {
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
fn our_buy(tag: &str, first: u16, gap: u64) -> (u64, Option<u64>, usize, u64, usize, Vec<(u32, Option<u64>)>, Vec<String>) {
    let mut r = Rig::new(tag);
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

/// one landed buy = one fill, one position, one sale of the tokens bought, whichever stream is first and however far apart the copies are
#[test]
fn dip99_our_buy_counts_once() {
    let _acct = ACCT_TESTS.lock().unwrap_or_else(|e| e.into_inner());
    let mut bad = Vec::new();
    for gap in [0u64, 1, 10, 30, 60, 5_000] {
        for (first, n) in [(MAIN, "main first"), (BACK, "backup first")] {
            let (bought, held, buys, fills, recs, sells, odd) = our_buy(&format!("d99buy{gap}{first}"), first, gap);
            let sold: u64 = sells.iter().map(|s| s.1.unwrap_or(0)).sum();
            println!("dip99 buy, {n}, copies {gap} ms apart: bought {bought}, position {held:?} in {buys} buy(s), fills counted {fills}, fill records {recs}, sales asked {sells:?} = {:.2}x the tokens{}", sold as f64 / bought as f64,
                if odd.is_empty() { String::new() } else { format!(" | {}", odd.join(" | ").trim().to_string()) });
            if (buys, fills, recs, sold) != (1, 1, 1, bought) { bad.push(format!("{n} {gap} ms")); }
        }
    }
    assert!(bad.is_empty(), "counted more than once: {bad:?}");
}
