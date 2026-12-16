// =====================================================================================================================
// dip79 "buy_alt": the T2 / re-arm tries compiled with ONE static address lookup table that holds the buy's fixed accounts, and the
// landing A/B that measures what a table does to how fast our buys land ("buy_alt_ab"). The pure part (which addresses, the table's
// state, the checks, the view) is src/buy_alt.rs; the tool that creates the table is src/bin/buyalt_ops.rs (ops/guard/BUY_ALT.md).
//
// WHY: a guard try with 8 holder floors is 1,231 of 1,232 bytes. The table moves 9 of its accounts (10 with the launch's buyback fee
// recipient) out of the message: 245 (276) bytes = 6 (7) more floors (test dip79_buy_bytes_table).
//
// HOT KEYS (the ledger control file; own reader every ~10 s on the file's mtime). NEITHER KEY IN THE FILE = dip78 byte for byte:
// nothing runs (no state, no record, no field, no line, no status / run_end / filter-state part; the sender reads one atomic).
//   "buy_alt": null | "<base58 table address>"      absent / null = off.
//      A table address: the engine READS the table (getAccountInfo through the RPC role "alt": nothing is sent) and checks it
//      (arbx::buy_alt::Table::check): it exists, is owned by the lookup-table program, is NOT deactivated, holds EVERY required
//      address of OUR wallet, and its last extension is ROOTED: the read is at FINALIZED commitment and the extension must be
//      32 slots behind it (arbx::buy_alt::ROOT_MARGIN). A block producer resolves the table against its rooted bank: a try that
//      names a table extension it has not rooted is DROPPED WITHOUT A TRACE although it passes simulation (measured on a local
//      validator, ops/guard/rehearsal_v05_localnet.txt). So a table created a few seconds ago is refused ("usable only from
//      finalized slot N") and switched on by the 30 s re-read once it is. Then every T2 / re-arm try is compiled with the table:
//      `compile_v0(user, ixs, bh, &[table view], &[tip])`.
//      REFUSED ALOUD, AND THE TRIES STAY AS THEY ARE (no table), when the read fails, the account is missing / not a table /
//      deactivated / lacks an address, or the run's loaded-data limit would not cover it: presend_live_ledger_mode {ok: false, key:
//      "buy_alt", err, dip79: true} + "PRESEND LIVE LEDGER MODES dip79: "buy_alt" REFUSED (..)". An RPC failure is retried every
//      30 s; a table that is not frozen is re-read every 30 s (a frozen one every 10 min) and switched OFF aloud the moment it reads
//      deactivated / changed for the worse; an RPC error on a re-read changes nothing.
//      Never from the table: a signer, the program of a top-level instruction, the tip account (kept static), anything per token
//      (the mint, the curve and its accounts, our token account, the holder floor accounts): the engine's view of the table holds
//      only the fixed list + the launch's own buyback fee recipient.
//      Which tries: T2 and re-arm windows' real tries, base sender and send-profile (v3) copies. Not: probes, PRE-DL7 / HM1 / MH1 /
//      BT / WF1 / PF1 / MC1 / SCH / LEADCOPY / MC2 tries, a profile's lean tries and setups.
//      The loaded-accounts data size: a table adds 8,312 bytes (SIMD-0186: 8,248 + 64) to what a transaction loads. A try whose
//      SetLoadedAccountsDataSizeLimit would not cover the fixed accounts (measured on chain at start, speed16) + 64 KiB + the table
//      goes WITHOUT the table (counted, "alt": false, one warning); a run whose own --loaded-data-limit is that small is refused the key.
//   "buy_alt_ab": "off" | "on"      absent = off. on (with a usable table): the windows whose id has bit 1 set (id mod 4 = 2, 3)
//      send WITH the table, the others WITHOUT (dip78's bytes). Bit 1, not parity: the engine's other A/B tests split on parity (odd
//      / even), so the two halves here are balanced over each of them. They are our normal tries: the measurement costs nothing.
// RECORDS (only with a usable table): presend_attempt, presend_attempt_land and presend_live_fill of T2 / re-arm tries carry
// "alt": true | false; a `buy_alt_table` record at every load / refusal / switch-off; the status part and run_end "dip79_buy_alt"
// carry the A/B table (tries, landed, same slot, median block index, fills, per arm).
// WITH THE TABLE THE SIZE LOOP FITS MORE FLOORS BY ITSELF (ps43_guard::try_ixs_k79 measures the message with the table).
// =====================================================================================================================
use super::*;
use super::ps55_mh1::Kv;
use arbx::buy_alt as ba;
use std::collections::VecDeque;
use std::sync::atomic::AtomicBool;

