// =====================================================================================================================
// dip61 (owner 11-24 "lets do it"): BT TRY TIMING + PER-KIND TRIES / FEES. Study: ~/sniper-studies/sniper-feecut/out/SUMMARY.txt
// (54-55 % of BT tries land after their one-slot deadline and still pay; tries 4 / 5 of a slot land on time 22 % / 3 %).
// EVERYTHING HERE IS OFF BY DEFAULT: without a dip61 flag / hot key every try, record and filter-state hash is dip60's, but for
// the additive log-only "dl1" object on a BT landing record (the slot+1 shadow, see 5).
//
// 1. BT TRY TIMING
//    --presend-live-bt-gap-ms N   (hot key "bt_gap_ms"; 0 = off = dip60, else 1..200)
//        dip60: a window's tries go every slot_length / k from its arm, as long as the window is armed (5..9 a slot at k 5).
//        With N: every ARMED SLOT gets its own burst: at most k tries (the kind's k), the first at the slot's ANCHOR, the next
//        ones N ms apart; what is left of the k at the slot's end is dropped. A wait at the stale-reference guard burns no try
//        (it is counted once per window-slot as "bt_ref_wait"); a try the rate rules refuse (bt_cap_tps, bt_reserve_*) IS one of
//        the k, as a refused tick of the dip60 pace is. A dense burst needs room in BT's own bucket ("bt_tps": burst = tps / 4).
//        The values are read at every try: a change applies at once, to armed windows too.
//        THE ANCHOR of an armed slot n = the moment the EXECUTED feed has entered slot n on the main loop (slot n-1 is complete;
//        for a window's first armed slot that is the arm itself, for its second one the stale-reference guard's opening).
//    --presend-live-bt-lead-ms N  (hot key "bt_lead_ms"; 0 = off = dip60, else 1..100)
//        A try for slot n may be signed up to N ms BEFORE its anchor's EXPECTED time = (the moment the executed feed entered
//        slot n-1) + one slot length (the engine's measured slot length), once our own slot clock is in slot n. It opens the
//        stale-reference guard N ms early: the try is signed on the state of slot n-2's close while slot n-1 may still have a
//        trade of the token we have not seen (the window is cut the moment the main loop sees one; the on-chain limit still
//        holds). A window's FIRST armed slot has no lead: the arm is the rule's own decision and cannot be earlier.
// 2. BT DEADLINE  --presend-live-bt-deadline-slots N (hot key "bt_deadline_slots"; 0 = dip60: the armed slot itself; 1 = armed
//    slot + 1, as T2). The try's min tokens out (the entry limit) is unchanged and is checked on chain wherever it lands. A fill
//    is accounted to the slot it was SIGNED for (its state, its reference); the exit timer / quiet exit count from the slot it
//    really landed in (PPos.land, Xq.land: unchanged code).
// 3. PER-KIND TRIES  --presend-live-bt1-k / --presend-live-bt2-k N (hot keys "bt1_k" / "bt2_k"; absent or 0 = bt_k) for the live
//    window of that kind (the paper's bill stays on bt_k); --presend-rearm-k N (hot key "rearm_k"; absent or 0 = --presend-live-k)
//    for re-arm windows armed from then on (T2 windows: untouched).
// 4. PER-KIND FEE  hot key "bt_cu_price" over --presend-live-bt-cu-price-micro (absent = the flag; the flag absent = the run's);
//    --presend-rearm-cu-price-micro N (hot key "rearm_cu_price"; absent = dip60: the run's price, the fee A/B, the fee tier). With
//    it EVERY re-arm try is signed at N micro-lamports (the tier included). The CU price really signed is "cu_price" on every
//    presend_attempt record (as before); a re-arm try on the override also says "cu_over": "rearm".
// 5. THE SLOT+1 SHADOW (log only, always): every landed BT try's landing record carries "dl1": {late (slots after the slot it was
//    signed for), met (late <= 1), and for a try that died at a one-slot deadline exactly one slot late: would_fill (the curve
//    just before its position gives >= its min tokens out), vsol_pre, tokens, pre ("tape": the token's last trade before its
//    position; "sign": none since the arm, the curve it was signed on), moot (the window already had a fill)}; counted per kind
//    in the status line, run_end ("bt.live.btN.dl1_shadow") and the record presend_live_bt_dl1 (when the counts first move, then
//    at most every 10 min, and at the end; it also carries the dip61 values: dipmon reads it).
// HOT KEYS: read from --presend-live-ledger-control every ~10 s (its mtime); absent = the start flag; a bad value is refused with
// a presend_live_ledger_mode {ok:false} record and the old value stays; a change = a record {"dip61": {key: new}} and a line.
// =====================================================================================================================
use super::*;
use super::ps55_mh1::Kv;

