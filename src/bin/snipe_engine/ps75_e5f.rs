// =====================================================================================================================
// dip75 "E5F": a LOG-ONLY shadow arm that follows a rival's on-chain tries (the lead 11 Dec 2026; the study
// ~/sniper-studies/sniper-e5clone-1211/out/S1_shadow_spec.txt section A). NOTHING IS EVER SENT for this arm: it builds no
// transaction, has no sender window, touches no send path. "live" is refused in this build.
// THE TRIGGER: an executed OK transaction whose fee payer is a source's signer and that invokes the source's program. Its mint is
// the instruction's account at the source's index. MEASURED on real transactions (public RPC reads, cached):
//   E5Tpm4ad.. on F2USdvPt..: 139-byte data, byte 1 = its arm type (7 / 5 / 8), 26 accounts, the mint at account 6 (213 of 213)
//   MCmCLWLu.. on 4LfgsxT5..: 273-byte data, bytes 0..1 = 00 06, 29 accounts, the mint at account 8 (10 of 10): NOT 6
//   both: version 0, the mint, the program and the pump program are STATIC keys (the pump-filtered executed feed delivers them).
// A try that does not buy emits no pump event, so it carries no ExecInfo: it reaches PsLive::on_arrival only; its block index comes
// from the feed's E5F tap (arbx::feeds::e5f_note, on only while this arm is on).
// HOT KEYS of the ledger control file (their own reader; "e5f" absent = dip74 byte for byte):
//   "e5f": "off" | "log" (absent = off; "live": REFUSED)   "e5f_sources": [[signer, program] | [signer, program, mint_ix], ...]
//   "e5f_vsol": [31.5, 90] SOL   "e5f_min_age": 8 slots   "e5f_tail": 2 slots   "e5f_cooldown": 2 slots   "e5f_size": 0.5 SOL
//   "e5f_gap_tx": 90 (the block txs between two of our 12 tries per slot: the reference state of both verdicts)
// THE WINDOW (spec A.2): opens at a source's first try on a mint we follow from its create whose curve holds e5f_vsol SOL and is at
// least e5f_min_age slots old; our would-tries from the NEXT slot; every further try of any source on the mint keeps it open; it
// closes e5f_tail slots after its last try ("tail"), at our would-fill under our limit ("would_fill"), or when the curve leaves the
// band ("vsol_out"); a new window on the mint only e5f_cooldown slots after the close.
// THE WOULD-FILL VERDICTS (spec A.3), judged in chain order at every trade of the mint in an armed slot = "a try of ours lands
// right behind this trade" (12 tries per slot: about one every e5f_gap_tx block transactions). The REFERENCE of a landing at
// (slot, idx) = the curve after the mint's last trade at or before (slot, idx - gap); idx < gap: the curve at the end of the
// previous slot (= the state our previous try landed on):
//   (a) OUR LIMIT: price at the landing <= 0.88 x the reference price
//   (b) THE RIVAL'S DROP GATE: vSOL at the landing <= 0.9592 x the reference vSOL AND >= 2.0 SOL lower
// The first (a) closes the window; the first (b) is kept when it comes while the window is open. Each would-fill is valued one slot
// later: our e5f_size buy right behind the crossing trade, layered on the recorded curve, sold at the first / the last state of the
// next slot (ret = proceeds after the pump fee / size - 1; no tx fees, no tip: the paper has them).
// WHO LANDS FIRST: the rival's real buy on the mint (slot, idx) against the crossing trade: it bought before the crossing, or in
// the same slot at most LAND_MED_TX (30 = our median landing behind a dump, r125-r131) transactions behind it = the rival first.
// OUR GATES are FIELDS only (no gate changes what E5F logs): blocklist hit, bot depth n, age / rearm_age, the >= 6% holders.
// CROWDEXIT's and QUIET's verdicts need a window of ours (a signed try's holder set / a trigger wallet's history): null in v1.
// THE PAPER: the window's record "e5f_window" is the paper system's log window of the arm "e5f" (name E5F: 12 dry tries per armed
// slot at our limit, e5f_size, RA's landing library borrowed, the sell one slot after the landing).
// LOAD (the study: ~5,400 windows and ~22,500 armed mint-slots a day; ~100,000 source tries a day): the main loop only. Off: one
// branch per executed arrival and per trade. On: two 32-byte compares per executed arrival, one hash insert + one hash lookup per
// trade, the window work only on a source try / a trade of a mint with a window. One record per window.
// =====================================================================================================================
use super::*;

