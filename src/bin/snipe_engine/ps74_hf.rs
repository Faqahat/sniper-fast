// =====================================================================================================================
// dip74 HOLDFLOOR LIVE (owner 11 Dec 2026 ~6:10 AM PKT "Yes, both live"; study /home/it/sniper-studies/sniper-filters-1211/FINDINGS.md:
// HOLDFLOOR-flagged re-arm fills of r125-r130 lost 0.464 SOL on 21 fills; on T2 the flag is neutral). RULE B (dip65 "small_floor", spec
// ~/sniper-studies/sniper-rugguard-1207/BUILD_NOTE.md) ON CHAIN in the RE-ARM tries. T2 tries are untouched (the log verdict only).
//
//   the set      the cascade set of the window (ps43 hset43: the top 8 holders by TRUE balance with >= 0.5% of the supply, ours out), as
//                of the same moments (every trade of the armed mint, every snapshot): its members that are NOT the window's trigger (the
//                dumper) and hold 0.5 <= sign_pct < 3.0 (the record's own 4-decimal rounding = rugguard::small_floor); floor = 0.9 x
//                the signing balance, in WHOLE tokens rounded down (the guard's unit); 2 or more members, a true-balance snapshot of
//                the mint: else the try is today's try
//   the check    OUR snipe-guard (CYBER, v0.4 as deployed: NO program change), op ASSERT 0x54: "at most max_viol of n listed token
//                accounts below their floor" with max_viol 1 = abort at 2 or more below (rule B's line), evaluated at execution
//     (1) no CROWDEXIT guard on the try (CROWDEXIT not live, or its set cannot fail): ONE ASSERT at index 2 IN PLACE OF the Lighthouse
//         deadline = [0x54, 0x05, deadline, n, 1, n x floor] (exactly CROWDEXIT's shape with rule B's set and max_viol 1)
//     (2) CROWDEXIT's guard on the try: its ASSERT (deadline + its floors, max_viol k - 1) stays EXACTLY as without rule B, and a SECOND
//         ASSERT, floors only [0x54, 0x04, n, 1, n x floor], goes right behind it (index 3; the ATA / buy / tip indices one up). One
//         ASSERT carries ONE (n, max_viol) group, so the two rules cannot share an instruction (the data after the group is refused
//         "trailing"; repeating accounts as weights needs 2 n_cx + n_b <= 12 entries: 8 CROWDEXIT floors alone are 16). The second
//         instruction costs 8 + 5 n bytes when its accounts are CROWDEXIT's (rule B's set is a subset of CROWDEXIT's band set but for
//         ties) and ~640 + 172 n CU (LiteSVM, program/snipe-guard-svm/tests/v04_hf.rs).
//   size         a try over 1,232 bytes drops rule B's floors from the tail (the smallest holders); fewer than 2 left = no rule B
//                check on that try (said on its record). CROWDEXIT's floors are never dropped for rule B.
//   landing      a failure at rule B's instruction is decoded like CROWDEXIT's: res "guard_abort", guard_abort {kind: "floors", cnt,
//                .., by: "holdfloor"}; that landing record carries the try's cascade verdict and small_floor at its own position
// HOT KEY "small_floor" (alias "holdfloor"): "off" | "log" | "live" (ps65_rg.rs reads it). live = log + the above. A "live" at the run's
// FIRST read is HELD at log. Going live is VERIFIED FIRST by simulation (fail closed, nothing sent): CROWDEXIT's check with rule B's
// guard (program executable, deadline pass / late, 2 empty floors with max_viol 1 -> floors) + the second instruction's shape (behind
// a deadline ASSERT: two floors of 0 pass, two empty accounts at floor 1 fail "floors" AT THAT INSTRUCTION). Until it passes the re-arm
// tries are unchanged; a failed check keeps log ("live REFUSED") until the key changes. Refused (stays log): without
// --presend-live-cascade on (the sets), with --presend-live-guard set (its own floors). The guard program / allowlist are CROWDEXIT's
// keys in force ("crowdexit_program" / "crowdexit_allowlist"; default CYBERjpcr.., our wallet compiled in): a change re-verifies.
// "small_floor" absent / "off" / "log" = dip73 byte for byte (one relaxed atomic load per re-arm try in the sender).
// =====================================================================================================================
use super::*;
use super::ps43_guard::{self as g43m, GTry, G43};
use super::ps52_predl7::Mode;
use super::ps65_rg::{K_B, NAME_B as NAME};
use super::ps68_cx::{CxLive, LiveSt};
use arbx::crowdexit as cxr;
use arbx::rugguard as rg;
use snipe_guard::client as sgc;
use snipe_guard::logic as sgl;
use std::sync::atomic::AtomicBool;

