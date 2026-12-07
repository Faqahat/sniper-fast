// =====================================================================================================================
// dip65 RUG GUARD (owner 7 Dec 2026 ~4:10 AM PKT): THE PURE PARTS (no clock, no I/O but the bytes handed in). The engine wrapper is
// src/bin/snipe_engine/ps65_rg.rs (hot keys, records); the offline parity replay is src/bin/rugguard_replay.rs. Both run THIS code.
// Spec (what was tested, one to one): ~/sniper-studies/sniper-rugguard-1207/BUILD_NOTE.md and
// ~/sniper-studies/sniper-fleetrisk-1205/out/BUILD_NOTE.md sections 1-3.
//
// RULE A (re-arm arm time only): skip when A1 or A2.
//   A1  FGN >= fgn_min (10). Over the mint's successful pump.fun curve trades seen so far (the engine: every trade before the re-arm's
//       arm; the study: slots strictly before arm_slot): a QUALIFYING wallet bought in exactly 1 tx, sold in 0, holds 0 < bal < 3e13 raw
//       (3% of 1e15), is not the creator and not ours. Its FINGERPRINT = its single buy tx's (cu_price, tip family, tip lamports):
//       cu_price = the (last) top-level SetComputeUnitPrice or none; tip = the LARGEST SOL amount the tx sends to one known tip account
//       (the collector's tip map; an account starting "noz" not in the map = family "its first 5 characters", as the collector / study).
//       No CU price and no tip = no fingerprint (no group); the MASS fingerprints (a list, from the control file) join no group.
//       FGN = the largest group's wallet count (ties: the larger summed balance, then the smaller key); FGP = its balance in % (log).
//   A2  the dumper's FIRST buy of the mint was in the mint's creation slot in a tx whose (SetComputeUnitPrice, SetComputeUnitLimit) is
//       one of launch_fp ([[35000, 260000]]). The tip does not matter.
//   A3  (LOG ONLY) known_n = wallets holding the mint now that were members of the largest group at an earlier arm with FGN >= fgn_min.
// RULE B (log only): small_floor from a cascade verdict's "set": n = members not the trigger with 0.5 <= sign_pct < 3.0, below = those
//   with land_pct < 0.9 x sign_pct; would_abort = below >= 2.
// RULE C (log only): nohist = the re-arm arm record's r5.wh_dumps == 0.
//
// BALANCES / COUNTS: from trade events only (buy + tokens, sell - tokens); several events of one wallet and one side in one tx = ONE buy
// (sell) tx. Our wallets are never counted. A tx that failed is never fed in.
// TIPS THE ENGINE CANNOT SEE: the engine reads the tip from the tx's own TOP-LEVEL System transfers (static keys or the feed's resolved
// lookup addresses). A tip paid through a program CPI is invisible before execution: that buy's fingerprint has no tip (the study
// read tips from balance changes and would see it). The engine says so in its start line; it never guesses a tip.
// =====================================================================================================================
use crate::tx::{Pk, Tx};
use rustc_hash::{FxHashMap, FxHashSet};
use std::collections::VecDeque;

/// the supply base (raw, 6 decimals) and the 3% line
pub const SUPPLY: f64 = 1e15;
pub const BIG3: i64 = 30_000_000_000_000;
/// the study's two wallets (BUILD_NOTE fleetrisk 2: never counted); the engine adds its own run wallet
pub const OURS: [&str; 2] = ["EPykqBmDben82cergeTnyhu78ernNeoJ3nhFFRnQYK4x", "EgxfYgEbruk94yjiWrMa9ex8fS3jeQFLwkrkHg3BtdtR"];
/// a mint's state is dropped this many slots after its create (a re-arm arms at most 141 + 3 + its gap slots after the create)
pub const TRACK_SLOTS: u64 = 1_000;
/// memory bounds: tracked mints, wallets per mint (a new wallet past it is not tracked and the mint is marked "ovf"), the A3 set
pub const MAX_MINTS: usize = 50_000;
pub const MAX_WAL: usize = 16_384;
pub const MAX_KNOWN: usize = 100_000;

const SYS: Pk = [0u8; 32];

/// a tip family's name inline (<= 24 bytes, zero padded): Copy, hashable, no allocation
#[derive(Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Default)]
pub struct Fam([u8; 24]);
impl Fam {
    /// None: empty or longer than 24 bytes
    pub fn new(s: &str) -> Option<Fam> {
        let b = s.as_bytes();
        if b.is_empty() || b.len() > 24 { return None; }
        let mut f = [0u8; 24];
        f[..b.len()].copy_from_slice(b);
        Some(Fam(f))
    }
    pub fn as_str(&self) -> &str {
        let n = self.0.iter().position(|c| *c == 0).unwrap_or(24);
        std::str::from_utf8(&self.0[..n]).unwrap_or("?")
    }
}
impl std::fmt::Debug for Fam { fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result { write!(f, "{}", self.as_str()) } }

