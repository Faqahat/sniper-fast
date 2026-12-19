// =====================================================================================================================
// dip68 CROWDEXIT (the study's "B-deep": ~/sniper-studies/sniper-coordattack-1207/SPEC.md; owner 7 Dec ~9 PM PKT "build B Deep live
// ready (we will start with log)"). The pure rule is src/crowdexit.rs. T2 and re-arm windows only, every pre-send try.
//   the set      at a try's signing (the window's set as of its send time: kept at the arm, every trade of the mint, every snapshot):
//                the TRUE-balance book's holders with band.0 % <= balance < band.1 % (default 0.5 .. 3.0), OURS and the window's
//                trigger wallet excluded (the dev is not), the top crowdexit_n (8) by balance; floor = crowdexit_floor (0.9) x balance
//   the verdict  at landing (the book at the landing position, as cascade.set): would_abort = crowdexit_k (3) or more below their floor
// HOT KEYS (the ledger control file; own reader every ~10 s on the file's mtime). NO dip68 CROWDEXIT KEY IN THE FILE = dip67: nothing runs
// (no state, no record, no field, no line, no status / run_end / filter-state part; the sender reads one atomic). Absent key = default.
// A bad value: presend_live_ledger_mode {ok: false, key, err, dip68: true} + "PRESEND LIVE LEDGER MODES dip68: "<key>" REFUSED (<why>): the
// old value stays". A change: one presend_live_ledger_mode {ok: true, dip68: {..}, was: {dip68: {..}}} + one line.
//   "crowdexit": "off" | "log" | "live"      absent = off.
//      log:  T2 / re-arm fill records (presend_live_fill) and presend_attempt_land records with a verdict (a later try that failed
//            ata_exists; in live also a try the guard aborted) get crowdexit {name, mode, n, below, would_abort, k, set: [[wallet,
//            sign_pct, land_pct]]}. No transaction changes.
//      live: log + the check ON CHAIN: a T2 / re-arm try whose set can fail (>= k members) carries OUR snipe-guard (CYBER, ASSERT op:
//            the slot deadline + up to n holder floors, max_viol k - 1) at index 2 INSTEAD of the Lighthouse slot deadline; a try with no
//            book snapshot of the mint, or a set of fewer than k members, is exactly today's try (Lighthouse). Floors dropped from the
//            tail if the try would exceed 1,232 bytes (a check that can no longer fail = snipe-guard deadline only). Going live is
//            VERIFIED FIRST (fail closed, simulation only, nothing sent): the program is executable, a deadline-only ASSERT from our
//            wallet passes, a late one fails "deadline", two empty floors fail "floors" (= ps43_guard::verify). Until it passes the
//            tries stay Lighthouse ("verifying"); a failed check keeps log ("live REFUSED (...)") until a key changes. Program v0.3 on
//            chain refuses our wallet EPykqB.. (not compiled in): upgrade to v0.4 (ops/guard/UPGRADE_V04.md) or init the allowlist and
//            write "crowdexit_allowlist". Refused with --presend-live-guard set (its own floors), and without the true-balance book.
//      A "live" at the run's FIRST read is HELD at log until the key reads something else (write "log", then "live").
//   "crowdexit_k": 1..12 (3)  "crowdexit_n": 1..12 (8; k <= n; dip79: was 1..8. 12 = the guard program v0.4's limit; how many a try
//   carries is capped by "guard_max_floors" (ps79_cx2.rs) and by the 1,232 bytes: 8 without the buy's lookup table "buy_alt")  "crowdexit_floor": 0.5..0.99 (0.9)  "crowdexit_band": [lo, hi] % (0 <= lo < hi
//   <= 100; [0.5, 3.0])  "crowdexit_program": base58 (CYBERjpcrxMLkZyuvP3D3aEKpvuTKHiwwU8cvT5TudiZ)  "crowdexit_allowlist": base58 | null
//   (none: our wallet must be compiled into the program)
// Rule B's small_floor (now HOLDFLOOR) is untouched (its own key, its own field) for the comparison.
// dip74 (the r129 leak: three re-arm fills with would_abort true, all on tries that carried NO guard, -0.19 SOL: two were the window's
// first try, signed 2-9 ms before the arm's snapshot arrived, one a window whose snapshot read was rate-limited; ~/sniper-handoff/dip74):
//   "crowdexit_nosnap": "on" | "off" (absent = off = dip73 byte for byte: the key is not even named in a record). on: a window on a
//      mint the true-balance book has tracked FROM ITS CREATE gets its live floors WITHOUT waiting for a snapshot of the mint (the
//      book's band holders from the post balances since the create, their real token accounts): the tries signed before the arm's
//      snapshot arrives, and every try of a window whose snapshot read failed, carry the guard instead of going out as Lighthouse
//      tries; such a try's record says crowdexit.nosnap true. A mint first seen after its create still needs the snapshot.
// =====================================================================================================================
use super::*;
use super::ps55_mh1::{Kv, M3};
use arbx::crowdexit as cxr;
use std::sync::atomic::AtomicBool;
use std::collections::VecDeque;

