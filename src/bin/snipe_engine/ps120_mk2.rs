// =====================================================================================================================
// dip115 MARKHOR 2 ("mk2_mode"), THE NOTES OF ITS CURVE PART: off (absent: nothing of this runs, the engine is dip114's, byte for byte) | log. The rule, its models, prices and books are src/markhor.rs (the
// study TENADAY, frozen 29 Dec). NOTHING HERE CAN SEND: this file holds no lane, no key and no socket. ONE list of picks leaves it (`ShM::give`), only while the sending part
// (ps124_mk2live.rs) asks for it; `dip115_the_one_way_out` reads the text. "live" is refused aloud without the start option. The pools part has keys of its own ("mk2_pools", "mk2p_*"), files and threads of its own: ps121_mk2p.rs.
//
// AN ARM OF ITS OWN  No score, pick or filter of SELLER, SELLER2, SELLER 3 or SWEEP comes in here and none of MARKHOR goes to them: its own thread ("mk2-core", below the main loop's priority), its own copy
//   of the feed (the executed txs over its own queue, the others' tries over a second channel of the same tap), its own coins, records, files, keys and counts, whatever the modes of the others are. The
//   main loop never waits for it: a full queue is this arm's loss alone. A panic in here ends this arm alone. What it asks of the main loop: the live gate's word on a coin's launch (ps115_launch.rs).
// THE CLOCK  Slot s-2 is over `mk2_grace_ms` after the first trade of a later slot was seen (`mk2_grace2_ms` after the first try), or when our clock stands two slots on. A pick is made of what this thread was
//   told by then; the launchers, the launch gate's word and the leaders' kinds are known earlier. A slot judged when slot s has begun is "late": noted, never counted as money.
// FAIL CLOSED  No file, a wrong sha256, other inputs, a model or records that are too old, trades or tries lost at a full queue, a hole in the feed, no try of anybody for a while, a coin not seen born, a
//   holder whose trades are not all known: no pick; said once. Behind a hole the picks count again 300 slots later.
// KEYS  mk2_mode off | log · mk2_model + _sha256 (MK2M, taught every morning) · mk2_model_age_h 36 · mk2_state + _sha256 (SL2S: the triers' records) · mk2_state_y + _sha256 (SL1S: the traders') ·
//   mk2_state_age_h 24 · mk2_state_from newest | files · mk2_save (a path prefix: its own records every mk2_save_min 30 minutes and at the end) · mk2_grace_ms 10 · mk2_grace2_ms 25 · mk2_ours [our wallets]
// RECORDS (every number of money is MODELLED and says so)  mk2_file (a file loaded, refused, written; a hole; the arm's end) · mk2_pick (part, slot, coin, holder, value, size, limit, chance; written when it is
//   made) · mk2_buy (a pick whose check opened, 26 slots later: what a buy made, normal and cautious, when all tries leave and with the tries that really leave, and in how many of the 20 landing draws it was
//   bought) · mk2_sum each 512 slots and at the end: the two books of the curve, the pools (not built), both together · mk2_status each minute · run_end and the filter state: "dip115_markhor2".
// =====================================================================================================================
use super::ps100_sl1::STx;
use super::ps111_keys::Fl;
use super::ps111_sl2::{age_err, gap_h, lead_kind, LEAD};
use super::*;
use arbx::feeds::clock::now_ns;
use arbx::feeds::TryTx;
use arbx::markhor::{Desk, Model, Money, Pick, Places, Told, BUY, KNOWN, LIMITS, SETS, SIZES6};
use arbx::seller as sl;
use arbx::seller::two::vers::Ntx;
use arbx::seller::two::{self, Two};
use arbx::seller::{Core, Named};
use arbx::seller_pre;
use std::collections::BTreeMap;

const CTL_EVERY: Duration = Duration::from_secs(10);
const STATUS_EVERY: u64 = 60_000_000_000;
const FILES_EVERY: u64 = 30_000_000_000;
const AHEAD: u32 = 150;
/// so many slots without a trade / without a try of anybody: the feed is dead
const SILENT: u32 = 25;
/// the coins look back so far: a pick counts so many slots behind a start or a hole
pub const WARM: u32 = 300;
/// no picks for so many slots behind a loss of tries (the inputs count those of the last five slots)
const BLIND: u32 = 8;
pub const DRAWS: usize = 20;
const SUM_SLOTS: u32 = 512;
/// wallets written to the save in one slot
const SAVE_STEP: usize = 12_000;
/// a pick for the sending part (ps124_mk2live.rs): `limit`, `size` SOL as the rule chose them, `e` the expected money, `u` the value, `bag` what he holds by the count of his trades, `v` the coin's SOL at the end of slot - 2; `day`: the models' last slot
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct YesM { pub mint: Pk, pub holder: Pk, pub g8: u64, pub la: u64, pub slot: u32, pub limit: f64, pub size: f64, pub e: f64, pub u: f32, pub bag: f64, pub v: f64, pub day: u32 }

// ---------------------------------------------------------------------------------------------------------------- the keys
pub const K_MODE: &str = "mk2_mode";
pub const KEYS: [&str; 14] = ["mk2_model", "mk2_model_sha256", "mk2_model_age_h", "mk2_state", "mk2_state_sha256", "mk2_state_y", "mk2_state_y_sha256", "mk2_state_age_h", "mk2_state_from", "mk2_save", "mk2_save_min", "mk2_grace_ms", "mk2_grace2_ms", "mk2_ours"];
#[derive(Clone, Debug, PartialEq)]
pub struct KeysM { pub model: Fl, pub model_age_h: f64, pub state: Fl, pub state_y: Fl, pub state_age_h: f64, /// its own save may be the start file if it is newer
    pub own_save: bool, pub save: Option<String>, pub save_min: u64, pub grace_ms: u64, pub grace2_ms: u64, pub ours: Vec<Pk>, /// the sending part's
    pub l: super::ps124_mk2live::LKeysM }
impl Default for KeysM { fn default() -> KeysM { KeysM { model: Fl::default(), model_age_h: 36.0, state: Fl::default(), state_y: Fl::default(), state_age_h: 24.0, own_save: true, save: None, save_min: 30, grace_ms: 10, grace2_ms: 25, ours: Vec::new(), l: Default::default() } } }
impl KeysM {
    pub fn state(&self) -> Vec<(&'static str, serde_json::Value)> {
        KEYS.into_iter().zip([self.model.path.clone().into(), self.model.sha.clone().into(), self.model_age_h.into(), self.state.path.clone().into(), self.state.sha.clone().into(), self.state_y.path.clone().into(), self.state_y.sha.clone().into(), self.state_age_h.into(),
            if self.own_save { "newest" } else { "files" }.into(), self.save.clone().into(), self.save_min.into(), self.grace_ms.into(), self.grace2_ms.into(), serde_json::json!(self.ours.iter().map(b58).collect::<Vec<_>>())]).chain(self.l.state()).collect()
    }
}
fn set_key(k: &mut KeysM, key: &str, x: &serde_json::Value) -> Result<(), String> {
    let i = |lo: u64, hi: u64| x.as_u64().filter(|v| (lo..=hi).contains(v)).ok_or_else(|| format!("an integer {lo}..{hi}"));
    let f = |lo: f64, hi: f64| x.as_f64().filter(|v| *v >= lo && *v <= hi).ok_or_else(|| format!("a number {lo}..{hi}"));
    let txt = || x.as_str().map(str::trim).filter(|s| !s.is_empty()).map(String::from).ok_or_else(|| "a text".to_string());
    if let Some(r) = k.l.set(key, x) { return r; }
    let sha = || txt().and_then(|s| { let s = s.to_ascii_lowercase(); if s.len() == 64 && s.bytes().all(|b| b.is_ascii_hexdigit()) { Ok(s) } else { Err("64 hex digits".into()) } });
    match key {
        "mk2_model" => k.model.path = Some(txt()?), "mk2_model_sha256" => k.model.sha = Some(sha()?), "mk2_state" => k.state.path = Some(txt()?), "mk2_state_sha256" => k.state.sha = Some(sha()?), "mk2_state_y" => k.state_y.path = Some(txt()?), "mk2_state_y_sha256" => k.state_y.sha = Some(sha()?),
        "mk2_model_age_h" => k.model_age_h = f(0.1, 240.0)?, "mk2_state_age_h" => k.state_age_h = f(0.1, 240.0)?, "mk2_state_from" => k.own_save = match x.as_str() { Some("newest") => true, Some("files") => false, _ => return Err("newest | files".into()) },
        "mk2_save" => k.save = Some(txt()?), "mk2_save_min" => k.save_min = i(1, 1_440)?, "mk2_grace_ms" => k.grace_ms = i(0, 200)?, "mk2_grace2_ms" => k.grace2_ms = i(0, 200)?,
        "mk2_ours" => { const W: &str = "a list of up to 32 base58 addresses"; k.ours = x.as_array().filter(|a| a.len() <= 32).ok_or(W)?.iter().map(|s| s.as_str().and_then(|s| bs58::decode(s.trim()).into_vec().ok()).and_then(|v| <[u8; 32]>::try_from(v).ok()).ok_or_else(|| W.to_string())).collect::<Result<_, _>>()? }
        _ => return Err("unknown mk2 key".into()),
    }
    Ok(())
}
#[derive(Debug, PartialEq)]
pub struct CtlM { /// None: refused, the mode in force stays
    pub on: Option<bool>, pub k: KeysM, pub errs: Vec<(String, String)>, pub any: bool }