pub const NAME: &str = "BUY-ALT";
pub const K_ALT: &str = "buy_alt";
pub const K_AB: &str = "buy_alt_ab";
pub const CTL_EVERY: Duration = Duration::from_secs(10);
/// re-read of a table that is not frozen / the retry after an RPC failure; of a frozen table
pub const RECHECK: Duration = Duration::from_secs(30);
pub const RECHECK_FROZEN: Duration = Duration::from_secs(600);
const MARK_MAX: usize = 60_000;
const IDX_MAX: usize = 20_000;

// ---------------------------------------------------------------------------------------------------------------- the sender's view
/// the table as the sender uses it
pub struct AltLive {
    pub view: ba::View,
    /// "buy_alt_ab": on
    pub ab: bool,
    /// a try's loaded-data limit must be at least this to take the table
    pub ll_need: u64,
}
/// one atomic for the sender while no table is in use (nothing else is read)
static ALT_ON: AtomicBool = AtomicBool::new(false);
static ALT_LIVE: Mutex<Option<Arc<AltLive>>> = Mutex::new(None);
fn live_put(x: Option<Arc<AltLive>>) { ALT_ON.store(x.is_some(), Ordering::Relaxed); *ALT_LIVE.lock().unwrap() = x; }
/// THE A/B RULE (pure): the windows whose id has bit 1 set carry the table
#[inline]
pub fn ab_table(w_id: u64) -> bool { (w_id >> 1) & 1 == 1 }
/// the sender's counts: tries with the table, without it by the A/B, without it for their loaded-data limit
static ALT_N: [AtomicU64; 3] = [AtomicU64::new(0), AtomicU64::new(0), AtomicU64::new(0)];
/// the marked tries for the main loop's landing / fill records: signature -> compiled with the table; bounded
type Marks = (FxHashMap<[u8; 64], bool>, VecDeque<[u8; 64]>);
static MARKS: Mutex<Option<Marks>> = Mutex::new(None);

/// what the sender decided for one T2 / re-arm try
pub struct Try79 { pub live: Arc<AltLive>, /// compiled with the table
    pub table: bool }
/// THE SENDER: the table for a T2 / re-arm try of window `w_id` whose instructions carry the loaded-data limit `ll` (None: no table
/// in use: the try is dip78's and its records get no field). `kind_ok`: the try is one the table covers (evaluated only with a table)
#[inline]
pub fn for_try(w_id: u64, ll: Option<u32>, kind_ok: impl FnOnce() -> bool) -> Option<Try79> {
    if !ALT_ON.load(Ordering::Relaxed) { return None; }
    if !kind_ok() { return None; }
    let live = ALT_LIVE.lock().unwrap().clone()?;
    let table = if live.ab && !ab_table(w_id) { ALT_N[1].fetch_add(1, Ordering::Relaxed); false }
        else if ll.is_some_and(|l| (l as u64) < live.ll_need) { ALT_N[2].fetch_add(1, Ordering::Relaxed); false }
        else { ALT_N[0].fetch_add(1, Ordering::Relaxed); true };
    Some(Try79 { live, table })
}
impl Try79 {
    /// the lookup table view this try is compiled with (None: without the table)
    #[inline]
    pub fn alt(&self, buyback: &Pk) -> Option<&build::Alt> { self.table.then(|| self.live.view.for_buyback(buyback)) }
    /// the try went out (or was built, dry): its mark for the landing / fill records, the record's field
    pub fn note(&self, sig: &[u8; 64], rec: &mut serde_json::Value) {
        rec["alt"] = self.table.into();
        let mut g = MARKS.lock().unwrap();
        let (m, q) = g.get_or_insert_with(Default::default);
        if m.insert(*sig, self.table).is_none() { q.push_back(*sig); }
        while q.len() > MARK_MAX { if let Some(k) = q.pop_front() { m.remove(&k); } }
    }
}
/// tests: the sender's statics back to "no table"
#[cfg(test)]
pub fn test_reset() {
    ALT_ON.store(false, Ordering::Relaxed);
    *ALT_LIVE.lock().unwrap_or_else(|e| e.into_inner()) = None;
    for c in &ALT_N { c.store(0, Ordering::Relaxed); }
    *MARKS.lock().unwrap_or_else(|e| e.into_inner()) = None;
}
/// was this try marked -> compiled with the table
pub fn mark_of(sig: &[u8; 64]) -> Option<bool> { MARKS.lock().unwrap().as_ref().and_then(|m| m.0.get(sig).copied()) }
fn tries_n() -> [u64; 3] { [0, 1, 2].map(|i| ALT_N[i].load(Ordering::Relaxed)) }

