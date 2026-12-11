// =====================================================================================================================
// dip75 SIZE TIERS (the lead 11 Dec 2026, the audit ~/sniper-studies/sniper-audit-1211 P6 plan, re-measured on the journals
// r115-r131): a T2 / re-arm window whose arm looks like the audit's better half is armed at a larger size.
// HOT KEYS of the ledger control file (their own reader, every ~10 s on the file's mtime; absent = dip74 byte for byte):
//   "size_t2_tier": SOL     absent = no T2 tier. A T2 trigger is a TIER trigger when the whale's ledger count (the arm record's
//                           wh_n: the whale ledger's positions on that wallet, --presend-live-wh-loss on) >= "tier_t2_min_n"
//                           (default 10) AND the trigger's buy (trig.sol) >= "tier_t2_min_buy" SOL (default 4.0). No whale
//                           ledger = no wh_n = never a tier.
//   "size_rearm_tier": SOL  absent = no re-arm tier. A re-arm window is a TIER window when the bot depth at its ARM slot (the arm
//                           record's botdepth.n: listed bot wallets that traded the token in the gate's window, the list source
//                           with a good list) >= "tier_rearm_min_bots" (default 7). No list gate / no good list / the organic
//                           source = never a tier.
// DECIDED AT THE ARM, both: the window keeps its size for all its tries (SWin.spend, as "size_t2" / "size_rearm" do); its fill is
// costed at it (w_spend: f47.ws for T2, the re-arm's ids). MEASURED on 778 re-arm fills of r115-r131: depth >= 7 at the ARM
// separates as well as at the filling try (+5.71 / +4.15 / +3.21 % vs +5.68 / +4.31 / +3.49 %; every arm-tier fill is a try-tier
// fill); 84 fills reach 7 only after the arm and stay at the base size: ~/sniper-handoff/dip75/tier_arm_vs_try.txt.
// THE CAP: a tier size above the run's per-buy cap (--max-sol at the start; never above 2 SOL) is REFUSED at the read with its own
// line (the old value stays; with no old value there is no tier): never clipped. The other four values: refused out of range.
// NO first-read hold: as "size_t2" / "size_rearm", the control file at the start is how a run gets its sizes (the start line says
// the tiers).
// RECORDS (only for a window armed while ITS arm's size key was set): presend_live_arm "tier" true|false ("spend" = the window's
// size, as before); presend_live_fill "tier" + "spend"; presend_live_realized "tier" (set by the realized task, which also adds
// the result to the shared counters Rz75). The status line and run_end (dip75_tier)
// count, per arm: windows / fills / realized, the tier's and all. THE PAPER (paper_window) reads the window's size off its first
// try's record ("spend" = SWin.spend): a tier window is scored at its real size with no change there.
// =====================================================================================================================
use super::*;
use std::sync::atomic::{AtomicI64, AtomicU64};

pub const K_T2: &str = "size_t2_tier";
pub const K_T2_N: &str = "tier_t2_min_n";
pub const K_T2_BUY: &str = "tier_t2_min_buy";
pub const K_RE: &str = "size_rearm_tier";
pub const K_RE_BOTS: &str = "tier_rearm_min_bots";
pub const KEYS: [&str; 5] = [K_T2, K_T2_N, K_T2_BUY, K_RE, K_RE_BOTS];
pub const DEF_T2_N: u32 = 10;
pub const DEF_T2_BUY: u64 = 4_000_000_000;
pub const DEF_RE_BOTS: u32 = 7;
/// the engine's own ceiling of a buy (as "size_t2" / "size_rearm")
const SIZE_MAX: u64 = 2_000_000_000;
const CTL_EVERY: Duration = Duration::from_secs(10);
const WS_MAX: usize = 8192;