/// the collector's tip map: tip account -> family (`{"<b58 account>": "<family>", ...}`; /data/tapes/collect/tipmap.json)
#[derive(Clone, Debug, Default)]
pub struct TipMap { pub by: FxHashMap<Pk, Fam>, pub families: usize }
impl TipMap {
    pub fn from_json(b: &[u8]) -> Result<TipMap, String> {
        let v: serde_json::Value = serde_json::from_slice(b).map_err(|e| format!("bad JSON: {e}"))?;
        let o = v.as_object().ok_or("not an object {account: family}")?;
        let mut by = FxHashMap::default();
        let mut fams: FxHashSet<Fam> = FxHashSet::default();
        for (k, f) in o {
            let pk: Pk = bs58::decode(k).into_vec().ok().and_then(|x| x.try_into().ok()).ok_or_else(|| format!("{k}: not a 32-byte base58 account"))?;
            let fam = f.as_str().and_then(Fam::new).ok_or_else(|| format!("{k}: family {f} (a string of 1..24 bytes)"))?;
            by.insert(pk, fam);
            fams.insert(fam);
        }
        if by.is_empty() { return Err("no account".into()); }
        Ok(TipMap { by, families: fams.len() })
    }
    pub fn len(&self) -> usize { self.by.len() }
    pub fn is_empty(&self) -> bool { self.by.is_empty() }
    /// the family of a transfer's destination: the map's, else "noz..." accounts by their first 5 characters (the collector keeps
    /// every positive balance change on an account starting "noz"; the study names an unmapped one by its first 5 characters)
    pub fn fam(&self, k: &Pk) -> Option<Fam> {
        if let Some(f) = self.by.get(k) { return Some(*f); }
        // the accounts whose base58 starts "noz" are exactly the 32-byte values in [decode("noz" + 40 x "1"), decode("noz" + 40 x "z")]
        // (43 characters; a 44-character encoding never starts with a lower-case letter): a byte compare, no encode for every other account
        static NOZ: std::sync::LazyLock<(Pk, Pk)> = std::sync::LazyLock::new(|| {
            let d = |c: char| -> Pk { bs58::decode(format!("noz{}", c.to_string().repeat(40))).into_vec().ok().and_then(|v| v.try_into().ok()).unwrap_or([0xFF; 32]) };
            (d('1'), d('z'))
        });
        if *k < NOZ.0 || *k > NOZ.1 { return None; }
        let mut buf = [0u8; 64];
        let n = bs58::encode(k).onto(&mut buf[..]).unwrap_or(0);
        if n >= 5 && &buf[..3] == b"noz" { return std::str::from_utf8(&buf[..5]).ok().and_then(Fam::new); }
        None
    }
}

/// a transaction's fee settings as the rule reads them
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub struct TxFp { pub cu_price: Option<u64>, pub cu_limit: Option<u32>, pub tip: Option<(Fam, u64)> }

/// the fingerprint (cu_price, tip family, tip lamports)
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct Key { pub cu_price: Option<u64>, pub fam: Option<Fam>, pub lam: Option<u64> }
impl Key {
    /// no CU price and no tip: no fingerprint
    pub fn null(&self) -> bool { self.cu_price.is_none() && self.fam.is_none() }
    pub fn json(&self) -> serde_json::Value { serde_json::json!([self.cu_price, self.fam.map(|f| f.as_str().to_string()), self.lam]) }
    /// [cu_price | null, family | null, lamports | null] (the control file's mass list; the study's key)
    pub fn of_json(v: &serde_json::Value) -> Option<Key> {
        let a = v.as_array().filter(|a| a.len() == 3)?;
        let cu = if a[0].is_null() { None } else { Some(a[0].as_u64()?) };
        let fam = if a[1].is_null() { None } else { Some(Fam::new(a[1].as_str()?)?) };
        let lam = if a[2].is_null() { None } else { Some(a[2].as_u64()?) };
        if fam.is_some() != lam.is_some() { return None; }
        Some(Key { cu_price: cu, fam, lam })
    }
}
impl TxFp {
    pub fn key(&self) -> Key { Key { cu_price: self.cu_price, fam: self.tip.map(|t| t.0), lam: self.tip.map(|t| t.1) } }
}

/// THE ENGINE'S fingerprint of an executed tx: its ComputeBudget settings as the parser left them (a v1 tx carries none, as the
/// collector's read) and the largest amount it sends to one tip account in TOP-LEVEL System transfers (summed per account). `tips` None:
/// no tip map loaded (no tip read)
pub fn tx_fp(tx: &Tx, tips: Option<&TipMap>) -> TxFp {
    let (cu_price, cu_limit) = if tx.v1 { (None, None) } else { (tx.cu_price_micro, tx.cu_limit) };
    let mut tip: Option<(Fam, u64)> = None;
    if let Some(tm) = tips {
        // an account index past the static keys: the feed's resolved lookups (writable, then readonly), when it gave them
        let key = |i: usize| tx.keys.get(i).or_else(|| tx.loaded.as_ref().and_then(|(w, r)| { let j = i.checked_sub(tx.keys.len())?; w.get(j).or_else(|| r.get(j.checked_sub(w.len())?)) }));
        // (destination, its family, lamports summed): a tx sends to a few accounts at most
        let mut per: [(Pk, Fam, u64); 4] = [([0u8; 32], Fam::default(), 0); 4];
        let mut np = 0usize;
        for ix in &tx.ixs {
            if key(ix.program as usize) != Some(&SYS) || ix.data.len() < 12 || ix.data[..4] != [2, 0, 0, 0] { continue; }
            let Some(to) = ix.accounts.get(1).and_then(|a| key(*a as usize)) else { continue };
            let lam = u64::from_le_bytes(ix.data[4..12].try_into().unwrap());
            if let Some(p) = per[..np].iter_mut().find(|p| p.0 == *to) { p.2 = p.2.saturating_add(lam); continue; }
            let Some(f) = tm.fam(to) else { continue };
            if np < per.len() { per[np] = (*to, f, lam); np += 1; }
        }
        // the largest (the first one on a tie, as the study's max over the tx's tips)
        for p in &per[..np] { if p.2 > 0 && tip.is_none_or(|t| p.2 > t.1) { tip = Some((p.1, p.2)); } }
    }
    TxFp { cu_price, cu_limit, tip }
}