/// rule B's numbers (rugguard::small_floor): the band in % of the supply, the floor, the guard's max_viol (abort at B_MIN_BELOW = 2)
pub const BAND: (f64, f64) = (0.5, 3.0);
pub const FLOOR: f64 = 0.9;
pub const MAX_VIOL: u8 = (rg::B_MIN_BELOW - 1) as u8;
pub const WHY_NO_SETS: &str = "live needs the cascade sets (--presend-live-cascade on): stays log";
pub const WHY_G43: &str = "live with --presend-live-guard set (its own holder floors): stays log";

// ---------------------------------------------------------------------------------------------------------------- the sender's view
/// the live set of a re-arm window as the SENDER reads it: the guard (holders mode, rule B's numbers) and its floors
pub struct HfLive { pub g: G43, pub h: g43m::HSet }
/// one atomic for the sender while rule B is not live (nothing else is read)
static HF_ON: AtomicBool = AtomicBool::new(false);
static HF_SETS: Mutex<Option<FxHashMap<u64, Arc<HfLive>>>> = Mutex::new(None);
/// THE SENDER: re-arm window `id`'s live set (None: rule B not live, or no set that can fail)
#[inline]
pub fn live_set(id: u64) -> Option<Arc<HfLive>> {
    if !HF_ON.load(Ordering::Relaxed) { return None; }
    HF_SETS.lock().unwrap().as_ref().and_then(|m| m.get(&id).cloned())
}
fn sets_put(id: u64, x: Option<Arc<HfLive>>) {
    let mut g = HF_SETS.lock().unwrap();
    let m = g.get_or_insert_with(FxHashMap::default);
    match x { Some(x) => { m.insert(id, x); } None => { m.remove(&id); } }
}
fn sets_clear() { *HF_SETS.lock().unwrap() = None; }
/// the sender's counts: [tries that carried rule B's floors, as the guard instruction, as the second instruction, floors summed, tries
/// with floors dropped for size, tries of a live set that carried none]
static HF_N: [AtomicU64; 6] = [AtomicU64::new(0), AtomicU64::new(0), AtomicU64::new(0), AtomicU64::new(0), AtomicU64::new(0), AtomicU64::new(0)];
pub fn tries_n() -> [u64; 6] { [0, 1, 2, 3, 4, 5].map(|i| HF_N[i].load(Ordering::Relaxed)) }
/// tries that carried rule B's floors: signature -> 1 (the guard instruction) / 2 (the second instruction); bounded
static HF_T: Mutex<Option<FxHashMap<[u8; 64], u8>>> = Mutex::new(None);
/// THE SENDER: a try of a live set went out (`t`: what it carried)
pub fn note_try(sig: &[u8; 64], t: &HfTry) {
    if t.nf == 0 { HF_N[5].fetch_add(1, Ordering::Relaxed); return; }
    HF_N[0].fetch_add(1, Ordering::Relaxed);
    HF_N[if t.how == 2 { 2 } else { 1 }].fetch_add(1, Ordering::Relaxed);
    HF_N[3].fetch_add(t.nf as u64, Ordering::Relaxed);
    if t.dropped > 0 { HF_N[4].fetch_add(1, Ordering::Relaxed); }
    let mut g = HF_T.lock().unwrap();
    let m = g.get_or_insert_with(FxHashMap::default);
    if m.len() > 200_000 { m.clear(); }
    m.insert(*sig, t.how);
}
/// how a try carried rule B's floors (None: it did not; one atomic while no try ever did)
pub fn carried(sig: &[u8; 64]) -> Option<u8> {
    if HF_N[0].load(Ordering::Relaxed) == 0 { return None; }
    HF_T.lock().unwrap().as_ref().and_then(|m| m.get(sig).copied())
}
fn forget(sig: &[u8; 64]) { if HF_N[0].load(Ordering::Relaxed) > 0 { if let Some(m) = HF_T.lock().unwrap().as_mut() { m.remove(sig); } } }

