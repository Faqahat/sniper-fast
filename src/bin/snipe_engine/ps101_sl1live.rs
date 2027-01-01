// =====================================================================================================================
// dip102 / dip103 SELLER ("sl1"), THE SENDING PART: the tries of a coin-slot both models arm, the position's exit, the caps.
// "sl1": "live" WORKS ONLY when all of this is so (`sl1_lv_no`, `sl1_lv_want`), else it is refused aloud and runs as log: the control file itself says
// "sl1_size", "sl1_loss_cap" and "sl1_fee_cap"; CROWDEXIT is live; the re-arm path, the holders' balances and the one-position rule are on; "sl1_rule" is
// "both"; the caps file is whole and no cap is reached; and the file said "log" before (a "live" at the first read, from "off", or after a cap, is HELD)
// The scores, the pick and the log: ps100_sl1.rs. The pure pieces (caps file, quiet exit, a coin-slot's tries): src/seller_live.rs.
//
// A PICK (both models, the same coin, landing slot s; decided on the arm's own thread at the end of s-2, our clock is in s-1) reaches the main loop at
// the END of on_exec, behind every decision of T2 / RA / BOTH on that tx (`sl1_lv_exec`). There it becomes tries, or a skip with its reason:
//   ONE COIN AT A TIME   a window, a position or a try on another coin that can still land: nothing
//   T2 / RA / BOTH FIRST any window on the coin, a position on it, our token account of it still open: nothing (the state arms' own gate, x90_gate). RA
//                        looks at the coin in slot s (its own list of dumps: exact) or waits for it: nothing ("sl1_ra_look": skip). One of them
//                        arms: SELLER's window ends at that moment ("superseded") and the sender sends nothing more of it. T2 and RA never wait for its
//                        tries; BOTH waits for one that is still out, to the end of that slot at most ("sl1_inflight": "free": it does not either, dip109: not for
//                        one the main loop knows either. Two buys of one coin stay impossible: the second one's create of our token account fails; and that account
//                        is not closed before the last slot ANY try of the coin can land in, SELLER's too: `sl1_last_out`)
//   HIS BALANCE          B = sl1_b_share of what his token account really held at the end of s-2; not known, several accounts, 0 = no try. His sale
//                        already seen (his balance now <= B) = no try
//   THE LISTS, THE CAPS  he or a holder on the blocklist; the pause window, the breaker, the kill switch; the caps below
// A TRY (`send_try`, this file's own function: the shared sender function runs no line for it) = guard, buy account, buy, as every try; THE GUARD IS OURS
// with three conditions only: the last valid slot = s, HIS token account holds at most B. Before it is signed the built transaction is compared with
// that guard byte for byte: another one, or none = not sent ("sl1_no_check"). The limit is fixed: sl1_limit under the price at the end of s-2.
// WHEN     try i of slot s leaves sl1_start_ms + i x sl1_gap_ms behind the moment our clock entered s-1; none after s is over; none once his sale was seen.
// LANES    the run's routes, or the send plan's (arm "sl1"); only with room above the reserve in the lane's and the global bucket: never the token T2 /
//          RA / BOTH would take next. One try is built a pass, after every other arm's
// THE EXIT sold when sl1_quiet (2) whole slots passed without a buy of somebody else behind ours, sl1_cap (25) slots after our buy at the latest. No take
//          profit, no stop loss, no ms timer; 13.4 s on the clock when the feed stands still. Sent through the engine's own sell (`exit`): the sell path is not touched.
//          "sl1_yield": "ra" (the default): also sold as soon as RA waits for the coin or BOTH asks for it
//          THE CURVE'S END (a coin on PumpSwap cannot be sold by this engine): sold at once when its curve stands at 100 SOL or more; no try for a coin at 80 SOL
//          or more at the end of s-2 (skip "near_end"). The paper keeps the same two rules (src/seller_paper.rs)
// KEYS     a change of size, limit, tries, hold, CU price or a cap while a window is open ends that window ("keys"); what is worked out for an open window
//          (the limit, the room under the loss cap) takes the spend its tries are signed with
// A PAUSE  (the run's stop, the pause window, the breaker): no new window and no further coin-slot for an open one
// THE CAPS sl1_max_fills 60, sl1_fee_cap 0.30 (failed tries), sl1_loss_cap 0.50 (every open position counts as lost): one reached, or no room for a further
//          buy under the loss cap (asked once the open position has its result: a win makes room again) = back to log, held (dip108: "sl1_loss_cap" takes up to
//          1.00, for a size of 0.49; its default stays 0.50). dip109 "sl1_loss_from": what counts against sl1_loss_cap: "sum", the default: the net loss of the run, so
//          what it won makes room | "peak": what it gave back from the best point of the run's SELLER result (worked numbers in BUILD.md). They are kept in
//          <journal>.sl1caps (fills only a read found, the feed did not show, are in them too): a restart of the engine within the run goes on with them. A file that cannot be read or written = no live
//          dip110: each of the three also takes the word "off": that cap never stops SELLER (sl1_fee_cap and sl1_loss_cap must still be WRITTEN for a live: "off" is
//          written). What was spent is counted and kept as before, so a number put back counts from the run's true totals. With all three off SELLER'S ONLY MONEY
//          STOPS ARE THE RUN'S OWN, which stop every arm: the kill switch and the profit lock (they count from this ENGINE start's balance, not from the run's first
//          one, and look every 2 s), the breaker, the fee budget of 24 h, the pause window
// A SLOT LONGER (dip108) "sl1_deadline_slots": 1 (0, the default: as above): the tries for slot s are good for s + 1 too (the guard's last valid slot); when and how many
//          leave, the limit, B and what stops them stay s's own. Checked on chain in s + 1: his balance as it is THEN, the limit from the end of s-2. The window stays
//          open for that slot (T2 / RA / BOTH end it as ever; BOTH waits for a try that is out to the end of s + 1). NOT where RA looks at the coin in s + 1 (a dump
//          of s-2: known at the pick): RA waits for a coin whose tries can still land, so those tries stay s's alone. The fill of one of two neighbouring slots' tries
//          makes the other fail (our token account exists)
// THE GROUP (dip108) "sl1_group_log": "log" ("off", the default): records only: who bought right behind the coin's create (BUNDLEBAIT's launch run; it must be log or live)
//          and, while we hold, the first sale of one of them or of the launcher, with our open result at that moment: sl1_group, sl1_group_sale
// RECORDS  presend_live_arm (kind "sl1"), sl1_slot (each coin-slot given to the sender), sl1_skip, presend_attempt / _fill / _exit / _realized of kind
//          "sl1", sl1_budget, sl1_live_status each minute; run_end dip100_seller.live
// =====================================================================================================================
use super::ps100_sl1::{K_MODE, Pick};
use super::ps55_mh1::M3;
use super::ps90_x::{self as x90, XKeys, SL1};
use super::*;
use arbx::feeds::clock::now_ns;
use arbx::seller_live::{CapKeys, Caps, Quiet, Shot, Shots, OFF};
use arbx::seller_paper::{SELL_AT, START_MAX};
use std::collections::BTreeMap;
use std::sync::atomic::AtomicUsize;
use std::sync::RwLock;

/// THE LOCK: false = "sl1": "live" is refused in a run that sends. Only the owner's word changes it (dip103, 25 Dec: built with true on his word "prepare to
/// take it live"; the switch itself is the control file's, with everything `sl1_lv_no` asks for)
pub const RELEASED: bool = true;

// ---------------------------------------------------------------------------------------------------------------- the keys
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LKeys { pub start_ms: u64, /// 0: a slot / the tries
    pub gap_ms: u64, pub quiet: u64, pub cap: u64, pub fills: u64, pub fees: u64, pub loss: u64, /// 0: the run's
    pub cu_price: u64, /// a coin-slot in which RA looks at the coin: false = no try
    pub ra_try: bool, /// true: sold as soon as RA waits for the coin
    pub yield_ra: bool, /// true: RA / BOTH do not wait for a SELLER window's tries that are still out
    pub free: bool, /// dip109 "sl1_loss_from": true = "peak"
    pub peak: bool, /// dip108: a coin-slot's tries are good for this many slots more
    pub dl: u64, /// dip108: the launch run's first sale while we hold is recorded
    pub grp: bool, /// dip113 (ps116_more.rs): tries by the kind of leader, the extra tries' own lanes
    pub by: [u8; 3], pub xl: u64 }