/// the rule's numbers (the control file's keys)
#[derive(Clone, Debug, PartialEq)]
pub struct Params { pub fgn_min: u32, pub launch_fp: Vec<(u64, u32)>, pub mass: Vec<Key> }
impl Default for Params {
    fn default() -> Params { Params { fgn_min: 10, launch_fp: vec![(35_000, 260_000)], mass: default_mass() } }
}
/// the tested mass fingerprints (fleetrisk BUILD_NOTE 2; ~/sniper-studies/sniper-fleetrisk-1205/data/mass_fp.json)
pub fn default_mass() -> Vec<Key> {
    let k = |cu: Option<u64>, f: Option<&str>, l: Option<u64>| Key { cu_price: cu, fam: f.and_then(Fam::new), lam: l };
    vec![k(None, Some("helius"), Some(10_000)), k(None, Some("helius"), Some(100_000)), k(None, Some("helius"), Some(1_000_000)), k(None, Some("lunar"), Some(1_000_000)), k(Some(500), None, None)]
}

/// a wallet's first buy: its slot and its tx's settings
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FirstBuy { pub slot: u64, pub fp: TxFp }

/// a wallet on a mint: buy / sell TXS, balance (raw, trade events only), the tx markers (one count per tx), its first buy
#[derive(Clone, Copy, Debug, Default)]
pub struct Wal { pub nb: u16, pub ns: u16, pub bal: i64, lb: u32, ls: u32, pub fb: Option<FirstBuy> }

/// a tracked mint: its creation slot and creator, its wallets; `nomap` = a first buy was taken while no tip map was loaded (its tips
/// unread: A1 is not judged on this mint), `ovf` = a wallet past MAX_WAL was not tracked
#[derive(Clone, Debug)]
pub struct MintSt { pub cslot: u64, pub creator: Pk, pub wal: FxHashMap<Pk, Wal>, pub nomap: bool, pub ovf: bool }

/// the verdict at a decision point
#[derive(Clone, Debug, PartialEq)]
pub struct Verdict {
    /// the mint was tracked from its create (false: nothing is judged, nothing is skipped)
    pub cov: bool,
    /// A1 judged (a tip map was loaded for every first buy of the mint)
    pub a1_judged: bool,
    pub fgn: u32, pub fgp: f64, pub key: Option<Key>,
    pub dumper_launch: bool,
    pub known_n: u32,
    pub a1: bool, pub a2: bool,
    /// the largest group's wallets (only when fgn >= fgn_min: A3's set learns them)
    pub members: Vec<Pk>,
    /// qualifying wallets (any fingerprint), wallets tracked
    pub q: u32, pub n_wal: u32,
}
impl Verdict {
    pub fn none() -> Verdict { Verdict { cov: false, a1_judged: false, fgn: 0, fgp: 0.0, key: None, dumper_launch: false, known_n: 0, a1: false, a2: false, members: Vec::new(), q: 0, n_wal: 0 } }
    pub fn would_skip(&self) -> bool { self.a1 || self.a2 }
    /// the records' "fleetra": {fgn, fgp, key, dumper_launch, known_n, would_skip, mode, a1, a2, cov}
    pub fn json(&self, mode: &str) -> serde_json::Value {
        if !self.cov {
            return serde_json::json!({"fgn": null, "fgp": null, "key": null, "dumper_launch": null, "known_n": null, "would_skip": false, "mode": mode, "a1": false, "a2": false, "cov": false});
        }
        let mut j = serde_json::json!({"fgn": if self.a1_judged { serde_json::json!(self.fgn) } else { serde_json::Value::Null },
            "fgp": if self.a1_judged { serde_json::json!((self.fgp * 1e4).round() / 1e4) } else { serde_json::Value::Null },
            "key": if self.a1_judged { self.key.map_or(serde_json::Value::Null, |k| k.json()) } else { serde_json::Value::Null },
            "dumper_launch": self.dumper_launch, "known_n": self.known_n, "would_skip": self.would_skip(), "mode": mode, "a1": self.a1, "a2": self.a2, "cov": true});
        if !self.a1_judged { j["a1_unjudged"] = "no_tipmap".into(); }
        j
    }
}

/// the counters of the state
#[derive(Clone, Debug, Default)]
pub struct Counts { pub creates: u64, pub trades: u64, pub tracked_trades: u64, pub first_buys: u64, pub evicted: u64, pub refused_creates: u64, pub ovf_wallets: u64, pub peak_mints: u64, pub peak_wallets: u64 }

/// THE STATE (per mint, from its create; bounded) and A3's set
#[derive(Clone, Debug, Default)]
pub struct Core {
    pub m: FxHashMap<Pk, MintSt>,
    q: VecDeque<(u64, Pk)>,
    txn: u32,
    pub ours: Vec<Pk>,
    pub known: FxHashSet<Pk>, kq: VecDeque<Pk>,
    pub c: Counts,
    wallets: u64,
}
impl Core {
    /// `ours`: the run's wallet(s); the study's two are always added
    pub fn new(ours: &[Pk]) -> Core {
        let mut o: Vec<Pk> = OURS.iter().filter_map(|s| bs58::decode(s).into_vec().ok().and_then(|v| v.try_into().ok())).collect();
        for k in ours { if !o.contains(k) { o.push(*k); } }
        Core { ours: o, ..Default::default() }
    }
    #[inline]
    pub fn is_ours(&self, k: &Pk) -> bool { self.ours.iter().any(|o| o == k) }
    pub fn mints(&self) -> usize { self.m.len() }
    pub fn wallets(&self) -> u64 { self.wallets }
    #[inline]
    pub fn tracked(&self, mint: &Pk) -> bool { self.m.contains_key(mint) }

