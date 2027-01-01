// =====================================================================================================================
// dip115 tests: THE POOLS' BUYING AND SELLING (ps122_mk2plive.rs). No network: what is signed goes to a list, the stream's side is played here. What the chain does with the check: dip115_mk2p_svm.rs (LiteSVM). What only a
// server can show (how the tries land, whether every lane takes them) is NOT shown here.
//  * NO WAY AROUND THE SELLER CHECK: every signed buy carries exactly one guard instruction with one name's account, a tenth of his bag and the slot, before its one buy; no account, two, another balance = no try
//  * names in turn; the price limit from the end of slot s-2; the times of the tries; his sale ends them; a refused launch, one nobody judged, the blocklist, the run's stop and pause
//  * the fill, the way out by the rule (2 quiet slots, 25 at most, a dead stream), the caps and their file; at most the SOL written by hand is out; nozomi never
//  * the switch: the start option, the limits by hand, "log" before "live", never beside pp1 or GD
// =====================================================================================================================
use super::super::ps95_pp1::ps95_live::{self, dip95_live_tests::{globals, paths}};
use super::super::ps121_mk2p::{self, ctl_parse, ShP};
use super::*;
use arbx::pool::synth;
type POut = pslive::Out;
const USER: Pk = [0x5A; 32];
const MS: u64 = 1_000_000;
const P: Pk = [0xAA; 32];
const M: Pk = [0xBB; 32];
const GP: Pk = [0xC7; 32];
const T0: u64 = 1_798_100_000_000_000_000;
const S0: u64 = 5_000;
const SLOT: u64 = 216;
const LIMITS: &str = r#""mk2p_size_cap": 1.5, "mk2p_out_cap": 6.0, "mk2p_fee_cap": 0.1, "mk2p_loss_cap": 5.0, "mk2p_buys_day": 40, "mk2p_lanes": [{"lane": "staked-rpc", "cu_price": 25000}], "mk2p_sell_lanes": [{"lane": "helius-ps", "cu_price": 25000}, {"lane": "staked-rpc", "cu_price": 25000}], "mk2p_table": "CHTMuHmhkobqJ7mkqtUSbBtPmX8cUcewK9JajUV3mds4""#;
/// the lookup table as a good read gives it (LIMITS names it); our wallet is compiled into the tests' guard
const TAB: Pk = [0xA7; 32];
fn tabl() -> arbx::buy_alt::Table { arbx::buy_alt::Table { key: TAB, deactivation_slot: u64::MAX, last_extended_slot: 100, last_extended_start: 47, authority: Some([3; 32]), addrs: arbx::markhor_alt::list(&USER, None).iter().map(|e| e.key).collect() } }
fn at(slot: u64, ms: u64) -> u64 { T0 + ((slot - S0) * SLOT + ms) * MS }
fn st0() -> PoolSt { PoolSt { base: 206_900_000_000_000, quote: 85_000_000_000, vq: 17_560_000_000, lp: 20, proto: 5, cr: 100 } }
fn keys(more: &[(&str, &str)]) -> LKeysP { let mut j: serde_json::Value = serde_json::from_str(&format!("{{{LIMITS}}}")).unwrap(); for (k, v) in more { j[*k] = serde_json::from_str(v).unwrap(); } let mut k = LKeysP::default(); for (n, v) in j.as_object().unwrap() { k.set(n, v).unwrap().unwrap(); } k }
fn who(k: u8, b: u64) -> (u64, Result<Who, &'static str>) { (k as u64, Ok(Who { owner: [k; 32], h: k as u64, acct: [k ^ 0x80; 32], b })) }
struct L { l: Lv, rx: crossbeam_channel::Receiver<POut>, st: PoolSt, r: Vec<serde_json::Value>, now: u64, clock: u64, idx: u32, ask: Arc<ShP>, launch: Option<Option<&'static str>>, bl: Option<Option<&'static str>>, over: bool, fee: u64 }
impl L {
    fn new(more: &[(&str, &str)]) -> L {
        globals(); /* (positions another test left open) */ ACCT.open_pos.lock().unwrap_or_else(|e| e.into_inner()).clear(); arbx::feeds::entries::SLOT_US.store(216_000, Ordering::Relaxed); let (tx, rx) = crossbeam_channel::unbounded(); let sh = Arc::new(LSh::default()); sh.live.store(true, Ordering::SeqCst); *sh.tab.lock().unwrap() = Some(Arc::new(arbx::markhor_alt::check(&tabl(), &arbx::markhor_alt::list(&USER, None), 200).unwrap()));
        let l = Lv::new(keys(more), USER, Arc::new(SigningKey::from_bytes(&[7; 32])), Arc::new(rpc::Rpc::new("http://127.0.0.1:9".into())), tx, sh, Wire::Test(paths(), Vec::new()), true, 2_000_000_000, (GP, None), Caps::default(), None);
        let mut l = L { l, rx, st: st0(), r: Vec::new(), now: at(S0, 0), clock: S0, idx: 100, ask: Arc::new(ShP::default()), launch: Some(None), bl: Some(None), over: true, fee: 9_500 }; l.l.step(l.now, S0); l
    }
    /// time goes on, a step each 2 ms; slot x is over on the stream 60 ms into x+1
    fn go(&mut self, slot: u64, ms: u64) { let t = at(slot, ms); while self.now + 2 * MS <= t { self.now += 2 * MS; let c = S0 + (self.now - T0) / (SLOT * MS); if self.over && (self.now - T0) % (SLOT * MS) == 60 * MS { self.l.on_msg(LIn::Over(c - 1), self.now); } self.clock = c; self.l.step(self.now, c); } self.take(); }
    fn take(&mut self) { self.r.extend(self.rx.try_iter().filter_map(|o| o.rec())); }
    fn arm_on(&mut self, pool: Pk, mint: Pk, slot: u64, who: Vec<(u64, Result<Who, &'static str>)>) {
        self.ask.launch.ask(slot as u32, [mint].into_iter()); if let Some(l) = self.launch { self.ask.launch.answer(|_| l); } for w in who.iter().filter_map(|w| w.1.ok()) { self.l.sh.bl.ask(mint, w.owner, slot as u32); } if let Some(b) = self.bl { self.l.sh.bl.answer(|_, _| b); }
        let a = Arm { id: PoolId { pool, mint, coin_creator: [9; 32], base_prog: *arbx::pda::TOKEN_2022, fee_to: [0; 32] }, slot, st: self.st, who, t0: at(slot - 1, 0), ask: self.ask.clone() }; self.l.on_msg(LIn::Arm(Box::new(a)), self.now);
    }
    fn arm(&mut self, slot: u64) { self.arm_on(P, M, slot, vec![who(0x21, 2_000), who(0x22, 3_000)]); }
    fn sent(&self) -> &Vec<(String, Vec<u8>)> { match &self.l.wire { Wire::Test(_, v) => v, _ => unreachable!() } }
    fn sig(&self, i: usize) -> [u8; 64] { self.sent()[i].1[1..65].try_into().unwrap() }
    fn own(&mut self, sig: [u8; 64], slot: u64, ok: bool, evs: Vec<Vec<u8>>, err: Option<u32>, err_ix: Option<u8>) { self.idx += 1; let x = PTx { slot, idx: self.idx, t: self.now, sig, signer: USER, ok, err, err_ix, fee: self.fee, evs: evs.into_iter().map(|e| (0u8, e)).collect(), keys: vec![], tmints: vec![] }; self.l.on_msg(LIn::Own(Box::new(x)), self.now); self.take(); }
    fn other(&mut self, buy: bool, user: u64, q: u64, slot: u64) { let (e, s) = if buy { synth::buy(&P, &[1; 32], q, 0, &self.st) } else { synth::sell(&P, &[1; 32], q, 0, &self.st) }; let _ = e; self.st = s; self.l.on_msg(LIn::St { pool: P, st: s, coin_creator: [9; 32], fee_to: [0; 32], slot, user, buy, q, own: false }, self.now); }
    fn fill(&mut self, i: usize, slot: u64) -> u64 { let (e, s) = synth::buy(&P, &USER, 1_481_481_481, 0, &self.st); self.st = s; let n = u64::from_le_bytes(e[16..24].try_into().unwrap()); let g = self.sig(i); self.own(g, slot, true, vec![e], None, None); n }
    fn ev(&self, ev: &str) -> Vec<&serde_json::Value> { self.r.iter().filter(|r| r["ev"] == ev).collect() }
    fn skips(&self, w: &str) -> u64 { self.l.n.skips.get(w).copied().unwrap_or(0) }
}
/// the slot length all share, as it was before the test (dip94's and dip96's exact clocks read it)
struct SlotUs(u64);
impl Drop for SlotUs { fn drop(&mut self) { arbx::feeds::entries::SLOT_US.store(self.0, Ordering::Relaxed); } }
macro_rules! locks { () => { let _bh = crate::audit_tests::BH_GLOBALS.lock().unwrap_or_else(|e| e.into_inner()); let _acct = ACCT_TESTS.lock().unwrap_or_else(|e| e.into_inner()); let _us = SlotUs(arbx::feeds::entries::SLOT_US.load(Ordering::Relaxed)); } }
/// the account a tip goes to stands in the transaction itself, first of all; what comes through the table is only what the table holds
fn guard_of(raw: &[u8]) -> (Vec<Pk>, Vec<u8>, usize) { assert!(raw.len() <= 1232); let (mut w, _) = arbx::tx::parse_wire(raw).unwrap(); assert!(w.lookups.len() == 1 && w.lookups[0].table == TAB); let own = w.keys.len(); w.keys = w.resolve(|_| Some(Arc::new(tabl().addrs))).unwrap(); if w.keys[w.ixs[0].program as usize] == *arbx::pda::SYSTEM_PROGRAM { assert!((w.ixs[0].accounts[1] as usize) < own, "the tip account in full"); } let g: Vec<_> = w.ixs.iter().enumerate().filter(|x| w.keys[x.1.program as usize] == GP).collect(); let b: Vec<_> = w.ixs.iter().enumerate().filter(|x| w.keys[x.1.program as usize] == *gd::PUMPSWAP).collect(); assert!(g.len() == 1 && b.len() == 1 && g[0].0 < b[0].0, "one check, before the one buy"); (g[0].1.accounts.iter().map(|a| w.keys[*a as usize]).collect(), g[0].1.data.clone(), g[0].0) }

/// 13 tries, 160 ms into the slot before on, one name each in turn; every one carries the check and the fixed limit
#[test]
fn dip115_mk2pl_every_try_carries_the_check() {
    locks!(); let mut l = L::new(&[]); l.go(S0 + 1, 62); l.arm(S0 + 2); l.go(S0 + 1, 158); assert!(l.sent().is_empty(), "nothing before its time"); l.go(S0 + 3, 100); assert_eq!(l.sent().len() as u64, TRIES, "{:?}", l.l.n.skips);
    let t = l.ev("mk2_try"); let g = super::super::ps101_sl1live::guard(GP, None); let min = gd::min_out_at_cap(&st0(), 1_500_000_000, 0.9).unwrap();
    for (i, x) in t.iter().enumerate() {
        let ms = (x["t"].as_u64().unwrap() - at(S0 + 1, 0)) / MS; assert!(ms >= 160 + i as u64 * 216 / 13 && ms <= 164 + i as u64 * 216 / 13, "{i}: {ms}"); let (a, b) = if i % 2 == 0 { ([0xA1u8; 32], 2_000u64) } else { ([0xA2; 32], 3_000) }; assert!(x["name"] == i % 2 + 1 && x["acct"] == b58(&a) && x["b"] == b && x["min_out"] == min && x["size"] == 1_500_000_000u64 && x["part"] == "pools");
        let (acc, data, at_) = guard_of(&l.sent()[i].1); let want = g.ix(USER, S0 + 2, &ps43_guard::HSet::default(), 0, Some((a, b))); assert!(acc == want.accounts.iter().map(|m| m.key).collect::<Vec<_>>() && acc.contains(&a) && data == want.data && at_ == 2, "try {i}"); let raw = &l.sent()[i].1; assert!(raw.windows(8).any(|w| w == min.to_le_bytes()));
    }
    // a lane that asks for a tip: it fits, the tip first and in full, then the same buy
    let mut l = L::new(&[("mk2p_lanes", r#"[{"lane": "helius-ps", "cu_price": 25000}]"#)]); l.go(S0 + 1, 62); l.arm(S0 + 2); l.go(S0 + 3, 100); assert_eq!(l.sent().len() as u64, TRIES, "{:?}", l.l.n.skips); for (_, raw) in l.sent() { assert!(guard_of(raw).2 == 3 && raw.len() < 900, "{}", raw.len()); } println!("TEST a pool buy with check, slot and tip, wallet compiled into the guard: {} bytes", l.sent()[0].1.len());
    // no table (not read yet, a failed read, refused): no buy at all, whatever the lane
    for lane in ["helius-ps", "staked-rpc"] { let mut l = L::new(&[("mk2p_lanes", &format!(r#"[{{"lane": "{lane}", "cu_price": 25000}}]"#))]); *l.l.sh.tab.lock().unwrap() = None; l.go(S0 + 1, 62); l.arm(S0 + 2); l.go(S0 + 3, 100); assert!(l.sent().is_empty() && l.skips("no_table") == TRIES, "{:?}", l.l.n.skips); }
    // the check itself: another slot, another account, another bound, behind the buy, missing: none of them passes
    let want = g.ix(USER, 9, &ps43_guard::HSet::default(), 0, Some(([4; 32], 5))); let k = gd::PoolKeys::new(P, M, [9; 32], *arbx::pda::TOKEN_2022); let ix = |g: Option<build::Ix>| gd::buy_tx_ixs(&k, USER, &gd::Recipients::default(), 1_000, 1, 1, 1, g); assert!(has_check(&ix(Some(want.clone())), &want, &[4; 32]) && !has_check(&ix(None), &want, &[4; 32]) && !has_check(&ix(Some(want.clone())), &want, &[5; 32]) && !has_check(&ix(Some(want.clone())), &want, &[0; 32]));
    for w in [g.ix(USER, 10, &ps43_guard::HSet::default(), 0, Some(([4; 32], 5))), g.ix(USER, 9, &ps43_guard::HSet::default(), 0, Some(([6; 32], 5))), g.ix(USER, 9, &ps43_guard::HSet::default(), 0, Some(([4; 32], 6))), g.ix(USER, 9, &ps43_guard::HSet::default(), 0, None), guard_ix_enc(SLOT_GUARD.get().unwrap().0, 9)] { assert!(!has_check(&ix(Some(w)), &want, &[4; 32])); } let mut v = ix(Some(want.clone())); let x = v.remove(2); v.push(x); assert!(!has_check(&v, &want, &[4; 32]), "behind the buy");
}
/// NO ACCOUNT, NO TRY: neither name; one of the two (his turns are left out, the other's go); said in the records
#[test]
fn dip115_mk2pl_no_account_no_try() {
    locks!(); for why in [ps121_mk2p::NO_ACCT, ps121_mk2p::TWO_ACCTS, ps121_mk2p::OTHER_BAL] {
        let mut l = L::new(&[]); l.go(S0 + 1, 62); l.arm_on(P, M, S0 + 2, vec![(1, Err(why)), (2, Err(why))]); l.go(S0 + 3, 0); assert!(l.sent().is_empty() && l.ev("mk2_notry")[0]["why"] == why && l.skips(why) == 1);
        let mut l = L::new(&[]); l.go(S0 + 1, 62); l.arm_on(P, M, S0 + 2, vec![who(0x21, 2_000), (2, Err(why))]); l.go(S0 + 3, 0); assert!(l.sent().len() == 7 && l.skips(why) == 6 && l.ev("mk2_try").iter().all(|x| x["name"] == 1) && l.ev("mk2_notry")[0]["names"][0]["name"] == 2, "{:?}", l.l.n.skips);
    }
    // a bound of nothing, no name at all
    let mut l = L::new(&[]); l.go(S0 + 1, 62); l.arm_on(P, M, S0 + 2, vec![who(0x21, 0)]); l.go(S0 + 3, 0); assert!(l.sent().is_empty() && l.skips("no_check") == TRIES); let mut l = L::new(&[]); l.arm_on(P, M, S0 + 2, vec![]); l.go(S0 + 3, 0); assert!(l.sent().is_empty());
}
/// his sale is seen: nothing more; a launch refused or not judged, the blocklist, the run's stop, pause, a gap in the stream, a mode that is not live: nothing
#[test]
fn dip115_mk2pl_what_holds_a_try_back() {
    locks!(); let mut l = L::new(&[]); l.go(S0 + 1, 62); l.arm(S0 + 2); l.go(S0 + 1, 200); let n = l.sent().len(); assert!(n >= 2); l.other(false, 0x77, 1_000, S0 + 1); l.go(S0 + 1, 214); assert!(l.sent().len() > n, "somebody else's sale stops nothing"); let n = l.sent().len(); l.other(false, 0x22, 1_000, S0 + 1); l.go(S0 + 4, 0); assert!(l.sent().len() == n && l.skips("sale_seen") == 1);
    type F = fn(&mut L); let cases: [(&str, F); 8] = [("launch_refused", |l| l.launch = Some(Some("mayhem"))), ("launch_not_judged", |l| l.launch = None), ("blocklist", |l| l.bl = Some(Some("holder"))), ("blocklist_not_asked", |l| l.bl = None), ("stopped", |l| DIP_NO_FIRE.store(true, Ordering::Relaxed)), ("run_pauses", |l| l.l.sh.hold.store(true, Ordering::SeqCst)), ("not_live", |l| l.l.sh.live.store(false, Ordering::SeqCst)), ("limit", |l| l.l.sh.cap.store(true, Ordering::SeqCst))];
    for (w, f) in cases { let mut l = L::new(&[]); l.go(S0 + 1, 62); f(&mut l); l.arm(S0 + 2); l.go(S0 + 3, 0); DIP_NO_FIRE.store(false, Ordering::Relaxed); assert!(l.sent().is_empty(), "{w}"); if w != "not_live" { assert_eq!(l.skips(w), TRIES, "{w} {:?}", l.l.n.skips); } }
    let mut l = L::new(&[("mk2p_blocklist", "\"log\"")]); l.bl = Some(Some("holder")); l.go(S0 + 1, 62); l.arm(S0 + 2); l.go(S0 + 3, 0); assert!(l.sent().len() as u64 == TRIES && l.l.n.bl_would == 1); let mut l = L::new(&[]); l.go(S0 + 1, 62); l.arm(S0 + 2); l.l.on_msg(LIn::Gap, l.now); l.go(S0 + 3, 0); assert!(l.sent().is_empty());
    // a decision that comes too late sends what is left of the slot, never a bunch
    let mut l = L::new(&[]); l.go(S0 + 2, 100); l.arm(S0 + 2); l.go(S0 + 2, 104); assert!(l.sent().len() == 1 && l.skips("behind") > 5); let mut l = L::new(&[]); l.go(S0 + 3, 10); l.arm(S0 + 2); l.go(S0 + 3, 100); assert!(l.sent().is_empty() && l.skips("late_decision") == 1);
}
/// the fill; 2 quiet slots; a buy of 0.02 SOL keeps it, a smaller one and our own do not; 25 at most; a dead stream; the money
#[test]
fn dip115_mk2pl_the_way_out() {
    locks!(); let buy = |l: &mut L| { l.go(S0 + 1, 62); l.arm(S0 + 2); l.go(S0 + 2, 100); let n = l.sent().len(); assert!(n > 4, "{n} {:?} {:?}", l.l.n.skips, l.ev("mk2_notry")); let t = l.fill(4, S0 + 2); assert!(l.l.pos.len() == 1 && l.ev("mk2_fill").len() == 1 && l.l.caps.fills == 1 && l.l.caps.open.len() == 1); (n, t) };
    let mut l = L::new(&[]); let (n, tok) = buy(&mut l); /* the table is gone while we hold: the sale leaves, without it */ *l.l.sh.tab.lock().unwrap() = None; l.go(S0 + 4, 212); assert!(l.sent().len() == n && l.ev("mk2_exit").is_empty()); l.go(S0 + 5, 64); let x = l.ev("mk2_exit"); assert!(x[0]["why"] == "quiet" && l.sent().len() == n + 2 && x[1]["what"] == "sell" && x[1]["tokens"] == tok); for (lane, raw) in &l.sent()[n..] { let w = arbx::tx::parse_wire(raw).unwrap().0; assert!(w.lookups.is_empty() && raw.len() <= 1232, "{lane}: {}", raw.len()); println!("TEST a sale on {lane}, no table: {} bytes", raw.len()); }
    let (e, s) = synth::sell(&P, &USER, tok, 0, &l.st); l.st = s; let g = l.sig(n); l.own(g, S0 + 5, true, vec![e], None, None); let p = l.ev("mk2_position"); assert!(p.len() == 1 && p[0]["net"].as_i64().unwrap() < 0 && p[0]["exit"] == "quiet" && l.l.pos.is_empty() && l.l.caps.open.is_empty() && l.l.caps.realized == p[0]["net"].as_i64().unwrap()); l.go(S0 + 12, 0); assert_eq!(l.ev("mk2_position").len(), 1);
    // somebody buys: two slots from there
    let mut l = L::new(&[]); let _ = buy(&mut l); l.go(S0 + 4, 10); l.other(true, 0x70, 20_000_000, S0 + 4); l.other(true, 0x70, 19_999_999, S0 + 5); l.go(S0 + 6, 200); assert!(l.ev("mk2_exit").is_empty()); l.go(S0 + 7, 64); assert_eq!(l.ev("mk2_exit")[0]["why"], "quiet");
    let mut l = L::new(&[]); let _ = buy(&mut l); for s in S0 + 3..S0 + 40 { l.go(s, 10); if !l.ev("mk2_exit").is_empty() { break; } l.other(true, 0x70, 30_000_000, s); } assert!(l.ev("mk2_exit")[0]["why"] == "cap" && l.ev("mk2_exit")[0]["held"] == 25, "{}", l.ev("mk2_exit")[0]);
    let mut l = L::new(&[]); let _ = buy(&mut l); l.over = false; l.go(S0 + 12, 0); let x = l.ev("mk2_exit")[0]; assert!(x["why"] == "blind" && x["held"].as_u64().unwrap() <= 8, "{x}"); let mut l = L::new(&[]); let _ = buy(&mut l); l.l.sh.stop.store(true, Ordering::SeqCst); l.go(S0 + 2, 104); assert_eq!(l.ev("mk2_exit")[0]["why"], "run_end");
}
/// THE LIMITS: the size by hand; no more SOL out than written, tries in the air counted; a tenth pool; the fees, the loss, the buys a day: back to log and held
#[test]
fn dip115_mk2pl_the_limits() {
    locks!(); let mut l = L::new(&[("mk2p_size_cap", "0.5"), ("mk2p_out_cap", "1.0")]); l.go(S0 + 1, 62); for k in 0..3u8 { l.arm_on([0xD0 + k; 32], [0xE0 + k; 32], S0 + 2, vec![who(0x21, 2_000)]); } l.go(S0 + 3, 0); let t = l.ev("mk2_try"); let c: std::collections::BTreeSet<_> = t.iter().map(|x| x["mint"].as_str().unwrap().to_string()).collect(); assert!(c.len() == 2 && t.iter().all(|x| x["size"] == 500_000_000u64) && l.skips("out_cap") == TRIES && l.l.n.most == 1_000_000_000, "{c:?} {:?}", l.l.n.skips);
    let mut l = L::new(&[("mk2p_max_per_sec", "1000"), ("mk2p_loss_cap", "10.0")]); l.go(S0 + 1, 62); for k in 0..5u8 { l.arm_on([0xD0 + k; 32], [0xE0 + k; 32], S0 + 2, vec![who(0x21, 2_000)]); } l.go(S0 + 3, 0); assert!(l.skips("four_pools") == TRIES && l.l.n.most == 6_000_000_000, "{:?}", l.l.n.skips);
    // the loss cap holds also when everything in the air fills and goes to nothing; the buys a day count what is in the air
    let mut l = L::new(&[("mk2p_loss_cap", "2.0")]); l.go(S0 + 1, 62); for k in 0..2u8 { l.arm_on([0xD0 + k; 32], [0xE0 + k; 32], S0 + 2, vec![who(0x21, 2_000)]); } l.go(S0 + 3, 0); assert_eq!(l.skips("limits_room"), TRIES, "{:?}", l.l.n.skips); let mut l = L::new(&[("mk2p_buys_day", "1")]); l.go(S0 + 1, 62); for k in 0..2u8 { l.arm_on([0xD0 + k; 32], [0xE0 + k; 32], S0 + 2, vec![who(0x21, 2_000)]); } l.go(S0 + 3, 0); assert_eq!(l.skips("limits_room"), TRIES);
    // reached
    let mut l = L::new(&[("mk2p_fee_cap", "0.0001")]); l.fee = 35_000; l.go(S0 + 1, 62); l.arm(S0 + 2); l.go(S0 + 2, 50); let code = snipe_guard::logic::code(snipe_guard::logic::Fail::new(K_HIGH, 0)); for i in 0..3 { let g = l.sig(i); l.own(g, S0 + 2, false, vec![], Some(code), Some(2)); } let n = l.sent().len(); l.go(S0 + 4, 0); assert!(l.sent().len() == n && l.ev("mk2_limit").len() == 1 && l.ev("mk2_limit")[0]["why"] == "mk2p_fee_cap" && !l.l.sh.live.load(Ordering::SeqCst) && l.l.sh.limit.lock().unwrap().is_some() && l.l.caps.fees == 105_000 && l.ev("mk2_land")[0]["res"] == "he_has_not_sold", "{:?}", l.ev("mk2_land"));
    let mut l = L::new(&[("mk2p_buys_day", "1")]); l.go(S0 + 1, 62); l.arm(S0 + 2); l.go(S0 + 2, 50); l.fill(0, S0 + 2); assert!(l.ev("mk2_limit")[0]["why"] == "mk2p_buys_day"); l.go(S0 + 6, 0); assert!(!l.ev("mk2_exit").is_empty(), "the position still leaves"); l.l.ahead = 86_500; l.l.sh.live.store(true, Ordering::SeqCst); l.l.sh.cap.store(false, Ordering::SeqCst); l.l.on_msg(LIn::Fresh, l.now); l.take(); assert!(l.l.sh.live.load(Ordering::SeqCst), "a day later");
    // no default: nothing written by hand is no live; nozomi carries no tries
    assert_eq!(LKeysP::default().unset().len(), 8); for v in [serde_json::json!(""), serde_json::json!("off"), serde_json::json!(b58(&[0; 32])), serde_json::json!(5)] { assert!(LKeysP::default().set("mk2p_table", &v).unwrap().is_err()); } assert!(LKeysP::default().set("mk2p_lanes", &serde_json::json!([{"lane": "nozomi-fra", "cu_price": 1}])).unwrap().is_err()); for k in ["mk2p_size_cap", "mk2p_out_cap", "mk2p_fee_cap", "mk2p_loss_cap", "mk2p_buys_day"] { for v in [serde_json::json!("off"), serde_json::json!(0), serde_json::json!(-1), serde_json::json!(1e9)] { assert!(LKeysP::default().set(k, &v).unwrap().is_err(), "{k} {v}"); } } assert!(keys(&[]).state().iter().map(|x| x.0).eq(KEYS_L));
}
/// ONLY OUR BUYS NAME THE TABLE: nobody else in the engine speaks of it, and in here one of the signing calls does, the buy's
#[test]
fn dip115_mk2pl_only_our_buys_name_the_table() {
    let d = concat!(env!("CARGO_MANIFEST_DIR"), "/src/bin/snipe_engine"); let mut n = 0; for e in std::fs::read_dir(d).unwrap().flatten().map(|e| e.path()).chain([std::path::PathBuf::from(format!("{d}.rs"))]) { let f = e.file_name().unwrap().to_string_lossy().to_string(); if !f.ends_with(".rs") || f.starts_with("dip115_") || ["ps121_mk2p.rs", "ps122_mk2plive.rs", "ps123_mk2ptab.rs", /* the replay's made-up read */ "ps121_rep.rs", /* dip122: CV's pool buys go through the same table, by its own key "cv_alt" */ "ps129_cvlive.rs", "ps131_cvdry.rs", "dip122_cvlive_tests.rs"].contains(&f.as_str()) { continue; } let s = std::fs::read_to_string(&e).unwrap(); n += 1; for w in ["markhor_alt", "mk2p_table", "mk2pt_", "lv.sh.tab"] { assert!(!s.contains(w), "{f}: {w}"); } } assert!(n > 60);
    let s = std::fs::read_to_string(format!("{d}/ps122_mk2plive.rs")).unwrap(); let c: Vec<&str> = s.matches("self.sign_send(&ixs, lane, path, None)").chain(s.matches("self.sign_send(&ixs, &lane, path, None)")).chain(s.matches("self.sign_send(&ixs, &lane, path, Some(&tab))")).collect(); assert!(c.len() == 3 && s.matches("self.sign_send(").count() == 3 && c.iter().filter(|x| x.contains("Some(&tab)")).count() == 1);
}
/// THE SWITCH: without the start option refused aloud; the limits by hand; a live at the first read is held; log, then live; pp1 beside it: back; off
#[test]
fn dip115_mk2pl_the_switch() {
    locks!(); globals(); let (mut p, rx) = super::super::ps111_sl2::dip111_sl2_tests::engine(&[]); let recs = |rx: &crossbeam_channel::Receiver<POut>| rx.try_iter().filter_map(|o| o.rec()).collect::<Vec<_>>(); let dir = std::env::temp_dir().join(format!("mk2pl_{}", std::process::id())); std::fs::create_dir_all(&dir).unwrap(); let caps = dir.join("r.mk2pcaps").to_str().unwrap().to_string(); let _ = std::fs::remove_file(&caps);
    let a = |p: &mut PsLive, m: &str, more: &str| { let k = p.mk2p.k.clone(); p.mk2p_apply(ctl_parse(format!("{{\"mk2_pools\": \"{m}\"{more}}}").as_bytes(), &k), "t"); }; let lim = format!(", {LIMITS}"); p.mk2p.lv.test_paths = Some(paths()); p.mk2p.lv.caps_path = Some(caps.clone()); p.cfg.dry = true;
    a(&mut p, "log", ""); recs(&rx); a(&mut p, "live", &lim); let r = recs(&rx); assert!(r[0]["err"] == NO_LIVE && !p.mk2p.lv.on && p.mk2p.on, "{r:?}"); TEST_OPEN.with(|t| t.set(true));
    a(&mut p, "live", ""); let r = recs(&rx); assert!(r.iter().any(|r| r["err"].as_str().is_some_and(|e| e.contains("mk2p_size_cap") && e.contains("mk2p_out_cap") && e.contains("mk2p_buys_day") && e.contains("no defaults"))) && !p.mk2p.lv.on, "{r:?}");
    a(&mut p, "log", &lim); p.d43.book.get_or_insert_with(Default::default); let good = |p: &PsLive| { let mut t = tabl(); t.addrs = arbx::markhor_alt::list(&p.user, p.cx68.allowlist).iter().map(|e| e.key).collect(); t }; let tab = |p: &PsLive| p.mk2p.lv.sh.tab.lock().unwrap().is_some();
    // THE TABLE: no answer: it waits; too young: it waits; another content or switched off: refused aloud and held; ours: the notes come next
    a(&mut p, "live", &lim); let r = recs(&rx); assert!(r.iter().any(|r| r["waits"] == true && r["err"].as_str().unwrap().contains("lookup table is not ready")) && !p.mk2p.lv.on && !tab(&p), "{r:?}"); let g = good(&p); p.mk2pt_got(Ok((g.clone(), 131))); p.mk2pl_apply("t"); assert!(!p.mk2p.lv.on && !p.mk2p.lv.held && !tab(&p) && matches!(p.mk2p.tab.st, super::super::ps123_mk2ptab::TSt::Young(_)));
    for k in 0..2 { a(&mut p, "live", &lim); recs(&rx); let mut b = good(&p); if k == 0 { b.addrs.pop(); } else { b.deactivation_slot = 150; } p.mk2pt_got(Ok((b, 500))); p.mk2pl_apply("t"); let r = recs(&rx); assert!(!p.mk2p.lv.on && p.mk2p.lv.held && !tab(&p) && r.iter().any(|r| r["err"].as_str().is_some_and(|e| e.contains("cannot be used"))), "{r:?}"); a(&mut p, "log", &lim); p.mk2pt_got(Ok((good(&p), 500))); assert!(tab(&p)); a(&mut p, "live", &lim); assert!(!p.mk2p.lv.held); recs(&rx); a(&mut p, "log", &lim); }
    recs(&rx); a(&mut p, "live", &lim); let r = recs(&rx); assert!(r.iter().any(|r| r["waits"] == true) && !p.mk2p.lv.on, "{r:?}"); p.mk2p.sh.ready.store(true, Ordering::SeqCst); p.mk2p.lv.said = None; p.mk2pl_apply("t"); assert!(p.mk2p.lv.on && p.mk2p.lv.sh.live.load(Ordering::SeqCst) && p.mk2p.lv.tx.is_some() && p.mk2p_fs().unwrap()["mk2_pools"] == "live" && std::path::Path::new(&caps).exists(), "{:?} {:?}", p.mk2p.lv.said, recs(&rx));
    // a read that fails: no buy, still live; the next good one: buys again. Content changed: back to log, held
    let bad = || ps79_alt::Bad::Rpc("timeout".into()); p.mk2pt_got(Err(bad())); assert!(p.mk2p.lv.on && !tab(&p)); let r = recs(&rx); p.mk2pt_got(Err(bad())); assert!(r.iter().any(|r| r["what"] == "table" && r["ok"] == false) && recs(&rx).is_empty(), "said once"); p.mk2pl_tick(); assert!(p.mk2p.lv.on); p.mk2pt_got(Ok((g.clone(), 200))); assert!(tab(&p) && p.mk2p.lv.on, "finality does not go back"); let mut b = g.clone(); b.addrs.push([1; 32]); p.mk2pt_got(Ok((b, 900))); assert!(!tab(&p)); p.mk2pl_tick(); assert!(!p.mk2p.lv.on && p.mk2p.lv.held); p.mk2pt_got(Ok((g.clone(), 900))); a(&mut p, "log", &lim); a(&mut p, "live", &lim); assert!(p.mk2p.lv.on && tab(&p));
    // the pool arm goes live: back to log, held; only "log", then "live"
    p.pp1.mode = super::super::ps55_mh1::M3::Live; p.mk2pl_tick(); assert!(!p.mk2p.lv.on && p.mk2p.lv.held && !p.mk2p.lv.sh.live.load(Ordering::SeqCst)); p.pp1.mode = super::super::ps55_mh1::M3::Off; a(&mut p, "live", &lim); assert!(!p.mk2p.lv.on); a(&mut p, "log", &lim); a(&mut p, "live", &lim); assert!(p.mk2p.lv.on);
    // a limit in its thread: the same
    *p.mk2p.lv.sh.limit.lock().unwrap() = Some(("mk2p_fee_cap", "x".into())); p.mk2pl_tick(); assert!(!p.mk2p.lv.on && p.mk2p.lv.held); a(&mut p, "off", ""); assert!(!p.mk2p.on && p.mk2p.tap.is_none()); p.mk2p.sh.ready.store(true, Ordering::SeqCst); a(&mut p, "live", &lim); p.mk2p.sh.ready.store(true, Ordering::SeqCst); p.mk2pl_apply("t"); assert!(!p.mk2p.lv.on && p.mk2p.lv.held, "from off: held"); TEST_OPEN.with(|t| t.set(false)); let _ = std::fs::remove_dir_all(&dir); let _ = ps95_live::Q_LIVE;
}

/// the engine's own look at its start line (check_flags: the literals of its source) knows the option, and no word like it
#[test]
fn dip115_mk2pl_the_start_line_knows_the_option() {
    let a = |f: &str| crate::check_flags(&["snipe_engine", "--presend-live", f, "on"].map(String::from)); assert!(a(FLAG).is_ok(), "{:?}", a(FLAG)); assert!(a("--presend-live-markhor2-pool").is_err() && a("--presend-live-markhor2").is_err());
    assert!(super::super::BLSFLAGS.contains(&FLAG), "refused without --presend-live, like its neighbours");
}

/// A whole engine command as the launcher builds it (a file, one word a line, named by DIP115_WORDS) through the check of the start line AND the pre-send arms' own option reader, which a real start reaches only behind the wallet and the network
#[test]
#[ignore]
fn dip115_words_of_a_start() {
    let f = std::env::var("DIP115_WORDS").expect("DIP115_WORDS"); let a: Vec<String> = std::fs::read_to_string(&f).unwrap().lines().map(String::from).collect(); let v = |f: &str| a.iter().position(|x| x == f).map(|i| a[i + 1].as_str());
    crate::check_flags(&a).unwrap(); let cap = (v("--max-sol").unwrap().parse::<f64>().unwrap() * 1e9) as u64; let c = super::super::Cfg::from_argv(&a, &arbx::presend::Params::default(), a.iter().any(|x| x == "--live"), cap).unwrap().unwrap();
    assert!(c.c43.tbal, "what MARKHOR 2 needs besides"); println!("{} words read; {:?}", a.len(), v(FLAG));
}

/// our lanes with one more, of the Nozomi kind under a name that does not say so
fn paths_nz() -> Arc<send::Paths> {
    let rt = tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap(); let one = |s: &str| -> arbx::config::SendPath { toml::from_str(s).unwrap() };
    let v = vec![one("name = \"helius-ps\"\nkind = \"helius\"\nurl = \"http://127.0.0.1:1/fast?swqos_only=true\"\ntip_lamports = 100000\n"), one("name = \"staked-rpc\"\nkind = \"rpc\"\nurl = \"http://127.0.0.1:1/\"\nmax_per_sec = 20\n"), one("name = \"quick\"\nkind = \"nozomi\"\nurl = \"http://127.0.0.1:1/?c=t\"\ntip_lamports = 1000000\n")];
    rt.block_on(send::Paths::new(&v, send::PathsOpts::default(), arbx::rec::Rec::off(), false)).unwrap().0
}
/// WHAT HOLDS A TRY BACK, one by one, with everything else as it should be: no longer live, a position there, an account that is open, not known or not ours, another arm's coin, the wallet's money, a Nozomi lane under another name, the part of a lane
/// the others may count on, a tx that is too long
#[test]
fn dip115_mk2pl_small_print_tries() {
    locks!(); let free = |l: &mut L| { l.go(S0 + 1, 62); }; let none = |l: &mut L, w: &'static str| { l.arm(S0 + 2); l.go(S0 + 3, 0); assert!(l.sent().is_empty() && l.skips(w) == TRIES, "{w}: {} sent, {:?}", l.sent().len(), l.l.n.skips); };
    let mut l = L::new(&[]); free(&mut l); l.arm(S0 + 2); l.go(S0 + 1, 200); let n = l.sent().len(); assert!(n >= 2); l.l.sh.live.store(false, Ordering::SeqCst); l.go(S0 + 3, 0); assert!(l.sent().len() == n && l.skips("not_live") == TRIES - n as u64, "{:?}", l.l.n.skips);
    // a pool we know: its account
    type F = fn(&mut Pool1); let cases: [(&'static str, F); 3] = [("account_open", |p| p.left = Some(S0 + 1)), ("account_unknown", |p| p.doubt = true), ("account_not_ours", |p| p.doubts = 3)];
    for (w, f) in cases { let mut l = L::new(&[]); free(&mut l); l.arm(S0 + 2); f(l.l.pools.get_mut(&P).unwrap()); l.go(S0 + 3, 0); assert!(l.sent().is_empty() && l.skips(w) == TRIES, "{w} {:?}", l.l.n.skips); }
    // we hold it: a second pick of the pool is not bought
    let mut l = L::new(&[]); free(&mut l); l.arm(S0 + 2); l.go(S0 + 2, 100); l.fill(0, S0 + 2); let n = l.sent().len(); l.arm(S0 + 3); l.go(S0 + 4, 0); assert!(l.sent().len() == n && l.skips("holding") > 5, "{:?}", l.l.n.skips);
    let mut l = L::new(&[]); free(&mut l); ACCT.open_pos.lock().unwrap().insert(M, Default::default()); none(&mut l, "other_arm"); ACCT.open_pos.lock().unwrap().clear();
    // the money: the buy, what is kept free and what others have reserved must be there; one lamport less: no try
    let bal = ACCT.bal.load(Ordering::SeqCst); let need = 1_500_000_000 + FREE + ACCT.reserved.load(Ordering::SeqCst); let mut l = L::new(&[]); free(&mut l); ACCT.bal.store(need - 1, Ordering::SeqCst); none(&mut l, "balance"); let mut l = L::new(&[]); free(&mut l); ACCT.bal.store(need, Ordering::SeqCst); l.arm(S0 + 2); l.go(S0 + 3, 0); ACCT.bal.store(bal, Ordering::SeqCst); assert_eq!(l.sent().len() as u64, TRIES, "{:?}", l.l.n.skips);
    // the run's own cap for a buy stands above the size written by hand
    let mut l = L::new(&[]); l.l.size_top = 300_000_000; assert_eq!(l.l.size(), 300_000_000); l.l.size_top = 9_000_000_000; assert_eq!(l.l.size(), 1_500_000_000);
    // lanes: Nozomi is known by its kind too; half of a lane's own limit stays free
    let mut l = L::new(&[("mk2p_lanes", r#"[{"lane": "quick", "cu_price": 25000}]"#)]); l.l.wire = Wire::Test(paths_nz(), Vec::new()); free(&mut l); none(&mut l, "nozomi_never");
    let run = |r: &str| { let mut l = L::new(&[("mk2p_reserve", r)]); l.l.wire = Wire::Test(paths_nz(), Vec::new()); l.go(S0 + 1, 62); l.arm(S0 + 2); l.go(S0 + 3, 0); (l.sent().len(), l.skips("lane_reserve")) }; let (a, b, c) = (run("0.0"), run("0.5"), run("1.0")); assert!(c.0 == 0 && c.1 == TRIES && b.1 > 0 && b.0 < a.0 && a.1 == 0, "{a:?} {b:?} {c:?}");
    // a tx over the network's length is not signed away, whoever asks
    let mut l = L::new(&[]); let lane = l.l.k.lanes[0].clone(); let path = l.l.paths().list[1].clone(); let long: Vec<build::Ix> = (0..40u8).map(|i| build::transfer_ix(USER, [i + 60; 32], 5)).collect(); assert_eq!(l.l.sign_send(&long, &lane, path.clone(), None).unwrap_err(), "tx_size"); assert!(l.l.sign_send(&long[..3], &lane, path, None).is_ok());
    // two buys behind one check are not one buy
    let g = super::super::ps101_sl1live::guard(GP, None); let want = g.ix(USER, 9, &ps43_guard::HSet::default(), 0, Some(([4; 32], 5))); let k = gd::PoolKeys::new(P, M, [9; 32], *arbx::pda::TOKEN_2022); let mut v = gd::buy_tx_ixs(&k, USER, &gd::Recipients::default(), 1_000, 1, 1, 1, Some(want.clone())); let b = v.iter().find(|x| x.program == *gd::PUMPSWAP).unwrap().clone(); assert!(has_check(&v, &want, &[4; 32])); v.push(b); assert!(!has_check(&v, &want, &[4; 32]));
    // and the look at the finished list stands right before the one place that signs a buy: nothing between them
    let s = include_str!("ps122_mk2plive.rs"); let (a, z) = (s.find("if !has_check(&ixs, &want, &who.acct) { return Err(\"no_check\"); }"), s.find("self.sign_send(&ixs, &lane, path, Some(&tab))")); if let Some(a) = a { let m = &s[a..z.unwrap()]; assert!(m.matches("ixs").count() == 1 && !m.contains("fn "), "{m}"); }
}
/// THE WAY OUT, one by one: the longest time by the slot clock and by the wall clock, our own buy keeps nobody in, a sale that does not land (lower and lower, the last at any price; then the limit), the account's closing, a sale names no table
#[test]
fn dip115_mk2pl_small_print_way_out() {
    locks!(); let hold = |more: &[(&str, &str)]| { let mut l = L::new(more); l.go(S0 + 1, 62); l.arm(S0 + 2); l.go(S0 + 2, 100); l.fill(4, S0 + 2); let n = l.sent().len(); (l, n) };
    // the stream says no slot is over, but shows buys: 25 slots, then the clock ends it
    let (mut l, _) = hold(&[]); l.over = false; for s in S0 + 2..S0 + 40 { l.go(s, 110); if !l.ev("mk2_exit").is_empty() { break; } l.l.over = l.l.over.max(s - 1); l.other(true, 0x70, 30_000_000, s); } let x = l.ev("mk2_exit")[0]; assert!(x["why"] == "timer" && x["held"] == 26, "{x}");
    // the slot clock stands still
    let (mut l, _) = hold(&[]); let c = l.clock; l.l.step(l.now + (25 * 450 + 2_900) * MS, c); l.take(); assert!(l.ev("mk2_exit").is_empty()); l.l.step(l.now + (25 * 450 + 3_100) * MS, c); l.take(); assert_eq!(l.ev("mk2_exit")[0]["why"], "timer_wall");
    // our own buy is nobody else's
    let (mut l, _) = hold(&[]); for s in S0 + 3..S0 + 5 { l.go(s, 10); let st = l.st; l.l.on_msg(LIn::St { pool: P, st, coin_creator: [9; 32], fee_to: [0; 32], slot: s, user: 5, buy: true, q: 1_000_000_000, own: true }, l.now); } l.go(S0 + 5, 64); assert_eq!(l.ev("mk2_exit")[0]["why"], "quiet");
    // the sale does not land: 25 % under the price, 50 %, any price; it closes the account in the first two only; three of them: back to log, the sale goes on
    let (mut l, n) = hold(&[]); l.go(S0 + 20, 0); let s: Vec<_> = l.ev("mk2_exit").into_iter().filter(|x| x["what"] == "sell").cloned().collect(); assert!(s.len() >= 4); let r = |i: usize| s[i]["floor"].as_f64().unwrap() / s[i]["est"].as_f64().unwrap();
    assert!((r(0) - 0.75).abs() < 1e-6 && (r(1) - 0.5).abs() < 1e-6 && s[2]["floor"] == 1 && s[3]["floor"] == 1, "{s:?}"); assert!(s[0]["close"] == true && s[1]["close"] == true && s[2]["close"] == false && s[3]["close"] == false);
    let m = l.ev("mk2_limit"); assert!(m.len() == 1 && m[0]["why"] == "mk2p_sell_fail_max" && !l.l.sh.live.load(Ordering::SeqCst), "{m:?}"); assert!(l.l.sh.tab.lock().unwrap().is_some()); for (_, raw) in &l.sent()[n..] { assert!(arbx::tx::parse_wire(raw).unwrap().0.lookups.is_empty(), "a sale names no table, also when there is one"); }
    // a sale in a slot in which a buy of ours can still land leaves the account open
    let (mut l, _) = hold(&[]); l.l.sh.stop.store(true, Ordering::SeqCst); l.go(S0 + 2, 104); let x = l.ev("mk2_exit").into_iter().find(|x| x["what"] == "sell").unwrap().clone(); assert!(x["close"] == false && x["slot"] == S0 + 2, "{x}");
}
/// WHAT OUR OWN TRIES TELL US: "the account is there" without a fill we know of: ask, no more tries; tokens that another arm holds are not ours
#[test]
fn dip115_mk2pl_small_print_accounts() {
    locks!(); let mut l = L::new(&[]); l.go(S0 + 1, 62); l.arm(S0 + 2); l.go(S0 + 1, 200); let n = l.sent().len(); let g = l.sig(0); l.own(g, S0 + 2, false, vec![], Some(1), Some(3)); assert!(l.ev("mk2_land")[0]["res"] == "have_account" && l.l.asks == [P], "{:?}", l.ev("mk2_land")); l.go(S0 + 3, 0); assert!(l.sent().len() == n && l.skips("account_unknown") > 0);
    for other in [true, false] { let mut l = L::new(&[]); l.go(S0 + 1, 62); l.arm(S0 + 2); l.go(S0 + 6, 100); assert!(l.l.asks == [P] && l.l.pos.is_empty()); if other { ACCT.open_pos.lock().unwrap().insert(M, Default::default()); } l.l.answer(P, Some(777)); l.go(S0 + 6, 110); ACCT.open_pos.lock().unwrap().clear(); assert!(l.ev("mk2_fill").len() == usize::from(!other) && l.ev("mk2_exit").iter().filter(|x| x["what"] == "not_ours").count() == usize::from(other), "{other} {:?}", l.ev("mk2_exit")); }
    // the fee account the pool's newest trade paid: one the list does not know is named by our next tries; a listed one again: the list's
    let mut l = L::new(&[]); l.go(S0 + 1, 62); l.arm(S0 + 2); l.go(S0 + 1, 180); let pay = |l: &mut L, to: Pk| { let st = l.st; l.l.on_msg(LIn::St { pool: P, st, coin_creator: [9; 32], fee_to: to, slot: S0 + 1, user: 5, buy: true, q: 1_000, own: false }, l.now); }; let has = |l: &L, i: usize| arbx::tx::parse_wire(&l.sent()[i].1).unwrap().0.keys.contains(&[0x44; 32]);
    let a = l.sent().len(); assert!(a > 0 && !has(&l, a - 1)); pay(&mut l, [0x44; 32]); l.go(S0 + 2, 0); let b = l.sent().len(); assert!(b > a && has(&l, a) && has(&l, b - 1)); let first = l.l.rc.protocol[0]; pay(&mut l, first); l.go(S0 + 2, 100); assert!(l.sent().len() > b && !has(&l, b));
}
/// THE SWITCH, one by one: the start option is asked at the last step too; the pool arm or a Nozomi lane beside it: refused; a limit taken out while it is live: log and HELD; its thread dies: never again in this run
#[test]
fn dip115_mk2pl_small_print_switch() {
    locks!(); globals(); let (mut p, rx) = super::super::ps111_sl2::dip111_sl2_tests::engine(&[]); let recs = |rx: &crossbeam_channel::Receiver<POut>| rx.try_iter().filter_map(|o| o.rec()).collect::<Vec<_>>(); let dir = std::env::temp_dir().join(format!("mk2ps_{}", std::process::id())); std::fs::create_dir_all(&dir).unwrap(); let caps = dir.join("r.mk2pcaps").to_str().unwrap().to_string(); let _ = std::fs::remove_file(&caps);
    let a = |p: &mut PsLive, m: &str, more: &str| { let k = p.mk2p.k.clone(); p.mk2p_apply(ctl_parse(format!("{{\"mk2_pools\": \"{m}\"{more}}}").as_bytes(), &k), "t"); }; let lim = format!(", {LIMITS}"); p.mk2p.lv.test_paths = Some(paths_nz()); p.mk2p.lv.caps_path = Some(caps); p.cfg.dry = true; p.d43.book.get_or_insert_with(Default::default); TEST_OPEN.with(|t| t.set(true));
    a(&mut p, "log", &lim); let good = |p: &PsLive| { let mut t = tabl(); t.addrs = arbx::markhor_alt::list(&p.user, p.cx68.allowlist).iter().map(|e| e.key).collect(); t }; p.mk2p.sh.ready.store(true, Ordering::SeqCst); p.mk2pt_got(Ok((good(&p), 500)));
    TEST_OPEN.with(|t| t.set(false)); assert_eq!(p.mk2pl_no().as_deref(), Some(NO_LIVE), "asked at the last step too"); TEST_OPEN.with(|t| t.set(true)); assert_eq!(p.mk2pl_no(), None);
    p.pp1.mode = super::super::ps55_mh1::M3::Live; a(&mut p, "live", &lim); assert!(!p.mk2p.lv.on && p.mk2p.lv.held && recs(&rx).iter().any(|r| r["err"].as_str().is_some_and(|e| e.contains("pp1")))); p.pp1.mode = super::super::ps55_mh1::M3::Off; a(&mut p, "live", &lim); assert!(!p.mk2p.lv.on, "held"); a(&mut p, "log", &lim);
    let nz = LIMITS.replacen("\"staked-rpc\"", "\"quick\"", 1); a(&mut p, "live", &format!(", {nz}")); assert!(!p.mk2p.lv.on && recs(&rx).iter().any(|r| r["err"].as_str().is_some_and(|e| e.contains("Nozomi")))); a(&mut p, "log", &lim); a(&mut p, "live", &lim); assert!(p.mk2p.lv.on, "{:?} {:?}", p.mk2p.lv.said, recs(&rx));
    // "live" taken back is said, once, with what it was; a "log" that stood there already is not
    recs(&rx); a(&mut p, "log", &lim); let r = recs(&rx); let n = |r: &[serde_json::Value]| r.iter().filter(|r| r["dip115p"]["mk2_pools"] == "log" && r["was"]["dip115p"]["mk2_pools"] == "live").count(); assert!(!p.mk2p.lv.on && n(&r) == 1 && r.iter().any(|r| r["sent"] == true), "{r:?}"); a(&mut p, "log", &lim); assert_eq!(n(&recs(&rx)), 0); a(&mut p, "live", &lim); assert!(p.mk2p.lv.on);
    // the start's own largest buy (--max-sol) is over every arm: a size cap above it buys less, and the line says so
    let was = p.cfg.size_cap; p.cfg.size_cap = 1_050_000_000; let m = p.mk2pl_meaning(); assert!(m.contains("buys of up to 1.05 SOL") && m.contains("--max-sol"), "{m}"); p.cfg.size_cap = 2_000_000_000; let m = p.mk2pl_meaning(); assert!(m.contains("buys of up to 1.5 SOL") && !m.contains("--max-sol"), "{m}"); p.cfg.size_cap = was;
    // limits no buy fits under: refused at the word "live", never live for a moment
    let was = p.cfg.size_cap; p.cfg.size_cap = 2_000_000_000;
    for (k, v, w) in [("mk2p_loss_cap\": 5.0", "mk2p_loss_cap\": 1.4", "mk2p_loss_cap 1.4"), ("mk2p_out_cap\": 6.0", "mk2p_out_cap\": 1.4", "mk2p_out_cap 1.4")] { let l2 = lim.replacen(k, v, 1); assert_ne!(l2, lim); a(&mut p, "log", &l2); recs(&rx); a(&mut p, "live", &l2); let r = recs(&rx); assert!(!p.mk2p.lv.on && !p.mk2p.lv.sh.live.load(Ordering::SeqCst) && r.iter().any(|r| r["err"].as_str().is_some_and(|e| e.contains("does not fit under") && e.contains(w))) && !r.iter().any(|r| r["dip115p"]["mk2_pools"] == "live"), "{r:?}"); }
    p.cfg.size_cap = was; a(&mut p, "log", &lim); a(&mut p, "live", &lim); assert!(p.mk2p.lv.on);
    // (a key that is no longer written is not there any more)
    p.mk2p.k.l.loss_cap = None; p.mk2pl_apply("t"); assert!(!p.mk2p.lv.on && p.mk2p.lv.held && !p.mk2p.lv.sh.live.load(Ordering::SeqCst)); a(&mut p, "live", &lim); assert!(!p.mk2p.lv.on, "held until log is written"); a(&mut p, "log", &lim); a(&mut p, "live", &lim); assert!(p.mk2p.lv.on);
    let h = std::thread::spawn(|| {}); while !h.is_finished() { std::thread::yield_now(); } p.mk2p.lv.h = Some(h); recs(&rx); p.mk2pl_tick(); let r = recs(&rx); assert!(!p.mk2p.lv.on && p.mk2p.lv.dead && r.iter().any(|r| r["what"] == "live thread died")); p.mk2pl_tick(); assert!(recs(&rx).is_empty(), "said once"); a(&mut p, "log", &lim); a(&mut p, "live", &lim); assert!(!p.mk2p.lv.on && recs(&rx).iter().any(|r| r["err"].as_str().is_some_and(|e| e.contains("died"))));
    TEST_OPEN.with(|t| t.set(false)); let _ = std::fs::remove_dir_all(&dir);
}
#[path = "dip116_open_tests.rs"]
mod dip116_open_tests;
