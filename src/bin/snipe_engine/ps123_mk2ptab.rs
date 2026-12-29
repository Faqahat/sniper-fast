// =====================================================================================================================
// dip115 MARKHOR 2, THE POOLS' LOOKUP TABLE ("mk2p_table"): a pool buy with the seller check and a tip fits only through it (src/markhor_alt.rs: what is in it). Only this part's BUYS name it: no sale, no other arm.
//
//   "mk2p_table": "<its address>"  no default; not written = the pools cannot be live. Read only in a run whose start option allows the pools live, with "mk2_pools" log or live (getAccountInfo, as dip79's: nothing is sent).
// USED only when a FINALIZED read shows it switched on, holding exactly our list, its last addition 32 slots old. Read again every 30 s (one that can never change: every 10 min).
//   no answer yet, or still too young: no pool buy; the pools' "live" waits for it and says so
//   another content, switched off, gone, not a table: no pool buy; "live" is refused, or goes back to log, held, aloud
//   a read that fails or gives no answer in 10 s, also later in the run: no NEW pool buy until one succeeds (again after 5 s). The mode stays.
// A SALE NEVER WAITS FOR IT: sales are built without a table and fit with a tip.
// RECORDS  mk2_file {"what": "table"} at each change
// =====================================================================================================================
use super::ps79_alt::{self, Bad, RECHECK, RECHECK_FROZEN};
use super::*;
use arbx::buy_alt::Table;
use arbx::feeds::clock::now_ns;
use arbx::markhor_alt::{self, No};

const AGAIN: Duration = Duration::from_secs(5);
const SILENT: Duration = Duration::from_secs(10);
type Read = std::result::Result<(Table, u64), Bad>;
#[derive(Clone, Debug, PartialEq, Default)]
pub enum TSt { #[default]
    Off, Reading, On, Young(String), /// the RPC did not answer
    Blind(String), Bad(String) }
