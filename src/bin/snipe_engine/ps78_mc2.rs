// =====================================================================================================================
// dip78 MC2 "E5-follow" (owner 13 Dec 2026 ~7:40 PM PKT: "build it production ready, probe, and log mode"; spec
// ~/sniper-handoff/dip78/SPEC_MC2.md + its 12 Dec E5-decode update, ~/sniper-studies/sniper-e5decode-1211: the gate verified 284 / 284).
// MC2 does not guess the tokens (the selector is not cracked: ~/sniper-studies/sniper-e5sel2-1212): it FOLLOWS the sources' on-chain
// tries and copies their decoded gate. The keys / parse / mode machine: mc2ctl.rs. NOTHING OF MC2 RUNS until "mc2" reads log / probe /
// live (no tap, no state, no record, no line: one branch per executed arrival, per trade, per tick, per drained try).
// THE TRIGGER (the dip75 E5F decode, ps75_e5f.rs, reused): an executed OK tx whose fee payer is a source signer and that invokes the
//   source's program; the mint = the instruction's account at the source's index (E5 / 34YU on F2USdvPt..: 6; MCmC on 4LfgsxT5..: 8);
//   with "mc2_any_signer_on_program" an unknown payer invoking a source program counts too. Its type byte (data[1]) must be listed
//   (05 / 07 / 08 E5 incl. the type-08 probe tries, 06 MCmC). The block index comes from the feed's E5F tap (shared with E5F: the
//   union of both arms' signers), else from the tx's own pump events.
// THE WINDOW (spec 2 + the decode update): opens at a source try on a mint we follow from its create, age 8..3000 slots, the curve's
//   vSOL in [31.5, 90]; our tries start the SAME slot when the try's block index <= mc2_same_slot_idx (150), else the next slot;
//   further tries keep it open; it closes mc2_tail (2) slots after the last try (never past the last try + mc2_arm_max 4; a try seen
//   more than 4 slots late opens nothing), when vSOL leaves the band, at our fill (live), or in LOG at the first would-fill; a new
//   window on the mint only mc2_cooldown (2) slots after the close. One window per mint across every arm: a T2 / RA / other window,
//   our position or token account, a reactive position on the mint = no probe / live part (mc2_overlap); a live MC2 window is in
//   `armed` (T2 / RA / the reactive bot see the token armed: "blocked_armed", recorded mc2_overlap); a probe window is NOT (a T2 / RA
//   arm ends it "superseded", recorded).
// THE GATE t07 (exact, per try): S = the vSOL our previous try saw (<= 1 slot old: the S FRESHNESS rule = the executed feed at most
//   one slot behind the slot we send into; else no try), V = vSOL at the landing: buy only if S - V >= 2.0 SOL AND (S - V) x 1e6 >=
//   40,800 x S AND 31.5 <= V <= 90. LIVE / PROBE: min_out = our size's tokens at V_max = the highest V the gate allows (the same
//   mechanism as T2 / RA's 0.88 limit; V < 31.5 cannot be enforced on chain: a try whose V_max is below 31.5 is not sent). LOG: at every
//   trade of the mint in an armed slot (= a try of ours lands right behind it), S = the curve slot_txs / k block txs earlier (k = that
//   slot's tries); the first passing one is the would-fill, valued one slot later (E5F's layering).
// MODES: log = the windows, the verdicts, the per-slot try plan, the records (the paper's arm "mc2"); probe = log + REAL can-never-fill
//   tries (min_out u64::MAX; the same instructions, accounts, size, CU, lanes as live) on a sample of the windows (a deterministic hash
//   of mint + first-try slot < mc2_probe_rate), each landing recorded (mc2_probe); live = log + real buys on every window that passes
//   the overlap checks and mc2_filters_live: the PF1 machinery's live window (ext, ps63_pf1.rs) -> the regular fill / exit (mc2_exit 1
//   slot after the landing, the run's sell profile) / realized path; MC2's own budgets.
// SENDING (probe / live; the sender thread, ps78_mc2::send_try; T2 / RA / every other window's path is untouched): per slot
//   mc2_tries_jito (24) on a Jito / Agave leader, mc2_tries_batched (8) on BAM / Harmonic / Firedancer / unknown, x mc2_tail_rate (0.5)
//   from window slot mc2_tail_from (6); the base pre-send lanes of the run's routes (the lane-refusal walk), only with room ABOVE the
//   T2 / RA reserve in the lane's and the global bucket, then MC2's own mc2_max_tps bucket (30/s): LOWEST priority, after every other
//   due try of the pass; the tries the caps refused are counted. CU price = the run's (+ the B2 fee tier, as T2 / RA), no tip increase,
//   CU limit mc2_cu_limit (95,000), the plain Lighthouse slot deadline (the run's deadline slots, <= the window's last slot), v0.
// FILTERS: blocklist, bot depth, CROWDEXIT (the set at the open, the verdict at the would-fill / fill), the >= 6% holders, rearm_age,
//   QUIET and FRESHWHALE (R5's signals of the largest >= 6% holder) are FIELDS of every window and fill; "mc2_filters_live" names the
//   ones that block a window's probe / live part (empty by default: none).
// EARLY / R1 (log fields only): R1 = a buy burst >= 6 SOL by >= 3 buys in a slot or >= 8 SOL over 2 slots, vSOL 35..100, age 8..3000.
// RECORDS: mc2_window (one per window), mc2_probe (each probe landing / unseen), mc2_probe_send (each probe sent), mc2_fill, mc2_realized,
//   mc2_overlap, mc2_budget (state changes), mc2_live_end, mc2_status (every minute); presend_attempt / _land / presend_live_fill /
//   _realized "kind": "mc2"; presend_live_ledger_mode {dip78: {mc2: {..}}}; status " | MC2 ..."; run_end "dip78_mc2".
// =====================================================================================================================
use super::mc2ctl::{self as c2, Keys, Mode, Modes};
use super::ps55_mh1::Kv;
use super::ps75_e5f::{decode, entry, reference, ret_at, Fill, Src, St};
use super::*;
use std::collections::BTreeMap;
use std::sync::atomic::AtomicUsize;
use std::sync::RwLock;

/// the decoded gate (mode 07; f02 / f04): >= 2.0 SOL AND >= 40,800 ppm of S lower
pub const GATE_ABS: u64 = 2_000_000_000;
pub const GATE_PPM: u64 = 40_800;
/// our median landing behind a dump in block transactions (r125-r131): the log's "who lands first" line (as E5F)
pub const LAND_MED_TX: u64 = 30;
/// the re-arm's age limit (a field / filter)
pub const RE_AGE_MAX: u64 = 141;
/// probe sender windows' ids start here (never a real window's: those count from 1; dip46's probe windows are 1 << 40)
pub const M2P0: u64 = 1 << 41;
#[inline]
pub fn is_probe_id(w: u64) -> bool { (M2P0..M2P0 + (1 << 40)).contains(&w) }
const TAPE_MAX: usize = 2_048;
const LAST_MAX: usize = 262_144;
const TRY_POS_MAX: usize = 64;
const CTL_EVERY: Duration = Duration::from_secs(10);
const STATUS_EVERY: Duration = Duration::from_secs(60);
const HIST: usize = 20;
/// R1 (EARLY, log only): the burst rule's thresholds (the 12 Dec decode's best rule)
pub const R1_SLOT_SOL: u64 = 6_000_000_000;
pub const R1_SLOT_BUYS: u32 = 3;
pub const R1_TWO_SOL: u64 = 8_000_000_000;
pub const R1_VSOL: (u64, u64) = (35_000_000_000, 100_000_000_000);
/// an R1 fire counts for a window opened at most this many slots later
pub const R1_LOOKBACK: u64 = 10;