pub const K: &str = "e5f";
pub const K_SRC: &str = "e5f_sources";
pub const K_VSOL: &str = "e5f_vsol";
pub const K_AGE: &str = "e5f_min_age";
pub const K_TAIL: &str = "e5f_tail";
pub const K_COOL: &str = "e5f_cooldown";
pub const K_SIZE: &str = "e5f_size";
pub const K_GAP: &str = "e5f_gap_tx";
/// our limit's drop (the 0.88 limit), the rival's gate (min drop 40,800 ppm and 2.0 SOL), our tries per slot
pub const DROP: f64 = 0.12;
pub const GATE_PPM: u64 = 40_800;
pub const GATE_ABS: u64 = 2_000_000_000;
pub const TRIES_K: u64 = 12;
/// our median landing behind a dump in block transactions (r125-r131, the study's replay input): the "who lands first" line
pub const LAND_MED_TX: u64 = 30;
/// the re-arm's age limit (a field only)
pub const RE_AGE_MAX: u64 = 141;
pub const SRC_MAX: usize = arbx::feeds::E5F_SIGNERS;
const TAPE_MAX: usize = 2_048;
const CTL_EVERY: Duration = Duration::from_secs(10);
const LAST_MAX: usize = 262_144;
pub const E5_SIGNER: &str = "E5Tpm4adrxA6bYdNPyrSU8FLKrCa4QGaCbjSniNHVMrq";
pub const E5_PROGRAM: &str = "F2USdvPt8T4yexQpHUp5CDr4EQe359z2bN1oos3yLYFN";
pub const MC_SIGNER: &str = "MCmCLWLusVm1xKeomM2LeqG8ujw6WXKmK9SmNM9MCmC";
pub const MC_PROGRAM: &str = "4LfgsxT5fuY7nfV5FdgRdnzMXRtm3wQvMn1uLE5YMCMC";

/// a trigger source: the signer, its program, the instruction account that is the mint (None: the first account that is a mint we follow)
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Src { pub signer: Pk, pub program: Pk, pub mint_ix: Option<u8> }
/// the verified account index of a known program (None: unknown program)
pub fn known_ix(program: &Pk) -> Option<u8> {
    if *program == arbx::tx::pk(E5_PROGRAM) { Some(6) } else if *program == arbx::tx::pk(MC_PROGRAM) { Some(8) } else { None }
}
pub fn default_sources() -> Vec<Src> {
    vec![Src { signer: arbx::tx::pk(E5_SIGNER), program: arbx::tx::pk(E5_PROGRAM), mint_ix: Some(6) }, Src { signer: arbx::tx::pk(MC_SIGNER), program: arbx::tx::pk(MC_PROGRAM), mint_ix: Some(8) }]
}

#[derive(Clone, Debug, PartialEq)]
pub struct Keys { pub on: bool, pub src: Vec<Src>, pub vsol: (u64, u64), pub min_age: u64, pub tail: u64, pub cool: u64, pub size: u64, pub gap: u64 }
impl Default for Keys {
    fn default() -> Keys { Keys { on: false, src: default_sources(), vsol: (31_500_000_000, 90_000_000_000), min_age: 8, tail: 2, cool: 2, size: 500_000_000, gap: 90 } }
}
impl Keys {
    pub fn json(&self) -> serde_json::Value {
        serde_json::json!({K: if self.on { "log" } else { "off" }, K_SRC: self.src.iter().map(|s| serde_json::json!([b58(&s.signer), b58(&s.program), s.mint_ix])).collect::<Vec<_>>(),
            K_VSOL: [self.vsol.0 as f64 / 1e9, self.vsol.1 as f64 / 1e9], K_AGE: self.min_age, K_TAIL: self.tail, K_COOL: self.cool, K_SIZE: self.size as f64 / 1e9, K_GAP: self.gap})
    }
}