/// the values in force
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Keys { pub t2: Option<u64>, pub t2_min_n: u32, pub t2_min_buy: u64, pub re: Option<u64>, pub re_min_bots: u32 }
impl Default for Keys { fn default() -> Keys { Keys { t2: None, t2_min_n: DEF_T2_N, t2_min_buy: DEF_T2_BUY, re: None, re_min_bots: DEF_RE_BOTS } } }
impl Keys {
    /// THE T2 RULE (pure): the whale's ledger count (None: no whale ledger) and the trigger's buy in lamports
    pub fn t2_tier(&self, wh_n: Option<u32>, buy: u64) -> bool { wh_n.is_some_and(|n| n >= self.t2_min_n) && buy >= self.t2_min_buy }
    /// THE RE-ARM RULE (pure): the list depth at the arm's slot (None: no list gate / no good list)
    pub fn re_tier(&self, bots: Option<u32>) -> bool { bots.is_some_and(|n| n >= self.re_min_bots) }
    pub fn json(&self) -> serde_json::Value {
        serde_json::json!({K_T2: self.t2.map(|s| s as f64 / 1e9), K_T2_N: self.t2_min_n, K_T2_BUY: self.t2_min_buy as f64 / 1e9, K_RE: self.re.map(|s| s as f64 / 1e9), K_RE_BOTS: self.re_min_bots})
    }
}

/// a key of the file: absent / null, a good value, a refused one (why)
#[derive(Clone, Debug, PartialEq)]
pub enum Kv<T> { Absent, Val(T), Bad(String) }
#[derive(Clone, Debug, PartialEq)]
pub struct Ctl { pub t2: Kv<u64>, pub t2_n: Kv<u32>, pub t2_buy: Kv<u64>, pub re: Kv<u64>, pub re_bots: Kv<u32> }
impl Ctl {
    pub fn any(&self) -> bool {
        !(matches!(self.t2, Kv::Absent) && matches!(self.t2_n, Kv::Absent) && matches!(self.t2_buy, Kv::Absent) && matches!(self.re, Kv::Absent) && matches!(self.re_bots, Kv::Absent))
    }
    /// the refused keys (key, why)
    pub fn errs(&self) -> Vec<(&'static str, String)> {
        let mut v = Vec::new();
        if let Kv::Bad(e) = &self.t2 { v.push((K_T2, e.clone())); }
        if let Kv::Bad(e) = &self.t2_n { v.push((K_T2_N, e.clone())); }
        if let Kv::Bad(e) = &self.t2_buy { v.push((K_T2_BUY, e.clone())); }
        if let Kv::Bad(e) = &self.re { v.push((K_RE, e.clone())); }
        if let Kv::Bad(e) = &self.re_bots { v.push((K_RE_BOTS, e.clone())); }
        v
    }
}

fn num(x: &serde_json::Value) -> Option<f64> { x.as_f64().or_else(|| x.as_str().and_then(|s| s.trim().parse().ok())).filter(|f| f.is_finite()) }
/// a tier size: SOL in (0, 2]; above the per-buy cap: REFUSED (never clipped)
fn size(k: &str, x: &serde_json::Value, cap: u64) -> Kv<u64> {
    let Some(f) = num(x) else { return Kv::Bad(format!("\"{k}\": {x} is not a number (SOL in (0, 2] and <= --max-sol)")) };
    let s = (f * 1e9).round();
    if !(f > 0.0 && s >= 1.0 && s <= SIZE_MAX as f64) { return Kv::Bad(format!("\"{k}\": {f} out of bounds (SOL in (0, 2] and <= --max-sol)")); }
    let s = s as u64;
    if s > cap {
        return Kv::Bad(format!("\"{k}\": {f} SOL is ABOVE the run's per-buy cap {} SOL (the start argument --max-sol): refused, never clipped (lower the tier, or restart with a higher --max-sol)", cap as f64 / 1e9));
    }
    Kv::Val(s)
}
fn whole(k: &str, x: &serde_json::Value, lo: u32, hi: u32) -> Kv<u32> {
    match num(x) { Some(f) if f.fract() == 0.0 && f >= lo as f64 && f <= hi as f64 => Kv::Val(f as u32), _ => Kv::Bad(format!("\"{k}\": {x} (a whole number {lo}..{hi})")) }
}
fn sol(k: &str, x: &serde_json::Value, hi: f64) -> Kv<u64> {
    match num(x) { Some(f) if (0.0..=hi).contains(&f) => Kv::Val((f * 1e9).round() as u64), _ => Kv::Bad(format!("\"{k}\": {x} (SOL in [0, {hi}])")) }
}