// ---------------------------------------------------------------------------------------------------------------- the keys
#[derive(Debug, PartialEq)]
pub struct Ctl { pub table: Kv<Option<Pk>>, pub ab: Kv<bool>, pub errs: Vec<(&'static str, String)>, pub any: bool }
pub fn ctl_parse(b: &[u8]) -> std::result::Result<Ctl, String> {
    let v: serde_json::Value = serde_json::from_slice(b).map_err(|e| format!("bad JSON: {e}"))?;
    let o = v.as_object().ok_or("not an object")?;
    let mut errs: Vec<(&'static str, String)> = Vec::new();
    let table = match o.get(K_ALT) {
        None => Kv::Absent,
        Some(x) if x.is_null() => Kv::Val(None),
        Some(x) => match x.as_str().and_then(|s| bs58::decode(s.trim()).into_vec().ok()).and_then(|v| <[u8; 32]>::try_from(v).ok()).filter(|k| *k != [0u8; 32]) {
            Some(k) => Kv::Val(Some(k)),
            None => { errs.push((K_ALT, format!("\"{K_ALT}\": {x} (null | the base58 address of the lookup table)"))); Kv::Bad }
        },
    };
    let ab = match o.get(K_AB) {
        None => Kv::Absent,
        Some(x) if x.is_null() => Kv::Absent,
        Some(x) => match x.as_str() { Some("on") => Kv::Val(true), Some("off") => Kv::Val(false), _ => { errs.push((K_AB, format!("\"{K_AB}\": {x} (off | on)"))); Kv::Bad } },
    };
    // null alone is "off": only a table address, an A/B value or a refused value makes the keys speak
    let any = matches!(table, Kv::Val(Some(_)) | Kv::Bad) || ab != Kv::Absent;
    Ok(Ctl { table, ab, errs, any })
}

/// why a read of the table did not give a usable one
#[derive(Clone, Debug, PartialEq)]
pub enum Bad {
    /// the RPC did not answer: retried; an already loaded table stays
    Rpc(String),
    /// the answer says the table cannot be used: refused / switched off
    Table(String),
}
/// where the table stands
#[derive(Clone, Debug, PartialEq)]
pub enum St { Off, Reading, On, Refused(String) }

/// ONE READ of the table (getAccountInfo through the RPC role "alt": primary and fallback raced; nothing is sent) -> (the table, the
/// slot the answer is from). FINALIZED commitment: what the engine sees is rooted (the block producers' view; ba::Table::active_len)
pub async fn fetch(rpc: &rpc::Rpc, table: Pk) -> std::result::Result<(ba::Table, u64), Bad> {
    use base64::Engine as _;
    let v = call2(rpc, "getAccountInfo(alt)", serde_json::json!([b58(&table), { "encoding": "base64", "commitment": "finalized" }])).await
        .map_err(|e| Bad::Rpc(redact(&format!("{e:#}")).chars().take(200).collect()))?;
    let slot = v["context"]["slot"].as_u64().unwrap_or(0);
    if v["value"].is_null() { return Err(Bad::Table(format!("the account {} does not exist (missing, or closed)", b58(&table)))); }
    let owner: Pk = v["value"]["owner"].as_str().and_then(|s| bs58::decode(s).into_vec().ok()).and_then(|v| <[u8; 32]>::try_from(v).ok()).ok_or_else(|| Bad::Rpc("no owner in the answer".into()))?;
    let data = base64::engine::general_purpose::STANDARD.decode(v["value"]["data"][0].as_str().unwrap_or("")).map_err(|_| Bad::Rpc("the account data does not decode".into()))?;
    ba::Table::parse(table, &owner, &data).map(|t| (t, slot)).map_err(Bad::Table)
}

/// one arm of the landing A/B (the main loop's counts)
#[derive(Clone, Debug, Default)]
pub struct AbCell { pub landed: u64, pub unseen: u64, pub same_slot: u64, pub fills: u64, pub idx: VecDeque<u32> }
impl AbCell {
    fn median_idx(&self) -> Option<u32> {
        if self.idx.is_empty() { return None; }
        let mut v: Vec<u32> = self.idx.iter().copied().collect();
        v.sort_unstable();
        Some(v[v.len() / 2])
    }
    fn json(&self, tries: u64) -> serde_json::Value {
        serde_json::json!({"tries": tries, "landed": self.landed, "unseen": self.unseen, "same_slot": self.same_slot,
            "same_slot_pct": if self.landed > 0 { serde_json::json!((self.same_slot as f64 / self.landed as f64 * 1000.0).round() / 10.0) } else { serde_json::Value::Null },
            "median_idx": self.median_idx(), "fills": self.fills})
    }
}

pub struct Alt79 {
    pub ctl: Option<(String, Option<std::time::SystemTime>, Instant)>,
    pub used: bool,
    /// the key's table (None: off) and the A/B switch
    pub want: Option<Pk>, pub ab: bool,
    pub st: St,
    /// the last good read: the table and its slot; the optional readonly addresses its view was built with
    pub table: Option<(ba::Table, u64)>, pub ro_extra: Vec<Pk>,
    pub fres: Arc<Mutex<Option<std::result::Result<(ba::Table, u64), Bad>>>>,
    pub reading: bool, pub next_read: Option<Instant>,
    pub reads: u64, pub read_errs: u64, pub loads: u64, pub refusals: u64, pub ctl_changes: u64, pub ctl_errors: u64,
    /// the landing A/B: [without the table, with it]
    pub cells: [AbCell; 2],
    warned_ll: bool,
}
impl Default for Alt79 {
    fn default() -> Alt79 {
        Alt79 { ctl: None, used: false, want: None, ab: false, st: St::Off, table: None, ro_extra: Vec::new(), fres: Arc::new(Mutex::new(None)), reading: false, next_read: None,
            reads: 0, read_errs: 0, loads: 0, refusals: 0, ctl_changes: 0, ctl_errors: 0, cells: Default::default(), warned_ll: false }
    }
}
impl Alt79 {
    pub fn state(&self) -> Vec<(&'static str, serde_json::Value)> {
        vec![(K_ALT, self.want.map(|k| b58(&k)).into()), (K_AB, (if self.ab { "on" } else { "off" }).into())]
    }
    pub fn is_on(&self) -> bool { self.st == St::On }
    fn st_word(&self) -> String {
        match &self.st { St::Off => "OFF".into(), St::Reading => "reading the table (the tries stay without it)".into(), St::On => "ON".into(), St::Refused(e) => format!("REFUSED ({e}): the tries stay without a table") }
    }
    pub fn meaning(&self) -> String {
        match self.want {
            None => format!("{NAME} OFF: every try as dip78{}", if self.ab { " | buy_alt_ab on has nothing to alternate without a table" } else { "" }),
            Some(k) => format!("{NAME} {} {}: T2 / re-arm tries are compiled with the lookup table (the buy's fixed accounts by index; the tip account, the per-token accounts and the holder floors stay static){}",
                b58(&k), self.st_word(), if self.ab { " | A/B ON: windows with id mod 4 = 2, 3 WITH the table, the others without; every try / landing / fill record says \"alt\"" } else { "" }),
        }
    }
}

/// the loaded-data limit a try needs to take the table: the buy's fixed accounts as measured on chain at start (speed16's check) + its
/// per-transaction allowance + the table; without that measurement the smallest limit the engine accepts at all (13 MiB: the largest
/// measured buy, 12,520,412 B, + the table's 8,312 stays 1.1 MB under it)
pub fn ll_need() -> u64 { speed16::ll_fixed_sum().map_or(speed16::LL_MIN, |s| s + speed16::LL_PER_TX + ba::LOADED_BYTES) }

impl PsLive {
    pub(super) fn alt79_start(&mut self) {
        if !ps79_cx2::test_hold() {
            live_put(None);
            for c in &ALT_N { c.store(0, Ordering::Relaxed); }
            *MARKS.lock().unwrap() = None;
        }
        self.alt79 = Alt79 { ctl: self.cfg.ledger_ctl.clone().map(|p| (p, None, Instant::now())), ..Default::default() };
        self.alt79_ctl_check(true);
    }
    fn alt79_out(&mut self, ok: bool, j: serde_json::Value, l: String) {
        let mut r = j;
        r["ev"] = "presend_live_ledger_mode".into(); r["ok"] = ok.into(); r["dip79"] = r.get("dip79").cloned().unwrap_or(true.into()); r["t"] = arbx::feeds::clock::now_ns().into();
        self.rec(r);
        self.line(l);
    }
    pub(super) fn alt79_ctl_check(&mut self, force: bool) {
        let Some((path, mt0, at)) = self.alt79.ctl.clone() else { return };
        if force || at.elapsed() >= CTL_EVERY {
            let mt = std::fs::metadata(&path).and_then(|m| m.modified()).ok();
            if let Some(c) = self.alt79.ctl.as_mut() { c.2 = Instant::now(); }
            if force || mt != mt0 {
                if let Some(c) = self.alt79.ctl.as_mut() { c.1 = mt; }
                let got = match std::fs::read(&path) { Ok(b) => ctl_parse(&b), Err(e) if e.kind() == std::io::ErrorKind::NotFound => ctl_parse(b"{}"), Err(e) => Err(e.to_string()) };
                self.alt79_apply(got, &path);
            }
        }
    }
    /// apply the keys
    pub(super) fn alt79_apply(&mut self, got: std::result::Result<Ctl, String>, path: &str) {
        let Ok(c) = got else { return };
        if c.any { self.alt79.used = true; }
        if !self.alt79.used { return; }
        for (k, e) in c.errs.clone() {
            self.alt79.ctl_errors += 1;
            self.alt79_out(false, serde_json::json!({"key": k, "err": e, "path": path}), format!("  PRESEND LIVE LEDGER MODES dip79: \"{k}\" REFUSED ({e}): the old value stays"));
        }
        let was = self.alt79.state();
        let x = &mut self.alt79;
        let want = match c.table { Kv::Absent => None, Kv::Val(v) => v, Kv::Bad => x.want };
        let ab = match c.ab { Kv::Absent => false, Kv::Val(v) => v, Kv::Bad => x.ab };
        let table_changed = want != x.want;
        let ab_changed = ab != x.ab;
        x.want = want; x.ab = ab;
        let now_s = self.alt79.state();
        let ch: Vec<usize> = (0..now_s.len()).filter(|i| was[*i].1 != now_s[*i].1).collect();
        if table_changed {
            // another table (or none): the tries leave the old one AT ONCE; a new one is used only after its read and check
            live_put(None);
            let x = &mut self.alt79;
            x.table = None; x.reading = false; x.next_read = None;
            *x.fres.lock().unwrap() = None;
            x.st = if x.want.is_some() { St::Reading } else { St::Off };
        }
        if !ch.is_empty() {
            self.alt79.ctl_changes += 1;
            let obj = |s: &[(&'static str, serde_json::Value)]| serde_json::Value::Object(ch.iter().map(|i| (s[*i].0.to_string(), s[*i].1.clone())).collect());
            let what = ch.iter().map(|i| format!("{} {} -> {}", was[*i].0, was[*i].1, now_s[*i].1)).collect::<Vec<_>>().join(", ");
            let m = self.alt79.meaning();
            self.alt79_out(true, serde_json::json!({"dip79": obj(&now_s), "was": {"dip79": obj(&was)}, "path": path}), format!("  PRESEND LIVE LEDGER MODES dip79: {what} ({path}) | {m}"));
        }
        if table_changed && self.alt79.want.is_some() { self.alt79_read(); }
        else if ab_changed && self.alt79.is_on() { self.alt79_publish(); }
    }

    /// start one read of the wanted table (the answer is taken in the tick)
    fn alt79_read(&mut self) {
        let Some(table) = self.alt79.want else { return };
        if self.alt79.reading { return; }
        self.alt79.reading = true;
        self.alt79.reads += 1;
        *self.alt79.fres.lock().unwrap() = None;
        let (rpc, res) = (self.rpc.clone(), self.alt79.fres.clone());
        match tokio::runtime::Handle::try_current() {
            Ok(h) => { h.spawn(async move { let r = fetch(&rpc, table).await; *res.lock().unwrap() = Some(r); }); }
            Err(_) => { *res.lock().unwrap() = Some(Err(Bad::Rpc("no async runtime for the read".into()))); }
        }
    }
    /// the optional readonly addresses the view takes when the table holds them: the guard allowlist in force (CROWDEXIT's key)
    fn alt79_ro(&self) -> Vec<Pk> { self.cx68.allowlist.into_iter().chain(self.cx2.allowlist).fold(Vec::new(), |mut v, k| { if !v.contains(&k) { v.push(k); } v }) }
    /// the sender's view from the last good read (the table checked for OUR wallet); Err: the refusal
    fn alt79_publish(&mut self) -> bool {
        let Some((t, slot)) = self.alt79.table.clone() else { return false };
        let ro = self.alt79_ro();
        let need = ll_need();
        let r = ba::View::new(&t, &self.user, &ro, slot).and_then(|v| match speed16::loaded_limit() {
            Some(l) if (l as u64) < need => Err(format!("the run's --loaded-data-limit {l} is below {need} = the buy's fixed accounts + 64 KiB + the table's {} B: a try with the table could fail MaxLoadedAccountsDataSizeExceeded", ba::LOADED_BYTES)),
            _ => Ok(v),
        });
        match r {
            Ok(view) => {
                self.alt79.ro_extra = ro;
                self.alt79.st = St::On;
                // our own tries name the table: the feeds' lookup cache resolves them from the start
                crate::altc::insert(t.key, t.addrs.clone());
                live_put(Some(Arc::new(AltLive { view, ab: self.alt79.ab, ll_need: need })));
                true
            }
            Err(e) => { self.alt79_refuse(e); false }
        }
    }
    fn alt79_refuse(&mut self, e: String) {
        let was_on = self.alt79.is_on();
        live_put(None);
        // the same refusal again (a re-read that says the same): said once
        let text: String = e.chars().take(400).collect();
        if self.alt79.st == St::Refused(text.clone()) { return; }
        self.alt79.refusals += 1;
        self.alt79.ctl_errors += 1;
        self.alt79.st = St::Refused(text);
        let table = self.alt79.want.map(|k| b58(&k));
        self.rec(serde_json::json!({"ev": "buy_alt_table", "ok": false, "table": table, "err": e, "was_on": was_on, "t": arbx::feeds::clock::now_ns()}));
        self.alt79_out(false, serde_json::json!({"key": K_ALT, "err": e, "table": table}),
            format!("  PRESEND LIVE LEDGER MODES dip79: \"{K_ALT}\" REFUSED ({e}): {}", if was_on { "SWITCHED OFF, the tries go back to no table" } else { "the tries stay without a table" }));
    }
    /// (also the tests' hook) a read's answer
    pub(super) fn alt79_set_read(&mut self, r: std::result::Result<(ba::Table, u64), Bad>) {
        self.alt79.reading = false;
        let Some(want) = self.alt79.want else { return };
        match r {
            Ok((t, slot)) => {
                if t.key != want { return; }
                let first = !self.alt79.is_on();
                // finality does not go back: the same account answered by an RPC that is BEHIND (the role races two) keeps the
                // latest finalized slot it was seen at (else a lagging answer could un-root an extension and flip the table off)
                let slot = match &self.alt79.table { Some((pt, ps)) if *pt == t => slot.max(*ps), _ => slot };
                // changed: the account, or how much of it is usable (an extension that has now been rooted long enough)
                let changed = self.alt79.table.as_ref().is_none_or(|x| x.0 != t || x.0.active_len(x.1) != t.active_len(slot));
                // a frozen table IN USE is read again every 10 min; anything else (not frozen, refused, an extension still waiting
                // for its root margin) every 30 s
                let settled = t.frozen() && t.active_len(slot) == t.addrs.len();
                self.alt79.next_read = Some(Instant::now() + if settled { RECHECK_FROZEN } else { RECHECK });
                self.alt79.table = Some((t.clone(), slot));
                if !(first || changed) { return; }
                if !self.alt79_publish() { self.alt79.next_read = Some(Instant::now() + RECHECK); return; }
                self.alt79.loads += 1;
                let live = ALT_LIVE.lock().unwrap().clone();
                let Some(live) = live else { return };
                let v = &live.view;
                let bb: Vec<String> = v.with_bb.keys().map(b58).collect();
                let saved = v.base.index.len() * ba::SAVED_PER_ACCOUNT;
                self.rec(serde_json::json!({"ev": "buy_alt_table", "ok": true, "table": b58(&t.key), "slot": slot, "n_addrs": t.addrs.len(), "frozen": t.frozen(), "authority": t.authority.map(|a| b58(&a)),
                    "last_extended_slot": t.last_extended_slot, "taken": v.taken.iter().map(|(k, n, i)| serde_json::json!([n, b58(k), i])).collect::<Vec<_>>(), "other": bb, "ll_need": live.ll_need,
                    "ab": live.ab, "reload": !first, "t": arbx::feeds::clock::now_ns()}));
                self.line(format!("  {NAME} {}: table {} read at slot {slot} and checked for our wallet: {} addresses, {} taken by index ({}), {} other (a launch's buyback fee recipient among them is taken too); {}; a try saves up to {} - {} bytes; loaded-data limit needed >= {}{}",
                    if first { "ON" } else { "RELOADED" }, b58(&t.key), t.addrs.len(), v.taken.len(), v.taken.iter().map(|x| x.1).collect::<Vec<_>>().join(", "), v.with_bb.len(),
                    if t.frozen() { "FROZEN (it can never change or close)".to_string() } else { format!("NOT frozen (authority {}): re-read every {} s", t.authority.map(|a| b58(&a)).unwrap_or_default(), RECHECK.as_secs()) },
                    saved, ba::MSG_OVERHEAD, live.ll_need, if live.ab { " | A/B on" } else { "" }));
            }
            Err(Bad::Rpc(e)) => {
                self.alt79.read_errs += 1;
                self.alt79.next_read = Some(Instant::now() + RECHECK);
                // a table already in use stays (an RPC hiccup must not flip the tries' format); a first read is refused and retried
                if !self.alt79.is_on() && !matches!(&self.alt79.st, St::Refused(x) if x.starts_with("the table could not be read")) {
                    self.alt79_refuse(format!("the table could not be read ({e}); retried every {} s", RECHECK.as_secs()));
                }
            }
            Err(Bad::Table(e)) => {
                self.alt79.next_read = Some(Instant::now() + RECHECK);
                self.alt79.table = None;
                self.alt79_refuse(e);
            }
        }
    }

    /// the clock: the control file, a read's answer, the re-reads, the view's allowlist
    pub(super) fn alt79_tick(&mut self) {
        self.alt79_ctl_check(false);
        if !self.alt79.used { return; }
        let r = self.alt79.fres.lock().unwrap().take();
        if let Some(r) = r { self.alt79_set_read(r); }
        if self.alt79.want.is_none() { return; }
        if !self.alt79.reading && self.alt79.next_read.is_some_and(|t| Instant::now() >= t) { self.alt79.next_read = None; self.alt79_read(); }
        // the guard allowlist changed ("crowdexit_allowlist"): the view follows
        if self.alt79.is_on() && self.alt79_ro() != self.alt79.ro_extra { self.alt79_publish(); }
        if !self.alt79.warned_ll && ALT_N[2].load(Ordering::Relaxed) > 0 {
            self.alt79.warned_ll = true;
            self.line(format!("  {NAME} WARNING: tries whose own loaded-data limit is below {} go WITHOUT the table (\"alt\": false): raise that send profile's loaded_data_limit", ll_need()));
        }
    }

    fn alt79_cell(&mut self, table: bool) -> &mut AbCell { &mut self.alt79.cells[table as usize] }
    /// a landing record: the try's mark; the A/B's counts
    pub(super) fn alt79_land(&mut self, r: &mut serde_json::Value, sig: &[u8; 64]) {
        if !self.alt79.used { return; }
        let Some(table) = mark_of(sig) else { return };
        r["alt"] = table.into();
        let (slot, send_slot, idx) = (r["slot"].as_u64(), r["send_slot"].as_u64(), r["idx"].as_u64());
        let unseen = r["res"] == "unseen";
        let c = self.alt79_cell(table);
        if unseen { c.unseen += 1; return; }
        c.landed += 1;
        if slot.is_some() && slot == send_slot { c.same_slot += 1; }
        if let Some(i) = idx { c.idx.push_back(i.min(u32::MAX as u64) as u32); while c.idx.len() > IDX_MAX { c.idx.pop_front(); } }
    }
    /// a fill record (T2 / re-arm): the filling try's mark
    pub(super) fn alt79_fill(&mut self, rec: &mut serde_json::Value, sig: &[u8; 64]) {
        if !self.alt79.used { return; }
        let Some(table) = mark_of(sig) else { return };
        rec["alt"] = table.into();
        self.alt79_cell(table).fills += 1;
    }
    fn alt79_ab_json(&self) -> serde_json::Value {
        let t = tries_n();
        serde_json::json!({"with": self.alt79.cells[1].json(t[0]), "without": self.alt79.cells[0].json(t[1] + t[2])})
    }
    pub(super) fn alt79_fs(&self) -> Option<serde_json::Value> {
        self.alt79.used.then(|| {
            let mut m: serde_json::Map<String, serde_json::Value> = self.alt79.state().into_iter().map(|(k, v)| (k.to_string(), v)).collect();
            m.insert("state".into(), match &self.alt79.st { St::Off => "off".into(), St::Reading => "reading".into(), St::On => "on".into(), St::Refused(e) => format!("refused: {e}").into() });
            serde_json::Value::Object(m)
        })
    }
    pub(super) fn alt79_status(&self) -> String {
        let x = &self.alt79;
        if !x.used { return String::new(); }
        let t = tries_n();
        let cell = |c: &AbCell, tries: u64| format!("tries {tries} landed {} same-slot {} median idx {} fills {}", c.landed,
            if c.landed > 0 { format!("{:.0}%", c.same_slot as f64 / c.landed as f64 * 100.0) } else { "-".into() }, c.median_idx().map_or("-".to_string(), |i| i.to_string()), c.fills);
        format!(" | {NAME} {}{}: with the table: {} | without{}: {}{}", match x.want { Some(k) => format!("{} {}", &b58(&k)[..8], x.st_word()), None => "OFF".into() }, if x.ab { " A/B" } else { "" },
            cell(&x.cells[1], t[0]), if t[2] > 0 { format!(" ({} for their loaded-data limit)", t[2]) } else { String::new() }, cell(&x.cells[0], t[1] + t[2]),
            if x.read_errs > 0 { format!(" | table read errors {}", x.read_errs) } else { String::new() })
    }
    pub(super) fn alt79_finish(&self) -> Option<serde_json::Value> {
        let x = &self.alt79;
        if !x.used { return None; }
        let t = tries_n();
        Some(serde_json::json!({"name": NAME, "keys": serde_json::Value::Object(x.state().into_iter().map(|(k, v)| (k.to_string(), v)).collect()),
            "state": match &x.st { St::Off => "off".to_string(), St::Reading => "reading".into(), St::On => "on".into(), St::Refused(e) => format!("refused: {e}") },
            "frozen": x.table.as_ref().map(|t| t.0.frozen()), "tries_with": t[0], "tries_without_ab": t[1], "tries_without_ll": t[2], "ab": self.alt79_ab_json(),
            "reads": x.reads, "read_errs": x.read_errs, "loads": x.loads, "refusals": x.refusals, "ctl_changes": x.ctl_changes, "ctl_errors": x.ctl_errors}))
    }
}

#[cfg(test)]
#[path = "dip79_alt_tests.rs"]
mod dip79_alt_tests;