/// the control file's keys (pure: unit-tested): per key None = absent, Some(Ok) a value, Some(Err) refused (the old value stays)
type Kv<T> = Option<std::result::Result<T, String>>;
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Ctl { pub mode: Kv<bool>, pub src: Kv<Vec<Src>>, pub vsol: Kv<(u64, u64)>, pub min_age: Kv<u64>, pub tail: Kv<u64>, pub cool: Kv<u64>, pub size: Kv<u64>, pub gap: Kv<u64> }
fn pk_of(x: &serde_json::Value) -> Option<Pk> { x.as_str().and_then(|s| bs58::decode(s).into_vec().ok()).and_then(|v| <[u8; 32]>::try_from(v).ok()) }
pub fn ctl_parse(b: &[u8]) -> std::result::Result<Ctl, String> {
    let v: serde_json::Value = serde_json::from_slice(b).map_err(|e| format!("bad JSON: {e}"))?;
    let o = v.as_object().ok_or("not an object")?;
    let g = |k: &str| o.get(k).filter(|x| !x.is_null());
    let whole = |k: &'static str, hi: u64| g(k).map(|x| x.as_u64().filter(|n| *n <= hi).ok_or_else(|| format!("\"{k}\": {x} (a whole number 0..{hi})")));
    Ok(Ctl {
        mode: g(K).map(|x| match x.as_str() {
            Some("off") => Ok(false), Some("log") => Ok(true),
            Some("live") => Err(format!("\"{K}\": \"live\" is NOT in this build: E5F is LOG ONLY, nothing is ever sent for it (off | log)")),
            _ => Err(format!("\"{K}\": {x} (off | log)")) }),
        src: g(K_SRC).map(|x| {
            let bad = || format!("\"{K_SRC}\": {x} (a list of 1..{SRC_MAX} [signer, program] or [signer, program, mint account index 0..63])");
            let a = x.as_array().filter(|a| !a.is_empty() && a.len() <= SRC_MAX).ok_or_else(bad)?;
            a.iter().map(|e| {
                let e = e.as_array().filter(|e| e.len() == 2 || e.len() == 3).ok_or_else(bad)?;
                let (signer, program) = (pk_of(&e[0]).ok_or_else(bad)?, pk_of(&e[1]).ok_or_else(bad)?);
                let mint_ix = match e.get(2).filter(|i| !i.is_null()) { None => known_ix(&program), Some(i) => Some(i.as_u64().filter(|n| *n < 64).ok_or_else(bad)? as u8) };
                Ok(Src { signer, program, mint_ix })
            }).collect()
        }),
        vsol: g(K_VSOL).map(|x| {
            let f = |i: usize| x.get(i).and_then(|y| y.as_f64()).filter(|y| y.is_finite() && *y >= 0.0 && *y <= 1_000.0);
            match (f(0), f(1), x.as_array().map(|a| a.len())) { (Some(lo), Some(hi), Some(2)) if lo < hi => Ok(((lo * 1e9).round() as u64, (hi * 1e9).round() as u64)), _ => Err(format!("\"{K_VSOL}\": {x} ([lo, hi] SOL, lo < hi)")) }
        }),
        min_age: whole(K_AGE, 100_000), tail: whole(K_TAIL, 64), cool: whole(K_COOL, 10_000),
        size: g(K_SIZE).map(|x| x.as_f64().filter(|f| f.is_finite() && *f > 0.0 && *f <= 2.0).map(|f| (f * 1e9).round() as u64).ok_or_else(|| format!("\"{K_SIZE}\": {x} (SOL in (0, 2]: the paper's size)"))),
        gap: g(K_GAP).map(|x| x.as_u64().filter(|n| (1..=5_000).contains(n)).ok_or_else(|| format!("\"{K_GAP}\": {x} (block transactions 1..5000)"))),
    })
}

/// the account `ix` of a transaction's full account list (static keys, then the loaded writable / readonly addresses)
pub fn acct(tx: &arbx::tx::Tx, ix: u8) -> Option<Pk> {
    let i = ix as usize;
    if let Some(k) = tx.keys.get(i) { return Some(*k); }
    let (w, r) = tx.loaded.as_ref()?;
    let j = i - tx.keys.len();
    w.get(j).or_else(|| r.get(j.checked_sub(w.len())?)).copied()
}
/// THE TRIGGER DECODE (pure): the source whose signer pays `tx` and whose program one of its instructions invokes ->
/// (the source, the mint: None when the instruction has no such account / no followed mint, the type byte = data[1])
pub fn decode(srcs: &[Src], tx: &arbx::tx::Tx, followed: &dyn Fn(&Pk) -> bool) -> Option<(usize, Option<Pk>, u8)> {
    let payer = tx.keys.first()?;
    for (n, s) in srcs.iter().enumerate() {
        if s.signer != *payer { continue; }
        // program ids are static keys
        let Some(ix) = tx.ixs.iter().find(|ix| tx.keys.get(ix.program as usize) == Some(&s.program)) else { continue };
        let mint = match s.mint_ix {
            Some(i) => ix.accounts.get(i as usize).and_then(|a| acct(tx, *a)),
            None => ix.accounts.iter().filter_map(|a| acct(tx, *a)).find(|k| followed(k)),
        };
        return Some((n, mint, ix.data.get(1).copied().unwrap_or(0)));
    }
    None
}