pub const NAME: &str = "CROWDEXIT";
pub const K_CX: &str = "crowdexit";
pub const K_K: &str = "crowdexit_k";
pub const K_N: &str = "crowdexit_n";
pub const K_FLOOR: &str = "crowdexit_floor";
pub const K_BAND: &str = "crowdexit_band";
pub const K_PROG: &str = "crowdexit_program";
pub const K_AL: &str = "crowdexit_allowlist";
pub const KEYS: [&str; 7] = [K_CX, K_K, K_N, K_FLOOR, K_BAND, K_PROG, K_AL];
/// dip74: live floors without a snapshot of the mint (a mint tracked from its create); absent = off = dip73
pub const K_NS: &str = "crowdexit_nosnap";
/// dip84: the default is ps84_guardcfg::program() (--guard-program, else this id); kept for the record / tests
#[allow(dead_code)]
pub const PROGRAM_DEF: &str = "CYBERjpcrxMLkZyuvP3D3aEKpvuTKHiwwU8cvT5TudiZ";
pub const CTL_EVERY: Duration = Duration::from_secs(10);
/// a window's sets kept (the newest at the end), the per-try sets / landing verdicts (bounded)
const Q_MAX: usize = 8;
const SIG_MAX: usize = 50_000;

// ---------------------------------------------------------------------------------------------------------------- the sender's view
/// the live set of a window as the SENDER reads it: the guard (holders mode, the CROWDEXIT params) and its floors
pub struct CxLive { pub g: ps43_guard::G43, pub h: ps43_guard::HSet,
    /// dip74: built without a true-balance snapshot of the mint ("crowdexit_nosnap": "on"; false on every set without the key)
    pub nosnap: bool,
    /// dip79 CROWDEXIT2's group A: (the first n_a floors, max_viol_a): the guard program v0.5's second threshold. None: one threshold
    /// (every CROWDEXIT set; a wide set without "crowdexit2_k_a")
    pub ga: Option<(u8, u8)> }
/// one atomic for the sender while CROWDEXIT is not live (nothing else is read)
static CX_ON: AtomicBool = AtomicBool::new(false);
static CX_SETS: Mutex<Option<FxHashMap<u64, Arc<CxLive>>>> = Mutex::new(None);
/// tests (dip79): the thread of the ONE test that drives CROWDEXIT's process-wide live state (CX_ON / CX_SETS / CX_N). `cx68_start`
/// resets that state, and EVERY test's `PsLive::for_test` runs it: a reset from another test's thread between this test's "verified"
/// and its read made `dip68_cx_sets_sign_fill_land_and_live_floors` fail with "a live set for the window" (seen once in 17 full
/// runs). While a test owns the state, only its own thread's `cx68_start` resets it.
#[cfg(test)]
static CX_OWNER: Mutex<Option<std::thread::ThreadId>> = Mutex::new(None);
#[cfg(test)]
pub(super) struct Owner;
#[cfg(test)]
impl Owner {
    pub(super) fn take() -> Owner { *CX_OWNER.lock().unwrap_or_else(|e| e.into_inner()) = Some(std::thread::current().id()); Owner }
}
#[cfg(test)]
impl Drop for Owner {
    fn drop(&mut self) { *CX_OWNER.lock().unwrap_or_else(|e| e.into_inner()) = None; }
}
#[cfg(test)]
fn statics_mine() -> bool { CX_OWNER.lock().unwrap_or_else(|e| e.into_inner()).is_none_or(|t| t == std::thread::current().id()) }
#[cfg(not(test))]
#[inline(always)]
fn statics_mine() -> bool { true }
/// THE SENDER: window `id`'s live set (None: CROWDEXIT not live, no set that can fail, or not a T2 / re-arm try)
#[inline]
pub fn live_set(id: u64) -> Option<Arc<CxLive>> {
    if !CX_ON.load(Ordering::Relaxed) { return None; }
    CX_SETS.lock().unwrap().as_ref().and_then(|m| m.get(&id).cloned())
}
fn sets_put(id: u64, x: Option<Arc<CxLive>>) {
    let mut g = CX_SETS.lock().unwrap();
    let m = g.get_or_insert_with(FxHashMap::default);
    match x { Some(x) => { m.insert(id, x); } None => { m.remove(&id); } }
}
fn sets_retain(keep: impl Fn(u64) -> bool) { if let Some(m) = CX_SETS.lock().unwrap().as_mut() { m.retain(|k, _| keep(*k)); } }
fn sets_clear() { *CX_SETS.lock().unwrap() = None; }
/// the sender's counts of tries that carried the CROWDEXIT guard: [tries, tries with floors, floors summed, tries with floors dropped]
static CX_N: [AtomicU64; 4] = [AtomicU64::new(0), AtomicU64::new(0), AtomicU64::new(0), AtomicU64::new(0)];
/// THE SENDER: a try that carried the guard (nf floors, `dropped` floors dropped for size)
pub fn note_try(nf: usize, dropped: usize) {
    CX_N[0].fetch_add(1, Ordering::Relaxed);
    if nf > 0 { CX_N[1].fetch_add(1, Ordering::Relaxed); CX_N[2].fetch_add(nf as u64, Ordering::Relaxed); }
    if dropped > 0 { CX_N[3].fetch_add(1, Ordering::Relaxed); }
}
fn tries_n() -> [u64; 4] { [0, 1, 2, 3].map(|i| CX_N[i].load(Ordering::Relaxed)) }
/// the try's record part (a try that carried the CROWDEXIT guard)
pub fn try_json(c: &CxLive, nf: usize, dropped: usize) -> serde_json::Value {
    let mut j = serde_json::json!({"name": NAME, "n_floors": nf, "max_viol": c.g.max_leavers, "set": c.h.n});
    if dropped > 0 { j["dropped"] = dropped.into(); }
    if nf == 0 { j["reason"] = "size".into(); }
    // dip74: floors from the book alone (no snapshot of the mint yet / at all); never with the key absent
    if c.nosnap { j["nosnap"] = true.into(); }
    j
}

