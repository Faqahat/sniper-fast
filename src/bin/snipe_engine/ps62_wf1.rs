// =====================================================================================================================
// dip62 WF1 LIVE: the wallet-follow rule (src/wf1.rs; ps56_wf1.rs = its log-only arm kind) with a REAL trade path behind an
// interlock. SPEC: ~/sniper-studies/sniper-presend-rivals/wf1/SPEC.md section 9; the pure parts: src/wf1_live.rs; the guard
// program: ~/sniper-wf1guard. Nothing here runs unless the engine is started with
//     --presend-live-wf1 on --presend-live-wf1-live-allow on
// Without the interlock `wf1l` is None: no hook below does anything and every record, line, try and filter-state hash is
// dip61's (dip62_tests `dip62_off_is_dip61`). With it the run still STARTS IN LOG: live needs the hot key "wf1": "live" written
// DURING the run (a "live" found in the control file at the start is held at log, loudly) AND a guard program id
// (--presend-live-wf1-guard-program PUBKEY: without it "live" is refused with a record and a line).
//
// WHAT A LIVE WINDOW IS. When the executed feed enters slot s, the wf1 thread evaluates rule A1 on the slots < s (the paper's
// rule, unchanged) and, while the mode is live, tells the main loop every token armed for slot s (a `Plan`: the curve at the
// slot's start, the creator, the listed wallets a try must not carry, the 80 watched token accounts of the mint, the
// active-first order). The main loop arms a pre-send window on the EXISTING machinery (the sender thread, the routes, the rate
// caps, the fill -> position -> sell path), or moves the token's window on in place when it is armed in consecutive slots:
//   the try      only in its armed slot. FIRST instruction = our guard = the WF1 instruction (op 0x57) of OUR snipe-guard program
//                (program/snipe-guard v0.3; --presend-live-wf1-guard-program = that program's id; no allowlist, no signer
//                needed; never fewer than 21 accounts: wf1_live::Layout): it passes only when one of the watched
//                accounts holds >= T (0.989 SOL worth at B = slot-start curve + 1 SOL), the slot is <= armed slot +
//                wf1_deadline_slots, our own token account is empty and the curve is >= B. Then the NON-idempotent creation
//                of our token account (the double-fill guard), the WSOL account, the pump buy with min tokens out = what the
//                size buys with the curve at B x 1.135 (above it: 6042), the lane's tip
//   the wallets  THE SPLIT IS A SETTING (wf1_live::slices; the list holds up to 240 wallets, the preload decides): wf1_k tries per
//                armed token-slot carry the rank blocks 1-40, 41-80, 81-120, ...; wallets beyond k x 40 are NOT carried (said once
//                at the start). --presend-live-wf1-active-try on (hot key wf1_active_try; DEFAULT OFF: it adds nothing on paper)
//                sends one MORE try with the 40 most active wallets (k 2 + that try on 80 wallets = SPEC 9.4). The start
//                record, every arm, try and catch record name the split. Never a wallet that is the creator or holds >= T
//   the format   v1 transactions (SIMD-0385, SPEC 9.5: up to 40 watched accounts, 60 keys, ~2.2 KB; CU limit, priority fee and
//                loaded-data limit in the header) — or, with --presend-live-wf1-format legacy, the engine's usual v0 attempt
//                with at most 9 watched accounts per try (1,232 bytes). WHETHER OUR LANES CARRY v1 IS UNTESTED: the lane probe
//                below is the test
//   the size     wf1_size (1.0 SOL; never above --max-sol)
//   the exit     THE PAPER'S: sell everything 2 slots after the fill slot (Params.hold = 2; hot key wf1_exit_slots): the slot timer
//                with its wall-clock backstop; no TP, no SL, no price exit; the plain sell round, its retries, UNSOLD / orphan
//                handling and the run's end check are the engine's own
//   the list     re-read DURING the run when its file changes (ps56 wf1_reload_check: accepted only when it passes the acceptance
//                line and is newer; the old list stays otherwise). LIVE arming stops ("wf1_list_old") when the list in use
//                was built more than 30 hours ago; a reload renews it
//   one position per token across ALL kinds: a window, position, open account or try in flight of any other kind keeps the
//                token; a T2 / wide trigger, a re-arm check or a PD7 arm ends an armed WF1 window ("superseded")
//
// WF1 NEVER STARVES THE OTHER KINDS and never changes their send paths: its due tries go LAST in a sender pass; a try needs
// room ABOVE half of its lane's and the global bucket and a token of its own tries-per-second cap; its positions do not set
// the one-position pause; its fills do not count to --presend-live-max-fills; its failed-try fees are in its own budget;
// nothing of it enters FP-NOBOT's / skip2's history, the ledgers, the fee arms, the fee tier or the T2 annotations; its tries
// carry no Lighthouse / snipe-guard instruction, no curve band, no holder floors. The kill switch, the profit lock and the
// breaker see its results as any kind's. The run's pause window stops its arming as every kind's.
//
// FLAGS (all need --presend-live-wf1-live-allow on; defaults = the first live step):
//   --presend-live-wf1-guard-program PUBKEY   --presend-live-wf1-format v1|legacy
//   --presend-live-wf1-size-sol 1.0 (0.05..1.0)   -k 3   -exit-slots 2   -deadline-slots 1
//   --presend-live-wf1-max-windows 5   -max-positions 1   -max-per-sec 30
//   --presend-live-wf1-max-fills 50   -fee-budget-sol 0.5   -loss-cap-sol 1.0   -max-tries 450000   -minutes 0 (none)
//   --presend-live-wf1-cu-limit / -cu-price-micro / -tip-lamports / -lanes a,b / -sell-cu-price-micro   (default: the run's)
//   --presend-live-wf1-lane-probe N --presend-live-wf1-lane-probe-confirm fees-only        THE LANE PROBE (below)
// HOT KEYS (the ledger control file; every change = a presend_live_ledger_mode record + a line; a bad value is refused and
// the old one stays): "wf1": off | log | live (absent = log); "wf1_size", "wf1_k", "wf1_exit_slots", "wf1_max_windows",
//   "wf1_max_positions", "wf1_tps", "wf1_max_fills", "wf1_fee_budget", "wf1_loss_cap", "wf1_minutes", "wf1_max_tries",
//   "wf1_deadline_slots" (absent = the start flag's value)
// BUDGETS (max fills, failed-try fees, realized loss, tries sent, optional minutes): reached -> WF1 goes back to LOG by itself
// (presend_live_wf1_budget + presend_live_ledger_mode records, a line, an alert); open positions finish their exit. It stays
// at log until the key is written "log" (or "off") and then "live" again, after RAISING that budget's key.
//
// RECORDS (kind "wf1"): presend_live_wf1_live_start, presend_live_wf1_arm, presend_attempt / presend_attempt_land (each with
// "wf1": the armed slot, B, T, the slice), presend_live_disarm, presend_live_fill, presend_live_exit, presend_live_sell_land,
// presend_live_close, presend_live_realized, presend_live_wf1_catch (ONE PER TRIGGER on an armed token seen while live: was
// it inside the band at +15 / +30, was our window armed and sending in that slot, did we fill, the paper's result next to
// it), presend_live_wf1_budget, run_end "wf1_live". The paper records of ps56 keep running in every mode.
// THE CATCH RATE (SPEC 9.7) = fills on in-band +30 triggers / in-band +30 triggers on armed tokens while live; the status line
// and run_end carry it next to the paper's break-even for the size, tries and failed-try fee in use.
//
// THE HARD SAFETIES (11-24, after the r108 probe: 20 of 20 tries landed, the engine saw none, because that probe named no account
// the engine's feeds subscribe to): (1) "live" is REFUSED unless a lane probe of THIS run ended with a try the ENGINE saw land; WF1
// uses only the lanes it saw landing; a probe try the engine did not see is looked up on chain (RPC) and reported as "on chain
// but not seen". (2) Watchdogs take WF1 back to LOG: 12 acked tries in a row never seen (tries_unseen); an ended window whose
// token-account check is not back in 120 s (window_unverified); a balance in our account no seen fill explains (unseen_fill; the
// engine's orphan handling sells it). (3) The engine's confirmed read of our token account runs after EVERY window with a try sent.
//
// THE LANE PROBE (built, NOT run by any default): --presend-live-wf1-lane-probe N (1..20) with the second flag
// --presend-live-wf1-lane-probe-confirm fees-only sends, once the run is up, N transactions through EACH pre-send lane, 1.5 s
// apart, in the try's format and size class: our guard with 40 accounts that do not exist, T = u64::MAX and last valid slot 0
// (it can only fail, with error 1) and the lane's tip transfer (reverted). There is NO buy instruction in a probe: nothing can
// fill. Cost = the fee of each landed one (5,000 lamports + the priority fee). Records presend_live_wf1_lane_probe (one per
// try: ack, landed / unseen, the error class) and presend_live_wf1_lane_probe_done (per lane). It needs the interlock and the
// guard program; without both flags no probe exists.
// =====================================================================================================================
use super::*;
use super::ps55_mh1::{bucket, reserve, Kv, M3};
use arbx::wf1 as w1;
use arbx::wf1_live as wl;

pub const KEY: &str = "wf1";
/// the hot keys beside the mode, in the order of `Vals::get`
pub const NK: usize = 14;
pub const KEYS: [&str; NK] = ["wf1_size", "wf1_k", "wf1_exit_slots", "wf1_max_windows", "wf1_max_positions", "wf1_tps", "wf1_max_fills", "wf1_fee_budget", "wf1_loss_cap", "wf1_minutes", "wf1_max_tries", "wf1_deadline_slots", "wf1_active_try", "wf1_loaded_data_limit"];
pub const SIZE_MIN: u64 = 50_000_000;
pub const SIZE_MAX: u64 = 1_000_000_000;
/// live window stories kept
const IDS: usize = 8192;
/// armed (token, slot) stories kept for the catch records (a trigger's record comes 3 slots after it)
const SLOT_KEEP: u64 = 64;
/// a probe try not seen landed after this is "unseen" (its blockhash is long gone)
const PROBE_UNSEEN: Duration = Duration::from_secs(45);
/// ... and the chain's answer about it is waited for this long
const PROBE_RPC_WAIT: Duration = Duration::from_secs(30);
const PROBE_GAP: Duration = Duration::from_millis(1_500);

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Vals { pub size: u64, pub k: u64, pub exit_slots: u64, pub max_windows: u64, pub max_positions: u64, pub tps: u64, pub max_fills: u64, pub fee_budget: u64, pub loss_cap: u64, pub minutes: u64, pub max_tries: u64, pub dl: u64,
    /// 1 = one MORE try per armed token-slot with the 40 most active wallets (off by default: it adds nothing on paper)
    pub active: u64,
    /// the loaded-accounts data limit every WF1 try AND probe carries (bytes; 0 = the run's --loaded-data-limit, else 16 MiB)
    pub loaded: u64 }
impl Vals {
    /// the first live step's values (SPEC 9.7: 1.0 SOL, 3 tries per armed token-slot, the paper's 2-slot exit)
    pub const FIRST: Vals = Vals { size: 1_000_000_000, k: 3, exit_slots: 2, max_windows: 5, max_positions: 1, tps: 30, max_fills: 50, fee_budget: 500_000_000, loss_cap: 1_000_000_000, minutes: 0, max_tries: 450_000, dl: 1, active: 0, loaded: 0 };
    pub fn get(&self, i: usize) -> u64 { [self.size, self.k, self.exit_slots, self.max_windows, self.max_positions, self.tps, self.max_fills, self.fee_budget, self.loss_cap, self.minutes, self.max_tries, self.dl, self.active, self.loaded][i] }
    fn set(&mut self, i: usize, v: u64) { *[&mut self.size, &mut self.k, &mut self.exit_slots, &mut self.max_windows, &mut self.max_positions, &mut self.tps, &mut self.max_fills, &mut self.fee_budget, &mut self.loss_cap, &mut self.minutes, &mut self.max_tries, &mut self.dl, &mut self.active, &mut self.loaded][i] = v; }
    pub fn show(i: usize, v: u64) -> serde_json::Value { if sol_key(i) { serde_json::json!(v as f64 / 1e9) } else if i == 12 { (if v == 1 { "on" } else { "off" }).into() } else { v.into() } }
    /// the limit a try / probe carries now: the key's value, else the run's --loaded-data-limit, else 16 MiB
    pub fn loaded_eff(&self) -> u32 { if self.loaded > 0 { self.loaded as u32 } else { speed16::loaded_limit().unwrap_or(wl::V1_LOADED_DEFAULT) } }
    /// ... for a legacy try (None: no limit instruction = the 64 MiB default, as dip61's tries)
    pub fn loaded_legacy(&self) -> Option<u32> { if self.loaded > 0 { Some(self.loaded as u32) } else { speed16::loaded_limit() } }
    pub fn json(&self) -> serde_json::Value { serde_json::Value::Object(KEYS.iter().enumerate().map(|(i, k)| (k.to_string(), Vals::show(i, self.get(i)))).collect()) }
}
fn sol_key(i: usize) -> bool { matches!(i, 0 | 7 | 8) }

/// one key's value against its range (`cap` = --max-sol when the run sends, `gcap` = --presend-live-max-per-sec): Ok(internal units)
pub fn check_val(i: usize, x: &serde_json::Value, cap: u64, gcap: u64) -> std::result::Result<u64, String> {
    let k = KEYS[i];
    if sol_key(i) {
        let f = x.as_f64().filter(|f| f.is_finite()).ok_or_else(|| format!("\"{k}\": {x} (a number, SOL)"))?;
        let l = (f * 1e9).round();
        let (lo, hi) = if i == 0 { (SIZE_MIN as f64, SIZE_MAX.min(cap.max(SIZE_MIN)) as f64) } else { (1_000_000.0, 20e9) };
        if !(l >= lo && l <= hi) { return Err(format!("\"{k}\": {x} (SOL, {} .. {})", lo / 1e9, hi / 1e9)); }
        return Ok(l as u64);
    }
    if i == 13 {
        return x.as_u64().filter(|n| *n == 0 || (wl::LOADED_MIN as u64..=wl::LOADED_MAX as u64).contains(n))
            .ok_or_else(|| format!("\"{k}\": {x} (bytes {}..{}, or 0 = the run's): pump's programdata alone is ~10.5 MB, a smaller limit fails every try", wl::LOADED_MIN, wl::LOADED_MAX));
    }
    if i == 12 { return match x.as_str() { Some("on") => Ok(1), Some("off") => Ok(0), _ => Err(format!("\"{k}\": {x} (\"on\" | \"off\")")) }; }
    let (lo, hi) = match i { 1 => (1, 12), 2 => (1, 40), 3 => (1, w1::Params::V1.max_armed as u64), 4 => (1, 5), 5 => (1, gcap.max(1)), 6 => (1, 100_000), 9 => (0, 10_080), 10 => (1, 2_000_000), _ => (0, 3) };
    x.as_u64().filter(|n| (lo..=hi).contains(n)).ok_or_else(|| format!("\"{k}\": {x} (an integer {lo}..{hi})"))
}