    /// a create (a successful tx): the mint is tracked from here (a second create of a tracked mint changes nothing)
    pub fn create(&mut self, mint: Pk, slot: u64, creator: Pk) {
        self.c.creates += 1;
        if self.m.contains_key(&mint) { return; }
        if self.m.len() >= MAX_MINTS { self.c.refused_creates += 1; return; }
        self.m.insert(mint, MintSt { cslot: slot, creator, wal: FxHashMap::default(), nomap: false, ovf: false });
        self.q.push_back((slot, mint));
        self.c.peak_mints = self.c.peak_mints.max(self.m.len() as u64);
    }

    /// a new successful tx begins: its marker (one buy / sell count per wallet and side per tx)
    #[inline]
    pub fn begin_tx(&mut self) { self.txn = self.txn.wrapping_add(1); }

    /// ONE TRADE EVENT of the current tx (begin_tx first). `fp`: the tx's fingerprint, asked only for a wallet's first buy (lazily: once
    /// per tx by the caller); `mapped`: a tip map was loaded for it
    #[inline]
    pub fn trade(&mut self, mint: &Pk, user: &Pk, buy: bool, tok: u64, slot: u64, fp: &mut dyn FnMut() -> (TxFp, bool)) {
        self.c.trades += 1;
        let Some(m) = self.m.get_mut(mint) else { return };
        if self.ours.iter().any(|o| o == user) { return; }
        self.c.tracked_trades += 1;
        let txn = self.txn;
        let n = m.wal.len();
        let w = match m.wal.entry(*user) {
            std::collections::hash_map::Entry::Occupied(o) => o.into_mut(),
            std::collections::hash_map::Entry::Vacant(v) => {
                if n >= MAX_WAL { m.ovf = true; self.c.ovf_wallets += 1; return; }
                self.wallets += 1;
                self.c.peak_wallets = self.c.peak_wallets.max(self.wallets);
                v.insert(Wal { lb: txn.wrapping_sub(1), ls: txn.wrapping_sub(1), ..Default::default() })
            }
        };
        if buy {
            if w.lb != txn { w.lb = txn; w.nb = w.nb.saturating_add(1); }
            w.bal = w.bal.saturating_add(tok as i64);
            if w.fb.is_none() {
                let (f, mapped) = fp();
                w.fb = Some(FirstBuy { slot, fp: f });
                if !mapped { m.nomap = true; }
                self.c.first_buys += 1;
            }
        } else {
            if w.ls != txn { w.ls = txn; w.ns = w.ns.saturating_add(1); }
            w.bal = w.bal.saturating_sub(tok as i64);
        }
    }

    /// the old state out: every mint created more than TRACK_SLOTS slots before `slot`, or that `drop` names (a mint the engine no
    /// longer follows)
    pub fn sweep(&mut self, slot: u64, drop: &dyn Fn(&Pk) -> bool) {
        while let Some(&(s0, k)) = self.q.front() {
            if slot < s0 + TRACK_SLOTS { break; }
            self.q.pop_front();
            if let Some(m) = self.m.remove(&k) { self.wallets -= m.wal.len() as u64; self.c.evicted += 1; }
        }
        let gone: Vec<Pk> = self.m.keys().filter(|k| drop(k)).copied().collect();
        for k in gone { if let Some(m) = self.m.remove(&k) { self.wallets -= m.wal.len() as u64; self.c.evicted += 1; } }
        if self.q.len() > self.m.len() * 2 + 64 { let m = &self.m; self.q.retain(|(_, k)| m.contains_key(k)); }
    }
    /// everything out (the rule switched off)
    pub fn clear(&mut self) { self.m = FxHashMap::default(); self.q = VecDeque::new(); self.wallets = 0; }

    /// THE VERDICT on `mint` now, the re-arm's dumper `dumper`. `a1_on`: a tip map is loaded (else A1 is not judged)
    pub fn judge(&self, mint: &Pk, dumper: &Pk, p: &Params, a1_on: bool) -> Verdict {
        let Some(m) = self.m.get(mint) else { return Verdict::none() };
        let mut g: FxHashMap<Key, (u32, i64)> = FxHashMap::default();
        let mut q = 0u32;
        for (k, w) in &m.wal {
            if w.nb != 1 || w.ns != 0 || w.bal <= 0 || w.bal >= BIG3 || *k == m.creator { continue; }
            let Some(fb) = w.fb else { continue };
            q += 1;
            let key = fb.fp.key();
            if key.null() || p.mass.contains(&key) { continue; }
            let e = g.entry(key).or_insert((0, 0));
            e.0 += 1; e.1 += w.bal;
        }
        // the largest by count, then balance, then the smaller key (deterministic)
        let best = g.iter().max_by(|a, b| (a.1 .0, a.1 .1).cmp(&(b.1 .0, b.1 .1)).then_with(|| b.0.cmp(a.0))).map(|(k, v)| (*k, *v));
        let (fgn, bal, key) = best.map_or((0, 0, None), |(k, v)| (v.0, v.1, Some(k)));
        let a1_judged = a1_on && !m.nomap;
        let a1 = a1_judged && fgn >= p.fgn_min;
        let members: Vec<Pk> = if fgn >= p.fgn_min {
            m.wal.iter().filter(|(k, w)| w.nb == 1 && w.ns == 0 && w.bal > 0 && w.bal < BIG3 && **k != m.creator && w.fb.is_some_and(|f| Some(f.fp.key()) == key)).map(|(k, _)| *k).collect()
        } else { Vec::new() };
        let dumper_launch = m.wal.get(dumper).and_then(|w| w.fb).is_some_and(|f| f.slot == m.cslot && p.launch_fp.iter().any(|(cp, cl)| f.fp.cu_price == Some(*cp) && f.fp.cu_limit == Some(*cl)));
        let known_n = if self.known.is_empty() { 0 } else { m.wal.iter().filter(|(k, w)| w.bal > 0 && self.known.contains(*k)).count() as u32 };
        Verdict { cov: true, a1_judged, fgn, fgp: bal as f64 / SUPPLY * 100.0, key, dumper_launch, known_n, a1, a2: dumper_launch, members, q, n_wal: m.wal.len() as u32 }
    }