// the flags: pslive.rs D61FLAGS (the start-up flag check reads the names there)
/// the hot keys, in the order of `V61::get`
pub const KEYS: [&str; 8] = ["bt_gap_ms", "bt_lead_ms", "bt_deadline_slots", "bt1_k", "bt2_k", "bt_cu_price", "rearm_k", "rearm_cu_price"];
/// the keys' ranges (inclusive)
pub const RANGE: [(u64, u64); 8] = [(0, 200), (0, 100), (0, 1), (0, 20), (0, 20), (0, 3_000_000), (0, 20), (0, 1_000_000)];
/// a key of BT's (else: the re-arm's)
pub fn bt_key(i: usize) -> bool { i < 6 }
/// a key whose 0 means "not set" (the k's: 0 = the common k)
fn zero_is_none(i: usize) -> bool { matches!(i, 3 | 4 | 6) }

/// the dip61 values (the start flags, then the hot keys)
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub struct V61 {
    /// 0 = dip60's pace (slot / k from the arm)
    pub gap_ms: u64,
    pub lead_ms: u64,
    /// the BT try's deadline = its armed slot + this (0 | 1)
    pub dl: u64,
    /// per kind (bt1, bt2): None = bt_k
    pub k: [Option<u64>; 2],
    /// None = the run's CU price
    pub bt_cu: Option<u64>,
    /// None = --presend-live-k
    pub rearm_k: Option<u64>,
    /// None = dip60's price (the run's, the fee A/B's, the tier's)
    pub rearm_cu: Option<u64>,
}

impl V61 {
    pub fn get(&self, i: usize) -> Option<u64> { [Some(self.gap_ms), Some(self.lead_ms), Some(self.dl), self.k[0], self.k[1], self.bt_cu, self.rearm_k, self.rearm_cu][i] }
    pub fn set(&mut self, i: usize, v: Option<u64>) {
        match i { 0 => self.gap_ms = v.unwrap_or(0), 1 => self.lead_ms = v.unwrap_or(0), 2 => self.dl = v.unwrap_or(0), 3 => self.k[0] = v, 4 => self.k[1] = v, 5 => self.bt_cu = v, 6 => self.rearm_k = v, _ => self.rearm_cu = v }
    }
    /// a BT timing / deadline / k value is set (the BT records name them)
    pub fn bt_set(&self) -> bool { self.gap_ms > 0 || self.lead_ms > 0 || self.dl > 0 || self.k != [None; 2] }
    pub fn rearm_set(&self) -> bool { self.rearm_k.is_some() || self.rearm_cu.is_some() }
    /// the k of kind `q`'s live window
    pub fn k_of(&self, q: usize, bt_k: u64) -> u64 { self.k[q & 1].unwrap_or(bt_k) }
    pub fn json(&self) -> serde_json::Value { serde_json::Value::Object(KEYS.iter().enumerate().map(|(i, k)| (k.to_string(), serde_json::json!(self.get(i)))).collect()) }