// ---------------------------------------------------------------------------------------------------------------- the keys
#[derive(Debug, PartialEq)]
pub struct Ctl {
    pub mode: Kv<M3>, pub k: Kv<u8>, pub n: Kv<u8>, pub floor: Kv<f64>, pub band: Kv<(f64, f64)>, pub prog: Kv<Pk>, pub al: Kv<Option<Pk>>,
    pub errs: Vec<(&'static str, String)>, pub any: bool,
    /// dip74 "crowdexit_nosnap"
    pub nosnap: Kv<bool>,
}
type O<'a> = &'a serde_json::Map<String, serde_json::Value>;
fn kv<T>(o: O, k: &'static str, errs: &mut Vec<(&'static str, String)>, null_ok: bool, f: impl Fn(&serde_json::Value) -> Result<T, String>) -> Kv<T> {
    match o.get(k) {
        None => Kv::Absent,
        Some(x) if x.is_null() && !null_ok => Kv::Absent,
        Some(x) => match f(x) { Ok(v) => Kv::Val(v), Err(want) => { errs.push((k, format!("\"{k}\": {x} ({want})"))); Kv::Bad } },
    }
}
fn pk_of(x: &serde_json::Value) -> Result<Pk, String> {
    x.as_str().and_then(|s| bs58::decode(s.trim()).into_vec().ok()).and_then(|v| <[u8; 32]>::try_from(v).ok()).filter(|k| *k != [0u8; 32]).ok_or_else(|| "a base58 public key".to_string())
}
pub fn ctl_parse(b: &[u8]) -> std::result::Result<Ctl, String> {
    let v: serde_json::Value = serde_json::from_slice(b).map_err(|e| format!("bad JSON: {e}"))?;
    let o = v.as_object().ok_or("not an object")?;
    let mut e = Vec::new();
    let mode = kv(o, K_CX, &mut e, false, |x| x.as_str().and_then(M3::parse).ok_or_else(|| "off | log | live".to_string()));
    let k = kv(o, K_K, &mut e, false, |x| x.as_u64().filter(|n| (1..=cxr::N_MAX as u64).contains(n)).map(|n| n as u8).ok_or_else(|| format!("an integer 1..{}", cxr::N_MAX)));
    let n = kv(o, K_N, &mut e, false, |x| x.as_u64().filter(|n| (1..=cxr::N_MAX as u64).contains(n)).map(|n| n as u8).ok_or_else(|| format!("an integer 1..{}", cxr::N_MAX)));
    let floor = kv(o, K_FLOOR, &mut e, false, |x| x.as_f64().filter(|f| f.is_finite() && (0.5..=0.99).contains(f)).ok_or_else(|| "a fraction 0.5..0.99".to_string()));
    let band = kv(o, K_BAND, &mut e, false, |x| {
        let a = x.as_array().filter(|a| a.len() == 2).ok_or("[lo, hi] in % of the supply, 0 <= lo < hi <= 100")?;
        let (lo, hi) = (a[0].as_f64().unwrap_or(-1.0), a[1].as_f64().unwrap_or(-1.0));
        if lo.is_finite() && hi.is_finite() && lo >= 0.0 && lo < hi && hi <= 100.0 { Ok((lo, hi)) } else { Err("[lo, hi] in % of the supply, 0 <= lo < hi <= 100".to_string()) }
    });
    let prog = kv(o, K_PROG, &mut e, false, |x| pk_of(x).and_then(|p| if ps84_guardcfg::hot_ok(&p) { Ok(p) } else { Err(ps84_guardcfg::hot_err()) }));
    let al = kv(o, K_AL, &mut e, true, |x| if x.is_null() { Ok(None) } else { pk_of(x).map(Some) });
    let nosnap = kv(o, K_NS, &mut e, false, |x| match x.as_str() { Some("on") => Ok(true), Some("off") => Ok(false), _ => Err("on | off".to_string()) });
    let any = KEYS.iter().any(|k| o.get(*k).is_some_and(|x| !x.is_null())) || nosnap != Kv::Absent;
    Ok(Ctl { mode, k, n, floor, band, prog, al, errs: e, any, nosnap })
}

/// where live stands
#[derive(Clone, Debug, PartialEq)]
pub enum LiveSt { No, Verifying, Live, Refused(String) }

#[derive(Clone, Debug, Default)]
pub struct Cnt68 {
    pub fills: u64, pub fills_abort: u64, pub lands: u64, pub lands_abort: u64, pub no_set: u64,
    pub guard_aborts: u64, pub verifies: u64,
}