    /// A3 learns an arm's largest group (FGN >= fgn_min; bounded, oldest out)
    pub fn learn(&mut self, v: &Verdict) {
        for k in &v.members {
            if self.known.insert(*k) {
                self.kq.push_back(*k);
                while self.kq.len() > MAX_KNOWN { if let Some(o) = self.kq.pop_front() { self.known.remove(&o); } }
            }
        }
    }
}

/// RULE B from a cascade verdict's "set" (the record's own values): (n floored, below). None: no set array
pub fn small_floor(set: &serde_json::Value) -> Option<(u32, u32)> {
    let a = set.as_array()?;
    let (mut n, mut below) = (0u32, 0u32);
    for h in a {
        let (Some(sp), Some(lp)) = (h["sign_pct"].as_f64(), h["land_pct"].as_f64()) else { continue };
        if h["trig"].as_bool().unwrap_or(false) || !(0.5..3.0).contains(&sp) { continue; }
        n += 1;
        if lp < 0.9 * sp { below += 1; }
    }
    Some((n, below))
}
/// rule B's abort line
pub const B_MIN_BELOW: u32 = 2;

/// RULE C from a re-arm arm record's "r5": Some(wh_dumps == 0); None without an r5 value
pub fn nohist(r5: &serde_json::Value) -> Option<bool> { r5["wh_dumps"].as_u64().map(|d| d == 0) }

#[cfg(test)]
mod tests {
    use super::*;

    fn pk(i: u8) -> Pk { [i; 32] }
    fn fp(cu: Option<u64>, cl: Option<u32>, tip: Option<(&str, u64)>) -> TxFp { TxFp { cu_price: cu, cu_limit: cl, tip: tip.map(|(f, l)| (Fam::new(f).unwrap(), l)) } }

    #[test]
    fn rugguard_fam_and_key() {
        let f = Fam::new("svs_lightspeed_legacy").unwrap();
        assert_eq!(f.as_str(), "svs_lightspeed_legacy");
        assert!(Fam::new("").is_none() && Fam::new(&"x".repeat(25)).is_none());
        let k = Key::of_json(&serde_json::json!([null, "helius", 10000])).unwrap();
        assert_eq!(k.json(), serde_json::json!([null, "helius", 10000]));
        assert!(Key::of_json(&serde_json::json!([500, null, null])).is_some());
        assert!(Key::of_json(&serde_json::json!([500, "jito", null])).is_none(), "family without lamports");
        assert!(Key::of_json(&serde_json::json!([500, null])).is_none());
        assert!(Key { cu_price: None, fam: None, lam: None }.null());
        assert_eq!(default_mass().len(), 5);
    }

    #[test]
    fn rugguard_counts_per_tx_and_qualifying() {
        let mut c = Core::new(&[pk(0xEE)]);
        let (mint, cr) = (pk(1), pk(2));
        c.create(mint, 100, cr);
        let p = Params::default();
        let f1 = fp(Some(50_000), Some(200_000), Some(("astralane", 1_000_000)));
        // 11 wallets, one buy tx each (wallet 3 buys twice IN ONE TX: still one buy tx)
        for i in 0..11u8 {
            c.begin_tx();
            c.trade(&mint, &pk(10 + i), true, 1_000_000_000_000, 101, &mut || (f1, true));
            if i == 3 { c.trade(&mint, &pk(13), true, 1_000_000_000_000, 101, &mut || (f1, true)); }
        }
        let v = c.judge(&mint, &pk(99), &p, true);
        assert_eq!((v.fgn, v.a1, v.q), (11, true, 11));
        assert!((v.fgp - 1.2).abs() < 1e-9, "{}", v.fgp);
        assert_eq!(v.key, Some(f1.key()));
        // one sells: out (never back); one buys again in a NEW tx: out
        c.begin_tx(); c.trade(&mint, &pk(10), false, 1, 102, &mut || (f1, true));
        c.begin_tx(); c.trade(&mint, &pk(11), true, 5, 102, &mut || panic!("not a first buy"));
        let v = c.judge(&mint, &pk(99), &p, true);
        assert_eq!((v.fgn, v.a1), (9, false));
        // ours / the creator never count; a 3% bag never counts; a null fingerprint / a mass one never groups
        c.begin_tx(); c.trade(&mint, &pk(0xEE), true, 5, 103, &mut || panic!("ours"));
        c.begin_tx(); c.trade(&mint, &cr, true, 5, 103, &mut || (f1, true));
        c.begin_tx(); c.trade(&mint, &pk(40), true, 30_000_000_000_000, 103, &mut || (f1, true));
        for i in 0..12u8 { c.begin_tx(); c.trade(&mint, &pk(50 + i), true, 5, 103, &mut || (fp(None, Some(300_000), None), true)); }
        for i in 0..12u8 { c.begin_tx(); c.trade(&mint, &pk(70 + i), true, 5, 103, &mut || (fp(Some(500), Some(300_000), None), true)); }
        let v = c.judge(&mint, &pk(99), &p, true);
        assert_eq!((v.fgn, v.a1), (9, false), "{v:?}");
        // a group of 12 with a non-mass key -> A1
        for i in 0..12u8 { c.begin_tx(); c.trade(&mint, &pk(100 + i), true, 5, 104, &mut || (fp(Some(100_000), None, None), true)); }
        let v = c.judge(&mint, &pk(99), &p, true);
        assert_eq!((v.fgn, v.a1, v.key.unwrap().cu_price), (12, true, Some(100_000)));
        assert_eq!(v.members.len(), 12);
        // no tip map for one first buy: A1 not judged on the mint
        c.begin_tx(); c.trade(&mint, &pk(200), true, 5, 105, &mut || (TxFp::default(), false));
        let v = c.judge(&mint, &pk(99), &p, true);
        assert!(!v.a1_judged && !v.a1 && v.fgn == 12);
        assert!(!c.judge(&mint, &pk(99), &p, false).a1);
        // an untracked mint: not covered
        assert!(!c.judge(&pk(3), &pk(99), &p, true).cov);
    }