/// a curve state of the tape: (slot, block index, vSOL, vTOK)
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct St { pub s: u64, pub i: u64, pub vsol: u64, pub vtok: u64 }
impl St { pub fn p(&self) -> f64 { self.vsol as f64 / (self.vtok as f64).max(1.0) } }
/// THE REFERENCE of a landing at (slot, idx) (pure): the last state at or before (slot, idx - gap); idx < gap: the last state of an
/// earlier slot; none on the tape: `pre` (the curve when the window opened)
pub fn reference(tape: &[St], pre: St, slot: u64, idx: u64, gap: u64) -> St {
    tape.iter().rev().find(|e| if idx >= gap { (e.s, e.i) <= (slot, idx - gap) } else { e.s < slot }).copied().unwrap_or(pre)
}
/// verdict (a), our limit: the landing price <= (1 - DROP) x the reference price
pub fn verdict_a(r: &St, l: &St) -> bool { r.vsol > 0 && l.p() <= (1.0 - DROP) * r.p() }
/// verdict (b), the rival's drop gate: vSOL fell by >= GATE_PPM of the reference AND by >= GATE_ABS
pub fn verdict_b(r: &St, l: &St) -> bool {
    l.vsol < r.vsol && (r.vsol - l.vsol) as u128 * 1_000_000 >= r.vsol as u128 * GATE_PPM as u128 && r.vsol - l.vsol >= GATE_ABS
}
/// our tokens for `size` right behind the state `e` (the pump buy at fee rate `fr`)
pub fn entry(e: &St, size: u64, fr: f64) -> u64 { pl::buy_out(e.vsol, e.vtok, size, fr) }
/// the return of selling `q` tokens LAYERED on the recorded state `x` (the tape has no buy of ours: the real curve at that moment
/// is the recorded one with our q tokens out; the sell brings it back to the recorded one): proceeds after the fee / size - 1
pub fn ret_at(x: &St, q: u64, fr: f64, size: u64) -> f64 {
    if q == 0 || q >= x.vtok || size == 0 { return -1.0; }
    let k = x.vsol as u128 * x.vtok as u128;
    let gross = (k / (x.vtok - q) as u128).saturating_sub(x.vsol as u128) as f64;
    gross * (1.0 - fr) / size as f64 - 1.0
}

/// a would-fill: the crossing trade it lands behind, its reference, our tokens
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Fill { pub at: St, pub rf: St, pub q: u64, pub n: u32 }