// ---------------------------------------------------------------------------------------------------------------- the pure parts
/// THE GATE t07 (the 12 Dec decode, exact; pure): S = the vSOL our previous try saw, V = the vSOL now
pub fn gate07(s: u64, v: u64, band: (u64, u64)) -> bool {
    if v < band.0 || v > band.1 || v >= s { return false; }
    let d = s - v;
    d >= GATE_ABS && d as u128 * 1_000_000 >= s as u128 * GATE_PPM as u128
}
/// the highest V the gate allows for S (pure): V <= S - max(2.0 SOL, ceil(40,800 x S / 1e6)), <= the band's top; None: below the band
pub fn gate_vmax(s: u64, band: (u64, u64)) -> Option<u64> {
    let rel = (s as u128 * GATE_PPM as u128).div_ceil(1_000_000) as u64;
    let v = s.checked_sub(GATE_ABS.max(rel))?.min(band.1);
    (v >= band.0).then_some(v)
}
/// our try's min tokens out (pure): `spend`'s tokens at the curve state V_max on the latest curve's k (V x T); fills only at V <= V_max.
/// -> (min_out, the limit price, V_max)
pub fn gate_min_out(vsol: u64, vtok: u64, spend: u64, fr: f64, vmax: u64) -> Option<(u64, f64, u64)> {
    if vsol == 0 || vtok == 0 || spend == 0 || vmax == 0 || vmax > vsol || !(0.0..1.0).contains(&fr) { return None; }
    let vl = vmax as f64;
    let tl = vsol as f64 * vtok as f64 / vl;
    let x = spend as f64 / (1.0 + fr);
    let q = (tl * x / (vl + x)).floor();
    if !(q >= 1.0) { return None; }
    Some((q as u64, vl / tl, vmax))
}
/// THE S FRESHNESS RULE (pure): the state we sign on is the executed feed's through `exec_slot`; a try for `slot` uses it only while
/// the feed is at most one slot behind (the decode: S <= 1 slot old)
#[inline]
pub fn s_fresh(exec_slot: u64, slot: u64) -> bool { exec_slot + 1 >= slot }
/// the tries of one slot (pure): the leader's client class, the window slot (0 = the window's first armed slot)
pub fn tries_for(class: &str, wslot: u64, k: &SKeys) -> u32 {
    let base = match class { "jito" | "agave" => k.tries_jito, _ => k.tries_batched };
    if wslot >= k.tail_from { ((base as f64 * k.tail_rate).round() as u32).max(1) } else { base }
}
/// the log's reference gap (pure): the block txs between two of our tries in a slot of `k` tries
pub fn gap_of(slot_txs: u64, k: u32) -> u64 { slot_txs.div_ceil(k.max(1) as u64).max(1) }
/// THE PROBE SAMPLE (pure, deterministic): a hash of the mint and the window's first-try slot
pub fn probe_hash(mint: &Pk, slot: u64) -> u64 {
    let mix = |mut z: u64| { z = (z ^ (z >> 30)).wrapping_mul(0xbf58476d1ce4e5b9); z = (z ^ (z >> 27)).wrapping_mul(0x94d049bb133111eb); z ^ (z >> 31) };
    let mut h = mix(slot.wrapping_add(0x9e3779b97f4a7c15));
    for c in mint.chunks(8) { let mut b = [0u8; 8]; b[..c.len()].copy_from_slice(c); h = mix(h ^ u64::from_le_bytes(b)); }
    h
}
#[inline]
pub fn sampled(h: u64, ppm: u64) -> bool { h % 1_000_000 < ppm }
/// THE RATE RULE (pure): an MC2 try takes a lane only with room ABOVE the reserve (half the burst) in its lane's and the global bucket
pub fn rate_ok(global: &send::TokenBucket, lane: &send::TokenBucket, now: u64) -> std::result::Result<(), &'static str> {
    if !lane.peek_n(now, 1 + ps55_mh1::reserve(lane.burst())) { return Err("mc2_reserve_lane"); }
    if !global.peek_n(now, 1 + ps55_mh1::reserve(global.burst())) { return Err("mc2_reserve_global"); }
    Ok(())
}
/// the lane: the planned one, else the class's next lanes in route order; a global refusal ends the walk (pure)
pub fn pick(n: usize, ri0: usize, mut take: impl FnMut(usize) -> std::result::Result<(), &'static str>) -> std::result::Result<usize, &'static str> {
    let mut last = "no_route";
    for k in 0..n {
        let j = (ri0 + k) % n;
        match take(j) { Ok(()) => return Ok(j), Err(e) if e == "rate_global" || e == "mc2_reserve_global" => return Err(e), Err(e) => last = e }
    }
    Err(last)
}
/// R1's per-mint state: this slot's buys and SOL, the previous slot's SOL, the last slot it fired
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct R1St { pub s: u64, pub n: u32, pub sol: u64, pub psol: u64, pub fired: u64 }
/// one buy into R1 (pure): true when the burst rule holds now and has not fired in this slot (the caller checks vSOL / age)
pub fn r1_buy(st: &mut R1St, slot: u64, sol: u64) -> bool {
    if st.s != slot { st.psol = if st.s + 1 == slot { st.sol } else { 0 }; st.s = slot; st.n = 0; st.sol = 0; }
    st.n += 1; st.sol = st.sol.saturating_add(sol);
    (st.sol >= R1_SLOT_SOL && st.n >= R1_SLOT_BUYS) || st.sol.saturating_add(st.psol) >= R1_TWO_SOL
}

// ---------------------------------------------------------------------------------------------------------------- the sender's view
/// a probe / live MC2 window as the sender sees it (by window id)
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct M2W { pub probe: bool, pub lo: u64 }
/// the keys the sender reads
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SKeys { pub tries_jito: u32, pub tries_batched: u32, pub tail_from: u64, pub tail_rate: f64, pub cu_limit: u32, pub band: (u64, u64), pub max_open: u64, pub max_tps: u32 }
impl SKeys {
    pub fn of(k: &Keys) -> SKeys {
        SKeys { tries_jito: k.tries_jito, tries_batched: k.tries_batched, tail_from: k.tail_from, tail_rate: k.tail_rate, cu_limit: k.cu_limit, band: k.vsol, max_open: k.max_open, max_tps: k.max_tps }
    }
}
impl Default for SKeys { fn default() -> SKeys { SKeys::of(&Keys::defaults(u64::MAX)) } }
/// the main loop <-> sender state of MC2 (in Shared; idle while MC2 has no probe / live window: one relaxed load per due window)
#[derive(Default)]
pub struct Sh2 {
    wins: RwLock<FxHashMap<u64, M2W>>,
    n: AtomicUsize,
    /// the executed feed's newest slot (the S freshness rule)
    pub exec: AtomicU64,
    keys: RwLock<SKeys>,
    /// MC2's own tries-per-second bucket (its rate, the bucket)
    tps: Mutex<Option<(u32, send::TokenBucket)>>,
    /// MC2's open live positions (mc2_max_open)
    pub open_pos: AtomicU64,
    pub sent: AtomicU64, pub dry: AtomicU64, pub psent: AtomicU64, pub pdry: AtomicU64,
    /// tries not sent, by reason (live / probe); of them the ones the rate caps refused
    pub skips: Mutex<BTreeMap<&'static str, u64>>, pub pskips: Mutex<BTreeMap<&'static str, u64>>, pub rate: Mutex<BTreeMap<&'static str, u64>>,
}
impl Sh2 {
    #[inline]
    pub fn get(&self, id: u64) -> Option<M2W> { if self.n.load(Ordering::Relaxed) == 0 { return None; } self.wins.read().unwrap_or_else(|e| e.into_inner()).get(&id).copied() }
    pub fn put(&self, id: u64, w: M2W) { let mut g = self.wins.write().unwrap_or_else(|e| e.into_inner()); g.insert(id, w); self.n.store(g.len(), Ordering::Relaxed); }
    pub fn del(&self, id: u64) { let mut g = self.wins.write().unwrap_or_else(|e| e.into_inner()); g.remove(&id); self.n.store(g.len(), Ordering::Relaxed); }
    pub fn n_wins(&self) -> usize { self.n.load(Ordering::Relaxed) }
    pub fn keys(&self) -> SKeys { *self.keys.read().unwrap_or_else(|e| e.into_inner()) }
    pub fn set_keys(&self, k: SKeys) {
        *self.keys.write().unwrap_or_else(|e| e.into_inner()) = k;
        let mut t = self.tps.lock().unwrap_or_else(|e| e.into_inner());
        if t.as_ref().is_none_or(|x| x.0 != k.max_tps) { *t = Some((k.max_tps, send::TokenBucket::new(k.max_tps as f64, (k.max_tps / 4).max(1)))); }
    }
    pub fn tps_peek(&self, now: u64) -> bool { self.tps.lock().unwrap_or_else(|e| e.into_inner()).as_ref().is_none_or(|t| t.1.peek(now)) }
    pub fn tps_take(&self, now: u64) { if let Some(t) = self.tps.lock().unwrap_or_else(|e| e.into_inner()).as_mut() { t.1.try_take(now); } }
    pub fn skip(&self, why: &'static str, probe: bool) { *(if probe { &self.pskips } else { &self.skips }).lock().unwrap_or_else(|e| e.into_inner()).entry(why).or_default() += 1; }
    /// a try the rate caps refused (MC2's own bucket, the reserve, a lane / the global bucket)
    pub fn rate_skip(&self, why: &'static str, probe: bool) { *self.rate.lock().unwrap_or_else(|e| e.into_inner()).entry(why).or_default() += 1; self.skip(why, probe); }
}

/// THE SENDER's pace of MC2 windows: at every new slot of a window its pace restarts at that slot's tries (leader class, tail rate), at
/// most that many intents in the slot
#[derive(Default)]
pub struct SendM2 { st: FxHashMap<u64, (u64, u32, u32)>, calls: u64 }
impl SendM2 {
    /// the tries of `slot` (the leader book: no network)
    pub fn k_of(slot: u64, wslot: u64, k: &SKeys) -> (u32, &'static str) {
        let c = lat::leader_of(slot).map(|x| x.1).unwrap_or_default();
        let class = lat::class(&c);
        (tries_for(class, wslot, k), class)
    }
    pub(super) fn due(&mut self, w: &mut SWin, m: &M2W, k: &SKeys, slot: u64, now: u64, slot_ns: u64) -> bool {
        self.calls += 1;
        let e = self.st.entry(w.id).or_insert((0, 0, 0));
        if e.0 != slot {
            let (n, _) = Self::k_of(slot, slot.saturating_sub(m.lo), k);
            *e = (slot, n, 0);
            w.pace = pl::Pace::new(now, n as u64, slot_ns.max(1));
        }
        // never more than the slot's tries (a long slot does not stretch the plan)
        if e.2 >= e.1 { return false; }
        if w.pace.due(now) { e.2 += 1; true } else { false }
    }
    /// windows gone leave the pace book (every ~4096 calls)
    pub fn gc(&mut self, sh: &Sh2) { if self.calls % 4096 == 0 && !self.st.is_empty() { self.st.retain(|id, _| sh.get(*id).is_some()); } }
}

/// THE SENDER: ONE MC2 TRY (probe or live) of a due window (after every other due try of the pass). Nothing of T2 / RA / any other
/// window's path runs here; the shared buckets are taken only above their reserve
#[allow(clippy::too_many_arguments)]
pub(super) fn send_try(sh: &Shared, sc: &mut SCfg, global: &mut send::TokenBucket, tctr: &mut ps43_b::TierCtr, out: &crossbeam_channel::Sender<Out>, atx: &crossbeam_channel::Sender<Att>,
                       w: &SWin, m: M2W, slot: u64, now: u64, bits62g: &FxHashMap<String, Vec<u64>>, body: &mut Vec<u8>, req: &mut Vec<u8>, warned: &mut FxHashMap<String, u64>) {
    let t0 = arbx::fast::mono_ns();
    let k = sh.m2.keys();
    let skip = |why: &'static str| sh.m2.skip(why, m.probe);
    if let Some(why) = send_gate(sh, sc.cfg.one_position, w.spend) { skip(why); return; }
    if !m.probe && sh.m2.open_pos.load(Ordering::Relaxed) >= k.max_open { skip("mc2_max_open"); return; }
    let exec = sh.m2.exec.load(Ordering::Relaxed);
    if !s_fresh(exec, slot) { skip("mc2_stale_s"); return; }
    // THE GATE: S = the latest curve the main loop gave the window; V_max for S; min_out = our tokens at V_max
    let Some(vmax) = gate_vmax(w.vsol, k.band) else { skip("mc2_band"); return };
    let Some((min_out, lim, _)) = gate_min_out(w.vsol, w.vtok, w.spend, w.fr, vmax) else { skip("untradeable"); return };
    let deadline = (slot + sc.cfg.deadline_slots).min(w.en_slot);
    if deadline < slot { skip("window_over"); return; }
    let (leader, client) = lat::leader_of(slot).unwrap_or_default();
    if sc.cfg.b43.skip_client(&client) { skip("skip_client"); return; }
    // MC2's own cap first (nothing taken), then a lane with room above the reserve, then MC2's token
    if !sh.m2.tps_peek(now) { sh.m2.rate_skip("mc2_tps", m.probe); return; }
    let class = lat::class(&client);
    let rkey = if sc.routes.contains_key(class) { class } else { "default" };
    let Some(rs) = sc.routes.get_mut(rkey) else { skip("no_route"); return };
    if rs.is_empty() { skip("no_route"); return; }
    let off62g = sh.f47.lanes_off.load(Ordering::Acquire);
    let act62g = if off62g == 0 { None } else { ps62g::active(off62g, bits62g.get(rkey).map_or(&[][..], |v| v.as_slice())) };
    if act62g.as_ref().is_some_and(|a| a.is_empty()) { skip("lanes_off"); return; }
    let (rn, rk0) = ps62g::plan(&act62g, rs.len(), w.n as usize + w.id as usize);
    let at = |j: usize| ps62g::at(&act62g, j);
    let ri0 = at(rk0);
    let ri = match pick(rn, rk0, |j| { let r = &mut rs[at(j)]; rate_ok(&*global, &r.bucket, now)?; take_rate(&mut *global, &mut r.bucket, now, || r.path.fast_budget()) }) {
        Ok(i) => at(i), Err(why) => { sh.m2.rate_skip(why, m.probe); return; } };
    sh.m2.tps_take(now);
    let path0 = (ri != ri0).then(|| rs[ri0].path.name.clone());
    let r = &mut rs[ri];
    let min_sig = if m.probe { psprobe46::PROBE_MIN_OUT } else { min_out };
    // the run's CU price (+ the B2 fee tier on its leaders, as T2 / RA), the run's tip on the path (no increase), MC2's CU limit
    let (_, cu_price, tip, fa) = psfeeab::att_fee(&sc.cfg, None, &client, r.path.tip(0));
    let (cu_price, _, tier) = ps43_b::tier_apply(&sc.cfg.b43, tctr, w.id, slot, &client, cu_price, fa);
    let cu_limit = k.cu_limit;
    let Some((bh, bh_age)) = (*BLOCKHASH_CACHE.lock().unwrap()).map(|(h, t, _)| (h, t.elapsed())) else { skip("no_blockhash"); return };
    if bh_age > Duration::from_secs(20) { skip("blockhash_old"); return; }
    // the plain Lighthouse slot deadline (no snipe-guard config, no band, no floors)
    let gt = ps43_guard::try_ixs_k46(None, w.id, false, false, &w.g43, t0, sc.user, deadline, bh, None, |d| guard_ix_enc(sc.guard, d), |gix| {
        let (mut ixs, roles) = att_ixs_fee(sc.user, w, min_sig, cu_limit, cu_price, gix, tip);
        speed16::add_ll(&mut ixs, speed16::loaded_limit());
        (ixs, roles)
    });
    let (ixs, roles) = (&gt.ixs, gt.roles);
    let raw = match build::compile_v0(sc.user, ixs, bh, &[], &[]) { Ok(m) => build::sign(&m, &sc.key), Err(e) => { skip("build_error"); warn_once(out, warned, "mc2_build", &e); return; } };
    if raw.len() > 1232 { skip("too_big"); warn_once(out, warned, "mc2_size", &format!("{} bytes", raw.len())); return; }
    let mut sig = [0u8; 64]; sig.copy_from_slice(&raw[1..65]);
    if let Err(e) = r.path.check(&raw) { skip("path_check"); warn_once(out, warned, &r.path.name, &format!("{e:#}")); return; }
    let seq = sh.seq.fetch_add(1, Ordering::Relaxed) + 1;
    let tag = pl::PS_TAG | seq;
    let t_send = arbx::feeds::clock::now_ns();
    let t1 = arbx::fast::mono_ns();
    let x46 = psprobe46::X46 { probe: None, ab: 0, spend: w.spend, fr: w.fr, sv: w.vsol, st: w.vtok, min: min_out };
    let mut a = Att { sp: None, w: w.id, n: w.n, mint: w.mint, sig, tag, path: r.path.name.clone(), client: client.clone(), slot, deadline, lim, min_out: min_sig, p_sign: w.vsol as f64 / w.vtok.max(1) as f64,
        sign_pos: w.pos, t_send, roles, tip: tip.map_or(0, |t| t.1), wst: "dry", ob6: 0.0, grd: Grd::default(), fa: None, bd: None, x46, rf: None, rg: None, rv7: None };
    // a failed try's fee on its own CU values (the main loop's fallback when the feed gave none)
    if tier.is_some_and(|t| t.on) || cu_limit != sc.cfg.cu_limit { ps43_b::tier_fee_note(&sig, psfeeab::fail_fee(cu_limit, cu_price)); }
    if !sc.cfg.dry {
        let _ = atx.send(a.clone());
        a.wst = if sc.cfg.b43.single_token { ps43_b::send_one_prepaid(r, &raw, tag, &sc.handle, body, req) } else { send_one(r, &raw, tag, &sc.handle, body, req) };
        if m.probe { sh.m2.psent.fetch_add(1, Ordering::Relaxed); } else { sh.m2.sent.fetch_add(1, Ordering::Relaxed); }
    } else if m.probe { sh.m2.pdry.fetch_add(1, Ordering::Relaxed); } else { sh.m2.dry.fetch_add(1, Ordering::Relaxed); }
    let t2 = arbx::fast::mono_ns();
    let wslot = slot.saturating_sub(m.lo);
    let mut rec = serde_json::json!({"ev": if m.probe { "mc2_probe_send" } else { "presend_attempt" }, "w": a.w, "n": a.n, "mint": b58(&a.mint), "sig": bs58::encode(&a.sig).into_string(), "tag": seq,
        "path": a.path, "client": a.client, "leader": leader.chars().take(8).collect::<String>(), "slot": slot, "deadline": deadline, "en_slot": w.en_slot,
        "vsol": w.vsol, "vtok": w.vtok, "p": a.p_sign, "lim": lim, "min_out": min_sig, "spend": w.spend, "tip": a.tip, "cu": cu_limit, "cu_price": cu_price,
        "pos": [w.pos.0, w.pos.1, w.pos.2], "t": t_send, "w_status": a.wst, "dry": sc.cfg.dry, "build_us": (t1 - t0) as f64 / 1e3, "write_us": (t2 - t1) as f64 / 1e3,
        "bh_age_ms": bh_age.as_secs_f64() * 1e3, "bytes": raw.len(), "kind": "mc2",
        "mc2": {"probe": m.probe, "first_slot": m.lo, "wslot": wslot, "class": class, "s": w.vsol, "v_max": vmax, "drop_sol": (w.vsol - vmax) as f64 / 1e9, "exec_slot": exec}});
    if m.probe { rec["would_min_out"] = min_out.into(); }
    if let Some(p0) = path0 { rec["path_orig"] = p0.into(); }
    if let Some(t) = tier { rec["tier"] = t.json(); }
    let _ = out.send(Out::Rec(rec));
}

// ---------------------------------------------------------------------------------------------------------------- the main loop's state
/// a log window (one per mint at a time)
#[derive(Clone, Debug)]
pub struct Win {
    pub id: u64, pub mint: Pk, pub src: usize, pub signer: Pk,
    /// the first try: slot, block index (None: not known), signature, type byte, CU price
    pub first: (u64, Option<u64>, [u8; 64], u8, Option<u64>),
    pub start: &'static str,
    pub tries: u32, pub try_slots: u32, pub last_try: u64, pub by_type: BTreeMap<u8, u32>, pub try_pos: Vec<(u64, u64)>,
    /// the armed slots [lo, hi]
    pub lo: u64, pub hi: u64,
    pub pre: St, pub fr: f64, pub age: u64,
    pub tape: Vec<St>, pub over: bool,
    /// landing positions judged, gate passes; the first pass (the would-fill / the crossing)
    pub n_pos: u32, pub n_wf: u32, pub wf: Option<Fill>,
    /// the log's gap of the slot judged last: (slot, gap, k)
    pub gap: (u64, u64, u32),
    pub rival_buy: Option<(u64, u64)>,
    pub closed: Option<(&'static str, u64)>,
    pub gates: serde_json::Value, pub block: Vec<&'static str>, pub r1: serde_json::Value,
    pub cx: Option<Arc<Vec<arbx::crowdexit::Member>>>, pub cx_v: Option<serde_json::Value>,
    /// probe: (sampled, hash); the probe / live sender window; why not armed; the other window on the mint
    pub probe: Option<(bool, u64)>, pub pid: Option<u64>, pub lid: Option<u64>, pub not_armed: Option<&'static str>, pub overlap: Option<&'static str>,
    pub fill: Option<serde_json::Value>,
    pub mode: Mode,
}
/// a probe sender window's main-loop story (kept until its tries are resolved)
#[derive(Clone, Debug)]
pub struct PWin { pub w: u64, pub mint: Pk, pub lo: u64, pub hi: u64, pub ended: Option<(&'static str, u64)>, pub sent: u32, pub landed: u32,
    pub tries: Vec<(u64, u64)>, pub cross: Option<(u64, u64)>, pub rival: Option<(u64, u64)> }
/// a probe landing waiting for its tape
#[derive(Clone, Debug)]
pub struct PLand { pub att: Att, pub res: String, pub err: String, pub fee: u64, pub slot: u64, pub idx: Option<u64>, pub t_rx: u64, pub at: Instant }
/// a live window (by its sender id)
#[derive(Clone, Debug)]
pub struct LW { pub w: u64, pub mint: Pk, pub lo: u64, pub hi: u64, pub sent: u64, pub lands: u64, pub fill: Option<serde_json::Value>, pub ended: Option<&'static str> }

#[derive(Clone, Debug, Default)]
pub struct Cnt {
    pub tries: u64, pub by_src: [u64; c2::SRC_MAX], pub any_signer: u64, pub type_skip: u64, pub no_mint: u64, pub late: u64, pub not_followed: u64, pub young: u64, pub old: u64,
    pub no_state: u64, pub vsol_out: u64, pub cooldown: u64,
    pub windows: u64, pub same_slot: u64, pub slots: u64, pub closes: BTreeMap<&'static str, u64>,
    pub wf: u64, pub valued: u64, pub ret: f64, pub rival_bought: u64, pub rival_first: u64, pub tape_over: u64,
    pub r1_fires: u64, pub r1_windows: u64,
    pub blocked: BTreeMap<&'static str, u64>, pub not_armed: BTreeMap<&'static str, u64>, pub overlaps: BTreeMap<String, u64>,
    // probe
    pub p_windows: u64, pub p_sampled_out: u64, pub p_atts: u64, pub p_landed: u64, pub p_unseen: u64, pub p_fees: u64, pub p_res: BTreeMap<String, u64>,
    pub p_ahead: Vec<u64>, pub p_next: u64, pub p_before: u64, pub p_first_us: u64, pub p_first_src: u64, pub p_would: u64, pub p_impossible: u64, pub p_superseded: u64,
    // live
    pub l_windows: u64, pub l_tries: u64, pub l_lands: u64, pub l_failed: u64, pub l_fee_failed: u64, pub fills: u64, pub wins: u64, pub realized: i64, pub rz_n: u64,
    pub exits: BTreeMap<&'static str, u64>, pub closed: u64, pub unsold: u64, pub l_ends: BTreeMap<&'static str, u64>,
}

pub struct Mc2 {
    pub ctl: Option<(String, Option<std::time::SystemTime>, Instant)>,
    /// the arm's mode was log / probe / live (or refused) once: only then anything of it is written
    pub used: bool,
    /// THE SWITCH the hot paths read (mode != off)
    pub on: bool,
    pub m: Modes, pub mode: Mode, pub k: Keys, pub cap: u64,
    pub latch: Option<&'static str>, pub trips: u64,
    pub clock: u64, pub wid: u64,
    pub last: FxHashMap<Pk, (St, f64)>,
    pub r1: FxHashMap<Pk, R1St>,
    pub open: FxHashMap<Pk, Win>, pub pend: Vec<Win>, pub cool: FxHashMap<Pk, u64>,
    /// windows waiting for their probe / live part (armed at the next executed pump tx: its launch and the reactive book)
    pub arm_q: Vec<Pk>,
    pub pw: FxHashMap<u64, PWin>, pub pby: FxHashMap<Pk, u64>, pub pn: u64,
    pub patts: FxHashMap<[u8; 64], (Att, bool)>, pub porder: VecDeque<(u64, [u8; 64], Instant)>, pub plands: Vec<PLand>,
    pub ptape: FxHashMap<Pk, VecDeque<St>>,
    pub live: FxHashMap<u64, LW>, pub lby: FxHashMap<Pk, u64>,
    pub fee_q: VecDeque<(u64, u64)>, pub fee_24h: u64,
    pub rz_tx: crossbeam_channel::Sender<(u64, i64)>, pub rz_rx: crossbeam_channel::Receiver<(u64, i64)>,
    pub n: Cnt, pub hist: VecDeque<String>, last_status: Option<Instant>, pub ctl_changes: u64, pub ctl_errors: u64,
}
impl Default for Mc2 {
    fn default() -> Mc2 {
        let (rz_tx, rz_rx) = crossbeam_channel::unbounded();
        Mc2 { ctl: None, used: false, on: false, m: Modes::default(), mode: Mode::Off, k: Keys::defaults(u64::MAX), cap: u64::MAX, latch: None, trips: 0, clock: 0, wid: 0,
            last: FxHashMap::default(), r1: FxHashMap::default(), open: FxHashMap::default(), pend: Vec::new(), cool: FxHashMap::default(), arm_q: Vec::new(),
            pw: FxHashMap::default(), pby: FxHashMap::default(), pn: 0, patts: FxHashMap::default(), porder: VecDeque::new(), plands: Vec::new(), ptape: FxHashMap::default(),
            live: FxHashMap::default(), lby: FxHashMap::default(), fee_q: VecDeque::new(), fee_24h: 0, rz_tx, rz_rx, n: Cnt::default(), hist: VecDeque::new(), last_status: None,
            ctl_changes: 0, ctl_errors: 0 }
    }
}
impl Mc2 {
    #[inline]
    pub fn is_signer(&self, k: &Pk) -> bool { self.k.src.iter().any(|s| s.signer == *k) }
    /// the state as one object (the mode + every key): the ledger-mode records' "dip78": {"mc2": ..}
    pub fn state(&self) -> serde_json::Value { let mut j = self.k.json(); j[c2::K_MODE] = self.mode.s().into(); j }
    /// a window's mode-dependent parts are on (probe / live)
    pub fn sends(&self) -> bool { self.mode.sends() }
}
fn r4(x: f64) -> f64 { (x * 1e4).round() / 1e4 }
fn sol(v: u64) -> f64 { v as f64 / 1e9 }
fn pct(v: &[u64], q: f64) -> Option<u64> { if v.is_empty() { return None; } let mut s = v.to_vec(); s.sort_unstable(); Some(s[((s.len() - 1) as f64 * q).round() as usize]) }

impl PsLive {
    // ------------------------------------------------------------------------------------------------ the control file
    pub(super) fn mc2_start(&mut self) {
        self.mc2 = Mc2 { ctl: self.cfg.ledger_ctl.clone().map(|p| (p, None, Instant::now())), cap: self.cfg.size_cap, k: Keys::defaults(self.cfg.size_cap), ..Default::default() };
        self.mc2_ctl_check(true);
    }
    pub(super) fn mc2_ctl_check(&mut self, force: bool) {
        let Some((path, mt0, at)) = self.mc2.ctl.clone() else { return };
        if !force && at.elapsed() < CTL_EVERY { return; }
        let mt = std::fs::metadata(&path).and_then(|m| m.modified()).ok();
        if let Some(c) = self.mc2.ctl.as_mut() { c.2 = Instant::now(); }
        if !force && mt == mt0 { return; }
        if let Some(c) = self.mc2.ctl.as_mut() { c.1 = mt; }
        let got = match std::fs::read(&path) { Ok(b) => c2::ctl_parse(&b, self.cfg.size_cap), Err(e) if e.kind() == std::io::ErrorKind::NotFound => c2::ctl_parse(b"{}", self.cfg.size_cap), Err(e) => Err(e.to_string()) };
        self.mc2_apply(got, &path);
    }
    fn mc2_out(&mut self, ok: bool, mut j: serde_json::Value, l: String) {
        j["ev"] = "presend_live_ledger_mode".into(); j["ok"] = ok.into(); if j.get("dip78").is_none() { j["dip78"] = true.into(); } j["t"] = arbx::feeds::clock::now_ns().into();
        self.rec(j);
        self.line(l);
    }
    fn mc2_note(&mut self, what: &str) {
        let s = arbx::feeds::clock::now_ns() / 1_000_000_000;
        self.mc2.hist.push_back(format!("{:02}:{:02}:{:02}Z {what}", (s / 3600) % 24, (s / 60) % 60, s % 60));
        while self.mc2.hist.len() > HIST { self.mc2.hist.pop_front(); }
    }
    /// apply the parsed keys (the tests call it directly): absent = the default, a refused value = the old one stays
    pub(super) fn mc2_apply(&mut self, got: std::result::Result<c2::Ctl, String>, path: &str) {
        let Ok(c) = got else { return };
        // only the arm's own switch at log / probe / live (or a refused value of it) makes it "used": "off" and the other keys alone write nothing
        if c.any && (matches!(c.mode, Kv::Val(Mode::Log) | Kv::Val(Mode::Probe) | Kv::Val(Mode::Live) | Kv::Bad) || (!c.errs.is_empty() && self.mc2.used)) { self.mc2.used = true; }
        if !self.mc2.used { let _ = self.mc2.m.step(&Kv::Absent, self.cfg.dry); return; }
        for (k, e) in c.errs.clone() {
            self.mc2.ctl_errors += 1;
            self.mc2_out(false, serde_json::json!({"key": k, "err": e, "path": path}), format!("  PRESEND LIVE LEDGER MODES dip78: \"{k}\" REFUSED ({e}): the old value stays"));
        }
        let was = self.mc2.state();
        let (was_mode, was_k) = (self.mc2.mode, self.mc2.k.clone());
        let k = c2::keys_after(&c, &was_k, self.mc2.cap);
        let step = self.mc2.m.step(&c.mode, self.cfg.dry);
        if step.held_now {
            self.mc2_out(false, serde_json::json!({"key": c2::K_MODE, "err": "held", "kept": "log", "path": path}),
                format!("  PRESEND LIVE LEDGER MODES dip78: \"{}\": \"{}\" HELD at log: it was in the control file when the run started (write \"log\", then \"probe\" / \"live\")", c2::K_MODE,
                    match c.mode { Kv::Val(m) => m.s(), _ => "?" }));
        }
        if step.refused_dry {
            self.mc2.ctl_errors += 1;
            self.mc2_out(false, serde_json::json!({"key": c2::K_MODE, "err": "probe / live in a dry run", "kept": "log", "path": path}),
                format!("  PRESEND LIVE LEDGER MODES dip78: \"{}\" probe / live REFUSED (a dry run): log", c2::K_MODE));
        }
        let mode = step.mode;
        // a mode back to probe / live clears the budget latch
        if mode.sends() && !was_mode.sends() { self.mc2.latch = None; }
        // the sources change / the arm goes off: every window ends here (their records are written); probe / live parts by the mode
        if was_mode != Mode::Off && (mode == Mode::Off || k.src != was_k.src || k.any != was_k.any) { self.mc2_close_all("keys"); }
        self.mc2.k = k.clone();
        self.mc2.mode = mode;
        self.mc2.on = mode != Mode::Off;
        if was_mode == Mode::Probe && mode != Mode::Probe { self.mc2_end_probes("mode"); }
        if was_mode == Mode::Live && mode != Mode::Live { self.mc2_end_live("mc2_mode"); }
        if mode == Mode::Off { self.mc2.last = FxHashMap::default(); self.mc2.r1 = FxHashMap::default(); self.mc2.cool.clear(); self.mc2.arm_q.clear(); }
        self.sh.m2.set_keys(SKeys::of(&k));
        self.mc2_tap();
        let now_s = self.mc2.state();
        if now_s != was {
            self.mc2.ctl_changes += 1;
            let ch: Vec<String> = now_s.as_object().unwrap().iter().filter(|(x, v)| was.get(x.as_str()) != Some(*v)).map(|(x, v)| format!("{x} {} -> {v}", was.get(x.as_str()).cloned().unwrap_or_default())).collect();
            let what = ch.join(", ");
            self.mc2_note(&what);
            let m = self.mc2_meaning();
            self.mc2_out(true, serde_json::json!({"dip78": {"mc2": now_s}, "was": {"dip78": {"mc2": was}}, "path": path}), format!("  PRESEND LIVE LEDGER MODES dip78: {what} ({path}) | {m}"));
        }
    }
    fn mc2_meaning(&self) -> String {
        let x = &self.mc2;
        let k = &x.k;
        let srcs = k.src.iter().map(|s| format!("{}.. on {}.. (mint = account {})", &b58(&s.signer)[..8], &b58(&s.program)[..8], s.mint_ix.map_or("scan".to_string(), |i| i.to_string()))).collect::<Vec<_>>().join(" / ");
        let base = format!("a window opens at an OK try (types {:?}) of {srcs}{} on a mint we follow from its create (vSOL {}..{} SOL, age {}..{} slots), our tries the same slot when the try is at block index <= {} (else the next), open while the tries keep coming, closed {} slots after the last (<= +{}), cooldown {} | gate t07: S - V >= 2.0 SOL and >= 4.08 % of S, V in the band, S <= 1 slot old",
            k.types, if k.any { " (and any signer on these programs)" } else { "" }, sol(k.vsol.0), sol(k.vsol.1), k.min_age, k.max_age, k.same_idx, k.tail, k.arm_max, k.cool);
        let send = format!("{} / {} tries per slot (Jito-Agave / batched leaders), x{} from window slot {}, <= {}/s (lowest priority), CU limit {}, the run's CU price and tip, the base pre-send lanes",
            k.tries_jito, k.tries_batched, k.tail_rate, k.tail_from, k.max_tps, k.cu_limit);
        let filt = if k.filters.is_empty() { "filters: fields only".to_string() } else { format!("filters LIVE (block a window's probe / live part): {}", k.filters.join(", ")) };
        match x.mode {
            Mode::Off => format!("{} OFF: nothing (an open MC2 position finishes its exit)", c2::NAME),
            Mode::Log => format!("{} LOG{}{}: {base} | records only, NOTHING SENT | paper arm MC2 at {} SOL | {filt}", c2::NAME, if x.m.held { " [probe / live HELD]" } else { "" },
                x.latch.map(|b| format!(" [budget {b}: held at log]")).unwrap_or_default(), sol(k.size)),
            Mode::Probe => format!("{} PROBE: {base} | {:.1} % of the windows (hash of mint + first-try slot) get REAL can-never-fill tries (min_out u64::MAX): {send}; probe fees {:.4} / {:.4} SOL | {filt}",
                c2::NAME, k.probe_rate * 100.0, sol(x.n.p_fees), sol(k.probe_fee_cap)),
            Mode::Live => format!("{} LIVE: {base} | REAL buys at {:.3} SOL with min_out at the gate's V_max: {send}; exit {} slot(s) after the landing (the run's sell profile), <= {} position(s) open; budgets fills {}/{}, failed-try fees (24 h) {:.4}/{:.4} SOL, realized {:+.4} (cap -{:.4}) | {filt}",
                c2::NAME, sol(k.size), k.exit, k.max_open, x.n.fills, k.max_fills, sol(x.fee_24h), sol(k.fee_cap), x.n.realized as f64 / 1e9, sol(k.loss_cap)),
        }
    }
    /// the feed's E5F tap: the union of E5F's and MC2's signers (each only while its arm is on)
    pub(super) fn mc2_tap(&self) {
        let mut v: Vec<Pk> = if self.e5f.on { self.e5f.k.src.iter().map(|s| s.signer).collect() } else { Vec::new() };
        if self.mc2.on { for s in &self.mc2.k.src { if !v.contains(&s.signer) { v.push(s.signer); } } }
        arbx::feeds::e5f_watch(&v);
    }

    // ------------------------------------------------------------------------------------------------ the feed
    /// an executed arrival while the arm is on (PsLive::on_arrival): the slot clock, the executed slot; an OK source try = a try
    #[inline]
    pub(super) fn mc2_arrival(&mut self, a: &arbx::feeds::Arrival) {
        if a.slot > self.mc2.clock { self.mc2_clock(a.slot); }
        self.sh.m2.exec.fetch_max(a.slot, Ordering::Relaxed);
        if a.executed != Some(true) { return; }
        let Some(payer) = a.tx.keys.first() else { return };
        if self.mc2.is_signer(payer) { self.mc2_try(a, false); return; }
        if !self.mc2.k.any { return; }
        // any signer on a source program (program ids are static keys)
        let k = &self.mc2.k;
        if a.tx.ixs.iter().any(|ix| a.tx.keys.get(ix.program as usize).is_some_and(|p| k.src.iter().any(|s| s.program == *p))) { self.mc2_try(a, true); }
    }
    fn mc2_try(&mut self, a: &arbx::feeds::Arrival, any: bool) {
        let det = &self.det;
        let payer = a.tx.keys.first().copied().unwrap_or_default();
        // a listed signer: its own rows; an unknown signer: the source rows of its program, the payer as their signer
        let srcs: Vec<Src> = if any { self.mc2.k.src.iter().map(|s| Src { signer: payer, ..*s }).collect() } else { self.mc2.k.src.clone() };
        let Some((src, mint, typ)) = decode(&srcs, &a.tx, &|m| det.followed(m)) else { return };
        // the tap's index: read (not taken) when E5F follows this signer too (it takes it right after), else taken
        let idx = if self.e5f.on && self.e5f.is_signer(&payer) { arbx::feeds::e5f_peek(&a.tx.sig) } else { arbx::feeds::e5f_take(&a.tx.sig) };
        let idx = idx.or_else(|| a.exec.as_ref().map(|x| x.index));
        let x = &mut self.mc2;
        if !x.k.types.contains(&typ) { x.n.type_skip += 1; return; }
        x.n.tries += 1; x.n.by_src[src.min(c2::SRC_MAX - 1)] += 1;
        if any { x.n.any_signer += 1; }
        let Some(mint) = mint else { x.n.no_mint += 1; return };
        let slot = a.slot;
        if x.clock > slot + x.k.arm_max { x.n.late += 1; return; }
        if let Some(w) = x.open.get_mut(&mint) {
            w.tries += 1;
            *w.by_type.entry(typ).or_default() += 1;
            if w.try_pos.len() < TRY_POS_MAX { w.try_pos.push((slot, idx.unwrap_or(u64::MAX))); }
            let mut moved = None;
            if slot > w.last_try { w.try_slots += 1; w.last_try = slot; let hi = slot + x.k.tail.min(x.k.arm_max); if hi > w.hi { w.hi = hi; moved = Some(hi); } }
            let (pid, lid) = (w.pid, w.lid);
            if let Some(p) = pid.and_then(|p| x.pw.get_mut(&p)) { if p.tries.len() < TRY_POS_MAX { p.tries.push((slot, idx.unwrap_or(u64::MAX))); } }
            if let Some(hi) = moved { self.mc2_extend(pid, lid, hi); }
            return;
        }
        if x.cool.get(&mint).is_some_and(|c| slot <= *c + x.k.cool) { x.n.cooldown += 1; return; }
        if !self.det.followed(&mint) { x.n.not_followed += 1; return; }
        let age = slot.saturating_sub(self.det.create_slot(&mint).unwrap_or(slot));
        if age < x.k.min_age { x.n.young += 1; return; }
        if age > x.k.max_age { x.n.old += 1; return; }
        let Some((pre, fr)) = x.last.get(&mint).copied() else { x.n.no_state += 1; return };
        if pre.vsol < x.k.vsol.0 || pre.vsol > x.k.vsol.1 { x.n.vsol_out += 1; return; }
        x.wid += 1;
        x.n.windows += 1;
        let id = x.wid;
        let same = idx.is_some_and(|i| i <= x.k.same_idx);
        if same { x.n.same_slot += 1; }
        let (lo, hi) = (if same { slot } else { slot + 1 }, slot + x.k.tail.min(x.k.arm_max));
        let mode = x.mode;
        let probe = (mode == Mode::Probe).then(|| { let h = probe_hash(&mint, slot); (sampled(h, x.k.probe_ppm()), h) });
        // R1 (EARLY, log only): a burst on the mint up to R1_LOOKBACK slots before this first try
        let r1f = x.r1.get(&mint).map_or(0, |r| r.fired);
        let r1 = if r1f > 0 && r1f <= slot && slot - r1f <= R1_LOOKBACK { x.n.r1_windows += 1; serde_json::json!({"fired": true, "slot": r1f, "slots_before": slot - r1f}) }
            else { serde_json::json!({"fired": false}) };
        let (gates, block) = self.mc2_gates(&mint, slot, age);
        for b in &block { *self.mc2.n.blocked.entry(b).or_default() += 1; }
        let cx = self.mc2_cx_set(&mint).map(Arc::new);
        let overlap = self.armed.get(&mint).map(|id| self.mc2_kind_of(*id));
        let w = Win { id, mint, src, signer: payer, first: (slot, idx, a.tx.sig, typ, a.tx.cu_price()), start: if same { "same_slot" } else { "next_slot" }, tries: 1, try_slots: 1, last_try: slot,
            by_type: [(typ, 1u32)].into_iter().collect(), try_pos: vec![(slot, idx.unwrap_or(u64::MAX))], lo, hi, pre, fr, age, tape: Vec::new(), over: false, n_pos: 0, n_wf: 0, wf: None,
            gap: (0, 0, 0), rival_buy: None, closed: None, gates, block, r1, cx, cx_v: None, probe, pid: None, lid: None, not_armed: None, overlap, fill: None, mode };
        let wants = match mode { Mode::Live => true, Mode::Probe => probe.is_some_and(|p| p.0), _ => false };
        if mode == Mode::Probe && !wants { self.mc2.n.p_sampled_out += 1; }
        self.mc2.open.insert(mint, w);
        if wants { self.mc2.arm_q.push(mint); }
    }
    /// the filters as FIELDS (every window) and the ones mc2_filters_live lists that block it
    fn mc2_gates(&self, mint: &Pk, slot: u64, age: u64) -> (serde_json::Value, Vec<&'static str>) {
        let h6 = self.det.holders_at_least(mint, psrearm::RE_BIG, &self.user).unwrap_or_default();
        let bl = self.bl_send_hit(mint);
        let bd = self.bd_list_depth(mint, slot);
        let bd_min = match self.cfg.bd { Some(psbd::Gate::List { min, .. }) => Some(min as u32), _ => None };
        // QUIET / FRESHWHALE: R5's signals of the largest >= 6 % holder (QUIET's dump book; null without QUIET / a holder)
        let q = match (self.qt.as_ref(), h6.first()) {
            (Some(q), Some(h0)) => {
                let since_last = self.det.last_trade_slot(mint).map_or(9999, |s| slot.saturating_sub(s));
                let (coh_hold, fb_n) = self.det.trade_counts(mint, &q.coh, &q.fb).unwrap_or((0, 0));
                let t_rx = arbx::feeds::clock::now_ns();
                let (wh_fol, wh_dumps) = q.book.as_ref().map_or((-1.0, 0), |b| b.whale(&h0.0, slot, t_rx));
                let flags = [since_last >= 1, coh_hold == 0, fb_n < pq::FB_MAX, wh_fol < q.cfg.fol];
                Some((serde_json::json!({"holder": b58(&h0.0), "since_last": since_last, "coh_hold": coh_hold, "fb_n": fb_n, "wh_fol": wh_fol, "wh_dumps": wh_dumps, "all4": flags.iter().all(|x| *x)}),
                      flags.iter().all(|x| *x), wh_dumps == 0))
            }
            _ => None,
        };
        let j = serde_json::json!({"blocklist": bl.map(|(k, p)| serde_json::json!([b58(&k), p])), "botdepth_n": bd, "botdepth_min": bd_min, "age": age, "rearm_age_skip": age > RE_AGE_MAX,
            "holders6": h6.len(), "holder6_max_pct": h6.iter().map(|h| h.1).max().map(|b| (b as f64 / pl::SUPPLY * 1e4).round() / 100.0),
            "quiet": q.as_ref().map(|x| x.0.clone()), "quiet_skip": q.as_ref().map(|x| x.1), "freshwhale": q.as_ref().map(|x| x.2)});
        let mut block = Vec::new();
        for f in &self.mc2.k.filters {
            let hit = match *f {
                "blocklist" => bl.is_some(),
                "botdepth" => matches!((bd, bd_min), (Some(n), Some(m)) if n < m),
                "holder6" => h6.is_empty(),
                "rearm_age" => age > RE_AGE_MAX,
                "quiet" => q.as_ref().is_some_and(|x| x.1),
                "freshwhale" => q.as_ref().is_some_and(|x| x.2),
                _ => false,
            };
            if hit { block.push(*f); }
        }
        (j, block)
    }
    fn mc2_cx_set(&self, mint: &Pk) -> Option<Vec<arbx::crowdexit::Member>> {
        if !self.cx68.on() { return None; }
        let b = self.d43.book.as_ref()?;
        Some(arbx::crowdexit::select(&b.top_holders(mint, arbx::crowdexit::SCAN), &[self.user], None, &self.cx68.p))
    }
    fn mc2_cx_verdict(&self, set: &[arbx::crowdexit::Member], mint: &Pk) -> serde_json::Value {
        let b = self.d43.book.as_ref();
        let now = |w: &Pk| b.and_then(|b| b.true_balance(mint, w)).unwrap_or(0);
        let (n, below, ab) = arbx::crowdexit::verdict(set, now, &self.cx68.p);
        serde_json::json!({"n": n, "below": below, "would_abort": ab, "k": self.cx68.p.k})
    }
    /// the kind of the window armed on a mint (as ps71_lc's names, + mc2)
    pub(super) fn mc2_kind_of(&self, id: u64) -> &'static str {
        if self.mc2_w(id) { "mc2" } else if self.rearm_w(id) { "rearm" } else if self.pd7_w(id) { "pd7" } else if self.mh1_w(id) { "mh1" } else if self.bt_w(id) { "bt" }
        else if self.wf1l_w(id) { "wf1" } else if self.mc68_w(id) { "mc1" } else if self.mc3_w(id) { "mc3" } else if self.pf1_w(id) { "pf1" } else if self.sch69_w(id) { "sch" } else if self.lc71_w(id) { "lc" }
        else if self.wd_win(id).is_some() { "wide" } else { "t2" }
    }
    /// window `w` is a live MC2 window (armed, ended, or its position open)
    #[inline]
    pub(super) fn mc2_w(&self, w: u64) -> bool { !self.mc2.live.is_empty() && self.mc2.live.contains_key(&w) }

    /// every trade while the arm is on (PsLive::on_exec): the mint's newest curve, R1, a window's tape and verdicts, a probe's tape / curve
    #[inline]
    pub(super) fn mc2_trade(&mut self, t: &pl::Trade) {
        let st = St { s: t.s, i: t.i as u64, vsol: t.vsol, vtok: t.vtok };
        let x = &mut self.mc2;
        x.last.insert(t.mint, (st, t.fr()));
        if t.buy && t.user != self.user {
            let r = x.r1.entry(t.mint).or_default();
            if r1_buy(r, t.s, t.sol) && r.fired != t.s && (R1_VSOL.0..=R1_VSOL.1).contains(&t.vsol) {
                let age = t.s.saturating_sub(self.det.create_slot(&t.mint).unwrap_or(t.s));
                if (8..=3_000).contains(&age) { r.fired = t.s; x.n.r1_fires += 1; }
            }
        }
        if x.open.is_empty() && x.pend.is_empty() && x.pby.is_empty() { return; }
        // a source's real buy on the mint (the window's signer or a listed one)
        let src_buyer = t.buy && x.k.src.iter().any(|s| s.signer == t.user);
        for w in x.pend.iter_mut().filter(|w| w.mint == t.mint) {
            if w.tape.len() < TAPE_MAX { w.tape.push(st); } else { w.over = true; }
            if (src_buyer || (t.buy && t.user == w.signer)) && w.rival_buy.is_none() { w.rival_buy = Some((t.s, t.i as u64)); }
        }
        if let Some(&pid) = x.pby.get(&t.mint) {
            if let Some(tp) = x.ptape.get_mut(&t.mint) { tp.push_back(st); if tp.len() > TAPE_MAX { tp.pop_front(); } }
            if let Some(p) = x.pw.get_mut(&pid) { if (src_buyer || (t.buy && Some(&t.user) == x.open.get(&t.mint).map(|w| &w.signer))) && p.rival.is_none() { p.rival = Some((t.s, t.i as u64)); } }
            let mut g = self.sh.wins.lock().unwrap();
            if let Some(w) = g.iter_mut().find(|w| w.id == pid) { w.vsol = t.vsol; w.vtok = t.vtok; w.fr = t.fr(); w.pos = t.pos(); }
        }
        let x = &mut self.mc2;
        let Some(w) = x.open.get_mut(&t.mint) else { return };
        if (src_buyer || (t.buy && t.user == w.signer)) && w.rival_buy.is_none() { w.rival_buy = Some((t.s, t.i as u64)); if let Some(p) = w.pid.and_then(|p| x.pw.get_mut(&p)) { p.rival.get_or_insert((t.s, t.i as u64)); } }
        let mut close = None;
        let mut crossed = false;
        if t.s >= w.lo && t.s <= w.hi {
            if t.vsol < x.k.vsol.0 || t.vsol > x.k.vsol.1 { close = Some("vsol_out"); }
            else {
                w.n_pos += 1;
                if w.gap.0 != t.s {
                    let (k, _) = SendM2::k_of(t.s, t.s.saturating_sub(w.lo), &SKeys::of(&x.k));
                    w.gap = (t.s, gap_of(x.k.slot_txs, k), k);
                }
                let rf = reference(&w.tape, w.pre, t.s, t.i as u64, w.gap.1);
                if gate07(rf.vsol, st.vsol, x.k.vsol) {
                    w.n_wf += 1;
                    if w.wf.is_none() {
                        w.wf = Some(Fill { at: st, rf, q: entry(&st, x.k.size, w.fr), n: w.n_pos });
                        crossed = true;
                        if let Some(p) = w.pid.and_then(|p| x.pw.get_mut(&p)) { p.cross = Some((t.s, t.i as u64)); }
                        // in LOG the would-fill closes the window (our fill); probe / live go on to their tail / our real fill
                        if x.mode == Mode::Log { close = Some("would_fill"); }
                    }
                }
            }
        }
        if w.tape.len() < TAPE_MAX { w.tape.push(st); } else { w.over = true; }
        if crossed {
            if let Some(set) = self.mc2.open.get(&t.mint).and_then(|w| w.cx.clone()) { let v = self.mc2_cx_verdict(&set, &t.mint); if let Some(w) = self.mc2.open.get_mut(&t.mint) { w.cx_v = Some(v); } }
        }
        if let Some(why) = close { let s = t.s; self.mc2_close(&t.mint, why, s); }
    }

    /// the slot clock moved: windows past their tail close; written once their next slot is over; probe windows past their end end
    fn mc2_clock(&mut self, slot: u64) {
        self.mc2.clock = slot;
        if !self.mc2.open.is_empty() {
            let due: Vec<(Pk, u64)> = self.mc2.open.values().filter(|w| slot > w.hi).map(|w| (w.mint, w.hi)).collect();
            for (m, hi) in due { self.mc2_close(&m, "tail", hi); }
        }
        if !self.mc2.pend.is_empty() {
            let (done, keep): (Vec<Win>, Vec<Win>) = std::mem::take(&mut self.mc2.pend).into_iter().partition(|w| slot > w.wf.map_or(0, |f| f.at.s + 1));
            self.mc2.pend = keep;
            for w in done { self.mc2_write(w); }
        }
        if !self.mc2.pby.is_empty() {
            // a probe window whose mint another window armed (a real window of any arm takes the token over) / past its last slot
            let ends: Vec<(u64, &'static str)> = self.mc2.pby.iter().filter_map(|(m, id)| {
                if self.armed.contains_key(m) { Some((*id, "superseded")) } else if self.mc2.pw.get(id).is_some_and(|p| p.ended.is_none() && slot > p.hi) { Some((*id, "expired")) } else { None }
            }).collect();
            for (id, why) in ends { self.mc2_probe_end(id, why); }
        }
        if self.mc2.last.len() > LAST_MAX {
            let lo = slot.saturating_sub(20_000);
            self.mc2.last.retain(|_, v| v.0.s >= lo); self.mc2.cool.retain(|_, c| *c >= lo); self.mc2.r1.retain(|_, r| r.s >= lo);
        }
        if self.mc2.r1.len() > LAST_MAX { let lo = slot.saturating_sub(2_000); self.mc2.r1.retain(|_, r| r.s >= lo); }
    }
    fn mc2_close(&mut self, mint: &Pk, why: &'static str, at: u64) {
        let Some(mut w) = self.mc2.open.remove(mint) else { return };
        w.hi = at.max(w.lo.saturating_sub(1));
        w.closed = Some((why, at));
        let x = &mut self.mc2;
        x.cool.insert(*mint, at);
        *x.n.closes.entry(why).or_default() += 1;
        x.n.slots += (w.hi + 1).saturating_sub(w.lo);
        x.arm_q.retain(|m| m != mint);
        // the probe / live part ends with the window (a fill ended it already)
        if let Some(p) = w.pid { self.mc2_probe_end(p, why); }
        if let Some(l) = w.lid {
            if self.wins.get(&l).is_some_and(|x| x.disarmed.is_none()) {
                let d = match why { "tail" => "mc2_tail", "vsol_out" => "mc2_vsol_out", "keys" => "mc2_keys", "run_end" => "mc2_run_end", "budget" => "mc2_budget", "mode" => "mc2_mode", _ => "mc2_end" };
                self.disarm(l, d);
            }
            if let Some(lw) = self.mc2.live.get(&l) { w.fill = lw.fill.clone(); }
        }
        if w.wf.is_some() { self.mc2.pend.push(w); } else { self.mc2_write(w); }
    }
    fn mc2_close_all(&mut self, why: &'static str) {
        let ms: Vec<(Pk, u64)> = self.mc2.open.values().map(|w| (w.mint, w.hi.min(self.mc2.clock.max(w.lo)))).collect();
        for (m, at) in ms { self.mc2_close(&m, why, at); }
        for w in std::mem::take(&mut self.mc2.pend) { self.mc2_write(w); }
    }
    /// the window's planned tries per armed slot (the leader book; at most 64 slots)
    fn mc2_ks(&self, lo: u64, hi: u64) -> Vec<u32> {
        let k = SKeys::of(&self.mc2.k);
        (lo..=hi.min(lo + 63)).map(|s| SendM2::k_of(s, s - lo, &k).0).collect()
    }
    /// THE WINDOW'S RECORD "mc2_window" (one per window; the paper's log window of the arm "mc2")
    fn mc2_write(&mut self, w: Win) {
        let size = self.mc2.k.size;
        let fill = w.wf.as_ref().map(|f| {
            let nx: Vec<&St> = w.tape.iter().filter(|e| e.s == f.at.s + 1).collect();
            let enter = w.tape.iter().rev().find(|e| e.s <= f.at.s).copied().unwrap_or(f.at);
            let (first, last) = (nx.first().map_or(enter, |e| **e), nx.last().map_or(enter, |e| **e));
            let (rf_, rl) = (ret_at(&first, f.q, w.fr, size), ret_at(&last, f.q, w.fr, size));
            (serde_json::json!({"slot": f.at.s, "idx": f.at.i, "pos": f.n, "vsol": sol(f.at.vsol), "ref": [f.rf.s, f.rf.i], "ref_vsol": sol(f.rf.vsol), "drop_vsol": sol(f.rf.vsol.saturating_sub(f.at.vsol)),
                "drop_pct": r4((f.rf.vsol.saturating_sub(f.at.vsol)) as f64 / f.rf.vsol.max(1) as f64 * 100.0), "ratio": r4(f.at.p() / f.rf.p().max(1e-30)), "p": f.at.p(), "tokens": f.q,
                "next": {"n": nx.len(), "ret_first": r4(rf_), "ret_last": r4(rl)}}), rl)
        });
        let cross = w.wf.map(|f| (f.at.s, f.at.i));
        let (rival_first, rival_behind) = match (w.rival_buy, cross) {
            (Some(rb), Some(c)) => (Some(rb < c || (rb.0 == c.0 && rb.1 - c.1 <= LAND_MED_TX)), (rb.0 == c.0 && rb.1 >= c.1).then(|| rb.1 - c.1)),
            _ => (None, None) };
        let ks = if w.hi >= w.lo { self.mc2_ks(w.lo, w.hi) } else { Vec::new() };
        let kmean = if ks.is_empty() { 0 } else { (ks.iter().map(|k| *k as u64).sum::<u64>() as f64 / ks.len() as f64).round() as u64 };
        let n = &mut self.mc2.n;
        if let Some((_, r)) = &fill { n.wf += 1; n.valued += 1; n.ret += r; }
        if cross.is_some() && w.rival_buy.is_some() { n.rival_bought += 1; if rival_first == Some(true) { n.rival_first += 1; } }
        if w.over { n.tape_over += 1; }
        let s = self.mc2.k.src.get(w.src).copied();
        let (why, at) = w.closed.unwrap_or(("?", w.hi));
        let live = w.lid.map(|l| { let lw = self.mc2.live.get(&l); serde_json::json!({"w": l, "sent": lw.map(|x| x.sent), "lands": lw.map(|x| x.lands), "fill": w.fill.clone()}) });
        let probe = w.probe.map(|(smp, h)| { let p = w.pid.and_then(|p| self.mc2.pw.get(&p)); serde_json::json!({"sampled": smp, "h": h, "w": w.pid, "sent": p.map(|x| x.sent), "landed": p.map(|x| x.landed)}) });
        let first = serde_json::json!({"slot": w.first.0, "idx": w.first.1, "sig": bs58::encode(&w.first.2).into_string(), "typ": w.first.3, "cu_price": w.first.4});
        let by_type: serde_json::Map<String, serde_json::Value> = w.by_type.iter().map(|(k, v)| (k.to_string(), serde_json::json!(v))).collect();
        let cx = w.cx_v.clone().or_else(|| w.cx.as_ref().map(|s| serde_json::json!({"n": s.len(), "verdict": null})));
        let mut r = serde_json::json!({"ev": "mc2_window", "w": w.id, "mint": b58(&w.mint), "mode": w.mode.s(), "src": w.src, "signer": b58(&w.signer), "program": s.map(|s| b58(&s.program)),
            "trigger": "follow", "first": first, "start": w.start, "tries": w.tries, "try_slots": w.try_slots, "last_try": w.last_try, "by_type": by_type,
            "lo": w.lo, "hi": w.hi, "close": why, "close_slot": at, "age": w.age, "vsol0": sol(w.pre.vsol), "gate": "t07", "k": kmean, "ks": ks, "size": size, "exit": self.mc2.k.exit});
        let more = serde_json::json!({"n_pos": w.n_pos, "n_wf": w.n_wf, "wf": fill.map(|x| x.0), "rival_buy": w.rival_buy.map(|b| [b.0, b.1]), "rival_first": rival_first, "rival_behind": rival_behind,
            "land_med_tx": LAND_MED_TX, "tape_over": w.over, "gates": w.gates, "block": w.block, "crowdexit": cx, "r1": w.r1, "overlap": w.overlap, "not_armed": w.not_armed,
            "probe": probe, "live": live, "t": arbx::feeds::clock::now_ns()});
        if let (Some(o), Some(m)) = (r.as_object_mut(), more.as_object()) { for (k, v) in m { o.insert(k.clone(), v.clone()); } }
        self.rec(r);
    }

    // ------------------------------------------------------------------------------------------------ probe / live parts
    /// on_exec (before anything arms on the tx): the windows waiting for their probe / live part (the launch, the reactive book)
    pub(super) fn mc2_arm_pend(&mut self, launch_of: &dyn Fn(&Pk) -> Option<Launch>, reactive_open: &dyn Fn(&Pk) -> bool) {
        for mint in std::mem::take(&mut self.mc2.arm_q) {
            let Some(w) = self.mc2.open.get(&mint) else { continue };
            if w.pid.is_some() || w.lid.is_some() { continue; }
            let (id, lo, hi, block) = (w.id, w.lo, w.hi, w.block.clone());
            // dip81: an LC1 window on the token gives it up to MC2 when MC2 sends ("superseded"; nothing while LC1 has no window)
            if self.mc2.sends() { self.lc1_take_over(&mint); self.kes_take_over(&mint); }
            let other = self.armed.get(&mint).copied();
            let launch = launch_of(&mint).or_else(|| self.launches.get(&mint).cloned());
            let why: Option<&'static str> = if self.stopped.is_some() || DIP_NO_FIRE.load(Ordering::Relaxed) { Some("stopped") }
                else if !self.mc2.sends() { Some("mode") }
                else if !block.is_empty() { Some("filtered") }
                else if hi < lo { Some("no_slot") }
                else if other.is_some() { Some("overlap_armed") }
                else if self.pos.contains_key(&mint) || self.free_at.get(&mint).is_some_and(|f| Instant::now() < *f) { Some("blocked_position") }
                else if self.atas.contains_key(&mint) { Some("blocked_ata_open") }
                else if reactive_open(&mint) { Some("reactive_position") }
                else if self.paused47_peek() { Some("pause_window") }
                else if launch.is_none() { Some("no_launch") }
                else { psrearm::launch_refusal(launch.as_ref(), self.allow_holder) };
            if let Some(y) = why {
                *self.mc2.n.not_armed.entry(y).or_default() += 1;
                if let Some(w) = self.mc2.open.get_mut(&mint) { w.not_armed = Some(y); }
                if matches!(y, "overlap_armed" | "blocked_position" | "blocked_ata_open" | "reactive_position") {
                    let o = match y { "overlap_armed" => other.map_or("?", |o| self.mc2_kind_of(o)), "reactive_position" => "reactive", _ => "position" };
                    self.mc2_overlap(&mint, Some(id), o, "mc2_not_armed", y);
                }
                continue;
            }
            let launch = launch.expect("checked");
            let (st, fr) = self.mc2.last.get(&mint).copied().unwrap_or((St::default(), 0.0125));
            if st.vsol == 0 { *self.mc2.n.not_armed.entry("no_curve").or_default() += 1; continue; }
            let k = self.mc2.k.clone();
            let slot_ns = match arbx::feeds::entries::SLOT_US.load(Ordering::Relaxed) { 0 => 400_000_000, us => us * 1_000 };
            let now = arbx::fast::mono_ns();
            if self.mc2.mode == Mode::Probe {
                self.mc2.pn += 1;
                let pid = M2P0 + self.mc2.pn;
                self.launches.insert(mint, launch.clone());
                // the sender's registry FIRST (a probe window must never be seen without it)
                self.sh.m2.put(pid, M2W { probe: true, lo });
                self.sh.wins.lock().unwrap().push(SWin { id: pid, mint, launch, st_ns: now, stop_ns: u64::MAX, en_slot: hi, vsol: st.vsol, vtok: st.vtok, fr, pos: (st.s, st.i as u32, 0),
                    pace: pl::Pace::new(now, k.tries_batched as u64, slot_ns), n: 0, done: false, spend: k.size, rearm: false, ob6: 0.0, grd: Grd::default(), fpg: None, fab: None, blk: None, bd: None,
                    g43: Default::default(), p46: None, rfl: Default::default(), rg: Default::default(), pd7: None, mh1: None, bt: None, wf1: None });
                let tries = self.mc2.open.get(&mint).map(|w| w.try_pos.clone()).unwrap_or_default();
                self.mc2.pw.insert(pid, PWin { w: id, mint, lo, hi, ended: None, sent: 0, landed: 0, tries, cross: None, rival: None });
                self.mc2.pby.insert(mint, pid);
                let mut d = VecDeque::new(); d.push_back(st);
                self.mc2.ptape.insert(mint, d);
                self.mc2.n.p_windows += 1;
                if let Some(w) = self.mc2.open.get_mut(&mint) { w.pid = Some(pid); }
            } else {
                // (the sender's registry is set inside, before the window is pushed)
                let lid = self.pf1_arm_mc2(mint, lo, hi, st.vsol, st.vtok, fr, (st.s, st.i as u32, 0), launch, k.size, k.exit, k.tries_batched);
                self.mc2.live.insert(lid, LW { w: id, mint, lo, hi, sent: 0, lands: 0, fill: None, ended: None });
                self.mc2.lby.insert(mint, lid);
                self.mc2.n.l_windows += 1;
                if let Some(w) = self.mc2.open.get_mut(&mint) { w.lid = Some(lid); }
                self.line(format!("  MC2 ARM w{lid} {} | slots {lo}..{hi} | {:.3} SOL, gate t07 limit, exit {} slot(s)", b58(&mint), sol(k.size), k.exit));
            }
        }
    }
    /// a log window's last slot moved: its probe / live sender window's too
    fn mc2_extend(&mut self, pid: Option<u64>, lid: Option<u64>, hi: u64) {
        if let Some(p) = pid {
            if let Some(x) = self.mc2.pw.get_mut(&p) { if x.ended.is_none() { x.hi = hi; let mut g = self.sh.wins.lock().unwrap(); if let Some(sw) = g.iter_mut().find(|s| s.id == p) { sw.en_slot = hi; } } }
        }
        if let Some(l) = lid {
            if self.mc2.live.get(&l).is_some_and(|x| x.ended.is_none()) { if let Some(x) = self.mc2.live.get_mut(&l) { x.hi = hi; } self.pf1_ext_extend(l, hi); }
        }
    }
    /// a probe window ends (its sender window leaves; its story stays until its tries are resolved)
    fn mc2_probe_end(&mut self, pid: u64, why: &'static str) {
        let Some(p) = self.mc2.pw.get_mut(&pid) else { return };
        if p.ended.is_some() { return; }
        p.ended = Some((why, self.mc2.clock));
        let mint = p.mint;
        if why == "superseded" {
            self.mc2.n.p_superseded += 1;
            let w = p.w;
            self.mc2_overlap(&mint, Some(w), self.armed.get(&mint).map_or("?", |o| self.mc2_kind_of(*o)), "probe_superseded", why);
        }
        // the window leaves the sender first, then the registry (never seen without it)
        { let mut g = self.sh.wins.lock().unwrap(); g.retain(|x| x.id != pid); }
        self.sh.m2.del(pid);
        if self.mc2.pby.get(&mint) == Some(&pid) { self.mc2.pby.remove(&mint); }
    }
    pub(super) fn mc2_end_probes(&mut self, why: &'static str) {
        let ids: Vec<u64> = self.mc2.pw.iter().filter(|(_, p)| p.ended.is_none()).map(|(k, _)| *k).collect();
        for id in ids { self.mc2_probe_end(id, why); }
    }
    fn mc2_end_live(&mut self, why: &'static str) {
        let ids: Vec<u64> = self.mc2.live.iter().filter(|(id, l)| l.ended.is_none() && self.wins.get(id).is_some_and(|w| w.disarmed.is_none())).map(|(id, _)| *id).collect();
        for id in ids { self.disarm(id, why); }
    }
    /// a T2 / re-arm arm takes the token: a PROBE window on it ends "superseded" (a live MC2 window keeps its token: T2 / RA are blocked_armed)
    pub(super) fn mc2_take_over(&mut self, mint: &Pk) {
        if self.mc2.pby.is_empty() { return; }
        if let Some(&p) = self.mc2.pby.get(mint) { self.mc2_probe_end(p, "superseded"); }
    }
    /// a T2 trigger / re-arm check found the token armed: when it is a live MC2 window, recorded (one map lookup; nothing else changes)
    pub(super) fn mc2_blocked_note(&mut self, mint: &Pk, who: &'static str) {
        if self.mc2.live.is_empty() { return; }
        let Some(&id) = self.armed.get(mint) else { return };
        if !self.mc2_w(id) { return; }
        let w = self.mc2.live.get(&id).map(|l| l.w);
        self.mc2_overlap(mint, w, who, if who == "t2" { "t2_blocked" } else { "rearm_blocked" }, "blocked_armed");
    }
    fn mc2_overlap(&mut self, mint: &Pk, w: Option<u64>, other: &'static str, side: &'static str, why: &'static str) {
        *self.mc2.n.overlaps.entry(format!("{side}:{other}")).or_default() += 1;
        self.rec(serde_json::json!({"ev": "mc2_overlap", "w": w, "mint": b58(mint), "other": other, "side": side, "why": why, "slot": self.mc2.clock, "t": arbx::feeds::clock::now_ns()}));
    }

    // ---- probes: the book of their tries -------------------------------------------------------------------------------
    /// drain_atts: an MC2 probe try (its own book: none of the real tries' counts, quiet slots, last deadlines, accounting)
    pub(super) fn mc2_probe_reg(&mut self, a: &Att) -> bool {
        if !is_probe_id(a.w) { return false; }
        if let Some(p) = self.mc2.pw.get_mut(&a.w) { p.sent += 1; }
        self.mc2.n.p_atts += 1;
        self.mc2.porder.push_back((a.deadline, a.sig, Instant::now()));
        self.mc2.patts.insert(a.sig, (a.clone(), false));
        true
    }
    /// on_arrival: our failed tx = an MC2 probe's landing (its own book)
    pub(super) fn mc2_probe_arrival(&mut self, a: &arbx::feeds::Arrival) -> bool {
        let Some((att, done)) = self.mc2.patts.get_mut(&a.tx.sig) else { return false };
        if *done { return true; }
        *done = true;
        let att = att.clone();
        let of = arbx::feeds::own_fail_take(&a.tx.sig);
        let ff = ps43_b::tier_fail_fee(&att.sig).unwrap_or_else(|| psfeeab::fail_fee(self.mc2.k.cu_limit, self.cfg.cu_price));
        let (idx, fee, err) = match &of { Some(f) => (Some(f.index), f.fee, f.err.clone()), None => (None, ff, "?".to_string()) };
        let res = if of.is_some() { pl::classify(&err, &att.roles) } else { "failed_unknown".to_string() };
        self.mc2.n.p_landed += 1;
        self.mc2.n.p_fees += fee;
        *self.mc2.n.p_res.entry(res.clone()).or_default() += 1;
        if let Some(p) = self.mc2.pw.get_mut(&att.w) { p.landed += 1; }
        self.mc2.plands.push(PLand { att, res, err, fee, slot: a.slot, idx, t_rx: a.t_rx, at: Instant::now() });
        self.mc2_budget();
        true
    }
    /// our buy with a probe's signature: impossible (min_out u64::MAX). Never booked as a fill; counted, loud, sold as an orphan
    pub(super) fn mc2_impossible_fill(&mut self, t: &pl::Trade) -> bool {
        let Some((att, done)) = self.mc2.patts.get_mut(&t.sig) else { return false };
        let w = att.w;
        *done = true;
        self.mc2.n.p_impossible += 1;
        self.rec(serde_json::json!({"ev": "mc2_probe_filled", "w": w, "mint": b58(&t.mint), "sig": bs58::encode(&t.sig).into_string(), "tokens": t.tok, "sol": t.sol, "slot": t.s, "t": t.t_rx}));
        self.line(format!("  MC2 PROBE FILLED?! w{w} {} {} tokens: IMPOSSIBLE (min_out u64::MAX): sold as an orphan", b58(&t.mint), t.tok));
        self.orphan(t.mint, t.tok, t.s, w, "mc2_probe");
        true
    }
    /// a probe's landing record "mc2_probe": where it landed against the source's tries, the crossing trade and the source's buy; the
    /// gate's verdict our try would have met there
    fn mc2_probe_rec(&mut self, l: &PLand) -> serde_json::Value {
        let a = &l.att;
        let p = self.mc2.pw.get(&a.w).cloned();
        let mut j = serde_json::json!({"ev": "mc2_probe", "w": p.as_ref().map(|p| p.w), "pw": a.w, "n": a.n, "mint": b58(&a.mint), "sig": bs58::encode(&a.sig).into_string(), "path": a.path,
            "client": a.client, "res": l.res, "err": l.err, "fee": l.fee, "send_slot": a.slot, "deadline": a.deadline, "t_send": a.t_send, "min_out": a.min_out, "would_min_out": a.x46.min,
            "spend": a.x46.spend, "sign": [a.x46.sv, a.x46.st], "first_try": p.as_ref().and_then(|p| p.tries.first().map(|t| [t.0, t.1])),
            "cross": p.as_ref().and_then(|p| p.cross.map(|c| [c.0, c.1])), "rival_buy": p.as_ref().and_then(|p| p.rival.map(|c| [c.0, c.1])),
            "armed": p.as_ref().map(|p| [p.lo, p.hi]), "ended": p.as_ref().and_then(|p| p.ended.map(|e| e.0))});
        if let Some((s, ms)) = pl::ack_of(a.tag) { j["ack"] = s.into(); j["ack_ms"] = ms.into(); }
        if l.res == "unseen" { return j; }
        j["slot"] = l.slot.into(); j["idx"] = l.idx.into(); j["t"] = l.t_rx.into();
        j["slots_after_send"] = (l.slot as i64 - a.slot as i64).into();
        j["ms_send_to_rx"] = ((l.t_rx as i64 - a.t_send as i64) as f64 / 1e6).into();
        let Some(idx) = l.idx else { j["would_fill"] = serde_json::Value::Null; return j };
        let ours = (l.slot, idx);
        let tp = self.mc2.ptape.get(&a.mint);
        let between = |from: (u64, u64)| tp.map_or(0, |tp| tp.iter().filter(|x| (x.s, x.i) > from && (x.s, x.i) < ours).count() as u64);
        // the source's latest try at or before our landing; the trades between it and us
        if let Some(p) = &p {
            if let Some(tr) = p.tries.iter().filter(|t| (t.0, if t.1 == u64::MAX { 0 } else { t.1 }) <= ours).max() {
                let from = (tr.0, if tr.1 == u64::MAX { 0 } else { tr.1 });
                j["last_try"] = serde_json::json!([tr.0, tr.1]);
                j["trades_after_try"] = between(from).into();
            }
            // the crossing trade (the first gate pass of the window): the trades between it and our landing (landed after it), next slot?
            if let Some(c) = p.cross {
                if ours > c {
                    let n = between(c);
                    j["ahead"] = n.into();
                    j["next_slot"] = (l.slot > c.0).into();
                    self.mc2.n.p_ahead.push(n);
                    if l.slot > c.0 { self.mc2.n.p_next += 1; }
                } else { j["before_cross"] = true.into(); self.mc2.n.p_before += 1; }
            }
            // who landed first: us vs the source's own buy on the mint
            if let Some(rb) = p.rival {
                let us = ours < rb;
                j["first"] = (if us { "us" } else { "source" }).into();
                if us { self.mc2.n.p_first_us += 1; } else { self.mc2.n.p_first_src += 1; }
            }
        }
        // the gate at our landing: S = the state we signed on, V = the curve just before us (none since the signing: the signing state)
        let pre = tp.and_then(|tp| tp.iter().filter(|x| (x.s, x.i) < ours).max_by_key(|x| (x.s, x.i)).copied());
        let (pv, pt, at) = match pre { Some(x) if (x.s, x.i as u32) >= (a.sign_pos.0, a.sign_pos.1) => (x.vsol, x.vtok, serde_json::json!([x.s, x.i])), _ => (a.x46.sv, a.x46.st, "sign".into()) };
        let tokens = pl::buy_out(pv, pt, a.x46.spend, a.x46.fr);
        let g = gate07(a.x46.sv, pv, self.mc2.k.vsol);
        let would = tokens >= a.x46.min && a.x46.min > 0;
        if would { self.mc2.n.p_would += 1; }
        j["gate"] = serde_json::json!({"s": a.x46.sv, "v": pv, "drop_sol": (a.x46.sv as f64 - pv as f64) / 1e9, "pass": g, "at": at});
        j["would_tokens"] = tokens.into();
        j["would_fill"] = would.into();
        j
    }

    // ---- live: the PF1 machinery's callbacks for an MC2 window (ps63_pf1 routes them here) --------------------------------
    pub(super) fn mc2_end(&mut self, id: u64, why: &'static str, land: serde_json::Value) {
        let Some(l) = self.mc2.live.get_mut(&id) else { return };
        if l.ended.is_some() { return; }
        l.ended = Some(why);
        let (mint, w, lo, hi, sent) = (l.mint, l.w, l.lo, l.hi, l.sent);
        self.sh.m2.del(id);
        if self.mc2.lby.get(&mint) == Some(&id) { self.mc2.lby.remove(&mint); }
        *self.mc2.n.l_ends.entry(why).or_default() += 1;
        self.rec(serde_json::json!({"ev": "mc2_live_end", "w": w, "lw": id, "mint": b58(&mint), "why": why, "lo": lo, "hi": hi, "sent": sent, "land": land, "t": arbx::feeds::clock::now_ns()}));
        // our fill closes the log window ("fill")
        if why == "fill" && self.mc2.open.get(&mint).is_some_and(|x| x.lid == Some(id)) { let s = self.sh.cur_slot(); self.mc2_close(&mint, "fill", s); }
    }
    pub(super) fn mc2_att(&mut self, a: &Att) { if let Some(l) = self.mc2.live.get_mut(&a.w) { l.sent += 1; self.mc2.n.l_tries += 1; } }
    pub(super) fn mc2_resolved(&mut self, res: &str) { if res != "ok" && res != "unseen" { self.mc2.n.l_failed += 1; } }
    /// a failed live try's fee: MC2's rolling 24 h fee budget (never the run's 24 h budget)
    pub(super) fn mc2_fee(&mut self, fee: u64, t: u64) {
        let s = (if t > 1_000_000_000_000_000_000 { t } else { arbx::feeds::clock::now_ns() }) / 1_000_000_000;
        self.mc2.n.l_fee_failed += fee;
        match self.mc2.fee_q.back_mut() { Some(b) if b.0 == s => b.1 += fee, _ => self.mc2.fee_q.push_back((s, fee)) }
        self.mc2.fee_24h += fee;
        self.mc2_fee_roll(s);
        self.mc2_budget();
    }
    fn mc2_fee_roll(&mut self, now_s: u64) {
        let lo = now_s.saturating_sub(24 * 3600);
        while self.mc2.fee_q.front().is_some_and(|x| x.0 < lo) { let (_, f) = self.mc2.fee_q.pop_front().unwrap(); self.mc2.fee_24h = self.mc2.fee_24h.saturating_sub(f); }
    }
    pub(super) fn mc2_land(&mut self, r: &mut serde_json::Value, l: &Land) {
        if !self.mc2_w(l.att.w) { return; }
        r["kind"] = "mc2".into();
        if let Some(x) = self.mc2.live.get_mut(&l.att.w) { x.lands += 1; }
        self.mc2.n.l_lands += 1;
    }
    pub(super) fn mc2_fill(&mut self, att: &Att, t: &pl::Trade, fee: u64) -> Option<serde_json::Value> {
        let l = self.mc2.live.get(&att.w)?.clone();
        self.mc2.n.fills += 1;
        let win = self.mc2.open.get(&l.mint).filter(|w| w.lid == Some(att.w));
        let (gates, cx) = win.map_or((serde_json::Value::Null, None), |w| (w.gates.clone(), w.cx.clone()));
        let cxv = cx.map(|s| self.mc2_cx_verdict(&s, &t.mint));
        let first = win.map(|w| w.first.0);
        let j = serde_json::json!({"name": c2::NAME, "w": l.w, "lo": l.lo, "hi": l.hi, "slot": t.s, "idx": t.i, "slots_into_window": t.s.saturating_sub(l.lo), "first_try": first,
            "s": att.x46.sv, "lim": att.lim, "min_out": att.min_out, "fee": fee, "tip": att.tip, "path": att.path, "size": att.x46.spend, "gates": gates, "crowdexit": cxv});
        if let Some(x) = self.mc2.live.get_mut(&att.w) { x.fill = Some(j.clone()); }
        if let Some(w) = self.mc2.open.get_mut(&l.mint) { if w.lid == Some(att.w) { w.fill = Some(j.clone()); } }
        self.rec(serde_json::json!({"ev": "mc2_fill", "w": l.w, "lw": att.w, "mint": b58(&t.mint), "sig": bs58::encode(&att.sig).into_string(), "tokens": t.tok, "sol_in": t.sol, "mc2": j.clone(),
            "t": arbx::feeds::clock::now_ns()}));
        Some(j)
    }
    pub(super) fn mc2_fill_budget(&mut self) { self.mc2_budget(); }
    pub(super) fn mc2_pos_sync(&mut self) {
        let n = self.pos.values().filter(|p| self.mc2_w(p.w)).count() as u64;
        self.sh.m2.open_pos.store(n, Ordering::Relaxed);
    }
    pub(super) fn mc2_exit_note(&mut self, w: u64, why: &'static str) { if self.mc2_w(w) { *self.mc2.n.exits.entry(why).or_default() += 1; } }
    pub(super) fn mc2_close_pos(&mut self, sold: bool) { self.mc2.n.closed += 1; if !sold { self.mc2.n.unsold += 1; } }
    pub(super) fn mc2_rz(&self) -> crossbeam_channel::Sender<(u64, i64)> { self.mc2.rz_tx.clone() }

    // ---- budgets --------------------------------------------------------------------------------------------------------
    /// THE BUDGETS: live (fills / realized loss of the run, failed-try fees of the last 24 h) and probe (probe fees of the run) -> back to
    /// LOG by itself, held (write "log", then "probe" / "live" to resume)
    fn mc2_budget(&mut self) {
        let (n, k) = (&self.mc2.n, &self.mc2.k);
        let hit = match self.mc2.mode {
            Mode::Live => if n.fills >= k.max_fills { Some(("mc2_max_fills", format!("{} fills >= {}", n.fills, k.max_fills))) }
                else if self.mc2.fee_24h >= k.fee_cap { Some(("mc2_fee_cap", format!("failed-try fees of the last 24 h {:.4} >= {:.4} SOL", sol(self.mc2.fee_24h), sol(k.fee_cap)))) }
                else if -n.realized >= k.loss_cap as i64 { Some(("mc2_loss_cap", format!("realized {:+.4} SOL <= -{:.4}", n.realized as f64 / 1e9, sol(k.loss_cap)))) }
                else { None },
            Mode::Probe => (n.p_fees >= k.probe_fee_cap).then(|| ("mc2_probe_fee_cap", format!("probe fees {:.4} >= {:.4} SOL", sol(n.p_fees), sol(k.probe_fee_cap)))),
            _ => None,
        };
        let Some((why, what)) = hit else { return };
        let from = self.mc2.mode;
        let t = arbx::feeds::clock::now_ns();
        let rb = serde_json::json!({"ev": "mc2_budget", "budget": why, "what": what, "mode": from.s(), "fills": n.fills, "fee_24h": self.mc2.fee_24h, "fee_failed": n.l_fee_failed,
            "probe_fees": n.p_fees, "realized": n.realized, "limits": {c2::K_FILLS: k.max_fills, c2::K_FEE: sol(k.fee_cap), c2::K_LOSS: sol(k.loss_cap), c2::K_PFEE: sol(k.probe_fee_cap)}, "t": t});
        self.mc2.latch = Some(why); self.mc2.trips += 1; self.mc2.m.latch(); self.mc2.mode = Mode::Log; self.mc2.ctl_changes += 1;
        self.mc2_note(&format!("mc2 \"{}\" -> \"log\" (budget {why})", from.s()));
        self.rec(rb);
        self.rec(serde_json::json!({"ev": "presend_live_ledger_mode", "ok": true, "dip78": {"mc2": {"mc2": "log"}}, "was": {"dip78": {"mc2": {"mc2": from.s()}}}, "budget": why, "t": t}));
        self.line(format!("  MC2 BUDGET REACHED ({why}: {what}): MC2 goes back to LOG by itself (an open MC2 position finishes its exit). To continue: raise that budget's key, write \"mc2\": \"log\", then \"{}\"", from.s()));
        self.alert(arbx::alerts::Level::Warning, "dip_mc2_budget", why, "⏸️", "MC2 back to LOG: a budget was reached", arbx::alerts::format::Body::new().kv("budget", why.to_string()).kv("what", what));
        if from == Mode::Live { self.mc2_end_live("mc2_budget"); }
        if from == Mode::Probe { self.mc2_end_probes("budget"); }
    }

    // ---- the clock / status / run end -----------------------------------------------------------------------------------
    pub(super) fn mc2_tick(&mut self, slot_now: u64) {
        self.mc2_ctl_check(false);
        if !self.mc2.used { return; }
        while let Ok((_, pnl)) = self.mc2.rz_rx.try_recv() {
            self.mc2.n.realized += pnl; self.mc2.n.rz_n += 1; if pnl > 0 { self.mc2.n.wins += 1; }
            self.rec(serde_json::json!({"ev": "mc2_realized", "pnl": pnl, "realized": self.mc2.n.realized, "n": self.mc2.n.rz_n, "wins": self.mc2.n.wins, "size": self.mc2.k.size, "t": arbx::feeds::clock::now_ns()}));
            self.mc2_budget();
        }
        if !self.mc2.fee_q.is_empty() { self.mc2_fee_roll(arbx::feeds::clock::now_ns() / 1_000_000_000); }
        if self.stopped.is_some() { self.mc2_end_probes("stopped"); }
        // probes never seen (past their deadline + 3 slots / 6 s), landings whose tape is complete
        let now = Instant::now();
        while let Some(&(dl, sig, at)) = self.mc2.porder.front() {
            if !(slot_now > dl + 3 || at.elapsed() > Duration::from_secs(6)) { break; }
            self.mc2.porder.pop_front();
            let Some((att, done)) = self.mc2.patts.get_mut(&sig) else { continue };
            if *done { continue; }
            *done = true;
            let att = att.clone();
            self.mc2.n.p_unseen += 1;
            *self.mc2.n.p_res.entry("unseen".into()).or_default() += 1;
            self.mc2.plands.push(PLand { att, res: "unseen".into(), err: String::new(), fee: 0, slot: 0, idx: None, t_rx: 0, at: now });
        }
        if !self.mc2.plands.is_empty() {
            let mut keep = Vec::new();
            for l in std::mem::take(&mut self.mc2.plands) {
                if l.res == "unseen" || slot_now >= l.slot + 2 || l.at.elapsed() > Duration::from_secs(2) { let r = self.mc2_probe_rec(&l); self.rec(r); } else { keep.push(l); }
            }
            self.mc2.plands = keep;
        }
        // housekeeping: resolved probe tries, probe stories past use, their tapes; live stories of long-closed positions
        if slot_now % 8 == 0 {
            if self.mc2.patts.len() > 4096 { self.mc2.patts.retain(|_, (a, d)| !*d || a.deadline + 300 > slot_now); }
            let busy: FxHashSet<u64> = self.mc2.patts.values().filter(|(_, d)| !*d).map(|(a, _)| a.w).collect();
            let pl_busy: FxHashSet<u64> = self.mc2.plands.iter().map(|l| l.att.w).collect();
            self.mc2.pw.retain(|id, p| p.ended.is_none_or(|e| e.1 + 16 > slot_now) || busy.contains(id) || pl_busy.contains(id));
            let (pw, pby) = (&self.mc2.pw, &self.mc2.pby);
            self.mc2.ptape.retain(|m, _| pby.contains_key(m) || pw.values().any(|p| p.mint == *m));
            if self.mc2.live.len() > 4096 {
                let open: FxHashSet<u64> = self.pos.values().map(|p| p.w).collect();
                self.mc2.live.retain(|id, l| l.ended.is_none() || open.contains(id));
            }
        }
        if self.mc2.last_status.is_none_or(|t| t.elapsed() >= STATUS_EVERY) { self.mc2.last_status = Some(Instant::now()); self.mc2_status_rec(); }
    }
    fn mc2_counts(&self) -> serde_json::Value {
        let x = &self.mc2;
        let n = &x.n;
        let mean = if n.valued == 0 { 0.0 } else { n.ret / n.valued as f64 * 100.0 };
        let sk = |m: &Mutex<BTreeMap<&'static str, u64>>| m.lock().unwrap_or_else(|e| e.into_inner()).iter().map(|(k, v)| (k.to_string(), serde_json::json!(v))).collect::<serde_json::Map<_, _>>();
        let probe = serde_json::json!({"windows": n.p_windows, "sampled_out": n.p_sampled_out, "sent": x.sh_psent(), "registered": n.p_atts, "landed": n.p_landed, "unseen": n.p_unseen, "fees": n.p_fees,
                "fee_cap": x.k.probe_fee_cap, "res": n.p_res, "ahead_n": n.p_ahead.len(), "ahead_p25": pct(&n.p_ahead, 0.25), "ahead_p50": pct(&n.p_ahead, 0.5), "ahead_p75": pct(&n.p_ahead, 0.75),
                "next_slot": n.p_next, "before_cross": n.p_before, "first_us": n.p_first_us, "first_source": n.p_first_src, "would_fill": n.p_would, "impossible": n.p_impossible,
                "superseded": n.p_superseded, "not_sent": sk(&self.sh.m2.pskips)});
        let live = serde_json::json!({"windows": n.l_windows, "open": x.live.values().filter(|l| l.ended.is_none()).count(), "tries": n.l_tries, "sent": self.sh.m2.sent.load(Ordering::Relaxed),
                "dry": self.sh.m2.dry.load(Ordering::Relaxed), "lands": n.l_lands, "failed": n.l_failed, "fee_failed": n.l_fee_failed, "fee_24h": x.fee_24h, "fills": n.fills, "wins": n.wins,
                "realized": n.realized, "realized_n": n.rz_n, "exits": n.exits, "closed": n.closed, "unsold": n.unsold, "ends": n.l_ends, "positions_open": self.sh.m2.open_pos.load(Ordering::Relaxed),
                "not_sent": sk(&self.sh.m2.skips)});
        let mut j = serde_json::json!({"tries": n.tries, "tries_by_source": &n.by_src[..x.k.src.len().min(c2::SRC_MAX)], "any_signer": n.any_signer, "type_skip": n.type_skip, "no_mint": n.no_mint,
            "late": n.late, "not_followed": n.not_followed, "young": n.young, "old": n.old, "no_state": n.no_state, "vsol_out": n.vsol_out, "cooldown": n.cooldown,
            "windows": n.windows, "open": x.open.len(), "waiting": x.pend.len(), "same_slot": n.same_slot, "armed_mint_slots": n.slots, "closes": n.closes, "would_fills": n.wf});
        let more = serde_json::json!({"ret_sum": n.ret, "ret_mean_pct": mean, "sol": n.ret * sol(x.k.size), "rival_bought": n.rival_bought, "rival_first": n.rival_first, "tape_over": n.tape_over,
            "r1_fires": n.r1_fires, "r1_windows": n.r1_windows, "blocked": n.blocked, "not_armed": n.not_armed, "overlaps": n.overlaps, "rate_capped": sk(&self.sh.m2.rate)});
        if let (Some(o), Some(m)) = (j.as_object_mut(), more.as_object()) { for (k, v) in m { o.insert(k.clone(), v.clone()); } }
        j["probe"] = probe; j["live"] = live;
        j
    }
    fn mc2_status_rec(&mut self) {
        let j = serde_json::json!({"ev": "mc2_status", "name": c2::NAME, "mode": self.mc2.mode.s(), "held": self.mc2.m.held, "budget": self.mc2.latch, "keys": self.mc2.k.json(),
            "counts": self.mc2_counts(), "hist": self.mc2.hist, "t": arbx::feeds::clock::now_ns()});
        self.rec(j);
    }
    pub(super) fn mc2_status(&self) -> String {
        let x = &self.mc2;
        if !x.used { return String::new(); }
        let n = &x.n;
        let mean = if n.valued == 0 { 0.0 } else { n.ret / n.valued as f64 * 100.0 };
        let rc: u64 = self.sh.m2.rate.lock().unwrap_or_else(|e| e.into_inner()).values().sum();
        let mut s = format!(" | MC2 {}{}{}: tries {} (late {}, not followed {}, young {}, old {}, no state {}, vSOL out {}, cooldown {}) | windows {} (same slot {}, open {}, waiting {}) would-fills {} mean {:+.2}% rival first {}/{}",
            x.mode.s().to_uppercase(), if x.m.held && x.mode == Mode::Log { " (HELD)" } else { "" }, x.latch.map(|b| format!(" (budget {b})")).unwrap_or_default(),
            n.tries, n.late, n.not_followed, n.young, n.old, n.no_state, n.vsol_out, n.cooldown, n.windows, n.same_slot, x.open.len(), x.pend.len(), n.wf, mean, n.rival_first, n.rival_bought);
        if n.p_windows > 0 || x.mode == Mode::Probe {
            s += &format!(" | PROBE windows {} sent {} landed {} unseen {} fees {:.4}/{:.4} ahead p50 {} next-slot {}", n.p_windows, x.sh_psent(), n.p_landed, n.p_unseen, sol(n.p_fees), sol(x.k.probe_fee_cap),
                pct(&n.p_ahead, 0.5).map_or("-".into(), |v| v.to_string()), n.p_next);
        }
        if n.l_windows > 0 || x.mode == Mode::Live {
            s += &format!(" | LIVE windows {} tries {} fills {} wins {} realized {:+.4} fees(24h) {:.4}/{:.4}", n.l_windows, n.l_tries, n.fills, n.wins, n.realized as f64 / 1e9, sol(x.fee_24h), sol(x.k.fee_cap));
        }
        if rc > 0 { s += &format!(" | rate-capped {rc}"); }
        if x.ctl_errors > 0 { s += &format!(" (control errors {})", x.ctl_errors); }
        s
    }
    /// run_end: the open windows end here ("run_end"; their records first)
    pub(super) fn mc2_finish(&mut self) -> Option<serde_json::Value> {
        if !self.mc2.used { return None; }
        self.mc2_close_all("run_end");
        self.mc2_end_probes("run_end");
        // the probe landings left (whatever the tape has)
        for l in std::mem::take(&mut self.mc2.plands) { let r = self.mc2_probe_rec(&l); self.rec(r); }
        Some(serde_json::json!({"name": c2::NAME, "mode": self.mc2.mode.s(), "held": self.mc2.m.held, "budget": self.mc2.latch, "trips": self.mc2.trips, "keys": self.mc2.k.json(),
            "counts": self.mc2_counts(), "ctl_changes": self.mc2.ctl_changes, "ctl_errors": self.mc2.ctl_errors}))
    }
}
impl Mc2 {
    /// probe tries sent (the sender's count is in Shared; the main loop counts the registered ones)
    fn sh_psent(&self) -> u64 { self.n.p_atts }
}

#[cfg(test)]
#[path = "dip78_mc2_tests.rs"]
mod dip78_mc2_tests;