/// what a try carried of rule B
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct HfTry {
    /// rule B's floors in the try; floors dropped from the tail for size
    pub nf: usize, pub dropped: usize,
    /// 1 = the guard instruction (deadline + floors, in place of Lighthouse); 2 = the second, floors-only ASSERT behind CROWDEXIT's; 0 = none
    pub how: u8,
    /// why none
    pub why: Option<&'static str>,
}
/// the try's record part ("holdfloor")
pub fn try_json(h: &HfLive, t: &HfTry) -> serde_json::Value {
    let mut j = serde_json::json!({"name": NAME, "n_floors": t.nf, "max_viol": h.g.max_leavers, "set": h.h.n, "ix": match t.how { 1 => "guard", 2 => "second", _ => "none" }});
    if t.dropped > 0 { j["dropped"] = t.dropped.into(); }
    if let Some(w) = t.why { j["reason"] = w.into(); }
    j
}

// ---------------------------------------------------------------------------------------------------------------- the pure parts
/// RULE B's floored members of a cascade set (ps43 hset43: (wallet, signing balance raw, the window's trigger)), in the set's order
/// (largest first): not the trigger, 0.5 <= sign_pct < 3.0 on the record's own rounding (4 decimals of a percent: what
/// rugguard::small_floor reads from cascade.set)
pub fn members(set: &[(Pk, u64, bool)]) -> Vec<(Pk, u64)> {
    set.iter().filter(|(_, b, t)| { let sp = ((*b as f64 / pl::SUPPLY * 100.0) * 1e4).round() / 1e4; !*t && (BAND.0..BAND.1).contains(&sp) }).map(|(w, b, _)| (*w, *b)).collect()
}
/// RULE B's guard: holders mode, floor 0.9, max_viol 1 (abort at 2 or more below), floors on re-arm windows
pub fn guard(program: Pk, allowlist: Option<Pk>) -> G43 {
    G43 { mode: g43m::Mode::Holders, program, n: g43m::MAXN, theta: FLOOR, max_leavers: MAX_VIOL, min_pct: BAND.0, ab: false, allowlist, max_age_ms: 600_000, curve_deep: None, floor_rearm: true }
}
/// can the check fail at all (at least 2 members)
#[inline]
pub fn can_fail(n: usize) -> bool { n >= rg::B_MIN_BELOW as usize }
/// one floor fewer (a try over 1,232 bytes); 0 when the check could no longer fail
pub fn shrink(nf: usize) -> usize { let x = nf.saturating_sub(1); if can_fail(x) { x } else { 0 } }

/// RULE B's SECOND instruction: floors only (the guard before it carries the deadline), the first `nf` floors, max_viol 1
pub fn ix2(h: &HfLive, user: Pk, nf: usize) -> build::Ix {
    let g = sgc::Guard { floors: h.h.f[..nf.min(h.h.n as usize)].iter().map(|(a, f, _)| (*a, *f)).collect(), max_viol: h.g.max_leavers, ..Default::default() };
    g43m::guard_ix(h.g.program, &g, user, h.g.allowlist)
}
/// the second instruction right behind the guard (as dip52b's holder check): the later roles move one up
pub fn add_ix2(ixs: &mut Vec<build::Ix>, roles: &mut pl::Roles, ix: build::Ix) {
    let Some(g) = roles.guard else { return };
    ixs.insert(g as usize + 1, ix);
    for r in [&mut roles.ata, &mut roles.buy, &mut roles.tip] { if let Some(i) = r.as_mut() { if *i > g { *i += 1; } } }
}