/// the control file's keys (pure: unit-tested). Err: not a JSON object (nothing changes)
pub fn ctl_parse(b: &[u8], cap: u64) -> std::result::Result<Ctl, String> {
    let v: serde_json::Value = serde_json::from_slice(b).map_err(|e| format!("bad JSON: {e}"))?;
    let o = v.as_object().ok_or("not an object")?;
    let g = |k: &str| o.get(k).filter(|x| !x.is_null());
    Ok(Ctl {
        t2: g(K_T2).map_or(Kv::Absent, |x| size(K_T2, x, cap)),
        t2_n: g(K_T2_N).map_or(Kv::Absent, |x| whole(K_T2_N, x, 1, 100_000)),
        t2_buy: g(K_T2_BUY).map_or(Kv::Absent, |x| sol(K_T2_BUY, x, 10_000.0)),
        re: g(K_RE).map_or(Kv::Absent, |x| size(K_RE, x, cap)),
        re_bots: g(K_RE_BOTS).map_or(Kv::Absent, |x| whole(K_RE_BOTS, x, 1, 1_000)),
    })
}

/// an arm's counters: every window armed while its size key was set / the tier's
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Cnt { pub windows: u64, pub tier_windows: u64, pub fills: u64, pub tier_fills: u64 }
/// the realized results of those windows (added by the realized task, off the main loop): [T2, re-arm] x (all, the tier's)
#[derive(Debug, Default)]
pub struct Rz75 { pub n: [[AtomicU64; 2]; 2], pub pnl: [[AtomicI64; 2]; 2] }
impl Rz75 {
    pub fn add(&self, rearm: bool, tier: bool, pnl: i64) {
        let k = rearm as usize;
        self.n[k][0].fetch_add(1, Ordering::SeqCst); self.pnl[k][0].fetch_add(pnl, Ordering::SeqCst);
        if tier { self.n[k][1].fetch_add(1, Ordering::SeqCst); self.pnl[k][1].fetch_add(pnl, Ordering::SeqCst); }
    }
    /// (results, their sum, the tier's results, their sum)
    pub fn get(&self, rearm: bool) -> (u64, i64, u64, i64) {
        let k = rearm as usize;
        (self.n[k][0].load(Ordering::SeqCst), self.pnl[k][0].load(Ordering::SeqCst), self.n[k][1].load(Ordering::SeqCst), self.pnl[k][1].load(Ordering::SeqCst))
    }
}

#[derive(Default)]
pub struct Tr75 {
    pub ctl: Option<(String, Option<std::time::SystemTime>, Instant)>,
    /// one of the five keys was in the file (only then anything of the tiers is written)
    pub used: bool,
    pub k: Keys,
    /// the windows armed while their arm's size key was set: (re-arm, tier), for their fill / realized records
    pub ws: FxHashMap<u64, (bool, bool)>, ws_q: VecDeque<u64>,
    /// [T2, re-arm]
    pub n: [Cnt; 2],
    pub rz: Arc<Rz75>,
    pub ctl_changes: u64, pub ctl_errors: u64,
}

