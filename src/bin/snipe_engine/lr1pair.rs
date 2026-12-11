// ===================================================================================================================
// dip76 THE PAIRED PROBE TEST (owner OK 11 Dec 2026; ~/sniper-studies/sniper-rivalsend-1211 TEST_LIST.txt test #2: every wallet that
// beats our probes > 85% of the time sends v1 transactions; v1 vs v0 is confounded with the operator -> a PAIRED test: same trigger,
// same lanes, same moment, v0 vs v1).
// HOT KEY of the ledger control file (lr1ctl.rs): "lr1_pair": "off" | "v1" | "aa"   absent / "off" = dip75 byte for byte.
//   v1: every LR1 PROBE (lr1 "probe"; never a live buy) gets a TWIN: the same buy (same instructions, accounts, size, min_out u64::MAX:
//       it can never fill) built as a v1 transaction (SIMD-0385: no ComputeBudget instructions; the SAME CU limit, the SAME priority
//       (limit x price as a total fee) and the SAME loaded-data limit in the v1 header; build::v1_from_ixs), on its OWN durable nonce
//       (a second account from the pool: both can land), on the base probe's own fan (the same lanes, one variant per tip group, the
//       same tips), prepared before either is written, then written back to back: an odd pair id writes the twin first, an even one
//       the base (the write order's bias cancels over the pairs; each record says which went first)
//   aa: the twin is a second v0 probe (the A/A control: what two identical probes on two nonces differ by)
// The twin is NOT a position: never in `open` (one position per mint), no Pos / reservation, no exit; its landing comes from the
// executed feed (our failed tx: its block index) and its own land poll (signature statuses only); its fee goes to the probes' fee budget
// (lr1_probe_fee_cap: two probes per pick count double). Not paired (counted as a skip, the base probe goes as dip75): a send profile
// in force for the buy (send_lr1 / send_lr1_ab: a profile buy is one tx without a nonce), the base without a nonce fan, no second nonce
// account ready, the twin's prepare failed.
// RECORDS: each side's lr1_probe_fire / lr1_probe (dip62s / dip72 format) carries "recipe" ("base" / "v1" / "aa") and "pair" {id = the
// base probe's LR1 id, side, mode, tx_version, twin_id, first, skip}; the twin's timing record kind "lr1_probe_twin"; when BOTH sides are
// resolved by their land polls one "lr1_pair" record joins them (each side's landed slot / index / position after the trigger, which
// landed first). Status line part " | PAIR ..."; run_end "pair".
// ===================================================================================================================
use super::*;

/// one twin in flight (fire_exec -> the trigger's Lr1 -> its landing / land poll)
pub struct Twin {
    /// its own LR1 id, its pair (= the base probe's LR1 id), the mode
    pub id: u64, pub pair: u64, pub mode: lr1ctl::Pair,
    /// the twin as a position RECORD (lr1_probe_rec's input; never in `open`, no Pos)
    pub pos: LivePos,
    /// its failed fee when the feed does not say: 5,000 + CU limit x price (the same as the base's)
    pub fee_basis: u64,
    /// the twin was written first
    pub twin_first: bool,
}