#[derive(Default)]
pub struct Tab { want: Option<Pk>, pub st: TSt, last: Option<(Table, u64)>, al: Option<Pk>, pub next: Option<Instant>, since: Option<Instant>, pub res: Arc<Mutex<Option<Read>>>, pub reads: u64, pub errs: u64, pub loads: u64 }
impl Tab {
    /// why the pools cannot go live now: (the reason, it comes by itself). A blind moment stops buys, not a live that is on
    pub fn no(&self, on: bool) -> Option<(String, bool)> { match &self.st { TSt::On => None, TSt::Blind(_) if on => None, TSt::Off => Some(("\"mk2p_table\" is not written".into(), false)), TSt::Reading => Some((format!("{WAITS} (being read)"), true)), TSt::Blind(e) | TSt::Young(e) => Some((format!("{WAITS} ({e})"), true)), TSt::Bad(e) => Some((format!("its lookup table cannot be used: {e}"), false)) } }
    pub fn json(&self) -> serde_json::Value { serde_json::json!({"table": self.want.map(|k| b58(&k)), "state": match &self.st { TSt::Off => "off", TSt::Reading => "reading", TSt::On => "on", TSt::Young(_) => "too young", TSt::Blind(_) => "no answer", TSt::Bad(_) => "refused" }, "why": match &self.st { TSt::Young(e) | TSt::Blind(e) | TSt::Bad(e) => Some(e.as_str()), _ => None }, "reads": self.reads, "read_errs": self.errs, "loads": self.loads, "slot": self.last.as_ref().map(|x| x.1)}) }
}
pub const WAITS: &str = "its lookup table is not ready yet";
impl PsLive {
    /// the key, the reads' answers, the next read. Called with every control file and every tick
    pub(super) fn mk2pt_tick(&mut self) {
        let want = self.mk2p.k.l.table.filter(|_| super::ps122_mk2plive::opened() && self.mk2p.on && self.mk2p.used);
        if want != self.mk2p.tab.want { *self.mk2p.lv.sh.tab.lock().unwrap_or_else(|e| e.into_inner()) = None; self.mk2p.tab = Tab { want, st: if want.is_some() { TSt::Reading } else { TSt::Off }, ..Default::default() }; if want.is_some() { self.mk2pt_read(); } }
        if want.is_none() { return; } let r = self.mk2p.tab.res.lock().unwrap_or_else(|e| e.into_inner()).take(); if let Some(r) = r { self.mk2p.tab.since = None; self.mk2pt_got(r); }
        if self.mk2p.tab.since.is_some_and(|t| t.elapsed() >= SILENT) { self.mk2p.tab.since = None; self.mk2p.tab.res = Arc::default(); self.mk2pt_got(Err(Bad::Rpc("no answer in 10 s".into()))); }
        // the guard's list of wallets became known: the wanted addresses are others
        if self.mk2p.tab.al != self.cx68.allowlist { if let Some(l) = self.mk2p.tab.last.clone() { self.mk2pt_got(Ok(l)); } }
        if self.mk2p.tab.since.is_none() && self.mk2p.tab.next.is_some_and(|t| Instant::now() >= t) { self.mk2pt_read(); }
    }
    fn mk2pt_read(&mut self) {
        let t = &mut self.mk2p.tab; let Some(table) = t.want else { return }; t.next = None; t.since = Some(Instant::now()); t.reads += 1; let (rpc, res) = (self.rpc.clone(), t.res.clone());
        match tokio::runtime::Handle::try_current() { Ok(h) => { h.spawn(async move { let r = ps79_alt::fetch(&rpc, table).await; *res.lock().unwrap_or_else(|e| e.into_inner()) = Some(r); }); } Err(_) => *res.lock().unwrap_or_else(|e| e.into_inner()) = Some(Err(Bad::Rpc("no async runtime for the read".into()))) }
    }
    /// (also the tests' hook) a read's answer
    pub(super) fn mk2pt_got(&mut self, r: Read) {
        let al = self.cx68.allowlist; let want = markhor_alt::list(&self.user, al); let t = &mut self.mk2p.tab; t.al = al;
        let (st, alt) = match r {
            Err(Bad::Rpc(e)) => { t.errs += 1; (TSt::Blind(e), None) } Err(Bad::Table(e)) => { t.last = None; (TSt::Bad(e), None) }
            Ok((x, slot)) => {
                // (finality does not go back: the same account from an RPC that is behind keeps the later slot)
                let slot = match &t.last { Some((y, s)) if *y == x => slot.max(*s), _ => slot }; t.last = Some((x.clone(), slot)); if Some(x.key) != t.want { return; }
                match markhor_alt::check(&x, &want, slot) { Ok(a) => (TSt::On, Some(a)), Err(No::Young(e)) => (TSt::Young(e), None), Err(No::Bad(e)) => (TSt::Bad(e), None) }
            }
        };
        let frozen = t.last.as_ref().is_some_and(|x| x.0.frozen()); t.next = Some(Instant::now() + match &st { TSt::On if frozen => RECHECK_FROZEN, TSt::Blind(_) => AGAIN, _ => RECHECK });
        // the live thread has it before a word is said; a sale never asks for it
        { let mut g = self.mk2p.lv.sh.tab.lock().unwrap_or_else(|e| e.into_inner()); if alt.is_none() || g.is_none() || t.st != TSt::On { *g = alt.map(Arc::new); } } let was = std::mem::replace(&mut t.st, st); let same = match (&was, &t.st) { (TSt::Blind(_), TSt::Blind(_)) => true, (a, b) => a == b }; if same { return; }
        let (key, n, st) = (t.want.map(|k| b58(&k)), t.last.as_ref().map(|x| x.0.addrs.len()), t.st.clone()); if st == TSt::On { t.loads += 1; let x = t.last.as_ref().unwrap().0.clone(); crate::altc::insert(x.key, x.addrs); }
        let mut j = self.mk2p.tab.json(); j["ev"] = "mk2_file".into(); j["part"] = "pools".into(); j["what"] = "table".into(); j["ok"] = (st == TSt::On).into(); j["t"] = now_ns().into(); self.rec(j); let key = key.unwrap_or_default();
        self.line(format!("  MK2 pools TABLE {key}: {}", match &st { TSt::On => format!("read (finalized) and exactly our list of {} addresses{}: the pools' buys can use it", n.unwrap_or(0), if frozen { ", it can never change" } else { "; read again every 30 s" }), TSt::Bad(e) => format!("CANNOT BE USED: {e}. No pool buy"), TSt::Young(e) => format!("not yet: {e}. No pool buy until then"), TSt::Blind(e) => format!("NO ANSWER ({e}): no new pool buy until a read succeeds; sales do not need it"), TSt::Off | TSt::Reading => String::new() }));
    }
}
#[cfg(test)]
#[path = "dip115_mk2ptab_tests.rs"]
mod dip115_mk2ptab_tests;
