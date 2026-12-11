// =====================================================================================================================
// dip75 "tbal_prune" (owner 11 Dec 2026 ~7:10 AM PKT "fix the crowdexit bug"; ~/sniper-handoff/dip74/BUILD.md 3.3): the true-balance
// book (src/ps43_book.rs) never forgot a holder that left by a path the pump-filtered feed does not show (a plain token transfer, a
// close outside a pump tx): the mint-wide read that would clear it is refused by the RPC provider (4,098 of 4,098 reads of r128-r131),
// and the read that works (getTokenLargestAccounts, the 20 largest accounts) left every owner it did not list as it was. CROWDEXIT
// live then put floors on token accounts that hold nothing: 6,840 of its 7,309 guard aborts of r128-r131, 68 windows.
// THE RULE (TBook::prune_plan, pure): a largest-accounts read proves gone every booked account of an owner that is NOT in its list
// and was not updated in the book after the LIST's own context slot, whose booked amount is ABOVE the smallest listed amount, or of
// any amount when the read listed fewer than 20 accounts. The reader (ps43::largest_read) hands over the list's own context slot,
// count, smallest amount and addresses (LargestRes.top).
// HOT KEY of the ledger control file (its own reader, every ~10 s on the file's mtime): "tbal_prune": "off" | "log" | "on".
//   absent / "off" = dip74 byte for byte: no plan is computed, no record field, no line, no status / run_end part.
//   "log": the book is NOT changed. Every largest-accounts read's record (presend_live_tbal_snap) gets "prune" {mode, list_slot, list_n,
//          short, min_pct, owners, accts, pct (of the supply, summed), cut [[owner, account, pct]] (the 8 largest), pseudo_kept,
//          listed_extra, skip, listed [[owner, pct]] (the read's holders, the curve left out)}; counters on the status line and in run_end.
//   "on":  log + the plan is applied right after the read's own snapshot and BEFORE the armed window's sets are rebuilt from the book
//          (cascade set, CROWDEXIT set / floors, the dip43 guard's floors): the cleared accounts are booked at 0.
// NO first-read hold (the lead's word: the key changes no transaction's shape; it changes which holders the book believes in). A
// switch acts from the next read on: a ghost already in the book stays until its mint is read again.
// Everything that reads the true-balance book sees the pruned book with "on": ~/sniper-handoff/dip75/BUILD.md section 2.
// =====================================================================================================================
use super::*;
use arbx::ps43_book::{PrunePlan, TopList, TOP_N};