/// what fire_exec did about a pair
pub enum TwinOut { Sent(Box<Twin>), Skipped(&'static str) }

/// one side's final result (its land poll closed it): landed (slot, block index if the feed saw it), its signature, its error
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Side { pub landed: Option<(u64, Option<u64>)>, pub sig: String, pub err: Option<String> }

/// a pair waiting for both sides
struct Open { mode: lr1ctl::Pair, twin_id: u64, mint: Pk, trig: (String, u64, u64), twin_first: bool, base: Option<Side>, twin: Option<Side> }

#[derive(Default)]
pub struct Pairs {
    /// it was on in this run (the run_end / status keep showing it)
    pub on_ever: bool,
    twins: HashMap<u64, Twin>,
    by_sig: HashMap<[u8; 64], u64>,
    open: HashMap<u64, Open>,
    /// counts: twins sent, skips by why, twins landed / not landed, pairs joined, both landed, which side landed first (equal: never, two
    /// txs cannot share a block index; a missing index = unordered), the twin's position minus the base's in the same slot
    pub sent: u64, pub skips: std::collections::BTreeMap<&'static str, u64>, pub landed: u64, pub not_landed: u64, pub joined: u64, pub both: u64,
    pub twin_ahead: u64, pub base_ahead: u64, pub unordered: u64, pub only_base: u64, pub only_twin: u64, pub diffs: Vec<i64>,
}

impl Pairs {
    /// anything to look for on the executed feed (one map test per failed own tx)
    #[inline]
    pub fn any(&self) -> bool { !self.by_sig.is_empty() }
    /// the run_end / status show it (on now, or once on)
    pub fn shown(&self, mode: lr1ctl::Pair) -> bool { mode != lr1ctl::Pair::Off || self.on_ever }
    pub fn skip(&mut self, why: &'static str) { self.on_ever = true; *self.skips.entry(why).or_default() += 1; }
    /// a twin was written: watch its variants' signatures; its pair waits for both sides
    pub fn add(&mut self, t: Twin) {
        self.on_ever = true;
        self.sent += 1;
        if self.twins.len() > 4_096 { self.twins.clear(); self.by_sig.clear(); }
        if self.open.len() > 4_096 { self.open.clear(); }
        self.by_sig.insert(t.pos.buy_sig_b, t.id);
        for v in &t.pos.vars { self.by_sig.insert(v.sig_b, t.id); }
        self.open.insert(t.pair, Open { mode: t.mode, twin_id: t.id, mint: t.pos.mint, trig: (t.pos.dump_sig.clone(), t.pos.dump_slot, t.pos.dump_idx), twin_first: t.twin_first,
            base: None, twin: None });
        self.twins.insert(t.id, t);
    }
    /// the twin one of whose variants this signature is
    pub fn twin_of(&self, sig: &[u8; 64]) -> Option<u64> { if self.by_sig.is_empty() { None } else { self.by_sig.get(sig).copied() } }
    pub fn twin_mut(&mut self, id: u64) -> Option<&mut Twin> { self.twins.get_mut(&id) }
    /// the twin's land poll closed it: it leaves the watch
    pub fn take(&mut self, id: u64) -> Option<Twin> {
        let t = self.twins.remove(&id)?;
        self.by_sig.retain(|_, v| *v != id);
        Some(t)
    }
    /// a side is final (its land poll closed it): the joined lr1_pair record once both are
    pub fn side_done(&mut self, pair: u64, twin: bool, s: Side) -> Option<serde_json::Value> {
        let o = self.open.get_mut(&pair)?;
        if twin {
            if s.landed.is_some() { self.landed += 1; } else { self.not_landed += 1; }
            o.twin = Some(s);
        } else { o.base = Some(s); }
        if o.base.is_none() || o.twin.is_none() { return None; }
        let o = self.open.remove(&pair)?;
        let (b, t) = (o.base.unwrap(), o.twin.unwrap());
        self.joined += 1;
        let (ts, td) = (o.trig.1, o.trig.2);
        let side = |x: &Side| serde_json::json!({"sig": x.sig, "landed": x.landed.map(|(s, i)| serde_json::json!({"slot": s, "idx": i})), "slots_after": x.landed.map(|(s, _)| s as i64 - ts as i64),
            "pos_after_trigger": x.landed.and_then(|(s, i)| i.filter(|_| s == ts && td != u64::MAX).map(|i| i as i64 - td as i64)), "err": x.err});
        // which landed first: (slot, block index); a missing index in the same slot = unordered
        let first = match (b.landed, t.landed) {
            (Some(bl), Some(tl)) => {
                self.both += 1;
                match (bl, tl) {
                    ((bs, _), (tsl, _)) if bs != tsl => Some(if tsl < bs { "twin" } else { "base" }),
                    ((_, Some(bi)), (_, Some(ti))) => { self.diffs.push(ti as i64 - bi as i64); if self.diffs.len() > 100_000 { self.diffs.remove(0); } Some(if ti < bi { "twin" } else { "base" }) }
                    _ => None,
                }
            }
            (Some(_), None) => { self.only_base += 1; Some("base") }
            (None, Some(_)) => { self.only_twin += 1; Some("twin") }
            (None, None) => None,
        };
        match first { Some("twin") => self.twin_ahead += 1, Some(_) => self.base_ahead += 1, None => if b.landed.is_some() && t.landed.is_some() { self.unordered += 1 } }
        let same = match (b.landed, t.landed) { (Some((bs, Some(bi))), Some((tsl, Some(ti)))) if bs == tsl => Some(ti as i64 - bi as i64), _ => None };
        Some(serde_json::json!({"ev": "lr1_pair", "pair": pair, "mode": o.mode.s(), "recipe": [lr1ctl::Pair::Off.recipe(), o.mode.recipe()], "twin_id": o.twin_id,
            "mint": b58(&o.mint), "trigger": {"sig": o.trig.0, "slot": ts, "idx": if td == u64::MAX { None } else { Some(td) }},
            "written_first": if o.twin_first { "twin" } else { "base" }, "base": side(&b), "twin": side(&t),
            "both_landed": b.landed.is_some() && t.landed.is_some(), "landed_first": first, "twin_minus_base_idx": same, "t": arbx::feeds::clock::now_ns()}))
    }
    /// a pair id that waits for its base side
    pub fn has_pair(&self, pair: u64) -> bool { !self.open.is_empty() && self.open.contains_key(&pair) }
    /// the same-slot index differences' median (twin minus base; negative = the twin earlier)
    pub fn diff_med(&self) -> Option<i64> {
        if self.diffs.is_empty() { return None; }
        let mut v = self.diffs.clone(); v.sort_unstable();
        Some(v[(v.len() - 1) / 2])
    }
    /// the status line's part ("" unless shown)
    pub fn line(&self, mode: lr1ctl::Pair) -> String {
        if !self.shown(mode) { return String::new(); }
        format!(" | PAIR {}: twins sent {} landed {} not landed {} in flight {} | joined {} both landed {}: twin first {} base first {} unordered {} (only base {} only twin {}) same-slot twin-base idx p50 {}{}",
            mode.s(), self.sent, self.landed, self.not_landed, self.twins.len(), self.joined, self.both, self.twin_ahead, self.base_ahead, self.unordered, self.only_base, self.only_twin,
            self.diff_med().map_or("-".to_string(), |d| format!("{d:+}")),
            if self.skips.is_empty() { String::new() } else { format!(" | pair skips {{{}}}", self.skips.iter().map(|(k, n)| format!("{k} {n}")).collect::<Vec<_>>().join(", ")) })
    }
    /// run_end's part
    pub fn json(&self) -> serde_json::Value {
        serde_json::json!({"sent": self.sent, "skips": self.skips, "landed": self.landed, "not_landed": self.not_landed, "in_flight": self.twins.len(), "open_pairs": self.open.len(),
            "joined": self.joined, "both_landed": self.both, "twin_first": self.twin_ahead, "base_first": self.base_ahead, "unordered": self.unordered,
            "only_base": self.only_base, "only_twin": self.only_twin, "same_slot_diff_p50": self.diff_med(), "same_slot_n": self.diffs.len()})
    }
}

/// a side's pair fields for its records (pure)
pub fn pair_json(pair: u64, mode: lr1ctl::Pair, twin: bool, twin_id: Option<u64>, twin_first: Option<bool>, skip: Option<&'static str>) -> serde_json::Value {
    let mut j = serde_json::json!({"id": pair, "side": if twin { "twin" } else { "base" }, "mode": mode.s(), "recipe": if twin { mode.recipe() } else { "base" },
        "tx_version": if twin && mode == lr1ctl::Pair::V1 { "v1" } else { "v0" }, "twin_id": twin_id,
        "written_first": twin_first.map(|f| if f { "twin" } else { "base" })});
    if let Some(s) = skip { j["skip"] = s.into(); }
    j
}