/// THE SENDER'S TRY BUILDER of a re-arm window with a live rule B set (pure; the tests run the same function). `lighthouse` / `body`
/// as ps43_guard::try_ixs.
///  * `cx` None (no CROWDEXIT guard on this try): OUR snipe-guard at index 2 in place of Lighthouse = deadline + rule B's floors,
///    max_viol 1; floors dropped from the tail past 1,232 bytes (fewer than 2 left: snipe-guard deadline only, as CROWDEXIT's).
///  * `cx` Some: CROWDEXIT's try EXACTLY as without rule B (ps43_guard::try_ixs_k46 with its guard and its own size rule) + rule B's
///    floors-only ASSERT right behind its guard; rule B's floors are dropped from the tail while the try with CROWDEXIT's guard as it
///    goes out would exceed 1,232 bytes (fewer than 2 left: no second instruction = today's CROWDEXIT try byte for byte).
///  * `second_ok` false (a send profile's lean / marker shape: other instruction indices): never a second instruction.
#[allow(clippy::too_many_arguments)]
pub fn try_ixs(cx: Option<&CxLive>, hf: &HfLive, second_ok: bool, w_id: u64, now: u64, user: Pk, deadline: u64, bh: [u8; 32], lighthouse: impl Fn(u64) -> build::Ix,
               body: impl Fn(build::Ix) -> (Vec<build::Ix>, pl::Roles)) -> (GTry, HfTry) {
    let Some(cx) = cx else {
        let gt = g43m::try_ixs_k46(Some(&hf.g), w_id, true, false, &hf.h, now, user, deadline, bh, None, lighthouse, body);
        let t = HfTry { nf: gt.nf, dropped: gt.dropped, how: if gt.nf > 0 { 1 } else { 0 }, why: (gt.nf == 0).then_some(if gt.dropped > 0 { "size" } else { "stale" }) };
        return (gt, t);
    };
    // CROWDEXIT's try as it goes out without rule B (its own floors, its own size rule)
    let gt0 = g43m::try_ixs_k46(Some(&cx.g), w_id, true, false, &cx.h, now, user, deadline, bh, None, &lighthouse, &body);
    let n0 = hf.g.n_floors(&hf.h, now);
    if !second_ok || !gt0.used || gt0.roles.guard.is_none() || !can_fail(n0) {
        return (gt0, HfTry { nf: 0, dropped: 0, how: 0, why: Some(if !second_ok { "lean_shape" } else if !can_fail(n0) { "stale" } else { "no_guard" }) });
    }
    let (mut nfb, mut dropped) = (n0, 0usize);
    loop {
        let (mut ixs, mut roles) = (gt0.ixs.clone(), gt0.roles);
        add_ix2(&mut ixs, &mut roles, ix2(hf, user, nfb));
        if !build::compile_v0(user, &ixs, bh, &[], &[]).is_ok_and(|m| m.bytes.len() + 65 > 1232) {
            return (GTry { ixs, roles, ..gt0 }, HfTry { nf: nfb, dropped, how: 2, why: None });
        }
        nfb = shrink(nfb);
        dropped += 1;
        if nfb == 0 { return (gt0, HfTry { nf: 0, dropped, how: 0, why: Some("size") }); }
    }
}

/// a landed try that failed at rule B's SECOND instruction (the one behind the guard): its result ("guard_abort": a decoded guard
/// failure; "guard_other": anything else there). None: not such a try / not there
pub fn second_res(sig: &[u8; 64], roles: &pl::Roles, err: &str) -> Option<String> {
    if carried(sig) != Some(2) { return None; }
    let rest = err.strip_prefix(&format!("ix{}:", roles.guard? + 1))?;
    let code = rest.strip_prefix("custom:0x").and_then(|h| u32::from_str_radix(h.trim(), 16).ok());
    Some(if code.and_then(sgc::decode).is_some() { "guard_abort" } else { "guard_other" }.to_string())
}
/// did this landed try fail at RULE B's floors (its own guard instruction, or its second instruction)? `err` = the tx error text
pub fn aborted_by(sig: &[u8; 64], roles: &pl::Roles, err: &str) -> bool {
    let Some(how) = carried(sig) else { return false };
    let Some(g) = roles.guard else { return false };
    let Some(rest) = err.strip_prefix(&format!("ix{}:", if how == 2 { g + 1 } else { g })) else { return false };
    rest.strip_prefix("custom:0x").and_then(|h| u32::from_str_radix(h.trim(), 16).ok()).and_then(sgc::decode).is_some_and(|f| f.kind == sgl::K_FLOORS)
}