pub struct Win {
    pub id: u64, pub mint: Pk, pub src: usize,
    /// the first try: slot, block index (None: not on the tap), signature, type byte, CU price
    pub first: (u64, Option<u64>, [u8; 64], u8, Option<u64>),
    pub tries: u32, pub try_slots: u32, pub last_try: u64,
    /// the armed slots [lo, hi]: lo = the first try's slot + 1; hi moves with the tries until the close
    pub lo: u64, pub hi: u64,
    pub pre: St, pub fr: f64, pub age: u64,
    pub tape: Vec<St>, pub over: bool,
    /// landing positions judged (trades in armed slots while open)
    pub n_pos: u32,
    pub a: Option<Fill>, pub b: Option<Fill>,
    pub rival_buy: Option<(u64, u64)>,
    pub closed: Option<(&'static str, u64)>,
    pub gates: serde_json::Value,
}

#[derive(Clone, Debug, Default)]
pub struct Cnt {
    pub tries: u64, pub by_src: [u64; SRC_MAX], pub no_mint: u64, pub not_followed: u64, pub young: u64, pub no_state: u64, pub vsol_out: u64, pub cooldown: u64,
    pub windows: u64, pub slots: u64, pub closes: std::collections::BTreeMap<&'static str, u64>,
    pub fills_a: u64, pub fills_b: u64, pub ret_a: f64, pub ret_b: f64, pub valued_a: u64, pub valued_b: u64,
    pub rival_bought: u64, pub rival_first: u64, pub tape_over: u64,
}

#[derive(Default)]
pub struct E5f {
    pub ctl: Option<(String, Option<std::time::SystemTime>, Instant)>,
    /// a key of the arm was in the file (only then anything of it is written)
    pub used: bool,
    /// THE SWITCH the hot path reads
    pub on: bool,
    pub k: Keys,
    pub clock: u64, pub wid: u64,
    /// every mint's newest curve state (kept only while on)
    pub last: FxHashMap<Pk, (St, f64)>,
    pub open: FxHashMap<Pk, Win>,
    /// closed windows waiting for the slot after their would-fill
    pub pend: Vec<Win>,
    pub cool: FxHashMap<Pk, u64>,
    pub n: Cnt,
    pub ctl_changes: u64, pub ctl_errors: u64,
}
impl E5f {
    #[inline]
    pub fn is_signer(&self, k: &Pk) -> bool { self.k.src.iter().any(|s| s.signer == *k) }
}

impl PsLive {
    pub(super) fn e5f_start(&mut self) {
        self.e5f = E5f { ctl: self.cfg.ledger_ctl.clone().map(|p| (p, None, Instant::now())), k: Keys::default(), ..Default::default() };
        self.e5f_ctl_check(true);
    }
    pub(super) fn e5f_ctl_check(&mut self, force: bool) {
        let Some((path, mt0, at)) = self.e5f.ctl.clone() else { return };
        if !force && at.elapsed() < CTL_EVERY { return; }
        let mt = std::fs::metadata(&path).and_then(|m| m.modified()).ok();
        if let Some(c) = self.e5f.ctl.as_mut() { c.2 = Instant::now(); }
        if !force && mt == mt0 { return; }
        if let Some(c) = self.e5f.ctl.as_mut() { c.1 = mt; }
        let got = match std::fs::read(&path) { Ok(b) => ctl_parse(&b), Err(e) if e.kind() == std::io::ErrorKind::NotFound => ctl_parse(b"{}"), Err(e) => Err(e.to_string()) };
        self.e5f_apply(got, &path);
    }
    /// apply the parsed keys (the tests call it directly): absent = the default, a refused value = the old one stays
    pub(super) fn e5f_apply(&mut self, got: std::result::Result<Ctl, String>, path: &str) {
        let Ok(c) = got else { return };
        // only the arm's own switch at "log" (or a refused value of it) makes it "used": "off" and the other keys alone write nothing
        if matches!(c.mode, Some(Ok(true)) | Some(Err(_))) { self.e5f.used = true; }
        if !self.e5f.used { return; }
        let now = arbx::feeds::clock::now_ns();
        let (was, d) = (self.e5f.k.clone(), Keys::default());
        let mut errs: Vec<(&'static str, String)> = Vec::new();
        fn take<T: Clone>(k: &'static str, v: &Kv<T>, old: &T, def: T, errs: &mut Vec<(&'static str, String)>) -> T {
            match v { None => def, Some(Ok(x)) => x.clone(), Some(Err(e)) => { errs.push((k, e.clone())); old.clone() } }
        }
        let k = Keys { on: take(K, &c.mode, &was.on, false, &mut errs), src: take(K_SRC, &c.src, &was.src, d.src, &mut errs), vsol: take(K_VSOL, &c.vsol, &was.vsol, d.vsol, &mut errs),
            min_age: take(K_AGE, &c.min_age, &was.min_age, d.min_age, &mut errs), tail: take(K_TAIL, &c.tail, &was.tail, d.tail, &mut errs), cool: take(K_COOL, &c.cool, &was.cool, d.cool, &mut errs),
            size: take(K_SIZE, &c.size, &was.size, d.size, &mut errs), gap: take(K_GAP, &c.gap, &was.gap, d.gap, &mut errs) };
        for (key, e) in errs {
            self.e5f.ctl_errors += 1;
            self.rec(serde_json::json!({"ev": "presend_live_ledger_mode", "ok": false, "key": key, "err": e, "path": path, "dip75": true, "t": now}));
            self.line(format!("  PRESEND LIVE LEDGER MODES dip75: \"{key}\" REFUSED ({e}): the old value stays"));
        }
        if k == was { return; }
        // the arm goes off / its sources change: every open window ends here (their records are written)
        if was.on && (!k.on || k.src != was.src) { self.e5f_close_all("keys"); }
        self.e5f.k = k.clone();
        self.e5f.on = k.on;
        if !k.on { self.e5f.last = FxHashMap::default(); self.e5f.cool.clear(); }
        // dip78: the tap is shared with MC2 (the union of both arms' signers; MC2 off: exactly E5F's list, as dip75)
        self.mc2_tap();
        self.e5f.ctl_changes += 1;
        let (jn, jw) = (k.json(), was.json());
        let ch: Vec<String> = jn.as_object().unwrap().iter().filter(|(x, v)| jw.get(x.as_str()) != Some(*v)).map(|(x, v)| format!("{x} {} -> {v}", jw[x.as_str()])).collect();
        self.rec(serde_json::json!({"ev": "presend_live_ledger_mode", "ok": true, "dip75": {"e5f": jn}, "was": {"dip75": {"e5f": jw}}, "path": path, "t": now}));
        self.line(format!("  PRESEND LIVE LEDGER MODES dip75: {} ({path}) | {}", ch.join(", "), if k.on {
            format!("E5F LOG (a shadow arm: NOTHING IS SENT): a window opens at the first OK try of {} on a mint we follow from its create (vSOL {}..{} SOL, age >= {} slots), our would-tries from the next slot, open while the tries keep landing, closed {} slots after the last try / at our would-fill / when vSOL leaves the band, cooldown {} slots | verdicts (a) price <= {:.2} x and (b) vSOL <= {:.4} x and >= {} SOL lower than the state {} block txs before the landing | paper arm E5F at {} SOL",
                k.src.iter().map(|s| format!("{}.. on {}.. (mint = account {})", &b58(&s.signer)[..8], &b58(&s.program)[..8], s.mint_ix.map_or("scan".to_string(), |i| i.to_string()))).collect::<Vec<_>>().join(" / "),
                k.vsol.0 as f64 / 1e9, k.vsol.1 as f64 / 1e9, k.min_age, k.tail, k.cool, 1.0 - DROP, 1.0 - GATE_PPM as f64 / 1e6, GATE_ABS as f64 / 1e9, k.gap, k.size as f64 / 1e9)
        } else { "E5F OFF: nothing".to_string() }));
    }

