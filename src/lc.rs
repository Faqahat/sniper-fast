// =====================================================================================================================
// dip71 LEADCOPY (LC1), the LEADER BACK-RUN pre-send arm (owner 8 Dec 2026 ~6:10 PM PKT: "build leadcopy live,log (hot switch) in dip71").
// Study / SPEC: ~/sniper-studies/sniper-3qwx-1208/ (SPEC.md; FINDINGS.md 0 = the raw-tape artifact check; the reference code src/r1_arm.py,
// src/r2_walk.py, src/sim.py; the chosen config A_W20_t25 in out/r3_extFix2_size1.0.tsv). PURE (no I/O): the tables file, the guard's
// floor values, the would-window's paper (the study's sim.backrun exactly). The engine side (keys, trigger, windows, records, the live
// guard try) is src/bin/snipe_engine/ps71_lc.rs.
//   THE TABLES    {"leaders": [wallet, ...], "precursors": {wallet: {"n", "hits", "prec", "value"}}, "built", "days", ...} (lc_tables.py, daily
//                 from the collector tape): the leaders = the wallets 3qWXsJYX's own on-chain check waits for; the precursors = wallets whose
//                 first buy on a token was followed by a leader's first buy within W slots (>= 5 first buys, precision >= 15 %, positive
//                 value after the try bill: the study's learn())
//   THE GUARD     every live try carries OUR snipe-guard ASSERT (v0.4, CYBER...; EPykqB.. compiled in): the slot deadline + one floor of
//                 1 WHOLE token on each leader's token account (its ATA of the mint, the mint's token program), max_viol = n - 1: the buy
//                 runs only while at least one leader holds >= 1 token, i.e. right behind a leader's buy
//   THE PAPER     the study's sim.backrun: our 1-SOL-style buy lands k tx (block index) behind the leader's buy in its slot (the state
//                 before that position), sold at the end of slot fill + exit with our SOL kept in the curve; pump fees 1.25 % a side,
//                 0.0015 SOL per round trip; "ours" = the mean over our measured T2 / RA landings (r124-r126, 367 fills, the study's)
// =====================================================================================================================
use crate::tx::Pk;
use rustc_hash::FxHashMap;

/// a leader "holds" at one WHOLE token (the guard's floor unit: pump tokens have 6 decimals)
pub const FLOOR_TOKENS: u32 = 1;
pub const FLOOR_RAW: u64 = 1_000_000;
/// the most leaders a try carries (one floor each; a full try with 8 floors measured 1,198 bytes, the limit is 1,232)
pub const MAX_LEADERS: usize = 8;
/// the study's paper: pump's fee a side, the round-trip cost (SOL), a failed try's fee (lamports, MEASURED on our tries)
pub const FEE: f64 = 0.0125;
pub const ROUND_TRIP: f64 = 0.0015;
pub const FAIL_FEE: u64 = 10_500;
/// the study's landing grid (tx behind the leader's buy) and the main column (our measured median, 27)
pub const PAPER_K: [u64; 5] = [1, 5, 9, 27, 60];
pub const MAIN_K: u64 = 27;

