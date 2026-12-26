// =====================================================================================================================
// dip90 part 4 (lead, 22 Dec 2026 8:58 PM PKT): THE "BEHIND" TAG, log only: what a fill landed behind. A live MC3 fill lost 38%
// buying in the middle of a run of small sells from many wallets; behind ONE big sell the same arm made money. The pure part is
// src/behind.rs.
//   "behind_tag": off | on (the ledger control file, read every ~10 s on its mtime; ABSENT = off = no record, no field, no state,
//   no work: the earlier dip90 / dip89 byte for byte. The design asked for the tag on every fill; it sits behind this key because
//   a new field on every presend_live_fill record would break the no-key = dip89 rule.)
//   on: every trade event of the executed feed goes into a per-token ring of its newest slots (at the END of on_exec: never in
//       front of a T2 / RA decision or send), and
//         * every live fill record (presend_live_fill, EVERY arm: T2, RA, MC1, MC3, PF, BOUNCER, ...) gets
//           "behind": {sell_drop, sells2, sellers2, sold2, cum_drop} at our buy's own block position (the price it met = the price
//           before our buy);
//         * MC1's / MC3's own paper records (mc1_paper / mc3_paper: one big sell) get the same tag for a buy right behind the dump.
//       BOUNCER's own paper record (bn1_paper) always carries the tag (its core keeps its own ring).
//   Nothing reads the tag: no decision, size or filter changes.
// =====================================================================================================================
use super::*;
use arbx::behind::{Book, Tr};

pub const K_MODE: &str = "behind_tag";
const CTL_EVERY: Duration = Duration::from_secs(10);

#[derive(Default)]
pub struct Bh90 {
    pub ctl: Option<(String, Option<std::time::SystemTime>, Instant)>,
    pub on: bool, pub used: bool,
    /// dip92: RECON (log / live) keeps the rings: its fills carry the tag whatever "behind_tag" says
    pub force: bool,
    pub book: Book,
    pub n_fills: u64, pub n_papers: u64, pub n_events: u64, pub ctl_errors: u64,
    /// dip90 part 3: the GATE TAP's main-loop state (ps90_gate.rs; kept in this struct so that PsLive's constructors need no edit;
    /// reset by bh90_start, then set by gate90_start; nothing until a key of that part is set)
    pub gate: super::ps90_gate::GateMain,
    /// dip91: the RECORD rules' main-loop state (ps91_rec.rs; reset by bh90_start, then set by rec91_start; nothing until a rec key is set)
    pub rec: super::ps91_rec::Rec91,
    /// dip94: the SEND PLAN's main-loop state (ps94_sp1.rs; reset by bh90_start, then set by sp1_start; nothing until a key of it is there)
    pub sp1: super::ps94_sp1::Sp1,
    /// dip105 GBX: its main-loop state (ps105_gbx.rs; reset by bh90_start, then set by gbx_start; nothing until a key of it is there)
    pub gbx: super::ps105_gbx::Gbx105,
    /// dip94 "fd_sell_tip"'s (ps94_fdsell.rs; reset and set likewise)
    pub fd94: super::ps94_fdsell::FdSell,
    /// dip98 SIZE BY FLAGS and E1's log (ps98_fsz.rs; reset by bh90_start, then set by fs98_start; nothing until a key of it is there)
    pub fs98: super::ps98_fsz::Fs98,
    /// dip104 SIZER's log (ps104_sz1.rs; reset by bh90_start, then set by sz1_start; nothing until a key of it is there)
    pub sz1: super::ps104_sz1::Sz1,
}

/// the key's value: Ok(None) absent, Ok(Some(on)); Err: refused
pub fn ctl_parse(b: &[u8]) -> std::result::Result<Option<bool>, String> {
    let v: serde_json::Value = serde_json::from_slice(b).map_err(|e| format!("bad JSON: {e}"))?;
    match v.get(K_MODE).filter(|x| !x.is_null()) {
        None => Ok(None),
        Some(x) => match x.as_str() { Some("on") => Ok(Some(true)), Some("off") => Ok(Some(false)), _ => Err(format!("\"{K_MODE}\": {x} (off | on)")) },
    }
}