    /// an executed OK arrival while the arm is on (PsLive::on_arrival): the slot clock; a source signer's transaction = a try
    #[inline]
    pub(super) fn e5f_arrival(&mut self, a: &arbx::feeds::Arrival) {
        if a.slot > self.e5f.clock { self.e5f_clock(a.slot); }
        match a.tx.keys.first() { Some(k) if self.e5f.is_signer(k) => {} _ => return }
        self.e5f_try(a);
    }
    fn e5f_try(&mut self, a: &arbx::feeds::Arrival) {
        let det = &self.det;
        let Some((src, mint, typ)) = decode(&self.e5f.k.src, &a.tx, &|m| det.followed(m)) else { return };
        let idx = arbx::feeds::e5f_take(&a.tx.sig).or_else(|| a.exec.as_ref().map(|x| x.index));
        let x = &mut self.e5f;
        x.n.tries += 1; x.n.by_src[src.min(SRC_MAX - 1)] += 1;
        let Some(mint) = mint else { x.n.no_mint += 1; return };
        let slot = a.slot;
        if let Some(w) = x.open.get_mut(&mint) {
            w.tries += 1;
            if slot > w.last_try { w.try_slots += 1; w.last_try = slot; w.hi = slot + x.k.tail; }
            return;
        }
        if x.cool.get(&mint).is_some_and(|c| slot <= *c + x.k.cool) { x.n.cooldown += 1; return; }
        if !self.det.followed(&mint) { x.n.not_followed += 1; return; }
        let age = slot.saturating_sub(self.det.create_slot(&mint).unwrap_or(slot));
        if age < x.k.min_age { x.n.young += 1; return; }
        let Some((pre, fr)) = x.last.get(&mint).copied() else { x.n.no_state += 1; return };
        if pre.vsol < x.k.vsol.0 || pre.vsol > x.k.vsol.1 { x.n.vsol_out += 1; return; }
        x.wid += 1;
        x.n.windows += 1;
        let id = x.wid;
        let tail = x.k.tail;
        // OUR GATES, as fields only (no gate changes what E5F logs)
        let h6 = self.det.holders_at_least(&mint, psrearm::RE_BIG, &self.user).unwrap_or_default();
        let gates = serde_json::json!({"blocklist": self.bl_send_hit(&mint).map(|(k, p)| serde_json::json!([b58(&k), p])), "botdepth_n": self.bd_list_depth(&mint, slot), "age": age,
            "rearm_age_skip": age > RE_AGE_MAX, "holders6": h6.len(), "holder6_max_pct": h6.iter().map(|h| h.1).max().map(|b| (b as f64 / pl::SUPPLY * 1e4).round() / 100.0),
            "crowdexit": null, "quiet": null});
        self.e5f.open.insert(mint, Win { id, mint, src, first: (slot, idx, a.tx.sig, typ, a.tx.cu_price()), tries: 1, try_slots: 1, last_try: slot, lo: slot + 1, hi: slot + tail, pre, fr, age,
            tape: Vec::new(), over: false, n_pos: 0, a: None, b: None, rival_buy: None, closed: None, gates });
    }
    /// every trade while the arm is on (PsLive::on_exec): the mint's newest curve state; a mint with a window: its tape, the verdicts
    #[inline]
    pub(super) fn e5f_trade(&mut self, t: &pl::Trade) {
        let x = &mut self.e5f;
        let st = St { s: t.s, i: t.i as u64, vsol: t.vsol, vtok: t.vtok };
        x.last.insert(t.mint, (st, t.fr()));
        if x.open.is_empty() && x.pend.is_empty() { return; }
        // a source's real BUY on the mint (the first one since the window opened; also behind a would-fill that closed it)
        let rival = t.buy && x.k.src.iter().any(|s| s.signer == t.user);
        for w in x.pend.iter_mut().filter(|w| w.mint == t.mint) {
            if w.tape.len() < TAPE_MAX { w.tape.push(st); } else { w.over = true; }
            if rival && w.rival_buy.is_none() { w.rival_buy = Some((t.s, t.i as u64)); }
        }
        let Some(w) = x.open.get_mut(&t.mint) else { return };
        if rival && w.rival_buy.is_none() { w.rival_buy = Some((t.s, t.i as u64)); }
        let mut close = None;
        if t.s >= w.lo && t.s <= w.hi {
            if t.vsol < x.k.vsol.0 || t.vsol > x.k.vsol.1 { close = Some("vsol_out"); }
            else {
                w.n_pos += 1;
                let rf = reference(&w.tape, w.pre, t.s, t.i as u64, x.k.gap);
                if w.b.is_none() && verdict_b(&rf, &st) { w.b = Some(Fill { at: st, rf, q: entry(&st, x.k.size, w.fr), n: w.n_pos }); }
                if verdict_a(&rf, &st) { w.a = Some(Fill { at: st, rf, q: entry(&st, x.k.size, w.fr), n: w.n_pos }); close = Some("would_fill"); }
            }
        }
        if w.tape.len() < TAPE_MAX { w.tape.push(st); } else { w.over = true; }
        if let Some(why) = close { let s = t.s; self.e5f_close(&t.mint, why, s); }
    }
    /// the slot clock moved: the windows past their tail close; the closed ones whose next slot is over are written
    fn e5f_clock(&mut self, slot: u64) {
        self.e5f.clock = slot;
        if !self.e5f.open.is_empty() {
            let due: Vec<(Pk, u64)> = self.e5f.open.values().filter(|w| slot > w.hi).map(|w| (w.mint, w.hi)).collect();
            for (m, hi) in due { self.e5f_close(&m, "tail", hi); }
        }
        if !self.e5f.pend.is_empty() {
            let (done, keep): (Vec<Win>, Vec<Win>) = std::mem::take(&mut self.e5f.pend).into_iter().partition(|w| slot > Self::e5f_need(w));
            self.e5f.pend = keep;
            for w in done { self.e5f_write(w); }
        }
        if self.e5f.last.len() > LAST_MAX { let lo = slot.saturating_sub(20_000); self.e5f.last.retain(|_, v| v.0.s >= lo); self.e5f.cool.retain(|_, c| *c >= lo); }
    }
    /// the last slot a closed window still reads: the slot after its latest would-fill (none: its close)
    fn e5f_need(w: &Win) -> u64 { [w.a, w.b].iter().flatten().map(|f| f.at.s + 1).max().unwrap_or(0) }
    fn e5f_close(&mut self, mint: &Pk, why: &'static str, at: u64) {
        let Some(mut w) = self.e5f.open.remove(mint) else { return };
        let x = &mut self.e5f;
        w.hi = at.max(w.lo.saturating_sub(1));
        w.closed = Some((why, at));
        x.cool.insert(*mint, at);
        *x.n.closes.entry(why).or_default() += 1;
        x.n.slots += (w.hi + 1).saturating_sub(w.lo);
        if w.a.is_some() || w.b.is_some() { x.pend.push(w); } else { self.e5f_write(w); }
    }
    fn e5f_close_all(&mut self, why: &'static str) {
        let ms: Vec<(Pk, u64)> = self.e5f.open.values().map(|w| (w.mint, w.hi.min(self.e5f.clock))).collect();
        for (m, at) in ms { self.e5f_close(&m, why, at); }
        for w in std::mem::take(&mut self.e5f.pend) { self.e5f_write(w); }
    }
    /// the window's record "e5f_window" (the spec's record; the paper's log window of the arm "e5f")
    fn e5f_write(&mut self, w: Win) {
        let (size, gap) = (self.e5f.k.size, self.e5f.k.gap);
        let sol = |v: u64| v as f64 / 1e9;
        let r4 = |v: f64| (v * 1e4).round() / 1e4;
        let fill = |f: &Fill| {
            // the next slot's states of the mint: sold at its first / its last state (none: the state it entered the slot with)
            let nx: Vec<&St> = w.tape.iter().filter(|e| e.s == f.at.s + 1).collect();
            let enter = w.tape.iter().rev().find(|e| e.s <= f.at.s).copied().unwrap_or(f.at);
            let (first, last) = (nx.first().map_or(enter, |e| **e), nx.last().map_or(enter, |e| **e));
            let (rf_, rl) = (ret_at(&first, f.q, w.fr, size), ret_at(&last, f.q, w.fr, size));
            (serde_json::json!({"slot": f.at.s, "idx": f.at.i, "pos": f.n, "vsol": sol(f.at.vsol), "ref": [f.rf.s, f.rf.i], "ref_vsol": sol(f.rf.vsol), "ratio": r4(f.at.p() / f.rf.p().max(1e-30)),
                "drop_vsol": sol(f.rf.vsol.saturating_sub(f.at.vsol)), "p": f.at.p(), "tokens": f.q, "next": {"n": nx.len(), "ret_first": r4(rf_), "ret_last": r4(rl)}}), rl)
        };
        let (ja, jb) = (w.a.as_ref().map(&fill), w.b.as_ref().map(&fill));
        // who lands first, against verdict (a)'s crossing (none: verdict (b)'s)
        let cross = w.a.or(w.b).map(|f| (f.at.s, f.at.i));
        let (rival_first, rival_behind) = match (w.rival_buy, cross) {
            (Some(rb), Some(c)) => (Some(rb < c || (rb.0 == c.0 && rb.1 - c.1 <= LAND_MED_TX)), (rb.0 == c.0 && rb.1 >= c.1).then(|| rb.1 - c.1)),
            _ => (None, None) };
        let n = &mut self.e5f.n;
        if let Some((_, r)) = &ja { n.fills_a += 1; n.valued_a += 1; n.ret_a += r; }
        if let Some((_, r)) = &jb { n.fills_b += 1; n.valued_b += 1; n.ret_b += r; }
        if cross.is_some() && w.rival_buy.is_some() { n.rival_bought += 1; if rival_first == Some(true) { n.rival_first += 1; } }
        if w.over { n.tape_over += 1; }
        let s = self.e5f.k.src.get(w.src).copied();
        let (why, at) = w.closed.unwrap_or(("?", w.hi));
        self.rec(serde_json::json!({"ev": "e5f_window", "w": w.id, "mint": b58(&w.mint), "mode": "log", "src": w.src, "signer": s.map(|s| b58(&s.signer)), "program": s.map(|s| b58(&s.program)),
            "first": {"slot": w.first.0, "idx": w.first.1, "sig": bs58::encode(&w.first.2).into_string(), "typ": w.first.3, "cu_price": w.first.4},
            "tries": w.tries, "try_slots": w.try_slots, "last_try": w.last_try, "lo": w.lo, "hi": w.hi, "close": why, "close_slot": at, "age": w.age, "vsol0": sol(w.pre.vsol),
            "k": TRIES_K, "size": size, "drop": DROP, "gap_tx": gap, "n_pos": w.n_pos, "a": ja.map(|x| x.0), "b": jb.map(|x| x.0),
            "rival_buy": w.rival_buy.map(|b| [b.0, b.1]), "rival_first": rival_first, "rival_behind": rival_behind, "land_med_tx": LAND_MED_TX, "tape_over": w.over, "gates": w.gates,
            "t": arbx::feeds::clock::now_ns()}));
    }