/// our measured landings (the study's 'ours': r124-r126 journal fills, tx behind the trigger; -1 = the next slot at index 50)
pub const OURS: [i16; 367] = [
    14, 100, 4, -1, 152, 34, 2, 390, 16, 31, 16, 68, 41, 32, 332, 95, 25, 57, 5, 5, 7, 11, 37, 14, 123, 48, 90, 91, 241, 20,
    59, 25, -1, 3, 11, 48, 25, 5, 8, 13, 22, 30, 50, 9, 76, 15, 1, 17, 20, 32, 31, 7, 103, 85, -1, 122, 1, 15, 138, 10,
    65, 17, 26, 75, 112, 36, 12, 30, 48, 137, 15, 15, 14, 26, 33, 31, 28, 12, 25, 23, 147, 28, 4, 17, 37, 6, 16, 9, 11, 23,
    41, 23, 45, 1, 57, 5, 3, 28, 7, 5, 8, 60, 25, 1, 6, 10, 31, 7, 1, 7, 8, 14, 8, 22, 29, 17, 4, 16, 5, 47,
    44, 34, 30, 111, 17, 31, 48, 10, 24, 43, 89, 182, 17, 48, 13, 15, 175, 15, 46, -1, 255, 24, 12, 118, 46, 168, 12, 22, 28, 24,
    44, 5, 52, 76, 39, 28, 44, 9, 14, 26, 25, 12, 14, 118, 19, -1, -1, 23, 51, 70, 10, 30, 3, -1, 28, 54, 57, 66, 80, 25,
    115, 25, 17, 40, 43, -1, 40, 14, 34, 43, -1, -1, 43, 39, 18, 66, 8, 38, 8, 145, 60, 57, 28, 42, 2, 96, 2, 38, 39, 49,
    39, 19, 27, 17, 38, 23, 25, 30, 7, 10, -1, 4, 94, 668, 79, 78, 63, 44, 23, -1, -1, 30, 2, -1, 3, 639, 34, 2, 42, -1,
    10, 22, -1, 38, 37, 18, 19, 23, 25, 80, 74, 19, 27, 44, 4, 27, 6, 21, 22, 7, 25, 10, 9, 19, 85, 15, 26, 90, 7, 64,
    36, 34, 0, 19, 9, 65, 8, 22, -1, 131, -1, 15, 25, 19, 16, 12, 29, 41, 46, 45, 41, 95, 33, 18, 13, 36, 28, 36, 37, 28,
    30, 6, 5, 11, 0, 272, 7, 30, 1, 68, 82, -1, 29, 46, 33, 69, 45, 112, 41, 26, 59, 11, 85, 45, -1, 12, 9, 38, 111, 30,
    29, 12, 15, -1, 43, 41, -1, -1, 19, 476, 14, -1, 13, 41, 2, 20, -1, -1, 12, 59, 39, 149, 328, 0, 34, 153, 16, 10, 34, 24,
    34, 59, 27, 14, 1, 19, 6,
];

/// a precursor's row (the learner's stats over the table's days)
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PStat { pub n: u32, pub hits: u32, pub prec: f64, pub value: f64 }
impl PStat {
    pub fn json(&self) -> serde_json::Value { serde_json::json!({"n": self.n, "hits": self.hits, "prec": (self.prec * 1e4).round() / 1e4, "value": (self.value * 1e6).round() / 1e6}) }
}

/// the tables file
#[derive(Clone, Debug, Default)]
pub struct Tables { pub leaders: Vec<Pk>, pub prec: FxHashMap<Pk, PStat>, pub meta: serde_json::Value }

fn pk_of(s: &str) -> Option<Pk> { bs58::decode(s.trim()).into_vec().ok().and_then(|v| <[u8; 32]>::try_from(v).ok()).filter(|k| *k != [0u8; 32]) }