    /// the start flags. `bt_on` = --presend-live-bt1 / -bt2 on, `rearm_on` = --presend-live-rearm on, `bt_cu` = --presend-live-bt-cu-price-micro
    pub fn from_argv(argv: &[String], bt_on: bool, rearm_on: bool, bt_cu: Option<u64>) -> Result<V61> {
        let has = |f: &str| argv.iter().skip(1).any(|x| x == f);
        let arg = |f: &str| argv.iter().position(|x| x == f).and_then(|i| argv.get(i + 1)).cloned();
        for f in D61FLAGS.iter() { if has(f) && arg(f).is_none_or(|v| v.starts_with("--")) { bail!("{f} needs a value"); } }
        if !bt_on { if let Some(f) = D61FLAGS[..5].iter().find(|f| has(f)) { bail!("{f} needs --presend-live-bt1 on or --presend-live-bt2 on"); } }
        if !rearm_on { if let Some(f) = D61FLAGS[5..].iter().find(|f| has(f)) { bail!("{f} needs --presend-live-rearm on"); } }
        let mut v = V61 { bt_cu, ..V61::default() };
        // the flags in KEYS order (bt_cu_price's flag is dip57's: given by the caller)
        for (i, f) in [(0usize, D61FLAGS[0]), (1, D61FLAGS[1]), (2, D61FLAGS[2]), (3, D61FLAGS[3]), (4, D61FLAGS[4]), (6, D61FLAGS[5]), (7, D61FLAGS[6])] {
            let Some(s) = arg(f) else { continue };
            let x = s.parse::<u64>().map(serde_json::Value::from).unwrap_or(serde_json::Value::Null);
            v.set(i, check(i, f, &x).map_err(|e| anyhow::anyhow!("{f} {s}: refused ({e})"))?);
        }
        Ok(v)
    }
}

/// one key's value against its range: Ok(None) = "not set" (a k's 0)
pub fn check(i: usize, k: &str, x: &serde_json::Value) -> std::result::Result<Option<u64>, String> {
    let (lo, hi) = RANGE[i];
    let what = ["ms between the BT tries of a slot (0 = off: slot / k)", "ms before the expected anchor (0 = off)", "slots after the armed slot (0 | 1)", "tries per armed slot (0 = bt_k)", "tries per armed slot (0 = bt_k)",
        "micro-lamports per CU", "tries per slot (0 = --presend-live-k)", "micro-lamports per CU"][i];
    let n = x.as_u64().filter(|n| (lo..=hi).contains(n)).ok_or_else(|| format!("\"{k}\": {x} (an integer {lo}..{hi}: {what})"))?;
    Ok(if n == 0 && zero_is_none(i) { None } else { Some(n) })
}