/// GOING LIVE (fail closed; simulation only, nothing sent): CROWDEXIT's check with rule B's guard (ps43_guard::verify: the program is
/// executable, a deadline-only ASSERT from our wallet passes, a late one fails "deadline", two empty floors with max_viol 1 fail
/// "floors" = rule B's own guard instruction) + THE SECOND INSTRUCTION's shape: [CU limit, ASSERT deadline, ASSERT floors only] with
/// two never-created accounts at floor 0 passes (the floors-only ASSERT is served for our wallet), at floor 1 fails "floors" with 2
/// below AT THE SECOND ASSERT. -> the passing pair's CU
pub async fn verify(rpc: &rpc::Rpc, key: &SigningKey, user: Pk, g: &G43) -> Result<u64> {
    g43m::verify(rpc, key, user, g).await?;
    let gone = |b: u8| { let mut k = [0u8; 32]; k[0] = 0x74; k[1] = b; k[31] = 0x01; k };
    let s = rpc.slot().await.context("getSlot")?;
    let sim = |floor: u32| async move {
        let first = sgc::Guard { deadline: Some(s + 50), ..Default::default() };
        let second = sgc::Guard { floors: vec![(gone(1), floor), (gone(2), floor)], max_viol: MAX_VIOL, ..Default::default() };
        let ixs = [build::cu_limit_ix(20_000), g43m::guard_ix(g.program, &first, user, g.allowlist), g43m::guard_ix(g.program, &second, user, g.allowlist)];
        let bh = rpc.latest_blockhash().await.map(|x| x.0).unwrap_or([0u8; 32]);
        let msg = build::compile_v0(user, &ixs, bh, &[], &[]).map_err(|e| anyhow::anyhow!(e))?;
        let raw = build::sign(&msg, key);
        let b64 = base64::engine::general_purpose::STANDARD.encode(&raw);
        let v = rpc.call("simulateTransaction", serde_json::json!([b64, { "sigVerify": false, "replaceRecentBlockhash": true, "encoding": "base64", "commitment": "processed" }])).await?;
        anyhow::Ok((v["value"]["err"].clone(), v["value"]["unitsConsumed"].as_u64().unwrap_or(0)))
    };
    let (e_ok, cu) = sim(0).await?;
    if !e_ok.is_null() { bail!("a floors-only ASSERT behind a deadline ASSERT (two floors of 0) FAILED in simulation ({e_ok}) — {NAME} stays log (fail closed)"); }
    let (e_fl, _) = sim(1).await?;
    let at2 = e_fl.get("InstructionError").and_then(|x| (x.get(0)?.as_u64()? == 2).then(|| x.get(1)?.get("Custom")?.as_u64()).flatten()).and_then(|c| sgc::decode(c as u32));
    if at2.map(|f| (f.kind, f.cnt)) != Some((sgl::K_FLOORS, 2)) {
        bail!("two empty floor accounts in a floors-only ASSERT behind a deadline ASSERT did not fail there with the floors code, 2 below ({e_fl}) — {NAME} stays log (fail closed)");
    }
    Ok(cu)
}