impl Tables {
    /// parse + validate (Err: the file is refused, the engine keeps the old one): 1..=8 distinct leaders, >= 1 precursor, every row
    /// n >= 1, hits <= n, 0 <= prec <= 1, value finite; "built" a string, "days" a non-empty list
    pub fn from_json(b: &[u8]) -> Result<Tables, String> {
        let v: serde_json::Value = serde_json::from_slice(b).map_err(|e| format!("bad JSON: {e}"))?;
        let o = v.as_object().ok_or("not an object")?;
        let la = o.get("leaders").and_then(|x| x.as_array()).ok_or("no \"leaders\" list")?;
        let mut leaders: Vec<Pk> = Vec::with_capacity(la.len());
        for x in la {
            let k = x.as_str().and_then(pk_of).ok_or_else(|| format!("leader {x}: not a wallet"))?;
            if leaders.contains(&k) { return Err(format!("leader {x} twice")); }
            leaders.push(k);
        }
        if leaders.is_empty() || leaders.len() > MAX_LEADERS { return Err(format!("{} leaders (1..{MAX_LEADERS}: one guard floor each)", leaders.len())); }
        let po = o.get("precursors").and_then(|x| x.as_object()).ok_or("no \"precursors\" object")?;
        if po.is_empty() { return Err("no precursor".into()); }
        let mut prec = FxHashMap::default();
        prec.reserve(po.len());
        for (k, x) in po {
            let w = pk_of(k).ok_or_else(|| format!("precursor \"{k}\": not a wallet"))?;
            let n = x.get("n").and_then(|y| y.as_u64()).filter(|n| *n >= 1 && *n <= u32::MAX as u64).ok_or_else(|| format!("precursor \"{k}\": n"))? as u32;
            let hits = x.get("hits").and_then(|y| y.as_u64()).filter(|h| *h <= n as u64).ok_or_else(|| format!("precursor \"{k}\": hits"))? as u32;
            let p = x.get("prec").and_then(|y| y.as_f64()).filter(|p| p.is_finite() && (0.0..=1.0).contains(p)).ok_or_else(|| format!("precursor \"{k}\": prec"))?;
            let val = x.get("value").and_then(|y| y.as_f64()).filter(|p| p.is_finite()).ok_or_else(|| format!("precursor \"{k}\": value"))?;
            prec.insert(w, PStat { n, hits, prec: p, value: val });
        }
        let built = o.get("built").and_then(|x| x.as_str()).ok_or("no \"built\"")?;
        let days = o.get("days").and_then(|x| x.as_array()).filter(|d| !d.is_empty()).ok_or("no \"days\"")?;
        let mut meta = serde_json::json!({"built": built, "days": days.len(), "first_day": days.first(), "last_day": days.last()});
        for k in ["rule", "leaders_source", "leaders_evidence", "rows_sha256", "version"] { if let Some(x) = o.get(k) { meta[k] = x.clone(); } }
        Ok(Tables { leaders, prec, meta })
    }
    #[inline]
    pub fn is_leader(&self, w: &Pk) -> bool { self.leaders.contains(w) }
    #[inline]
    pub fn is_prec(&self, w: &Pk) -> bool { self.prec.contains_key(w) }
    /// max_viol of the guard: n - 1 (pass while at most n - 1 leaders are under their floor = at least one holds)
    pub fn max_viol(&self) -> u8 { self.leaders.len().saturating_sub(1) as u8 }
    pub fn leaders_b58(&self) -> Vec<String> { self.leaders.iter().map(|k| bs58::encode(k).into_string()).collect() }
}

// ---------------------------------------------------------------------------------------------------------------- the paper
/// one trade of the would-window's mint (ours left out), chain order
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Row { pub s: u64, pub i: u32, pub j: i32, pub buy: bool, pub vsol: u64, pub vtok: u64 }

/// the mint's trades since the arm, sorted by (slot, index, event)
#[derive(Clone, Debug, Default)]
pub struct Tape { pub v: Vec<Row> }
impl Tape {
    pub fn push(&mut self, r: Row) {
        let k = (r.s, r.i, r.j);
        if self.v.last().is_none_or(|x| (x.s, x.i, x.j) < k) { self.v.push(r); return; }
        let at = self.v.partition_point(|x| (x.s, x.i, x.j) < k);
        if self.v.get(at).is_some_and(|x| (x.s, x.i, x.j) == k) { return; }
        self.v.insert(at, r);
    }
    /// the curve (vSOL SOL, vtok tokens) after the last trade before position (s, i) (the study's state_before; none: the fresh curve)
    pub fn state_before(&self, s: u64, i: u64) -> (f64, f64) {
        let p = self.v.partition_point(|x| (x.s, x.i as u64) < (s, i));
        if p == 0 { return (30.0, 1_073_000_000.0); }
        let x = &self.v[p - 1];
        (x.vsol as f64 / 1e9, x.vtok as f64 / 1e6)
    }
    /// the curve at the end of slot s (the study's state_end_of_slot)
    pub fn state_end_of_slot(&self, s: u64) -> (f64, f64) {
        let p = self.v.partition_point(|x| x.s <= s);
        if p == 0 { return (30.0, 1_073_000_000.0); }
        let x = &self.v[p - 1];
        (x.vsol as f64 / 1e9, x.vtok as f64 / 1e6)
    }
    pub fn last_slot(&self) -> Option<u64> { self.v.last().map(|x| x.s) }
}