impl Default for LKeys { fn default() -> LKeys { let c = CapKeys::default(); LKeys { start_ms: 160, gap_ms: 0, quiet: 2, cap: 25, fills: c.fills, fees: c.fees, loss: c.loss, cu_price: 0, ra_try: false, yield_ra: true, free: false, peak: false, dl: 0, grp: false, by: [0; 3], xl: 0 } } }
/// NO DEFAULTS FOR MONEY: "live" is refused until the control file itself says a buy's size and both caps (a value that was refused is not said; "off" is)
pub const MONEY: [&str; 3] = ["sl1_size", "sl1_loss_cap", "sl1_fee_cap"];
pub const LKEYS: [&str; 11] = ["sl1_start_ms", "sl1_gap_ms", "sl1_quiet", "sl1_cap", "sl1_max_fills", "sl1_fee_cap", "sl1_loss_cap", "sl1_cu_price", "sl1_ra_look", "sl1_yield", "sl1_inflight"];
/// dip108 / dip109: these stand in the state and the records only while they are not at their default (without them every record is dip106's)
pub const LKEYS2: [&str; 5] = ["sl1_deadline_slots", "sl1_group_log", "sl1_loss_from", "sl1_tries_by", "sl1_extra_lanes"];
/// dip110: a cap as the state and the records say it: its number, or "off"
pub(super) fn cap_said(x: u64, n: impl FnOnce(u64) -> serde_json::Value) -> serde_json::Value { if x == OFF { "off".into() } else { n(x) } }
impl LKeys {
    pub fn state(&self) -> Vec<(&'static str, serde_json::Value)> {
        LKEYS.into_iter().zip([self.start_ms.into(), self.gap_ms.into(), self.quiet.into(), self.cap.into(), cap_said(self.fills, |x| x.into()), cap_said(self.fees, |x| (x as f64 / 1e9).into()), cap_said(self.loss, |x| (x as f64 / 1e9).into()), self.cu_price.into(),
            if self.ra_try { "try" } else { "skip" }.into(), if self.yield_ra { "ra" } else { "own" }.into(), if self.free { "free" } else { "wait" }.into()])
            .chain(self.state2().into_iter().zip(LKeys::default().state2()).filter(|(a, d)| a != d).map(|x| x.0)).collect()
    }
    /// dip108: the new keys, at their default too
    pub fn state2(&self) -> [(&'static str, serde_json::Value); 5] { [(LKEYS2[0], self.dl.into()), (LKEYS2[1], if self.grp { "log" } else { "off" }.into()), (LKEYS2[2], if self.peak { "peak" } else { "sum" }.into()), (LKEYS2[3], ps116_more::said_by(&self.by)), (LKEYS2[4], ps116_more::said_lanes(self.xl))] }
    /// one key (Err: refused, unchanged)
    pub fn set(&mut self, key: &str, x: &serde_json::Value) -> std::result::Result<(), String> {
        let i = |lo: u64, hi: u64| x.as_u64().filter(|v| (lo..=hi).contains(v)).ok_or_else(|| format!("an integer {lo}..{hi}"));
        let f = |lo: f64, hi: f64| x.as_f64().filter(|v| *v >= lo && *v <= hi).map(|v| (v * 1e9).round() as u64).ok_or_else(|| format!("a number {lo}..{hi}"));
        // dip110: the three caps: the word "off" too, as it stands here (one that only looks like it is refused, and is told so)
        let cap = |n: std::result::Result<u64, String>| match x.as_str() { Some("off") => Ok(OFF), Some(w) if w.trim().eq_ignore_ascii_case("off") => n.map_err(|e| format!("{e}, or \"off\"")), _ => n };
        match key {
            "sl1_start_ms" => self.start_ms = i(0, 400)?, "sl1_gap_ms" => self.gap_ms = i(0, 200)?, "sl1_quiet" => self.quiet = i(1, 25)?, "sl1_cap" => self.cap = i(1, 60)?,
            "sl1_max_fills" => self.fills = cap(i(1, 60))?, "sl1_fee_cap" => self.fees = cap(f(0.001, 0.30))?, "sl1_loss_cap" => self.loss = cap(f(0.001, 1.00))?, "sl1_cu_price" => self.cu_price = i(0, 500_000)?,
            "sl1_ra_look" => self.ra_try = match x.as_str() { Some("skip") => false, Some("try") => true, _ => return Err("skip | try".into()) },
            "sl1_yield" => self.yield_ra = match x.as_str() { Some("own") => false, Some("ra") => true, _ => return Err("own | ra".into()) },
            "sl1_inflight" => self.free = match x.as_str() { Some("wait") => false, Some("free") => true, _ => return Err("wait | free".into()) },
            "sl1_deadline_slots" => self.dl = i(0, 1)?,
            "sl1_group_log" => self.grp = match x.as_str() { Some("off") => false, Some("log") => true, _ => return Err("off | log".into()) },
            "sl1_loss_from" => self.peak = match x.as_str() { Some("sum") => false, Some("peak") => true, _ => return Err("sum | peak".into()) },
            "sl1_tries_by" => self.by = ps116_more::parse_by(x)?, "sl1_extra_lanes" => self.xl = ps116_more::parse_lanes(x, ps116_more::opened())?,
            _ => return Err("unknown sl1 key".into()),
        }
        Ok(())
    }
    /// dip110: the caps in the mode's own words
    fn caps_said(&self) -> String {
        if [self.fills, self.fees, self.loss] == [OFF; 3] { return "none: only the run's own limits stop it (kill switch, profit lock, breaker, fee budget)".into(); }
        let or = |x: u64, none: &str, s: String| if x == OFF { none.to_string() } else { s };
        format!("{} / {} / {}", or(self.fills, "no fill cap", format!("{} fills", self.fills)), or(self.fees, "no fee cap", format!("{:.3} SOL fees", self.fees as f64 / 1e9)),
            or(self.loss, "no loss cap", format!("{:.3} SOL loss{}", self.loss as f64 / 1e9, if self.peak { " from the run's best point" } else { "" })))
    }
    pub fn caps(&self) -> CapKeys { CapKeys { fills: self.fills, fees: self.fees, loss: self.loss, peak: self.peak } }
}

// ---------------------------------------------------------------------------------------------------------------- the sender's side
/// a live window as the sender reads it: its coin-slots, the guard's program and allowlist
pub struct Wn { pub shots: Shots, pub g: ps43_guard::G43, /// the last slot a try that went to a lane is good for (0: none did)
    pub out: AtomicU64 }
/// main loop <-> sender (in Sh47; one relaxed load per window per pass while SELLER has had no window)
#[derive(Default)]
pub struct ShS { wins: RwLock<FxHashMap<u64, Arc<Wn>>>, n: AtomicUsize, pub cu_price: AtomicU64, pub sent: AtomicU64, pub dry: AtomicU64, pub skips: Mutex<BTreeMap<&'static str, u64>> }
/// 0.5 % of a pump coin's supply (10^15 units)
const GRP_BIG: u64 = 5_000_000_000_000;
/// ended windows kept closed (a window the sender still holds in its hands must be found here, and closed)
const KEEP: usize = 64;
impl ShS {
    #[inline]
    pub fn get(&self, id: u64) -> Option<Arc<Wn>> { if self.n.load(Ordering::Acquire) == 0 { return None; } self.wins.read().unwrap_or_else(|e| e.into_inner()).get(&id).cloned() }
    /// BEFORE the window goes to the sender's list
    pub fn put(&self, id: u64, w: Arc<Wn>) {
        let mut g = self.wins.write().unwrap_or_else(|e| e.into_inner());
        while g.len() >= KEEP { let o = *g.keys().min().unwrap(); g[&o].shots.close(); g.remove(&o); }
        g.insert(id, w);
        self.n.store(g.len(), Ordering::Release);
    }
    /// dip111: there are windows (ended ones too: they are kept a while)
    #[inline]
    pub fn any(&self) -> bool { self.n.load(Ordering::Relaxed) > 0 }
    pub fn close(&self, id: u64) { if let Some(w) = self.wins.read().unwrap_or_else(|e| e.into_inner()).get(&id) { w.shots.close(); } }
    pub fn skip(&self, why: &'static str) { *self.skips.lock().unwrap_or_else(|e| e.into_inner()).entry(why).or_default() += 1; }
}
/// a due try in SELLER's own queue (dip111: and SELLER2's, behind SELLER's; dip112: and SWEEP's, between the two), `arm`: whose (ps90_x.rs)
pub struct Job { pub(super) w: SWin, pub x: Arc<Wn>, pub s: Shot, pub arm: usize }

/// a try takes a lane only with room ABOVE the reserve (half the burst) in its lane's and the global bucket (KESTREL's rule)
pub fn rate_ok(global: &send::TokenBucket, lane: &send::TokenBucket, now: u64) -> std::result::Result<(), &'static str> {
    if !lane.peek_n(now, 1 + ps55_mh1::reserve(lane.burst())) { return Err("sl1_reserve_lane"); }
    if !global.peek_n(now, 1 + ps55_mh1::reserve(global.burst())) { return Err("sl1_reserve_global"); }
    Ok(())
}
/// the guard of a run: our program, the last valid slot and one balance condition; no floors
pub fn guard(program: Pk, allowlist: Option<Pk>) -> ps43_guard::G43 {
    ps43_guard::G43 { mode: ps43_guard::Mode::Deadline, program, n: 1, theta: 1.0, max_leavers: 0, min_pct: 0.0, ab: false, allowlist, max_age_ms: 600_000, curve_deep: None, floor_rearm: true }
}
/// THE HOLDER CHECK IS IN THE BUILT INSTRUCTIONS: the guard's place holds exactly our guard with this slot, his token account and B
pub fn has_check(ixs: &[build::Ix], roles: &pl::Roles, g: &ps43_guard::G43, user: Pk, s: &Shot) -> bool {
    if s.b == 0 || s.acct == [0u8; 32] { return false; }
    let want = g.ix(user, s.end(), &ps43_guard::HSet::default(), 0, Some((s.acct, s.b)));
    let m = |v: &[build::Meta]| v.iter().map(|a| (a.key, a.signer, a.writable)).collect::<Vec<_>>();
    roles.guard.and_then(|i| ixs.get(i as usize)).is_some_and(|x| x.program == want.program && x.data == want.data && m(&x.accounts) == m(&want.accounts) && x.accounts.iter().any(|a| a.key == s.acct))
        && roles.buy.is_some_and(|b| roles.guard.is_some_and(|g| g < b))
}

/// dip112: THE CHECK STANDS IN THIS LIST, and before its one buy (a GBX copy: made from a list that passed `has_check`, asked again as it is signed)
pub fn holds_check(ixs: &[build::Ix], g: &ps43_guard::G43, user: Pk, s: &Shot) -> bool {
    let want = g.ix(user, s.end(), &ps43_guard::HSet::default(), 0, Some((s.acct, s.b)));
    let (Some(i), Some(b)) = (ixs.iter().position(|x| x.program == want.program && x.data == want.data), ixs.iter().position(|x| x.program == *arbx::snipe::PUMP)) else { return false };
    has_check(ixs, &pl::Roles { guard: Some(i as u8), buy: Some(b as u8), ..Default::default() }, g, user, s)
}

/// THE TRY'S INSTRUCTIONS: the guard (last valid slot = the coin-slot's, or the next with "sl1_deadline_slots"; his token account holds at most B), the token account, the buy with the fixed
/// smallest amount of tokens, the lane's tip; with a send plan its CU limit and tip. `cu`: (limit, price, the lane's tip)
#[allow(clippy::too_many_arguments)]
fn try_tx(user: Pk, enc: GuardEnc, w: &SWin, g: &ps43_guard::G43, s: &Shot, bh: [u8; 32], cu: (u32, u64, Option<(Pk, u64)>), p94: Option<&mut ps94_sp1::Tp>, tip96: Option<(Pk, u64)>, floors: u8) -> ps43_guard::GTry {
    let (no96, memo96) = (std::cell::Cell::new(""), ps96_tip::Memo::default());
    let now = arbx::fast::mono_ns();
    ps96_tip::build(p94, usize::MAX, tip96, floors, &no96, |g| build::compile_v0(user, &g.ixs, bh, &[], &[]).is_ok_and(|m| m.bytes.len() + 65 <= 1232), |cap, tip96|
        ps43_guard::try_ixs_k79(Some(g), w.id, true, false, &ps43_guard::HSet::default(), now, user, s.end(), bh, Some((s.acct, s.b)), cap, None, &[], &[], |d| guard_ix_enc(enc, d), |gix| {
            let (mut ixs, roles) = ps96_tip::body(&memo96, tip96.is_some(), gix, |gix| {
                let (mut ixs, roles) = att_ixs_fee(user, w, s.min_out, cu.0, cu.1, gix, cu.2);
                speed16::add_ll(&mut ixs, speed16::loaded_limit());
                (ixs, roles)
            });
            ps96_tip::put(&mut ixs, user, tip96, &no96);
            (ixs, roles)
        }))
}

/// SELLER's due tries of the pass, after every other arm's: ONE is built, the rest wait for the next pass (0.5 ms)
#[allow(clippy::too_many_arguments)]
pub(super) fn send_pass(sh: &Arc<Shared>, g105: &mut super::ps105_gbx::Snd105, sc: &mut SCfg, global: &mut send::TokenBucket, out: &crossbeam_channel::Sender<Out>, atx: &crossbeam_channel::Sender<Att>, q: &mut Vec<Job>, plan: Option<(&mut ps94_sp1::Snd94, &mut ps94_sp1::Lanes)>,
                        bits62g: &FxHashMap<String, Vec<u64>>, body: &mut Vec<u8>, req: &mut Vec<u8>, warned: &mut FxHashMap<String, u64>) {
    let mut plan = plan;
    while !q.is_empty() {
        let j = q.remove(0);
        if send_try(sh, g105, sc, global, out, atx, &j, plan.as_mut().map(|p| (&mut *p.0, &mut *p.1)), bits62g, body, req, warned) { break; }
    }
}

/// ONE SELLER TRY. -> true once one was built (signed). Every reason not to send comes before a lane's token is taken or is counted by its name
#[allow(clippy::too_many_arguments)]
fn send_try(sh: &Arc<Shared>, g105: &mut super::ps105_gbx::Snd105, sc: &mut SCfg, global: &mut send::TokenBucket, out: &crossbeam_channel::Sender<Out>, atx: &crossbeam_channel::Sender<Att>, j: &Job, plan: Option<(&mut ps94_sp1::Snd94, &mut ps94_sp1::Lanes)>,
            bits62g: &FxHashMap<String, Vec<u64>>, body: &mut Vec<u8>, req: &mut Vec<u8>, warned: &mut FxHashMap<String, u64>) -> bool {
    let (w, s, own) = (&j.w, &j.s, match j.arm { x90::SW1 => &sh.f47.sw1, x90::SL2 => &sh.f47.sl2, x90::SL3 => &sh.f47.sl3, x90::MK2 => &sh.f47.mk2, _ => &sh.f47.sl1 });
    let t0 = arbx::fast::mono_ns();
    // dip113: a try beyond the usual number (one load without its keys)
    let more = sh.f47.more(j.arm).filter(|m| m.is_on());
    let extra = more.is_some_and(|m| m.extra(s.sent));
    let skip = |why: &'static str| { let why = match j.arm { x90::SW1 => ps114_sw1live::ren(why), x90::SL2 => ps112_sl2live::ren(why), x90::SL3 => ps119_sl3live::ren(why), x90::MK2 => ps124_mk2live::ren(why), _ => why }; own.skip(why); if let Some(m) = more.filter(|_| extra) { m.leave(why); } };
    let slot = sh.cur_slot();
    if slot > s.slot { skip("sl1_slot_over"); return false; }
    // the window ended, his sale was seen: asked again right here (it left the sender's list a moment ago). FIRST the mark, then the question: a main
    // loop that closes the window and then reads the mark misses no try that can still land (`sl1_hi`)
    j.x.out.fetch_max(s.end(), Ordering::SeqCst);
    if let Some(why) = j.x.shots.alive(s.slot) { skip(why); return false; }
    // the run's own gate, as every arm's try: the stop, a position open anywhere, the fee budget, the breaker, the feed, the balance
    if let Some(why) = send_gate(sh, sc.cfg.one_position, w.spend) { skip(why); return false; }
    if w.blk.is_some() {
        // (dip111 "sl2_blocklist": "log": counted, not withheld)
        let k = match j.arm { x90::SW1 => Some(&sh.f47.sww.k), x90::SL2 => Some(&sh.f47.sw2), x90::SL3 => Some(&sh.f47.sw3), x90::MK2 => Some(&sh.f47.swm), _ => None };
        if let Some(k) = k.filter(|k| k.bl_log.load(Ordering::Relaxed)) { k.bl_would.fetch_add(1, Ordering::Relaxed); } else if sh.bl_send_live.load(Ordering::Relaxed) { skip("blocklist_withheld"); return false; }
    }
    // the leader of the slot the try is FOR (it leaves in that slot or in the one before)
    let (leader, client) = lat::leader_of(s.slot).unwrap_or_default();
    if sc.cfg.b43.skip_client(&client) { skip("skip_client"); return false; }
    let class = lat::class(&client);
    let rkey = if sc.routes.contains_key(class) { class } else { "default" };
    let off = sh.f47.lanes_off.load(Ordering::Acquire);
    // the send plan's lanes for the arm "sl1", else the run's route
    let (mut plan, lanes) = match plan { Some((a, b)) => (Some(a), Some(b)), None => (None, None) };
    // bestland: a plan that came after this coin-slot's first try is asked for its own answer (never the old file's places in it)
    if let Some(p) = plan.as_mut() { p.renew(sh, w, s.slot, t0); }
    let r94 = plan.as_ref().zip(lanes.as_ref()).and_then(|(p, l)| p.lanes_of(w.id, s.slot).filter(|i| ps94_sp1::usable(l, *i, off)));
    let (rs, bits) = match (r94, lanes) {
        (Some(i), Some(l)) => { let x = &mut l[i]; (&mut x.0, &x.1[..]) }
        _ => { let Some(rs) = sc.routes.get_mut(rkey) else { skip("no_route"); return false }; (rs, bits62g.get(rkey).map_or(&[][..], |v| v.as_slice())) }
    };
    if rs.is_empty() { skip("no_route"); return false; }
    let act = if off == 0 { None } else { ps62g::active(off, bits) };
    if act.as_ref().is_some_and(|a| a.is_empty()) { skip("lanes_off"); return false; }
    let Some((bh, bh_age)) = (*BLOCKHASH_CACHE.lock().unwrap()).map(|(h, t, _)| (h, t.elapsed())) else { skip("no_blockhash"); return false };
    if bh_age > Duration::from_secs(20) { skip("blockhash_old"); return false; }
    let (rn, rk0) = ps62g::plan(&act, rs.len(), w.n as usize + w.id as usize);
    let at = |k: usize| ps62g::at(&act, k);
    let ri0 = at(rk0);
    // dip119 part 4 ("sl3_all13"; one relaxed load without a key): SELLER 3's tries 9 to 13 do not ask the half rule; one it would have left out never takes a Nozomi or Helius lane
    let (all13, out13) = (extra && j.arm == x90::SL3 && sh.f47.p2.all13(w.id), std::cell::Cell::new(false));
    let (rs, bits, ri, own_lane, path0) = match ps82_kestrel::pick(rn, rk0, |k| { let r = &mut rs[at(k)]; if j.arm == x90::SL3 || j.arm == x90::MK2 { ps119_sl3live::lane_ok(&r.path)?; } rate_ok(&*global, &r.bucket, t0)?; if extra { let h = ps116_more::half(r.path.budget_room()); if !all13 { h?; } else { if h.is_err() && ps125_sl3plan2::never_lane(&r.path) { sh.f47.p2.never.fetch_add(1, Ordering::Relaxed); return Err("all13_never_lane"); } out13.set(h.is_err()); } } take_rate(&mut *global, &mut r.bucket, t0, || r.path.fast_budget()) }) {
        Ok(k) => { let ri = at(k); let p0 = (ri != ri0).then(|| rs[ri0].path.name.clone()); (rs, bits, ri, false, p0) }
        Err(why) => {
            // dip113: NO USUAL LANE HAS ROOM: an extra try asks its own lanes, by the same rule and the same common limit
            let p0 = rs[ri0].path.name.clone();
            let m = more.filter(|_| extra).map_or(0, |m| m.lanes());
            let Some(xs) = (m != 0).then(|| sc.routes.get_mut(ps116_more::CLASS)).flatten() else { skip(why); return false };
            let xb = bits62g.get(ps116_more::CLASS).map_or(&[][..], |v| v.as_slice());
            let n = xs.len();
            // (its lanes stand in the order of the names the start command opened: `parse_lanes`. "lanes_off" does not know them and says so: they are switched off by the arm's own key)
            match ps82_kestrel::pick(n, s.sent as usize % n.max(1), |i| { if i >= 64 || m & (1 << i) == 0 { return Err(why); } let r = &mut xs[i]; rate_ok(&*global, &r.bucket, t0)?; take_rate(&mut *global, &mut r.bucket, t0, || r.path.fast_budget()) }) { Ok(i) => (xs, xb, i, true, Some(p0)), Err(why) => { skip(why); return false; } }
        }
    };
    let r = &mut rs[ri];
    // the run's CU price with its fee tier (or sl1_cu_price), limit and tip; then the plan's
    let (run_limit, run_price, tip, _) = psfeeab::att_fee(&sc.cfg, None, &client, r.path.tip(0));
    let run_price = ps43_b::tier_price(&sc.cfg.b43, s.sent, &client, run_price).0;
    let cu_price = match own.cu_price.load(Ordering::Relaxed) { 0 => run_price, p => p };
    let mut p94 = plan.as_mut().and_then(|p| p.sign(w, s.slot, t0, cu_price, run_limit));
    let (cu_price, _) = ps94_sp1::price_of(p94.as_ref(), cu_price, None);
    let (cu_limit, _) = ps96_tip::limit_of(p94.as_ref(), run_limit, None);
    let tip96 = ps96_tip::want(p94.as_mut(), bits.get(ri).is_some_and(|b| b & sh.f47.sp1.tip_off.load(Ordering::Acquire) != 0));
    let gt = try_tx(sc.user, sc.guard, w, &j.x.g, s, bh, (cu_limit, cu_price, tip), p94.as_mut(), tip96, plan.as_ref().map_or(0, |p| p.min_floors()));
    let (ixs, roles) = (&gt.ixs, gt.roles);
    // NOTHING LEAVES WITHOUT THE CHECK ON HIS BALANCE
    if !gt.used || !has_check(ixs, &roles, &j.x.g, sc.user, s) { skip("sl1_no_check"); warn_once(out, warned, "sl1_check", "the built transaction does not carry the holder check"); return true; }
    let raw = match build::compile_v0(sc.user, ixs, bh, &[], &[]) { Ok(m) => build::sign(&m, &sc.key), Err(e) => { skip("build_error"); warn_once(out, warned, "sl1_build", &e); return true; } };
    if raw.len() > 1232 { skip("too_big"); warn_once(out, warned, "sl1_size", &format!("{} bytes", raw.len())); return true; }
    let mut sig = [0u8; 64]; sig.copy_from_slice(&raw[1..65]);
    if let Err(e) = r.path.check(&raw) { skip("path_check"); warn_once(out, warned, &r.path.name, &format!("{e:#}")); return true; }
    // its guard failure (he has not sold: the everyday result) is told from the others at its landing
    ps43_guard::sg_l_note(&sig);
    if let Some(m) = more { m.signed(s.slot, &sig, extra, own_lane); }
    #[cfg(test)]
    ps82_kestrel::test_raw::note(w.id, slot, &raw);
    let seq = sh.seq.fetch_add(1, Ordering::Relaxed) + 1;
    let tag = pl::PS_TAG | seq;
    let t_send = now_ns();
    let t1 = arbx::fast::mono_ns();
    let x46 = psprobe46::X46 { probe: None, ab: 0, spend: w.spend, fr: w.fr, sv: w.vsol, st: w.vtok, min: s.min_out };
    let mut a = Att { sp: None, w: w.id, n: w.n, mint: w.mint, sig, tag, path: r.path.name.clone(), client: client.clone(), slot, deadline: s.end(), lim: s.lim, min_out: s.min_out, p_sign: w.vsol as f64 / w.vtok.max(1) as f64,
        sign_pos: w.pos, t_send, roles, tip: tip.map_or(0, |t| t.1) + p94.as_ref().map_or(0, |t| t.t.x.tip), wst: "dry", ob6: 0.0, grd: Grd::default(), fa: None, bd: None, x46, rf: None, rg: None, rv7: None };
    if let Some(t) = &p94 { let _ = sh.f47.sp1.tx.send(t.t); }
    // a failed try's fee on its own CU values (the main loop's fallback when the feed gave none)
    if cu_price != sc.cfg.cu_price || cu_limit != sc.cfg.cu_limit { ps43_b::tier_fee_note(&sig, psfeeab::fail_fee(cu_limit, cu_price)); }
    if !sc.cfg.dry {
        // registered BEFORE the write: the main loop knows the signature before its landing can arrive
        let _ = atx.send(a.clone());
        a.wst = if sc.cfg.b43.single_token { ps43_b::send_one_prepaid(r, &raw, tag, &sc.handle, body, req) } else { send_one(r, &raw, tag, &sc.handle, body, req) };
        own.sent.fetch_add(1, Ordering::Relaxed);
    } else { own.dry.fetch_add(1, Ordering::Relaxed); }
    let t2 = arbx::fast::mono_ns();
    let kind = x90::KINDS[j.arm];
    let mut rec = serde_json::json!({"ev": "presend_attempt", "w": a.w, "n": a.n, "mint": b58(&a.mint), "sig": bs58::encode(&a.sig).into_string(), "tag": seq, "path": a.path, "client": a.client,
        "leader": leader.chars().take(8).collect::<String>(), "slot": slot, "deadline": s.end(), "en_slot": w.en_slot, "vsol": w.vsol, "vtok": w.vtok, "p": a.p_sign, "lim": s.lim, "min_out": s.min_out, "spend": w.spend,
        "tip": a.tip, "cu": cu_limit, "cu_price": cu_price, "pos": [w.pos.0, w.pos.1, w.pos.2], "t": t_send, "w_status": a.wst, "dry": sc.cfg.dry, "build_us": (t1 - t0) as f64 / 1e3,
        "write_us": (t2 - t1) as f64 / 1e3, "bh_age_ms": bh_age.as_secs_f64() * 1e3, "bytes": raw.len(), "kind": kind,
        kind: {"for": s.slot, "try": s.sent, "of": s.n, "acct": b58(&s.acct), "b": s.b, "late_ms": t0.saturating_sub(s.t0 + (s.sent.max(1) - 1) as u64 * s.gap) as f64 / 1e6}});
    if let Some(p0) = path0 { rec["path_orig"] = p0.into(); }
    if more.is_some() { rec[kind]["extra"] = extra.into(); if own_lane { rec[kind]["own_lane"] = true.into(); } }
    // dip119: which start, which cell, whether part 4 let it out (only while one of its keys is there)
    if j.arm == x90::SL3 && sh.f47.p2.any() {
        let own = p94.as_ref().zip(plan.as_ref()).is_some_and(|(t, p)| p.own3(t));
        if own { if let Some(c) = sh.f47.p2.own.get(match class { "bam" => 0, "harmonic" => 1, _ => 9 }) { c.fetch_add(1, Ordering::Relaxed); } }
        if out13.get() { sh.f47.p2.let_out.fetch_add(1, Ordering::Relaxed); }
        rec[kind]["plan2"] = sh.f47.p2.rec(w.id, s.slot, class, own, out13.get());
    }
    if let (Some(t), Some(p)) = (&p94, plan.as_ref()) { p.note(out, &mut rec, t, &client, kind); }
    let _ = out.send(Out::Rec(rec));
    // dip112 GBX (one relaxed load without the key "gbx"; the normal try is with its lane and recorded): on a connected leader's slot the try's copy as a one-transaction bundle:
    // SELLER's by "gbx_sl1", SWEEP's by "sw1_gbx", SELLER2's and SELLER 3's never. Aimed at the slot the try is FOR; THE COPY'S OWN LIST is asked once more for the check on his balance
    if super::ps105_gbx::Snd105::on(sh) {
        let (most, n) = match j.arm { SL1 => (sh.f47.gbx.sl1.load(Ordering::Relaxed), None), x90::SW1 => match sh.f47.sww.gbx.load(Ordering::Relaxed) { 0 => (0, None), n => (2, Some(n)) }, _ => (0, None) };
        if most > 0 {
            let check = |v: &[build::Ix]| holds_check(v, &j.x.g, sc.user, s);
            g105.twin(sh, sc, out, atx, super::ps105_gbx::Try { w, att: &a, slot: s.slot, leader: &leader, ixs, bh, alts: &[], keep: &[], own: Some(super::ps105_gbx::Own { arm: kind, most, n, check: &check }) }, |i| p94.as_ref().zip(plan.as_ref()).and_then(|(t, p)| p.gbx_fee(t, i)));
        }
    }
    true
}

// ---------------------------------------------------------------------------------------------------------------- the main loop's side
/// a coin's last seen curve: SOL, tokens, the fee rate, the place of the trade
#[derive(Clone, Copy)]
struct Cv { v: u64, t: u64, fr: f64, pos: (u64, u32, i32) }
/// the open window: the coin, and who is watched for which slot (the last four)
struct Wm { id: u64, mint: Pk, sh: Arc<Wn>, who: VecDeque<(u64, Pk, Pk, u64)> }
/// dip108, a position's launch run: its coin, the wallets that bought right behind the create, the launcher's own; whether a member's sale was recorded, and
/// one of 0.5 % of the supply or more
struct Grp { w: u64, mint: Pk, land: u64, run: Vec<Pk>, own: [Pk; 3], any: bool, big: bool }
#[derive(Clone, Debug, Default)]
pub struct Cnt { pub picks: u64, pub slots: u64, pub skips: BTreeMap<&'static str, u64>, pub sales: u64, pub yields: u64, pub cap_errs: u64 }
#[derive(Default)]
pub struct Lv {
    /// the arm trades (dry: builds) now; it has been live in this run (its hooks run on: positions, results)
    pub on: bool, pub run: bool, pub held: bool, pub said: Option<String>,
    pub caps: Option<Caps>, pub caps_path: Option<String>, wtx: Option<crossbeam_channel::Sender<Caps>>, werr: Arc<Mutex<Option<String>>>,
    cur: FxHashMap<Pk, Cv>, win: Option<Wm>, /// the last window's coin and the slot its last try is good for
    last: Option<(Pk, u64)>, /// position -> its coin, its exit
    q: BTreeMap<u64, (Pk, Quiet)>, /// a coin BOTH asked for while we hold it
    wanted: Option<Pk>, clock: u64, status_at: Option<Instant>, pub n: Cnt, /// MONEY's keys the control file does not say
    pub unset: Vec<&'static str>, /// windows whose fill a read found: the caps have it, the feed's copy of it is not a second one
    read: VecDeque<u64>, /// dip108: the last window's named holders (slot, he, his account, B); position -> its coin's launch run
    who: VecDeque<(u64, Pk, Pk, u64)>, grp: BTreeMap<u64, Grp>, /// dip109 "sl1_inflight": "free": a coin's last slot a SELLER try can still land in, kept apart from the engine's `quiet`: it keeps no window
    /// waiting, but our token account of the coin is not closed before it (`sl1_last_out`). Empty with "wait"
    out: FxHashMap<Pk, u64>, /// dip109: the peak rule's best point was asked for in this engine (said once)
    peak_said: bool,
}

impl PsLive {
    /// why "sl1": "live" cannot be in this run (None: it can). The caps file is opened here
    pub(super) fn sl1_lv_no(&mut self) -> Option<String> {
        if !RELEASED && !self.cfg.dry { return Some("this build makes SELLER tries in a dry run only: its live is not released".into()); }
        if !self.sl1.lv.unset.is_empty() { return Some(format!("live needs its money written in the control file: {} (no defaults for money)", self.sl1.lv.unset.iter().map(|k| format!("\"{k}\"")).collect::<Vec<_>>().join(", "))); }
        if !self.cfg.rearm.on { return Some("live needs --presend-live-rearm on (its window and position are on that path)".into()); }
        if self.d43.book.is_none() { return Some("live needs --presend-live-tbal on (the holders' real balances)".into()); }
        if !self.cfg.one_position { return Some("live needs the one-position rule (--presend-live-one-position on)".into()); }
        if !self.sl1.k.b.both { return Some("live needs \"sl1_rule\": \"both\" (YOUNG alone is not the tested arm)".into()); }
        if !self.cfg.dry && !self.cx68.is_live() { return Some("live needs CROWDEXIT live first (its start checks our guard program for this wallet)".into()); }
        if self.sl1.lv.caps.is_none() {
            let Some(p) = self.sl1.lv.caps_path.clone().or_else(|| crate::arg("--dip-log").map(|p| format!("{p}.sl1caps"))) else { return Some("live needs --dip-log (its caps file is kept beside it)".into()) };
            match Caps::start(&p) { Ok(c) => { self.sl1_lv_say_caps(&c, &p); self.sl1.lv.caps = Some(c); self.sl1.lv.caps_path = Some(p); } Err(e) => return Some(format!("its caps file: {e}")) }
        }
        self.sl1_lv_peak();
        let k = self.sl1.k.l.caps();
        let size = (self.sl1.k.b.size * 1e9).round() as u64;
        let hit = self.sl1.lv.caps.as_ref().and_then(|c| c.over(&k, size));
        // (a cap set under what is spent already stops it like one that is reached: held until the file says "log" once)
        if hit.is_some() { self.sl1.lv.held = true; }
        hit.map(|(_, what)| format!("a cap of the run is reached: {what}"))
    }
    /// dip109 "sl1_loss_from": "peak": from here on the run's best point is in the caps file (a restart goes on with it); one that is not known is said
    fn sl1_lv_peak(&mut self) {
        if !self.sl1.k.l.peak || self.sl1.lv.peak_said { return; }
        let Some(c) = self.sl1.lv.caps.as_mut() else { return };
        let (had, best, starts) = (std::mem::replace(&mut c.keep, true), c.best, c.starts);
        self.sl1.lv.peak_said = true;
        if !had { self.sl1_lv_save(); }
        self.rec(serde_json::json!({"ev": "sl1_loss_from", "from": "peak", "best": best, "known": had || starts <= 1, "start": starts, "t": now_ns()}));
        self.line(format!("  SELLER loss cap counts from the run's best point: {:+.4} SOL now{}", best as f64 / 1e9,
            if had || starts <= 1 { "" } else { " (NOT KNOWN before this engine start: \"sl1_loss_from\" was not \"peak\" then; counted from the result at this start, or 0)" }));
    }
    fn sl1_lv_say_caps(&mut self, c: &Caps, p: &str) {
        self.rec(serde_json::json!({"ev": "sl1_caps", "path": p, "start": c.starts, "fills": c.fills, "fees": c.fees, "realized": c.realized, "orphan": c.orphan, "t": now_ns()}));
        self.line(format!("  SELLER caps of this run (engine start {}): {} fills, {:.4} SOL fees, {:+.4} SOL realized{} | {p}", c.starts, c.fills, c.fees as f64 / 1e9, c.realized as f64 / 1e9,
            if c.orphan > 0 { format!(", {:.3} SOL in positions an earlier engine left open (count as lost)", c.orphan as f64 / 1e9) } else { String::new() }));
    }
    /// the mode the keys ask for (None: a word that is no mode: what runs goes on, a hold stays), with everything that holds it back -> (the mode that runs, a
    /// refusal to say)
    pub(super) fn sl1_lv_want(&mut self, want: Option<M3>) -> (M3, Option<String>) {
        let want = match want { Some(m) => m, None if self.sl1.mode == M3::Live => M3::Live, None => return (self.sl1.mode, None) };
        // live is reached from a running log only: the first read of a run, and off, are held whatever else is missing (the hold must outlive a refusal for
        // another reason)
        if want == M3::Live && self.sl1.mode == M3::Off { self.sl1.lv.held = true; }
        if want != M3::Live { self.sl1.lv.held = false; self.sl1.lv.said = None; return (want, None); }
        // the refusal of a run that cannot send it at all comes first: it says the whole truth
        let no = self.sl1_lv_no().or_else(|| {
            self.sl1.lv.held.then(|| "a live at the first read, from off, or after a cap, is HELD: write \"log\", then \"live\"".to_string())
        });
        match no {
            None => { self.sl1.lv.said = None; (M3::Live, None) }
            Some(e) => { let new = self.sl1.lv.said.as_ref() != Some(&e); self.sl1.lv.said = Some(e.clone()); (M3::Log, new.then_some(e)) }
        }
    }
    /// the mode and the keys are set: the arm's place among the state arms, the thread's picks, the sender's price
    pub(super) fn sl1_lv_sync(&mut self) {
        let live = self.sl1.mode == M3::Live;
        let (k, l) = (self.sl1.k.b, self.sl1.k.l);
        let cu = self.sh.f47.sl1.cu_price.swap(l.cu_price, Ordering::Relaxed);
        self.sh.f47.more1.set(l.by, k.tries as u32, l.xl);
        let x = &mut self.x90.arms[SL1];
        let new = XKeys { size: (k.size * 1e9).round() as u64, limit: k.drop, k: Some(k.tries as u64), exit_slots: Some(l.cap + 1), max_fills: l.fills, fee_cap: l.fees, loss_cap: l.loss, ..XKeys::sl1() };
        // an open window signs with the size and the price of its opening: a change of any of them ends it, the next pick opens one with the new ones
        let changed = x.k != new || cu != l.cu_price;
        x.k = new;
        x.mode = self.sl1.mode;
        if live { x.budget = None; }
        let was = std::mem::replace(&mut self.sl1.lv.on, live);
        if live { self.sl1.lv.run = true; }
        self.sl1.sh.want.store(live, Ordering::Release);
        if live && !was { self.sl1_lv_writer(); }
        // (dip109: the rule may be asked for while it is live)
        self.sl1_lv_peak();
        if was && !live { self.x90_end_live(SL1, "mode"); } else if was && changed { self.x90_end_live(SL1, "keys"); }
    }
    /// the truth about the mode, for the minute status and the monitor: live / log / a live that is held or refused, and why
    pub(super) fn sl1_lv_say(&self) {
        let (l, b) = (&self.sl1.lv, self.x90.arms[SL1].budget);
        let held = self.sl1.mode == M3::Log && (l.held || l.said.is_some());
        *self.sl1.sh.state.lock().unwrap_or_else(|e| e.into_inner()) = super::ps100_sl1::Said { live: self.sl1.mode == M3::Live, held, why: if held { l.said.clone().or_else(|| b.map(String::from)) } else { None } };
    }
    pub(super) fn sl1_lv_meaning(&self) -> String {
        let (k, l, x) = (&self.sl1.k.b, &self.sl1.k.l, &self.x90.arms[SL1]);
        format!("SELLER LIVE{}: {:.3} SOL behind the named holder's sale, {} tries for each coin-slot{} from {} ms into the slot before, every try with the check on his balance (<= {:.1} %) and the slot{}; one coin at a time, T2 / RA / BOTH first; sold after {} slots without a buy, {} at the latest; caps {}",
            if self.cfg.dry { " IN A DRY RUN (nothing is sent)" } else { "" }, x.k.size as f64 / 1e9, k.tries, ps116_more::words(&l.by, l.xl), l.start_ms, k.b_share * 100.0, if l.dl > 0 { ", good for the next slot too" } else { "" }, l.quiet, l.cap, l.caps_said())
    }

    // ---- the caps ----
    /// the caps file is written by its own small thread (the tests: at once)
    fn sl1_lv_writer(&mut self) {
        if self.sl1.lv.wtx.is_some() || self.sl1.no_threads { return; }
        let Some(p) = self.sl1.lv.caps_path.clone() else { return };
        let (tx, rx) = crossbeam_channel::unbounded::<Caps>();
        let err = self.sl1.lv.werr.clone();
        let run = move || while let Ok(mut c) = rx.recv() { while let Ok(n) = rx.try_recv() { c = n; } if let Err(e) = c.save(&p) { *err.lock().unwrap_or_else(|e| e.into_inner()) = Some(e); } };
        match std::thread::Builder::new().name("sl1-caps".into()).spawn(run) { Ok(_) => self.sl1.lv.wtx = Some(tx), Err(e) => *self.sl1.lv.werr.lock().unwrap() = Some(format!("no thread: {e}")) }
    }
    fn sl1_lv_save(&mut self) {
        let Some(c) = self.sl1.lv.caps.clone() else { return };
        let bad = match (&self.sl1.lv.wtx, &self.sl1.lv.caps_path) {
            (Some(t), _) => t.send(c).err().map(|_| "its thread is gone".to_string()),
            (None, Some(p)) => c.save(p).err(),
            _ => Some("no path".into()),
        };
        if let Some(e) = bad { *self.sl1.lv.werr.lock().unwrap_or_else(|e| e.into_inner()) = Some(e); }
    }
    pub(super) fn sl1_lv_failed(&mut self, fee: u64) { if let Some(c) = self.sl1.lv.caps.as_mut() { c.failed(fee); self.sl1_lv_save(); } }
    pub(super) fn sl1_lv_fill(&mut self, w: u64) {
        // (the feed shows a fill a read had found: counted already)
        if let Some(i) = self.sl1.lv.read.iter().position(|x| *x == w) { self.sl1.lv.read.remove(i); return; }
        let Some((m, s)) = self.x90.arms[SL1].live.get(&w).map(|l| (l.mint, l.spend)) else { return };
        if let Some(c) = self.sl1.lv.caps.as_mut() { c.fill(&m, s); self.sl1_lv_save(); }
    }
    /// a fill of window `w` the feed did not show: a status read or a read of our token account found it (pslive.rs orphan, ps43.rs open_status43)
    pub(super) fn sl1_lv_read(&mut self, w: u64) {
        if self.x90_arm_of(w) != Some(SL1) { return; }
        self.sl1_lv_fill(w);
        if self.sl1.lv.read.len() >= 64 { self.sl1.lv.read.pop_front(); }
        self.sl1.lv.read.push_back(w);
    }
    /// tokens on a coin with no window named: SELLER's window on it, when that one sent tries and no other window came behind it (0: not ours). The other one may be
    /// forgotten already (pslive.rs tick() drops a settled window): then it took SELLER's window over ("superseded"), or a try of its could land behind SELLER's last
    /// slot (`quiet`: the coin's last slot a try could land in; SELLER's own never go past `en_slot`; kept while our token account is open)
    pub(super) fn sl1_lv_whose(&self, m: &Pk) -> u64 {
        let Some((w, l)) = self.x90.arms[SL1].live.iter().filter(|(_, l)| l.mint == *m && l.sent > 0).max_by_key(|x| *x.0) else { return 0 };
        if l.ended == Some("superseded") || self.quiet.get(m).is_some_and(|q| *q > l.en_slot) || self.win_behind(m, *w) { 0 } else { *w }
    }
    pub(super) fn sl1_lv_result(&mut self, w: u64, pnl: i64) {
        let Some(m) = self.x90.arms[SL1].live.get(&w).map(|l| l.mint) else { return };
        if let Some(c) = self.sl1.lv.caps.as_mut() { c.result(&m, pnl); self.sl1_lv_save(); }
    }
    /// a cap reached, no further buy that fits under the loss cap (asked once no position is open), or the caps cannot be written: back to log, held
    pub(super) fn sl1_lv_caps(&mut self) {
        if self.x90.arms[SL1].mode != M3::Live { return; }
        let (k, size) = (self.sl1.k.l.caps(), self.x90.arms[SL1].k.size);
        let e = self.sl1.lv.werr.lock().unwrap_or_else(|e| e.into_inner()).take();
        let hit = match e { Some(e) => { self.sl1.lv.n.cap_errs += 1; Some(("sl1_caps_file", format!("its caps cannot be written: {e}"))) } None => self.sl1.lv.caps.as_ref().and_then(|c| c.over(&k, size)) };
        let Some((why, what)) = hit else { return };
        let was = self.sl1.mode;
        self.sl1.mode = M3::Log; self.sl1.lv.held = true;
        self.sl1_lv_sync();
        self.x90.arms[SL1].budget = Some(why);
        self.sl1_lv_say();
        self.rec(serde_json::json!({"ev": "sl1_budget", "name": x90::NAMES[SL1], "why": why, "what": what, "fills": self.sl1.lv.caps.as_ref().map(|c| c.fills), "t": now_ns()}));
        self.rec(serde_json::json!({"ev": "presend_live_ledger_mode", "ok": true, "dip100": {K_MODE: "log"}, "was": {"dip100": {K_MODE: was.s()}}, "budget": why, "t": now_ns()}));
        self.line(format!("  SELLER CAP REACHED ({why}: {what}): back to LOG (an open position still exits)"));
        self.alert(arbx::alerts::Level::Warning, "dip_x90_budget", why, "⏸️", "SELLER back to LOG: a cap was reached", arbx::alerts::format::Body::new().kv("cap", why.to_string()).kv("what", what));
    }

    // ---- the picks ----
    /// RA looks at the coin in slot `s` or before (a dump on its list is due), or waits to arm on it
    pub(super) fn sl1_lv_ra(&self, m: &Pk, s: u64) -> bool {
        self.rm.as_ref().is_some_and(|r| r.cands.iter().any(|c| c.mint == *m && c.dump.tr.s + psrearm::RE_WAIT <= s) || r.defer.iter().any(|d| d.mint == *m))
    }
    /// BOTH found our position on a coin it wants (its own rule is unchanged: it waits)
    pub(super) fn sl1_lv_wanted(&mut self, m: &Pk) { if self.sl1.lv.q.values().any(|x| x.0 == *m) { self.sl1.lv.wanted = Some(*m); } }
    fn sl1_lv_try(&mut self, p: &Pick, launch_of: &dyn Fn(&Pk) -> Option<Launch>, reactive_open: &dyn Fn(&Pk) -> bool) -> std::result::Result<(), (&'static str, Option<&'static str>)> {
        let no = |w: &'static str| Err((w, None));
        let (k, l, x) = (self.sl1.k.b, self.sl1.k.l, self.x90.arms[SL1].k.clone());
        // ---- the time: the first try's moment on this machine's clock, a slot / the tries apart
        let cs = self.sh.cur_slot();
        if cs >= p.slot { return no("late"); }
        let slot_ns = match arbx::feeds::entries::SLOT_US.load(Ordering::Relaxed) { 0 => 400_000_000, us => us * 1_000 };
        let gap = if l.gap_ms > 0 { l.gap_ms * 1_000_000 } else { slot_ns / k.tries.max(1) as u64 };
        let t0 = arbx::fast::mono_ns().saturating_sub(now_ns().saturating_sub(p.t_slot)) + l.start_ms * 1_000_000;
        // ---- one coin at a time
        if self.sl1.lv.win.as_ref().is_some_and(|w| w.mint != p.mint) { return no("other_coin"); }
        if !self.sl1.lv.q.is_empty() || self.sh.pause_pos.load(Ordering::Relaxed) || !self.pos.is_empty() { return no("position_open"); }
        if self.sl1.lv.last.is_some_and(|(m, d)| m != p.mint && d + 1 >= p.slot) { return no("other_coin_in_flight"); }
        // the open window's own spend (its tries are signed with it), else the size a new one opens with
        let spend = match self.sl1.lv.win.as_ref().map(|w| w.id) { None => x.size, Some(id) => match self.x90.arms[SL1].live.get(&id) { Some(l) if l.ended.is_none() => l.spend, _ => return no("window_over") } };
        if !self.sl1.lv.caps.as_ref().is_some_and(|c| c.room(&l.caps(), spend)) { return no("caps"); }
        // an open window gets no further coin-slot where a new one would not open (x90_gate asks the same three for that one)
        if self.sl1.lv.win.is_some() { if self.rearm_halted() { return no("stopped"); } if self.paused47_peek() { return no("pause_window"); } if breaker_paused(&self.sh) { return no("breaker"); } }
        // ---- T2 / RA / BOTH first
        if !l.ra_try && self.sl1_lv_ra(&p.mint, p.slot) { return no("ra_looks"); }
        // ---- his balance: known then and now, in one account, not sold yet
        let b = (p.bal as f64 * k.b_share).floor() as u64;
        if b == 0 || b >= p.bal { return no("no_balance"); }
        match self.d43.book.as_ref().and_then(|q| q.one_account(&p.mint, &p.holder)) { Some((a, _)) if a != p.acct => return no("account_moved"), Some((_, q)) if q <= b => return no("sale_seen"), Some(_) => {} None => return no("no_balance") }
        if self.bl.is_some() { if let Some((_, role, _, _)) = self.bl_hit(&p.mint, &p.holder, "holder", None) { return Err(("blocklist", Some(role))); } }
        // ---- the fixed limit: from the price at the end of s-2, on this coin's curve
        let Some(c) = self.sl1.lv.cur.get(&p.mint).copied() else { return no("no_curve") };
        if !(p.v > 0.0) || p.v >= psrearm::RE_UNTRADE as f64 { return no("untradeable"); }
        // the curve could be full before our sale: this engine cannot sell the coin then (the paper's rule too: src/seller_paper.rs)
        if p.v >= START_MAX { return no("near_end"); }
        let vt = (c.v as f64 * c.t as f64 / p.v) as u64;
        let Some((min_out, lim, lim_v)) = pl::limit_min_out(p.v as u64, vt, spend, c.fr, k.drop) else { return no("untradeable") };
        // dip108: a slot longer, but never into a slot where RA looks at the coin (it would find our tries in its way: "inflight")
        let dl = if l.ra_try || !self.sl1_lv_ra(&p.mint, p.slot + l.dl) { l.dl } else { 0 };
        let shot = Shot { slot: p.slot, min_out, acct: p.acct, b, lim, t0, gap, n: k.tries, sent: 0, stop: None, dl };
        let mut j = serde_json::json!({"slot": p.slot, "holder": b58(&p.holder), "acct": b58(&p.acct), "real": p.bal, "b": b, "ev": [p.ev.0, p.ev.1], "vsol2": p.v, "lim_vsol": lim_v, "min_out": min_out, "tries": k.tries, "gap_ms": gap as f64 / 1e6, "start_ms": l.start_ms,
            "ms_left": t0 as f64 / 1e6 - arbx::fast::mono_ns() as f64 / 1e6});
        if l.dl > 0 { j["dl"] = dl.into(); }
        // ---- the window is there: one more coin-slot; else it opens
        let id = if let Some(w) = self.sl1.lv.win.as_mut() {
            if !w.sh.shots.put(shot) { return no("window_over"); }
            w.who.push_back((p.slot, p.holder, p.acct, b));
            while w.who.len() > 4 { w.who.pop_front(); }
            let id = w.id;
            self.x90_extend(SL1, id, shot.end());
            id
        } else {
            let launch = self.x90_gate(SL1, &p.mint, cs, c.v, true, launch_of, reactive_open).map_err(|e| (e.0, e.2))?;
            let id = self.wid + 1;
            let w = Arc::new(Wn { shots: Shots::default(), g: guard(self.cx68.program, self.cx68.allowlist), out: AtomicU64::new(0) });
            if !w.shots.put(shot) { return no("no_balance"); }
            // the sender's part first: it never sees a SELLER window without it
            self.sh.f47.sl1.put(id, w.clone());
            self.sl1.lv.win = Some(Wm { id, mint: p.mint, sh: w, who: VecDeque::from([(p.slot, p.holder, p.acct, b)]) });
            let cw = self.sl1.lv.n.slots;
            if self.x90_arm_live(SL1, p.mint, launch, cw, p.holder, p.slot - 2, shot.end(), (c.v, c.t, c.fr, c.pos), None, j.clone(), serde_json::json!({"seller": j.clone()})) != Some(id) { self.sh.f47.sl1.close(id); self.sl1.lv.win = None; return no("not_armed"); }
            self.bl_send_refresh(&p.mint, None);
            id
        };
        let mut r = j;
        r["ev"] = "sl1_slot".into(); r["w"] = id.into(); r["mint"] = b58(&p.mint).into(); r["t"] = now_ns().into(); r["dry"] = self.cfg.dry.into(); r["size"] = (spend as f64 / 1e9).into();
        self.rec(r);
        self.sl1.lv.n.slots += 1;
        Ok(())
    }
    /// disarm(): the last slot a try of this window can still land in: its tries carry their own last valid slot (`Shot::end`), so RA / BOTH do not wait
    /// for more than what really is out (None: not a SELLER window; Some(0): no try went out)
    pub(super) fn sl1_hi(&self, id: u64) -> Option<u64> {
        if !self.sl1.lv.run { return None; }
        let w = self.sh.f47.sl1.get(id)?;
        w.shots.close();
        Some(w.out.load(Ordering::SeqCst))
    }
    /// "sl1_inflight": "free": a SELLER window that ends keeps nobody waiting for its tries (as T2 / RA taking a state arm's coin over: the second fill of a
    /// coin fails on chain, our token account exists). "wait" (the default): the engine's rule for every ended window
    pub(super) fn sl1_free(&self, id: u64) -> bool { self.sl1.lv.run && self.sl1.k.l.free && self.sh.f47.sl1.get(id).is_some() }
    /// dip109 THE MARK "a try of window `id` on `mint` can land until slot `d`" (disarm(), drain_atts(): each writes it here first). -> true: a SELLER window with
    /// "free": the mark is SELLER's own and keeps NOBODY WAITING; false: the engine's `quiet` takes it, as ever (every other window; "wait")
    pub(super) fn sl1_mark(&mut self, id: u64, mint: &Pk, d: u64) -> bool {
        if !self.sl1_free(id) { return false; }
        let q = self.sl1.lv.out.entry(*mint).or_default(); *q = (*q).max(d);
        true
    }
    /// dip109: the last slot ANY try on `mint` can land in, SELLER's "free" ones too (0: none known). OUR TOKEN ACCOUNT IS NOT CLOSED BEFORE IT: the account is what
    /// makes a second buy fail; closed while a try is out, that try would buy again
    pub(super) fn sl1_last_out(&self, mint: &Pk) -> u64 { self.quiet.get(mint).copied().unwrap_or(0).max(if self.sl1.lv.out.is_empty() { 0 } else { self.sl1.lv.out.get(mint).copied().unwrap_or(0) }).max(self.sl2_last_out(mint)).max(self.sw1_last_out(mint)).max(self.sl3_last_out(mint)).max(self.mk2_last_out(mint)) }
    /// dip109: SELLER's own next window on a coin does wait for its own last tries, with "free" too
    pub(super) fn sl1_own_out(&self, mint: &Pk) -> bool { self.sl1.lv.out.get(mint).is_some_and(|q| *q >= self.sh.cur_slot()) }
    /// dip109: tick's housekeeping, beside `quiet`'s: marks of long ago go, except where our account of the coin is open
    pub(super) fn sl1_out_sweep(&mut self, slot_now: u64) {
        if self.sl1.lv.out.is_empty() { return; }
        let atas = &self.atas;
        self.sl1.lv.out.retain(|m, d| *d + 300 >= slot_now || atas.contains_key(m));
    }
    /// dip108, disarm(): how many slots later than its own a try of this window can land (0: every other window, and without "sl1_deadline_slots")
    pub(super) fn sl1_dl(&self, id: u64) -> u64 { if !self.sl1.lv.run { return 0; } self.sh.f47.sl1.get(id).map_or(0, |w| w.shots.dl()) }
    /// dip111, for SELLER2: the coin SELLER's tries are for and the last slot one of them can land in (the open window's, else the last one's)
    pub(super) fn sl1_out_at(&self) -> Option<(Pk, u64)> {
        let l = &self.sl1.lv;
        if !l.run { return None; }
        l.win.as_ref().map(|w| (w.mint, w.sh.shots.last().map_or(0, |s| s.end()))).or(l.last)
    }
    /// dip111: SELLER took coin-slot `slot`
    pub(super) fn sl1_has(&self, slot: u64) -> bool { self.sl1.lv.win.as_ref().is_some_and(|w| w.who.iter().any(|x| x.0 == slot)) }
    /// SELLER's window ended (disarm)
    pub(super) fn sl1_live_ended(&mut self, mint: &Pk, id: u64, _why: &'static str) {
        if let Some(w) = self.sl1.lv.win.take_if(|w| w.id == id) { let d = w.sh.shots.last().map_or(0, |s| s.end()); self.sl1.lv.last = Some((*mint, d)); self.sl1.lv.who = w.who; }
    }
    /// ONE EXECUTED TX, the very END of on_exec: the curves, his sale, the buys behind our position, the exits, the picks
    pub(super) fn sl1_lv_exec(&mut self, slot: u64, x: &arbx::feeds::ExecInfo, launch_of: &dyn Fn(&Pk) -> Option<Launch>, reactive_open: &dyn Fn(&Pk) -> bool) {
        for (i, e) in x.trades.iter().enumerate().filter(|(_, e)| e.vsol > 0) {
            let l = &mut self.sl1.lv;
            l.cur.insert(e.mint, Cv { v: e.vsol, t: e.vtok, fr: arbx::presend::fee_rate(e.fbps, e.cbps), pos: (slot, x.index as u32, i as i32) });
            if e.user == self.user { continue; }
            if e.buy { for q in l.q.values_mut().filter(|q| q.0 == e.mint) { q.1.buy(slot); } continue; }
            if !l.grp.is_empty() { self.sl1_grp_sale(slot, x.index as u64, e); }
            let l = &mut self.sl1.lv;
            // HIS SALE: his account is at or under B now (or we do not know it any more): nothing more for this slot and the next
            if let Some(w) = l.win.as_ref().filter(|w| w.mint == e.mint) {
                let mut n = 0;
                for (_, h, acct, b) in w.who.iter().filter(|q| q.1 == e.user) {
                    if self.d43.book.as_ref().and_then(|k| k.one_account(&e.mint, h)).is_none_or(|(a, q)| a != *acct || q <= *b) { n += w.sh.shots.sale(acct, slot); }
                }
                if n > 0 { l.n.sales += 1; }
            }
        }
        if self.sl1.lv.cur.len() > 60_000 { self.sl1.lv.cur.retain(|_, c| c.pos.0 + 40_000 > slot); }
        self.sl1_lv_pos(slot);
        if self.sl1.sh.n_picks.load(Ordering::Acquire) > 0 {
            let mut v: Vec<Pick> = std::mem::take(&mut *self.sl1.sh.picks.lock().unwrap_or_else(|e| e.into_inner()));
            self.sl1.sh.n_picks.store(0, Ordering::Release);
            if !self.sl1.lv.on { return; }
            // more than one coin in the same slot (1 slot in 150): YOUNG's best first
            v.sort_by(|a, b| b.slot.cmp(&a.slot).then(b.ev.0.total_cmp(&a.ev.0)));
            for p in v {
                self.sl1.lv.n.picks += 1;
                let r = self.sl1_lv_try(&p, launch_of, reactive_open);
                // dip111: SELLER took a coin-slot: no further try of SELLER2's
                if self.sl2.lv.run && r.is_ok() { self.sl2_seller_first(); }
                // dip112: nor of SWEEP's
                if self.sw1.lv.run && r.is_ok() { self.sw1_seller_first(); }
                // dip114: nor of SELLER 3's
                if self.sl3.lv.run && r.is_ok() { self.sl3_seller_first(); }
                // dip115: nor of MARKHOR 2's
                if self.mk2.lv.run && r.is_ok() { self.mk2_first_out("seller_first"); }
                if let Err((why, det)) = r {
                    *self.sl1.lv.n.skips.entry(why).or_default() += 1;
                    self.rec(serde_json::json!({"ev": "sl1_skip", "why": why, "by": det, "slot": p.slot, "mint": b58(&p.mint), "holder": b58(&p.holder), "clock": self.sh.cur_slot(), "t": now_ns()}));
                }
            }
        }
    }
    /// SELLER's positions: a new one gets its exit (and no price exit), a due one is sold
    fn sl1_lv_pos(&mut self, slot: u64) {
        if self.pos.is_empty() && self.sl1.lv.q.is_empty() { self.sl1.lv.clock = self.sl1.lv.clock.max(slot); return; }
        let (q, c) = (self.sl1.k.l.quiet, self.sl1.k.l.cap);
        let new: Vec<(u64, Pk, u64)> = self.pos.values().filter(|p| p.exit.is_none() && !self.sl1.lv.q.contains_key(&p.pid) && self.x90_arm_of(p.w) == Some(SL1)).map(|p| (p.pid, p.mint, p.land.0)).collect();
        for (pid, m, land) in new {
            self.sl1.lv.q.insert(pid, (m, Quiet::new(land, q, c)));
            if self.sl1.k.l.grp { self.sl1_grp_open(pid, m, land); }
        }
        let pos = &self.pos;
        self.sl1.lv.q.retain(|pid, x| pos.get(&x.0).is_some_and(|p| p.pid == *pid && p.exit.is_none()));
        if !self.sl1.lv.grp.is_empty() { let l = &mut self.sl1.lv; l.grp.retain(|pid, _| l.q.contains_key(pid)); }
        let next = slot > self.sl1.lv.clock;
        self.sl1.lv.clock = self.sl1.lv.clock.max(slot);
        let y = self.sl1.k.l.yield_ra;
        let due: Vec<(Pk, &'static str)> = self.sl1.lv.q.values().filter_map(|(m, x)| {
            // (asked on every tx: a full curve cannot be sold on)
            if self.sl1.lv.cur.get(m).is_some_and(|c| c.v >= SELL_AT) { return Some((*m, "sl1-curve-end")); }
            let ra = y && (self.sl1.lv.wanted == Some(*m) || self.rm.as_ref().is_some_and(|r| r.defer.iter().any(|d| d.mint == *m)));
            if ra { Some((*m, "sl1-yield")) } else if next { x.due(slot).map(|w| (*m, w)) } else { None }
        }).collect();
        self.sl1.lv.wanted = None;
        for (m, why) in due { if why == "sl1-yield" { self.sl1.lv.n.yields += 1; } self.exit(&m, why, slot, f64::NAN, now_ns()); }
    }
    // ---- dip108 "sl1_group_log": "log": records only, nothing reads them ----
    /// a position of ours began: who bought in the launch run right behind its coin's create (BUNDLEBAIT's own book of it), without the holder we waited for
    fn sl1_grp_open(&mut self, pid: u64, mint: Pk, land: u64) {
        let w = self.pos.get(&mint).map_or(0, |p| p.w);
        let named: Vec<Pk> = self.sl1.lv.who.iter().filter(|x| x.0 <= land).map(|x| x.1).next_back().into_iter().collect();
        let st = self.bb89.core.m.get(&mint);
        let mut run: Vec<Pk> = Vec::new();
        if let Some(st) = st {
            let pay: Vec<Pk> = st.run().iter().map(|r| r.0).collect();
            for k in st.cs.iter().filter(|e| e.buy && pay.contains(&e.payer)).flat_map(|e| [e.payer, e.user]) { if !named.contains(&k) && !run.contains(&k) && !st.is_own(&k) { run.push(k); } }
        }
        let own = st.map(|s| s.own.map(|k| if named.contains(&k) { [0; 32] } else { k }));
        let r = serde_json::json!({"ev": "sl1_group", "w": w, "pid": pid, "mint": b58(&mint), "land": land, "known": st.is_some(), "whole": st.is_some_and(|s| !s.ovf), "bundlebait": self.bb89.on(), "created": st.map(|s| s.cslot), "launcher": st.map(|s| b58(&s.own[1])),
            "named": named.iter().map(b58).collect::<Vec<_>>(), "run": run.iter().map(b58).collect::<Vec<_>>(), "t": now_ns()});
        self.rec(r);
        if let Some(own) = own { self.sl1.lv.grp.insert(pid, Grp { w, mint, land, run, own, any: false, big: false }); }
    }
    /// a sale of a coin we hold: the first one of a member, and the first of 0.5 % of the supply or more: its place and what our tokens were worth right behind it
    fn sl1_grp_sale(&mut self, slot: u64, idx: u64, e: &arbx::dip::TradeEvent) {
        let big = e.tok >= GRP_BIG;
        let Some((pid, g)) = self.sl1.lv.grp.iter_mut().find(|(_, g)| g.mint == e.mint && (g.run.contains(&e.user) || g.own.contains(&e.user)) && (!g.any || (big && !g.big))) else { return };
        let Some(p) = self.pos.get(&e.mint).filter(|p| p.pid == *pid && p.exit.is_none()) else { return };
        let first = !std::mem::replace(&mut g.any, true); g.big |= big;
        // sold in full right behind it, after pump's fee, against what the buy took (without its tip, fees and the account's rent)
        let out = (p.tokens as u128 * e.vsol as u128 / (e.vtok as u128 + p.tokens as u128).max(1)) as f64 * (1.0 - arbx::presend::fee_rate(e.fbps, e.cbps));
        let r = serde_json::json!({"ev": "sl1_group_sale", "w": g.w, "pid": pid, "mint": b58(&e.mint), "slot": slot, "idx": idx, "land": g.land, "held": slot.saturating_sub(g.land), "first": first, "user": b58(&e.user), "launcher": g.own.contains(&e.user),
            "sol": e.sol, "tok": e.tok, "pct": e.tok as f64 / 1e13, "vsol": e.vsol, "vtok": e.vtok, "tokens": p.tokens, "spend": p.spend, "open": (out - p.spend as f64) / 1e9, "t": now_ns()});
        self.rec(r);
    }
    pub(super) fn sl1_lv_json(&self) -> serde_json::Value {
        let (l, s, o) = (&self.sl1.lv, &self.sh.f47.sl1, Ordering::Relaxed);
        let k = self.sl1.k.l;
        let said = |x: u64| cap_said(x, |x| x.into());
        let mut j = serde_json::json!({"on": l.on, "held": !l.on && (l.held || l.said.is_some()), "why": l.said, "limits": {"size": self.x90.arms[SL1].k.size, "fills": said(k.fills), "fees": said(k.fees), "loss": said(k.loss)}, "dry": self.cfg.dry, "picks": l.n.picks, "slots": l.n.slots, "skips": l.n.skips, "sales_seen": l.n.sales, "yields": l.n.yields, "built_dry": s.dry.load(o), "sent": s.sent.load(o),
            "not_sent": *s.skips.lock().unwrap_or_else(|e| e.into_inner()), "arm": self.x90.arms[SL1].live_json(), "budget": self.x90.arms[SL1].budget,
            "caps": l.caps.as_ref().map(|c| serde_json::json!({"fills": c.fills, "fees": c.fees, "realized": c.realized, "orphan": c.orphan, "open": c.open.len(), "starts": c.starts}))});
        // (dip109: only while the cap counts from the best point)
        if k.peak { j["limits"]["loss_from"] = "peak".into(); if let Some(c) = l.caps.as_ref() { j["caps"]["best"] = c.best.into(); } }
        j
    }
    /// tick (only once it was live): the results, the caps, its status each minute
    pub(super) fn sl1_lv_tick(&mut self) {
        self.x90_drain(SL1);
        self.sl1_lv_caps();
        if self.sl1.lv.status_at.is_none_or(|t| t.elapsed() >= Duration::from_secs(60)) {
            let first = self.sl1.lv.status_at.replace(Instant::now()).is_none();
            if !first {
                let mut j = self.sl1_lv_json();
                if let Some(m) = self.sh.f47.more1.json() { j["more"] = m; }
                j["ev"] = "sl1_live_status".into(); j["t"] = now_ns().into();
                let c = self.sl1.lv.caps.clone().unwrap_or_default();
                self.line(format!("SL1 LIVE status: {}{} | picks {} -> coin-slots {} | tries {} | fills {} fees {:.4} realized {:+.4} SOL", self.sl1.mode.s(), if self.cfg.dry { " (dry)" } else { "" }, self.sl1.lv.n.picks, self.sl1.lv.n.slots,
                    self.sh.f47.sl1.sent.load(Ordering::Relaxed) + self.sh.f47.sl1.dry.load(Ordering::Relaxed), c.fills, c.fees as f64 / 1e9, c.realized as f64 / 1e9));
                self.rec(j);
            }
        }
    }
}

#[cfg(test)]
#[path = "dip102_sl1live_tests.rs"]
pub(super) mod dip102_sl1live_tests;