// ---------------------------------------------------------------------------------------------------------------- the engine
impl PsLive {
    /// the start (rg65_start): the sender sees nothing (the tests' probes share the statics: there the tests end live themselves)
    pub(super) fn hf74_start(&mut self) {
        #[cfg(not(test))]
        { HF_ON.store(false, Ordering::Relaxed); sets_clear(); }
    }
    /// rule B's guard with CROWDEXIT's program / allowlist keys in force
    pub(super) fn hf74_guard(&self) -> G43 { guard(self.cx68.program, self.cx68.allowlist) }
    fn hf74_stop_sender(&mut self) {
        if HF_ON.swap(false, Ordering::Relaxed) || !self.rg65.b_ids.is_empty() { sets_clear(); self.rg65.b_ids.clear(); }
    }
    /// after the keys were applied (rg65_apply): live no longer wanted -> the sender sees nothing; live newly wanted -> the guard check
    pub(super) fn hf74_follow(&mut self) {
        if self.rg65.b_live != LiveSt::Live { self.hf74_stop_sender(); }
        if std::mem::take(&mut self.rg65.b_due) { self.hf74_verify(); }
    }
    /// GOING LIVE: the guard checked by simulation (fail closed). The answer is taken in the tick
    fn hf74_verify(&mut self) {
        self.rg65.n.b_verifies += 1;
        self.rg65.b_live = LiveSt::Verifying;
        self.rg65.b = Mode::Log;
        self.hf74_stop_sender();
        *self.rg65.b_vres.lock().unwrap() = None;
        let g = self.hf74_guard();
        self.rg65.b_ver = Some((g.program, g.allowlist));
        let (rpc, key, user, res) = (self.rpc.clone(), self.key.clone(), self.user, self.rg65.b_vres.clone());
        match tokio::runtime::Handle::try_current() {
            Ok(h) => { h.spawn(async move {
                let r = verify(&rpc, &key, user, &g).await.map(|cu| format!("snipe-guard {} answers our wallet {} (simulated: deadline pass / late / 2 empty floors with max_viol {MAX_VIOL} -> floors; a floors-only ASSERT behind a deadline ASSERT: 2 floors of 0 pass ({cu} CU), 2 empty accounts -> floors at that instruction)",
                    b58(&g.program), b58(&user))).map_err(|e| format!("{e:#}"));
                *res.lock().unwrap() = Some(r);
            }); }
            Err(_) => { *res.lock().unwrap() = Some(Err("no async runtime for the check".into())); }
        }
        self.line(format!("  {NAME}: going live: checking the guard {} for our wallet by simulation (nothing sent); the re-arm tries stay as they are until it passes", b58(&self.cx68.program)));
    }
    /// (also the tests' hook) the guard check's answer
    pub(super) fn hf74_set_verified(&mut self, r: std::result::Result<String, String>) {
        if self.rg65.b_live != LiveSt::Verifying || !self.rg65.b_want { return; }
        let now = arbx::feeds::clock::now_ns();
        let prog = b58(&self.rg65.b_ver.map_or(self.cx68.program, |v| v.0));
        match r {
            Ok(what) => {
                self.rg65.b_live = LiveSt::Live;
                self.rg65.b = Mode::Live;
                HF_ON.store(true, Ordering::Relaxed);
                let ids: Vec<(u64, Pk)> = self.d43.wsets.keys().filter_map(|id| self.wins.get(id).filter(|w| w.disarmed.is_none()).map(|w| (*id, w.mint))).collect();
                for (id, m) in ids { self.hf74_wset(id, &m); }
                self.rec(serde_json::json!({"ev": "holdfloor_live", "ok": true, "name": NAME, "key": K_B, "what": what, "program": prog, "max_viol": MAX_VIOL, "band": [BAND.0, BAND.1], "floor": FLOOR, "dip65": true, "t": now}));
                self.line(format!("  {NAME} LIVE: {what} | RE-ARM tries whose set can fail carry it (the cascade set's {}..{}% non-trigger holders, floor {FLOOR} x the signing bag, abort at {} or more below: its own guard instruction, or a second one behind CROWDEXIT's) | T2 tries unchanged (the log verdict only)",
                    BAND.0, BAND.1, rg::B_MIN_BELOW));
            }
            Err(e) => {
                self.rg65.b_live = LiveSt::Refused(e.chars().take(300).collect());
                self.rg65.b = Mode::Log;
                self.hf74_stop_sender();
                self.rec(serde_json::json!({"ev": "holdfloor_live", "ok": false, "name": NAME, "key": K_B, "err": e, "program": prog, "dip65": true, "t": now}));
                self.line(format!("  {NAME} live REFUSED: the guard check failed ({e}): stays LOG; write \"log\" then \"live\" (or change crowdexit_program / crowdexit_allowlist) to check again"));
            }
        }
    }
    /// the clock (rg65_tick): the check's answer; a changed guard program / allowlist is checked again; ended windows out
    pub(super) fn hf74_tick(&mut self) {
        if !self.rg65.b_want { return; }
        if self.rg65.b_live == LiveSt::Verifying {
            let r = self.rg65.b_vres.lock().unwrap().take();
            if let Some(r) = r { self.hf74_set_verified(r); }
        } else if self.rg65.b_ver != Some((self.cx68.program, self.cx68.allowlist)) {
            self.hf74_verify();
        }
        if !self.rg65.b_ids.is_empty() {
            let gone: Vec<u64> = self.rg65.b_ids.iter().copied().filter(|id| !self.wins.get(id).is_some_and(|w| w.disarmed.is_none())).collect();
            for id in gone { self.rg65.b_ids.remove(&id); sets_put(id, None); }
        }
    }