#[derive(Clone, Debug, PartialEq)]
pub struct LiveCfg {
    /// the interlock (--presend-live-wf1-live-allow on): without it nothing of this file runs
    pub allow: bool,
    pub v: Vals,
    /// OUR guard program (None: "live" is refused)
    pub guard: Option<Pk>,
    /// the legacy fallback (v0 attempt, at most 9 watched accounts per try) instead of the v1 format
    pub legacy: bool,
    pub cu_limit: Option<u32>, pub cu_price: Option<u64>, pub tip: Option<u64>,
    pub lanes: Option<Vec<String>>,
    pub sell_cu_price: Option<u64>,
    /// the lane probe: tries per lane (0 = no probe exists)
    pub probe: u64,
    pub cap: u64, pub gcap: u64,
}

impl LiveCfg {
    pub fn off() -> LiveCfg { LiveCfg { allow: false, v: Vals::FIRST, guard: None, legacy: false, cu_limit: None, cu_price: None, tip: None, lanes: None, sell_cu_price: None, probe: 0, cap: 0, gcap: 0 } }
    /// watched accounts per try in this format
    pub fn per(&self) -> usize { if self.legacy { wl::PER_LEGACY } else { wl::PER_V1 } }
    /// the tries per armed token-slot the paper's bill counts: the start's k rank blocks + the active try (the list's size is not
    /// known yet: a block past its end sends nothing live, so a short list makes the paper's bill an upper bound)
    pub fn paper_tries(&self) -> u64 { self.v.k + self.v.active }

    /// `flags` = pslive's D62FLAGS. `wf1_on` = --presend-live-wf1 on, `cap` = --max-sol, `live` = the run sends, `gcap` = --presend-live-max-per-sec
    pub fn from_argv(argv: &[String], flags: &[&str; 24], wf1_on: bool, cap: u64, live: bool, gcap: u64) -> Result<LiveCfg> {
        let has = |f: &str| argv.iter().skip(1).any(|x| x == f);
        let arg = |f: &str| argv.iter().position(|x| x == f).and_then(|i| argv.get(i + 1)).cloned();
        for f in flags.iter() { if has(f) && arg(f).is_none_or(|v| v.starts_with("--")) { bail!("{f} needs a value"); } }
        let [f_allow, f_guard, f_size, f_k, f_exit, f_win, f_pos, f_tps, f_fills, f_fee, f_loss, f_min, f_tries, f_dl, f_fmt, f_cul, f_cup, f_tip, f_lanes, f_scup, f_probe, f_pyes, f_act, f_ld] = *flags;
        let allow = match arg(f_allow).as_deref() { None | Some("off") => false, Some("on") => true, Some(x) => bail!("{f_allow} {x}: on | off") };
        if !allow {
            if let Some(f) = flags[1..].iter().find(|f| has(f)) { bail!("{f} needs {f_allow} on"); }
            return Ok(LiveCfg::off());
        }
        if !wf1_on { bail!("{f_allow} on needs --presend-live-wf1 on"); }
        let guard = match arg(f_guard).or_else(|| ps84_guardcfg::override_pk().map(|g| w1::b58(&g))) { None => None, Some(s) => Some(w1::pk(&s).filter(|k| w1::b58(k) == s).with_context(|| format!("{f_guard} {s}: not a public key"))?) };
        if let Some(g) = guard { if g == [0u8; 32] || g == *arbx::snipe::PUMP || g == *arbx::pda::TOKEN_2022 || g == *arbx::pda::TOKEN_PROGRAM { bail!("{f_guard}: that is not a guard program"); } }
        let cap_l = if live { cap } else { SIZE_MAX };
        let mut v = Vals::FIRST;
        v.tps = v.tps.min(gcap.max(1));
        for (i, f) in [f_size, f_k, f_exit, f_win, f_pos, f_tps, f_fills, f_fee, f_loss, f_min, f_tries, f_dl].iter().enumerate() {
            let Some(s) = arg(f) else { continue };
            let x: serde_json::Value = serde_json::from_str(&s).map_err(|_| anyhow::anyhow!("{f} {s}: not a number"))?;
            v.set(i, check_val(i, &x, cap_l, gcap).map_err(|e| anyhow::anyhow!("{f} {s}: refused ({e})"))?);
        }
        if let Some(sx) = arg(f_ld) {
            let n: u64 = sx.parse().map_err(|_| anyhow::anyhow!("{f_ld} {sx}: an integer (bytes)"))?;
            v.loaded = check_val(13, &serde_json::json!(n), cap_l, gcap).map_err(|e| anyhow::anyhow!("{f_ld} {sx}: refused ({e})"))?;
        }
        v.active = match arg(f_act).as_deref() { None | Some("off") => 0, Some("on") => 1, Some(x) => bail!("{f_act} {x}: on | off") };
        // the default size is the SPEC's 1.0 SOL: a run whose per-buy cap is lower must name a size (never a silent smaller one)
        if live && v.size > cap { bail!("REFUSED: WF1 size {:.3} SOL exceeds --max-sol {:.3} (the per-buy cap): raise the cap or give {f_size}", v.size as f64 / 1e9, cap as f64 / 1e9); }
        let legacy = match arg(f_fmt).as_deref() { None | Some("v1") => false, Some("legacy") => true, Some(x) => bail!("{f_fmt} {x}: v1 | legacy") };
        let num = |f: &str, lo: u64, hi: u64| -> Result<Option<u64>> { match arg(f) { None => Ok(None), Some(s) => Ok(Some(s.parse::<u64>().ok().filter(|n| (lo..=hi).contains(n)).with_context(|| format!("{f} {s}: an integer {lo}..{hi}"))?)) } };
        // MEASURED 11-24 (sg_ops sim-wf1, mainnet): a FILLING v1 try (guard + our token account + WSOL account + v3 buy + tip) used
        // 93,012 CU; failing in the buy 76,681. Below 95,000 a fill could run out of CU
        let cu_limit = num(f_cul, 95_000, 400_000)?.map(|n| n as u32);
        let cu_price = num(f_cup, 0, 3_000_000)?;
        let sell_cu_price = num(f_scup, 0, 10_000_000)?;
        let tip = num(f_tip, 1_000, 5_000_000)?;
        let lanes = match arg(f_lanes) { None => None, Some(s) => { let l: Vec<String> = s.split([',', '+']).map(str::trim).filter(|x| !x.is_empty()).map(String::from).collect(); if l.is_empty() { bail!("{f_lanes} needs a lane name"); } Some(l) } };
        let probe = num(f_probe, 1, 20)?.unwrap_or(0);
        match (probe > 0, arg(f_pyes).as_deref()) {
            (false, None) => {}
            (false, Some(_)) => bail!("{f_pyes} needs {f_probe} N"),
            (true, Some("fees-only")) => { if guard.is_none() { bail!("{f_probe} needs {f_guard} (the deployed guard program)"); } }
            (true, _) => bail!("{f_probe} sends real (failing) transactions and costs their fees: add {f_pyes} fees-only to confirm"),
        }
        Ok(LiveCfg { allow, v, guard, legacy, cu_limit, cu_price, tip, lanes, sell_cu_price, probe, cap: cap_l, gcap })
    }

    pub fn check_routes(&self, lanes: &[(String, Option<u64>)]) -> Result<()> {
        if !self.allow { return Ok(()); }
        if let Some(ls) = &self.lanes { for l in ls { if !lanes.iter().any(|x| x.0 == *l) { bail!("--presend-live-wf1-lanes: {l} is not a lane of --presend-live-routes"); } } }
        if let Some(t) = self.tip {
            for (name, min) in lanes.iter().filter(|x| self.lanes.as_ref().is_none_or(|ls| ls.contains(&x.0))) {
                if let Some(m) = min { if t < *m { bail!("--presend-live-wf1-tip-lamports {t}: below lane {name}'s minimum tip {m} (name the lanes WF1 may use with --presend-live-wf1-lanes)"); } }
            }
        }
        Ok(())
    }

    pub fn json(&self) -> serde_json::Value {
        serde_json::json!({"allow": self.allow, "start": self.v.json(), "guard_program": self.guard.map(|g| b58(&g)), "format": if self.legacy { "legacy" } else { "v1" }, "per_try": self.per(), "cu_limit": self.cu_limit,
            "cu_price": self.cu_price, "tip": self.tip, "lanes": self.lanes, "sell_cu_price": self.sell_cu_price, "lane_probe": self.probe})
    }
}