impl PsLive {
    pub(super) fn tr75_start(&mut self) {
        self.tr75 = Tr75 { ctl: self.cfg.ledger_ctl.clone().map(|p| (p, None, Instant::now())), ..Default::default() };
        self.tr75_ctl_check(true);
    }
    pub(super) fn tr75_ctl_check(&mut self, force: bool) {
        let Some((path, mt0, at)) = self.tr75.ctl.clone() else { return };
        if !force && at.elapsed() < CTL_EVERY { return; }
        let mt = std::fs::metadata(&path).and_then(|m| m.modified()).ok();
        if let Some(c) = self.tr75.ctl.as_mut() { c.2 = Instant::now(); }
        if !force && mt == mt0 { return; }
        if let Some(c) = self.tr75.ctl.as_mut() { c.1 = mt; }
        let cap = self.cfg.size_cap;
        let got = match std::fs::read(&path) { Ok(b) => ctl_parse(&b, cap), Err(e) if e.kind() == std::io::ErrorKind::NotFound => ctl_parse(b"{}", cap), Err(e) => Err(e.to_string()) };
        self.tr75_apply(got, &path);
    }
    /// apply the parsed keys (the tests call it directly): absent = the default (a size: no tier), a refused value = the old one stays
    pub(super) fn tr75_apply(&mut self, got: std::result::Result<Ctl, String>, path: &str) {
        let Ok(c) = got else { return };
        if c.any() { self.tr75.used = true; }
        if !self.tr75.used { return; }
        let now = arbx::feeds::clock::now_ns();
        for (k, e) in c.errs() {
            self.tr75.ctl_errors += 1;
            self.rec(serde_json::json!({"ev": "presend_live_ledger_mode", "ok": false, "key": k, "err": e, "path": path, "dip75": true, "t": now}));
            self.line(format!("  PRESEND LIVE LEDGER MODES dip75: \"{k}\" REFUSED ({e}): the old value stays{}", match k {
                K_T2 if self.tr75.k.t2.is_none() => " = NO T2 tier", K_RE if self.tr75.k.re.is_none() => " = NO re-arm tier", _ => "" }));
        }
        let (was, d) = (self.tr75.k, Keys::default());
        let k = Keys {
            t2: match c.t2 { Kv::Absent => None, Kv::Val(s) => Some(s), Kv::Bad(_) => was.t2 },
            t2_min_n: match c.t2_n { Kv::Absent => d.t2_min_n, Kv::Val(n) => n, Kv::Bad(_) => was.t2_min_n },
            t2_min_buy: match c.t2_buy { Kv::Absent => d.t2_min_buy, Kv::Val(s) => s, Kv::Bad(_) => was.t2_min_buy },
            re: match c.re { Kv::Absent => None, Kv::Val(s) => Some(s), Kv::Bad(_) => was.re },
            re_min_bots: match c.re_bots { Kv::Absent => d.re_min_bots, Kv::Val(n) => n, Kv::Bad(_) => was.re_min_bots },
        };
        if k == was { return; }
        self.tr75.k = k;
        self.tr75.ctl_changes += 1;
        let (jn, jw) = (k.json(), was.json());
        let ch: Vec<String> = KEYS.iter().filter(|x| jn[**x] != jw[**x]).map(|x| format!("{x} {} -> {}", jw[*x], jn[*x])).collect();
        self.rec(serde_json::json!({"ev": "presend_live_ledger_mode", "ok": true, "dip75": {"tiers": jn}, "was": {"dip75": {"tiers": jw}}, "path": path, "t": now}));
        let m = self.tr75_meaning();
        self.line(format!("  PRESEND LIVE LEDGER MODES dip75: {} ({path}) | {m}", ch.join(", ")));
    }
    fn tr75_meaning(&self) -> String {
        let k = &self.tr75.k;
        let s = |x: u64| x as f64 / 1e9;
        let t2 = match k.t2 {
            None => "T2 tier OFF".to_string(),
            Some(x) => format!("T2 tier {:.3} SOL (base {:.3}) for a trigger whose whale has wh_n >= {} ledger positions AND whose buy >= {} SOL; decided at the trigger, the window keeps its size{}",
                s(x), s(self.size_t2_47()), k.t2_min_n, s(k.t2_min_buy), if self.cfg.wh_on() { "" } else { " | NOTE: this run has NO whale ledger (--presend-live-wh-loss): no wh_n, never a T2 tier" }),
        };
        let re = match k.re {
            None => "re-arm tier OFF".to_string(),
            Some(x) => format!("re-arm tier {:.3} SOL (base {:.3}) for a window with >= {} listed bots on the token at its ARM slot (bot depth n); decided at the arm, the window keeps its size{}",
                s(x), s(self.rm.as_ref().map_or(0, |r| r.cfg.spend)), k.re_min_bots,
                if self.rm.is_none() { " | NOTE: the re-arm is off in this run" } else if !self.tr75_bd_list() { " | NOTE: this run has NO bot-depth LIST gate (--presend-live-botdepth MIN:SLOTS + its list): no depth, never a re-arm tier" } else { "" }),
        };
        format!("SIZE TIERS: {t2} | {re} | per-buy cap {:.3} SOL (--max-sol): a tier above it is refused, never clipped", s(self.cfg.size_cap))
    }
    fn tr75_bd_list(&self) -> bool { matches!(self.cfg.bd, Some(psbd::Gate::List { .. })) }