    #[test]
    fn rugguard_a2_launch_wallet() {
        let mut c = Core::new(&[]);
        let (mint, cr, d) = (pk(1), pk(2), pk(3));
        c.create(mint, 100, cr);
        let p = Params::default();
        c.begin_tx(); c.trade(&mint, &d, true, 5, 100, &mut || (fp(Some(35_000), Some(260_000), Some(("jito", 5))), true));
        c.begin_tx(); c.trade(&mint, &d, true, 5, 103, &mut || (fp(None, None, None), true));
        let v = c.judge(&mint, &d, &p, false);
        assert!(v.a2 && v.dumper_launch && v.would_skip() && !v.a1, "{v:?}");
        // not the create slot / another limit / no pair listed
        let mut c2 = Core::new(&[]);
        c2.create(mint, 100, cr);
        c2.begin_tx(); c2.trade(&mint, &d, true, 5, 101, &mut || (fp(Some(35_000), Some(260_000), None), true));
        assert!(!c2.judge(&mint, &d, &p, true).a2);
        let mut c3 = Core::new(&[]);
        c3.create(mint, 100, cr);
        c3.begin_tx(); c3.trade(&mint, &d, true, 5, 100, &mut || (fp(Some(35_000), Some(250_000), None), true));
        assert!(!c3.judge(&mint, &d, &p, true).a2);
        assert!(!c.judge(&mint, &d, &Params { launch_fp: vec![], ..Params::default() }, true).a2);
        // a dumper that never bought: false
        assert!(!c.judge(&mint, &pk(77), &p, true).a2);
    }

    #[test]
    fn rugguard_sweep_and_a3() {
        let mut c = Core::new(&[]);
        let p = Params::default();
        c.create(pk(1), 100, pk(2));
        c.create(pk(5), 600, pk(2));
        for i in 0..10u8 { c.begin_tx(); c.trade(&pk(1), &pk(10 + i), true, 5, 101, &mut || (fp(Some(7), None, None), true)); }
        let v = c.judge(&pk(1), &pk(99), &p, true);
        assert_eq!(v.members.len(), 10);
        c.learn(&v);
        // the same wallets on another mint: known_n
        for i in 0..4u8 { c.begin_tx(); c.trade(&pk(5), &pk(10 + i), true, 5, 601, &mut || (fp(Some(8), None, None), true)); }
        assert_eq!(c.judge(&pk(5), &pk(99), &p, true).known_n, 4);
        assert_eq!(c.wallets(), 14);
        c.sweep(100 + TRACK_SLOTS, &|_| false);
        assert!(!c.tracked(&pk(1)) && c.tracked(&pk(5)) && c.wallets() == 4);
        c.sweep(601, &|k| *k == pk(5));
        assert_eq!((c.mints(), c.wallets(), c.c.evicted), (0, 0, 2));
    }

    #[test]
    fn rugguard_small_floor_and_nohist() {
        let set = serde_json::json!([
            {"w": "a", "sign_pct": 6.5, "land_pct": 0.0, "trig": false},
            {"w": "b", "sign_pct": 2.9, "land_pct": 0.0, "trig": true},
            {"w": "c", "sign_pct": 1.8, "land_pct": 0.0, "trig": false},
            {"w": "d", "sign_pct": 1.6, "land_pct": 1.6, "trig": false},
            {"w": "e", "sign_pct": 0.5, "land_pct": 0.449, "trig": false},
            {"w": "f", "sign_pct": 3.0, "land_pct": 0.0, "trig": false},
            {"w": "g", "sign_pct": 0.4999, "land_pct": 0.0, "trig": false}]);
        assert_eq!(small_floor(&set), Some((3, 2)));
        assert_eq!(small_floor(&serde_json::json!([])), Some((0, 0)));
        assert_eq!(small_floor(&serde_json::Value::Null), None);
        assert_eq!(nohist(&serde_json::json!({"wh_dumps": 0})), Some(true));
        assert_eq!(nohist(&serde_json::json!({"wh_dumps": 3})), Some(false));
        assert_eq!(nohist(&serde_json::Value::Null), None);
    }

    // ---- THE STUDIES' FIXTURES (testdata/dip65: copies of ~/sniper-studies/sniper-rugguard-1207/out/fixtures and
    // ~/sniper-studies/sniper-fleetrisk-1205/out/fixtures; every value MEASURED from the tape) through the engine's rule code ----------
    fn td(p: &str) -> std::path::PathBuf { std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("testdata/dip65").join(p) }
    fn jf(p: &str) -> serde_json::Value { serde_json::from_slice(&std::fs::read(td(p)).unwrap_or_else(|e| panic!("{p}: {e}"))).unwrap() }
    fn pk_s(s: &str) -> Pk { bs58::decode(s).into_vec().unwrap().try_into().unwrap() }
    fn ou(v: &serde_json::Value) -> Option<u64> { v.as_u64() }