pub struct Cx68 {
    pub ctl: Option<(String, Option<std::time::SystemTime>, Instant)>,
    pub used: bool, first_done: bool, pub held: bool,
    /// the mode in force (log while live is held / verifying / refused)
    pub mode: M3, pub want_live: bool, pub live: LiveSt,
    pub p: cxr::Params, pub program: Pk, pub allowlist: Option<Pk>,
    /// window -> its sets (t_ns, set, trigger)
    pub sets: FxHashMap<u64, VecDeque<(u64, Arc<Vec<cxr::Member>>)>>,
    /// a registered try -> (its window, its set at signing)
    pub sig: FxHashMap<[u8; 64], (u64, Arc<Vec<cxr::Member>>)>,
    /// a later try's verdict at its own landing position (ata_exists / guard abort), for its land record
    pub land_v: FxHashMap<[u8; 64], serde_json::Value>,
    pub vres: Arc<Mutex<Option<std::result::Result<String, String>>>>,
    pub n: Cnt68, pub ctl_changes: u64, pub ctl_errors: u64,
    /// dip74 "crowdexit_nosnap": on; the key was ever in the file (only then it is named in the records / the state)
    pub nosnap: bool, pub ns_seen: bool,
}
impl Default for Cx68 {
    fn default() -> Cx68 {
        Cx68 { ctl: None, used: false, first_done: false, held: false, mode: M3::Off, want_live: false, live: LiveSt::No, p: cxr::Params::default(),
            program: ps84_guardcfg::program(), allowlist: None, sets: FxHashMap::default(), sig: FxHashMap::default(), land_v: FxHashMap::default(),
            vres: Arc::new(Mutex::new(None)), n: Cnt68::default(), ctl_changes: 0, ctl_errors: 0, nosnap: false, ns_seen: false }
    }
}
impl Cx68 {
    #[inline]
    pub fn on(&self) -> bool { self.mode != M3::Off }
    pub fn is_live(&self) -> bool { self.live == LiveSt::Live }
    pub fn state(&self) -> Vec<(&'static str, serde_json::Value)> {
        let mut v: Vec<(&'static str, serde_json::Value)> = vec![(K_CX, (if self.want_live && self.mode != M3::Off { "live" } else { self.mode.s() }).into()), (K_K, self.p.k.into()), (K_N, self.p.n.into()), (K_FLOOR, self.p.floor.into()),
            (K_BAND, serde_json::json!([self.p.band.0, self.p.band.1])), (K_PROG, b58(&self.program).into()), (K_AL, self.allowlist.map(|a| b58(&a)).into())];
        // dip74: named only once the key was in the file (a run without it: dip73's records)
        if self.ns_seen { v.push((K_NS, (if self.nosnap { "on" } else { "off" }).into())); }
        v
    }
    /// the guard of the live sets (holders mode, the CROWDEXIT params)
    pub fn guard(&self) -> ps43_guard::G43 {
        ps43_guard::G43 { mode: ps43_guard::Mode::Holders, program: self.program, n: self.p.n as usize, theta: self.p.floor, max_leavers: cxr::max_viol(self.p.k), min_pct: self.p.band.0,
            ab: false, allowlist: self.allowlist, max_age_ms: 600_000, curve_deep: None, floor_rearm: true }
    }
    fn live_word(&self) -> String {
        match &self.live { LiveSt::No => String::new(), LiveSt::Verifying => " (live: verifying the guard)".into(), LiveSt::Live => " LIVE ON CHAIN".into(), LiveSt::Refused(e) => format!(" (live REFUSED: {e})") }
    }
    pub fn meaning(&self) -> String {
        match self.mode {
            M3::Off => format!("{NAME} OFF: nothing"),
            m => format!("{NAME} {}{}{}: at each T2 / re-arm try's signing the top {} holders with {}%..{}% of the supply (ours and the trigger out, the dev in), floor {} x the signing bag; at landing would_abort = {} or more below -> fill / landing records get crowdexit {{...}}{} | HOLDFLOOR (rule B, small_floor) untouched",
                m.s().to_uppercase(), if self.held { " [live HELD]" } else { "" }, self.live_word(), self.p.n, self.p.band.0, self.p.band.1, self.p.floor, self.p.k,
                if self.want_live { format!(" | live: snipe-guard {} at index 2 (deadline + floors, max_viol {}) instead of Lighthouse on tries whose set can fail{}{}", b58(&self.program), cxr::max_viol(self.p.k),
                    self.allowlist.map(|a| format!(", allowlist {}", b58(&a))).unwrap_or_default(),
                    if self.nosnap { " | crowdexit_nosnap ON: a mint tracked from its create gets its floors without waiting for a snapshot (the tries before the arm's snapshot / of a window whose snapshot read failed carry the guard)" } else { "" }) } else { String::new() }),
        }
    }
}