#[derive(Debug, PartialEq)]
pub struct Ctl { pub kv: [Kv<Option<u64>>; 8], pub errs: Vec<(&'static str, String)> }

/// the control file's dip61 keys (pure: unit-tested). Err: not a JSON object (nothing changes)
pub fn ctl_parse(b: &[u8]) -> std::result::Result<Ctl, String> {
    let v: serde_json::Value = serde_json::from_slice(b).map_err(|e| format!("bad JSON: {e}"))?;
    let o = v.as_object().ok_or("not an object")?;
    let mut c = Ctl { kv: [Kv::Absent; 8], errs: Vec::new() };
    for (i, k) in KEYS.iter().enumerate() {
        if let Some(x) = o.get(*k).filter(|x| !x.is_null()) { match check(i, k, x) { Ok(n) => c.kv[i] = Kv::Val(n), Err(e) => { c.kv[i] = Kv::Bad; c.errs.push((k, e)); } } }
    }
    Ok(c)
}

/// the values after a control file read (pure): absent = the start's, bad = the current one
pub fn resolve(c: &Ctl, start: &V61, cur: &V61) -> V61 {
    let mut n = *cur;
    for i in 0..KEYS.len() { n.set(i, match c.kv[i] { Kv::Absent => start.get(i), Kv::Bad => cur.get(i), Kv::Val(v) => v }); }
    n
}

// ---------------------------------------------------------------------------------------------------------------- the sender's side

const NONE: u64 = u64::MAX;
fn enc(v: Option<u64>) -> u64 { v.unwrap_or(NONE) }
fn dec(v: u64) -> Option<u64> { (v != NONE).then_some(v) }

/// what the sender reads of the BT values (in BtSh; the main loop stores a change at once)
pub struct Sh61 {
    gap_ns: AtomicU64, lead_ns: AtomicU64, dl: AtomicU64, k: [AtomicU64; 2], cu: AtomicU64,
    /// the common k now ("bt_k": what a kind without its own k takes)
    bt_k: AtomicU64,
    /// when (mono ns) the executed feed entered BtSh.exec_slot on the main loop (0: not yet)
    pub exec_t: AtomicU64,
    /// tries signed inside the lead (before the executed feed entered their slot)
    pub lead_sent: AtomicU64,
}
impl Sh61 {
    pub fn new(v: &V61, bt_k: u64) -> Sh61 {
        let s = Sh61 { bt_k: AtomicU64::new(bt_k), gap_ns: AtomicU64::new(0), lead_ns: AtomicU64::new(0), dl: AtomicU64::new(0), k: [AtomicU64::new(NONE), AtomicU64::new(NONE)], cu: AtomicU64::new(NONE), exec_t: AtomicU64::new(0), lead_sent: AtomicU64::new(0) };
        s.store(v);
        s
    }
    pub fn store(&self, v: &V61) {
        self.gap_ns.store(v.gap_ms * 1_000_000, Ordering::Relaxed); self.lead_ns.store(v.lead_ms * 1_000_000, Ordering::Relaxed); self.dl.store(v.dl.min(1), Ordering::Relaxed);
        self.k[0].store(enc(v.k[0]), Ordering::Relaxed); self.k[1].store(enc(v.k[1]), Ordering::Relaxed); self.cu.store(enc(v.bt_cu), Ordering::Relaxed);
    }
    #[inline] pub fn gap_ns(&self) -> u64 { self.gap_ns.load(Ordering::Relaxed) }
    #[inline] pub fn lead_ns(&self) -> u64 { self.lead_ns.load(Ordering::Relaxed) }
    #[inline] pub fn dl(&self) -> u64 { self.dl.load(Ordering::Relaxed) }
    pub fn set_bt_k(&self, k: u64) { self.bt_k.store(k, Ordering::Relaxed); }
    /// the tries per armed slot of kind `q`'s live window now
    #[inline] pub fn k(&self, q: usize) -> u64 { dec(self.k[q & 1].load(Ordering::Relaxed)).unwrap_or_else(|| self.bt_k.load(Ordering::Relaxed)) }
    #[inline] pub fn cu(&self) -> Option<u64> { dec(self.cu.load(Ordering::Relaxed)) }
    /// THE LEAD (pure but for the loads): a try for `slot` at `now` while the executed feed is still in `exec_slot` < slot
    pub fn lead_open(&self, exec_slot: u64, slot: u64, now: u64, slot_ns: u64) -> bool { lead_open(self.lead_ns(), exec_slot, self.exec_t.load(Ordering::Relaxed), slot, now, slot_ns) }
}

/// THE LEAD RULE (pure): the executed feed is in slot - 1 since `exec_t`; its entry into `slot` is expected at exec_t + slot_ns; a try
/// may be signed from lead_ns before that
pub fn lead_open(lead_ns: u64, exec_slot: u64, exec_t: u64, slot: u64, now: u64, slot_ns: u64) -> bool {
    lead_ns > 0 && exec_t > 0 && exec_slot + 1 == slot && now.saturating_add(lead_ns) >= exec_t.saturating_add(slot_ns)
}

/// one window's burst state in the sender (gap mode)
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct PaceSt { pub slot: u64, pub state: u64, pub n: u32, pub next: u64, pub waited: bool }

/// what a burst check says
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Due { No, Yes, /// the stale-reference guard holds the slot's first try (said once per window-slot)
    RefWait }

/// THE BURST RULE (pure): the window stands on `state`, the sender is in armed slot `slot` at `now`; `open` = the stale-reference
/// guard lets a try for this slot through now (the executed feed entered it, or the lead). At most `k` tries a slot, the first the
/// moment the guard opens, the next ones `gap_ns` apart (a pass later than one gap restarts from now: no burst to catch up)
pub fn slot_due(st: &mut PaceSt, state: u64, slot: u64, now: u64, gap_ns: u64, k: u64, open: bool) -> Due {
    if st.slot != slot || st.state != state { *st = PaceSt { slot, state, n: 0, next: 0, waited: false }; }
    if st.n as u64 >= k.max(1) { return Due::No; }
    if !open { if st.waited { return Due::No; } st.waited = true; return Due::RefWait; }
    if now < st.next { return Due::No; }
    st.next = if st.n == 0 || now - st.next >= gap_ns { now + gap_ns } else { st.next + gap_ns };
    st.n += 1;
    Due::Yes
}

/// the sender's burst states per window
#[derive(Default)]
pub struct SendPace { m: FxHashMap<u64, PaceSt> }
impl SendPace {
    pub fn due(&mut self, w: u64, state: u64, slot: u64, now: u64, gap_ns: u64, k: u64, open: bool) -> Due {
        if self.m.len() > 1024 { self.m.retain(|_, v| v.slot + 64 >= slot); }
        slot_due(self.m.entry(w).or_default(), state, slot, now, gap_ns, k, open)
    }
    /// the try's 1-based number in its slot's burst (0: none)
    pub fn i(&self, w: u64) -> u32 { self.m.get(&w).map_or(0, |s| s.n) }
}

/// THE RE-ARM TRY'S CU PRICE in the sender (psctl47::Sh47.rearm_cu = price + 1; 0 = not set: nothing changes): (price, the fee A/B's
/// view, overridden)
pub fn rearm_fee(cell: &AtomicU64, rearm: bool, price: u64, fa: Option<psfeeab::AttFee>) -> (u64, Option<psfeeab::AttFee>, bool) {
    if !rearm { return (price, fa, false); }
    let c = cell.load(Ordering::Relaxed);
    if c == 0 { return (price, fa, false); }
    let p = c - 1;
    let mut fa = fa;
    if let Some(f) = fa.as_mut() { f.cu_price = p; }
    (p, fa, true)
}

// ---------------------------------------------------------------------------------------------------------------- the shadow

/// THE SLOT+1 SHADOW of one landed BT try (pure): `sign` = the slot it was signed for, `deadline` = its deadline, `land` = where
/// it landed, `res` = its result, `pre` = the curve (virtual SOL, virtual tokens) just before its position (None: not on the tape)
pub fn dl1(sign: u64, deadline: u64, land: u64, res: &str, pre: Option<(u64, u64)>, spend: u64, fr: f64, min_out: u64, moot: bool) -> serde_json::Value {
    let late = land as i64 - sign as i64;
    let mut j = serde_json::json!({"late": late, "met": late <= 1});
    if deadline > sign { j["dl"] = (deadline - sign).into(); }
    if res == "deadline" && late == 1 && deadline == sign {
        match pre {
            Some((vsol, vtok)) => { let out = pl::buy_out(vsol, vtok, spend, fr); j["would_fill"] = (out >= min_out && min_out > 0).into(); j["vsol_pre"] = vsol.into(); j["tokens"] = out.into(); }
            None => { j["would_fill"] = serde_json::Value::Null; }
        }
        j["moot"] = moot.into();
    }
    j
}

/// the shadow's counts per kind
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Dl1 { pub landed: u64, pub on_time: u64, pub late1: u64, pub later: u64, pub would_fill: u64, pub would_fill_windows: u64, pub would_no: u64, pub unknown: u64 }
impl Dl1 {
    /// one landed try's shadow; `first` = the window had no would-fill before. -> it is a (not moot) would-fill
    pub fn add(&mut self, j: &serde_json::Value, first: bool) -> bool {
        self.landed += 1;
        match j["late"].as_i64().unwrap_or(0) { i64::MIN..=0 => self.on_time += 1, 1 => self.late1 += 1, _ => self.later += 1 }
        if j.get("would_fill").is_none() { return false; }
        match j["would_fill"].as_bool() {
            Some(true) if j["moot"] != true => { self.would_fill += 1; if first { self.would_fill_windows += 1; } true }
            Some(_) => { self.would_no += 1; false }
            None => { self.unknown += 1; false }
        }
    }
    pub fn json(&self) -> serde_json::Value {
        serde_json::json!({"landed": self.landed, "on_time": self.on_time, "late1": self.late1, "later": self.later, "would_fill": self.would_fill, "would_fill_windows": self.would_fill_windows, "would_no": self.would_no, "unknown": self.unknown})
    }
}

// ---------------------------------------------------------------------------------------------------------------- the main loop's side

/// the probe's dip61 state
pub struct D61 {
    pub start: V61, pub cur: V61,
    /// a BT / re-arm value is or was set (the records / the status name them from then on)
    pub show: bool,
    ctl: Option<(String, Option<std::time::SystemTime>, Instant)>,
    pub ctl_errors: u64, pub ctl_changes: u64,
    started: bool,
}
impl D61 {
    pub fn new(v: &V61) -> D61 { D61 { start: *v, cur: *v, show: v.bt_set() || v.rearm_set(), ctl: None, ctl_errors: 0, ctl_changes: 0, started: false } }
}

/// a value as a line shows it
fn txt(v: Option<u64>) -> String { v.map_or("-".to_string(), |x| x.to_string()) }

impl PsLive {
    /// the re-arm windows' k (dip61 --presend-rearm-k / "rearm_k"; else the run's)
    pub(super) fn d61_rearm_k(&self) -> u64 { self.d61.cur.rearm_k.unwrap_or(self.cfg.k) }

    /// the values to the sender's cells (BT's in BtSh, the re-arm's CU price in Sh47)
    fn d61_push(&mut self) {
        let v = self.d61.cur;
        if let Some(d) = self.bt.as_ref() { d.sh.t61.store(&v); }
        self.sh.f47.rearm_cu.store(v.rearm_cu.map_or(0, |p| p + 1), Ordering::Relaxed);
    }

    /// the start: the cells, the record and the line (only with a dip61 flag), the control file's first read
    pub(super) fn d61_start(&mut self) {
        if self.d61.started { return; }
        self.d61.started = true;
        self.d61_push();
        let (v, bt_k, k) = (self.d61.cur, self.bt.as_ref().map(|d| d.v.k), self.cfg.k);
        if self.d61.show {
            self.rec(serde_json::json!({"ev": "presend_live_d61_start", "values": v.json(), "bt_k": bt_k, "k": k, "slot_ms": arbx::feeds::entries::SLOT_US.load(Ordering::Relaxed) as f64 / 1e3, "t": arbx::feeds::clock::now_ns()}));
            self.line(format!("DIP61 BT TIMING / PER-KIND TRIES + FEES: BT gap {} ms (0 = slot / k from the arm), lead {} ms, deadline = armed slot + {} | k BT1 {} BT2 {} (- = bt_k {}) | BT CU price {} (- = the run's) | re-arm k {} (- = {k}), re-arm CU price {} (- = the run's / the tier's) | hot keys {}",
                v.gap_ms, v.lead_ms, v.dl, txt(v.k[0]), txt(v.k[1]), txt(bt_k), txt(v.bt_cu), txt(v.rearm_k), txt(v.rearm_cu), KEYS.join(", ")));
        }
        self.d61.ctl = self.cfg.ledger_ctl.clone().map(|p| (p, None, Instant::now()));
        self.d61_ctl_check(true);
    }

    pub(super) fn d61_ctl_check(&mut self, force: bool) {
        let Some((path, mt0, at)) = self.d61.ctl.clone() else { return };
        if !force && at.elapsed() < Duration::from_secs(10) { return; }
        let mt = std::fs::metadata(&path).and_then(|m| m.modified()).ok();
        if let Some(c) = self.d61.ctl.as_mut() { c.2 = Instant::now(); }
        if !force && mt == mt0 { return; }
        if let Some(c) = self.d61.ctl.as_mut() { c.1 = mt; }
        let got = match std::fs::read(&path) { Ok(b) => ctl_parse(&b), Err(e) if e.kind() == std::io::ErrorKind::NotFound => ctl_parse(b"{}"), Err(e) => Err(e.to_string()) };
        self.d61_ctl_apply(got, &path);
    }

    /// apply the parsed control keys (the tests call it directly)
    pub(super) fn d61_ctl_apply(&mut self, got: std::result::Result<Ctl, String>, path: &str) {
        let now = arbx::feeds::clock::now_ns();
        let mut c = match got {
            // a file that is not JSON: the other readers of the same file say so; nothing changes here
            Err(_) => return,
            Ok(c) => c,
        };
        // a key of a kind that is not on in this run is refused (said only when the key is there)
        let (bt_on, rearm_on) = (self.bt.is_some(), self.cfg.rearm.on);
        for i in 0..KEYS.len() {
            if matches!(c.kv[i], Kv::Absent | Kv::Bad) { continue; }
            let off = if bt_key(i) { (!bt_on).then_some("--presend-live-bt1 on / -bt2 on was not given at the start") } else { (!rearm_on).then_some("--presend-live-rearm on was not given at the start") };
            if let Some(why) = off { c.kv[i] = Kv::Bad; c.errs.push((KEYS[i], format!("\"{}\": {why}", KEYS[i]))); }
        }
        for (k, e) in &c.errs {
            self.d61.ctl_errors += 1;
            self.rec(serde_json::json!({"ev": "presend_live_ledger_mode", "ok": false, "key": k, "err": e, "path": path, "dip61": true, "t": now}));
            self.line(format!("  PRESEND LIVE LEDGER MODES dip61: \"{k}\" REFUSED ({e}): the old value stays"));
        }
        let (start, cur) = (self.d61.start, self.d61.cur);
        let new = resolve(&c, &start, &cur);
        if new == cur { return; }
        self.d61.cur = new;
        self.d61.show = true;
        self.d61_push();
        let bt_k = self.bt.as_ref().map(|d| d.v.k);
        for (i, k) in KEYS.iter().enumerate() {
            let (was, want) = (cur.get(i), new.get(i));
            if was == want { continue; }
            self.d61.ctl_changes += 1;
            let what = match i {
                0 => format!("BT tries: {} (at once, armed windows too)", if new.gap_ms == 0 { "every slot / k from the arm (dip60)".to_string() } else { format!("a burst per armed slot, {} ms apart, at most k", new.gap_ms) }),
                1 => format!("a BT try may be signed {} ms before the executed feed is expected in its slot", new.lead_ms),
                2 => format!("a BT try's deadline = its armed slot + {}", new.dl),
                3 | 4 => format!("{} tries per armed slot: {} (- = bt_k {})", ps57_bt::KEY[i - 3].to_uppercase(), txt(want), txt(bt_k)),
                5 => format!("BT tries signed at CU price {} (- = the run's)", txt(want)),
                6 => format!("re-arm windows armed from now on pace at k {} (- = the run's {})", txt(want), self.cfg.k),
                _ => format!("re-arm tries signed at CU price {} (- = the run's / the tier's)", txt(want)),
            };
            self.rec(serde_json::json!({"ev": "presend_live_ledger_mode", "ok": true, "dip61": {*k: want}, "was": {"dip61": {*k: was}}, "path": path, "t": now}));
            self.line(format!("  PRESEND LIVE LEDGER MODES dip61: {k} {} -> {} ({path}): {what}", txt(was), txt(want)));
        }
        // the filter state follows at the next tick (fs_tick's automatic check)
    }

    /// the filter state's part (only once a value is or was set: else dip60's state, its hash unchanged)
    pub(super) fn d61_fs(&self) -> Option<serde_json::Value> { self.d61.show.then(|| self.d61.cur.json()) }

    /// the 60 s status line's part ("" while nothing is set)
    pub(super) fn d61_status(&self) -> String {
        if !self.d61.show { return String::new(); }
        let v = &self.d61.cur;
        format!(" | DIP61 BT gap {} ms lead {} ms deadline +{} k {}/{} cu {} (lead tries {}) | re-arm k {} cu {}{}", v.gap_ms, v.lead_ms, v.dl, txt(v.k[0]), txt(v.k[1]), txt(v.bt_cu),
            self.bt.as_ref().map_or(0, |d| d.sh.t61.lead_sent.load(Ordering::Relaxed)), txt(v.rearm_k), txt(v.rearm_cu), if self.d61.ctl_errors > 0 { format!(" (control errors {})", self.d61.ctl_errors) } else { String::new() })
    }

    /// run_end's part (None while nothing is or was set)
    pub(super) fn d61_finish(&self) -> Option<serde_json::Value> {
        self.d61.show.then(|| serde_json::json!({"values": self.d61.cur.json(), "start": self.d61.start.json(), "ctl_changes": self.d61.ctl_changes, "ctl_errors": self.d61.ctl_errors,
            "lead_tries": self.bt.as_ref().map(|d| d.sh.t61.lead_sent.load(Ordering::Relaxed))}))
    }
}