/// THE STUDY'S BACK-RUN (sim.backrun, timer exit): a buy of `spend` SOL landing at (s, i + k) [k None: the next slot at index 50], sold
/// at the end of slot fill + `exit` with our SOL kept in the curve -> (P&L SOL, the fill's vSOL, the exit slot)
pub fn backrun(t: &Tape, trig: (u64, u32), k: Option<u64>, spend: f64, exit: u64) -> (f64, f64, u64) {
    let (fs, fi) = match k { Some(k) => (trig.0, trig.1 as u64 + k), None => (trig.0 + 1, 50) };
    let (vs, vt) = t.state_before(fs, fi);
    let sol_in = spend / (1.0 + FEE);
    let tok = vt - vs * vt / (vs + sol_in);
    let es = fs + exit;
    let (vse, vte) = t.state_end_of_slot(es);
    let kc = vse * vte;
    let vs2 = vse + sol_in;
    let vt2 = kc / vs2;
    let out = (vs2 - vs2 * vt2 / (vt2 + tok)) * (1.0 - FEE);
    (out - spend - ROUND_TRIP, vs, es)
}
/// the study's "ours" column: the mean P&L over our measured landings
pub fn backrun_ours(t: &Tape, trig: (u64, u32), spend: f64, exit: u64) -> f64 {
    let v: Vec<f64> = OURS.iter().map(|x| backrun(t, trig, (*x >= 0).then_some(*x as u64), spend, exit).0).collect();
    crate::paper::np_mean(&v)
}
/// the try bill of a would-window: k tries per armed slot x a failed try's fee (lamports)
pub fn bill(k: u64, armed_slots: u64) -> u64 { k * armed_slots * FAIL_FEE }

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn tables_file() {
        let a = bs58::encode([0x11u8; 32]).into_string();
        let b = bs58::encode([0x22u8; 32]).into_string();
        let p = bs58::encode([0x33u8; 32]).into_string();
        let ok = format!(r#"{{"leaders": ["{a}", "{b}"], "precursors": {{"{p}": {{"n": 9, "hits": 3, "prec": 0.333, "value": 0.12}}}}, "built": "x", "days": ["run_1"]}}"#);
        let t = Tables::from_json(ok.as_bytes()).unwrap();
        assert_eq!((t.leaders.len(), t.prec.len(), t.max_viol()), (2, 1, 1));
        assert!(t.is_leader(&[0x11; 32]) && t.is_prec(&[0x33; 32]) && !t.is_prec(&[0x11; 32]));
        for bad in [format!(r#"{{"leaders": [], "precursors": {{"{p}": {{"n": 9, "hits": 3, "prec": 0.3, "value": 0.1}}}}, "built": "x", "days": ["d"]}}"#),
            format!(r#"{{"leaders": ["{a}", "{a}"], "precursors": {{"{p}": {{"n": 9, "hits": 3, "prec": 0.3, "value": 0.1}}}}, "built": "x", "days": ["d"]}}"#),
            format!(r#"{{"leaders": ["{a}"], "precursors": {{}}, "built": "x", "days": ["d"]}}"#),
            format!(r#"{{"leaders": ["{a}"], "precursors": {{"{p}": {{"n": 2, "hits": 3, "prec": 0.3, "value": 0.1}}}}, "built": "x", "days": ["d"]}}"#),
            format!(r#"{{"leaders": ["{a}"], "precursors": {{"{p}": {{"n": 9, "hits": 3, "prec": 1.3, "value": 0.1}}}}, "built": "x", "days": ["d"]}}"#),
            format!(r#"{{"leaders": ["xyz"], "precursors": {{"{p}": {{"n": 9, "hits": 3, "prec": 0.3, "value": 0.1}}}}, "built": "x", "days": ["d"]}}"#),
            format!(r#"{{"leaders": ["{a}"], "precursors": {{"{p}": {{"n": 9, "hits": 3, "prec": 0.3, "value": 0.1}}}}, "days": ["d"]}}"#),
            format!(r#"{{"leaders": ["{a}"], "precursors": {{"{p}": {{"n": 9, "hits": 3, "prec": 0.3, "value": 0.1}}}}, "built": "x", "days": []}}"#),
            "[1]".to_string(), "{".to_string()] {
            assert!(Tables::from_json(bad.as_bytes()).is_err(), "{bad}");
        }
        let nine: Vec<String> = (1..=9u8).map(|x| format!("\"{}\"", bs58::encode([x; 32]).into_string())).collect();
        let t9 = format!(r#"{{"leaders": [{}], "precursors": {{"{p}": {{"n": 9, "hits": 3, "prec": 0.3, "value": 0.1}}}}, "built": "x", "days": ["d"]}}"#, nine.join(","));
        assert!(Tables::from_json(t9.as_bytes()).unwrap_err().contains("9 leaders"));
    }
    #[test]
    fn backrun_is_the_study_formula() {
        // a curve at 40 vSOL / 800M tokens; the leader buys at (100, 10) to 43 vSOL; trades after; the exit slot 125's end
        let mut t = Tape::default();
        t.push(Row { s: 100, i: 10, j: 0, buy: true, vsol: 43_000_000_000, vtok: 744_186_046_000_000 });
        t.push(Row { s: 100, i: 50, j: 0, buy: true, vsol: 44_000_000_000, vtok: 727_272_727_000_000 });
        t.push(Row { s: 110, i: 5, j: 0, buy: true, vsol: 50_000_000_000, vtok: 640_000_000_000_000 });
        t.push(Row { s: 126, i: 5, j: 0, buy: false, vsol: 20_000_000_000, vtok: 1_600_000_000_000_000 });
        // k 27: the state before (100, 37) = after the leader's buy
        let (pnl, fv, es) = backrun(&t, (100, 10), Some(27), 1.0, 25);
        assert_eq!((fv, es), (43.0, 125));
        let (vs, vt) = (43.0f64, 744_186_046.0f64);
        let sol_in = 1.0 / 1.0125;
        let tok = vt - vs * vt / (vs + sol_in);
        let (vse, vte) = (50.0f64, 640_000_000.0f64);
        let vs2 = vse + sol_in;
        let vt2 = vse * vte / vs2;
        let want = (vs2 - vs2 * vt2 / (vt2 + tok)) * (1.0 - 0.0125) - 1.0 - 0.0015;
        assert_eq!(pnl.to_bits(), want.to_bits());
        // k 60: the state before (100, 70) = after the second buy
        assert_eq!(backrun(&t, (100, 10), Some(60), 1.0, 25).1, 44.0);
        // the next slot at index 50: (101, 50) -> after (100, 50)
        assert_eq!(backrun(&t, (100, 10), None, 1.0, 25).1, 44.0);
        // out-of-order pushes and a duplicate keep the order
        let mut u = Tape::default();
        for r in t.v.iter().rev() { u.push(*r); }
        u.push(t.v[1]);
        assert_eq!(u.v, t.v);
        assert_eq!(bill(12, 20), 12 * 20 * 10_500);
        assert!(backrun_ours(&t, (100, 10), 1.0, 25).is_finite());
    }
}