impl PsLive {
    pub(super) fn bh90_start(&mut self) {
        self.bh90 = Bh90 { ctl: self.cfg.ledger_ctl.clone().map(|p| (p, None, Instant::now())), ..Default::default() };
        self.bh90_ctl_check(true);
    }
    pub(super) fn bh90_ctl_check(&mut self, force: bool) {
        let Some((path, mt0, at)) = self.bh90.ctl.clone() else { return };
        if !(force || at.elapsed() >= CTL_EVERY) { return; }
        let mt = std::fs::metadata(&path).and_then(|m| m.modified()).ok();
        if let Some(c) = self.bh90.ctl.as_mut() { c.2 = Instant::now(); }
        if !force && mt == mt0 { return; }
        if let Some(c) = self.bh90.ctl.as_mut() { c.1 = mt; }
        let got = match std::fs::read(&path) { Ok(b) => ctl_parse(&b), Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None), Err(e) => Err(e.to_string()) };
        self.bh90_apply(got, &path);
    }
    pub(super) fn bh90_apply(&mut self, got: std::result::Result<Option<bool>, String>, path: &str) {
        let t = arbx::feeds::clock::now_ns();
        let want = match got {
            Ok(x) => x.unwrap_or(false),
            Err(e) => {
                if !e.starts_with("bad JSON") {
                    self.bh90.used = true; self.bh90.ctl_errors += 1;
                    self.rec(serde_json::json!({"ev": "presend_live_ledger_mode", "ok": false, "key": K_MODE, "err": e, "path": path, "dip90": true, "t": t}));
                    self.line(format!("  PRESEND LIVE LEDGER MODES dip90: \"{K_MODE}\" REFUSED ({e}): the old value stays"));
                }
                return;
            }
        };
        if want == self.bh90.on { return; }
        self.bh90.on = want;
        self.bh90.used = true;
        if !want && !self.bh90.force { self.bh90.book = Book::default(); }
        let s = |b: bool| if b { "on" } else { "off" };
        self.rec(serde_json::json!({"ev": "presend_live_ledger_mode", "ok": true, "dip90": {K_MODE: s(want)}, "was": {"dip90": {K_MODE: s(!want)}}, "path": path, "t": t}));
        self.line(format!("  PRESEND LIVE LEDGER MODES dip90: {K_MODE} \"{}\" -> \"{}\" ({path}) | {}", s(!want), s(want),
            if want { "every live fill record (every arm) and MC1 / MC3's paper records get \"behind\": what the buy landed behind (one big sell or a run of small ones); log only" } else { "no tag" }));
    }
    /// ONE EXECUTED TX, at the END of on_exec: its trade events into the rings (nothing with the key off)
    pub(super) fn bh90_exec(&mut self, a: &arbx::feeds::Arrival, x: &arbx::feeds::ExecInfo) {
        if !x.ok || x.trades.is_empty() { return; }
        for e in &x.trades {
            let (v0, t0) = if e.buy { (e.vsol.saturating_sub(e.sol), e.vtok.saturating_add(e.tok)) } else { (e.vsol.saturating_add(e.sol), e.vtok.saturating_sub(e.tok)) };
            if t0 == 0 || e.vtok == 0 { continue; }
            self.bh90.book.push(&e.mint, Tr { slot: a.slot, idx: x.index as u32, user: e.user, buy: e.buy, sol: e.sol, p0: v0 as f64 / t0 as f64, p1: e.vsol as f64 / e.vtok as f64 });
            self.bh90.n_events += 1;
        }
        self.bh90.book.sweep(a.slot);
    }
    /// a live fill's record: what our buy landed behind (the ring holds the txs before our fill's)
    pub(super) fn bh90_fill(&mut self, rec: &mut serde_json::Value, t: &pl::Trade) {
        self.bh90.n_fills += 1;
        rec["behind"] = match self.bh90.book.tag(&t.mint, t.s, t.i, t.p_pre(), &self.user) { Some(g) => g.json(), None => serde_json::Value::Null };
    }
    /// an arm's own paper record of a single dump at (slot, idx): the tag of a buy right behind it
    pub(super) fn bh90_paper(&mut self, rec: &mut serde_json::Value, mint: &Pk, slot: u64, idx: u32) {
        self.bh90.n_papers += 1;
        let b = &self.bh90.book;
        rec["behind"] = match b.price_after(mint, slot, idx).and_then(|p| b.tag(mint, slot, idx + 1, p, &self.user)) { Some(g) => g.json(), None => serde_json::Value::Null };
    }
    pub(super) fn bh90_fs(&self) -> Option<serde_json::Value> { self.bh90.used.then(|| serde_json::json!({K_MODE: if self.bh90.on { "on" } else { "off" }})) }
    pub(super) fn bh90_finish(&self) -> Option<serde_json::Value> {
        let b = &self.bh90;
        b.used.then(|| serde_json::json!({K_MODE: if b.on { "on" } else { "off" }, "fills_tagged": b.n_fills, "papers_tagged": b.n_papers, "events": b.n_events, "tokens": b.book.tokens(), "overflow": b.book.ovf, "ctl_errors": b.ctl_errors}))
    }
}