/// the control file's mk2 keys (pure): absent = the default, refused = the value in force. Err: not a JSON object: nothing changes
pub fn ctl_parse(b: &[u8], cur: &KeysM) -> Result<CtlM, String> {
    let v: serde_json::Value = serde_json::from_slice(b).map_err(|e| format!("bad JSON: {e}"))?; let o = v.as_object().ok_or("not an object")?; let mut errs = Vec::new(); let word = |k: &str| o.get(k).filter(|x| !x.is_null()).map(|x| x.as_str().unwrap_or("?").to_string()); let mut live = false;
    let on = match word(K_MODE).as_deref() { None | Some("off") => Some(false), Some("log") => Some(true),
        Some("live") => if super::ps124_mk2live::opened() { live = true; Some(true) } else { errs.push((K_MODE.into(), format!("\"{K_MODE}\": {}", super::ps124_mk2live::NO_LIVE))); None } Some(_) => { live = cur.l.live; errs.push((K_MODE.into(), format!("\"{K_MODE}\": {} (off | log | live)", o[K_MODE]))); None } };
    let mut k = KeysM::default(); k.l.live = live; let was: BTreeMap<&str, serde_json::Value> = cur.state().into_iter().collect();
    for key in KEYS.into_iter().chain(super::ps124_mk2live::LKEYS) {
        let Some(x) = o.get(key).filter(|x| !x.is_null()) else { continue };
        if let Err(w) = set_key(&mut k, key, x) { errs.push((key.to_string(), format!("\"{key}\": {x} ({w})"))); if let Some(v) = was.get(key).filter(|v| !v.is_null()) { let _ = set_key(&mut k, key, v); } }
    }
    for key in o.keys() { if is_ours(key) && key != K_MODE && !KEYS.contains(&key.as_str()) && !super::ps124_mk2live::LKEYS.contains(&key.as_str()) { errs.push((key.clone(), format!("\"{key}\": unknown mk2 key"))); } }
    Ok(CtlM { on, k, errs, any: o.keys().any(|k| is_ours(k)) })
}
/// a key of the curve part (the pools' are ps121_mk2p.rs's)
fn is_ours(k: &str) -> bool { k.starts_with("mk2") && k != super::ps121_mk2p::K_POOLS && !k.starts_with(super::ps121_mk2p::PRE) }