#[derive(Debug, PartialEq)]
pub struct Ctl { pub mode: Kv<M3>, pub kv: [Kv<u64>; NK], pub errs: Vec<(&'static str, String)> }

/// the control file's WF1 keys with the interlock on (pure: unit-tested). Err: not a JSON object (nothing changes)
pub fn ctl_parse(b: &[u8], cap: u64, gcap: u64) -> std::result::Result<Ctl, String> {
    let v: serde_json::Value = serde_json::from_slice(b).map_err(|e| format!("bad JSON: {e}"))?;
    let o = v.as_object().ok_or("not an object")?;
    let mut c = Ctl { mode: Kv::Absent, kv: [Kv::Absent; NK], errs: Vec::new() };
    match o.get(KEY) {
        None | Some(serde_json::Value::Null) => {}
        Some(x) => match x.as_str().and_then(M3::parse) { Some(m) => c.mode = Kv::Val(m), None => { c.mode = Kv::Bad; c.errs.push((KEY, format!("\"{KEY}\": {x} (off | log | live)"))); } },
    }
    for (i, k) in KEYS.iter().enumerate() {
        match o.get(*k) {
            None | Some(serde_json::Value::Null) => {}
            Some(x) => match check_val(i, x, cap, gcap) { Ok(n) => c.kv[i] = Kv::Val(n), Err(e) => { c.kv[i] = Kv::Bad; c.errs.push((k, e)); } },
        }
    }
    Ok(c)
}

// ---------------------------------------------------------------------------------------------------------------- the sender's side

/// what the sender and the main loop share for WF1 (the sender only reads / counts)
pub struct Wf1Sh {
    pub live: AtomicBool,
    pub open_pos: AtomicU64, pub max_pos: AtomicU64,
    /// the tries budget: no try once `sent` reached it
    pub max_tries: AtomicU64,
    pub tps: Mutex<send::TokenBucket>,
    pub sent: AtomicU64, pub dry: AtomicU64,
    pub skips: Mutex<FxHashMap<&'static str, u64>>,
    pub cu_limit: Option<u32>, pub cu_price: Option<u64>, pub tip: Option<u64>, pub lanes: Option<Vec<String>>,
    /// THE LANES THE ENGINE ITSELF SAW A PROBE TRY LAND ON in this run (None: no lane probe has ended: no lane may be used)
    pub seen: Mutex<Option<FxHashSet<String>>>,
}
impl Wf1Sh {
    pub fn new(c: &LiveCfg) -> Wf1Sh {
        Wf1Sh { live: AtomicBool::new(false), open_pos: AtomicU64::new(0), max_pos: AtomicU64::new(c.v.max_positions), max_tries: AtomicU64::new(c.v.max_tries), tps: Mutex::new(bucket(c.v.tps)), sent: AtomicU64::new(0),
            dry: AtomicU64::new(0), skips: Mutex::new(FxHashMap::default()), cu_limit: c.cu_limit, cu_price: c.cu_price, tip: c.tip, lanes: c.lanes.clone(), seen: Mutex::new(None) }
    }
    pub fn skip(&self, why: &'static str) { *self.skips.lock().unwrap().entry(why).or_default() += 1; }
    /// a lane WF1 may use: one of its own lanes (when named) AND one the engine saw a probe try land on in this run
    pub fn lane_ok(&self, name: &str) -> bool { self.lanes.as_ref().is_none_or(|l| l.iter().any(|x| x == name)) && self.seen.lock().unwrap().as_ref().is_some_and(|s| s.contains(name)) }
    /// the probe's own lanes: WF1's named lanes (the probe is what fills `seen`)
    pub fn lane_named(&self, name: &str) -> bool { self.lanes.as_ref().is_none_or(|l| l.iter().any(|x| x == name)) }
    pub fn seen_lanes(&self) -> Option<Vec<String>> { self.seen.lock().unwrap().as_ref().map(|s| { let mut v: Vec<String> = s.iter().cloned().collect(); v.sort(); v }) }
    /// tests: as if a lane probe had ended with landings seen on `lanes`
    #[cfg(test)]
    pub fn test_seen(&self, lanes: &[&str]) { *self.seen.lock().unwrap() = Some(lanes.iter().map(|s| s.to_string()).collect()); }
    /// a try's (CU limit, CU price, tip): WF1's own values over the run's pre-send recipe (the lane's tip account always)
    pub fn fee(&self, cu_limit: u32, cu_price: u64, run_tip: Option<u64>, path_tip: Option<(Pk, u64)>) -> (u32, u64, Option<(Pk, u64)>) {
        (self.cu_limit.unwrap_or(cu_limit), self.cu_price.unwrap_or(cu_price), path_tip.map(|(a, l)| (a, self.tip.unwrap_or(run_tip.unwrap_or(l)))))
    }
}

/// a live WF1 window as the SENDER sees it (in its SWin; kept by the main loop under the windows' lock)
#[derive(Clone)]
pub struct Wf1W {
    /// the armed slot (tries only while the sender's slot clock is in it)
    pub slot: u64,
    /// the pool at the slot's start (virtual SOL = the rule's reference, virtual tokens), the fee rate
    pub rf: (u64, u64), pub fr: f64,
    pub size: u64,
    /// the guard's values: B (lamports), T (raw tokens), the last valid slot = armed slot + dl
    pub b: u64, pub t: u64, pub dl: u64,
    /// the band's cap (B x cap = the buy's limit)
    pub cap: f64,
    /// the window's try counter when this slot's plan arrived (try i of the slot = n - 1 - n0)
    pub n0: u32,
    /// the mint's watched token accounts in rank order; this slot's slices (rank indices) per try
    pub atas: Arc<Vec<Pk>>, pub slices: Arc<Vec<Vec<u8>>>,
    pub legacy: bool, pub guard: Pk,
    /// the loaded-accounts data limit (v1: always written; legacy: None = no instruction)
    pub loaded: Option<u32>,
    /// the last slice is the active-first try
    pub active: bool,
    pub sh: Arc<Wf1Sh>,
}

/// THE SENDER'S DECISION for a due WF1 try `n` (the window's counter) at the sender's slot `slot` (pure but for the shared loads):
/// Ok((spend, min tokens out, the limit price, the limit state's virtual SOL, the slice's index)); Err = not sent, why
pub fn att_plan(w: &Wf1W, slot: u64, n: u32, now: u64) -> std::result::Result<(u64, u64, f64, u64, usize), &'static str> {
    if !w.sh.live.load(Ordering::Relaxed) { return Err("wf1_not_live"); }
    if slot != w.slot { return Err("window_over"); }
    if w.sh.open_pos.load(Ordering::Relaxed) >= w.sh.max_pos.load(Ordering::Relaxed) { return Err("wf1_cap_positions"); }
    if w.sh.sent.load(Ordering::Relaxed) >= w.sh.max_tries.load(Ordering::Relaxed) { return Err("wf1_cap_tries"); }
    if w.slices.is_empty() { return Err("wf1_no_wallets"); }
    let i = n.saturating_sub(1).saturating_sub(w.n0) as usize;
    // one pass over the slices per armed slot: a try beyond them is not built (the pace gives k per slot)
    if i >= w.slices.len() { return Err("wf1_slot_done"); }
    let Some((min_out, lim, vl)) = wl::min_out(w.rf.0, w.rf.1, w.b, w.cap, w.size, w.fr) else { return Err("untradeable") };
    if !w.sh.tps.lock().unwrap().peek(now) { return Err("wf1_cap_tps"); }
    Ok((w.size, min_out, lim, vl, i))
}

/// the watched accounts of slice `i`
pub fn watched(w: &Wf1W, i: usize) -> Vec<Pk> { w.slices.get(i).map_or(Vec::new(), |s| s.iter().filter_map(|r| w.atas.get(*r as usize).copied()).collect()) }

/// THE TRY'S BYTES (signed): the guard first, then the creation / WSOL creation / buy / tip. v1: `wl::try_ixs_v1` + compile_v1 (CU
/// limit, total priority fee and loaded-data limit in the header). Legacy: the engine's usual attempt (compute-budget x 2, the
/// guard at index 2, the loaded-data limit instruction last when the run has one) as a v0 message. -> (raw, roles, the signature)
#[allow(clippy::too_many_arguments)]
pub fn build_try(w: &Wf1W, user: Pk, key: &SigningKey, launch: &Launch, slice: usize, spend: u64, min_out: u64, cu_limit: u32, cu_price: u64, tip: Option<(Pk, u64)>, bh: [u8; 32], loaded: Option<u32>)
    -> std::result::Result<(Vec<u8>, pl::Roles, [u8; 64]), String> {
    let ws = watched(w, slice);
    let own = arbx::pda::ata(&user, &launch.mint, &arbx::pda::TOKEN_2022);
    let g = wl::guard_ix(w.guard, w.slot + w.dl, w.t, w.b, &ws, Some(own), Some(launch.bonding_curve)).ok_or_else(|| format!("{} watched accounts", ws.len()))?;
    let mut sig = [0u8; 64];
    if w.legacy {
        let (mut ixs, roles) = pl::attempt_ixs(user, launch, spend, min_out, cu_limit, cu_price, g, tip);
        speed16::add_ll(&mut ixs, loaded);
        let raw = build::sign(&build::compile_v0(user, &ixs, bh, &[], &[])?, key);
        if raw.len() > 1232 { return Err(format!("{} bytes (legacy)", raw.len())); }
        sig.copy_from_slice(&raw[1..65]);
        Ok((raw, roles, sig))
    } else {
        let (ixs, roles) = wl::try_ixs_v1(user, launch, spend, min_out, g, tip);
        let m = build::compile_v1(user, &ixs, bh, cu_limit, build::v1_priority_fee(cu_limit, cu_price), loaded.unwrap_or(wl::V1_LOADED_DEFAULT))?;
        let raw = build::sign_v1(&m, key);
        sig.copy_from_slice(&raw[raw.len() - 64..]);
        Ok((raw, roles, sig))
    }
}

/// what a failed WF1 try costs when the feed does not show its fee: 5,000 + the priority fee (v1: the header's lamport total;
/// legacy: CU limit x CU price)
pub fn fail_fee(legacy: bool, cu_limit: u32, cu_price: u64) -> u64 { if legacy { psfeeab::fail_fee(cu_limit, cu_price) } else { 5_000 + build::v1_priority_fee(cu_limit, cu_price) } }

/// THE RATE RULE of a WF1 try (as MH1's / BT's): room ABOVE the reserve (half the burst) in its lane's bucket and in the global one
pub fn rate_ok(global: &send::TokenBucket, lane: &send::TokenBucket, now: u64) -> std::result::Result<(), &'static str> {
    if !lane.peek_n(now, 1 + reserve(lane.burst())) { return Err("wf1_reserve_lane"); }
    if !global.peek_n(now, 1 + reserve(global.burst())) { return Err("wf1_reserve_global"); }
    Ok(())
}
pub fn pick(n: usize, ri0: usize, mut take: impl FnMut(usize) -> std::result::Result<(), &'static str>) -> std::result::Result<usize, &'static str> {
    let mut last = "no_route";
    for k in 0..n {
        let j = (ri0 + k) % n;
        match take(j) { Ok(()) => return Ok(j), Err(e) if e == "rate_global" || e == "wf1_reserve_global" => return Err(e), Err(e) => last = e }
    }
    Err(last)
}

// ---------------------------------------------------------------------------------------------------------------- the wf1 thread's side

/// the wf1 thread -> the main loop
pub enum Up {
    /// a token armed for a slot (sent only while live)
    Plan(Box<Plan>),
    /// a counted trigger on an armed token whose paper is done (sent whenever the interlock is on)
    Trig(Box<TrigLite>),
}
#[derive(Clone, Debug)]
pub struct Plan { pub lp: w1::LivePlan, pub atas: Arc<Vec<Pk>>, pub order: Arc<Vec<u8>> }
/// a trigger record's part the catch rate needs: per row (+5, +15, +30, +60, next) inside the band and the paper at 0.5 SOL
#[derive(Clone, Debug)]
pub struct TrigLite { pub slot: u64, pub idx: u32, pub mint: Pk, pub wallet: Pk, pub rank: u32, pub rows: [(bool, i64); w1::NR], pub open_pos: bool, pub pos_active: u32, pub other: Option<&'static str>, pub ata_ok: Option<u8> }

/// what the wf1 thread holds of the live side (None in ps56's Work without the interlock)
pub struct Link {
    /// plans are wanted (the mode is live)
    pub on: Arc<AtomicBool>,
    pub up: crossbeam_channel::Sender<Up>,
    /// the list in rank order; per armed mint its watched accounts (derived once, on this thread)
    pub list: Vec<Pk>,
    cache: FxHashMap<Pk, Arc<Vec<Pk>>>,
    buf: Vec<w1::LivePlan>,
}
impl Link {
    pub fn new(on: Arc<AtomicBool>, up: crossbeam_channel::Sender<Up>, list: &[Pk]) -> Link { Link { on, up, list: list.iter().take(w1::LIVE_MAX_LIST).copied().collect(), cache: FxHashMap::default(), buf: Vec::new() } }
    /// the slot clock moved to `slot` (after core.clock): the armed tokens' plans, while live
    pub fn clock(&mut self, core: &w1::Core, slot: u64) {
        if !self.on.load(Ordering::Relaxed) { return; }
        let mut buf = std::mem::take(&mut self.buf);
        core.live_plans(slot, &mut buf);
        if !buf.is_empty() {
            let order = Arc::new(core.active_order(slot));
            if self.cache.len() > 4_096 { self.cache.clear(); }
            for lp in buf.iter() {
                let list = &self.list;
                // SPEC 9.3: the associated token account of (wallet, Token-2022, mint)
                let atas = self.cache.entry(lp.mint).or_insert_with(|| Arc::new(list.iter().map(|w| arbx::pda::ata(w, &lp.mint, &arbx::pda::TOKEN_2022)).collect())).clone();
                let _ = self.up.send(Up::Plan(Box::new(Plan { lp: *lp, atas, order: order.clone() })));
            }
        }
        self.buf = buf;
    }
    /// a trigger record leaves the core: the counted ones on armed tokens go to the main loop
    /// a reloaded list: the watched accounts are derived again per mint
    pub fn set_list(&mut self, list: &[Pk]) { self.list = list.iter().take(w1::LIVE_MAX_LIST).copied().collect(); self.cache.clear(); }
    pub fn trig(&self, r: &w1::TrigRec) {
        if r.armed != 1 || r.capped != 0 { return; }
        let Some(rows) = r.rows.as_ref() else { return };
        let mut x = [(false, 0i64); w1::NR];
        for (i, row) in rows.iter().enumerate() { x[i] = (row.fillable == 1, row.paper_05.unwrap_or(0)); }
        let _ = self.up.send(Up::Trig(Box::new(TrigLite { slot: r.slot, idx: r.idx, mint: r.mint, wallet: r.wallet, rank: r.rank, rows: x, open_pos: r.open_pos == 1, pos_active: r.pos_active15, other: r.other_kind, ata_ok: r.ata_ok })));
    }
}

// ---------------------------------------------------------------------------------------------------------------- the main loop's side

/// an armed live window (the main loop's)
struct LiveW { mint: Pk, slot: u64 }

/// one armed (token, slot) of ours: what the catch record of a trigger in it says
#[derive(Clone, Default)]
struct SlotSt { w: u64, sent: u32, carried: w1::Mask, results: std::collections::BTreeMap<String, u32>, fill: Option<(u64, u32)> }

/// a live window's story
struct Story {
    mint: Pk, t_arm: u64, size: u64, k: u64, exit_slots: u64, slots: u32, first_slot: u64, last_slot: u64, sent: u32, results: std::collections::BTreeMap<String, u32>,
    end: Option<&'static str>, fill: Option<serde_json::Value>, fill_at: Option<(u64, u32, u64)>, exit: Option<serde_json::Value>, close: Option<serde_json::Value>, closed: Option<Instant>, realized: Option<i64>,
    /// the trigger our fill followed: (slot, idx, wallet, the paper's nearest row, its result at 0.5 SOL scaled to our size)
    trig: Option<(u64, u32, Pk, i32, i64)>,
    cmp_done: bool,
}

#[derive(Default)]
struct Stats {
    plans: u64, armed: u64, updates: u64, skips: FxHashMap<&'static str, u64>, ends: FxHashMap<&'static str, u64>,
    landed: std::collections::BTreeMap<String, u64>, per_path: std::collections::BTreeMap<String, [u64; 3]>,
    fills: u64, late_fills: u64, fee_failed: u64, fee_fills: u64, tips: u64, exits: FxHashMap<&'static str, u64>, closed: u64, unsold: u64,
    realized: i64, realized_n: u64, est: i64, wins: u64, trips: u64, ctl_changes: u64, ctl_errors: u64,
    /// THE CATCH RATE's counts (triggers on armed tokens whose slot was in a live stretch, no paper position open): all; inside the band
    /// at +15 / +30; of the +30 ones: our window was armed in that slot / its wallet was in a try we sent / we filled; fills on triggers
    /// outside the +30 band; fills with no trigger record
    trig: u64, in15: u64, in30: u64, cov30: u64, carried30: u64, filled30: u64, filled15: u64, filled_out: u64,
    /// LIVE vs PAPER on the same triggers: our realized on fills that followed a trigger, the paper's nearest row scaled to our size
    cmp_n: u64, cmp_live: i64, cmp_paper: i64,
}

type PSt = ([u8; 64], std::result::Result<Option<(u64, bool)>, String>);
/// one lane probe try
struct PTry { lane: String, j: u64, t_send: u64, at: Instant, slot: u64, bytes: usize, ack: Option<(Option<u16>, f64, String)>, done: bool,
    /// not seen by the feed in time: the chain was asked for its status (when)
    asked: Option<Instant> }
/// the lane probe's state (None: no probe was asked for)
pub struct Probe {
    pub n: u64,
    lanes: Vec<Arc<send::Path>>,
    next: (usize, u64), last: Option<Instant>,
    tries: FxHashMap<[u8; 64], PTry>,
    ack_tx: crossbeam_channel::Sender<([u8; 64], Option<u16>, f64, String)>, ack_rx: crossbeam_channel::Receiver<([u8; 64], Option<u16>, f64, String)>,
    /// per lane: sent, acked 2xx, refused (before or by the endpoint), LANDED AND SEEN BY THE ENGINE (failed at the guard as planned),
    /// seen with another result, unseen (by the engine), fees, ON CHAIN per RPC but NOT seen by the engine
    pub per: std::collections::BTreeMap<String, [u64; 8]>,
    /// the chain's answer about a try the engine did not see: (signature, Some((slot, landed ok)) | None = not on chain | Err)
    st_tx: crossbeam_channel::Sender<PSt>,
    st_rx: crossbeam_channel::Receiver<PSt>,
    pub finished: bool,
    /// the probe tries that landed with ANOTHER result than guard error 1: (lane, class, err) -> a STOP line each and at the end
    pub other: Vec<(String, &'static str, String)>,
    seed: u64,
}

/// the probe's WF1 LIVE state (None without the interlock flag)
pub struct Live {
    pub cfg: LiveCfg,
    pub v: Vals,
    pub live: bool,
    pub latch: Option<&'static str>,
    live_since: Option<Instant>,
    pub test_live_min: u64,
    pub sh: Arc<Wf1Sh>,
    /// the wf1 thread's "plans wanted" flag
    pub on: Arc<AtomicBool>,
    rx: crossbeam_channel::Receiver<Up>,
    wins: FxHashMap<u64, LiveW>, by_mint: FxHashMap<Pk, u64>,
    ids: FxHashMap<u64, Story>, ids_q: VecDeque<u64>,
    slots: FxHashMap<(Pk, u64), SlotSt>, slots_q: VecDeque<(u64, Pk)>,
    /// the slot stretches the mode was live in (from, to; to = u64::MAX while live)
    stretches: Vec<(u64, u64)>,
    /// the fee rate of the armed tokens' last trade
    fr: FxHashMap<Pk, f32>,
    rz_tx: crossbeam_channel::Sender<(u64, i64)>, rz_rx: crossbeam_channel::Receiver<(u64, i64)>,
    st: Stats,
    pub probe: Option<Probe>,
    /// WATCHDOGS: acked tries in a row the engine never saw; ended windows whose token-account check has not come back; a balance a
    /// check found that no seen fill explains (window, tokens)
    pub unseen_run: u64, pending: FxHashMap<u64, Instant>, unseen_fill: Option<(u64, u64)>,
    pub checks_ok: u64,
    /// tests: seconds added to the pending checks' age
    pub test_age_s: u64,
    handle: Option<tokio::runtime::Handle>,
    started: bool,
    /// the wallets on the list in use (set at the open)
    pub n_list: usize,
}

impl Live {
    /// -> the live state and the wf1 thread's ends (the "plans wanted" flag, the channel)
    pub fn new(cfg: &LiveCfg) -> (Live, Arc<AtomicBool>, crossbeam_channel::Sender<Up>) {
        let (tx, rx) = crossbeam_channel::unbounded::<Up>();
        let (rz_tx, rz_rx) = crossbeam_channel::unbounded();
        let on = Arc::new(AtomicBool::new(false));
        (Live { cfg: cfg.clone(), v: cfg.v, live: false, latch: None, live_since: None, test_live_min: 0, sh: Arc::new(Wf1Sh::new(cfg)), on: on.clone(), rx, wins: FxHashMap::default(), by_mint: FxHashMap::default(),
            ids: FxHashMap::default(), ids_q: VecDeque::new(), slots: FxHashMap::default(), slots_q: VecDeque::new(), stretches: Vec::new(), fr: FxHashMap::default(), rz_tx, rz_rx, st: Stats::default(), probe: None, unseen_run: 0, pending: FxHashMap::default(), unseen_fill: None, checks_ok: 0, test_age_s: 0,
            handle: tokio::runtime::Handle::try_current().ok(), started: false, n_list: 0 }, on, tx)
    }
    pub fn is_win(&self, w: u64) -> bool { self.ids.contains_key(&w) }
    /// tests: a lane probe try as sent on `lane` (the probe's state is made when there is none)
    #[cfg(test)]
    pub fn test_probe_try(&mut self, sig: [u8; 64], lane: &str) {
        if self.probe.is_none() {
            let (ack_tx, ack_rx) = crossbeam_channel::unbounded();
            let (st_tx, st_rx) = crossbeam_channel::unbounded();
            self.probe = Some(Probe { n: 1, lanes: Vec::new(), next: (0, 0), last: None, tries: FxHashMap::default(), ack_tx, ack_rx, per: Default::default(), st_tx, st_rx, finished: false, seed: 1, other: Vec::new() });
        }
        let p = self.probe.as_mut().unwrap();
        p.per.entry(lane.to_string()).or_default()[0] += 1;
        p.tries.insert(sig, PTry { lane: lane.to_string(), j: 1, t_send: 0, at: Instant::now(), slot: 1, bytes: 2_148, ack: Some((Some(200), 1.0, String::new())), done: false, asked: None });
    }
    /// tests: the probe tries still open are older by `secs`
    #[cfg(test)]
    pub fn test_probe_age(&mut self, secs: u64) { if let Some(p) = self.probe.as_mut() { for t in p.tries.values_mut() { t.at = Instant::now() - Duration::from_secs(secs); if let Some(a) = t.asked.as_mut() { *a = Instant::now() - Duration::from_secs(secs); } } } }
    /// tests: the realized task's end
    #[cfg(test)]
    pub fn rz_test(&self) -> crossbeam_channel::Sender<(u64, i64)> { self.rz_tx.clone() }
    pub fn mode(&self, m56: ps56_wf1::Mode) -> M3 { if self.live { M3::Live } else if m56 == ps56_wf1::Mode::Off { M3::Off } else { M3::Log } }
    pub fn armed_now(&self) -> usize { self.wins.len() }
    pub fn fills(&self) -> u64 { self.st.fills }
    pub fn fee_failed(&self) -> u64 { self.st.fee_failed }
    pub fn realized(&self) -> (i64, i64, u64) { (self.st.realized, self.st.est, self.st.realized_n) }
    pub fn trips(&self) -> u64 { self.st.trips }
    pub fn skips(&self) -> &FxHashMap<&'static str, u64> { &self.st.skips }
    pub fn ends(&self) -> &FxHashMap<&'static str, u64> { &self.st.ends }
    /// (triggers, inside +15, inside +30, covered +30, carried +30, filled +30)
    pub fn catch(&self) -> (u64, u64, u64, u64, u64, u64) { (self.st.trig, self.st.in15, self.st.in30, self.st.cov30, self.st.carried30, self.st.filled30) }
    fn in_live(&self, slot: u64) -> bool { self.stretches.iter().any(|(a, b)| slot >= *a && slot <= *b) }
    /// the failed try's fee with the values in force (`run` = the run's CU limit and price)
    pub fn fail_fee(&self, run: (u32, u64)) -> u64 { fail_fee(self.cfg.legacy, self.cfg.cu_limit.unwrap_or(run.0), self.cfg.cu_price.unwrap_or(run.1)) }
    /// the paper's break-even catch rate at +30 for the size, tries and failed-try fee in force
    pub fn break_even(&self, run: (u32, u64)) -> f64 { wl::break_even(self.v.size, self.split().0 as u64, self.fail_fee(run), true) }
    /// THE SPLIT IN FORCE: (tries per armed token-slot, listed wallets in a rank block, listed wallets NOT carried by any block)
    pub fn split(&self) -> (usize, usize, usize) { wl::split_of(self.n_list, self.v.k as usize, self.cfg.per(), self.v.active == 1) }
    pub fn split_json(&self) -> serde_json::Value { let (t, c, n) = self.split(); serde_json::json!({"k": self.v.k, "per": self.cfg.per(), "active_try": self.v.active == 1, "list": self.n_list, "tries": t, "carried": c, "not_carried": n}) }
    /// the budget reached now, if any
    pub fn budget_hit(&self) -> Option<(&'static str, String)> {
        let v = &self.v;
        // THE WATCHDOGS (11-24): the engine must SEE what its tries do
        if self.unseen_run >= UNSEEN_RUN_MAX { return Some(("tries_unseen", format!("{} acked WF1 tries in a row were never seen landing or failing: the engine may be blind to its own tries", self.unseen_run))); }
        if let Some(w) = self.pending.iter().find(|(_, t)| t.elapsed() + Duration::from_secs(self.test_age_s) >= WINDOW_CHECK_MAX).map(|(w, _)| *w) { return Some(("window_unverified", format!("window {w}: our token account was not confirmed empty {} s after the window ended", WINDOW_CHECK_MAX.as_secs()))); }
        if let Some((w, n)) = self.unseen_fill { return Some(("unseen_fill", format!("window {w}: {n} tokens in our account that no fill the engine saw explains (it is sold as an orphan)"))); }
        if self.st.fills >= v.max_fills { return Some(("max_fills", format!("{} fills >= {}", self.st.fills, v.max_fills))); }
        if self.st.fee_failed >= v.fee_budget { return Some(("fee_budget", format!("failed-try fees {:.6} SOL >= {:.6}", self.st.fee_failed as f64 / 1e9, v.fee_budget as f64 / 1e9))); }
        let loss = -(self.st.realized.min(self.st.est));
        if loss >= v.loss_cap as i64 { return Some(("loss_cap", format!("realized {:+.6} SOL (estimate {:+.6}) <= -{:.6}", self.st.realized as f64 / 1e9, self.st.est as f64 / 1e9, v.loss_cap as f64 / 1e9))); }
        let sent = self.sh.sent.load(Ordering::Relaxed);
        if sent >= v.max_tries { return Some(("max_tries", format!("{sent} tries sent >= {}", v.max_tries))); }
        if v.minutes > 0 { if let Some(t) = self.live_since { if t.elapsed().as_secs() / 60 + self.test_live_min >= v.minutes { return Some(("time_limit", format!("{} min live >= {}", t.elapsed().as_secs() / 60 + self.test_live_min, v.minutes))); } } }
        None
    }
}

fn sorted(m: &FxHashMap<&'static str, u64>) -> String {
    let mut v: Vec<(&&str, &u64)> = m.iter().collect();
    v.sort();
    v.iter().map(|(k, n)| format!("{k} {n}")).collect::<Vec<_>>().join(", ")
}
fn map_json(m: &FxHashMap<&'static str, u64>) -> serde_json::Value { serde_json::Value::Object(m.iter().map(|(k, v)| (k.to_string(), serde_json::json!(v))).collect()) }
fn pct(a: u64, b: u64) -> Option<f64> { (b > 0).then(|| (a as f64 / b as f64 * 1e4).round() / 1e2) }
fn pct_s(a: u64, b: u64) -> String { pct(a, b).map_or("n/a".to_string(), |p| format!("{p:.1}%")) }

/// the paper row a fill `pos` block positions behind its trigger is nearest to (the first row at least that far; same slot only),
/// else "next" (index NR - 1)
pub fn near_row(pos: Option<i64>) -> usize { match pos { Some(p) if p >= 0 => w1::ROWS.iter().position(|r| *r >= 0 && *r as i64 >= p).unwrap_or(w1::NR - 1), _ => w1::NR - 1 } }

impl PsLive {
    #[inline]
    fn wl(&self) -> Option<&Live> { self.wf1l.as_ref() }
    /// the interlock was given
    #[inline]
    pub(super) fn wf1l_on(&self) -> bool { self.wf1l.is_some() }
    /// window `w` is a live WF1 window (armed, ended, or its position open)
    #[inline]
    pub(super) fn wf1l_w(&self, w: u64) -> bool { self.wf1l.as_ref().is_some_and(|l| l.is_win(w)) }
    pub(super) fn wf1l_spend(&self, w: u64) -> Option<u64> { self.wl().and_then(|l| l.ids.get(&w)).map(|s| s.size) }
    /// a WF1 position's exit: (slot timer, no ms timer); its wall-clock backstop (ms)
    pub(super) fn wf1l_exit(&self, w: u64) -> Option<(u64, u64)> { self.wl().and_then(|l| l.ids.get(&w)).map(|s| (s.exit_slots, 0)) }
    pub(super) fn wf1l_wall(&self, w: u64) -> Option<u64> { self.wl().and_then(|l| l.ids.get(&w)).map(|s| ps43::st::wall_ms(s.exit_slots, self.d43.deadman_live)) }
    pub(super) fn wf1l_sell_x(&self) -> Option<SellX> { self.wl().and_then(|l| l.cfg.sell_cu_price).map(|p| SellX { keep: 0, cu_price: Some(p), lot: 0 }) }
    pub(super) fn wf1l_tag(&self, w: u64) -> Option<(&'static str, &'static str, serde_json::Value)> {
        let s = self.wl()?.ids.get(&w)?;
        Some((KEY, "wf1", serde_json::json!({"armed": [s.first_slot, s.last_slot], "slots": s.slots, "trig": s.trig.map(|t| serde_json::json!({"slot": t.0, "idx": t.1, "wallet": b58(&t.2)}))})))
    }
    pub(super) fn wf1l_rz(&self, w: u64) -> Option<crossbeam_channel::Sender<(u64, i64)>> { self.wl().filter(|l| l.is_win(w)).map(|l| l.rz_tx.clone()) }
    /// the last slot a try of live window `w` can land in (its armed slot + the deadline slots)
    pub(super) fn wf1l_hi(&self, w: u64) -> Option<u64> { let l = self.wl()?; l.wins.get(&w).map(|x| x.slot + l.v.dl) }
    pub(super) fn wf1l_fail_fee(&self) -> u64 { self.wl().map_or(0, |l| l.fail_fee((self.cfg.cu_limit, self.cfg.cu_price))) }

    /// the start: the record and the lines (nothing without the interlock)
    pub(super) fn wf1l_start(&mut self) {
        let fail = self.wf1l_fail_fee();
        let (run_cu, run_price, run_tip, dry) = (self.cfg.cu_limit, self.cfg.cu_price, self.cfg.tip, self.cfg.dry);
        let Some(l) = self.wf1l.as_mut() else { return };
        if l.started { return; }
        l.started = true;
        let p = w1::Params::V1;
        let be = l.break_even((run_cu, run_price));
        let r = serde_json::json!({"ev": "presend_live_wf1_live_start", "kind": "wf1", "cfg": l.cfg.json(), "mode": "log", "fail_fee": fail, "break_even_30": be, "split": l.split_json(), "paper": {"max_list": w1::LIVE_MAX_LIST, "tries": l.cfg.paper_tries()}, "run": {"cu_limit": run_cu, "cu_price": run_price, "tip": run_tip, "dry": dry}, "loaded_data_limit": l.v.loaded_eff(),
            "band_cap": p.cap, "rise": p.rise, "t_sol": p.t_sol, "t": arbx::feeds::clock::now_ns()});
        let line = format!("DIP62 WF1 LIVE is ALLOWED for this run (--presend-live-wf1-live-allow on) and STARTS AT LOG: write \"{KEY}\": \"live\" to the control file to send | guard program {} | format {} ({} watched accounts per try) | size {:.3} SOL, {} rank blocks per armed token-slot, last valid slot +{}, buy limit B x {}, exit {} slots after the fill (the paper's) | windows <= {}, positions <= {}, tries <= {}/s | budgets: {} fills, failed-try fees {:.3} SOL, loss {:.3} SOL, {} tries, {} | fees: CU limit {}, CU price {}, tip {}, lanes {} | failed try ~{fail} lamports | break-even catch rate at +30 [PAPER]: {:.0}%",
            l.cfg.guard.map_or("NONE (live is refused)".to_string(), |g| b58(&g)), if l.cfg.legacy { "LEGACY fallback" } else { "v1" }, l.cfg.per(), l.v.size as f64 / 1e9, l.v.k, l.v.dl, p.cap, l.v.exit_slots, l.v.max_windows, l.v.max_positions, l.v.tps,
            l.v.max_fills, l.v.fee_budget as f64 / 1e9, l.v.loss_cap as f64 / 1e9, l.v.max_tries, if l.v.minutes > 0 { format!("{} min", l.v.minutes) } else { "no time limit".into() },
            l.cfg.cu_limit.map_or(format!("{run_cu} (the run's)"), |x| x.to_string()), l.cfg.cu_price.map_or(format!("{run_price} (the run's)"), |x| x.to_string()), l.cfg.tip.map_or("the lane's (the run's)".to_string(), |x| format!("{x} lamports")),
            l.cfg.lanes.as_ref().map_or("all of the run's routes".to_string(), |x| x.join("+")), be * 100.0);
        let (sp_t, sp_c, sp_n) = l.split();
        let split = format!("DIP62 WF1 LIVE SPLIT: list {} wallets | {} rank block(s) of {} per try{} = {} tries per armed token-slot | carried {}{}", l.n_list, l.v.k, l.cfg.per(),
            if l.v.active == 1 { " + the active-first try" } else { " (no active-first try)" }, sp_t, sp_c,
            if sp_n > 0 { format!(" | NOT CARRIED: {sp_n} wallets (ranks {}..{}): raise wf1_k to {} to carry the list", sp_c + 1, l.n_list, l.n_list.div_ceil(l.cfg.per())) } else { String::new() });
        let warn = (sp_n > 0).then(|| split.clone());
        let ld = l.v.loaded_eff();
        let ldl = format!("DIP62 WF1 LOADED-DATA LIMIT: {ld} B ({:.2} MiB; {}) on every {} | the WF1 accounts load ~12.6 MB (pump's programdata ~10.5 MB, Token-2022 ~1.4 MB, the guard's ~26 KB, 40 watched ~9 KB) | hot key wf1_loaded_data_limit",
            ld as f64 / 1048576.0, if l.v.loaded > 0 { "--presend-live-wf1-loaded-data-limit / wf1_loaded_data_limit" } else if speed16::loaded_limit().is_some() { "the run's --loaded-data-limit" } else { "the 16 MiB default" },
            if l.cfg.legacy { "legacy try (as dip61's tries)" } else { "v1 try AND lane probe" });
        let probe = l.probe.as_ref().map(|p| format!("DIP62 WF1 LANE PROBE is ON: {} guard-only tries per lane on {} lanes ({}), 1.5 s apart, format {}; each can only FAIL (no buy instruction); cost = the fee of each landed one (~{} lamports)",
            p.n, p.lanes.len(), p.lanes.iter().map(|x| x.name.clone()).collect::<Vec<_>>().join(", "), if l.cfg.legacy { "legacy" } else { "v1" }, 5_000 + build::v1_priority_fee(PROBE_CU, l.cfg.cu_price.unwrap_or(run_price))));
        self.rec(r);
        self.line(line);
        self.line(if warn.is_some() { format!("{split} [WARNING]") } else { split });
        self.line(ldl);
        if let Some(p) = probe { self.line(p); }
    }

    // ---- the control keys ----------------------------------------------------------------------------------------------

    /// the control file with the interlock on (ps56's reader hands the bytes over; `first` = the start's read)
    pub(super) fn wf1l_ctl(&mut self, got: std::result::Result<Ctl, String>, path: &str, first: bool) {
        let now = arbx::feeds::clock::now_ns();
        let c = match got {
            Err(e) => {
                if let Some(l) = self.wf1l.as_mut() { l.st.ctl_errors += 1; }
                self.rec(serde_json::json!({"ev": "presend_live_ledger_mode", "ok": false, "key": KEY, "err": e, "path": path, "dip62": true, "t": now}));
                self.line(format!("  PRESEND LIVE LEDGER MODES dip62: the control file REFUSED ({e}): nothing changes"));
                return;
            }
            Ok(c) => c,
        };
        for (k, e) in &c.errs {
            if let Some(l) = self.wf1l.as_mut() { l.st.ctl_errors += 1; }
            self.rec(serde_json::json!({"ev": "presend_live_ledger_mode", "ok": false, "key": k, "err": e, "path": path, "dip62": true, "t": now}));
            self.line(format!("  PRESEND LIVE LEDGER MODES dip62: \"{k}\" REFUSED ({e}): the old value stays"));
        }
        for (i, k) in KEYS.iter().enumerate() {
            let Some(l) = self.wf1l.as_mut() else { return };
            let (was, want) = (l.v.get(i), match c.kv[i] { Kv::Absent => l.cfg.v.get(i), Kv::Bad => l.v.get(i), Kv::Val(n) => n });
            if want == was { continue; }
            l.v.set(i, want); l.st.ctl_changes += 1;
            match i { 4 => l.sh.max_pos.store(want, Ordering::Relaxed), 5 => *l.sh.tps.lock().unwrap() = bucket(want), 10 => l.sh.max_tries.store(want, Ordering::Relaxed), _ => {} }
            self.rec(serde_json::json!({"ev": "presend_live_ledger_mode", "ok": true, "dip62": {*k: Vals::show(i, want)}, "was": {"dip62": {*k: Vals::show(i, was)}}, "path": path, "t": now}));
            self.line(format!("  PRESEND LIVE LEDGER MODES dip62: {k} {} -> {} ({path})", Vals::show(i, was), Vals::show(i, want)));
        }
        // the mode
        let Some(m56) = self.wf1.as_ref().map(|d| d.mode) else { return };
        let Some(l) = self.wf1l.as_ref() else { return };
        let was = l.mode(m56);
        let asked = match c.mode { Kv::Absent => M3::Log, Kv::Bad => return, Kv::Val(m) => m };
        let mut want = asked;
        let mut held: Option<&'static str> = None;
        if asked == M3::Live {
            if l.cfg.guard.is_none() { held = Some("no_guard_program"); }
            // THE HARD SAFETY (11-24): a lane probe of THIS run must have ended with a landing SEEN BY THE ENGINE on at least one lane
            else if l.sh.seen.lock().unwrap().is_none() { held = Some(if l.probe.is_some() { "lane_probe_running" } else { "no_lane_probe" }); }
            else if l.sh.seen.lock().unwrap().as_ref().is_some_and(|s| s.is_empty()) { held = Some("lane_probe_saw_nothing"); }
            else if first { held = Some("start"); }
            else if let Some(why) = l.latch { held = Some(why); }
            if held.is_some() { want = if was == M3::Live { M3::Log } else { was }; }
        }
        if let Some(l) = self.wf1l.as_mut() { if asked != M3::Live { l.latch = None; } else if first && held == Some("start") { l.latch = Some("start"); } }
        if let Some(why) = held {
            // (said every time the file asks for it: the reader only comes here when the file changed)
            {
                self.rec(serde_json::json!({"ev": "presend_live_ledger_mode", "ok": false, "key": KEY, "err": format!("live held ({why})"), "kept": want.s(), "path": path, "dip62": true, "t": now}));
                self.line(format!("  PRESEND LIVE LEDGER MODES dip62: \"{KEY}\": \"live\" is {} at {} ({})", if matches!(why, "no_guard_program" | "no_lane_probe" | "lane_probe_running" | "lane_probe_saw_nothing") { "REFUSED" } else { "HELD" }, want.s(), match why {
                    "no_guard_program" => "no --presend-live-wf1-guard-program: WF1 cannot send without its guard".to_string(),
                    "no_lane_probe" => "this run has no lane probe: WF1 goes live only after a probe of THIS run (--presend-live-wf1-lane-probe N --presend-live-wf1-lane-probe-confirm fees-only) ended with a try the ENGINE saw land".to_string(),
                    "lane_probe_running" => "the lane probe has not ended yet: write \"log\", then \"live\" again after its DONE line".to_string(),
                    "lane_probe_saw_nothing" => "the lane probe ended and the engine saw NO probe try land: it would not see its own WF1 tries either".to_string(),
                    "start" => "it was in the control file when the run started: write \"log\", then \"live\" again to go live".to_string(),
                    b => format!("the {b} budget tripped: raise that budget's key, write \"log\", then \"live\"") }));
            }
        }
        if want == was { return; }
        self.wf1l_set_mode(want, was, path, None);
        if want == M3::Live { self.wf1l_budget_check(); }
    }

    fn wf1l_set_mode(&mut self, want: M3, was: M3, path: &str, by: Option<&'static str>) {
        let now = arbx::feeds::clock::now_ns();
        let slot = self.sh.cur_slot();
        let Some(d) = self.wf1.as_mut() else { return };
        d.mode = if want == M3::Off { ps56_wf1::Mode::Off } else { ps56_wf1::Mode::Log };
        let Some(l) = self.wf1l.as_mut() else { return };
        l.live = want == M3::Live;
        l.live_since = l.live.then(Instant::now);
        l.sh.live.store(l.live, Ordering::SeqCst);
        l.on.store(l.live, Ordering::SeqCst);
        if l.live { l.stretches.push((slot, u64::MAX)); if l.stretches.len() > 256 { l.stretches.remove(0); } } else if let Some(s) = l.stretches.last_mut() { if s.1 == u64::MAX { s.1 = slot; } }
        l.st.ctl_changes += 1;
        let ids: Vec<u64> = if l.live { Vec::new() } else { l.wins.keys().copied().collect() };
        let mut r = serde_json::json!({"ev": "presend_live_ledger_mode", "ok": true, "dip62": {KEY: want.s()}, "was": {"dip62": {KEY: was.s()}}, "path": path, "t": now});
        if let Some(b) = by { r["by"] = "budget".into(); r["budget"] = b.into(); }
        self.rec(r);
        self.line(format!("  PRESEND LIVE LEDGER MODES dip62: {KEY} {} -> {} ({}){}", was.s(), want.s(), by.map_or(path.to_string(), |b| format!("by itself: the {b} budget")),
            if want == M3::Live { " | LIVE: real WF1 tries are sent now" } else if was == M3::Live { " | nothing more is sent for WF1; open WF1 positions finish their exit" } else { "" }));
        for id in ids { self.disarm(id, "wf1_mode"); }
    }

    /// the budgets (tick, after a fill / a failed try / a realized result): reached -> back to LOG by itself
    pub(super) fn wf1l_budget_check(&mut self) {
        let Some(l) = self.wl() else { return };
        if !l.live { return; }
        let Some((why, what)) = l.budget_hit() else { return };
        let v = l.v;
        let (fills, fee, rz, est, sent) = (l.st.fills, l.st.fee_failed, l.st.realized, l.st.est, l.sh.sent.load(Ordering::Relaxed));
        if let Some(l) = self.wf1l.as_mut() { l.latch = Some(why); l.st.trips += 1; match why { "tries_unseen" => l.unseen_run = 0, "unseen_fill" => l.unseen_fill = None, "window_unverified" => l.pending.clear(), _ => {} } }
        self.rec(serde_json::json!({"ev": "presend_live_wf1_budget", "kind": "wf1", "budget": why, "what": what, "fills": fills, "fee_failed": fee, "realized": rz, "realized_est": est, "tries": sent, "limits": v.json(),
            "t": arbx::feeds::clock::now_ns()}));
        self.line(format!("  PRESEND LIVE WF1 BUDGET REACHED ({why}: {what}): WF1 goes back to LOG by itself; open WF1 positions finish their exit. To continue: raise that budget's key, write \"{KEY}\": \"log\", then \"live\""));
        self.wf1l_set_mode(M3::Log, M3::Live, "budget", Some(why));
        self.alert(arbx::alerts::Level::Warning, "dip_wf1_budget", why, "⏸️", "WF1 back to LOG: a budget was reached", arbx::alerts::format::Body::new().kv("budget", why.to_string()).kv("what", what)
            .kv("fills", fills.to_string()).kv("failed-try fees", format!("{:.4} SOL", fee as f64 / 1e9)).kv("realized", format!("{:+.4} SOL", rz as f64 / 1e9)));
    }

    // ---- the feed ------------------------------------------------------------------------------------------------------

    /// ONE EXECUTED TX, after the wf1 thread was fed (ps56's wf1_exec): the fee rate of the armed tokens' trades; the thread's
    /// plans and trigger summaries
    pub(super) fn wf1l_exec(&mut self, x: &arbx::feeds::ExecInfo, launch_of: &dyn Fn(&Pk) -> Option<Launch>, reactive_open: &dyn Fn(&Pk) -> bool) {
        let Some(l) = self.wf1l.as_mut() else { return };
        if x.ok && !l.by_mint.is_empty() {
            for e in x.trades.iter().filter(|e| e.tok != 0) { if l.by_mint.contains_key(&e.mint) { l.fr.insert(e.mint, arbx::presend::fee_rate(e.fbps, e.cbps) as f32); } }
        }
        if !l.rx.is_empty() { self.wf1l_ups(Some(launch_of), reactive_open); }
    }

    pub(super) fn wf1l_ups(&mut self, launch_of: Option<&dyn Fn(&Pk) -> Option<Launch>>, reactive_open: &dyn Fn(&Pk) -> bool) {
        loop {
            let Some(l) = self.wf1l.as_mut() else { return };
            let Ok(u) = l.rx.try_recv() else { return };
            match u {
                Up::Plan(p) => self.wf1l_plan(*p, launch_of, reactive_open),
                Up::Trig(t) => self.wf1l_trig(*t),
            }
        }
    }

    /// ONE ARMED TOKEN-SLOT from the wf1 thread: a live window (new, or the token's window moved on in place) unless something blocks it
    fn wf1l_plan(&mut self, p: Plan, launch_of: Option<&dyn Fn(&Pk) -> Option<Launch>>, reactive_open: &dyn Fn(&Pk) -> bool) {
        let own = { let Some(l) = self.wf1l.as_mut() else { return }; l.st.plans += 1; l.by_mint.get(&p.lp.mint).copied() };
        let launch = self.launches.get(&p.lp.mint).cloned().or_else(|| launch_of.and_then(|f| f(&p.lp.mint)));
        let lwhy = psrearm::launch_refusal(launch.as_ref(), self.allow_holder);
        match self.wf1l_block(&p, own, lwhy, reactive_open) {
            Some(why) => {
                if let Some(l) = self.wf1l.as_mut() { *l.st.skips.entry(why).or_default() += 1; }
                // the live window standing on the token's earlier slot ends with what blocks the new one
                if let Some(id) = own { self.disarm(id, why); }
            }
            None => match (own, launch) { (Some(id), _) => self.wf1l_update(id, &p), (None, Some(la)) => self.wf1l_arm(&p, la), (None, None) => {} },
        }
    }

    /// what keeps an armed token-slot from a live window now (None: it arms / its window moves on)
    fn wf1l_block(&mut self, p: &Plan, own: Option<u64>, lwhy: Option<&'static str>, reactive_open: &dyn Fn(&Pk) -> bool) -> Option<&'static str> {
        let l = self.wl()?;
        let v = l.v;
        let (n_wins, open_pos, sent, live, guard) = (l.wins.len() as u64, l.sh.open_pos.load(Ordering::Relaxed), l.sh.sent.load(Ordering::Relaxed), l.live, l.cfg.guard.is_some());
        if !live || !guard { return Some("wf1_not_live"); }
        // THE 30 H RULE on the list IN USE (the newest accepted one: a reload during the run renews it): no live arm on an older list
        if self.wf1.as_ref().is_some_and(|d| d.list_age_h() > LIST_MAX_AGE_H) { return Some("wf1_list_old"); }
        if self.sh.cur_slot() > p.lp.slot { return Some("wf1_late"); }
        if self.stopped.is_some() || DIP_NO_FIRE.load(Ordering::Relaxed) { return Some("stopped"); }
        if breaker_paused(&self.sh) { return Some("breaker"); }
        // dip62l TOOLMARK: live = no WF1 window on a marked token; log = counted
        if self.tm62_block(&p.lp.mint, "wf1") { return Some("toolmark"); }
        // the run's pause window, as every kind
        if self.paused47_peek() { return Some("pause_window"); }
        let mint = &p.lp.mint;
        // one position per token across all kinds: the kind that is there keeps it (SPEC 7)
        if self.armed.get(mint).is_some_and(|id| Some(*id) != own) { return Some("blocked_armed"); }
        if self.pos.contains_key(mint) || self.free_at.get(mint).is_some_and(|f| Instant::now() < *f) { return Some("blocked_position"); }
        if self.atas.contains_key(mint) { return Some("blocked_ata_open"); }
        // a try of ANOTHER kind's window of this token can still land at or after this slot
        if own.is_none() && self.quiet.get(mint).is_some_and(|&q| q >= p.lp.slot) { return Some("blocked_inflight"); }
        if reactive_open(mint) { return Some("reactive_position"); }
        if let Some(w) = lwhy { return Some(w); }
        if p.lp.vsol == 0 || p.lp.vtok == 0 || p.lp.v_last != p.lp.vsol { return Some("wf1_stale_curve"); }
        if p.atas.is_empty() { return Some("wf1_no_wallets"); }
        if sent >= v.max_tries { return Some("wf1_cap_tries"); }
        if own.is_none() && n_wins >= v.max_windows { return Some("wf1_cap_windows"); }
        if open_pos >= v.max_positions { return Some("wf1_cap_positions"); }
        None
    }

    fn wf1l_w_of(&self, p: &Plan, n0: u32) -> Option<Wf1W> {
        let l = self.wl()?;
        let par = w1::Params::V1;
        let b = wl::b_of(p.lp.vsol, par.rise);
        let slices = wl::slices(p.atas.len(), &p.lp.excl, &p.order, l.v.k as usize, l.cfg.per(), l.v.active == 1);
        Some(Wf1W { slot: p.lp.slot, rf: (p.lp.vsol, p.lp.vtok), fr: l.fr.get(&p.lp.mint).filter(|f| **f > 0.0).map_or(w1::FEE, |f| *f as f64), size: l.v.size, b, t: wl::t_of(b, par.t_sol), dl: l.v.dl, cap: par.cap, n0,
            atas: p.atas.clone(), slices: Arc::new(slices), legacy: l.cfg.legacy, guard: l.cfg.guard?, loaded: if l.cfg.legacy { l.v.loaded_legacy() } else { Some(l.v.loaded_eff()) }, active: l.v.active == 1, sh: l.sh.clone() })
    }

    /// the armed (token, slot)'s story for the catch records: the wallets its tries carry
    fn wf1l_slot_note(&mut self, id: u64, mint: Pk, slot: u64, w: &Wf1W) {
        let Some(l) = self.wf1l.as_mut() else { return };
        let mut carried = w1::Mask::default();
        for s in w.slices.iter() { for r in s { carried.set(*r as usize); } }
        l.slots.insert((mint, slot), SlotSt { w: id, carried, ..Default::default() });
        l.slots_q.push_back((slot, mint));
        while l.slots_q.front().is_some_and(|q| q.0 + SLOT_KEEP < slot) { if let Some((s, m)) = l.slots_q.pop_front() { l.slots.remove(&(m, s)); } }
    }

    /// ARM a live WF1 window now: the sender's window, the probe's window, its record
    fn wf1l_arm(&mut self, p: &Plan, launch: Launch) {
        let Some(w) = self.wf1l_w_of(p, 0) else { return };
        self.wid += 1;
        let id = self.wid;
        let st_ns = arbx::fast::mono_ns();
        let slot_ns = arbx::feeds::entries::SLOT_US.load(Ordering::Relaxed) * 1_000;
        let now = arbx::feeds::clock::now_ns();
        let slot = self.sh.cur_slot();
        let open: FxHashSet<u64> = self.pos.values().map(|x| x.w).collect();
        let (mint, s) = (p.lp.mint, p.lp.slot);
        self.wf1l_slot_note(id, mint, s, &w);
        let Some(l) = self.wf1l.as_mut() else { return };
        let v = l.v;
        l.wins.insert(id, LiveW { mint, slot: s });
        l.by_mint.insert(mint, id);
        l.ids.insert(id, Story { mint, t_arm: now, size: v.size, k: v.k, exit_slots: v.exit_slots, slots: 1, first_slot: s, last_slot: s, sent: 0, results: Default::default(), end: None, fill: None, fill_at: None, exit: None, close: None,
            closed: None, realized: None, trig: None, cmp_done: false });
        l.ids_q.push_back(id);
        let mut tries = 0;
        while l.ids_q.len() > IDS && tries < 64 {
            tries += 1;
            let Some(o) = l.ids_q.pop_front() else { break };
            if l.wins.contains_key(&o) || open.contains(&o) || l.ids.get(&o).is_some_and(|s| s.fill.is_some() && !s.cmp_done) { l.ids_q.push_back(o); continue; }
            l.ids.remove(&o);
        }
        l.st.armed += 1;
        let (b, t, fr, n_sl, carried, act) = (w.b, w.t, w.fr, w.slices.len(), w.slices.iter().map(|x| x.len()).sum::<usize>(), w.active);
        self.launches.insert(mint, launch.clone());
        // no T2 / re-arm filter state on this window: no FP-NOBOT cell, no fee arm, no blocklist cell, no bot depth copy, no holder
        // floors, no fleet / rival snapshot. The global rules stay (send_gate, the caps)
        self.sh.wins.lock().unwrap().push(SWin { id, mint, launch, st_ns, stop_ns: u64::MAX, en_slot: s + 1, vsol: p.lp.vsol, vtok: p.lp.vtok, fr, pos: (s, 0, 0), pace: pl::Pace::new(st_ns, (n_sl as u64).max(1), slot_ns), n: 0, done: false,
            spend: v.size, rearm: false, ob6: 0.0, grd: Grd::default(), fpg: None, fab: None, blk: None, bd: None, g43: Default::default(), p46: None, rfl: Default::default(), rg: Default::default(), pd7: None, mh1: None, bt: None, wf1: Some(w) });
        self.armed.insert(mint, id);
        self.f47_arm(id);
        self.tapes.entry(mint).or_insert_with(|| (VecDeque::new(), 0));
        let user = self.user;
        self.wins.insert(id, Win { id, mint, whale: user, trig_slot: s, en_slot: s + 1, armed_at: Instant::now(), stop_at: None, sent: 0, resolved: 0, unseen: 0,
            last_deadline: 0, disarmed: None, filled: false, checked: false, quiet: 0, qj: None, qkey: None, q_others: None, dl: None, excl: Vec::new() });
        self.rec(serde_json::json!({"ev": "presend_live_wf1_arm", "kind": "wf1", "w": id, "mint": b58(&mint), "armed_slot": s, "slot": slot, "ref": {"vsol": p.lp.vsol, "vtok": p.lp.vtok}, "B": b, "T": t, "fr": fr, "size": v.size, "k": v.k,
            "tries": n_sl, "wallets": carried, "active_try": act, "excl": p.lp.excl.count(), "age": p.lp.age, "bought100": p.lp.buy100, "armed_since": p.lp.since, "t": now}));
    }

    /// the token is armed in the next slot too while its live window is still up: the window moves on in place (the new slot's
    /// reference, B, T and slices; the first try of the new slot goes at once)
    fn wf1l_update(&mut self, id: u64, p: &Plan) {
        let slot_ns = arbx::feeds::entries::SLOT_US.load(Ordering::Relaxed) * 1_000;
        let (mint, s) = (p.lp.mint, p.lp.slot);
        let mut put: Option<Wf1W> = None;
        {
            let mut g = self.sh.wins.lock().unwrap();
            if let Some(sw) = g.iter_mut().find(|x| x.id == id) {
                if let Some(w) = self.wf1l_w_of(p, sw.n) {
                    sw.vsol = p.lp.vsol; sw.vtok = p.lp.vtok; sw.fr = w.fr; sw.pos = (s, 0, 0); sw.en_slot = s + 1; sw.spend = w.size;
                    sw.pace = pl::Pace::new(arbx::fast::mono_ns(), (w.slices.len() as u64).max(1), slot_ns);
                    sw.wf1 = Some(w.clone());
                    put = Some(w);
                }
            }
        }
        let Some(w) = put else { return };
        self.wf1l_slot_note(id, mint, s, &w);
        if let Some(l) = self.wf1l.as_mut() {
            if let Some(x) = l.wins.get_mut(&id) { x.slot = s; }
            if let Some(st) = l.ids.get_mut(&id) { st.slots += 1; st.last_slot = s; st.size = w.size; st.k = l.v.k; st.exit_slots = l.v.exit_slots; }
            l.st.updates += 1;
        }
        if let Some(x) = self.wins.get_mut(&id) { x.en_slot = s + 1; x.trig_slot = s; }
    }

    /// a T2 / wide trigger arms on `mint`, a re-arm check runs on it, or PD7 arms it: an armed WF1 window gives the token up
    pub(super) fn wf1l_take_over(&mut self, mint: &Pk) {
        // dip81: an LC1 window on the token ends "superseded" too (every caller of this take-over wins the token; nothing while LC1 has no window)
        self.lc1_take_over(mint);
        // dip82: a KESTREL window likewise (nothing while KESTREL has no window)
        self.kes_take_over(mint);
        let Some(l) = self.wl() else { return };
        if let Some(&id) = l.by_mint.get(mint) { if self.armed.get(mint) == Some(&id) { self.disarm(id, "superseded"); } }
    }

    /// disarm(): a WF1 window ended: its record's part (None: not one)
    pub(super) fn wf1l_end(&mut self, id: u64, why: &'static str) -> Option<serde_json::Value> {
        let l = self.wf1l.as_mut()?;
        let w = l.wins.remove(&id)?;
        if l.by_mint.get(&w.mint) == Some(&id) { l.by_mint.remove(&w.mint); l.fr.remove(&w.mint); }
        let s = l.ids.get_mut(&id)?;
        s.end = Some(why);
        *l.st.ends.entry(why).or_default() += 1;
        // (the engine reads our token account after EVERY window with a try sent: the watchdog waits for that answer)
        if s.sent > 0 { l.pending.insert(id, Instant::now()); }
        Some(serde_json::json!({"armed": [s.first_slot, s.last_slot], "slots": s.slots, "end": why, "sent": s.sent}))
    }

    // ---- the tries -----------------------------------------------------------------------------------------------------

    /// drain_atts: a registered WF1 try (its own counts; the T2 per-path / per-client counts never see it)
    pub(super) fn wf1l_att(&mut self, a: &Att) {
        let Some(l) = self.wf1l.as_mut() else { return };
        l.st.per_path.entry(a.path.clone()).or_default()[0] += 1;
        if let Some(s) = l.ids.get_mut(&a.w) { s.sent += 1; }
        if let Some(x) = l.slots.get_mut(&(a.mint, a.slot)) { x.sent += 1; }
    }

    /// resolve(): a WF1 try's result (its own counts, by guard error class)
    pub(super) fn wf1l_resolved(&mut self, att: &Att, res: &str) {
        // the watchdog's count: a try the lane ACKED that the engine never saw (any seen result ends the run of them)
        self.wf1l_seen_note(res != "unseen", pl::ack_of(att.tag).is_some_and(|a| (200..300).contains(&a.0)));
        let Some(l) = self.wf1l.as_mut() else { return };
        *l.st.landed.entry(res.to_string()).or_default() += 1;
        let c = l.st.per_path.entry(att.path.clone()).or_default();
        if res == "ok" { c[1] += 1; } else if res != "unseen" { c[2] += 1; }
        if let Some(s) = l.ids.get_mut(&att.w) { *s.results.entry(res.to_string()).or_default() += 1; }
        if let Some(x) = l.slots.get_mut(&(att.mint, att.slot)) { *x.results.entry(res.to_string()).or_default() += 1; }
    }

    pub(super) fn wf1l_seen_note(&mut self, seen: bool, acked: bool) {
        let Some(l) = self.wf1l.as_mut() else { return };
        if seen { l.unseen_run = 0; } else if acked { l.unseen_run += 1; }
        if l.unseen_run >= UNSEEN_RUN_MAX { self.wf1l_budget_check(); }
    }

    /// on_window_read: the confirmed read of our token account after window `w` ended (`tokens` there; `explained`: a position, the
    /// reactive bot or an UNSOLD retry holds them). Zero / explained = verified; else an UNSEEN FILL: WF1 goes back to LOG (the
    /// engine's orphan handling sells it)
    pub(super) fn wf1l_window_read(&mut self, w: u64, tokens: u64, explained: bool) {
        let Some(l) = self.wf1l.as_mut() else { return };
        if l.pending.remove(&w).is_none() && !l.is_win(w) { return; }
        if tokens == 0 || explained { l.checks_ok += 1; return; }
        l.unseen_fill = Some((w, tokens));
        self.wf1l_budget_check();
    }

    /// on_arrival: a landed FAILED WF1 try's fee (WF1's own budget; never the run's 24 h fee budget)
    pub(super) fn wf1l_failed(&mut self, fee: u64) {
        if let Some(l) = self.wf1l.as_mut() { l.st.fee_failed += fee; }
        self.wf1l_budget_check();
    }

    /// tick: a WF1 try's landing record: its kind, the armed slot it was signed for, slots late
    pub(super) fn wf1l_land_rec(&mut self, r: &mut serde_json::Value, l: &Land) {
        if !self.wf1l_w(l.att.w) { return; }
        r["kind"] = "wf1".into();
        let mut j = serde_json::json!({"armed_slot": l.att.slot, "last_valid": l.att.deadline, "spend": l.att.x46.spend});
        if l.res != "unseen" { j["slots_after"] = (l.slot as i64 - l.att.slot as i64).into(); }
        r["wf1"] = j;
    }

    // ---- the position --------------------------------------------------------------------------------------------------

    /// fill_inner: a WF1 try filled (its own counts; the story's fill)
    pub(super) fn wf1l_fill(&mut self, att: &Att, t: &pl::Trade, fee: u64, window_open: bool) -> Option<serde_json::Value> {
        if !self.wf1l_w(att.w) { return None; }
        let l = self.wf1l.as_mut()?;
        l.st.fills += 1; l.st.fee_fills += fee; l.st.tips += att.tip;
        if !window_open { l.st.late_fills += 1; }
        if let Some(x) = l.slots.get_mut(&(att.mint, att.slot)) { x.fill = Some((t.s, t.i)); }
        let s = l.ids.get_mut(&att.w)?;
        let entry = t.sol as f64 / (t.tok as f64).max(1.0);
        let j = serde_json::json!({"armed_slot": att.slot, "last_valid": att.deadline, "slot": t.s, "idx": t.i, "slots_after": t.s as i64 - att.slot as i64, "tokens": t.tok, "sol_in": t.sol, "p_entry": entry, "p_pre": t.p_pre(),
            "limit_p": att.lim, "p_vs_limit": if att.lim > 0.0 { t.p_pre() / att.lim } else { 0.0 }, "path": att.path, "tip": att.tip, "fee": fee});
        s.fill = Some(j.clone());
        s.fill_at = Some((t.s, t.i, att.slot));
        Some(j)
    }

    /// the cap's count for the sender (after a fill / a close)
    pub(super) fn wf1l_pos_sync(&mut self) {
        let Some(l) = self.wl() else { return };
        let n = self.pos.values().filter(|p| l.is_win(p.w)).count() as u64;
        l.sh.open_pos.store(n, Ordering::Relaxed);
    }

    pub(super) fn wf1l_exit_note(&mut self, w: u64, why: &'static str, slot: u64, val: f64, held: i64) {
        let Some(l) = self.wf1l.as_mut() else { return };
        if !l.is_win(w) { return; }
        *l.st.exits.entry(why).or_default() += 1;
        if let Some(s) = l.ids.get_mut(&w) { if s.exit.is_none() { s.exit = Some(serde_json::json!({"why": why, "slot": slot, "slots_held": held, "value": if val.is_nan() { serde_json::Value::Null } else { serde_json::json!(val) }})); } }
    }

    /// close_pos: a WF1 position is done: its own counts, the fast loss estimate (the feed's curve P&L less the buys' fees and tips)
    pub(super) fn wf1l_close(&mut self, p: &PPos, sold: bool) {
        if !self.wf1l_w(p.w) { return; }
        let est = p.curve_pnl().map(|c| c - p.fees() as i64 - p.tips() as i64);
        let j = serde_json::json!({"result": if sold { "sold" } else { "UNSOLD" }, "curve_pnl": p.curve_pnl(), "sol_in": p.sol_in(), "sol_out": (!p.sell_lands.is_empty()).then(|| p.sol_out()), "sell_land": p.sell_lands.last(),
            "rounds": p.round, "sells": p.sells.len(), "held_s": p.opened.elapsed().as_secs_f64(), "fees": p.fees(), "tips": p.tips()});
        if let Some(l) = self.wf1l.as_mut() {
            l.st.closed += 1;
            if !sold { l.st.unsold += 1; }
            // an UNSOLD position counts at its whole cost until its realized result is in
            l.st.est += est.unwrap_or(-(p.sol_in() as i64));
            if let Some(s) = l.ids.get_mut(&p.w) { s.close = Some(j); s.closed = Some(Instant::now()); }
        }
        self.wf1l_pos_sync();
        self.wf1l_budget_check();
    }

    // ---- the catch rate ------------------------------------------------------------------------------------------------

    /// ONE TRIGGER on an armed token whose paper is done (the wf1 thread, 3 slots after it): the catch record and the counts
    fn wf1l_trig(&mut self, t: TrigLite) {
        let Some(l) = self.wf1l.as_mut() else { return };
        // only the slots the mode was live in count (a trigger seen in log mode has no try to compare)
        if !l.in_live(t.slot) { return; }
        let (in15, in30) = (t.rows[w1::ROW15].0, t.rows[2].0);
        let ss = l.slots.get(&(t.mint, t.slot)).cloned();
        let size = l.v.size;
        let carried = ss.as_ref().is_some_and(|x| t.rank >= 1 && x.carried.has(t.rank as usize - 1));
        let split = serde_json::json!({"k": l.v.k, "per": l.cfg.per(), "active_try": l.v.active == 1});
        // our fill follows this trigger when it landed behind it in its slot, or in the next slot
        let fill = ss.as_ref().and_then(|x| x.fill).filter(|f| (f.0 == t.slot && f.1 > t.idx) || f.0 == t.slot + 1);
        let pos = fill.filter(|f| f.0 == t.slot).map(|f| f.1 as i64 - t.idx as i64);
        let row = near_row(pos);
        let scale = |v: i64| (v as f64 * size as f64 / 0.5e9).round() as i64;
        if !t.open_pos {
            l.st.trig += 1;
            if in15 { l.st.in15 += 1; if fill.is_some() { l.st.filled15 += 1; } }
            if in30 {
                l.st.in30 += 1;
                if ss.is_some() { l.st.cov30 += 1; }
                if carried { l.st.carried30 += 1; }
                if fill.is_some() { l.st.filled30 += 1; }
            } else if fill.is_some() { l.st.filled_out += 1; }
        }
        if let (Some(x), Some(_)) = (ss.as_ref(), fill) { if let Some(s) = l.ids.get_mut(&x.w) { if s.trig.is_none() { s.trig = Some((t.slot, t.idx, t.wallet, w1::ROWS[row], if t.rows[row].0 { scale(t.rows[row].1) } else { 0 })); } } }
        let (n30, f30) = (l.st.in30, l.st.filled30);
        let r = serde_json::json!({"ev": "presend_live_wf1_catch", "kind": "wf1", "slot": t.slot, "idx": t.idx, "mint": b58(&t.mint), "wallet": b58(&t.wallet), "rank": t.rank, "pos_active": t.pos_active, "open_pos": t.open_pos,
            "other_kind": t.other, "ata_ok": t.ata_ok, "in15": in15, "in30": in30, "window": ss.as_ref().map(|x| x.w), "carried": carried, "sent": ss.as_ref().map_or(0, |x| x.sent), "results": ss.as_ref().map(|x| x.results.clone()),
            "split": split, "filled": fill.is_some(), "fill": fill.map(|f| serde_json::json!({"slot": f.0, "idx": f.1, "pos_after": pos})), "size": size,
            "paper": {"p05_15": in15.then_some(t.rows[w1::ROW15].1), "p05_30": in30.then_some(t.rows[2].1), "scaled_15": in15.then(|| scale(t.rows[w1::ROW15].1)), "scaled_30": in30.then(|| scale(t.rows[2].1)), "near_row": w1::ROWS[row]},
            "catch_30": {"n": n30, "filled": f30, "pct": pct(f30, n30)}, "t": arbx::feeds::clock::now_ns()});
        self.rec(r);
    }

    // ---- the lane probe ------------------------------------------------------------------------------------------------

    /// the start: the probe's lanes = the run's pre-send routes (WF1's own lanes when named); nothing unless the probe was asked for
    pub(super) fn wf1l_probe_init(&mut self, lanes: Vec<Arc<send::Path>>) {
        let Some(l) = self.wf1l.as_mut() else { return };
        if l.cfg.probe == 0 || l.cfg.guard.is_none() { return; }
        let mut seen: FxHashSet<String> = FxHashSet::default();
        let lanes: Vec<Arc<send::Path>> = lanes.into_iter().filter(|p| l.sh.lane_named(&p.name) && seen.insert(p.name.clone())).collect();
        let (ack_tx, ack_rx) = crossbeam_channel::unbounded();
        let seed = arbx::feeds::clock::now_ns();
        let (st_tx, st_rx) = crossbeam_channel::unbounded();
        l.probe = Some(Probe { n: l.cfg.probe, lanes, next: (0, 0), last: None, tries: FxHashMap::default(), ack_tx, ack_rx, per: Default::default(), st_tx, st_rx, finished: false, seed, other: Vec::new() });
    }

    /// the probe try's bytes for lane `p` (pure but for the key: unit-tested): the guard that can only fail + the lane's tip
    pub(super) fn wf1l_probe_tx(cfg: &LiveCfg, user: Pk, key: &SigningKey, seed: u64, tip: Option<(Pk, u64)>, cu_price: u64, bh: [u8; 32], loaded: u32) -> std::result::Result<(Vec<u8>, [u8; 64]), String> {
        let guard = cfg.guard.ok_or("no guard program")?;
        let mut sig = [0u8; 64];
        if cfg.legacy {
            let (g, _) = wl::probe_ixs(user, guard, seed, wl::PER_LEGACY, 0, None);
            let mut ixs = vec![build::cu_limit_ix(PROBE_CU), build::cu_price_ix(cu_price), g[0].clone()];
            if let Some((to, lamports)) = tip { ixs.push(build::transfer_ix(user, to, lamports)); }
            let raw = build::sign(&build::compile_v0(user, &ixs, bh, &[], &[])?, key);
            if raw.len() > 1232 { return Err(format!("{} bytes", raw.len())); }
            sig.copy_from_slice(&raw[1..65]);
            Ok((raw, sig))
        } else {
            // THE SAME LOADED-DATA LIMIT AS A TRY (r109: 1 MiB here failed every probe, MaxLoadedAccountsDataSizeExceeded)
            let raw = build::sign_v1(&wl::probe_v1(user, guard, seed, tip, bh, PROBE_CU, build::v1_priority_fee(PROBE_CU, cu_price), loaded)?, key);
            sig.copy_from_slice(&raw[raw.len() - 64..]);
            Ok((raw, sig))
        }
    }

    /// tick: the next probe try when its time has come; the acks; the unseen ones; the summary when all are resolved
    fn wf1l_probe_tick(&mut self) {
        let (user, key, dry, run_price, run_tip) = (self.user, self.key.clone(), self.cfg.dry, self.cfg.cu_price, self.cfg.tip);
        let rpc = self.rpc.clone();
        let slot = self.sh.cur_slot();
        // dip62g: the lanes switched off ("lanes_off"; empty while none is: nothing changes)
        let off62g: Vec<String> = self.d62g.off.clone();
        let Some(l) = self.wf1l.as_mut() else { return };
        let (cfg, handle, loaded) = (l.cfg.clone(), l.handle.clone(), l.v.loaded_eff());
        let Some(p) = l.probe.as_mut() else { return };
        if p.finished { return; }
        let mut recs: Vec<serde_json::Value> = Vec::new();
        let mut lines: Vec<String> = Vec::new();
        while let Ok((sig, status, ms, msg)) = p.ack_rx.try_recv() {
            if let Some(t) = p.tries.get_mut(&sig) { t.ack = Some((status, ms, msg)); let c = p.per.entry(t.lane.clone()).or_default(); if status.is_some_and(|s| (200..300).contains(&s)) { c[1] += 1; } else { c[2] += 1; } }
        }
        // the next try: lanes in turn, PROBE_GAP apart, only with a fresh blockhash and a slot clock
        let all_sent = p.next.1 >= p.n || p.lanes.is_empty();
        if !all_sent && slot > 0 && p.last.is_none_or(|t| t.elapsed() >= PROBE_GAP) {
            if let Some((bh, age)) = (*BLOCKHASH_CACHE.lock().unwrap()).map(|(h, t, _)| (h, t.elapsed())) {
                if age <= Duration::from_secs(20) {
                    let (li, j) = p.next;
                    let lane = p.lanes[li].clone();
                    p.next = if li + 1 >= p.lanes.len() { (0, j + 1) } else { (li + 1, j) };
                    p.last = Some(Instant::now());
                    p.seed = p.seed.wrapping_add(1);
                    if off62g.contains(&lane.name) {
                        // dip62g: a switched-off lane: nothing is sent (no fee); its try counts as not sent
                        recs.push(serde_json::json!({"ev": "presend_live_wf1_lane_probe", "kind": "wf1", "what": "lane_off", "lane": lane.name, "n": j + 1, "of": p.n, "slot": slot, "t": arbx::feeds::clock::now_ns()}));
                    } else {
                    let tip = lane.tip(0).map(|(a, t)| (a, cfg.tip.unwrap_or(run_tip.unwrap_or(t))));
                    let cu_price = cfg.cu_price.unwrap_or(run_price);
                    let c = p.per.entry(lane.name.clone()).or_default();
                    let mut r = serde_json::json!({"ev": "presend_live_wf1_lane_probe", "kind": "wf1", "what": "sent", "lane": lane.name, "n": j + 1, "of": p.n, "slot": slot, "format": if cfg.legacy { "legacy" } else { "v1" },
                        "tip": tip.map(|t| t.1), "cu_price": cu_price, "dry": dry, "t": arbx::feeds::clock::now_ns()});
                    match Self::wf1l_probe_tx(&cfg, user, &key, p.seed, tip, cu_price, bh, loaded).and_then(|(raw, sig)| lane.check(&raw).map(|_| (raw, sig)).map_err(|e| format!("lane check: {e:#}"))) {
                        Err(e) => { c[2] += 1; r["what"] = "not_sent".into(); r["err"] = e.into(); }
                        Ok((raw, sig)) => {
                            r["sig"] = bs58::encode(&sig).into_string().into(); r["bytes"] = raw.len().into();
                            if dry || handle.is_none() { r["what"] = "dry".into(); } else {
                                c[0] += 1;
                                p.tries.insert(sig, PTry { lane: lane.name.clone(), j: j + 1, t_send: arbx::feeds::clock::now_ns(), at: Instant::now(), slot, bytes: raw.len(), ack: None, done: false, asked: None });
                                let (tx, lp) = (p.ack_tx.clone(), lane.clone());
                                if let Some(h) = handle.as_ref() { h.spawn(async move {
                                    let t = Instant::now();
                                    let res = lp.send(&raw, send::Prio::default(), None).await;
                                    let (st, msg) = match &res { Ok(rep) => (rep.status.or(Some(200)), rep.reply.chars().take(160).collect::<String>()), Err(e) => (e.status, e.msg.chars().take(160).collect::<String>()) };
                                    let _ = tx.send((sig, st, t.elapsed().as_secs_f64() * 1e3, msg));
                                }); }
                            }
                        }
                    }
                    recs.push(r);
                    }
                }
            }
        }
        // THE UNSEEN ONES: not seen by the engine's feeds in time -> THE CHAIN IS ASKED (getSignatureStatuses with history): a try that is
        // on chain although the engine never saw it means the engine is BLIND to these transactions on that lane
        let ask: Vec<[u8; 64]> = p.tries.iter().filter(|(_, t)| !t.done && t.asked.is_none() && t.at.elapsed() >= PROBE_UNSEEN).map(|(s, _)| *s).collect();
        if !ask.is_empty() {
            for s in &ask { if let Some(t) = p.tries.get_mut(s) { t.asked = Some(Instant::now()); } }
            match handle.as_ref() {
                Some(h) => { let tx = p.st_tx.clone(); let rpc = rpc.clone(); h.spawn(async move {
                    let ss: Vec<String> = ask.iter().map(|s| bs58::encode(s).into_string()).collect();
                    match rpc.call("getSignatureStatuses", serde_json::json!([ss, {"searchTransactionHistory": true}])).await {
                        Ok(v) => { let a = v["value"].as_array().cloned().unwrap_or_default();
                            for (i, s) in ask.iter().enumerate() { let x = a.get(i).filter(|x| !x.is_null()).map(|x| (x["slot"].as_u64().unwrap_or(0), x["err"].is_null())); let _ = tx.send((*s, Ok(x))); } }
                        Err(e) => { for s in &ask { let _ = tx.send((*s, Err(format!("{e:#}").chars().take(120).collect()))); } }
                    }
                }); }
                None => { for s in &ask { let _ = p.st_tx.send((*s, Err("no runtime".into()))); } }
            }
        }
        let mut done: Vec<PSt> = p.st_rx.try_iter().collect();
        for (s, _) in p.tries.iter().filter(|(_, t)| !t.done && t.asked.is_some_and(|a| a.elapsed() >= PROBE_RPC_WAIT)) { if !done.iter().any(|d| d.0 == *s) { done.push((*s, Err("no answer from the RPC".into()))); } }
        for (sig, st) in done {
            let Some(t) = p.tries.get_mut(&sig) else { continue };
            if t.done { continue; }
            t.done = true;
            let c = p.per.entry(t.lane.clone()).or_default();
            c[5] += 1;
            let on_chain = matches!(st, Ok(Some(_)));
            if on_chain { c[7] += 1; }
            recs.push(serde_json::json!({"ev": "presend_live_wf1_lane_probe", "kind": "wf1", "what": if on_chain { "unseen_but_on_chain" } else { "unseen" }, "lane": t.lane, "n": t.j, "sig": bs58::encode(&sig).into_string(), "bytes": t.bytes,
                "sent_slot": t.slot, "chain": match &st { Ok(Some((slot, ok))) => serde_json::json!({"slot": slot, "ok": ok}), Ok(None) => serde_json::json!("not on chain"), Err(e) => serde_json::json!({"err": e}) },
                "ack": t.ack.as_ref().map(|a| serde_json::json!({"status": a.0, "ms": a.1, "reply": a.2})), "t": arbx::feeds::clock::now_ns()}));
            if on_chain { lines.push(format!("  WF1 LANE PROBE {} #{}: ON CHAIN (slot {}) BUT NOT SEEN BY THE ENGINE: the engine's feeds are blind to this transaction", t.lane, t.j, st.ok().flatten().map_or(0, |x| x.0))); }
        }
        let mut seen_now: Option<FxHashSet<String>> = None;
        if (p.next.1 >= p.n || p.lanes.is_empty()) && p.tries.values().all(|t| t.done) {
            p.finished = true;
            // a lane is usable only when the engine saw a try land AT THE GUARD there and nothing else
            let seen: FxHashSet<String> = p.per.iter().filter(|(_, c)| c[3] >= 1 && c[4] == 0).map(|(k, _)| k.clone()).collect();
            let blind: Vec<String> = p.per.iter().filter(|(_, c)| c[7] >= 1).map(|(k, c)| format!("{k} ({})", c[7])).collect();
            let per: serde_json::Value = serde_json::Value::Object(p.per.iter().map(|(k, c)| (k.clone(), serde_json::json!({"sent": c[0], "ack_ok": c[1], "refused": c[2], "landed_guard": c[3], "landed_other": c[4], "unseen": c[5], "fees": c[6],
                "on_chain_unseen": c[7]}))).collect());
            let mut sv: Vec<String> = seen.iter().cloned().collect(); sv.sort();
            recs.push(serde_json::json!({"ev": "presend_live_wf1_lane_probe_done", "kind": "wf1", "format": if cfg.legacy { "legacy" } else { "v1" }, "tries_per_lane": p.n, "lanes": per, "lanes_seen": sv, "live_possible": !sv.is_empty(),
                "stop": !p.other.is_empty(), "other_results": p.other.iter().map(|(l, c, e)| serde_json::json!({"lane": l, "res": c, "err": e})).collect::<Vec<_>>(), "loaded_data_limit": loaded, "t": arbx::feeds::clock::now_ns()}));
            lines.push(format!("DIP62 WF1 LANE PROBE DONE ({}): {}", if cfg.legacy { "legacy" } else { "v1" }, p.per.iter().map(|(k, c)| format!("{k}: sent {} ack-ok {} refused {} LANDED+SEEN {} (other result {}) unseen {} (of them ON CHAIN per RPC {}) fees {} lamports", c[0], c[1], c[2], c[3], c[4], c[5], c[7], c[6]))
                .collect::<Vec<_>>().join(" | ")));
            lines.push(if sv.is_empty() { format!("DIP62 WF1 LANE PROBE: THE ENGINE SAW NO PROBE TRY LAND: WF1 LIVE STAYS REFUSED in this run{}", if blind.is_empty() { String::new() } else { format!(" | ON CHAIN BUT NOT SEEN: {} = the engine is BLIND to its own transactions there", blind.join(", ")) }) }
                else { format!("DIP62 WF1 LANE PROBE: lanes the engine SAW landing: {} (WF1 live may use these and only these){}", sv.join(", "), if blind.is_empty() { String::new() } else { format!(" | ON CHAIN BUT NOT SEEN on: {} [WARNING]", blind.join(", ")) }) });
            if !p.other.is_empty() {
                let mut by: std::collections::BTreeMap<&str, u64> = Default::default();
                for (_, c, _) in &p.other { *by.entry(c).or_default() += 1; }
                lines.push(format!("DIP62 WF1 LANE PROBE: STOP: {} probe tries landed with ANOTHER result than guard error 1 ({}){}: those lanes are NOT usable; do not go live, report [STOP]",
                    p.other.len(), by.iter().map(|(k, v)| format!("{k} {v}")).collect::<Vec<_>>().join(", "),
                    if by.contains_key("loaded_data_exceeded") { format!(" | MaxLoadedAccountsDataSizeExceeded at a limit of {loaded} B: raise wf1_loaded_data_limit") } else { String::new() }));
            }
            seen_now = Some(seen);
        }
        if let (Some(sn), Some(l)) = (seen_now, self.wf1l.as_ref()) { *l.sh.seen.lock().unwrap() = Some(sn); }
        for r in recs { self.rec(r); }
        for s in lines { self.line(s); }
    }

    /// on_arrival: our FAILED transaction `sig` is a probe try: its landing (true: handled, nothing else sees it)
    pub(super) fn wf1l_probe_arrival(&mut self, a: &arbx::feeds::Arrival) -> bool {
        let Some(gp) = self.wf1l.as_ref().and_then(|l| l.cfg.guard) else { return false };
        let Some(p) = self.wf1l.as_mut().and_then(|l| l.probe.as_mut()) else { return false };
        let Some(t) = p.tries.get_mut(&a.tx.sig) else { return false };
        if t.done { return true; }
        t.done = true;
        let of = arbx::feeds::own_fail_take(&a.tx.sig);
        // the guard's index FROM THE TRANSACTION (r110: the feed delivered our v1 probe with v1 = false; never guess it from the format)
        let roles = wl::roles_in(&a.tx, gp);
        let (idx, fee, err) = match &of { Some(f) => (Some(f.index), f.fee, f.err.clone()), None => (None, 0, "?".to_string()) };
        let class = if of.is_some() { wl::classify(&err, &roles) } else { "failed_unknown" };
        let c = p.per.entry(t.lane.clone()).or_default();
        if class == "g1_no_holder" { c[3] += 1; } else { c[4] += 1; p.other.push((t.lane.clone(), class, err.clone())); }
        c[6] += fee;
        let stop = class != "g1_no_holder";
        let r = serde_json::json!({"ev": "presend_live_wf1_lane_probe", "kind": "wf1", "what": "landed", "lane": t.lane, "n": t.j, "sig": bs58::encode(&a.tx.sig).into_string(), "bytes": t.bytes, "sent_slot": t.slot, "slot": a.slot, "idx": idx,
            "slots": a.slot as i64 - t.slot as i64, "ms": (a.t_rx as i64 - t.t_send as i64) as f64 / 1e6, "res": class, "err": err, "fee": fee, "ack": t.ack.as_ref().map(|x| serde_json::json!({"status": x.0, "ms": x.1, "reply": x.2})), "t": a.t_rx});
        let mut line = format!("  WF1 LANE PROBE {} #{}: LANDED slot {} (+{} slots) {} fee {fee}", t.lane, t.j, a.slot, a.slot as i64 - t.slot as i64, class);
        if stop {
            line = format!("{line} (err {err}) | STOP: A PROBE TRY ENDED OTHER THAN AT THE GUARD (error 1 expected){}: WF1 must not go live, report this [STOP]",
                if class == "loaded_data_exceeded" { " = MaxLoadedAccountsDataSizeExceeded: the loaded-data limit is too small, nothing of the try ran" } else { "" });
        }
        self.rec(r);
        self.line(line);
        true
    }

    // ---- tick / status / finish ----------------------------------------------------------------------------------------

    /// tick: the thread's messages, the realized results, the budgets, the LIVE vs PAPER comparisons, the lane probe
    pub(super) fn wf1l_tick(&mut self) {
        if self.wf1l.is_none() { return; }
        self.wf1l_ups(None, &|_| false);
        if let Some(l) = self.wf1l.as_mut() {
            while let Ok((w, pnl)) = l.rz_rx.try_recv() {
                l.st.realized += pnl; l.st.realized_n += 1;
                if pnl > 0 { l.st.wins += 1; }
                if let Some(s) = l.ids.get_mut(&w) { s.realized = Some(s.realized.unwrap_or(0) + pnl); }
            }
        }
        self.wf1l_pos_sync();
        self.wf1l_budget_check();
        self.wf1l_cmp(false);
        self.wf1l_probe_tick();
    }

    /// LIVE vs PAPER on the same trigger: one record per filled window once its realized result and its trigger are known
    fn wf1l_cmp(&mut self, all: bool) {
        let mut out: Vec<serde_json::Value> = Vec::new();
        if let Some(l) = self.wf1l.as_mut() {
            for (id, s) in l.ids.iter_mut().filter(|(_, s)| s.fill.is_some() && !s.cmp_done) {
                let old = |t: Option<Instant>, secs: u64| t.is_some_and(|t| t.elapsed() >= Duration::from_secs(secs));
                let ready = all || (s.realized.is_some() && (s.trig.is_some() || old(s.closed, 30))) || old(s.closed, 120);
                if !ready { continue; }
                s.cmp_done = true;
                if let (Some(rz), Some(t)) = (s.realized, s.trig) { l.st.cmp_n += 1; l.st.cmp_live += rz; l.st.cmp_paper += t.4; }
                out.push(serde_json::json!({"ev": "presend_live_wf1_cmp", "kind": "wf1", "w": id, "mint": b58(&s.mint), "size": s.size, "armed": [s.first_slot, s.last_slot], "tries": {"sent": s.sent, "results": s.results}, "fill": s.fill, "exit": s.exit,
                    "t_arm": s.t_arm, "k": s.k, "end": s.end, "fill_at": s.fill_at.map(|f| serde_json::json!({"slot": f.0, "idx": f.1, "armed_slot": f.2})), "close": s.close, "realized": s.realized, "realized_sol": s.realized.map(|x| x as f64 / 1e9),
                    "trigger": s.trig.map(|t| serde_json::json!({"slot": t.0, "idx": t.1, "wallet": b58(&t.2), "paper_row": t.3, "paper_scaled": t.4, "paper_scaled_sol": t.4 as f64 / 1e9})), "t": arbx::feeds::clock::now_ns()}));
            }
        }
        for r in out { self.rec(r); }
    }

    /// the 60 s status line's part ("" without the interlock)
    pub(super) fn wf1l_status(&self) -> String {
        let (Some(d), Some(l)) = (self.wf1.as_ref(), self.wf1l.as_ref()) else { return String::new() };
        let (s, v) = (&l.st, &l.v);
        let be = l.break_even((self.cfg.cu_limit, self.cfg.cu_price));
        format!(" | WF1 LIVE {}{}: size {:.3} SOL k {}{} {} | plans {} armed {} moved-on {} (now {}/{}) not-armed {{{}}} ends {{{}}} | tries sent {}/{} dry {} not-sent {{{}}} results {:?} | fills {}/{} positions now {}/{} exits {{{}}} closed {} unsold {} | failed-try fees {:.6}/{:.6} SOL, fill fees {:.6}, tips {:.6} | realized {:+.6} SOL over {} ({} wins; estimate {:+.6}), loss cap {:.3}{} | CATCH RATE +30: {} of {} = {} (break-even {:.0}% PAPER, go-on line {:.0}%; needs 300 triggers) | covered {} carried {} | list {} wallets built {:.1} h ago | lanes seen landing {} | windows verified empty {} (waiting {}) unseen run {} | +15: {} of {} | live vs paper on {} filled triggers: {:+.4} vs {:+.4} SOL | budget trips {}{}{}",
            l.mode(d.mode).s().to_uppercase(), l.latch.map(|w| format!(" (held: {w})")).unwrap_or_default(), v.size as f64 / 1e9, v.k, if v.active == 1 { "+active" } else { "" }, if l.cfg.legacy { "LEGACY" } else { "v1" }, s.plans, s.armed, s.updates, l.wins.len(), v.max_windows,
            sorted(&s.skips), sorted(&s.ends), l.sh.sent.load(Ordering::Relaxed), v.max_tries, l.sh.dry.load(Ordering::Relaxed), sorted(&l.sh.skips.lock().unwrap()), s.landed, s.fills, v.max_fills, l.sh.open_pos.load(Ordering::Relaxed),
            v.max_positions, sorted(&s.exits), s.closed, s.unsold, s.fee_failed as f64 / 1e9, v.fee_budget as f64 / 1e9, s.fee_fills as f64 / 1e9, s.tips as f64 / 1e9, s.realized as f64 / 1e9, s.realized_n, s.wins, s.est as f64 / 1e9,
            v.loss_cap as f64 / 1e9, if v.minutes > 0 { format!(", time limit {} min", v.minutes) } else { String::new() }, s.filled30, s.in30, pct_s(s.filled30, s.in30), be * 100.0, be * 100.0 + 10.0, s.cov30, s.carried30, l.n_list, d.list_age_h(), l.sh.seen_lanes().map_or("NONE (no probe ended)".to_string(), |v| if v.is_empty() { "NONE".to_string() } else { v.join("+") }), l.checks_ok, l.pending.len(), l.unseen_run, s.filled15, s.in15,
            s.cmp_n, s.cmp_live as f64 / 1e9, s.cmp_paper as f64 / 1e9, s.trips, if s.ctl_errors > 0 { format!(" (control errors {})", s.ctl_errors) } else { String::new() },
            l.probe.as_ref().map(|p| format!(" | lane probe {}: {} of {} per lane sent", if p.finished { "DONE" } else { "running" }, p.next.1.min(p.n), p.n)).unwrap_or_default())
    }

    /// run_end's WF1 live totals (None without the interlock)
    pub(super) fn wf1l_finish(&mut self) -> Option<serde_json::Value> {
        self.wf1l.as_ref()?;
        self.wf1l_tick();
        self.wf1l_cmp(true);
        let run = (self.cfg.cu_limit, self.cfg.cu_price);
        let m56 = self.wf1.as_ref().map(|d| d.mode)?;
        let l = self.wf1l.as_ref()?;
        let (s, v) = (&l.st, &l.v);
        let be = l.break_even(run);
        Some(serde_json::json!({"kind": "wf1", "cfg": l.cfg.json(), "mode": l.mode(m56).s(), "held": l.latch, "values": v.json(), "split": l.split_json(), "plans": s.plans, "armed": s.armed, "moved_on": s.updates, "not_armed": map_json(&s.skips), "ends": map_json(&s.ends),
            "tries": {"sent": l.sh.sent.load(Ordering::Relaxed), "dry": l.sh.dry.load(Ordering::Relaxed), "not_sent": map_json(&l.sh.skips.lock().unwrap()), "results": s.landed, "per_path_sent_ok_failed": s.per_path},
            "fills": s.fills, "late_fills": s.late_fills, "exits": map_json(&s.exits), "closed": s.closed, "unsold": s.unsold, "fee_failed": s.fee_failed, "fee_fills": s.fee_fills, "tips": s.tips, "fail_fee": l.fail_fee(run),
            "realized": s.realized, "realized_sol": s.realized as f64 / 1e9, "realized_n": s.realized_n, "wins": s.wins, "realized_est": s.est,
            "catch": {"triggers": s.trig, "in15": s.in15, "in30": s.in30, "covered30": s.cov30, "carried30": s.carried30, "filled30": s.filled30, "filled15": s.filled15, "filled_out_of_band": s.filled_out,
                "catch_30_pct": pct(s.filled30, s.in30), "catch_15_pct": pct(s.filled15, s.in15), "break_even_30_pct": (be * 1e4).round() / 1e2, "go_on_pct": (be * 1e4).round() / 1e2 + 10.0, "gate_triggers": 300,
                "gate": if s.in30 < 300 { "not enough triggers" } else if pct(s.filled30, s.in30).unwrap_or(0.0) >= be * 100.0 + 10.0 { "PASS" } else { "FAIL" }},
            "live_vs_paper": {"n": s.cmp_n, "live": s.cmp_live, "paper_scaled": s.cmp_paper}, "lanes_seen": l.sh.seen_lanes(), "windows_verified": l.checks_ok, "windows_unverified": l.pending.len(), "budget_trips": s.trips, "ctl_changes": s.ctl_changes, "ctl_errors": s.ctl_errors,
            "lane_probe": l.probe.as_ref().map(|p| serde_json::json!({"tries_per_lane": p.n, "finished": p.finished, "lanes": p.per.iter().map(|(k, c)| (k.clone(), serde_json::json!(c))).collect::<serde_json::Map<_, _>>()}))}))
    }

    /// the filter state's WF1 live part (only with the interlock)
    pub(super) fn wf1l_fs(&self) -> Option<(M3, serde_json::Value)> {
        let d = self.wf1.as_ref()?;
        let l = self.wf1l.as_ref()?;
        Some((l.mode(d.mode), l.v.json()))
    }
}

/// watchdog: this many ACKED tries in a row never seen (landed or failed) by the engine -> WF1 back to LOG
pub const UNSEEN_RUN_MAX: u64 = 12;
/// watchdog: an ended window's token-account check (the engine's confirmed read) must be back within this
pub const WINDOW_CHECK_MAX: Duration = Duration::from_secs(120);
/// live arming stops when the list in use was built longer ago than this (SPEC 2: 30 hours)
pub const LIST_MAX_AGE_H: f64 = 30.0;
/// a probe try's CU limit (the guard uses ~900, the tip transfer 150)
pub const PROBE_CU: u32 = 5_000;