    /// a T2 trigger (never a wide one). None: no "size_t2_tier" (dip74). Some((tier, the tier's size))
    pub(super) fn tr75_t2(&self, whale: &Pk, buy: u64) -> Option<(bool, u64)> {
        let s = self.tr75.k.t2?;
        // (a size above the cap never gets here: refused at the read; never clipped)
        if s > self.cfg.size_cap { return Some((false, s)); }
        let n = pswh::wh_gate(&self.sh, &self.cfg, whale, false).map(|g| g.1.n);
        Some((self.tr75.k.t2_tier(n, buy), s))
    }
    /// a re-arm window about to arm at `slot`. None: no "size_rearm_tier" (dip74). Some((tier, the tier's size))
    pub(super) fn tr75_re(&self, mint: &Pk, slot: u64) -> Option<(bool, u64)> {
        let s = self.tr75.k.re?;
        if s > self.cfg.size_cap { return Some((false, s)); }
        Some((self.tr75.k.re_tier(self.bd_list_depth(mint, slot)), s))
    }
    /// the window armed (its verdict kept for its fill / realized records; counted). Nothing with v None
    pub(super) fn tr75_arm(&mut self, w: u64, rearm: bool, v: Option<(bool, u64)>) {
        let Some((tier, _)) = v else { return };
        let x = &mut self.tr75;
        x.ws.insert(w, (rearm, tier));
        x.ws_q.push_back(w);
        while x.ws_q.len() > WS_MAX { if let Some(o) = x.ws_q.pop_front() { x.ws.remove(&o); } }
        let n = &mut x.n[rearm as usize];
        n.windows += 1;
        if tier { n.tier_windows += 1; }
    }
    /// a fill of window `w`: Some(tier) when it was armed under its arm's size key (counted)
    pub(super) fn tr75_fill(&mut self, w: u64) -> Option<bool> {
        let (rearm, tier) = *self.tr75.ws.get(&w)?;
        let n = &mut self.tr75.n[rearm as usize];
        n.fills += 1;
        if tier { n.tier_fills += 1; }
        Some(tier)
    }
    /// a position of window `w` closes (the realized task takes this): Some((the counters, re-arm, tier)) when the window was armed
    /// under its arm's size key
    pub(super) fn tr75_rz(&self, w: u64) -> Option<(Arc<Rz75>, bool, bool)> {
        let (rearm, tier) = *self.tr75.ws.get(&w)?;
        Some((self.tr75.rz.clone(), rearm, tier))
    }

    pub(super) fn tr75_status(&self) -> String {
        let x = &self.tr75;
        if !x.used { return String::new(); }
        let s = |v: i64| v as f64 / 1e9;
        let part = |name: &str, size: Option<u64>, rule: String, rearm: bool| {
            let (n, (rn, rp, tn, tp)) = (&x.n[rearm as usize], x.rz.get(rearm));
            match size {
                None if n.windows == 0 => format!("{name} off"),
                sz => format!("{name} {} ({rule}): tier windows {} of {}, fills {} of {}, realized {:+.4} of {:+.4} SOL ({} of {})", sz.map_or("off now".to_string(), |v| format!("{:.3} SOL", v as f64 / 1e9)),
                    n.tier_windows, n.windows, n.tier_fills, n.fills, s(tp), s(rp), tn, rn),
            }
        };
        format!(" | SIZE TIERS {} | {}{}", part("T2", x.k.t2, format!("wh_n>={} & buy>={}", x.k.t2_min_n, x.k.t2_min_buy as f64 / 1e9), false),
            part("RE-ARM", x.k.re, format!("bots>={} at the arm", x.k.re_min_bots), true), if x.ctl_errors > 0 { format!(" (control errors {})", x.ctl_errors) } else { String::new() })
    }
    pub(super) fn tr75_finish(&self) -> Option<serde_json::Value> {
        let x = &self.tr75;
        if !x.used { return None; }
        let j = |rearm: bool| {
            let (n, (rn, rp, tn, tp)) = (&x.n[rearm as usize], x.rz.get(rearm));
            serde_json::json!({"windows": n.windows, "tier_windows": n.tier_windows, "fills": n.fills, "tier_fills": n.tier_fills, "realized_n": rn, "tier_realized_n": tn, "realized": rp, "tier_realized": tp})
        };
        Some(serde_json::json!({"keys": x.k.json(), "cap": self.cfg.size_cap as f64 / 1e9, "t2": j(false), "rearm": j(true), "ctl_changes": x.ctl_changes, "ctl_errors": x.ctl_errors}))
    }
}