    /// one fixture's trades through Core (grouped into txs by (slot, idx), in order) -> the core, the mint
    fn feed(trades: &[serde_json::Value], mint: Pk, cslot: u64, creator: Pk, fp_of: &dyn Fn(&serde_json::Value) -> TxFp) -> Core {
        let mut c = Core::new(&[]);
        c.create(mint, cslot, creator);
        let mut last: Option<(u64, u64)> = None;
        for t in trades {
            let ty = t["type"].as_str().unwrap();
            if ty == "create" { continue; }
            let pos = (t["slot"].as_u64().unwrap(), t["idx"].as_u64().unwrap());
            if last != Some(pos) { c.begin_tx(); last = Some(pos); }
            let tok = t.get("tokens").or_else(|| t.get("tokens_raw")).and_then(|v| v.as_u64()).unwrap();
            let f = fp_of(t);
            c.trade(&mint, &pk_s(t["user"].as_str().unwrap()), ty == "buy", tok, pos.0, &mut || (f, true));
        }
        c
    }

    /// RULE A, the 9 rugguard fixtures: FGN, FGP, the key, the dumper's launch-wallet flag and the decision (skip = A1 or A2)
    #[test]
    fn rugguard_fixtures_rule_a() {
        let idx = jf("rugguard/index.json");
        let cr = jf("rugguard/creators.json");
        let p = Params::default();
        let mut n = 0;
        for x in idx.as_array().unwrap().iter().filter(|x| x[0] == "A") {
            let f = x[1].as_str().unwrap();
            let d = jf(&format!("rugguard/{f}"));
            let mint = pk_s(d["mint"].as_str().unwrap());
            let fp_of = |t: &serde_json::Value| TxFp { cu_price: ou(&t["cu_price"]), cu_limit: ou(&t["cu_limit"]).map(|l| l as u32),
                tip: t["tip_family"].as_str().map(|s| (Fam::new(s).unwrap(), t["tip_lamports"].as_u64().unwrap())) };
            let trades = d["trades"].as_array().unwrap();
            // the decision point: every trade in slots strictly before arm_slot (the fixture holds exactly those)
            let arm = d["decision_point"]["arm_slot"].as_u64().unwrap();
            assert!(trades.iter().all(|t| t["slot"].as_u64().unwrap() < arm), "{f}");
            let c = feed(trades, mint, d["creation_slot"].as_u64().unwrap(), pk_s(cr["creators"][f].as_str().unwrap()), &fp_of);
            let v = c.judge(&mint, &pk_s(d["dumper"].as_str().unwrap()), &p, true);
            let e = &d["expected"];
            assert_eq!(v.fgn as u64, e["FGN"].as_u64().unwrap(), "{f}: FGN");
            assert!((v.fgp - e["FGP"].as_f64().unwrap()).abs() < 0.006, "{f}: FGP {} vs {}", v.fgp, e["FGP"]);
            assert_eq!(v.key.map(|k| k.json()), Some(e["key"].clone()), "{f}: key");
            assert_eq!(v.dumper_launch, e["dumper_is_launch_wallet_35000_260000"].as_bool().unwrap(), "{f}: dumper launch wallet");
            assert_eq!(if v.would_skip() { "skip" } else { "arm" }, e["decision"].as_str().unwrap(), "{f}: decision");
            assert_eq!(v.a1, v.fgn >= 10, "{f}");
            assert_eq!(x[7].as_str(), e["decision"].as_str(), "{f}: the index agrees");
            n += 1;
        }
        assert_eq!(n, 9);
    }

    /// RULE B, the 7 rugguard fixtures: the engine's signing set -> small_below and the decision (abort = 2 or more below)
    #[test]
    fn rugguard_fixtures_rule_b() {
        let idx = jf("rugguard/index.json");
        let mut n = 0;
        for x in idx.as_array().unwrap().iter().filter(|x| x[0] == "B") {
            let f = x[1].as_str().unwrap();
            let d = jf(&format!("rugguard/{f}"));
            // the fill record's cascade.set as the engine writes it ({w, sign_pct, land_pct, trig})
            let set: Vec<serde_json::Value> = d["signing_set"].as_array().unwrap().iter()
                .map(|h| serde_json::json!({"w": h["wallet"], "sign_pct": h["sign_pct"], "land_pct": h["land_pct"], "trig": h["is_trigger"]})).collect();
            let (nf, below) = small_floor(&serde_json::Value::Array(set)).unwrap();
            assert_eq!(below as u64, d["expected"]["small_below"].as_u64().unwrap(), "{f}: small_below");
            assert_eq!(nf as usize, d["signing_set"].as_array().unwrap().iter().filter(|h| h["floored"] == true).count(), "{f}: floored");
            assert_eq!(if below >= B_MIN_BELOW { "abort" } else { "pass" }, d["expected"]["decision"].as_str().unwrap(), "{f}: decision");
            assert_eq!(x[7].as_str(), d["expected"]["decision"].as_str(), "{f}: the index agrees");
            n += 1;
        }
        assert_eq!(n, 7);
    }