// ---------------------------------------------------------------------------------------------------------------- the files
/// a file's sha256, read in pieces: the records are 150 MB, a second copy of them in memory is not wanted
pub(super) fn sha_file(p: &str) -> Result<String, String> {
    use sha2::Digest; use std::io::Read;
    let mut f = std::fs::File::open(p).map_err(|e| format!("{p}: {e}"))?; let (mut h, mut b) = (sha2::Sha256::new(), vec![0u8; 1 << 20]);
    loop { let n = f.read(&mut b).map_err(|e| format!("{p}: {e}"))?; if n == 0 { break; } h.update(&b[..n]); }
    Ok(h.finalize().iter().map(|x| format!("{x:02x}")).collect())
}
pub(super) fn checked(f: &Fl, key: &str) -> Result<String, String> {
    let p = f.path.clone().ok_or_else(|| format!("no \"{key}\""))?; let want = f.sha.as_ref().ok_or_else(|| format!("no \"{key}_sha256\""))?; let h = sha_file(&p)?;
    if h != *want { return Err(format!("{p}: sha256 {}.., the control file says {}..", &h[..12], &want[..12])); } Ok(p)
}
/// the last slot a records' file says in its head
pub(super) fn head_slot(p: &str) -> Option<u32> { super::ps111_sl2::head_slot(p) }
struct Want { model: Option<Fl>, model_age_h: f64, state: Option<[Fl; 2]>, save: Option<String>, own: Vec<Pk>, at: u32, age_h: f64 }
/// the counters with the wallets' records in them; `slot`, `n`: traders, triers
pub struct Start { pub core: Core, pub two: Two, pub slot: [u32; 2], pub n: [usize; 2], pub mb: usize, pub from: [(&'static str, String); 2], pub not: Vec<String> }
#[derive(Default)]
struct Got { model: Option<(Fl, Result<Box<Model>, String>)>, start: Option<Result<Box<Start>, String>>, ms: f64 }
/// THE ARM'S OWN SAVE: "<mk2_save>.json", written behind both files: traders, triers with their last slots and sha256. None: there is none
fn own_save(p: &str) -> Result<Option<[(Fl, u32); 2]>, String> {
    let l = format!("{p}.json"); let b = match std::fs::read(&l) { Ok(b) => b, Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None), Err(e) => return Err(format!("{l}: {e}")) }; let j: serde_json::Value = serde_json::from_slice(&b).map_err(|e| format!("{l}: {e}"))?;
    let g = |k: &str, e: &str| -> Result<(Fl, u32), String> { let x = &j[k]; Ok((Fl { path: Some(format!("{p}.{e}")), sha: Some(x["sha256"].as_str().ok_or(format!("{l}: no sha256 of {k}"))?.to_string()) }, x["slot"].as_u64().ok_or(format!("{l}: no slot of {k}"))? as u32)) };
    Ok(Some([g("traders", "sl1s")?, g("triers", "sl2s")?]))
}
fn load(w: Want) -> Got {
    let t0 = Instant::now();
    let model = w.model.map(|f| { let r = checked(&f, "mk2_model").and_then(|p| std::fs::read(&p).map_err(|e| e.to_string()).and_then(|b| Model::from_bytes(&b, f.sha.as_deref())).map_err(|e| format!("{p}: {e}"))).and_then(|m| age_err(w.at, m.slot, w.model_age_h, "mk2_model_age_h").map_or(Ok(Box::new(m)), Err)); (f, r) });
    let start = w.state.map(|f| {
        let mut not = Vec::new(); let own = w.save.as_ref().and_then(|p| match own_save(p) { Ok(x) => x, Err(e) => { not.push(e); None } });
        let mut get = |k: usize| -> Result<(&'static str, String), String> {
            let key = ["mk2_state_y", "mk2_state"][k];
            if let Some(o) = own.as_ref().filter(|o| f[k].path.as_ref().and_then(|p| head_slot(p)).is_none_or(|s| o[k].1 > s)) { match checked(&o[k].0, key).and_then(|p| age_err(w.at, o[k].1, w.age_h, "mk2_state_age_h").map_or(Ok(p), Err)) { Ok(p) => return Ok(("own save", p)), Err(e) => not.push(e) } }
            checked(&f[k], key).map(|p| ("control file", p))
        };
        let (y, z) = (get(0)?, get(1)?); let age = |s: u32| age_err(w.at, s, w.age_h, "mk2_state_age_h").map_or(Ok(()), Err);
        // (the smaller file first: its bytes are gone again before the larger table is made)
        let (t, s2, _) = two::pre::load(&z.1, 1 << 17)?; age(s2)?; let (r, h) = seller_pre::load(&y.1, 1 << 17)?; age(h.slot)?;
        let (n, mb) = ([r.len(), t.len()], (r.bytes() + t.bytes()) >> 20); let mut core = Core::new(None, r, &w.own, true); core.keep_x = Some(Vec::new());
        Ok(Box::new(Start { core, two: Two::new(t, &w.own), slot: [h.slot, s2], n, mb, from: [y, z], not }))
    });
    Got { model, start, ms: t0.elapsed().as_secs_f64() * 1e3 }
}
/// THE RECORDS' FILE, WRITTEN A PIECE A SLOT: the traders' table is 150 MB: no second copy of it in memory, no slot that waits for it. A wallet stands as it was when its piece was written, within a minute of the
/// file's slot; the records are each for himself, so nothing is counted twice or left out by it. The triers' table (30 MB) is copied at the start of the file
struct Saver { p: String, t: u32, f: std::io::BufWriter<std::fs::File>, x: xxhash_rust::xxh3::Xxh3, h: sha2::Sha256, has: Vec<bool>, at: u32, n: usize, two: two::Wts, t0: Instant }
impl Saver {
    fn new(p: String, t: u32, w: &sl::Wallets, two: two::Wts) -> std::io::Result<Saver> {
        use sha2::Digest;
        let has: Vec<bool> = w.iter().map(|x| !x.1.is_empty()).collect(); let n = has.iter().filter(|x| **x).count(); let head = serde_json::to_vec(&serde_json::json!({"slot": t, "made_t": now_ns() / 1_000_000_000, "n": n, "fields": seller_pre::FIELDS, "by": "markhor2"}))?;
        let f = std::io::BufWriter::with_capacity(1 << 20, std::fs::File::create(format!("{p}.sl1s.tmp"))?); let mut s = Saver { p, t, f, x: xxhash_rust::xxh3::Xxh3::new(), h: sha2::Sha256::new(), has, at: 1, n, two, t0: Instant::now() };
        let mut b = seller_pre::MAGIC.to_vec(); b.extend((head.len() as u32).to_le_bytes()); b.extend(head); s.put(&b)?; s.x.update(&b); Ok(s)
    }
    fn put(&mut self, b: &[u8]) -> std::io::Result<()> { use sha2::Digest; use std::io::Write; self.h.update(b); self.f.write_all(b) }
    /// the next piece; true: all of them are written
    fn step(&mut self, w: &sl::Wallets, k: usize) -> std::io::Result<bool> {
        let to = (self.at as usize + k).min(self.has.len() + 1); let mut b = Vec::with_capacity((to - self.at as usize) * 96);
        for g in self.at as usize..to { if self.has[g - 1] { b.extend(w.key(g as u32).to_le_bytes()); for v in w.get(g as u32).to_arr() { b.extend(v.to_le_bytes()); } } }
        self.x.update(&b); self.put(&b)?; self.at = to as u32; Ok(to == self.has.len() + 1)
    }
    /// the check sum, the disk, the triers, the list last (by a thread of its own)
    fn end(mut self, out: &crossbeam_channel::Sender<Out>) {
        use sha2::Digest;
        let r = (|| -> Result<(usize, usize), String> {
            let e = |e: std::io::Error| e.to_string(); let d = self.x.digest().to_le_bytes(); self.put(&d).map_err(e)?; use std::io::Write; self.f.flush().map_err(e)?; self.f.get_ref().sync_all().map_err(e)?;
            let (p, t) = (&self.p, self.t); std::fs::rename(format!("{p}.sl1s.tmp"), format!("{p}.sl1s")).map_err(e)?; let (m, _) = two::pre::save(&format!("{p}.sl2s"), &self.two, t, now_ns() / 1_000_000_000, serde_json::json!({"by": "markhor2"})).map_err(e)?;
            let y: String = self.h.clone().finalize().iter().map(|x| format!("{x:02x}")).collect(); let z = sha_file(&format!("{p}.sl2s"))?; let q = format!("{p}.json.tmp");
            std::fs::write(&q, serde_json::json!({"traders": {"slot": t, "sha256": y}, "triers": {"slot": t, "sha256": z}, "t": now_ns() / 1_000_000_000}).to_string()).and_then(|_| std::fs::rename(&q, format!("{p}.json"))).map_err(e)?; Ok((self.n, m))
        })();
        let _ = out.send(Out::Rec(serde_json::json!({"ev": "mk2_file", "what": "saved", "ok": r.is_ok(), "path": self.p, "slot": self.t, "traders": r.as_ref().ok().map(|x| x.0), "triers": r.as_ref().ok().map(|x| x.1), "err": r.err(), "ms": (self.t0.elapsed().as_secs_f64() * 1e3).round(), "t": now_ns()})));
    }
}

// ---------------------------------------------------------------------------------------------------------------- the thread
/// what the main loop and the thread share
#[derive(Default)]
pub struct ShM { pub tap_drop: AtomicU64, pub closed: AtomicU64, pub warm: AtomicU64, pub ready: AtomicBool, pub dead: AtomicBool, /// what the live gate says of the picked coins' launches
    pub launch: super::ps115_launch::Ask, /// the sending part wants the slot's picks (set and cleared by it alone); they wait here: (slot, best first, when the slot before it began)
    pub want: AtomicBool, pub offers: Mutex<Vec<(u32, Vec<YesM>, u64)>>, pub n_offers: std::sync::atomic::AtomicUsize }
impl ShM {
    /// THE ONE WAY OUT: a slot's picks, most expected money first, to the sending part, while it asks. Never waits long: the main loop holds the lock for a swap
    fn give(&self, slot: u32, v: Vec<YesM>, t_slot: u64) {
        if v.is_empty() || !self.want.load(Ordering::Acquire) { return; }
        let mut g = self.offers.lock().unwrap_or_else(|e| e.into_inner()); g.retain(|x| x.0 >= slot); g.push((slot, v, t_slot)); self.n_offers.store(g.len(), Ordering::Release);
    }
}
#[derive(Clone, Debug, Default)]
pub struct CntM { pub tx: u64, pub trades: u64, pub creates: u64, pub bad_slot: u64, pub forced: u64, pub holes: u64, pub saves: u64, pub save_errs: u64, pub closed: u64, pub closed_late: u64, pub swaps: u64, pub refused: u64, pub tries: u64, pub tries_twice: u64, pub tries_other: u64, pub tries_many: u64, pub tries_late: u64,
    pub blind: u64, pub cold: u64, pub launch_open: u64, pub buys: u64 }
fn r9(x: f64) -> f64 { (x * 1e9).round() / 1e9 }
fn r4(x: f64) -> f64 { (x * 1e4).round() / 1e4 }
fn r7(x: f32) -> f64 { (x as f64 * 1e7).round() / 1e7 }
/// THE KERNEL (its tests drive it without a thread)
pub struct KerM {
    pub s: Option<Box<Start>>, pub m: Option<(Box<Model>, Fl)>, pub d: Desk, pub k: KeysM, user: Pk, out: crossbeam_channel::Sender<Out>, pub sh: Arc<ShM>, /// true: files are read where they are asked for (the tests)
    pub inline: bool, job: Option<crossbeam_channel::Receiver<Got>>, asked_at: u64, errs: BTreeMap<&'static str, String>, not_taken: bool, start_at: u32,
    seen: u32, t_seen: BTreeMap<u32, u64>, t_seen2: BTreeMap<u32, u64>, pub closed: u32, pub clock: u32, drops: u64, drops2: u64, /// no picks up to this slot: tries are missing
    blind: u32, last_try: u32, said_silent: bool, born: FxHashMap<u64, (u32, u64)>, txs: Vec<(u32, FxHashSet<u32>)>, ours: FxHashSet<u64>, ntx: Ntx, saver: Option<Saver>, last_save: u64,
    pub n: CntM, us_tx: Ring, us_try: Ring, us_slot: Ring, us_max: f32, lag: Ring, last_status: u64, sum_at: u32, named: Vec<Named>, told: Vec<Told>,
    #[cfg(test)]
    pub panic_at: u32,
}
impl KerM {
    pub fn new(k: KeysM, user: Pk, out: crossbeam_channel::Sender<Out>, sh: Arc<ShM>) -> KerM {
        let ours: Vec<Pk> = Self::own(&k, user);
        KerM { s: None, m: None, d: Desk::new(DRAWS), k, user, out, sh, inline: false, job: None, asked_at: 0, errs: BTreeMap::new(), not_taken: false, start_at: 0, seen: 0, t_seen: BTreeMap::new(), t_seen2: BTreeMap::new(), closed: 0, clock: 0, drops: 0, drops2: arbx::feeds::TRY_TAP2_DROPPED.load(Ordering::Relaxed), blind: 0, last_try: 0, said_silent: false,
            born: FxHashMap::default(), txs: vec![(0, FxHashSet::default()); 64], ours: ours.iter().map(sl::id8).collect(), ntx: Ntx::default(), saver: None, last_save: 0, n: CntM::default(), us_tx: Ring::default(), us_try: Ring::default(), us_slot: Ring::default(), us_max: 0.0, lag: Ring::default(), last_status: 0, sum_at: 0, named: Vec::new(), told: Vec::new(),
            #[cfg(test)]
            panic_at: 0 }
    }
    fn own(k: &KeysM, user: Pk) -> Vec<Pk> { arbx::seller_tape::OWN.iter().map(|w| arbx::tx::pk(w)).chain([user]).chain(k.ours.iter().copied()).collect() }
    fn rec(&self, mut v: serde_json::Value, now: u64) { v["t"] = now.into(); let _ = self.out.send(Out::Rec(v)); }
    fn line(&self, l: String) { let _ = self.out.send(Out::Line(l)); }
    fn at(&self) -> u32 { self.clock.max(self.seen) }
    pub fn ready(&self) -> bool { self.s.is_some() && self.m.is_some() }
    pub fn set(&mut self, k: KeysM) {
        if (&k.model, k.model_age_h) != (&self.k.model, self.k.model_age_h) || (self.s.is_none() && (&k.state, &k.state_y, k.state_age_h) != (&self.k.state, &self.k.state_y, self.k.state_age_h)) { self.asked_at = 0; }
        else if self.s.is_some() && (&k.state, &k.state_y) != (&self.k.state, &self.k.state_y) { self.line("  MK2: the start files changed: they count from the next start of the arm".into()); }
        if k.ours != self.k.ours { self.line("  MK2: mk2_ours changed: it counts from the next start of the arm".into()); }
        self.k = k;
    }
    /// what is missing or was changed is asked for; what came is taken over (between two slots)
    fn files(&mut self, now: u64) {
        if let Some(r) = self.job.as_ref() { match r.try_recv() { Ok(g) => { self.job = None; self.take(g, now); } Err(crossbeam_channel::TryRecvError::Empty) => return, Err(_) => { self.job = None; self.say("loader", None, "its thread died".into(), now); } } }
        if self.at() == 0 || (self.asked_at != 0 && now < self.asked_at + FILES_EVERY) { return; }
        let m = self.m.as_ref().map(|x| &x.1) != Some(&self.k.model);
        if !m && std::mem::take(&mut self.not_taken) {
            self.errs.remove("model"); let (name, sha) = { let x = &self.m.as_ref().unwrap().0; (x.name.clone(), x.sha256.clone()) };
            self.line(format!("  MK2 model {name} ({}..) is in force again: it never left, the one asked for after it was not taken", &sha[..8])); self.rec(serde_json::json!({"ev": "mk2_file", "what": "model", "ok": true, "again": true, "name": name, "sha256": sha}), now);
        }
        if !m && self.s.is_some() { return; }
        self.asked_at = now.max(1);
        let w = Want { model: m.then(|| self.k.model.clone()), model_age_h: self.k.model_age_h, state: self.s.is_none().then(|| [self.k.state_y.clone(), self.k.state.clone()]), save: self.k.save.clone().filter(|_| self.k.own_save), own: Self::own(&self.k, self.user), at: self.at(), age_h: self.k.state_age_h };
        if self.inline { let g = load(w); self.take(g, now); return; }
        let (tx, rx) = crossbeam_channel::bounded(1);
        match std::thread::Builder::new().name("mk2-load".into()).spawn(move || { arbx::runtime::nice_this_thread(super::ps100_sl1::CORE_NICE); let _ = tx.send(load(w)); }) { Ok(_) => self.job = Some(rx), Err(e) => self.say("loader", None, format!("no thread: {e}"), now) }
    }
    fn say(&mut self, what: &'static str, f: Option<&Fl>, e: String, now: u64) {
        if self.errs.get(what) == Some(&e) { return; }
        self.n.refused += 1; self.rec(serde_json::json!({"ev": "mk2_file", "what": what, "ok": false, "path": f.and_then(|f| f.path.clone()), "sha256": f.and_then(|f| f.sha.clone()), "err": e}), now);
        self.line(format!("  MK2 {what} NOT loaded ({e}): {}", if what == "model" && self.m.is_some() { "the old one stays" } else { "no pick until it is there" })); self.errs.insert(what, e);
    }
    fn take(&mut self, g: Got, now: u64) {
        let ms = r4(g.ms);
        if let Some((f, r)) = g.model { match r {
            Err(e) => { self.not_taken = self.m.is_some(); self.say("model", Some(&f), e, now) }
            Ok(m) => {
                let old = self.m.as_ref().map(|m| (m.0.sha256.clone(), m.0.slot));
                self.rec(serde_json::json!({"ev": "mk2_file", "what": "model", "ok": true, "name": m.name, "sha256": m.sha256, "was": old.as_ref().map(|o| &o.0), "path": f.path, "ms": ms, "trees": m.trees(), "slot": m.slot, "tapes": m.head["tapes"], "upto": m.head["upto"], "gate": m.head["gate_sha256"], "rule": m.head["rule"], "places": Places::embedded().sha256}), now);
                self.line(format!("  MK2 model {} -> {} ({}..), in force from the end of slot {} on", old.as_ref().map_or("none".into(), |o| format!("{}..", &o.0[..8])), m.name, &m.sha256[..8], self.closed + 1));
                // (another day's models: the study's caps on a holder and a launcher begin with each day)
                if old.as_ref().is_some_and(|o| o.1 != m.slot) { self.d.b.new_day(); }
                self.n.swaps += old.is_some() as u64; self.errs.remove("model"); self.not_taken = false; self.m = Some((m, f));
            }
        } }
        match g.start {
            Some(Err(e)) => { let f = self.k.state_y.clone(); self.say("state", Some(&f), e, now) }
            Some(Ok(s)) => {
                let g = s.slot.map(|x| gap_h(self.at(), x)); self.start_at = self.at();
                for e in &s.not { self.rec(serde_json::json!({"ev": "mk2_file", "what": "own save", "ok": false, "err": e}), now); self.line(format!("  MK2 its own save is NOT taken as a start file ({e}): the control file's")); }
                self.rec(serde_json::json!({"ev": "mk2_file", "what": "start", "ok": true, "from": [s.from[0].0, s.from[1].0], "state_y": s.from[0].1, "state": s.from[1].1, "wallets": s.n[0], "triers": s.n[1], "mb": s.mb, "slot_y": s.slot[0], "slot": s.slot[1], "gap_h_y": g[0], "gap_h": g[1], "ms": ms}), now);
                self.line(format!("  MK2 start files loaded: {} traders up to slot {} ({:.1} h ago, {}), {} triers up to slot {} ({:.1} h ago, {}), {} MB in {ms:.0} ms", s.n[0], s.slot[0], g[0], s.from[0].0, s.n[1], s.slot[1], g[1], s.from[1].0, s.mb));
                if g[0].max(g[1]) > super::ps111_sl2::START_OLD_H { self.line(format!("  MK2 WARNING: THE START FILES ARE {:.1} h OLD: what the wallets did since then is missing in their records", g[0].max(g[1]))); }
                self.errs.remove("state"); self.s = Some(s); self.warm_from(0);
            }
            None => {}
        }
        self.sh.ready.store(self.ready(), Ordering::Release);
    }
    fn warm_from(&mut self, slot: u32) { let s = if self.s.is_some() { self.closed.max(self.at()).max(slot) as u64 + WARM as u64 } else { 0 }; self.sh.warm.store(s, Ordering::Release); self.sh.ready.store(self.ready(), Ordering::Release); }
    /// something is missing in what this thread saw: the coins and what is open are forgotten, the wallets' records and the money made stay
    fn hole(&mut self, why: &'static str, slot: u32, now: u64) {
        self.n.holes += 1; if let Some(s) = self.s.as_mut() { s.core.forget(); s.two.forget(); } self.d.forget(); self.warm_from(slot);
        self.rec(serde_json::json!({"ev": "mk2_file", "what": "hole", "ok": false, "why": why, "slot": self.seen, "no_pick_before": self.sh.warm.load(Ordering::Relaxed)}), now); self.line(format!("  MK2: {why} at slot {}: its coins are forgotten, no pick for {WARM} slots", self.seen));
    }
    /// one executed tx of the main loop's tap
    pub fn tx(&mut self, x: &STx, now: u64) {
        let t0 = Instant::now(); self.n.tx += 1;
        if self.clock > 0 && x.slot > self.clock + AHEAD { self.n.bad_slot += 1; return; }
        let d = self.sh.tap_drop.load(Ordering::Relaxed); if d != self.drops { self.drops = d; self.hole("txs dropped at a full queue", x.slot, now); }
        if self.seen != 0 && x.slot > self.seen + SILENT { self.hole("no trade for a while", x.slot, now); }
        if x.slot > self.seen { self.seen = x.slot; self.t_seen.insert(x.slot, now); if self.closed == 0 { self.closed = x.slot - 1; self.warm_from(0); } }
        for (m, u, mh) in &x.cr { self.n.creates += 1; self.born.insert(sl::id8(m), (x.slot, sl::id8(u))); if let Some(s) = self.s.as_mut() { s.core.create(m, x.slot, u, *mh); } }
        self.ntx.seen(x.slot, x.idx);
        if let Some(s) = self.s.as_mut() { let n = &mut self.n.trades; sl::rows_of(x.slot, x.idx, x.fee, x.tr.iter().map(|t| t.0), &mut |r| { *n += 1; s.core.trade(&r); }); }
        self.us_tx.add(t0.elapsed().as_nanos() as f32 / 1e3);
    }
    /// one try of anybody, from the feed threads' tap (several streams carry the same one)
    pub fn try_(&mut self, x: &TryTx, now: u64) {
        let t0 = Instant::now(); let s = x.slot as u32; if self.clock > 0 && s > self.clock + AHEAD { self.n.bad_slot += 1; return; }
        if self.t_seen2.last_key_value().is_none_or(|l| s > *l.0) { self.t_seen2.insert(s, now); while self.t_seen2.len() > 64 { self.t_seen2.pop_first(); } }
        self.last_try = self.last_try.max(s); let k = s as usize % self.txs.len();
        if self.txs[k].0 != s { if self.txs[k].0 > s { return; } self.txs[k].0 = s; self.txs[k].1.clear(); } if !self.txs[k].1.insert(x.idx as u32) { self.n.tries_twice += 1; return; }
        match two::coins_of(&x.keys, |m| self.born.contains_key(&m)) { Some((_, 0)) => self.n.tries_other += 1, None => self.n.tries_many += 1,
            Some((c, n)) => { self.n.tries += 1; self.n.tries_late += (self.closed != 0 && s <= self.closed) as u64; if let Some(b) = self.s.as_mut().filter(|_| !self.ours.contains(&x.payer)) { for m in &c[..n] { b.two.try_(s, *m, x.payer); } } } }
        self.us_try.add(t0.elapsed().as_nanos() as f32 / 1e3);
    }
    pub fn tick(&mut self, now: u64, clock: u64) {
        let c = clock.min(u32::MAX as u64) as u32; if c > self.clock { self.clock = c; }
        if self.closed != 0 { loop {
            let t = self.closed + 1; let first = |m: &BTreeMap<u32, u64>, g: u64| m.range(t + 1..).next().is_some_and(|x| now >= *x.1 + g * 1_000_000);
            if !(first(&self.t_seen, self.k.grace_ms) || first(&self.t_seen2, self.k.grace2_ms)) { if self.clock >= t + 2 { self.n.forced += 1; } else { break; } }
            self.close(t, now);
        } }
        self.files(now); if now > self.last_status + STATUS_EVERY { if self.last_status != 0 { self.status(now); } self.last_status = now; }
    }
    fn close(&mut self, t: u32, now: u64) {
        #[cfg(test)]
        if self.panic_at == t { panic!("asked for by a test"); }
        // when slot t + 1 began, as far as this thread saw
        let t_slot = self.t_seen.range(t + 1..).next().into_iter().chain(self.t_seen2.range(t + 1..).next()).filter(|x| *x.0 == t + 1).map(|x| *x.1).min().unwrap_or(now);
        self.closed = t; self.n.closed += 1; if let Some(x) = self.t_seen.range(t + 1..).next().into_iter().chain(self.t_seen2.range(t + 1..).next()).map(|x| *x.1).min() { self.lag.add(now.saturating_sub(x) as f32 / 1e6); }
        for m in [&mut self.t_seen, &mut self.t_seen2] { while m.first_key_value().is_some_and(|x| *x.0 <= t) { m.pop_first(); } }
        let late = self.clock >= t + 2; self.n.closed_late += late as u64; let t0 = Instant::now();
        let Some(s) = self.s.as_mut() else { return };
        self.named.clear(); if let Some(x) = s.core.keep_x.as_mut() { x.clear(); } s.core.close(t, &mut self.named); s.two.close(t, &s.core);
        for q in [t.saturating_sub(4), t.saturating_sub(12)] { if self.ntx.top(q) > 0 && !self.ntx.exact(q) { if let Some(x) = arbx::feeds::poh_index().slot_total(q as u64).filter(|x| x.valid && x.txs >= self.ntx.top(q) as u64 && x.txs < 4 * self.ntx.top(q) as u64 + 2_000) { self.ntx.count(q, x.txs as u32); } } }
        // tries that were lost, or none at all for a while: the inputs that count them are wrong
        let d2 = arbx::feeds::TRY_TAP2_DROPPED.load(Ordering::Relaxed); if d2 != self.drops2 { let n = d2.wrapping_sub(self.drops2); self.drops2 = d2; if self.blind <= t { self.rec(serde_json::json!({"ev": "mk2_file", "what": "tries lost", "ok": false, "why": "others' tries dropped at a full queue", "n": n, "slot": t}), now); self.line(format!("  MK2: {n} of the others' tries were lost at a full queue: no pick for {BLIND} slots")); } self.blind = t + BLIND; }
        let silent = t > self.last_try + SILENT; if silent && !self.said_silent { self.rec(serde_json::json!({"ev": "mk2_file", "what": "no tries", "ok": false, "why": "no try of anybody is told", "since": self.last_try, "slot": t}), now); self.line("  MK2: no try of anybody comes in: no pick until they do".into()); } self.said_silent = silent;
        let warm = t as u64 >= self.sh.warm.load(Ordering::Relaxed); let mut v: Vec<Pick> = Vec::new();
        if let Some((m, _)) = self.m.as_ref() {
            if !warm { self.n.cold += 1; } else if silent || t < self.blind { self.n.blind += 1; }
            else { let s = self.s.as_ref().unwrap(); let born = &self.born; v = self.d.picks(m, &s.core, &s.two, &self.named, s.core.keep_x.as_ref().unwrap(), lead_kind(t as u64 + 2), late, &|m| born.get(&m).map_or(m, |b| b.1), &mut |_, _, _, _, _| {}); }
        }
        let us = t0.elapsed().as_nanos() as f32 / 1e3; self.us_slot.add(us); self.us_max = self.us_max.max(us);
        // ---- the picks are made: the records, then the money of those whose slot is long over
        if !late { let day = self.m.as_ref().map_or(0, |m| m.0.slot); self.sh.give(t + 2, v.iter().map(|p| YesM { mint: p.mint, holder: p.holder, g8: p.g8, la: p.la, slot: t + 2, limit: LIMITS[p.c.lim as usize], size: SIZES6[p.c.size as usize], e: p.c.e, u: p.c.u, bag: p.bag, v: p.v, day }).collect(), t_slot); }
        for (i, p) in v.iter().enumerate() { self.rec(self.pick_json(p, i, v.len()), now); }
        if !v.is_empty() { self.sh.launch.ask(t + 2, v.iter().map(|p| p.mint)); } self.d.put(v);
        let (s, sh, ntx, open) = (self.s.as_ref().unwrap(), &self.sh, &mut self.ntx, &mut self.n.launch_open); let mut told = std::mem::take(&mut self.told); let op = std::cell::Cell::new(0u64);
        let buys = self.d.done(t, &s.core, Places::embedded(), &mut |s| ntx.txs(s), &|p| { let a = sh.launch.get(&p.mint, p.s); if a.is_none() { op.set(op.get() + 1); } a.flatten() }, &mut told); *open += op.get();
        for (i, w) in told.iter().enumerate().filter(|w| !w.1.p.st.is_empty()) { self.n.buys += 1; let n = [0, 1].map(|s| buys[s].iter().filter(|b| b.at == i).count()); self.rec(Self::buy_json(w, n), now); } self.told = told;
        if t % 64 == 0 { self.sh.launch.upto(t); } if t % 8192 == 0 { self.born.retain(|_, s| s.0 + 1_200_000 > t); }
        if self.sum_at == 0 { self.sum_at = t; } else if t >= self.sum_at + SUM_SLOTS { self.sum_at = t; if self.d.b.slots > 0 { self.rec(self.sum_json(), now); } }
        self.sh.closed.store(t as u64, Ordering::Release);
        // the save goes a piece a slot, behind the slot's work
        if let Some(mut z) = self.saver.take() { match z.step(&self.s.as_ref().unwrap().core.w, SAVE_STEP) { Ok(false) => self.saver = Some(z), Ok(true) => self.save_end(z), Err(e) => self.save_err(e.to_string(), now) } }
        else if self.last_save == 0 { self.last_save = now; } else if now > self.last_save + self.k.save_min * 60_000_000_000 { if let Some(p) = self.k.save.clone() { self.last_save = now; self.n.saves += 1; let s = self.s.as_ref().unwrap(); match Saver::new(p, t, &s.core.w, s.two.w.clone()) { Ok(z) => self.saver = Some(z), Err(e) => self.save_err(e.to_string(), now) } } }
    }
    fn save_err(&mut self, e: String, now: u64) { self.n.save_errs += 1; self.rec(serde_json::json!({"ev": "mk2_file", "what": "saved", "ok": false, "path": self.k.save, "err": e}), now); }
    fn save_end(&mut self, z: Saver) { let out = self.out.clone(); if self.inline { z.end(&out); } else if std::thread::Builder::new().name("mk2-save".into()).spawn(move || { arbx::runtime::nice_this_thread(super::ps100_sl1::CORE_NICE); z.end(&out) }).is_err() { self.n.save_errs += 1; } }
    fn pick_json(&self, p: &Pick, i: usize, of: usize) -> serde_json::Value {
        serde_json::json!({"ev": "mk2_pick", "part": "curve", "label": "MODELLED", "slot": p.s, "mint": b58(&p.mint), "holder": b58(&p.holder), "nth": i, "of": of, "value": r7(p.c.u), "expected": r9(p.c.e), "chance": r7(p.c.p), "size": SIZES6[p.c.size as usize], "limit": LIMITS[p.c.lim as usize], "normal": r7(p.c.q[0]), "cautious": r7(p.c.q[1]), "lead": LEAD[p.lead.min(3) as usize],
            "rank": p.f.rank, "age": p.f.age, "drop": r7(p.f.xd), "vsol": p.v, "bag": p.bag, "gate": [r7(p.say.gate.0), r7(p.say.gate.1)], "p": p.say.p.map(r7), "v": p.say.v.map(r7), "sd": p.say.sd.map(r7), "late": p.late, "clock": self.clock, "model": self.m.as_ref().map(|m| m.0.sha256[..8].to_string())})
    }
    fn buy_json(w: &Told, n: [usize; 2]) -> serde_json::Value {
        let p = &w.pick; let m = |s: usize| { let x = w.p.mean(s); serde_json::json!({"part_that_buys": r4(x[0]), "normal": r9(x[1]), "cautious": r9(x[2]), "bought_in_draws": n[s]}) };
        serde_json::json!({"ev": "mk2_buy", "part": "curve", "label": "MODELLED", "slot": p.s, "mint": b58(&p.mint), "holder": b58(&p.holder), "value": r7(p.c.u), "size": SIZES6[p.c.size as usize], "limit": LIMITS[p.c.lim as usize], "sold_before": if w.p.f1 < 0.0 { serde_json::Value::Null } else { r4(w.p.f1).into() }, "all_tries_leave": m(0), "tries_that_really_leave": m(1), "draws": DRAWS})
    }
    fn sum_json(&self) -> serde_json::Value {
        let f = |x: &Money| serde_json::json!({"known": x.known, "tried": r4(x.tried), "buys": r4(x.fills), "won": r4(x.won), "sol_bought": r4(x.sol), "fees": r9(x.fees), "normal": r9(x.plain), "cautious": r9(x.cautious), "without_5_best_coins": [r9(x.n5), r9(x.c5)], "cautious_of_the_draws": [r4(x.low), r4(x.high)]});
        let part = || { let mut j = serde_json::json!({}); for (s, n) in ["all_tries_leave", "tries_that_really_leave"].iter().enumerate() { j[*n] = serde_json::json!({"worst": f(&self.d.b.money(s)), "at": (0..KNOWN.len()).map(|k| f(&self.d.b.money_at(s, k))).collect::<Vec<_>>()}); } j }; let c = part();
        serde_json::json!({"ev": "mk2_sum", "label": "MODELLED", "slot": self.closed, "sets": SETS, "curve": c, "pools": "counted apart (mk2_pools)", "both": c, "slots": self.d.b.slots, "offers": self.d.b.offers, "draws": DRAWS})
    }
    pub fn json(&self) -> serde_json::Value {
        let pc = |r: &Ring| { let p = r.pct(); serde_json::json!([p.0, p.1]) }; let (n, o, c) = (&self.n, Ordering::Relaxed, &self.d.n);
        let mut j = serde_json::json!({"slot": self.closed, "clock": self.clock, "seen": self.seen, "ready": self.ready(), "warm_from": self.sh.warm.load(o), "err": self.errs, "model": self.m.as_ref().map(|m| (&m.0.name, &m.0.sha256[..12], m.0.slot)), "swaps": n.swaps, "refused": n.refused, "tx": n.tx, "trades": n.trades, "creates": n.creates, "closed": n.closed, "closed_late": n.closed_late, "forced": n.forced, "holes": n.holes, "bad_slot": n.bad_slot, "tap_drop": self.sh.tap_drop.load(o),
            "tries": {"counted": n.tries, "twice": n.tries_twice, "other": n.tries_other, "many": n.tries_many, "late": n.tries_late, "dropped": arbx::feeds::TRY_TAP2_DROPPED.load(o)}, "no_pick_slots": {"cold": n.cold, "tries_missing": n.blind},
            "picks": {"holders": c.rows, "gate": c.gate, "looked_at": c.look, "picks": c.picks, "same_coin": c.coin_twice, "not_all_known": c.broken, "no_bag": c.no_bag, "refused_launch": c.refused, "launch_open": n.launch_open, "late": c.late, "lost": c.lost, "priced": c.priced, "opened": n.buys, "waiting": self.d.waiting()},
            "us": {"tx": pc(&self.us_tx), "try": pc(&self.us_try), "slot": pc(&self.us_slot), "slot_max": self.us_max}, "ms_after_slot": pc(&self.lag), "saves": n.saves, "save_errs": n.save_errs});
        if let Some(s) = &self.s { j["records"] = serde_json::json!({"traders": s.core.w.len(), "triers": s.two.w.len(), "mb": (s.core.w.bytes() + s.two.w.bytes()) >> 20, "slot_y": s.slot[0], "slot": s.slot[1], "start_age_h": gap_h(self.start_at, s.slot[0].min(s.slot[1])), "coins": s.core.live_coins(), "in_memory": s.core.mem_coins(), "unborn": s.core.n.unborn, "late_trades": s.core.n.late, "breaks": s.core.n.breaks, "tries_late": s.two.n.late, "tries_too_late": s.two.n.too_late}); }
        j["money"] = self.sum_json(); j
    }
    fn status(&mut self, now: u64) {
        let mut j = self.json(); j["ev"] = "mk2_status".into(); j["mode"] = "log".into(); let (a, b, n, c, warm) = (self.d.b.money(0), self.d.b.money(1), &self.n, &self.d.n, self.sh.warm.load(Ordering::Relaxed));
        self.line(format!("MK2 status: MARKHOR 2, THE NOTES | {} | slot {} | picks {} of {} holders behind the gate | MODELLED curve, all tries leave: {:.1} buys {:+.3} / {:+.3} ◎ (normal / cautious), without the 5 best coins {:+.3} / {:+.3}; with the tries that really leave: {:.1} buys {:+.3} / {:+.3} ◎ | dropped {} + {} holes {} late {} | slot {:.0} / {:.0} us, {:.0} ms after its end",
            if !self.ready() { format!("NOT READY: {}", self.errs.iter().map(|(k, e)| format!("{k}: {e}")).collect::<Vec<_>>().join("; ")) } else if (self.closed as u64) < warm { format!("warming up, {} slots left", warm - self.closed as u64) } else { self.m.as_ref().unwrap().0.name.clone() },
            self.closed, c.picks, c.gate, a.fills, a.plain, a.cautious, a.n5, a.c5, b.fills, b.plain, b.cautious, self.sh.tap_drop.load(Ordering::Relaxed), arbx::feeds::TRY_TAP2_DROPPED.load(Ordering::Relaxed), n.holes, n.closed_late, self.us_slot.pct().0, self.us_slot.pct().1, self.lag.pct().0));
        self.rec(j, now);
    }
    pub fn finish(&mut self) -> serde_json::Value {
        // (what stands in the save half written is finished whole, with the records of now)
        if let (Some(p), Some(s)) = (self.k.save.clone(), self.s.as_ref()) { self.saver = None; self.n.saves += 1; match Saver::new(p, self.closed, &s.core.w, s.two.w.clone()).and_then(|mut z| z.step(&s.core.w, usize::MAX >> 8).map(|_| z)) { Ok(z) => z.end(&self.out), Err(e) => self.save_err(e.to_string(), now_ns()) } }
        let now = now_ns(); if self.d.b.slots > 0 { self.rec(self.sum_json(), now); } self.json()
    }
}
/// what its thread is told
pub enum MIn { Tx(STx), Set(Box<KeysM>), Finish(crossbeam_channel::Sender<serde_json::Value>), Stop }
/// ON ITS OWN THREAD: a panic in here ends this arm alone
fn core_thread(mut k: Box<KerM>, q: crossbeam_channel::Receiver<MIn>, tries: crossbeam_channel::Receiver<TryTx>, clock: Arc<Shared>) {
    arbx::runtime::nice_this_thread(super::ps100_sl1::CORE_NICE); let (sh, out) = (k.sh.clone(), k.out.clone());
    let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| loop {
        // (what waits is worked off first: the clock is asked every so many)
        let mut n = 0;
        loop {
            let m = if n == 0 { crossbeam_channel::select! { recv(q) -> m => match m { Ok(m) => Some(m), Err(_) => return }, recv(tries) -> x => { if let Ok(x) = x { k.try_(&x, now_ns()); } None } default(Duration::from_millis(2)) => break } }
                else { match q.try_recv() { Ok(m) => Some(m), Err(crossbeam_channel::TryRecvError::Disconnected) => return, Err(_) => match tries.try_recv() { Ok(x) => { k.try_(&x, now_ns()); None } Err(_) => break } } };
            match m { Some(MIn::Tx(x)) => k.tx(&x, now_ns()), Some(MIn::Set(x)) => k.set(*x), Some(MIn::Finish(r)) => { let _ = r.send(k.finish()); return; } Some(MIn::Stop) => return, None => {} }
            n += 1; if n >= 64 { break; }
        }
        k.tick(now_ns(), clock.cur_slot());
    }));
    if let Err(e) = r {
        let why = e.downcast_ref::<String>().cloned().or_else(|| e.downcast_ref::<&str>().map(|s| s.to_string())).unwrap_or_default(); sh.dead.store(true, Ordering::Release); sh.ready.store(false, Ordering::Release);
        let _ = out.send(Out::Rec(serde_json::json!({"ev": "mk2_file", "ok": false, "what": "arm died", "err": why, "t": now_ns()}))); let _ = out.send(Out::Line(format!("  MK2: its thread DIED ({why}): MARKHOR 2's notes are off for this run (nothing else is touched)")));
    }
}