impl PsLive {
    pub(super) fn cx68_start(&mut self) {
        if statics_mine() {
            sets_clear();
            for c in &CX_N { c.store(0, Ordering::Relaxed); }
            CX_ON.store(false, Ordering::Relaxed);
        }
        self.cx68 = Cx68 { ctl: self.cfg.ledger_ctl.clone().map(|p| (p, None, Instant::now())), ..Default::default() };
        self.cx68_ctl_check(true);
    }
    fn cx68_out(&mut self, ok: bool, j: serde_json::Value, l: String) {
        let mut r = j;
        r["ev"] = "presend_live_ledger_mode".into(); r["ok"] = ok.into(); r["dip68"] = r.get("dip68").cloned().unwrap_or(true.into()); r["t"] = arbx::feeds::clock::now_ns().into();
        self.rec(r);
        self.line(l);
    }
    pub(super) fn cx68_ctl_check(&mut self, force: bool) {
        let Some((path, mt0, at)) = self.cx68.ctl.clone() else { return };
        if force || at.elapsed() >= CTL_EVERY {
            let mt = std::fs::metadata(&path).and_then(|m| m.modified()).ok();
            if let Some(c) = self.cx68.ctl.as_mut() { c.2 = Instant::now(); }
            if force || mt != mt0 {
                if let Some(c) = self.cx68.ctl.as_mut() { c.1 = mt; }
                let got = match std::fs::read(&path) { Ok(b) => ctl_parse(&b), Err(e) if e.kind() == std::io::ErrorKind::NotFound => ctl_parse(b"{}"), Err(e) => Err(e.to_string()) };
                self.cx68_apply(got, &path);
            }
        }
    }
    /// apply the keys
    pub(super) fn cx68_apply(&mut self, got: std::result::Result<Ctl, String>, path: &str) {
        let Ok(c) = got else { return };
        let first = !self.cx68.first_done;
        self.cx68.first_done = true;
        // silent until the mode first leaves off (or a value is refused): "crowdexit": "off" alone = dip67 byte for byte
        if c.any && (matches!(c.mode, Kv::Val(M3::Log) | Kv::Val(M3::Live)) || !c.errs.is_empty()) { self.cx68.used = true; }
        if !self.cx68.used { return; }
        for (k, e) in c.errs.clone() {
            self.cx68.ctl_errors += 1;
            self.cx68_out(false, serde_json::json!({"key": k, "err": e, "path": path}), format!("  PRESEND LIVE LEDGER MODES dip68: \"{k}\" REFUSED ({e}): the old value stays"));
        }
        // dip74 "crowdexit_nosnap": named from its first appearance on (before `was`: its change is a record like any key's)
        if c.nosnap != Kv::Absent { self.cx68.ns_seen = true; }
        let ns = match c.nosnap { Kv::Absent => false, Kv::Val(b) => b, Kv::Bad => self.cx68.nosnap };
        let ns_changed = ns != self.cx68.nosnap;
        let was = self.cx68.state();
        self.cx68.nosnap = ns;
        let x = &mut self.cx68;
        fn pick<T: Clone>(v: &Kv<T>, def: T, old: T) -> T { match v { Kv::Absent => def, Kv::Val(x) => x.clone(), Kv::Bad => old } }
        let d = cxr::Params::default();
        let (k, n) = (pick(&c.k, d.k, x.p.k), pick(&c.n, d.n, x.p.n));
        let mut refuse: Vec<(&'static str, String)> = Vec::new();
        let (k, n) = if k > n { refuse.push((K_K, format!("\"{K_K}\" {k} > \"{K_N}\" {n} (k <= n)"))); (x.p.k, x.p.n) } else { (k, n) };
        let np = cxr::Params { k, n, floor: pick(&c.floor, d.floor, x.p.floor), band: pick(&c.band, d.band, x.p.band) };
        let prog = pick(&c.prog, ps84_guardcfg::program(), x.program);
        let al = pick(&c.al, None, x.allowlist);
        let key_changed = np != x.p || prog != x.program || al != x.allowlist;
        x.p = np; x.program = prog; x.allowlist = al;
        // the mode: THE HOLD as the other arms; live needs the book, no --presend-live-guard, then the guard verified
        let mut want = match c.mode { Kv::Absent => M3::Off, Kv::Val(m) => m, Kv::Bad => if x.want_live { M3::Live } else { x.mode } };
        let mut held_now = false;
        match c.mode {
            Kv::Val(M3::Live) => { if first { x.held = true; held_now = true; } if x.held { want = M3::Log; } }
            Kv::Bad => {}
            _ => x.held = false,
        }
        let no_book = want != M3::Off && self.d43.book.is_none() && !self.cfg.c43.tbal;
        if no_book { refuse.push((K_CX, "needs the true-balance book (--presend-live-tbal on, or --presend-live-cascade on): CROWDEXIT stays off".into())); want = M3::Off; }
        if want == M3::Live && self.cfg.g43.is_some() { refuse.push((K_CX, "live with --presend-live-guard set (its own holder floors): stays log".into())); want = M3::Log; }
        let x = &mut self.cx68;
        let was_live = x.want_live;
        x.want_live = want == M3::Live;
        x.mode = if want == M3::Live { M3::Log } else { want };
        if x.mode == M3::Off { x.sets.clear(); x.sig.clear(); x.land_v.clear(); }
        // live: (re)verify when it is newly wanted or a guard key changed; anything else leaves live
        if x.want_live && (!was_live || key_changed || matches!(x.live, LiveSt::No)) {
            x.live = LiveSt::Verifying;
            CX_ON.store(false, Ordering::Relaxed);
            sets_clear();
        } else if !x.want_live && x.live != LiveSt::No {
            x.live = LiveSt::No;
            CX_ON.store(false, Ordering::Relaxed);
            sets_clear();
        }
        if held_now {
            self.cx68_out(false, serde_json::json!({"key": K_CX, "err": "held", "kept": "log", "path": path}),
                format!("  PRESEND LIVE LEDGER MODES dip68: \"{K_CX}\" is HELD (present at the first read): \"live\" stays at log until the key reads something else (write \"log\", then \"live\")"));
        }
        for (k, e) in refuse {
            self.cx68.ctl_errors += 1;
            self.cx68_out(false, serde_json::json!({"key": k, "err": e, "path": path}), format!("  PRESEND LIVE LEDGER MODES dip68: \"{k}\" REFUSED ({e})"));
        }
        let now_s = self.cx68.state();
        let ch: Vec<usize> = (0..now_s.len()).filter(|i| was[*i].1 != now_s[*i].1).collect();
        if !ch.is_empty() {
            self.cx68.ctl_changes += 1;
            let obj = |s: &[(&'static str, serde_json::Value)]| serde_json::Value::Object(ch.iter().map(|i| (s[*i].0.to_string(), s[*i].1.clone())).collect());
            let what = ch.iter().map(|i| format!("{} {} -> {}", was[*i].0, was[*i].1, now_s[*i].1)).collect::<Vec<_>>().join(", ");
            let m = self.cx68.meaning();
            self.cx68_out(true, serde_json::json!({"dip68": obj(&now_s), "was": {"dip68": obj(&was)}, "path": path}), format!("  PRESEND LIVE LEDGER MODES dip68: {what} ({path}) | {m}"));
        }
        if self.cx68.live == LiveSt::Verifying { self.cx68_verify(); }
        // dip74: "crowdexit_nosnap" switched while live: the armed windows' floors follow at once
        if ns_changed && self.cx68.is_live() {
            let ids: Vec<(u64, Pk)> = self.cx68.sets.keys().filter_map(|id| self.wins.get(id).map(|w| (*id, w.mint))).collect();
            for (id, m) in ids { self.cx68_wset(id, &m); }
        }
    }

    /// GOING LIVE: the guard checked by simulation (ps43_guard::verify: fail closed). The answer is taken in the tick
    fn cx68_verify(&mut self) {
        self.cx68.n.verifies += 1;
        *self.cx68.vres.lock().unwrap() = None;
        let (rpc, key, user, g, res) = (self.rpc.clone(), self.key.clone(), self.user, self.cx68.guard(), self.cx68.vres.clone());
        match tokio::runtime::Handle::try_current() {
            Ok(h) => { h.spawn(async move {
                let r = ps43_guard::verify(&rpc, &key, user, &g).await.map(|_| format!("snipe-guard {} answers our wallet {} (simulated: deadline pass / late / 2 empty floors)", b58(&g.program), b58(&user))).map_err(|e| format!("{e:#}"));
                *res.lock().unwrap() = Some(r);
            }); }
            Err(_) => { *res.lock().unwrap() = Some(Err("no async runtime for the check".into())); }
        }
        self.line(format!("  {NAME}: going live: checking the guard {} for our wallet by simulation (nothing sent); the tries stay Lighthouse until it passes", b58(&self.cx68.program)));
    }
    /// the verification's answer (tick)
    fn cx68_verified(&mut self) {
        if self.cx68.live != LiveSt::Verifying { return; }
        let Some(r) = self.cx68.vres.lock().unwrap().take() else { return };
        self.cx68_set_verified(r);
    }
    /// (also the tests' hook) the guard check's answer
    pub(super) fn cx68_set_verified(&mut self, r: std::result::Result<String, String>) {
        let now = arbx::feeds::clock::now_ns();
        match r {
            Ok(what) => {
                self.cx68.live = LiveSt::Live;
                self.cx68.mode = M3::Live;
                CX_ON.store(true, Ordering::Relaxed);
                let ids: Vec<(u64, Pk)> = self.cx68.sets.keys().filter_map(|id| self.wins.get(id).map(|w| (*id, w.mint))).collect();
                for (id, m) in ids { self.cx68_wset(id, &m); }
                self.rec(serde_json::json!({"ev": "crowdexit_live", "ok": true, "name": NAME, "what": what, "program": b58(&self.cx68.program), "k": self.cx68.p.k, "n": self.cx68.p.n, "t": now}));
                self.line(format!("  {NAME} LIVE: {what} | T2 / re-arm tries whose set can fail carry it (deadline + up to {} floors, abort at {} below)", self.cx68.p.n, self.cx68.p.k));
            }
            Err(e) => {
                self.cx68.live = LiveSt::Refused(e.chars().take(300).collect());
                self.cx68.mode = M3::Log;
                CX_ON.store(false, Ordering::Relaxed);
                sets_clear();
                self.rec(serde_json::json!({"ev": "crowdexit_live", "ok": false, "name": NAME, "err": e, "program": b58(&self.cx68.program), "t": now}));
                self.line(format!("  {NAME} live REFUSED: the guard check failed ({e}): stays LOG; write \"log\" then \"live\" (or change crowdexit_program / crowdexit_allowlist) to check again"));
            }
        }
    }

    /// the clock: the control file, the live check's answer, forgotten windows out
    pub(super) fn cx68_tick(&mut self) {
        self.cx68_ctl_check(false);
        if !self.cx68.used { return; }
        self.cx68_verified();
        if !self.cx68.sets.is_empty() {
            let gone: Vec<u64> = self.cx68.sets.keys().copied().filter(|id| !self.wins.get(id).is_some_and(|w| w.disarmed.is_none())).collect();
            for id in &gone { self.cx68.sets.remove(id); }
            if !gone.is_empty() && self.cx68.is_live() { let wins = &self.wins; sets_retain(|id| wins.contains_key(&id)); }
        }
    }

    /// is window `id` a T2 / re-arm window (the kinds CROWDEXIT covers)
    /// dip69: never an SCH window (its tries are the plain T2 path; its record says CROWDEXIT's verdict at the would-fill instead)
    /// dip71: nor an LC window (its tries carry the leader-floor guard)
    pub(super) fn cx68_kind_ok(&self, id: u64) -> bool { !(self.pd7_w(id) || self.mh1_w(id) || self.bt_w(id) || self.wf1l_w(id) || self.pf1_w(id) || self.sch69_w(id) || self.lc71_w(id)) }

    /// A WINDOW'S SET NOW (its arm, every trade of its mint, every snapshot): the log queue; in live the sender's floors
    pub(super) fn cx68_wset(&mut self, id: u64, mint: &Pk) {
        if !self.cx68.on() || !self.cx68_kind_ok(id) { return; }
        let Some(b) = self.d43.book.as_ref() else { return };
        let trig = self.wins.get(&id).map(|w| w.whale);
        let set = cxr::select(&b.top_holders(mint, cxr::SCAN), &[self.user], trig.as_ref(), &self.cx68.p);
        let t = arbx::feeds::clock::now_ns();
        let q = self.cx68.sets.entry(id).or_default();
        if q.back().is_none_or(|x| *x.1 != set) {
            q.push_back((t, Arc::new(set.clone())));
            while q.len() > Q_MAX { q.pop_front(); }
        }
        if self.cx68.is_live() {
            // dip74 "crowdexit_nosnap" (off: a snapshot of the mint is needed, as dip73): a mint the book has tracked from its create
            // needs none (its holders and their token accounts come from the post balances since the create)
            let snap = b.snap(mint).is_some();
            let nosnap = !snap && self.cx68.nosnap && b.create_slot(mint).is_some_and(|s| s > 0);
            let live = ((snap || nosnap) && cxr::can_fail(&set, &self.cx68.p)).then(|| {
                let prog = if self.launches.get(mint).is_some_and(|l| !l.is_create_v2) { *arbx::pda::TOKEN_PROGRAM } else { *arbx::pda::TOKEN_2022 };
                let mut h = ps43_guard::HSet::default();
                // dip79: up to the set's own n ("crowdexit_n" <= 12; was MAXN = 10 with n <= 8: the same sets)
                for (w, s) in set.iter().take(ps43_guard::HCAP) {
                    let acct = b.acct_of(mint, w).unwrap_or_else(|| arbx::pda::ata(w, mint, &prog));
                    h.f[h.n as usize] = (acct, cxr::floor_tokens(*s, self.cx68.p.floor), *w);
                    h.n += 1;
                }
                h.why = ps43_guard::WHY_OK;
                h.t_snap = arbx::fast::mono_ns();
                Arc::new(CxLive { g: self.cx68.guard(), h, nosnap, ga: None })
            });
            sets_put(id, live);
        }
    }
    /// the armed windows of this tx's mints (book43, after the tx's balances) and a snapshot's mint
    pub(super) fn cx68_exec(&mut self, x: &arbx::feeds::ExecInfo) {
        if !self.cx68.on() { return; }
        let ms: Vec<(u64, Pk)> = x.trades.iter().filter_map(|e| self.armed.get(&e.mint).map(|id| (*id, e.mint))).collect();
        for (id, m) in ms { self.cx68_wset(id, &m); }
    }
    pub(super) fn cx68_mint(&mut self, mint: &Pk) {
        if !self.cx68.on() { return; }
        if let Some(&id) = self.armed.get(mint) { self.cx68_wset(id, mint); }
    }

    /// a registered try: its set at its signing (the window's set valid at its send time)
    pub(super) fn cx68_sign(&mut self, a: &Att) {
        if !self.cx68.on() { return; }
        let Some(q) = self.cx68.sets.get(&a.w) else { return };
        let s = q.iter().rev().find(|x| x.0 <= a.t_send).or(q.front()).map(|x| x.1.clone());
        if let Some(s) = s { self.cx68.sig.insert(a.sig, (a.w, s)); }
        if self.cx68.sig.len() > SIG_MAX { self.cx68.sig.clear(); }
    }
    /// a try's verdict against the book now
    fn cx68_json(&self, sig: &[u8; 64], mint: &Pk) -> Option<(serde_json::Value, bool)> {
        let (_, s) = self.cx68.sig.get(sig)?;
        let b = self.d43.book.as_ref();
        let now = |w: &Pk| b.and_then(|b| b.true_balance(mint, w)).unwrap_or(0);
        let (n, below, ab) = cxr::verdict(s, now, &self.cx68.p);
        Some((serde_json::json!({"name": NAME, "mode": if self.cx68.is_live() { "live" } else { "log" }, "n": n, "below": below, "would_abort": ab, "k": self.cx68.p.k,
            "set": cxr::set_json(s, now)}), ab))
    }
    /// a fill record (T2 / re-arm): the verdict at our buy's position
    pub(super) fn cx68_fill(&mut self, rec: &mut serde_json::Value, att: &Att, mint: &Pk) {
        if !self.cx68.on() || !self.cx68_kind_ok(att.w) { return; }
        match self.cx68_json(&att.sig, mint) {
            Some((j, ab)) => { self.cx68.n.fills += 1; if ab { self.cx68.n.fills_abort += 1; } rec["crowdexit"] = j; }
            // no set at its signing (no true-balance book / no window set yet): said, never a would_abort
            None => { self.cx68.n.no_set += 1; rec["crowdexit"] = serde_json::json!({"name": NAME, "mode": if self.cx68.is_live() { "live" } else { "log" }, "n": 0, "below": 0, "would_abort": false,
                "k": self.cx68.p.k, "set": [], "why": if self.d43.book.is_none() { "no_book" } else { "no_set" }}); }
        }
    }
    /// a later try that failed ata_exists (or, live, a try the guard aborted): its verdict at its own position, for its land record
    pub(super) fn cx68_land_note(&mut self, sig: &[u8; 64], mint: &Pk, res: &str, err: &str) {
        if !self.cx68.on() { return; }
        let guard = self.cx68.is_live() && err.contains(":custom:0x") && ps43_guard::sg_l_has(sig);
        if res != "ata_exists" && !guard { return; }
        if let Some((j, _)) = self.cx68_json(sig, mint) { self.cx68.land_v.insert(*sig, j); }
        if self.cx68.land_v.len() > SIG_MAX { self.cx68.land_v.clear(); }
    }
    pub(super) fn cx68_land(&mut self, r: &mut serde_json::Value, sig: &[u8; 64]) {
        if !self.cx68.used { return; }
        if let Some(j) = self.cx68.land_v.remove(sig) {
            self.cx68.n.lands += 1;
            if j["would_abort"] == true { self.cx68.n.lands_abort += 1; }
            // dip79: a try that carried CROWDEXIT2's set is counted there
            if r.get("guard_abort").is_some_and(|g| g["kind"] == "floors") && ps79_cx2::carried(sig).is_none() { self.cx68.n.guard_aborts += 1; }
            r["crowdexit"] = j;
        }
        self.cx68.sig.remove(sig);
    }
    pub(super) fn cx68_fs(&self) -> Option<serde_json::Value> {
        self.cx68.used.then(|| serde_json::Value::Object(self.cx68.state().into_iter().map(|(k, v)| (k.to_string(), v)).collect()))
    }
    pub(super) fn cx68_status(&self) -> String {
        let x = &self.cx68;
        if !x.used { return String::new(); }
        let n = &x.n;
        let t = tries_n();
        format!(" | {NAME} {}{}{}: k {} of top {} in {}..{}% floor {} | fills {} would_abort {} | landings {} would_abort {}{}",
            x.mode.s().to_uppercase(), if x.held { " (live HELD)" } else { "" }, x.live_word(), x.p.k, x.p.n, x.p.band.0, x.p.band.1, x.p.floor, n.fills, n.fills_abort, n.lands, n.lands_abort,
            if x.want_live || t[0] > 0 { format!(" | tries with the guard {} (floors on {}, avg {:.1}, dropped {}) guard aborts {}", t[0], t[1], t[2] as f64 / t[1].max(1) as f64, t[3], n.guard_aborts) } else { String::new() })
    }
    pub(super) fn cx68_finish(&self) -> Option<serde_json::Value> {
        let x = &self.cx68;
        if !x.used { return None; }
        let n = &x.n;
        let t = tries_n();
        Some(serde_json::json!({"name": NAME, "mode": x.mode.s(), "want_live": x.want_live, "live": match &x.live { LiveSt::No => "no".to_string(), LiveSt::Verifying => "verifying".into(), LiveSt::Live => "live".into(), LiveSt::Refused(e) => format!("refused: {e}") },
            "held": x.held, "keys": serde_json::Value::Object(x.state().into_iter().map(|(k, v)| (k.to_string(), v)).collect()),
            "fills": n.fills, "fills_would_abort": n.fills_abort, "lands": n.lands, "lands_would_abort": n.lands_abort, "no_set": n.no_set,
            "tries": t[0], "tries_with_floors": t[1], "floors_avg": t[2] as f64 / t[1].max(1) as f64, "dropped": t[3], "guard_aborts": n.guard_aborts, "verifies": n.verifies,
            "ctl_changes": x.ctl_changes, "ctl_errors": x.ctl_errors}))
    }
}

#[cfg(test)]
impl PsLive {
    /// tests: a bare main-loop window `id` on `mint` (trigger `whale`), armed
    pub(super) fn test_win(&mut self, id: u64, mint: Pk, whale: Pk) {
        self.wins.insert(id, Win { id, mint, whale, trig_slot: 0, en_slot: 0, armed_at: Instant::now(), stop_at: None, sent: 0, resolved: 0, unseen: 0, last_deadline: 0,
            disarmed: None, filled: false, checked: false, quiet: 0, qj: None, qkey: None, q_others: None, dl: None, excl: Vec::new() });
        self.armed.insert(mint, id);
    }
}
#[cfg(test)]
impl Att {
    /// tests: a bare try of window `w`
    pub(super) fn test(w: u64, mint: Pk, sig: [u8; 64]) -> Att {
        Att { sp: None, w, n: 1, mint, sig, tag: 0, path: "test".into(), client: String::new(), slot: 0, deadline: 0, lim: 0.0, min_out: 0, p_sign: 0.0, sign_pos: (0, 0, 0), t_send: 0,
            roles: Default::default(), tip: 0, wst: "dry", ob6: 0.0, grd: Grd::default(), fa: None, bd: None, x46: Default::default(), rf: None, rg: None, rv7: None }
    }
}

#[cfg(test)]
#[path = "dip68_cx_tests.rs"]
mod dip68_cx_tests;
// dip74: "crowdexit_nosnap" (absent = dip73; on: live floors without a snapshot on a mint tracked from its create)
#[cfg(test)]
#[path = "dip74_cx_tests.rs"]
mod dip74_cx_tests;