    /// A1 on the 7 fleetrisk fixtures (T2 decision points mid-slot included; a mass fingerprint ignored; one under the line): FGN, FGP,
    /// the key, skip. Their tips are [family, lamports] (+ the account's first 8 characters: the collector's map gives the same family)
    #[test]
    fn rugguard_fixtures_fleetrisk_a1() {
        let tmj = jf("tipmap_collect.json");
        let pre: std::collections::HashMap<String, String> = tmj.as_object().unwrap().iter().map(|(k, v)| (k[..8].to_string(), v.as_str().unwrap().to_string())).collect();
        let p = Params::default();
        let mut files: Vec<_> = std::fs::read_dir(td("fleetrisk")).unwrap().flatten().map(|e| e.path()).collect();
        files.sort();
        let mut n = 0;
        for f in files {
            let d: serde_json::Value = serde_json::from_slice(&std::fs::read(&f).unwrap()).unwrap();
            let name = f.file_name().unwrap().to_string_lossy().to_string();
            let mint = pk_s(d["mint"].as_str().unwrap());
            // the fixture's tip is [family, lamports]; its account prefix through the collector's map (the engine's tip map) names the
            // same family
            let fam = |a8: &str| pre.get(a8).cloned().unwrap_or_else(|| a8[..5].to_string());
            for t in d["trades"].as_array().unwrap() {
                if let Some(a) = t["tip_account8"].as_str() { assert_eq!(t["tip"][0].as_str(), Some(fam(a).as_str()), "{name}: {a}"); }
            }
            let fp_of = |t: &serde_json::Value| TxFp { cu_price: ou(&t["cu_price"]), cu_limit: ou(&t["cu_limit"]).map(|l| l as u32),
                tip: t["tip"].as_array().map(|x| (Fam::new(x[0].as_str().unwrap()).unwrap(), x[1].as_u64().unwrap())) };
            let trades: Vec<serde_json::Value> = d["trades"].as_array().unwrap().iter().filter(|t| t["ours"] != true).cloned().collect();
            let c = feed(&trades, mint, d["creation_slot"].as_u64().unwrap(), pk_s(d["creator"].as_str().unwrap()), &fp_of);
            let v = c.judge(&mint, &[0u8; 32], &p, true);
            let e = &d["expected_rule"];
            assert_eq!(v.fgn as u64, e["FGN"].as_u64().unwrap(), "{name}: FGN");
            assert!((v.fgp - e["FGP_pct_supply"].as_f64().unwrap()).abs() < 1e-5, "{name}: FGP {} vs {}", v.fgp, e["FGP_pct_supply"]);
            assert_eq!(v.key.map(|k| k.json()), Some(e["FG_key"].clone()), "{name}: key");
            assert_eq!(v.a1, e["skip_arm"].as_bool().unwrap(), "{name}: skip");
            n += 1;
        }
        assert_eq!(n, 7);
    }

    /// the "noz" fallback's byte range: every account of the collector's map starting "noz" is found by it (family = its first 5
    /// characters) without the map, and no other account is
    #[test]
    fn rugguard_noz_range() {
        let tmj = jf("tipmap_collect.json");
        let empty = TipMap::from_json(br#"{"11111111111111111111111111111112": "x"}"#).unwrap();
        let (mut noz, mut other) = (0, 0);
        for k in tmj.as_object().unwrap().keys() {
            let f = empty.fam(&pk_s(k));
            if k.starts_with("noz") { assert_eq!(f.map(|f| f.as_str().to_string()), Some(k[..5].to_string()), "{k}"); noz += 1; } else { assert!(f.is_none(), "{k}"); other += 1; }
        }
        assert!(noz >= 10 && other >= 250, "{noz} / {other}");
        for s in ["noz11111111111111111111111111111111111111111", "nozzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzz", "noy11111111111111111111111111111111111111111", "npa11111111111111111111111111111111111111111"] {
            let Ok(v) = bs58::decode(s).into_vec() else { continue };
            let Ok(k) = <Pk>::try_from(v) else { continue };
            assert_eq!(empty.fam(&k).is_some(), s.starts_with("noz"), "{s}");
        }
    }

    #[test]
    fn rugguard_tx_fp() {
        let tm = TipMap::from_json(br#"{"4ACfpUFoaSD9bfPdeu6DBt89gB6ENTeHBXCAi87NhDEE": "astralane", "noz3jAjPiHuBPqiSPkkugaJDkJscPuRhYnSpbi8UvC4": "nozomi"}"#).unwrap();
        assert_eq!((tm.len(), tm.families), (2, 2));
        let astra: Pk = bs58::decode("4ACfpUFoaSD9bfPdeu6DBt89gB6ENTeHBXCAi87NhDEE").into_vec().unwrap().try_into().unwrap();
        let noz_unmapped: Pk = bs58::decode("nozWNju6dY353eMkMqURqwQEoM3SFgEKC6psLCSfUne").into_vec().unwrap().try_into().unwrap();
        assert_eq!(tm.fam(&noz_unmapped).unwrap().as_str(), "nozWN");
        assert!(tm.fam(&[9u8; 32]).is_none());
        let xfer = |to: u8, lam: u64| { let mut d = vec![2u8, 0, 0, 0]; d.extend(lam.to_le_bytes()); crate::tx::Ix { program: 1, accounts: vec![0, to], data: d } };
        let mut tx = Tx { keys: vec![[7u8; 32], SYS, astra, [9u8; 32]], cu_price_micro: Some(50_000), cu_limit: Some(200_000), ..Default::default() };
        tx.ixs = vec![xfer(2, 600_000), xfer(3, 5_000_000), xfer(2, 400_000)];
        let f = tx_fp(&tx, Some(&tm));
        assert_eq!(f, TxFp { cu_price: Some(50_000), cu_limit: Some(200_000), tip: Some((Fam::new("astralane").unwrap(), 1_000_000)) }, "summed per account; a non-tip account never");
        assert_eq!(tx_fp(&tx, None).tip, None);
        // via the feed's resolved lookups
        let mut t2 = Tx { keys: vec![[7u8; 32], SYS], loaded: Some((vec![[8u8; 32]], vec![noz_unmapped])), ..Default::default() };
        t2.ixs = vec![xfer(3, 777)];
        assert_eq!(tx_fp(&t2, Some(&tm)).tip, Some((Fam::new("nozWN").unwrap(), 777)));
        // a v1 tx: no CU settings
        let mut t3 = tx.clone(); t3.v1 = true;
        let f3 = tx_fp(&t3, Some(&tm));
        assert_eq!((f3.cu_price, f3.cu_limit), (None, None));
        // a CPI tip (no top-level transfer): no tip (never guessed)
        let t4 = Tx { keys: vec![[7u8; 32]], cu_price_micro: Some(1), ..Default::default() };
        assert_eq!(tx_fp(&t4, Some(&tm)).tip, None);
    }
}