    /// A RE-ARM WINDOW'S SET NOW (ps43 wset43: the window's cascade set just changed; going live: every armed window): the sender's
    /// floors. Nothing unless rule B is live; never a T2 (or any other kind of) window
    pub(super) fn hf74_wset(&mut self, id: u64, mint: &Pk) {
        if self.rg65.b_live != LiveSt::Live || !self.rearm_w(id) { return; }
        let Some(s) = self.d43.wsets.get(&id).and_then(|q| q.back()).map(|x| x.1.clone()) else { return };
        let Some(b) = self.d43.book.as_ref() else { return };
        let m = members(&s);
        let live = (b.snap(mint).is_some() && can_fail(m.len())).then(|| {
            let prog = if self.launches.get(mint).is_some_and(|l| !l.is_create_v2) { *arbx::pda::TOKEN_PROGRAM } else { *arbx::pda::TOKEN_2022 };
            let mut h = g43m::HSet::default();
            for (w, bal) in m.iter().take(g43m::MAXN) {
                let acct = b.acct_of(mint, w).unwrap_or_else(|| arbx::pda::ata(w, mint, &prog));
                h.f[h.n as usize] = (acct, cxr::floor_tokens(*bal, FLOOR), *w);
                h.n += 1;
            }
            h.why = g43m::WHY_OK;
            h.t_snap = arbx::fast::mono_ns();
            Arc::new(HfLive { g: self.hf74_guard(), h })
        });
        if live.is_some() { self.rg65.b_ids.insert(id); } else { self.rg65.b_ids.remove(&id); }
        sets_put(id, live);
    }

    /// a landed, failed try (on_arrival, the feed's order): one that carried rule B's floors and failed AT them gets its own cascade
    /// verdict at its position (as a later try's ata_exists), so its landing record carries "cascade" and "small_floor"
    pub(super) fn hf74_land_note(&mut self, sig: &[u8; 64], att: &Att, err: &str) {
        if !aborted_by(sig, &att.roles, err) { return; }
        if let Some(j) = self.cascade_sig43(sig, &att.mint) { self.d43.land_g.insert(*sig, j); }
    }
    /// the landing record (land_rec, after its guard_abort part): a failure at rule B's floors says so (guard_abort.by)
    pub(super) fn hf74_land_tag(&self, j: &mut serde_json::Value, a: &Att, err: &str) {
        if aborted_by(&a.sig, &a.roles, err) { if let Some(g) = j.get_mut("guard_abort") { g["by"] = "holdfloor".into(); } }
    }
    /// the landing record on its way out: the count, the try forgotten
    pub(super) fn hf74_land(&mut self, r: &serde_json::Value, sig: &[u8; 64]) {
        if r.get("guard_abort").is_some_and(|g| g["by"] == "holdfloor") { self.rg65.n.b_guard_aborts += 1; }
        forget(sig);
    }
}