// ---------------------------------------------------------------------------------------------------------------- the main loop's side
pub struct Mk2 { pub ctl: Option<(String, Option<std::time::SystemTime>, Instant)>, pub used: bool, pub on: bool, pub k: KeysM, /// its queue: Some = it runs (on_exec's one branch)
    pub tap: Option<crossbeam_channel::Sender<MIn>>, h: Option<std::thread::JoinHandle<()>>, pub sh: Arc<ShM>, pub dead: bool, set_due: bool, pub us_tap: Ring, pub ctl_changes: u64, pub ctl_errors: u64, pub no_threads: bool, /// the sending part (nothing until "mk2_mode" was live once)
    pub lv: super::ps124_mk2live::LvM,
    #[cfg(test)]
    pub parked: Option<(Box<KerM>, crossbeam_channel::Receiver<MIn>)> }
impl Default for Mk2 { fn default() -> Mk2 { Mk2 { ctl: None, used: false, on: false, k: KeysM::default(), tap: None, h: None, sh: Arc::new(ShM::default()), dead: false, set_due: false, us_tap: Ring::default(), ctl_changes: 0, ctl_errors: 0, no_threads: cfg!(test), lv: Default::default(),
    #[cfg(test)]
    parked: None } } }
impl PsLive {
    pub(super) fn mk2_start(&mut self) { self.mk2 = Mk2 { ctl: self.cfg.ledger_ctl.clone().map(|p| (p, None, Instant::now())), ..Default::default() }; self.mk2_ctl_check(true); }
    pub(super) fn mk2_ctl_check(&mut self, force: bool) {
        let Some((path, mt0, at)) = self.mk2.ctl.clone() else { return }; if !(force || at.elapsed() >= CTL_EVERY) { return; }
        let mt = std::fs::metadata(&path).and_then(|m| m.modified()).ok(); if let Some(c) = self.mk2.ctl.as_mut() { c.2 = Instant::now(); } if !force && mt == mt0 { return; } if let Some(c) = self.mk2.ctl.as_mut() { c.1 = mt; }
        let cur = self.mk2.k.clone(); let got = match std::fs::read(&path) { Ok(b) => ctl_parse(&b, &cur), Err(e) if e.kind() == std::io::ErrorKind::NotFound => ctl_parse(b"{}", &cur), Err(e) => Err(e.to_string()) }; self.mk2_apply(got, &path);
    }
    pub(super) fn mk2_out(&mut self, ok: bool, mut r: serde_json::Value, l: String) { r["ev"] = "presend_live_ledger_mode".into(); r["ok"] = ok.into(); if r.get("dip115").is_none() { r["dip115"] = true.into(); } r["t"] = now_ns().into(); self.rec(r); self.line(l); }
    pub(super) fn mk2_state(&self) -> serde_json::Value { let mut j = serde_json::json!({K_MODE: if self.mk2.on && self.mk2.lv.on { "live" } else if self.mk2.on { "log" } else { "off" }}); for (k, v) in self.mk2.k.state() { j[k] = v; } j }
    /// apply the parsed control keys (the tests call it directly)
    pub(super) fn mk2_apply(&mut self, got: Result<CtlM, String>, path: &str) {
        let c = match got { Ok(c) => c, Err(e) => { if self.mk2.used { self.mk2.ctl_errors += 1; self.mk2_out(false, serde_json::json!({"key": "the file", "err": e, "path": path}), format!("  PRESEND LIVE LEDGER MODES dip115: the control file is not taken ({e}): nothing changes")); } return } };
        if c.any && (c.on == Some(true) || !c.errs.is_empty()) { self.mk2.used = true; } if !self.mk2.used { return; }
        for (k, e) in c.errs { self.mk2.ctl_errors += 1; self.mk2_out(false, serde_json::json!({"key": k, "err": e, "path": path}), format!("  PRESEND LIVE LEDGER MODES dip115: \"{k}\" REFUSED ({e}): the old value stays")); }
        let asked = self.mk2.on && self.mk2.k.l.live; let was = self.mk2_state(); let ch = self.mk2.k != c.k; self.mk2.k = c.k; self.mk2.on = c.on.unwrap_or(self.mk2.on);
        if !self.mk2.on { self.mk2_thread_stop(); } else if self.mk2.tap.is_none() && !self.mk2.dead { self.mk2_thread_start(); } else if ch { self.mk2.set_due = true; self.mk2_set(); }
        if self.mk2.k.l.live || self.mk2.lv.any() { self.mk2_live_apply(path); } else { self.mk2.lv.log = self.mk2.on && self.mk2.tap.is_some(); }
        // a "live" that was refused or waited, taken back by the file: said too (one that sent is said below)
        if asked && self.mk2.on && !self.mk2.k.l.live && was[K_MODE] != "live" { self.mk2_out(true, serde_json::json!({"dip115": {K_MODE: "log"}, "was": {"dip115": {K_MODE: "live"}}, "sent": false, "path": path}), format!("  PRESEND LIVE LEDGER MODES dip115: {K_MODE} \"live\" -> \"log\" ({path}) | MARKHOR 2 LOG: it was not live (refused, waiting or put back before)")); }
        self.mk2_moved(was, path);
    }
    /// what changed is said, old -> new
    pub(super) fn mk2_moved(&mut self, was: serde_json::Value, path: &str) {
        let now_s = self.mk2_state(); if now_s == was { return; } self.mk2.ctl_changes += 1; let (mut ch, mut old, mut txt) = (serde_json::json!({}), serde_json::json!({}), Vec::new());
        for (key, v) in now_s.as_object().unwrap() { if was.get(key) != Some(v) { ch[key] = v.clone(); old[key] = was.get(key).cloned().unwrap_or_default(); txt.push(format!("{key} {} -> {v}", was.get(key).cloned().unwrap_or_default())); } }
        let m = if self.mk2.on && self.mk2.lv.on { "MARKHOR 2 LIVE on the curve, beside its notes" } else if self.mk2.on { "MARKHOR 2 LOG: a model of its own; its curve picks and their money are noted (MODELLED), nothing is sent" } else { "MARKHOR 2 OFF: nothing" };
        self.mk2_out(true, serde_json::json!({"dip115": ch, "was": {"dip115": old}, "path": path}), format!("  PRESEND LIVE LEDGER MODES dip115: {} ({path}) | {m}", txt.join(", ")));
    }
    /// the new keys to the thread; a full queue: again at the next tick
    fn mk2_set(&mut self) { if !std::mem::take(&mut self.mk2.set_due) { return; } if let Some(t) = self.mk2.tap.as_ref() { self.mk2.set_due = matches!(t.try_send(MIn::Set(Box::new(self.mk2.k.clone()))), Err(crossbeam_channel::TrySendError::Full(_))); } }
    fn mk2_thread_start(&mut self) {
        let sh = Arc::new(ShM::default()); let ker = Box::new(KerM::new(self.mk2.k.clone(), self.user, self.out.clone(), sh.clone())); self.mk2.sh = sh; let (tx, rx) = crossbeam_channel::bounded::<MIn>(super::ps100_sl1::Q_TAP);
        #[cfg(test)]
        if self.mk2.no_threads { self.mk2.tap = Some(tx); self.mk2.parked = Some((ker, rx)); return; }
        let (clock, tries) = (self.sh.clone(), arbx::feeds::try_tap2_rx()); while tries.try_recv().is_ok() {}
        match std::thread::Builder::new().name("mk2-core".into()).spawn(move || core_thread(ker, rx, tries, clock)) {
            Ok(h) => { self.mk2.tap = Some(tx); self.mk2.h = Some(h); arbx::feeds::try_tap2_set(true); }
            Err(e) => { self.rec(serde_json::json!({"ev": "mk2_file", "ok": false, "what": "no thread", "err": e.to_string(), "t": now_ns()})); self.line(format!("  MK2: no thread ({e}): off")); }
        }
    }
    /// (never waits: the thread ends on the Stop, or when the queue's sender goes, and gives its memory back itself)
    fn mk2_thread_stop(&mut self) { if let Some(t) = self.mk2.tap.take() { if !self.mk2.no_threads { arbx::feeds::try_tap2_set(false); let _ = t.try_send(MIn::Stop); } } self.mk2.h = None; }
    /// ONE EXECUTED TX to its thread: a copy over its own queue, never a wait; a full queue loses it for this arm alone
    pub(super) fn mk2_exec(&mut self, slot: u64, x: &arbx::feeds::ExecInfo) {
        let Some(t) = self.mk2.tap.as_ref() else { return }; if !x.ok || (x.creates.is_empty() && x.trades.is_empty()) { return; } let t0 = Instant::now();
        let m = STx { slot: slot as u32, idx: x.index as u32, fee: x.fee.min(u32::MAX as u64) as u32, cr: x.creates.iter().map(|c| (c.mint, c.user, x.mayhem)).collect(), tr: x.trades.iter().filter(|e| e.vsol > 0).map(|e| (sl::T1 { mint: e.mint, user: e.user, sol: e.sol, tok: e.tok, vsol: e.vsol, vtok: e.vtok, buy: e.buy }, None)).collect() };
        if t.try_send(MIn::Tx(m)).is_err() { self.mk2.sh.tap_drop.fetch_add(1, Ordering::Relaxed); } self.mk2.us_tap.add(t0.elapsed().as_nanos() as f32 / 1e3);
    }
    pub(super) fn mk2_tick(&mut self) {
        self.mk2_ctl_check(false); self.mk2_set(); if self.mk2.lv.any() { self.mk2_lv_tick(); }
        if self.mk2.tap.is_some() && !self.mk2.dead && (self.mk2.sh.dead.load(Ordering::Acquire) || self.mk2.h.as_ref().is_some_and(|h| h.is_finished())) {
            self.mk2.dead = true; self.mk2_thread_stop(); self.rec(serde_json::json!({"ev": "mk2_file", "ok": false, "what": "thread died", "t": now_ns()})); self.line("  MK2: its thread DIED: MARKHOR 2's notes are off for this run (nothing else is touched)".into());
        }
    }
    pub(super) fn mk2_fs(&self) -> Option<serde_json::Value> { self.mk2.used.then(|| self.mk2_state()) }
    /// run_end: the arm's numbers (waits up to 5 s: it writes its records first); None: "mk2_mode" never on
    pub(super) fn mk2_finish(&mut self) -> Option<serde_json::Value> {
        if !self.mk2.used { return None; } let (tx, rx) = crossbeam_channel::bounded(1);
        let mut j = match self.mk2.tap.take() {
            #[cfg(test)]
            Some(_) if self.mk2.no_threads => self.mk2.parked.as_mut().map(|p| p.0.finish()).unwrap_or_else(|| serde_json::json!({})),
            Some(t) => { arbx::feeds::try_tap2_set(false); if t.send_timeout(MIn::Finish(tx), Duration::from_secs(1)).is_ok() { rx.recv_timeout(Duration::from_secs(4)).unwrap_or_else(|_| serde_json::json!({"err": "no answer from its thread"})) } else { serde_json::json!({"err": "its queue is full"}) } }
            None => serde_json::json!({}),
        };
        let p = self.mk2.us_tap.pct(); j["mode"] = self.mk2_state()[K_MODE].clone(); if self.mk2.lv.run { j["live"] = self.mk2_lv_json(); } j["dead"] = self.mk2.dead.into(); j["ctl_changes"] = self.mk2.ctl_changes.into(); j["ctl_errors"] = self.mk2.ctl_errors.into(); j["tap_us"] = serde_json::json!([p.0, p.1]); j["keys"] = self.mk2_state(); Some(j)
    }
}
#[cfg(test)]
#[path = "dip115_mk2_tests.rs"]
mod dip115_mk2_tests;