    pub(super) fn e5f_status(&self) -> String {
        let x = &self.e5f;
        if !x.used { return String::new(); }
        let n = &x.n;
        let mean = |s: f64, k: u64| if k == 0 { 0.0 } else { s / k as f64 * 100.0 };
        format!(" | E5F {}: tries {} (no mint {}, not followed {}, young {}, no state {}, vSOL out {}, cooldown {}) | windows {} (open {}, waiting {}) armed mint-slots {} closes {:?} | would-fills (a) {} (b) {} | value one slot later at {:.3} SOL: (a) {:+.4} SOL mean {:+.2}% (b) {:+.4} SOL mean {:+.2}% | rival bought in {} of them, first in {} ({:.0}%){}",
            if x.on { "LOG" } else { "OFF" }, n.tries, n.no_mint, n.not_followed, n.young, n.no_state, n.vsol_out, n.cooldown, n.windows, x.open.len(), x.pend.len(), n.slots, n.closes, n.fills_a, n.fills_b,
            x.k.size as f64 / 1e9, n.ret_a * x.k.size as f64 / 1e9, mean(n.ret_a, n.valued_a), n.ret_b * x.k.size as f64 / 1e9, mean(n.ret_b, n.valued_b), n.rival_bought, n.rival_first,
            if n.rival_bought == 0 { 0.0 } else { n.rival_first as f64 / n.rival_bought as f64 * 100.0 }, if x.ctl_errors > 0 { format!(" (control errors {})", x.ctl_errors) } else { String::new() })
    }
    /// run_end: the open windows end here ("run_end"; their records are written first)
    pub(super) fn e5f_finish(&mut self) -> Option<serde_json::Value> {
        if !self.e5f.used { return None; }
        self.e5f_close_all("run_end");
        let x = &self.e5f;
        let n = &x.n;
        Some(serde_json::json!({"keys": x.k.json(), "tries": n.tries, "tries_by_source": &n.by_src[..x.k.src.len().min(SRC_MAX)], "no_mint": n.no_mint, "not_followed": n.not_followed, "young": n.young,
            "no_state": n.no_state, "vsol_out": n.vsol_out, "cooldown": n.cooldown, "windows": n.windows, "armed_mint_slots": n.slots, "closes": n.closes, "would_fills_a": n.fills_a, "would_fills_b": n.fills_b,
            "ret_sum_a": n.ret_a, "ret_sum_b": n.ret_b, "sol_a": n.ret_a * x.k.size as f64 / 1e9, "sol_b": n.ret_b * x.k.size as f64 / 1e9, "rival_bought": n.rival_bought, "rival_first": n.rival_first,
            "tape_over": n.tape_over, "ctl_changes": x.ctl_changes, "ctl_errors": x.ctl_errors}))
    }
}

#[cfg(test)]
#[path = "dip75_e5f_tests.rs"]
mod dip75_e5f_tests;