pub const K: &str = "tbal_prune";
const CTL_EVERY: Duration = Duration::from_secs(10);
/// the largest cut accounts named on a record
const CUT_MAX: usize = 8;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum PMode { #[default] Off, Log, On }
impl PMode {
    pub fn s(self) -> &'static str { match self { PMode::Off => "off", PMode::Log => "log", PMode::On => "on" } }
    pub fn parse(s: &str) -> Option<PMode> { match s { "off" => Some(PMode::Off), "log" => Some(PMode::Log), "on" => Some(PMode::On), _ => None } }
}

/// the control file's key (pure: unit-tested): Ok(None) absent / null, Ok(Some(Ok(mode))), Ok(Some(Err(why))) a refused value (the old
/// value stays); Err: not a JSON object (nothing changes)
pub fn ctl_parse(b: &[u8]) -> std::result::Result<Option<std::result::Result<PMode, String>>, String> {
    let v: serde_json::Value = serde_json::from_slice(b).map_err(|e| format!("bad JSON: {e}"))?;
    let o = v.as_object().ok_or("not an object")?;
    Ok(o.get(K).filter(|x| !x.is_null()).map(|x| x.as_str().and_then(PMode::parse).ok_or_else(|| format!("\"{K}\": {x} (off | log | on)"))))
}

/// the counters (status line, run_end)
#[derive(Clone, Debug, Default)]
pub struct Cnt {
    /// reads judged; of them with a short list (fewer than 20 accounts); reads not judged, by why
    pub reads: u64, pub short: u64, pub skipped: std::collections::BTreeMap<&'static str, u64>,
    /// reads with something to clear; owners / accounts / raw tokens the plans named; accounts really cleared ("on")
    pub with: u64, pub owners: u64, pub accts: u64, pub raw: u128, pub cleared: u64,
    /// kept by the rule, counted: pseudo entries under a full list; unlisted accounts of listed owners
    pub pseudo_kept: u64, pub listed_extra: u64,
}

#[derive(Default)]
pub struct Pr75 {
    pub ctl: Option<(String, Option<std::time::SystemTime>, Instant)>,
    /// the key was in the file with "log" / "on" or a refused value (only then anything of dip75 is written)
    pub used: bool,
    pub mode: PMode,
    pub n: Cnt,
    pub ctl_changes: u64, pub ctl_errors: u64,
}
fn pct(raw: u128) -> f64 { ((raw as f64 / pl::SUPPLY * 100.0) * 1e4).round() / 1e4 }

impl PsLive {
    pub(super) fn pr75_start(&mut self) {
        self.pr75 = Pr75 { ctl: self.cfg.ledger_ctl.clone().map(|p| (p, None, Instant::now())), ..Default::default() };
        self.pr75_ctl_check(true);
    }
    pub(super) fn pr75_ctl_check(&mut self, force: bool) {
        let Some((path, mt0, at)) = self.pr75.ctl.clone() else { return };
        if !force && at.elapsed() < CTL_EVERY { return; }
        let mt = std::fs::metadata(&path).and_then(|m| m.modified()).ok();
        if let Some(c) = self.pr75.ctl.as_mut() { c.2 = Instant::now(); }
        if !force && mt == mt0 { return; }
        if let Some(c) = self.pr75.ctl.as_mut() { c.1 = mt; }
        let got = match std::fs::read(&path) { Ok(b) => ctl_parse(&b), Err(e) if e.kind() == std::io::ErrorKind::NotFound => ctl_parse(b"{}"), Err(e) => Err(e.to_string()) };
        self.pr75_apply(got, &path);
    }
    /// apply the parsed key (the tests call it directly)
    pub(super) fn pr75_apply(&mut self, got: std::result::Result<Option<std::result::Result<PMode, String>>, String>, path: &str) {
        let Ok(k) = got else { return };
        let now = arbx::feeds::clock::now_ns();
        let was = self.pr75.mode;
        match k {
            None => self.pr75.mode = PMode::Off,
            Some(Ok(m)) => { if m != PMode::Off { self.pr75.used = true; } self.pr75.mode = m; }
            Some(Err(e)) => {
                self.pr75.used = true;
                self.pr75.ctl_errors += 1;
                self.rec(serde_json::json!({"ev": "presend_live_ledger_mode", "ok": false, "key": K, "err": e, "path": path, "dip75": true, "t": now}));
                self.line(format!("  PRESEND LIVE LEDGER MODES dip75: \"{K}\" REFUSED ({e}): the old value stays"));
            }
        }
        if !self.pr75.used || self.pr75.mode == was { return; }
        self.pr75.ctl_changes += 1;
        self.rec(serde_json::json!({"ev": "presend_live_ledger_mode", "ok": true, "dip75": {K: self.pr75.mode.s()}, "was": {"dip75": {K: was.s()}}, "path": path, "t": now}));
        let book = if self.d43.book.is_none() { " | NOTE: this run has no true-balance book (--presend-live-tbal off): nothing to prune" }
            else if !self.cfg.c43.tbal_largest { " | NOTE: this run's book is not fed by largest-accounts reads (--presend-live-tbal-src largest is off): no read, nothing pruned" } else { "" };
        self.line(format!("  PRESEND LIVE LEDGER MODES dip75: {K} \"{}\" -> \"{}\" ({path}) | {}{book}", was.s(), self.pr75.mode.s(), match self.pr75.mode {
            PMode::Off => "TBAL PRUNE OFF: a largest-accounts read leaves every owner it does not list as it is (dip74)".to_string(),
            m => format!("TBAL PRUNE {}: a largest-accounts read ({TOP_N} accounts) proves gone every booked account of an owner that is not in its list and was not updated after the list's own slot, booked above the smallest listed amount (any amount under a list of fewer than {TOP_N}) -> {}",
                m.s().to_uppercase(), if m == PMode::On { "CLEARED from the true-balance book before the window's sets are rebuilt (cascade / HOLDFLOOR sets, CROWDEXIT's set and floors, the guard's floors, PD7 / HM1 / LC holder reads of the book); from the next read on, no hold" }
                    else { "only RECORDED (presend_live_tbal_snap.prune) and counted; the book is not changed" }),
        }));
    }

    /// a largest-accounts read answered (ps43 largest_done, BEFORE its snapshot goes into the book): the plan on the book as it is.
    /// None: the key absent / off (nothing is computed), or no book
    pub(super) fn pr75_plan(&self, mint: &Pk, top: Option<&TopList>, hold: &[(Pk, Pk, u64)]) -> Option<PrunePlan> {
        if self.pr75.mode == PMode::Off { return None; }
        let b = self.d43.book.as_ref()?;
        Some(match top { Some(t) => b.prune_plan(mint, t, hold), None => PrunePlan { skip: Some("no_list"), ..Default::default() } })
    }
    /// the plan after the read's snapshot went in: counted; "on": applied. -> the read's record part ("prune")
    pub(super) fn pr75_done(&mut self, mint: &Pk, top: Option<&TopList>, hold: &[(Pk, Pk, u64)], plan: PrunePlan) -> serde_json::Value {
        let mode = self.pr75.mode;
        let mut j = serde_json::json!({"mode": mode.s()});
        if let Some(t) = top { j["list_slot"] = t.slot.into(); j["list_n"] = t.n.into(); }
        let n = &mut self.pr75.n;
        if let Some(why) = plan.skip {
            *n.skipped.entry(why).or_default() += 1;
            j["skip"] = why.into();
            return j;
        }
        let raw: u128 = plan.cut.iter().map(|c| c.2 as u128).sum();
        n.reads += 1;
        if plan.short { n.short += 1; }
        n.pseudo_kept += plan.pseudo_kept as u64; n.listed_extra += plan.listed_extra as u64;
        if !plan.cut.is_empty() { n.with += 1; n.owners += plan.owners as u64; n.accts += plan.cut.len() as u64; n.raw += raw; }
        j["short"] = plan.short.into();
        j["min_pct"] = pct(plan.line as u128).into();
        j["owners"] = plan.owners.into();
        j["accts"] = plan.cut.len().into();
        j["pct"] = pct(raw).into();
        if !plan.cut.is_empty() { j["cut"] = plan.cut.iter().take(CUT_MAX).map(|c| serde_json::json!([b58(&c.0), b58(&c.1), pct(c.2 as u128)])).collect::<Vec<_>>().into(); }
        if plan.pseudo_kept > 0 { j["pseudo_kept"] = plan.pseudo_kept.into(); }
        if plan.listed_extra > 0 { j["listed_extra"] = plan.listed_extra.into(); }
        // the read's own holders (the curve left out): what "in the list" meant, for the offline checks of the other books
        let curve = self.launches.get(mint).map(|l| l.bonding_curve);
        j["listed"] = hold.iter().filter(|h| Some(h.0) != curve).map(|h| serde_json::json!([b58(&h.0), pct(h.2 as u128)])).collect::<Vec<_>>().into();
        if mode == PMode::On && !plan.cut.is_empty() {
            let cleared = match (self.d43.book.as_mut(), top) { (Some(b), Some(t)) => b.prune_apply(mint, &plan, t.slot), _ => 0 };
            self.pr75.n.cleared += cleared as u64;
            j["cleared"] = cleared.into();
        }
        j
    }

    pub(super) fn pr75_status(&self) -> String {
        let x = &self.pr75;
        if !x.used { return String::new(); }
        let n = &x.n;
        format!(" | TBAL PRUNE {}: reads judged {} (short lists {}, not judged {}) | with ghosts {}: owners {} accounts {} = {:.2}% of supply summed{} | kept: pseudo {} listed owners' other accounts {}{}",
            x.mode.s().to_uppercase(), n.reads, n.short, n.skipped.values().sum::<u64>(), n.with, n.owners, n.accts, pct(n.raw),
            if x.mode == PMode::On || n.cleared > 0 { format!(", cleared {}", n.cleared) } else { String::new() }, n.pseudo_kept, n.listed_extra,
            if x.ctl_errors > 0 { format!(" (control errors {})", x.ctl_errors) } else { String::new() })
    }
    pub(super) fn pr75_finish(&self) -> Option<serde_json::Value> {
        let x = &self.pr75;
        if !x.used { return None; }
        let n = &x.n;
        Some(serde_json::json!({K: x.mode.s(), "reads": n.reads, "short_lists": n.short, "skipped": n.skipped, "reads_with_ghosts": n.with, "owners": n.owners, "accts": n.accts,
            "pct_sum": pct(n.raw), "cleared": n.cleared, "pseudo_kept": n.pseudo_kept, "listed_extra": n.listed_extra, "ctl_changes": x.ctl_changes, "ctl_errors": x.ctl_errors}))
    }
}

#[cfg(test)]
#[path = "dip75_prune_tests.rs"]
mod dip75_prune_tests;
