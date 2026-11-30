// =====================================================================================================================
// dip57 BT1 / BT2 ("busy token" dip pre-send; src/bt.rs = the rule, equal to the study's btref.py on the golden vectors;
// SPEC: ~/sniper-studies/sniper-w3qvu2/bt/SPEC.md). Arm kinds "bt1" (four counters) and "bt2" (tree-model score >= cut): the
// same try, the same window, the same exit. OFF unless --presend-live-bt1 on / --presend-live-bt2 on: without them `bt` is
// None, no hook does anything and every record, line, try and filter-state hash is dip56's (dip57_tests `dip57_off_is_dip56`).
//
// LOG MODE (the start mode of both kinds). The token state, both rules, the windows and the paper run on the thread "bt" (inline
// in the tests), fed by the main loop with a bounded queue that is never waited on (full = dropped and counted): per executed
// pump tx one set lookup per trade and, for tokens seen created (<= 7,200 slots old), one try_send. NOTHING IS SENT. Records
// (written by the thread through the probe's writer, never through rec(): in no filter's input, in none of the other kinds'
// counts): presend_live_bt_start, presend_live_bt_win (one per armed state), presend_live_bt_paper (one per dump: the cells
// +10 / +20 / +40 / next slot x 0.35 / 0.5 SOL, standard and stress), presend_live_bt_hour, run_end "bt". Log mode records
// through the nightly pause window too.
//
// LIVE MODE needs the interlock --presend-live-bt-live-allow on AND the hot key "bt1" / "bt2": "live" written DURING the run
// (a "live" in the control file at the start is held at LOG, loudly; without the interlock "live" is refused with a record
// and a line). A live window is the engine's existing dip pre-send window (sender thread, routes, rate caps, deadline guard,
// own-account guard = the non-idempotent ATA create, fill -> position -> sell path) with:
//   the arm        the bt thread judges a token's close when the EXECUTED feed enters the next slot (so every trade of the
//                  slot is in the state) and tells the main loop (a Plan: armed slots s+1, s+2 and the reference = the pool
//                  after the slot's last trade). One live window per token is kept across consecutive armed states (updated
//                  in place: new reference, new slots); it ends one slot after its last armed slot ("expired"), on a fill,
//                  when another kind takes the token ("superseded"), or on a stop
//   the try        only in an armed slot; min tokens out = pl::limit_min_out(reference, size, fr, 0.0784) (curve <= 0.96 x the
//                  close); slot deadline = that slot; bt_k tries per slot, the first at once, the rest evenly
//   STALE-REFERENCE GUARD: a try for slot n is signed only when the executed feed has entered slot n (every trade of n-1 was
//                  processed: a trade of the token in an armed slot cut the window on the main loop before that). Else the
//                  due try is NOT sent and counted ("bt_ref_wait")
//   the size       bt_size (0.35 SOL)
//   the exit       slot timer bt_exit_slots (6) with its own wall-clock backstop (ps43 wall_ms of that timer); no TP, no SL,
//                  no price exit; the plain sell round, its retries, UNSOLD / orphan handling and the run's end check
//   one position   per token across ALL kinds: a window, position, open account or try in flight of any kind keeps the token
//                  (live_skip says which); a T2 / wide trigger, a re-arm check or a PD7 arm ends an armed BT window
//
// BT NEVER STARVES THE OTHER KINDS: its due tries go after T2 / re-arm / PD7 and before MH1 in a sender pass; a try needs
// room ABOVE half of the lane's and the global bucket and a token of its own tries-per-second cap (bt_tps); its positions do
// not set the one-position pause; its fills do not count to --presend-live-max-fills; its failed-try fees are in its own
// budget; nothing of it enters FP-NOBOT's / skip2's history, the whale / creator / holder / mint ledgers, the anti-bait
// ledgers, the fee arms, the shadows or the T2 annotations and their counters; its tries carry no fee tier, no curve band,
// no holder floors and never the T2 rival gate; no TP / SL / dump exit; never the exact-exit wake-up. The kill switch, the
// profit lock and the breaker see its results as any kind's.
// OUR OWN TRADES (a live fill, its sell) are in the token's state as any trade and never in a paper tape.
//
// BUDGETS PER KIND (max fills, failed-try fees, realized loss, optional minutes): reached -> THAT kind goes back to LOG by
// itself (presend_live_bt_budget + presend_live_ledger_mode records, a line, an alert); open positions finish their exit.
// It stays at log until its key is written "log" (or "off") and then "live" again.
//
// FLAGS: --presend-live-bt1 on|off  --presend-live-bt2 on|off  --presend-live-bt-preload PATH  --presend-live-bt-live-allow on|off
//   --presend-live-bt-size-sol 0.35  -bt-k 5  -bt-exit-slots 6        (the paper uses them too)
//   with the interlock: -bt-max-windows 3  -bt-max-positions 1  -bt-max-per-sec 25  -bt-max-fills 100  -bt-fee-budget-sol 0.5
//   -bt-loss-cap-sol 0.5  -bt-minutes 0  -bt-night on|off (off = respect the run's pause window)
//   -bt-cu-limit / -bt-cu-price-micro / -bt-tip-lamports / -bt-lanes a,b / -bt-sell-cu-price-micro   (default: the run's)
// HOT KEYS: "bt1", "bt2": off | log | live (absent = log); "bt_size", "bt_k", "bt_exit_slots", "bt_cut", "bt_max_windows",
//   "bt_max_positions", "bt_tps", "bt_max_fills", "bt_fee_budget", "bt_loss_cap", "bt_minutes", "bt_night" (absent = the
//   start value; a bad value is refused and the old one stays; every change = a presend_live_ledger_mode record and a line)
//
// dip59 THE ENTRY LIMIT PER KIND: --presend-live-bt1-limit F / --presend-live-bt2-limit F (F = curve fraction of the close,
//   0.85 .. 0.99, default 0.96 = dip58) and the hot keys "bt1_limit" / "bt2_limit" (absent = the start value; bad = refused with a
//   record, the old one stays). A window takes its kind's limit at the arm (live: the live kind's; the paper: kind_of = bt2 when
//   BT2 armed it): the try's min_out (price drop 1 - F^2), the live crossing, the paper's dump (the trade that first takes the curve
//   to <= close x F) and its cells. A window whose limit is not 0.96 also gets its paper at 0.96 ("alt" in its paper record;
//   "presend_live_bt_paper_alt" when only 0.96 was reached) and every sequence keeps both (cnt "at_096"). While every limit
//   is and was 0.96, nothing of this is written: every record, line, try and filter-state hash is dip58's
//
// dip59 THE EXIT PER KIND: --presend-live-bt1-exit / -bt2-exit timer | quiet (default timer = dip58: bt_exit_slots), -bt1-quiet-slots
//   / -bt2-quiet-slots (1), -bt1-min-hold / -bt2-min-hold (3), -bt1-exit-cap / -bt2-exit-cap (50); hot keys "bt1_exit", "bt1_quiet_slots",
//   "bt1_min_hold", "bt1_exit_cap" (and bt2_...). A position takes the exit of its window's live kind (BT2 first), as the window
//   had it at its arm / last update. QUIET: when the executed feed enters slot n (slot n-1 complete), held = n-1 - fill slot >= min
//   hold and no buy of the token (ours excluded) in the last quiet_slots complete slots (all after the fill slot) -> the sell goes at
//   once (the plain sell round, as the timer's: retries, UNSOLD / orphan handling); else the cap (fill slot + cap, the slot timer of
//   the position; its wall-clock backstop from the cap). SHADOW (every live BT position, either mode): one
//   presend_live_bt_exit_shadow record with what BOTH exits do (the timer's slot, the quiet rule's slot or its cap, the curve at
//   each) and the real exit. While no exit flag / key was ever set, nothing else of this is written
//
// dip60 THE HOLDER SKIP PER KIND (src/bt.rs `Hold` / `HCfg`): --presend-live-bt1-max-holder-pct X / -bt1-max-bundle-pct Y /
//   -bt1-min-age-slots M (and bt2-), hot keys "bt1_max_holder_pct", "bt1_max_bundle_pct", "bt1_min_age_slots" (and bt2_...); 0 = off
//   (default: all off = dip59). The bt thread computes the holders at every arm (top1 / top3 / bund / dev % of the supply, age) and
//   the skip per kind; the main loop does not arm a kind whose skip fired (BT2 first, then BT1, as the live kind is chosen); when
//   every live kind that armed the state is skipped, live_skip = the key ("bt_holder" | "bt_bundle" | "bt_age"). The paper keeps
//   every window (marked "skip" once a value is or was set) and each sequence counts the skipped ones ("hskip"). Every window /
//   paper / arm / fill record carries "hold" {top1, top3, bund, dev, age} and "would_skip" (the study's values: BT1 20 / 30, BT2 off)
//
// dip61 THE TRY TIMING, THE DEADLINE, PER-KIND TRIES AND CU PRICE (ps61.rs has the rules and the full text): --presend-live-bt-gap-ms /
//   -bt-lead-ms / -bt-deadline-slots, --presend-live-bt1-k / -bt2-k; hot keys "bt_gap_ms", "bt_lead_ms", "bt_deadline_slots", "bt1_k",
//   "bt2_k", "bt_cu_price" (all off = dip60: the pace slot / bt_k from the arm, the deadline = the armed slot). In this file: the
//   sender's cells (BtSh.t61), the guard's lead (`ref_open`), a try is accounted to the slot it was SIGNED for (Att.slot; = its
//   deadline only while "bt_deadline_slots" is 0), the window's last landing slot (bt_hi), the slot+1 shadow on every landing record
//
// dip62f THE SIZE PER KIND: hot keys "bt1_size" / "bt2_size" (SOL; bt_size's range: 0.01 .. 2 and never above --max-sol when the run
//   sends; a bad value is refused with a record and the old one stays). A kind's size = its own key if present, else "bt_size", else
//   the start flag (--presend-live-bt-size-sol); removing a per-kind key falls back to bt_size. A live window takes the size of its
//   LIVE kind at its arm / last update (BT2 first when both armed it: the rule of the per-kind limit / exit keys); its tries, its
//   fill's cost and its position use that size. THE PAPER KEEPS bt_size (one size for the rule's thread: its cells, its bill, the
//   "size" of presend_live_bt_start / _win / _paper are bt_size's). A live record's "size" (presend_live_bt_arm, the story, the fill's
//   "spend") is the window's kind size. While no per-kind key is or was set nothing of this is written: every record, line, try and
//   filter-state hash is dip62e's; once one was set the filter state's "bt" carries "bt1_size" / "bt2_size" (lamports, as its "size").
// =====================================================================================================================
use super::*;
use super::ps55_mh1::{Kv, M3};
use arbx::bt as b1;

pub const KEY: [&str; 2] = ["bt1", "bt2"];
/// the numeric hot keys, in the order of `Vals::get`
pub const KEYS: [&str; 10] = ["bt_size", "bt_k", "bt_exit_slots", "bt_max_windows", "bt_max_positions", "bt_tps", "bt_max_fills", "bt_fee_budget", "bt_loss_cap", "bt_minutes"];
pub const KEY_CUT: &str = "bt_cut";
pub const KEY_NIGHT: &str = "bt_night";
/// dip59: the entry limits' hot keys, per kind
pub const KEY_LIM: [&str; 2] = ["bt1_limit", "bt2_limit"];
/// dip62f: the size's hot keys, per kind (absent = "bt_size")
pub const KEY_SIZE: [&str; 2] = ["bt1_size", "bt2_size"];
/// dip59: the exit's hot keys, per kind: [mode (timer | quiet), quiet slots, minimum hold, cap]
pub const KEY_X: [[&str; 4]; 2] = [["bt1_exit", "bt1_quiet_slots", "bt1_min_hold", "bt1_exit_cap"], ["bt2_exit", "bt2_quiet_slots", "bt2_min_hold", "bt2_exit_cap"]];
/// dip60: the holder skip's hot keys, per kind: [max holder %, max bundle %, min age slots]
/// (btfilt2: + the minimum of FP-NOBOT cohort bots in the window)
pub const KEY_H: [[&str; 4]; 2] = [["bt1_max_holder_pct", "bt1_max_bundle_pct", "bt1_min_age_slots", "bt1_min_fpnb_bots"], ["bt2_max_holder_pct", "bt2_max_bundle_pct", "bt2_min_age_slots", "bt2_min_fpnb_bots"]];
/// dip60 (btfilt2): the creator ledger's keys per kind ("N:SOL" | 0) and the bot-depth window's key (slots)
pub const KEY_CR: [&str; 2] = ["bt1_cr_loss", "bt2_cr_loss"];
pub const KEY_FPS: &str = "bt_fpnb_slots";
/// dip60: one holder value (j: 0 holder %, 1 bundle %, 2 min age, 3 min cohort bots): % in 0 ..= 100, slots in 0 ..= MAX_AGE, bots
/// 0 ..= 1000; 0 = off
pub fn check_h(j: usize, k: &str, x: &serde_json::Value) -> std::result::Result<f64, String> {
    if j == 2 { return x.as_u64().filter(|n| *n <= b1::MAX_AGE).map(|n| n as f64).ok_or_else(|| format!("\"{k}\": {x} (an integer 0..{}, 0 = off)", b1::MAX_AGE)); }
    if j == 3 { return x.as_u64().filter(|n| *n <= 1000).map(|n| n as f64).ok_or_else(|| format!("\"{k}\": {x} (an integer 0..1000 bots, 0 = off)")); }
    x.as_f64().filter(|f| f.is_finite() && (0.0..=100.0).contains(f)).ok_or_else(|| format!("\"{k}\": {x} (a % of the supply 0..100, 0 = off)"))
}
pub fn check_fps(x: &serde_json::Value) -> std::result::Result<u64, String> { x.as_u64().filter(|n| (1..=b1::KEEP).contains(n)).ok_or_else(|| format!("\"{KEY_FPS}\": {x} (an integer 1..{} slots)", b1::KEEP)) }
pub fn h_get(h: &b1::HCfg, j: usize) -> f64 { [h.holder, h.bundle, h.min_age as f64, h.min_fpnb as f64][j] }
pub fn h_set(h: &mut b1::HCfg, j: usize, v: f64) { match j { 0 => h.holder = v, 1 => h.bundle = v, 2 => h.min_age = v as u64, _ => h.min_fpnb = v as u64 } }
/// dip60: the BT creator ledger's state file: {"bt_creator_ledger": 1, "creators": {b58: {"n": N, "net": lamports}}}
pub fn led_parse(b: &[u8]) -> std::result::Result<FxHashMap<Pk, (u64, i64)>, String> {
    let v: serde_json::Value = serde_json::from_slice(b).map_err(|e| format!("bad JSON: {e}"))?;
    let c = v.get("creators").and_then(|x| x.as_object()).ok_or("no \"creators\" object")?;
    let mut m = FxHashMap::default();
    for (k, x) in c {
        let pk: Pk = bs58::decode(k).into_vec().ok().and_then(|v| v.try_into().ok()).ok_or(format!("bad creator {k}"))?;
        let (n, net) = (x["n"].as_u64().ok_or(format!("{k}: no n"))?, x["net"].as_i64().ok_or(format!("{k}: no net"))?);
        m.insert(pk, (n, net));
    }
    Ok(m)
}
pub fn led_json(m: &FxHashMap<Pk, (u64, i64)>) -> serde_json::Value {
    let mut c: Vec<(&Pk, &(u64, i64))> = m.iter().collect();
    c.sort();
    serde_json::json!({"bt_creator_ledger": 1, "creators": serde_json::Value::Object(c.into_iter().map(|(k, v)| (b58(k), serde_json::json!({"n": v.0, "net": v.1}))).collect())})
}
/// dip60: the FP-NOBOT cohort list for BT (fpnb's parser: cohort + named, our wallets out)
pub fn bots_load(path: &str) -> std::result::Result<(FxHashSet<Pk>, serde_json::Value), String> {
    let b = std::fs::read(path).map_err(|e| format!("{path}: {e}"))?;
    let l = arbx::fpnb::BotList::parse(&b, &arbx::fpnb::ours()).map_err(|e| format!("{path}: {e}"))?;
    let m = l.meta();
    Ok((l.set, m))
}
/// the exit values' ranges (quiet slots, minimum hold, cap)
const X_RANGE: [(u64, u64); 3] = [(1, 10), (1, 40), (2, 150)];

/// dip59: a kind's exit
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct XCfg { pub quiet: bool, pub q: u64, pub min_hold: u64, pub cap: u64 }
impl XCfg {
    /// dip58's: the slot timer (the quiet values unused)
    pub const DEF: XCfg = XCfg { quiet: false, q: 1, min_hold: 3, cap: 50 };
    pub fn get(&self, j: usize) -> u64 { [self.quiet as u64, self.q, self.min_hold, self.cap][j] }
    pub fn set(&mut self, j: usize, v: u64) { match j { 0 => self.quiet = v == 1, 1 => self.q = v, 2 => self.min_hold = v, _ => self.cap = v } }
    pub fn mode(&self) -> &'static str { if self.quiet { "quiet" } else { "timer" } }
    pub fn json(&self) -> serde_json::Value { serde_json::json!({"mode": self.mode(), "quiet_slots": self.q, "min_hold": self.min_hold, "cap": self.cap}) }
    pub fn show(j: usize, v: u64) -> serde_json::Value { if j == 0 { (if v == 1 { "quiet" } else { "timer" }).into() } else { v.into() } }
}
/// one exit value (j: 0 = the mode, 1..3 = the numbers); the mode as 0 (timer) / 1 (quiet)
pub fn check_x(j: usize, k: &str, x: &serde_json::Value) -> std::result::Result<u64, String> {
    if j == 0 { return match x.as_str() { Some("timer") => Ok(0), Some("quiet") => Ok(1), _ => Err(format!("\"{k}\": {x} (timer | quiet)")) }; }
    let (lo, hi) = X_RANGE[j - 1];
    x.as_u64().filter(|n| (lo..=hi).contains(n)).ok_or_else(|| format!("\"{k}\": {x} (an integer {lo}..{hi})"))
}
/// the queue to the bt thread
const QUEUE: usize = 131_072;
/// live window ids kept (their stories)
const IDS: usize = 8192;
/// BT2 live is refused with a model built longer ago than this (hours)
pub const MODEL_MAX_AGE_H: f64 = 72.0;
pub const SIZE_MIN: u64 = 10_000_000;
pub const SIZE_MAX: u64 = 2_000_000_000;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Vals { pub size: u64, pub k: u64, pub exit_slots: u64, pub max_windows: u64, pub max_positions: u64, pub tps: u64, pub max_fills: u64, pub fee_budget: u64, pub loss_cap: u64, pub minutes: u64 }
impl Vals {
    /// SPEC 2 / 14: the first live step's values
    pub const FIRST: Vals = Vals { size: 350_000_000, k: 5, exit_slots: 6, max_windows: 3, max_positions: 1, tps: 25, max_fills: 100, fee_budget: 500_000_000, loss_cap: 500_000_000, minutes: 0 };
    pub fn get(&self, i: usize) -> u64 { [self.size, self.k, self.exit_slots, self.max_windows, self.max_positions, self.tps, self.max_fills, self.fee_budget, self.loss_cap, self.minutes][i] }
    fn set(&mut self, i: usize, v: u64) { *[&mut self.size, &mut self.k, &mut self.exit_slots, &mut self.max_windows, &mut self.max_positions, &mut self.tps, &mut self.max_fills, &mut self.fee_budget, &mut self.loss_cap, &mut self.minutes][i] = v; }
    pub fn show(i: usize, v: u64) -> serde_json::Value { if sol_key(i) { serde_json::json!(v as f64 / 1e9) } else { v.into() } }
    pub fn json(&self) -> serde_json::Value { serde_json::Value::Object(KEYS.iter().enumerate().map(|(i, k)| (k.to_string(), Vals::show(i, self.get(i)))).collect()) }
}
fn sol_key(i: usize) -> bool { matches!(i, 0 | 7 | 8) }
/// the keys that only matter with the interlock
fn live_key(i: usize) -> bool { i >= 3 }

/// one numeric key's value against its range (`cap` = --max-sol when the run sends, `gcap` = --presend-live-max-per-sec)
pub fn check_val(i: usize, x: &serde_json::Value, cap: u64, gcap: u64) -> std::result::Result<u64, String> {
    let k = KEYS[i];
    if sol_key(i) {
        let f = x.as_f64().filter(|f| f.is_finite()).ok_or_else(|| format!("\"{k}\": {x} (a number, SOL)"))?;
        let l = (f * 1e9).round();
        let (lo, hi) = if i == 0 { (SIZE_MIN as f64, SIZE_MAX.min(cap.max(SIZE_MIN)) as f64) } else { (1.0, 5e9) };
        if !(l >= lo && l <= hi) { return Err(format!("\"{k}\": {x} (SOL, {} .. {})", lo / 1e9, hi / 1e9)); }
        return Ok(l as u64);
    }
    let (lo, hi) = match i { 1 => (1, 20), 2 => (1, 40), 3 => (1, 16), 4 => (1, 16), 5 => (1, gcap.max(1)), 6 => (1, 100_000), _ => (0, 10_080) };
    x.as_u64().filter(|n| (lo..=hi).contains(n)).ok_or_else(|| format!("\"{k}\": {x} (an integer {lo}..{hi})"))
}
/// dip62f: a per-kind size (bt_size's range: SIZE_MIN .. min(SIZE_MAX, --max-sol when the run sends)) -> lamports
pub fn check_size(k: &str, x: &serde_json::Value, cap: u64) -> std::result::Result<u64, String> {
    let (lo, hi) = (SIZE_MIN as f64, SIZE_MAX.min(cap.max(SIZE_MIN)) as f64);
    let l = x.as_f64().filter(|f| f.is_finite()).map(|f| (f * 1e9).round()).ok_or_else(|| format!("\"{k}\": {x} (a number, SOL)"))?;
    if !(l >= lo && l <= hi) { return Err(format!("\"{k}\": {x} (SOL, {} .. {})", lo / 1e9, hi / 1e9)); }
    Ok(l as u64)
}
fn check_cut(x: &serde_json::Value) -> std::result::Result<f64, String> { x.as_f64().filter(|f| f.is_finite() && f.abs() <= 1.0).ok_or_else(|| format!("\"{KEY_CUT}\": {x} (a score, -1 .. 1)")) }
/// dip59: a limit (curve fraction of the close)
pub fn check_lim(k: &str, x: &serde_json::Value) -> std::result::Result<f64, String> {
    x.as_f64().filter(|f| b1::lim_ok(*f)).ok_or_else(|| format!("\"{k}\": {x} (a curve fraction of the close, {} .. {})", b1::LIM_MIN, b1::LIM_MAX))
}
fn check_night(x: &serde_json::Value) -> std::result::Result<bool, String> {
    match (x.as_bool(), x.as_str()) { (Some(b), _) => Ok(b), (_, Some("on")) => Ok(true), (_, Some("off")) => Ok(false), _ => Err(format!("\"{KEY_NIGHT}\": {x} (on | off)")) }
}

#[derive(Clone, Debug, PartialEq)]
pub struct BtCfg {
    /// --presend-live-bt1 / -bt2 on
    pub on: [bool; 2],
    pub preload: Option<String>,
    /// the interlock (--presend-live-bt-live-allow on): without it nothing is ever sent for BT
    pub allow: bool,
    pub v: Vals,
    /// --presend-live-bt-night on: live BT does not respect the run's pause window (default off: it does, as every kind)
    pub night: bool,
    pub cu_limit: Option<u32>, pub cu_price: Option<u64>, pub tip: Option<u64>, pub lanes: Option<Vec<String>>, pub sell_cu_price: Option<u64>,
    /// --max-sol (the hot size's ceiling when the run sends) and --presend-live-max-per-sec
    pub cap: u64, pub gcap: u64,
    /// dip59: --presend-live-bt1-limit / -bt2-limit (curve fraction of the close; 0.96 = dip58)
    pub lim: [f64; 2],
    /// dip59: the exit per kind (default: the timer = dip58)
    pub x: [XCfg; 2],
    /// dip60: the holder skip per kind (default: off = dip59)
    pub h: [b1::HCfg; 2],
    /// dip60 (btfilt2): the bot-depth window (slots), the FP-NOBOT list (--presend-fpnb-bots), the BT creator ledger's state file
    pub fp_slots: u64, pub bots: Option<String>, pub cr_state: Option<String>,
    /// dip61: the BT timing / per-kind tries / CU price start values (ps61.rs; set by Cfg::from_argv; default: all off = dip60)
    pub t61: ps61::V61,
    /// dip62h: --presend-live-bt-crexit A:B:N (the creator-exit annotation, LOG ONLY; None = off = dip62g)
    pub crx: Option<b1::CrX>,
}

impl BtCfg {
    pub fn off() -> BtCfg { BtCfg { on: [false; 2], preload: None, allow: false, v: Vals::FIRST, night: false, cu_limit: None, cu_price: None, tip: None, lanes: None, sell_cu_price: None, cap: 0, gcap: 0, lim: [b1::LIM_REF; 2], x: [XCfg::DEF; 2], h: [b1::HCfg::OFF; 2], fp_slots: b1::FP_SLOTS, bots: None, cr_state: None, t61: ps61::V61::default(), crx: None } }
    /// dip60: a holder value is set (the records name the skip)
    pub fn h_set(&self) -> bool { self.h != [b1::HCfg::OFF; 2] }
    /// dip59: an exit value is not the default (the records name the exits)
    pub fn x_set(&self) -> bool { self.x != [XCfg::DEF; 2] }
    /// dip59: a limit is not 0.96 (the records name the limits)
    pub fn lim_set(&self) -> bool { self.lim != [b1::LIM_REF; 2] }
    pub fn any(&self) -> bool { self.on[0] || self.on[1] }

    /// `flags` = pslive's D57FLAGS (the names live there for the start-up flag check). `cap` = --max-sol, `live` = the run sends,
    /// `gcap` = --presend-live-max-per-sec
    pub fn from_argv(argv: &[String], flags: &[&str; 20], cap: u64, live: bool, gcap: u64) -> Result<BtCfg> {
        let has = |f: &str| argv.iter().skip(1).any(|x| x == f);
        let arg = |f: &str| argv.iter().position(|x| x == f).and_then(|i| argv.get(i + 1)).cloned();
        for f in flags.iter() { if has(f) && arg(f).is_none_or(|v| v.starts_with("--")) { bail!("{f} needs a value"); } }
        let onoff = |f: &str| -> Result<bool> { match arg(f).as_deref() { None | Some("off") => Ok(false), Some("on") => Ok(true), Some(x) => bail!("{f} {x}: on | off") } };
        let [f1, f2, f_pre, f_allow, f_size, f_k, f_exit, f_win, f_pos, f_tps, f_fills, f_fee, f_loss, f_min, f_night, f_cul, f_cup, f_tip, f_lanes, f_scup] = *flags;
        let on = [onoff(f1)?, onoff(f2)?];
        let allow = onoff(f_allow)?;
        for f in D59FLAGS.iter().chain(D60FLAGS.iter()).chain(D62HFLAGS.iter()) { if has(f) && arg(f).is_none_or(|v| v.starts_with("--")) { bail!("{f} needs a value"); } }
        if !(on[0] || on[1]) {
            if let Some(f) = flags[2..].iter().chain(D59FLAGS.iter()).chain(D60FLAGS.iter()).chain(D62HFLAGS.iter()).find(|f| has(f)) { bail!("{f} needs {f1} on or {f2} on"); }
            return Ok(BtCfg::off());
        }
        let mut lim = [b1::LIM_REF; 2];
        let mut xc = [XCfg::DEF; 2];
        for (i, f) in D59FLAGS.iter().enumerate().skip(2) {
            let Some(s) = arg(f) else { continue };
            let (j, q) = ((i - 2) / 2, i % 2);
            let v: serde_json::Value = if j == 0 { serde_json::Value::String(s.clone()) } else { s.parse::<u64>().map(serde_json::Value::from).unwrap_or(serde_json::Value::Null) };
            xc[q].set(j, check_x(j, f, &v).map_err(|e| anyhow::anyhow!("{f} {s}: refused ({e})"))?);
        }
        for (q, f) in D59FLAGS.iter().enumerate().take(2) {
            let Some(s) = arg(f) else { continue };
            lim[q] = s.parse::<f64>().ok().filter(|x| b1::lim_ok(*x)).with_context(|| format!("{f} {s}: a curve fraction of the close, {} .. {}", b1::LIM_MIN, b1::LIM_MAX))?;
        }
        let mut hc = [b1::HCfg::OFF; 2];
        for (i, f) in D60FLAGS.iter().enumerate().take(8) {
            let Some(s) = arg(f) else { continue };
            let (q, j) = if i < 6 { (i / 3, i % 3) } else { (i - 6, 3) };
            let v: serde_json::Value = if j >= 2 { s.parse::<u64>().map(serde_json::Value::from).unwrap_or(serde_json::Value::Null) } else { s.parse::<f64>().ok().and_then(serde_json::Number::from_f64).map(serde_json::Value::Number).unwrap_or(serde_json::Value::Null) };
            h_set(&mut hc[q], j, check_h(j, f, &v).map_err(|e| anyhow::anyhow!("{f} {s}: refused ({e})"))?);
        }
        // dip60 (btfilt2): the window, the creator ledger per kind, its state file; the bot gate needs the FP-NOBOT list
        let fp_slots = match arg(D60FLAGS[8]) { None => b1::FP_SLOTS, Some(s) => check_fps(&s.parse::<u64>().map(serde_json::Value::from).unwrap_or(serde_json::Value::Null)).map_err(|e| anyhow::anyhow!("{} {s}: refused ({e})", D60FLAGS[8]))? };
        for q in 0..2 {
            let f = D60FLAGS[9 + q];
            let Some(s) = arg(f) else { continue };
            let v = if s == "0" { serde_json::Value::from(0) } else { serde_json::Value::String(s.clone()) };
            let (n, sol) = b1::cr_parse(&v).map_err(|e| anyhow::anyhow!("{f} {s}: refused ({e})"))?;
            hc[q].cr_n = n; hc[q].cr_sol = sol;
        }
        let cr_state = arg(D60FLAGS[11]);
        let bots = arg("--presend-fpnb-bots").filter(|p| !p.starts_with("--"));
        if hc.iter().any(|h| h.min_fpnb > 0) {
            let Some(p) = bots.as_ref() else { bail!("--presend-live-bt1-min-fpnb-bots / -bt2-min-fpnb-bots need --presend-fpnb-bots FILE (the FP-NOBOT cohort list)") };
            bots_load(p).map_err(|e| anyhow::anyhow!("--presend-fpnb-bots: {e}"))?;
        }
        if !allow { if let Some(f) = flags[7..].iter().find(|f| has(f)) { bail!("{f} needs {f_allow} on"); } }
        let cap_l = if live { cap } else { SIZE_MAX };
        let mut v = Vals::FIRST;
        v.tps = v.tps.min(gcap.max(1));
        for (i, f) in [f_size, f_k, f_exit, f_win, f_pos, f_tps, f_fills, f_fee, f_loss, f_min].iter().enumerate() {
            let Some(s) = arg(f) else { continue };
            let x: serde_json::Value = serde_json::from_str(&s).map_err(|_| anyhow::anyhow!("{f} {s}: not a number"))?;
            v.set(i, check_val(i, &x, cap_l, gcap).map_err(|e| anyhow::anyhow!("{f} {s}: refused ({e})"))?);
        }
        if live && allow && v.size > cap { bail!("REFUSED: {f_size} {:.3} exceeds --max-sol (the per-buy cap)", v.size as f64 / 1e9); }
        let num = |f: &str, lo: u64, hi: u64| -> Result<Option<u64>> { match arg(f) { None => Ok(None), Some(s) => Ok(Some(s.parse::<u64>().ok().filter(|n| (lo..=hi).contains(n)).with_context(|| format!("{f} {s}: an integer {lo}..{hi}"))?)) } };
        let cu_limit = num(f_cul, 100_000, 400_000)?.map(|n| n as u32);
        let cu_price = num(f_cup, 0, 3_000_000)?;
        let sell_cu_price = num(f_scup, 0, 10_000_000)?;
        let tip = num(f_tip, 1_000, 5_000_000)?;
        let lanes = match arg(f_lanes) { None => None, Some(s) => { let l: Vec<String> = s.split([',', '+']).map(str::trim).filter(|x| !x.is_empty()).map(String::from).collect(); if l.is_empty() { bail!("{f_lanes} needs a lane name"); } Some(l) } };
        // dip62h: the creator-exit annotation (log only); "off" = not on
        let crx = match arg(D62HFLAGS[0]).as_deref() { None | Some("off") => None, Some(s) => Some(b1::CrX::parse(s).map_err(|e| anyhow::anyhow!("{} {s}: refused ({e})", D62HFLAGS[0]))?) };
        Ok(BtCfg { on, preload: arg(f_pre), allow, v, night: onoff(f_night)?, cu_limit, cu_price, tip, lanes, sell_cu_price, cap: cap_l, gcap, lim, x: xc, h: hc, fp_slots, bots, cr_state, t61: ps61::V61 { bt_cu: cu_price, ..ps61::V61::default() }, crx })
    }

    /// the start's check against the run's routes: `lanes` = (name, Some(its kind's minimum tip) for a tipped lane) of every route path
    pub fn check_routes(&self, lanes: &[(String, Option<u64>)]) -> Result<()> {
        if !self.allow { return Ok(()); }
        if let Some(ls) = &self.lanes { for l in ls { if !lanes.iter().any(|x| x.0 == *l) { bail!("--presend-live-bt-lanes: {l} is not a lane of --presend-live-routes"); } } }
        if let Some(t) = self.tip {
            for (name, min) in lanes.iter().filter(|x| self.lanes.as_ref().is_none_or(|ls| ls.contains(&x.0))) {
                if let Some(m) = min { if t < *m { bail!("--presend-live-bt-tip-lamports {t}: below lane {name}'s minimum tip {m} (name the lanes BT may use with --presend-live-bt-lanes)"); } }
            }
        }
        Ok(())
    }

    pub fn json(&self) -> serde_json::Value {
        let mut j = serde_json::json!({"bt1": self.on[0], "bt2": self.on[1], "preload": self.preload, "allow": self.allow, "start": self.v.json(), "night": self.night, "cu_limit": self.cu_limit, "cu_price": self.cu_price, "tip": self.tip,
            "lanes": self.lanes, "sell_cu_price": self.sell_cu_price, "drop_price": b1::DROP_PRICE, "max_age": b1::MAX_AGE});
        if self.x_set() { j["exits"] = serde_json::json!({"bt1": self.x[0].json(), "bt2": self.x[1].json()}); }
        if self.lim_set() { j["limits"] = serde_json::json!({"bt1": self.lim[0], "bt2": self.lim[1], "drop_price_bt1": b1::drop_of(self.lim[0]), "drop_price_bt2": b1::drop_of(self.lim[1])}); }
        if self.h_set() { j["hold"] = serde_json::json!({"bt1": self.h[0].json(), "bt2": self.h[1].json(), "fpnb_slots": self.fp_slots}); }
        if self.cr_state.is_some() { j["bt_creator_state"] = self.cr_state.clone().into(); }
        if let Some(c) = self.crx { j["crexit"] = c.json(); }
        j
    }
}

#[derive(Debug, PartialEq)]
pub struct Ctl { pub mode: [Kv<M3>; 2], pub kv: [Kv<u64>; 10], pub cut: Kv<f64>, pub night: Kv<bool>, pub errs: Vec<(&'static str, String)>,
    /// dip59: "bt1_limit" / "bt2_limit"
    pub lim: [Kv<f64>; 2],
    /// dip59: the exit keys per kind (KEY_X order; the mode as 0 timer / 1 quiet)
    pub x: [[Kv<u64>; 4]; 2],
    /// dip60: the holder keys per kind (KEY_H order); the creator ledger per kind (N, SOL); the bot-depth window
    pub h: [[Kv<f64>; 4]; 2], pub cr: [Kv<(u64, f64)>; 2], pub fps: Kv<u64>,
    /// dip62f: "bt1_size" / "bt2_size" (lamports)
    pub size: [Kv<u64>; 2] }

/// the control file's BT keys (pure: unit-tested). Err: not a JSON object (nothing changes)
pub fn ctl_parse(b: &[u8], cap: u64, gcap: u64) -> std::result::Result<Ctl, String> {
    let v: serde_json::Value = serde_json::from_slice(b).map_err(|e| format!("bad JSON: {e}"))?;
    let o = v.as_object().ok_or("not an object")?;
    let mut c = Ctl { mode: [Kv::Absent; 2], kv: [Kv::Absent; 10], cut: Kv::Absent, night: Kv::Absent, errs: Vec::new(), lim: [Kv::Absent; 2], x: [[Kv::Absent; 4]; 2], h: [[Kv::Absent; 4]; 2], cr: [Kv::Absent; 2], fps: Kv::Absent, size: [Kv::Absent; 2] };
    let present = |k: &str| o.get(k).filter(|x| !x.is_null());
    for q in 0..2 {
        if let Some(x) = present(KEY[q]) {
            match x.as_str().and_then(M3::parse) { Some(m) => c.mode[q] = Kv::Val(m), None => { c.mode[q] = Kv::Bad; c.errs.push((KEY[q], format!("\"{}\": {x} (off | log | live)", KEY[q]))); } }
        }
    }
    for (i, k) in KEYS.iter().enumerate() {
        if let Some(x) = present(k) { match check_val(i, x, cap, gcap) { Ok(n) => c.kv[i] = Kv::Val(n), Err(e) => { c.kv[i] = Kv::Bad; c.errs.push((k, e)); } } }
    }
    if let Some(x) = present(KEY_CUT) { match check_cut(x) { Ok(f) => c.cut = Kv::Val(f), Err(e) => { c.cut = Kv::Bad; c.errs.push((KEY_CUT, e)); } } }
    if let Some(x) = present(KEY_NIGHT) { match check_night(x) { Ok(f) => c.night = Kv::Val(f), Err(e) => { c.night = Kv::Bad; c.errs.push((KEY_NIGHT, e)); } } }
    for q in 0..2 { for j in 0..4 { let k = KEY_X[q][j]; if let Some(x) = present(k) { match check_x(j, k, x) { Ok(v) => c.x[q][j] = Kv::Val(v), Err(e) => { c.x[q][j] = Kv::Bad; c.errs.push((k, e)); } } } } }
    for q in 0..2 { if let Some(x) = present(KEY_CR[q]) { match b1::cr_parse(x) { Ok(v) => c.cr[q] = Kv::Val(v), Err(e) => { c.cr[q] = Kv::Bad; c.errs.push((KEY_CR[q], format!("\"{}\": {e}", KEY_CR[q]))); } } } }
    if let Some(x) = present(KEY_FPS) { match check_fps(x) { Ok(v) => c.fps = Kv::Val(v), Err(e) => { c.fps = Kv::Bad; c.errs.push((KEY_FPS, e)); } } }
    for q in 0..2 { for j in 0..4 { let k = KEY_H[q][j]; if let Some(x) = present(k) { match check_h(j, k, x) { Ok(v) => c.h[q][j] = Kv::Val(v), Err(e) => { c.h[q][j] = Kv::Bad; c.errs.push((k, e)); } } } } }
    for q in 0..2 { if let Some(x) = present(KEY_LIM[q]) { match check_lim(KEY_LIM[q], x) { Ok(f) => c.lim[q] = Kv::Val(f), Err(e) => { c.lim[q] = Kv::Bad; c.errs.push((KEY_LIM[q], e)); } } } }
    for q in 0..2 { if let Some(x) = present(KEY_SIZE[q]) { match check_size(KEY_SIZE[q], x, cap) { Ok(n) => c.size[q] = Kv::Val(n), Err(e) => { c.size[q] = Kv::Bad; c.errs.push((KEY_SIZE[q], e)); } } } }
    Ok(c)
}

// ---------------------------------------------------------------------------------------------------------------- the sender's side

/// what the sender and the main loop share for BT (the sender only reads / counts)
pub struct BtSh {
    /// the kind is live now
    pub live: [AtomicBool; 2],
    /// the newest slot the EXECUTED feed entered on the main loop (every trade of an earlier slot was processed)
    pub exec_slot: AtomicU64,
    pub open_pos: AtomicU64, pub max_pos: AtomicU64,
    /// BT's own tries-per-second cap (inside the global cap)
    pub tps: Mutex<send::TokenBucket>,
    pub sent: [AtomicU64; 2], pub dry: [AtomicU64; 2],
    pub skips: Mutex<FxHashMap<&'static str, u64>>,
    /// the per-send blocklist withheld a BT try (BT's own count)
    pub cu_limit: Option<u32>, pub cu_price: Option<u64>, pub tip: Option<u64>, pub lanes: Option<Vec<String>>,
    /// dip61: the timing / deadline / per-kind k / CU price the sender reads now (all off = dip60)
    pub t61: ps61::Sh61,
}
impl BtSh {
    pub fn new(c: &BtCfg) -> BtSh {
        BtSh { live: [AtomicBool::new(false), AtomicBool::new(false)], exec_slot: AtomicU64::new(0), open_pos: AtomicU64::new(0), max_pos: AtomicU64::new(c.v.max_positions), tps: Mutex::new(ps55_mh1::bucket(c.v.tps)),
            sent: [AtomicU64::new(0), AtomicU64::new(0)], dry: [AtomicU64::new(0), AtomicU64::new(0)], skips: Mutex::new(FxHashMap::default()), cu_limit: c.cu_limit, cu_price: c.cu_price, tip: c.tip, lanes: c.lanes.clone(),
            t61: ps61::Sh61::new(&ps61::V61 { bt_cu: c.t61.bt_cu.or(c.cu_price), ..c.t61 }, c.v.k) }
    }
    pub fn skip(&self, why: &'static str) { *self.skips.lock().unwrap().entry(why).or_default() += 1; }
    pub fn lane_ok(&self, name: &str) -> bool { self.lanes.as_ref().is_none_or(|l| l.iter().any(|x| x == name)) }
    /// a try's (CU limit, CU price, tip): BT's own values over the run's pre-send recipe (the lane's tip account always)
    pub fn fee(&self, cu_limit: u32, cu_price: u64, run_tip: Option<u64>, path_tip: Option<(Pk, u64)>) -> (u32, u64, Option<(Pk, u64)>) {
        // dip61: the CU price from the hot cell (the flag's value at the start; "bt_cu_price" then)
        (self.cu_limit.unwrap_or(cu_limit), self.t61.cu().unwrap_or(cu_price), path_tip.map(|(a, l)| (a, self.tip.unwrap_or(run_tip.unwrap_or(l)))))
    }
}

/// a live BT window as the SENDER sees it (in its SWin; kept by the main loop under the windows' lock)
#[derive(Clone)]
pub struct BtW {
    /// 0 = accounted as bt1, 1 = as bt2
    pub kind: u8,
    /// the state's slot and the armed slots lo ..= hi (hi is cut when the token trades in an armed slot; 0 = silenced)
    pub s: u64, pub lo: u64, pub hi: u64,
    /// the reference: the pool (virtual SOL, virtual tokens) after the last trade of slot s; the token's fee rate (64-bit, as the
    /// rule has it: the window's own `fr` is overwritten by every trade of an armed token)
    pub rf: (u64, u64),
    pub fr: f64,
    pub size: u64,
    /// dip59: the try's price drop (1 - limit^2 of its kind at the arm; 0.0784 = dip58)
    pub drop: f64,
    /// the order among BT windows due in one pass: BT2-armed first, then the higher score
    pub prio: (bool, i64),
    pub sh: Arc<BtSh>,
}

/// THE SENDER'S DECISION for a due BT try at the sender's slot `slot` (pure but for the shared loads; `now` mono ns):
/// Ok((spend, min tokens out, the limit price, the limit state's virtual SOL)); Err = not sent, why (BT's own not-sent counts)
pub fn att_plan(b: &BtW, slot: u64, now: u64) -> std::result::Result<(u64, u64, f64, u64), &'static str> {
    if !b.sh.live[(b.kind & 1) as usize].load(Ordering::Relaxed) { return Err("bt_not_live"); }
    if slot < b.lo || slot > b.hi { return Err("window_over"); }
    // THE STALE-REFERENCE GUARD: the executed feed must have entered this slot (the previous slot is complete on the main loop)
    // dip61: or the lead ("bt_lead_ms" 0 = never)
    if !ref_open(b, slot, now) { return Err("bt_ref_wait"); }
    if b.sh.open_pos.load(Ordering::Relaxed) >= b.sh.max_pos.load(Ordering::Relaxed) { return Err("bt_cap_positions"); }
    let Some((min_out, lim, vl)) = pl::limit_min_out(b.rf.0, b.rf.1, b.size, b.fr, b.drop) else { return Err("untradeable") };
    if !b.sh.tps.lock().unwrap().peek(now) { return Err("bt_cap_tps"); }
    Ok((b.size, min_out, lim, vl))
}

/// THE STALE-REFERENCE GUARD's view of a try for `slot` at `now`: open when the executed feed has entered the slot, or (dip61) inside
/// the lead before its expected entry
pub fn ref_open(b: &BtW, slot: u64, now: u64) -> bool {
    let ex = b.sh.exec_slot.load(Ordering::Relaxed);
    ex >= slot || b.sh.t61.lead_open(ex, slot, now, arbx::feeds::entries::SLOT_US.load(Ordering::Relaxed) * 1_000)
}

/// THE RATE RULE of a BT try (as MH1's): room ABOVE the reserve (half the burst) in its lane's bucket and in the global one
pub fn rate_ok(global: &send::TokenBucket, lane: &send::TokenBucket, now: u64) -> std::result::Result<(), &'static str> {
    if !lane.peek_n(now, 1 + ps55_mh1::reserve(lane.burst())) { return Err("bt_reserve_lane"); }
    if !global.peek_n(now, 1 + ps55_mh1::reserve(global.burst())) { return Err("bt_reserve_global"); }
    Ok(())
}

/// the lane of a BT try: the planned one, else the class's next lanes in route order; the global cap's refusal ends the search
pub fn pick(n: usize, ri0: usize, mut take: impl FnMut(usize) -> std::result::Result<(), &'static str>) -> std::result::Result<usize, &'static str> {
    let mut last = "no_route";
    for k in 0..n {
        let j = (ri0 + k) % n;
        match take(j) { Ok(()) => return Ok(j), Err(e) if e == "rate_global" || e == "bt_reserve_global" => return Err(e), Err(e) => last = e }
    }
    Err(last)
}

/// THE ORDER of a sender pass's due tries with a BT window among them: T2 / re-arm / PD7 first in their order (rank 0), then
/// BT (rank 1: BT2-armed first, the higher score, the fewer tries so far), then MH1 (rank 2: its own order)
pub fn order_due<T>(due: &mut [T], key: impl Fn(&T) -> (u8, u64, u64)) { due.sort_by_key(|w| key(w)); }
/// a BT window's order key
pub fn due_key(b: &BtW, n: u32) -> (u8, u64, u64) { (1, ((!b.prio.0) as u64) << 62 | (i64::MAX - b.prio.1) as u64 >> 2, n as u64) }

// ---------------------------------------------------------------------------------------------------------------- the bt thread

pub enum Msg {
    /// the executed feed entered `slot`
    Clock { slot: u64, t_ns: u64, wait_ms: f32 },
    /// dip60: with the creator the create named (None: unknown)
    Create { mint: Pk, slot: u64, creator: Option<Pk> },
    Trade(b1::Tr),
    Note(Box<(Pk, u64, b1::Note)>),
    OurFill { mint: Pk, slot: u64, kind: &'static str },
    Set(b1::P),
    Model(Box<(Option<b1::Model>, b1::Bt1, f64)>),
    /// dip59: the entry limits per kind (and: the records name them)
    Lim([f64; 2], bool),
    /// dip60: the holder skip per kind, the bot-depth window (and: the records name it)
    Hold([b1::HCfg; 2], u64, bool),
    /// dip60: the FP-NOBOT cohort (a reload); one creator's BT ledger now
    Bots(FxHashSet<Pk>),
    Led(Pk, (u64, i64)),
    /// dip62h: the creator-exit annotation now (None = off)
    CrX(Option<b1::CrX>),
    Stop(crossbeam_channel::Sender<serde_json::Value>),
}

/// what the status line reads of the thread's state (copied by the thread once per slot)
#[derive(Clone, Default)]
pub struct Snap { pub cnt: b1::Cnt, pub tokens: usize, pub wins: usize, pub papers: usize, pub recs: u64 }

/// THE WORK (the bt thread; inline in the tests)
pub struct Work {
    pub core: b1::Core,
    out: crossbeam_channel::Sender<Out>,
    up: crossbeam_channel::Sender<b1::Up>,
    hour: (String, serde_json::Value),
    snap: Arc<Mutex<Snap>>,
    pub recs: u64,
    built: f64,
}

/// the hourly record's key "MM-DD HH" (PKT, 24 h)
fn pkt_hour(ns: u64) -> String { let (mon, day, h, _) = ps56_wf1::pkt_parts(ns / 1_000_000_000); format!("{mon:02}-{day:02} {h:02}") }
fn unix_now() -> u64 { std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs()) }
fn r6(x: f64) -> f64 { (x * 1e6).round() / 1e6 }

pub const SEQ: [&str; 3] = ["bt1", "bt2", "either"];

/// the counters as a record's body
pub fn cnt_json(c: &b1::Cnt, p: &b1::P) -> serde_json::Value { cnt_json_at(c, p, None) }
/// dip59: with `lim` (the limits per kind, once one is not 0.96): every sequence also at the reference limit 0.96 ("at_096")
pub fn cnt_json_at(c: &b1::Cnt, p: &b1::P, lim: Option<[f64; 2]>) -> serde_json::Value {
    let mut j = serde_json::json!({"trades": c.trades, "states": c.states, "armed_states": c.armed_states, "slots": c.slots, "slots_armed": c.slots_armed,
        "at_once": {"max": c.at_once_max, "cap": p.max_windows, "over_cap_slots": c.over_cap_slots, "over_cap_token_slots": c.over_cap_token_slots},
        "late": c.late, "late_old": c.late_old, "nonstd": c.nonstd, "untradeable": c.untradeable, "win_recs": c.win_recs, "paper_recs": c.paper_recs, "plans": c.plans, "cancels": c.cancels,
        "k": p.k, "try_fee": p.fail_fee, "trip_fee": b1::TRIP_FEE, "size": p.size, "exit_slots": p.exit_slots});
    for (q, name) in SEQ.iter().enumerate() {
        let s = &c.seq[q];
        let rows: Vec<serde_json::Value> = b1::ROWS.iter().enumerate().map(|(r, row)| serde_json::json!({"row": if *row < 0 { serde_json::json!("next") } else { serde_json::json!(row) },
            "fills_035": s.fills[r][0], "sum_035": r6(s.pnl[r][0]), "stress_035": r6(s.stress[r][0]), "net_035": r6(s.net(r, 0, p.fail_fee)),
            "fills_05": s.fills[r][1], "sum_05": r6(s.pnl[r][1]), "stress_05": r6(s.stress[r][1]), "net_05": r6(s.net(r, 1, p.fail_fee))})).collect();
        j[*name] = serde_json::json!({"windows": s.windows, "armed_slots": s.armed_slots, "tries": s.tries, "bill": r6(s.tries as f64 * p.fail_fee as f64 / 1e9), "dumps": s.dumps, "blocked_pos": s.blocked_pos,
            "ends": serde_json::Value::Object(b1::ENDS.iter().enumerate().map(|(i, e)| (e.to_string(), s.ends[i].into())).collect()), "gap": {"first": s.gap[0], "second": s.gap[1]},
            "other": s.other, "other_fills": s.other_fills, "other_pnl": r6(s.other_pnl), "rows": rows});
        if lim.is_some() {
            let x = &s.r96;
            let rows: Vec<serde_json::Value> = b1::ROWS.iter().enumerate().map(|(r, row)| serde_json::json!({"row": if *row < 0 { serde_json::json!("next") } else { serde_json::json!(row) },
                "fills_035": x.fills[r][0], "sum_035": r6(x.pnl[r][0]), "stress_035": r6(x.stress[r][0]), "net_035": r6(x.net(r, 0, s.tries, p.fail_fee)),
                "fills_05": x.fills[r][1], "sum_05": r6(x.pnl[r][1]), "stress_05": r6(x.stress[r][1]), "net_05": r6(x.net(r, 1, s.tries, p.fail_fee))})).collect();
            j[*name]["at_096"] = serde_json::json!({"dumps": x.dumps, "rows": rows});
        }
        // dip60: the holder skip's windows and their +20 cells at the run's size (only once one was skipped)
        if !s.hskip.zero() {
            let h = &s.hskip;
            j[*name]["hskip"] = serde_json::json!({"windows": {"bt_holder": h.windows[0], "bt_bundle": h.windows[1], "bt_age": h.windows[2], "bt_fpnb": h.windows[3], "bt_cr_loss": h.windows[4]}, "dumps": h.dumps, "fills_20": h.fills, "sum_20": r6(h.pnl), "stress_20": r6(h.stress),
                "net_20": r6(h.pnl - h.fills as f64 * b1::TRIP_FEE as f64 / 1e9)});
        }
    }
    if let Some(l) = lim { j["limits"] = serde_json::json!({"bt1": l[0], "bt2": l[1]}); }
    j
}

/// now - was, number by number (an hour's share of the run's counters); "max" / "cap" / settings keep the newer value
fn jdiff(now: &serde_json::Value, was: &serde_json::Value) -> serde_json::Value {
    match (now, was) {
        (serde_json::Value::Object(a), serde_json::Value::Object(b)) => serde_json::Value::Object(a.iter().map(|(k, v)| {
            let keep = matches!(k.as_str(), "max" | "cap" | "k" | "try_fee" | "trip_fee" | "size" | "exit_slots" | "row" | "limits");
            (k.clone(), if keep { v.clone() } else { jdiff(v, b.get(k).unwrap_or(&serde_json::Value::Null)) })
        }).collect()),
        (serde_json::Value::Array(a), serde_json::Value::Array(b)) => serde_json::Value::Array(a.iter().enumerate().map(|(i, v)| jdiff(v, b.get(i).unwrap_or(&serde_json::Value::Null))).collect()),
        (serde_json::Value::Number(a), serde_json::Value::Number(b)) => match (a.as_u64(), b.as_u64()) { (Some(x), Some(y)) => x.saturating_sub(y).into(), _ => serde_json::json!(r6(a.as_f64().unwrap_or(0.0) - b.as_f64().unwrap_or(0.0))) },
        _ => now.clone(),
    }
}

impl Work {
    pub fn new(core: b1::Core, out: crossbeam_channel::Sender<Out>, up: crossbeam_channel::Sender<b1::Up>, snap: Arc<Mutex<Snap>>, built: f64) -> Work {
        Work { core, out, up, hour: (String::new(), serde_json::Value::Null), snap, recs: 0, built }
    }

    pub fn handle(&mut self, m: Msg) -> bool {
        match m {
            Msg::Clock { slot, t_ns, wait_ms } => {
                self.roll(arbx::feeds::clock::now_ns());
                self.core.clock(slot, t_ns, wait_ms as f64);
                self.flush();
                if let Ok(mut s) = self.snap.lock() { *s = Snap { cnt: self.core.cnt.clone(), tokens: self.core.tokens(), wins: self.core.windows_open(), papers: self.core.papers_open(), recs: self.recs }; }
            }
            Msg::Create { mint, slot, creator } => self.core.create_by(mint, slot, creator),
            Msg::Trade(tr) => { self.core.trade(&tr); if !self.core.ups.is_empty() || !self.core.out.is_empty() { self.flush(); } }
            Msg::Note(b) => { let (mint, s, n) = *b; self.core.note(&mint, s, n); }
            Msg::OurFill { mint, slot, kind } => self.core.our_fill(&mint, slot, kind),
            Msg::Set(p) => { self.core.set(p); self.flush(); }
            Msg::Model(b) => { let (m, bt1, built) = *b; self.core.set_model(m, bt1); self.built = built; }
            Msg::Lim(l, show) => self.core.set_lim(l, show),
            Msg::Hold(h, fps, show) => { self.core.set_hold(h, show); self.core.set_fp_slots(fps); }
            Msg::Bots(b) => self.core.set_bots(b),
            Msg::Led(c, v) => self.core.set_led(c, v),
            Msg::CrX(c) => self.core.set_crx(c),
            Msg::Stop(ack) => {
                self.core.finish();
                self.flush();
                self.hour_rec();
                let _ = ack.send(self.totals());
                return false;
            }
        }
        true
    }

    fn roll(&mut self, now: u64) {
        let hk = pkt_hour(now);
        if self.hour.0 == hk { return; }
        if self.hour.0.is_empty() { self.hour = (hk, self.cj()); return; }
        self.hour_rec();
        self.hour = (hk, self.cj());
    }

    fn flush(&mut self) {
        for u in self.core.take_ups() { let _ = self.up.send(u); }
        if self.core.out.is_empty() { return; }
        let now = arbx::feeds::clock::now_ns();
        for mut j in self.core.take() {
            j["t"] = now.into();
            self.recs += 1;
            let _ = self.out.send(Out::Rec(j));
        }
    }

    fn model_age_h(&self) -> Option<f64> { (self.built > 0.0).then(|| ((unix_now() as f64 - self.built) / 3600.0 * 100.0).round() / 100.0) }

    /// the counters' body (dip59: with the reference limit's paper once a limit is not 0.96)
    fn cj(&self) -> serde_json::Value { cnt_json_at(&self.core.cnt, &self.core.p, self.core.show.then_some(self.core.lim)) }
    fn hour_rec(&mut self) {
        if self.hour.0.is_empty() { return; }
        let now = self.cj();
        let mut j = jdiff(&now, &self.hour.1);
        if j["slots"] == 0 && j["trades"] == 0 { return; }
        j["ev"] = "presend_live_bt_hour".into(); j["kind"] = "bt".into(); j["hour_pkt"] = self.hour.0.clone().into(); j["t"] = arbx::feeds::clock::now_ns().into();
        j["tokens"] = self.core.tokens().into(); j["on"] = serde_json::json!({"bt1": self.core.p.on[0], "bt2": self.core.p.on[1]}); j["cut"] = self.core.p.cut.into(); j["model_age_h"] = self.model_age_h().into();
        self.hour.1 = now;
        let _ = self.out.send(Out::Rec(j));
    }
    pub fn totals(&self) -> serde_json::Value {
        let mut j = self.cj();
        j["tokens"] = self.core.tokens().into(); j["records"] = self.recs.into(); j["model_age_h"] = self.model_age_h().into();
        j["tracker"] = serde_json::json!({"trades": self.core.track.n_trades, "past_age": self.core.track.n_old, "tokens_dropped": self.core.track.n_dropped});
        j
    }
}

// ---------------------------------------------------------------------------------------------------------------- the preload

/// the preload at the start / after a change of its file
pub struct Loaded { pub bt1: b1::Bt1, pub model: Option<b1::Model>, pub cut: f64, pub built: f64, pub json: serde_json::Value, pub lines: Vec<String>,
    /// why BT2 cannot run (None: it can)
    pub no_model: Option<&'static str> }

/// read and judge the preload at `now_unix` (pure but for the file read: unit-tested on files)
pub fn load_preload(path: Option<&str>, now_unix: u64) -> Loaded {
    let none = |why: String, code: &'static str| Loaded { bt1: b1::Bt1::V1, model: None, cut: 0.01, built: 0.0, json: serde_json::json!({"preload": path, "ok": false, "err": why, "bt2": code, "bt1": b1::Bt1::V1}),
        lines: vec![format!("BT PRELOAD REFUSED ({why}): BT2 does NOT run in this run ({code}); BT1 runs on the built-in numbers (bs15 >= 4, ss5 >= 0.75, nb2 >= 6, nb150 <= 180); the other kinds are not affected")], no_model: Some(code) };
    let Some(p) = path else { return none("no --presend-live-bt-preload".into(), "bt2_no_model") };
    let txt = match std::fs::read_to_string(p) { Ok(t) => t, Err(e) => return none(format!("{p}: {e}"), "bt2_no_model") };
    let pre = match b1::preload_json(&txt) { Ok(x) => x, Err(e) => return none(format!("{p}: {e}"), "bt2_bad_preload") };
    let age_h = (now_unix as f64 - pre.built) / 3600.0;
    let bt1 = pre.bt1.unwrap_or(b1::Bt1::V1);
    let body = format!("built {} ({:.1} h ago) | last slot {} | fit days {} ({}..{}), {} rows | {} trees, {} inputs, cut {} | BT1 numbers {}: bs15 >= {}, ss5 >= {}, nb2 >= {}, nb150 <= {}",
        pre.built_pkt, age_h, pre.last_slot, pre.fit_days.len(), pre.fit_days.first().map_or("?", |s| s.as_str()), pre.fit_days.last().map_or("?", |s| s.as_str()), pre.rows, pre.trees, pre.features.len(), pre.cut,
        if pre.bt1.is_some() { "from the preload" } else { "BUILT-IN (the preload's are missing / unusable)" }, bt1.bs15_min, bt1.ss5_min, bt1.nb2_min, bt1.nb150_max);
    let mut json = serde_json::json!({"preload": p, "ok": pre.model.is_some(), "built": pre.built, "built_pkt": pre.built_pkt, "age_h": (age_h * 100.0).round() / 100.0, "last_slot": pre.last_slot, "fit_days": pre.fit_days, "rows": pre.rows,
        "features": pre.features, "trees": pre.trees, "cut": pre.cut, "bt1": bt1, "bt1_from_preload": pre.bt1.is_some(), "selftest": {"rows": pre.selftest_n, "max_diff": pre.selftest_max}});
    let mut lines = Vec::new();
    let no_model = match (&pre.model, &pre.model_err) {
        (Some(_), _) => {
            lines.push(format!("BT PRELOAD OK | {body} | self-test {} rows, largest difference {:.1e}", pre.selftest_n, pre.selftest_max));
            if age_h > MODEL_MAX_AGE_H { lines.push(format!("BT PRELOAD WARNING: the model is {age_h:.1} h old (> {MODEL_MAX_AGE_H} h): BT2 runs in LOG only; \"bt2\": \"live\" is refused until a fresh preload is in place")); }
            None
        }
        (None, Some((code, why))) => {
            json["bt2"] = (*code).into(); json["err"] = why.clone().into();
            lines.push(format!("BT PRELOAD: THE BT2 MODEL IS REFUSED ({code}: {why}): BT2 stays OFF in this run; BT1 is not affected | {body}"));
            Some(*code)
        }
        (None, None) => Some("bt2_bad_preload"),
    };
    Loaded { bt1, cut: pre.cut, built: pre.built, model: pre.model, json, lines, no_model }
}

// ---------------------------------------------------------------------------------------------------------------- the main loop's side

/// an armed live window (the main loop's): the state it stands on now
struct LiveW { mint: Pk, kind: usize, s: u64, idx: u32, lo: u64, hi: u64, hi_max: u64, rf: (u64, u64), lim: f64,
    /// dip59: the limit (curve fraction) `lim` stands for
    frac: f64,
    /// dip61: the most deadline slots a try of this window can have carried (0 = dip60: the armed slot itself)
    dl: u64 }

/// a crossed state of a live window (its comparison record)
struct Unit { s: u64, arm: [bool; 2], score: Option<f64>, rf: (u64, u64), cross: Option<(u64, u32, Pk, u64)>, lands: Vec<serde_json::Value>, paper: Option<serde_json::Value>, at: Instant, fill: bool,
    /// dip59: the limit (curve fraction) of the state
    lim: f64,
    /// dip60: the crossing trade's SOL and tokens (the fill record's log-only `cross_sell`)
    xs: Option<(u64, u64)> }

/// a live window's story
struct Story {
    mint: Pk, kind: usize, t_arm: u64, size: u64, k: u64, exit_slots: u64, states: u32, sent: u32, results: std::collections::BTreeMap<String, u32>,
    /// dip59: the limit (curve fraction) of the state it stands on now; the exit of its kind (at the arm / the last update)
    lim: f64, x: XCfg,
    cur: (u64, [bool; 2], Option<f64>, (u64, u64)),
    /// dip60: the holders at the state it stands on now; its realized result is in the creator ledger
    h: b1::Hold, led: bool,
    /// the last states this window stood on: (state slot, reference)
    refs: VecDeque<(u64, (u64, u64))>,
    units: Vec<Unit>,
    end: Option<&'static str>, ended: Option<Instant>,
    fill: Option<serde_json::Value>, exit: Option<serde_json::Value>, close: Option<serde_json::Value>, closed: Option<Instant>, realized: Option<i64>,
    /// dip61: the slot+1 shadow already counted a would-fill of this window
    dl1w: bool,
}

impl Story {
    /// the state (its slot, its reference) an armed slot `d` belongs to: the newest one before `d`, at most 2 slots back
    fn ref_of(&self, d: u64) -> Option<(u64, (u64, u64))> { self.refs.iter().rev().find(|x| x.0 < d && d <= x.0 + 2).copied() }
}

/// the slot of the crossing sell a try belongs to: the one of the slot it was signed for; else (dip61, `land` = Some only for a try
/// whose deadline was later than its armed slot and that landed) the one of the slot it landed in. None: no such crossing seen
fn unit_slot(s: &Story, sign: u64, land: Option<u64>) -> Option<u64> {
    let has = |x: u64| s.units.iter().any(|u| u.cross.is_some_and(|c| c.0 == x));
    if has(sign) { return Some(sign); }
    land.filter(|l| *l > sign && has(*l))
}

#[derive(Default)]
struct Stats {
    plans: u64, armed: u64, updates: u64, skips: FxHashMap<&'static str, u64>, ends: FxHashMap<&'static str, u64>, crossed: u64,
    landed: std::collections::BTreeMap<String, u64>, per_path: std::collections::BTreeMap<String, [u64; 3]>,
    fills: u64, late_fills: u64, fee_failed: u64, fee_fills: u64, tips: u64, exits: FxHashMap<&'static str, u64>, closed: u64, unsold: u64,
    realized: i64, realized_n: u64, est: i64, wins: u64, cmp: u64, trips: u64,
    /// live fills in the dump's slot / later; their tx-index distance behind the dump
    same_slot: u64, later_slot: u64, pos_sum: u64, pos_n: u64,
    /// paper row-20 cells of the windows that crossed while live (fills, P&L): the catch-rate denominator
    paper_fills: u64, paper_pnl: f64,
    /// dip61: the slot+1 shadow of the landed tries
    dl1: ps61::Dl1,
}

/// the probe's BT state (None without --presend-live-bt1 / -bt2 on)
pub struct Bt {
    pub cfg: BtCfg,
    pub v: Vals,
    pub cut_key: Option<f64>,
    pub night: bool,
    /// per kind: its flag is on; its mode; a "live" held at log (the start's / a budget's / the model's age)
    pub mode: [M3; 2],
    pub latch: [Option<&'static str>; 2],
    live_since: [Option<Instant>; 2],
    /// tests: minutes of live time added (the time limit without waiting)
    pub test_live_min: u64,
    /// BT2 cannot run (no usable model): the code
    pub no_model: Option<&'static str>,
    pub built: f64,
    pre_cut: f64,
    loaded: serde_json::Value, loaded_lines: Vec<String>,
    pre_ctl: Option<(Option<std::time::SystemTime>, Instant)>,
    /// the tokens followed: seen created, <= MAX_AGE slots old (their launch accounts as the engine had them at the create)
    young: FxHashMap<Pk, (u64, Option<Launch>)>, young_q: VecDeque<(u64, Pk)>,
    tx: Option<crossbeam_channel::Sender<Msg>>,
    /// the tests' inline worker (no thread)
    pub inline: Option<Work>,
    snap: Arc<Mutex<Snap>>,
    up_rx: crossbeam_channel::Receiver<b1::Up>,
    /// the executed feed's newest slot; when our own slot clock entered the newest slots (slot, mono ns)
    exec_clock: u64, slot_now: u64, slot_t: VecDeque<(u64, u64)>,
    pub fed: u64, pub dropped: u64,
    ctl: Option<(String, Option<std::time::SystemTime>, Instant)>,
    ctl_errors: u64, ctl_changes: u64,
    // ---- live
    pub sh: Arc<BtSh>,
    wins: FxHashMap<u64, LiveW>, by_mint: FxHashMap<Pk, u64>,
    ids: FxHashMap<u64, Story>, ids_q: VecDeque<u64>, pend: VecDeque<u64>,
    own_atas: FxHashSet<Pk>,
    rz_tx: crossbeam_channel::Sender<(u64, i64)>, rz_rx: crossbeam_channel::Receiver<(u64, i64)>,
    st: [Stats; 2],
    notes: u64,
    started: bool,
    /// dip59: the entry limits per kind now (the start flags, then the hot keys); `show_lim`: one is or was not 0.96 (the records
    /// name the limits from then on)
    pub lim: [f64; 2],
    pub show_lim: bool,
    /// dip59: the exit per kind now; `show_x`: one is or was not the default; the open / just closed positions' exit tracks
    pub x: [XCfg; 2],
    pub show_x: bool,
    /// dip60: the holder skip per kind now (the start flags, then the hot keys); `show_h`: one is or was set
    pub h: [b1::HCfg; 2],
    pub show_h: bool,
    /// dip62f: the per-kind size keys now (None = bt_size); `show_size`: one is or was set
    pub size_k: [Option<u64>; 2],
    pub show_size: bool,
    /// dip60 (btfilt2): the bot-depth window now; the FP-NOBOT list (size, meta, file time, last check); the BT creator ledger (dirty,
    /// unusable file = never written, the last save)
    pub fp_slots: u64,
    pub bots_n: usize, bots_meta: serde_json::Value, bots_ctl: Option<(Option<std::time::SystemTime>, Instant)>,
    pub led: FxHashMap<Pk, (u64, i64)>, led_dirty: bool, led_bad: Option<String>, led_saved: Option<Instant>, pub led_saves: u64,
    xq: Vec<Xq>,
    pub x_quiet_sells: [u64; 2], pub x_shadows: u64,
    /// dip61: the slot+1 shadow's counts as last written (presend_live_bt_dl1: every 10 min while they move, and at the end)
    dl1_last: [ps61::Dl1; 2], dl1_at: Option<Instant>,
}

/// dip59: a live BT position's exit track (both exits, whatever the mode; the quiet sell when the mode is quiet)
#[derive(Clone, Debug)]
struct Xq { w: u64, mint: Pk, kind: usize, x: XCfg, exit_slots: u64, land: u64, land_vsol: u64,
    /// the newest slot with a buy of the token (ours excluded; the fill slot at the start); the curve after its newest trade
    last_buy: u64, vsol: u64,
    /// when each exit decides (the executed feed's slot, the curve then); the quiet one: "quiet" or "cap"
    timer: Option<(u64, u64)>, quiet: Option<(u64, u64, &'static str)>,
    open: bool, sold: Option<(&'static str, u64)> }

/// dip59 THE QUIET RULE (pure): the executed feed entered slot `n`; the position filled in `land`; `last_buy` = the newest slot with a
/// buy (ours excluded). -> fires now
pub fn quiet_due(x: &XCfg, n: u64, land: u64, last_buy: u64) -> bool {
    let Some(c) = n.checked_sub(1) else { return false };
    let lo = (c + 1).saturating_sub(x.q);
    c > land && c - land >= x.min_hold && lo > land && last_buy < lo
}

impl Bt {
    pub fn open(cfg: &BtCfg, out: &crossbeam_channel::Sender<Out>, thread: bool) -> Bt { Bt::open_at(cfg, out, thread, unix_now()) }
    pub fn open_at(cfg: &BtCfg, out: &crossbeam_channel::Sender<Out>, thread: bool, now_unix: u64) -> Bt {
        let l = load_preload(cfg.preload.as_deref(), now_unix);
        let p = b1::P { on: [cfg.on[0], cfg.on[1] && l.no_model.is_none()], cut: l.cut, k: cfg.v.k, size: cfg.v.size, exit_slots: cfg.v.exit_slots, max_windows: cfg.v.max_windows, fail_fee: b1::FAIL_FEE };
        let mut core = b1::Core::new(p, l.bt1, l.model);
        core.set_lim(cfg.lim, false);
        core.set_hold(cfg.h, false);
        core.set_fp_slots(cfg.fp_slots);
        core.set_crx(cfg.crx);
        // dip60 (btfilt2): the FP-NOBOT cohort (nfp100 on every arm; the bot gate) and the BT creator ledger (its state file; missing = empty)
        let (mut bots_n, mut bots_meta, mut bots_ctl) = (0usize, serde_json::Value::Null, None);
        if let Some(p) = cfg.bots.as_ref() {
            bots_ctl = Some((std::fs::metadata(p).and_then(|m| m.modified()).ok(), Instant::now()));
            match bots_load(p) { Ok((set, m)) => { bots_n = set.len(); bots_meta = m; core.set_bots(set); } Err(e) => bots_meta = serde_json::json!({"err": e}) }
        }
        let (mut led, mut led_bad) = (FxHashMap::default(), None);
        if let Some(p) = cfg.cr_state.as_ref() {
            match std::fs::read(p) {
                Ok(b) => match led_parse(&b) { Ok(m) => led = m, Err(e) => led_bad = Some(format!("{p}: {e}")) },
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
                Err(e) => led_bad = Some(format!("{p}: {e}")),
            }
        }
        for (c, v) in led.iter() { core.set_led(*c, *v); }
        let snap = Arc::new(Mutex::new(Snap::default()));
        let (utx, up_rx) = crossbeam_channel::unbounded::<b1::Up>();
        let work = Work::new(core, out.clone(), utx, snap.clone(), l.built);
        let (tx, inline) = if thread {
            let (tx, rx) = crossbeam_channel::bounded::<Msg>(QUEUE);
            let mut w = work;
            std::thread::Builder::new().name("bt".into()).spawn(move || poll_loop(rx, move |m| w.handle(m))).expect("bt thread");
            (Some(tx), None)
        } else { (None, Some(work)) };
        let (rz_tx, rz_rx) = crossbeam_channel::unbounded();
        let m = |q: usize| if cfg.on[q] && (q == 0 || l.no_model.is_none()) { M3::Log } else { M3::Off };
        Bt { cfg: cfg.clone(), v: cfg.v, cut_key: None, night: cfg.night, mode: [m(0), m(1)], latch: [None; 2], live_since: [None; 2], test_live_min: 0, no_model: l.no_model, built: l.built, pre_cut: l.cut, loaded: l.json,
            loaded_lines: l.lines, pre_ctl: None, young: FxHashMap::default(), young_q: VecDeque::new(), tx, inline, snap, up_rx, exec_clock: 0, slot_now: 0, slot_t: VecDeque::new(), fed: 0, dropped: 0, ctl: None, ctl_errors: 0,
            ctl_changes: 0, sh: Arc::new(BtSh::new(cfg)), wins: FxHashMap::default(), by_mint: FxHashMap::default(), ids: FxHashMap::default(), ids_q: VecDeque::new(), pend: VecDeque::new(), own_atas: FxHashSet::default(), rz_tx, rz_rx,
            st: [Stats::default(), Stats::default()], notes: 0, started: false, lim: cfg.lim, show_lim: cfg.lim_set(), x: cfg.x, show_x: cfg.x_set(), h: cfg.h, show_h: cfg.h_set(), size_k: [None; 2], show_size: false, fp_slots: cfg.fp_slots, bots_n, bots_meta, bots_ctl, led, led_dirty: false, led_bad, led_saved: None, led_saves: 0, xq: Vec::new(), x_quiet_sells: [0; 2], x_shadows: 0, dl1_last: [ps61::Dl1::default(); 2], dl1_at: None }
    }
    /// tests: a queue of `cap` messages that nothing drains (the drop-and-count path)
    #[cfg(test)]
    pub fn test_stuck_queue(&mut self, cap: usize) -> crossbeam_channel::Receiver<Msg> {
        let (tx, rx) = crossbeam_channel::bounded::<Msg>(cap);
        self.tx = Some(tx); self.inline = None;
        rx
    }
    /// tests: the next tick re-reads the preload file whatever its time stamp
    #[cfg(test)]
    pub fn test_force_preload_check(&mut self) { self.pre_ctl = Some((None, Instant::now() - Duration::from_secs(11))); }
    /// tests: a message straight to the bt thread / the thread's next message for the main loop
    #[cfg(test)]
    pub fn test_send(&mut self, m: Msg) { self.send(m) }
    #[cfg(test)]
    pub fn test_up(&self, wait: Duration) -> Option<b1::Up> { self.up_rx.recv_timeout(wait).ok() }
    #[cfg(test)]
    pub fn test_snap(&self) -> Snap { self.snap.lock().map(|s| s.clone()).unwrap_or_default() }
    pub fn tokens(&self) -> usize { self.young.len() }
    pub fn is_win(&self, w: u64) -> bool { self.ids.contains_key(&w) }
    /// a live window's accounting kind ("bt1" / "bt2"); None: not a BT window
    pub fn kind_of(&self, w: u64) -> Option<&'static str> { self.ids.get(&w).map(|s| KEY[s.kind]) }
    pub fn armed_now(&self) -> usize { self.wins.len() }
    pub fn st_armed(&self, q: usize) -> u64 { self.st[q].armed }
    pub fn st_updates(&self, q: usize) -> u64 { self.st[q].updates }
    pub fn pend_len(&self) -> usize { self.pend.len() }
    pub fn fills(&self, q: usize) -> u64 { self.st[q].fills }
    pub fn fee_failed(&self, q: usize) -> u64 { self.st[q].fee_failed }
    pub fn realized(&self, q: usize) -> (i64, i64, u64) { (self.st[q].realized, self.st[q].est, self.st[q].realized_n) }
    pub fn trips(&self, q: usize) -> u64 { self.st[q].trips }
    pub fn skips(&self, q: usize) -> &FxHashMap<&'static str, u64> { &self.st[q].skips }
    pub fn ends(&self, q: usize) -> &FxHashMap<&'static str, u64> { &self.st[q].ends }
    pub fn model_age_h(&self) -> Option<f64> { (self.built > 0.0).then(|| (unix_now() as f64 - self.built) / 3600.0) }
    /// dip62f: kind `k`'s live size now: its own key, else bt_size (the start flag when that is absent too)
    pub fn size_of(&self, k: usize) -> u64 { self.size_k[k & 1].unwrap_or(self.v.size) }
    /// the cut in force
    pub fn cut(&self) -> f64 { self.cut_key.unwrap_or(self.pre_cut) }
    fn p(&self) -> b1::P {
        b1::P { on: [self.mode[0] != M3::Off, self.mode[1] != M3::Off && self.no_model.is_none()], cut: self.cut(), k: self.v.k, size: self.v.size, exit_slots: self.v.exit_slots, max_windows: self.v.max_windows, fail_fee: b1::FAIL_FEE }
    }
    #[inline]
    /// dip62h: the creator-exit annotation now (None = off), to the thread
    pub fn set_crx(&mut self, c: Option<b1::CrX>) { self.send(Msg::CrX(c)) }
    fn send(&mut self, m: Msg) {
        match (&self.tx, self.inline.as_mut()) {
            (Some(tx), _) => { if tx.try_send(m).is_err() { self.dropped += 1; } }
            (None, Some(w)) => { w.handle(m); }
            _ => {}
        }
    }
    /// the budget of kind `q` reached now, if any
    pub fn budget_hit(&self, q: usize) -> Option<(&'static str, String)> {
        let (v, s) = (&self.v, &self.st[q]);
        if s.fills >= v.max_fills { return Some(("max_fills", format!("{} fills >= {}", s.fills, v.max_fills))); }
        if s.fee_failed >= v.fee_budget { return Some(("fee_budget", format!("failed-try fees {:.6} SOL >= {:.6}", s.fee_failed as f64 / 1e9, v.fee_budget as f64 / 1e9))); }
        let loss = -(s.realized.min(s.est));
        if loss >= v.loss_cap as i64 { return Some(("loss_cap", format!("realized {:+.6} SOL (estimate {:+.6}) <= -{:.6}", s.realized as f64 / 1e9, s.est as f64 / 1e9, v.loss_cap as f64 / 1e9))); }
        if v.minutes > 0 { if let Some(t) = self.live_since[q] { let m = t.elapsed().as_secs() / 60 + self.test_live_min; if m >= v.minutes { return Some(("time_limit", format!("{m} min live >= {}", v.minutes))); } } }
        if q == 1 && self.model_age_h().is_some_and(|h| h > MODEL_MAX_AGE_H) { return Some(("model_age", format!("the model is {:.1} h old (> {MODEL_MAX_AGE_H} h)", self.model_age_h().unwrap_or(0.0)))); }
        None
    }
}

/// the bt thread's loop: it POLLS the queue (see ps56_wf1::poll_loop: a parked receiver would cost every send a wake-up)
pub fn poll_loop(rx: crossbeam_channel::Receiver<Msg>, mut f: impl FnMut(Msg) -> bool) {
    loop {
        match rx.try_recv() {
            Ok(m) => { if !f(m) { break; } }
            Err(crossbeam_channel::TryRecvError::Empty) => std::thread::sleep(Duration::from_micros(250)),
            Err(crossbeam_channel::TryRecvError::Disconnected) => break,
        }
    }
}

fn sorted(m: &FxHashMap<&'static str, u64>) -> String {
    let mut v: Vec<(&&str, &u64)> = m.iter().collect();
    v.sort();
    v.iter().map(|(k, n)| format!("{k} {n}")).collect::<Vec<_>>().join(", ")
}
fn map_json(m: &FxHashMap<&'static str, u64>) -> serde_json::Value { serde_json::Value::Object(m.iter().map(|(k, v)| (k.to_string(), serde_json::json!(v))).collect()) }

impl PsLive {
    /// window `w` is a live BT window (armed, ended, or its position open)
    #[inline]
    pub(super) fn bt_w(&self, w: u64) -> bool { self.bt.as_ref().is_some_and(|d| d.is_win(w)) }
    /// its accounting kind ("bt1" / "bt2")
    pub(super) fn bt_kind(&self, w: u64) -> Option<&'static str> { self.bt.as_ref().and_then(|d| d.ids.get(&w)).map(|s| KEY[s.kind]) }
    pub(super) fn bt_spend(&self, w: u64) -> Option<u64> { self.bt.as_ref().and_then(|d| d.ids.get(&w)).map(|s| s.size) }
    /// a BT position's exit: (its slot timer, no ms timer) and its wall-clock backstop (ms); None: not a BT window
    /// dip59: a quiet-exit position's slot timer is its cap (the quiet sell itself goes from bt_xq_clock)
    pub(super) fn bt_exit(&self, w: u64) -> Option<(u64, u64)> { self.bt.as_ref().and_then(|d| d.ids.get(&w)).map(|s| (if s.x.quiet { s.x.cap } else { s.exit_slots }, 0)) }
    pub(super) fn bt_wall(&self, w: u64) -> Option<u64> { self.bt.as_ref().and_then(|d| d.ids.get(&w)).map(|s| ps43::st::wall_ms(if s.x.quiet { s.x.cap } else { s.exit_slots }, self.d43.deadman_live)) }
    /// a BT position's sell options: its own CU price when --presend-live-bt-sell-cu-price-micro is given (None: the run's sell)
    pub(super) fn bt_sell_x(&self) -> Option<SellX> { self.bt.as_ref().and_then(|d| d.cfg.sell_cu_price).map(|p| SellX { keep: 0, cu_price: Some(p), lot: 0 }) }
    /// the realized record's tag of a BT window: (kind, the record's field, its value)
    pub(super) fn bt_tag(&self, w: u64) -> Option<(&'static str, &'static str, serde_json::Value)> {
        let s = self.bt.as_ref()?.ids.get(&w)?;
        Some((KEY[s.kind], "bt", serde_json::json!({"slot": s.cur.0, "arm": {"bt1": s.cur.1[0], "bt2": s.cur.1[1]}, "score": s.cur.2, "states": s.states})))
    }
    pub(super) fn bt_rz(&self, w: u64) -> Option<crossbeam_channel::Sender<(u64, i64)>> { self.bt.as_ref().filter(|d| d.is_win(w)).map(|d| d.rz_tx.clone()) }
    /// the last armed slot a try of live window `w` can have been signed for (disarm: its quiet slot)
    /// dip61: + the deadline slots a try of it can have carried
    pub(super) fn bt_hi(&self, w: u64) -> Option<u64> { let d = self.bt.as_ref()?; d.wins.get(&w).map(|x| x.hi_max + x.dl.max(d.sh.t61.dl())) }
    /// which of our kinds has a window armed or a position on `mint` now, BT's own aside
    pub(super) fn bt_other(&self, mint: &Pk) -> (Option<&'static str>, bool) {
        let kind = |w: u64| if self.rearm_w(w) { "rearm" } else if self.pd7_w(w) { self.pd7_kind(w) } else if self.mh1_w(w) { "mh1" } else if self.wd_win(w).is_some() { "wide" } else { "t2" };
        let armed = self.armed.get(mint).filter(|w| !self.bt_w(**w)).map(|w| kind(*w));
        let pos = match self.pos.get(mint) { Some(p) => !self.bt_w(p.w), None => self.atas.contains_key(mint) && !self.bt.as_ref().is_some_and(|d| d.own_atas.contains(mint)) };
        (armed, pos)
    }
    /// what one failed BT try costs when the feed does not show its fee (5,000 + CU limit x CU price)
    pub(super) fn bt_fail_fee(&self) -> u64 {
        let (cl, cp) = self.bt.as_ref().map_or((None, None), |d| (d.cfg.cu_limit, d.sh.t61.cu()));
        psfeeab::fail_fee(cl.unwrap_or(self.cfg.cu_limit), cp.unwrap_or(self.cfg.cu_price))
    }

    /// the start record and lines, the modes from the control file (nothing without the flags)
    pub(super) fn bt_start(&mut self) {
        let fail = self.bt_fail_fee();
        let (run_cu, run_price, run_tip, dry) = (self.cfg.cu_limit, self.cfg.cu_price, self.cfg.tip, self.cfg.dry);
        let ctl = self.cfg.ledger_ctl.clone();
        let Some(d) = self.bt.as_mut() else { return };
        if d.started { return; }
        d.started = true;
        d.ctl = ctl.map(|p| (p, None, Instant::now()));
        d.pre_ctl = d.cfg.preload.as_ref().map(|p| (std::fs::metadata(p).and_then(|m| m.modified()).ok(), Instant::now()));
        let r = serde_json::json!({"ev": "presend_live_bt_start", "kind": "bt", "cfg": d.cfg.json(), "mode": {"bt1": d.mode[0].s(), "bt2": d.mode[1].s()}, "values": d.v.json(), "cut": d.cut(), "night": d.night,
            "loaded": d.loaded, "fail_fee": fail, "paper_try_fee": b1::FAIL_FEE, "run": {"cu_limit": run_cu, "cu_price": run_price, "tip": run_tip, "dry": dry}, "queue": QUEUE, "t": arbx::feeds::clock::now_ns()});
        let limtxt = if d.cfg.lim_set() { format!("BT1 {} / BT2 {} x the close (dip59; price drop {:.4} / {:.4}; paper also at 0.96)", d.lim[0], d.lim[1], b1::drop_of(d.lim[0]), b1::drop_of(d.lim[1])) } else { format!("0.96 x the close (price drop {})", b1::DROP_PRICE) };
        let l = format!("DIP57 BT1 / BT2 (busy-token dip pre-send): BT1 {} | BT2 {} | armed = a token <= {} slots old whose close passes the rule, for the next 2 slots; try: {} per armed slot, {:.2} SOL, fills at curve <= {limtxt}, slot deadline = the armed slot; exit: {} slots by timer | paper: +10 / +20 / +40 / next slot x 0.35 / 0.5 SOL, standard and stress, bill {} lamports a try | own thread, queue {QUEUE}, drop-and-count | control keys \"bt1\", \"bt2\": off | log{}",
            if d.cfg.on[0] { "LOG" } else { "off (no flag)" }, match (d.cfg.on[1], d.no_model) { (false, _) => "off (no flag)".to_string(), (true, Some(c)) => format!("OFF ({c})"), (true, None) => format!("LOG (cut {})", d.cut()) },
            b1::MAX_AGE, d.v.k, d.v.size as f64 / 1e9, d.v.exit_slots, b1::FAIL_FEE, if d.cfg.allow { " | live (interlock ON)" } else { " (live refused: no --presend-live-bt-live-allow on)" });
        let mut lines = d.loaded_lines.clone();
        if d.cfg.h_set() {
            lines.push(format!("DIP60 BT HOLDER SKIP: BT1 skips an arm at top1 >= {} % / create-slot bundle >= {} % / age < {} slots; BT2 at {} % / {} % / {} slots (0 = off; % of the supply from the curve trades seen, ours left out) | the paper keeps every window (\"skip\" marks it) | hot keys bt1_max_holder_pct, bt1_max_bundle_pct, bt1_min_age_slots, bt2_...",
                d.h[0].holder, d.h[0].bundle, d.h[0].min_age, d.h[1].holder, d.h[1].bundle, d.h[1].min_age));
        }
        if d.cfg.h.iter().any(|h| h.min_fpnb > 0 || h.cr_n > 0) || d.cfg.cr_state.is_some() {
            lines.push(format!("DIP60 BT BOT GATE + CREATOR LEDGER: BT1 >= {} / BT2 >= {} FP-NOBOT cohort bots in the last {} slots (list: {} bots); creator ledger BT1 {} / BT2 {} (N:SOL, 0 = off); ledger {} creator(s) from {}",
                d.h[0].min_fpnb, d.h[1].min_fpnb, d.fp_slots, d.bots_n, d.h[0].cr_txt(), d.h[1].cr_txt(), d.led.len(), d.cfg.cr_state.as_deref().unwrap_or("(no state file: this run only)")));
        }
        if let Some(e) = d.led_bad.clone() { lines.push(format!("DIP60 BT CREATOR LEDGER STATE FILE UNREADABLE ({e}): the ledger starts EMPTY and the file is NOT written in this run")); }
        if d.cfg.bots.is_some() && d.bots_n == 0 { lines.push(format!("DIP60 BT: the FP-NOBOT list did not load ({}): nfp100 is not counted", d.bots_meta)); }
        let live_line = d.cfg.allow.then(|| format!("DIP57 BT LIVE is ALLOWED for this run (--presend-live-bt-live-allow on) and STARTS AT LOG: write \"bt2\": \"live\" (or \"bt1\") to the control file to send | windows <= {}, positions <= {}, tries <= {}/s | budgets PER KIND: {} fills, failed-try fees {:.3} SOL, loss {:.3} SOL, {} | pause window: {} | fees: CU limit {}, CU price {}, tip {}, lanes {}, sell CU price {} | failed try ~{fail} lamports",
            d.v.max_windows, d.v.max_positions, d.v.tps, d.v.max_fills, d.v.fee_budget as f64 / 1e9, d.v.loss_cap as f64 / 1e9, if d.v.minutes > 0 { format!("{} min", d.v.minutes) } else { "no time limit".into() },
            if d.night { "NOT respected (bt_night on)" } else { "respected (bt_night off)" }, d.cfg.cu_limit.map_or(format!("{run_cu} (the run's)"), |x| x.to_string()), d.cfg.cu_price.map_or(format!("{run_price} (the run's)"), |x| x.to_string()),
            d.cfg.tip.map_or("the lane's (the run's)".to_string(), |x| format!("{x} lamports")), d.cfg.lanes.as_ref().map_or("all of the run's routes".to_string(), |x| x.join("+")), d.cfg.sell_cu_price.map_or("the run's".to_string(), |x| x.to_string())));
        self.rec(r);
        self.line(l);
        for x in lines { self.line(x); }
        if let Some(x) = live_line { self.line(x); }
        self.bt_ctl_check(true);
    }

    // ---- the control keys ----------------------------------------------------------------------------------------------

    pub(super) fn bt_ctl_check(&mut self, force: bool) {
        let Some(d) = self.bt.as_mut() else { return };
        let Some((path, mt0, at)) = d.ctl.clone() else { return };
        if !force && at.elapsed() < Duration::from_secs(10) { return; }
        let mt = std::fs::metadata(&path).and_then(|m| m.modified()).ok();
        if let Some(c) = d.ctl.as_mut() { c.2 = Instant::now(); }
        if !force && mt == mt0 { return; }
        if let Some(c) = d.ctl.as_mut() { c.1 = mt; }
        let (cap, gcap) = (d.cfg.cap, d.cfg.gcap);
        let got = match std::fs::read(&path) { Ok(b) => ctl_parse(&b, cap, gcap), Err(e) if e.kind() == std::io::ErrorKind::NotFound => ctl_parse(b"{}", cap, gcap), Err(e) => Err(e.to_string()) };
        self.bt_ctl_apply(got, &path, force);
    }

    /// apply the parsed control keys (`first` = the start's read; the tests call it directly)
    pub(super) fn bt_ctl_apply(&mut self, got: std::result::Result<Ctl, String>, path: &str, first: bool) {
        let now = arbx::feeds::clock::now_ns();
        let c = match got {
            Err(e) => {
                if let Some(d) = self.bt.as_mut() { d.ctl_errors += 1; }
                self.rec(serde_json::json!({"ev": "presend_live_ledger_mode", "ok": false, "key": "bt", "err": e, "path": path, "dip57": true, "t": now}));
                self.line(format!("  PRESEND LIVE LEDGER MODES dip57: the control file REFUSED ({e}): nothing changes"));
                return;
            }
            Ok(c) => c,
        };
        for (k, e) in &c.errs {
            if let Some(d) = self.bt.as_mut() { d.ctl_errors += 1; }
            self.rec(serde_json::json!({"ev": "presend_live_ledger_mode", "ok": false, "key": k, "err": e, "path": path, "dip57": true, "t": now}));
            self.line(format!("  PRESEND LIVE LEDGER MODES dip57: \"{k}\" REFUSED ({e}): the old value stays"));
        }
        let mut changed = false;
        // the values (absent = the start flag's value; bad = the old value)
        for (i, k) in KEYS.iter().enumerate() {
            let Some(d) = self.bt.as_mut() else { return };
            let (was, want) = (d.v.get(i), match c.kv[i] { Kv::Absent => d.cfg.v.get(i), Kv::Bad => d.v.get(i), Kv::Val(n) => n });
            if want == was { continue; }
            d.v.set(i, want); d.ctl_changes += 1; changed = true;
            match i { 1 => d.sh.t61.set_bt_k(want), 4 => d.sh.max_pos.store(want, Ordering::Relaxed), 5 => *d.sh.tps.lock().unwrap() = ps55_mh1::bucket(want), _ => {} }
            let note = if live_key(i) && !d.cfg.allow { " (no effect without --presend-live-bt-live-allow on)" } else { "" };
            self.rec(serde_json::json!({"ev": "presend_live_ledger_mode", "ok": true, "dip57": {*k: Vals::show(i, want)}, "was": {"dip57": {*k: Vals::show(i, was)}}, "path": path, "t": now}));
            self.line(format!("  PRESEND LIVE LEDGER MODES dip57: {k} {} -> {} ({path}){note}", Vals::show(i, was), Vals::show(i, want)));
        }
        // the BT2 cut (absent = the preload's) and the pause-window exemption (absent = the start flag's)
        if let Some(d) = self.bt.as_mut() {
            let (was, want) = (d.cut_key, match c.cut { Kv::Absent => None, Kv::Bad => d.cut_key, Kv::Val(f) => Some(f) });
            if want != was {
                let (a, b) = (d.cut(), want.unwrap_or(d.pre_cut));
                d.cut_key = want; d.ctl_changes += 1; changed = true;
                self.rec(serde_json::json!({"ev": "presend_live_ledger_mode", "ok": true, "dip57": {KEY_CUT: b}, "was": {"dip57": {KEY_CUT: a}}, "from_key": want.is_some(), "path": path, "t": now}));
                self.line(format!("  PRESEND LIVE LEDGER MODES dip57: {KEY_CUT} {a} -> {b} ({}; {path})", if want.is_some() { "the key" } else { "the preload's" }));
            }
        }
        if let Some(d) = self.bt.as_mut() {
            let (was, want) = (d.night, match c.night { Kv::Absent => d.cfg.night, Kv::Bad => d.night, Kv::Val(b) => b });
            if want != was {
                d.night = want; d.ctl_changes += 1;
                let onoff = |b: bool| if b { "on" } else { "off" };
                self.rec(serde_json::json!({"ev": "presend_live_ledger_mode", "ok": true, "dip57": {KEY_NIGHT: onoff(want)}, "was": {"dip57": {KEY_NIGHT: onoff(was)}}, "path": path, "t": now}));
                self.line(format!("  PRESEND LIVE LEDGER MODES dip57: {KEY_NIGHT} {} -> {} ({path}): live BT {} the run's pause window", onoff(was), onoff(want), if want { "does NOT respect" } else { "respects" }));
            }
        }
        // dip59: the entry limits per kind (absent = the start flag's; bad = the old value). The open windows keep theirs
        let mut lim_changed = false;
        for q in 0..2 {
            let Some(d) = self.bt.as_mut() else { return };
            let (was, want) = (d.lim[q], match c.lim[q] { Kv::Absent => d.cfg.lim[q], Kv::Bad => d.lim[q], Kv::Val(f) => f });
            if want == was { continue; }
            d.lim[q] = want; d.ctl_changes += 1; lim_changed = true;
            if want != b1::LIM_REF { d.show_lim = true; }
            let k = KEY_LIM[q];
            self.rec(serde_json::json!({"ev": "presend_live_ledger_mode", "ok": true, "dip59": {k: want}, "was": {"dip59": {k: was}}, "drop_price": b1::drop_of(want), "path": path, "t": now}));
            self.line(format!("  PRESEND LIVE LEDGER MODES dip59: {k} {was} -> {want} ({path}): {} tries fill at curve <= {want} x the close (price drop {:.4}); windows armed from now on", KEY[q].to_uppercase(), b1::drop_of(want)));
        }
        if lim_changed { if let Some(d) = self.bt.as_mut() { let (l, sh) = (d.lim, d.show_lim); d.send(Msg::Lim(l, sh)); } }
        // dip62f: the size per kind (absent = bt_size; bad = the old value). Windows armed / moved on from now take it; the paper keeps bt_size
        for q in 0..2 {
            let Some(d) = self.bt.as_mut() else { return };
            let (was, want) = (d.size_k[q], match c.size[q] { Kv::Absent => None, Kv::Bad => d.size_k[q], Kv::Val(n) => Some(n) });
            if want == was { continue; }
            d.size_k[q] = want; d.ctl_changes += 1; d.show_size = true;
            let (k, eff, common) = (KEY_SIZE[q], d.size_of(q), d.v.size);
            let show = |v: Option<u64>| v.map_or(serde_json::Value::Null, |l| serde_json::json!(l as f64 / 1e9));
            let txt = |v: Option<u64>| v.map_or(format!("- (bt_size {})", common as f64 / 1e9), |l| (l as f64 / 1e9).to_string());
            self.rec(serde_json::json!({"ev": "presend_live_ledger_mode", "ok": true, "dip62f": {k: show(want)}, "was": {"dip62f": {k: show(was)}}, "size": eff as f64 / 1e9, "bt_size": common as f64 / 1e9, "path": path, "t": now}));
            self.line(format!("  PRESEND LIVE LEDGER MODES dip62f: {k} {} -> {} ({path}): a live {} window now arms at {} SOL; windows armed / moved on from now on (the paper keeps bt_size)", txt(was), txt(want), KEY[q].to_uppercase(), eff as f64 / 1e9));
        }
        // dip59: the exits per kind (absent = the start flag's; bad = the old value). Windows armed / moved on from now take them
        for q in 0..2 {
            for j in 0..4 {
                let Some(d) = self.bt.as_mut() else { return };
                let (was, want) = (d.x[q].get(j), match c.x[q][j] { Kv::Absent => d.cfg.x[q].get(j), Kv::Bad => d.x[q].get(j), Kv::Val(v) => v });
                if want == was { continue; }
                d.x[q].set(j, want); d.ctl_changes += 1;
                if d.x != [XCfg::DEF; 2] { d.show_x = true; }
                let k = KEY_X[q][j];
                let xs = d.x[q];
                self.rec(serde_json::json!({"ev": "presend_live_ledger_mode", "ok": true, "dip59": {k: XCfg::show(j, want)}, "was": {"dip59": {k: XCfg::show(j, was)}}, "exit": xs.json(), "path": path, "t": now}));
                let txt = |v: u64| -> String { match XCfg::show(j, v) { serde_json::Value::String(x) => x, x => x.to_string() } };
                self.line(format!("  PRESEND LIVE LEDGER MODES dip59: {k} {} -> {} ({path}): {} exit now {} (quiet {} slot(s) without a buy after >= {} slots held, cap {} slots); positions of windows armed from now on",
                    txt(was), txt(want), KEY[q].to_uppercase(), xs.mode(), xs.q, xs.min_hold, xs.cap));
            }
        }
        // dip60: the holder skip per kind (absent = the start flag's; bad = the old value). Windows armed from now on take it
        let mut h_changed = false;
        for q in 0..2 {
            for j in 0..4 {
                let Some(d) = self.bt.as_mut() else { return };
                let (was, want) = (h_get(&d.h[q], j), match c.h[q][j] { Kv::Absent => h_get(&d.cfg.h[q], j), Kv::Bad => h_get(&d.h[q], j), Kv::Val(v) => v });
                if want == was { continue; }
                // the bot gate without a bot list cannot work: refused, the old value stays
                if j == 3 && want > 0.0 && d.bots_n == 0 {
                    d.ctl_errors += 1;
                    let k = KEY_H[q][j];
                    self.rec(serde_json::json!({"ev": "presend_live_ledger_mode", "ok": false, "key": k, "err": "no FP-NOBOT list (--presend-fpnb-bots FILE at the start)", "kept": was, "path": path, "dip60": true, "t": now}));
                    self.line(format!("  PRESEND LIVE LEDGER MODES dip60: \"{k}\": {want} REFUSED (no FP-NOBOT list: --presend-fpnb-bots FILE at the start): stays {was}"));
                    continue;
                }
                h_set(&mut d.h[q], j, want); d.ctl_changes += 1; h_changed = true;
                if d.h != [b1::HCfg::OFF; 2] { d.show_h = true; }
                let k = KEY_H[q][j];
                let hs = d.h[q];
                self.rec(serde_json::json!({"ev": "presend_live_ledger_mode", "ok": true, "dip60": {k: want}, "was": {"dip60": {k: was}}, "hold": hs.json(), "path": path, "t": now}));
                self.line(format!("  PRESEND LIVE LEDGER MODES dip60: {k} {was} -> {want} ({path}): {} skips an arm at top1 >= {} % / create-slot bundle >= {} % / age < {} slots (0 = off); windows armed from now on",
                    KEY[q].to_uppercase(), hs.holder, hs.bundle, hs.min_age));
            }
        }
        // dip60 (btfilt2): the creator ledger per kind ("N:SOL" | 0) and the bot-depth window
        for q in 0..2 {
            let Some(d) = self.bt.as_mut() else { return };
            let was = (d.h[q].cr_n, d.h[q].cr_sol);
            let want = match c.cr[q] { Kv::Absent => (d.cfg.h[q].cr_n, d.cfg.h[q].cr_sol), Kv::Bad => was, Kv::Val(v) => v };
            if want == was { continue; }
            d.h[q].cr_n = want.0; d.h[q].cr_sol = want.1; d.ctl_changes += 1; h_changed = true;
            if d.h != [b1::HCfg::OFF; 2] { d.show_h = true; }
            let (k, hs, persist) = (KEY_CR[q], d.h[q], d.cfg.cr_state.is_some());
            let wt = b1::HCfg { cr_n: was.0, cr_sol: was.1, ..b1::HCfg::OFF }.cr_txt();
            self.rec(serde_json::json!({"ev": "presend_live_ledger_mode", "ok": true, "dip60": {k: hs.cr_txt()}, "was": {"dip60": {k: wt}}, "hold": hs.json(), "path": path, "t": now}));
            self.line(format!("  PRESEND LIVE LEDGER MODES dip60: {k} {wt} -> {} ({path}): {} skips an arm when our BT positions on its creator number >= N and sum <= -SOL (0 = off){}", hs.cr_txt(), KEY[q].to_uppercase(),
                if persist { "" } else { " (no --presend-live-bt-creator-state: the ledger is this run's only)" }));
        }
        if let Some(d) = self.bt.as_mut() {
            let (was, want) = (d.fp_slots, match c.fps { Kv::Absent => d.cfg.fp_slots, Kv::Bad => d.fp_slots, Kv::Val(v) => v });
            if want != was {
                d.fp_slots = want; d.ctl_changes += 1; h_changed = true;
                self.rec(serde_json::json!({"ev": "presend_live_ledger_mode", "ok": true, "dip60": {KEY_FPS: want}, "was": {"dip60": {KEY_FPS: was}}, "path": path, "t": now}));
                self.line(format!("  PRESEND LIVE LEDGER MODES dip60: {KEY_FPS} {was} -> {want} ({path}): the bot depth counts the cohort bots of the last {want} slots"));
            }
        }
        if h_changed { if let Some(d) = self.bt.as_mut() { let (h, f, sh) = (d.h, d.fp_slots, d.show_h); d.send(Msg::Hold(h, f, sh)); } }
        // the modes, per kind
        for q in 0..2 {
            let Some(d) = self.bt.as_ref() else { return };
            let was = d.mode[q];
            let asked = match c.mode[q] { Kv::Absent => M3::Log, Kv::Bad => continue, Kv::Val(m) => m };
            // a kind without its start flag / BT2 without a model cannot be switched on
            let cannot: Option<String> = if !d.cfg.on[q] { Some(format!("--presend-live-{} on was not given at the start", KEY[q])) } else if q == 1 && d.no_model.is_some() { Some(format!("no usable model ({})", d.no_model.unwrap_or("?"))) } else { None };
            if let Some(why) = cannot {
                // absent = nothing asked: silent. An explicit off is what it is
                if matches!(c.mode[q], Kv::Val(m) if m != M3::Off) {
                    if let Some(d) = self.bt.as_mut() { d.ctl_errors += 1; }
                    self.rec(serde_json::json!({"ev": "presend_live_ledger_mode", "ok": false, "key": KEY[q], "err": why, "kept": was.s(), "path": path, "dip57": true, "t": now}));
                    self.line(format!("  PRESEND LIVE LEDGER MODES dip57: \"{}\": \"{}\" REFUSED ({why}): stays {}", KEY[q], asked.s(), was.s()));
                }
                continue;
            }
            let mut want = asked;
            let mut held: Option<String> = None;
            if asked == M3::Live {
                if !d.cfg.allow { held = Some("REFUSED: live needs --presend-live-bt-live-allow on at the start".into()); }
                else if first { held = Some("HELD: it was in the control file when the run started".into()); }
                else if let Some(why) = d.latch[q] { held = Some(format!("HELD: the {why} budget tripped")); }
                else if q == 1 && d.model_age_h().is_some_and(|h| h > MODEL_MAX_AGE_H) { held = Some(format!("REFUSED: the model is {:.1} h old (> {MODEL_MAX_AGE_H} h); log continues", d.model_age_h().unwrap_or(0.0))); }
                if held.is_some() { want = if was == M3::Live { M3::Log } else if was == M3::Off { M3::Log } else { was }; }
            }
            let allow = d.cfg.allow;
            if let Some(d) = self.bt.as_mut() { if asked != M3::Live { d.latch[q] = None; } else if first && allow { d.latch[q] = Some("start"); } }
            if let Some(why) = &held {
                // said once per change of the file (the latch keeps it held; the line is not repeated while nothing changes)
                self.rec(serde_json::json!({"ev": "presend_live_ledger_mode", "ok": false, "key": KEY[q], "err": format!("live {why}"), "kept": want.s(), "path": path, "dip57": true, "t": now}));
                self.line(format!("  PRESEND LIVE LEDGER MODES dip57: \"{}\": \"live\" is {why}: stays {}{}", KEY[q], want.s(), if allow { " (write \"log\", then \"live\" again to go live)" } else { "" }));
                if let Some(d) = self.bt.as_mut() { d.ctl_errors += 1; }
            }
            if want == was { continue; }
            self.bt_set_mode(q, want, was, path, None);
            changed = true;
            if want == M3::Live { self.bt_budget_check(); }
        }
        if changed { self.bt_push_p(); }
    }

    /// the worker's values after a change
    fn bt_push_p(&mut self) {
        let Some(d) = self.bt.as_mut() else { return };
        let p = d.p();
        d.send(Msg::Set(p));
    }

    /// kind `q`'s mode now (`by`: a budget's name when it switched itself back)
    fn bt_set_mode(&mut self, q: usize, want: M3, was: M3, path: &str, by: Option<&'static str>) {
        let now = arbx::feeds::clock::now_ns();
        let Some(d) = self.bt.as_mut() else { return };
        d.mode[q] = want;
        let live = want == M3::Live;
        d.live_since[q] = live.then(Instant::now);
        d.sh.live[q].store(live, Ordering::SeqCst);
        d.ctl_changes += 1;
        // leaving live: this kind's armed windows end (tries in flight resolve as any; open positions exit as usual)
        let ids: Vec<u64> = if live { Vec::new() } else { d.wins.iter().filter(|(_, w)| w.kind == q).map(|(k, _)| *k).collect() };
        let mut r = serde_json::json!({"ev": "presend_live_ledger_mode", "ok": true, "dip57": {KEY[q]: want.s()}, "was": {"dip57": {KEY[q]: was.s()}}, "path": path, "t": now});
        if let Some(b) = by { r["by"] = "budget".into(); r["budget"] = b.into(); }
        self.rec(r);
        self.line(format!("  PRESEND LIVE LEDGER MODES dip57: {} {} -> {} ({}){}", KEY[q], was.s(), want.s(), by.map_or(path.to_string(), |b| format!("by itself: the {b} budget")),
            if live { format!(" | LIVE: real {} tries are sent now", KEY[q].to_uppercase()) } else if was == M3::Live { format!(" | nothing more is sent for {}; its open positions finish their exit", KEY[q].to_uppercase()) } else { String::new() }));
        for id in ids { self.disarm(id, "bt_mode"); }
        if by.is_some() { self.bt_push_p(); }
    }

    /// the budgets, per kind (tick, after a fill / a failed try / a realized result): reached -> that kind back to LOG by itself
    pub(super) fn bt_budget_check(&mut self) {
        for q in 0..2 {
            let Some(d) = self.bt.as_ref() else { return };
            if d.mode[q] != M3::Live { continue; }
            let Some((why, what)) = d.budget_hit(q) else { continue };
            let v = d.v;
            let s = &d.st[q];
            let (fills, fee, rz, est) = (s.fills, s.fee_failed, s.realized, s.est);
            if let Some(d) = self.bt.as_mut() { d.latch[q] = Some(why); d.st[q].trips += 1; }
            let name = KEY[q].to_uppercase();
            self.rec(serde_json::json!({"ev": "presend_live_bt_budget", "kind": KEY[q], "budget": why, "what": what, "fills": fills, "fee_failed": fee, "realized": rz, "realized_est": est, "limits": v.json(),
                "t": arbx::feeds::clock::now_ns()}));
            self.line(format!("  PRESEND LIVE {name} BUDGET REACHED ({why}: {what}): {name} goes back to LOG by itself; its open positions finish their exit. To continue: raise that budget's key, write \"{}\": \"log\", then \"live\"", KEY[q]));
            self.bt_set_mode(q, M3::Log, M3::Live, "budget", Some(why));
            self.alert(arbx::alerts::Level::Warning, "dip_bt_budget", KEY[q], "⏸️", &format!("{name} back to LOG: a budget was reached"), arbx::alerts::format::Body::new().kv("budget", why.to_string()).kv("what", what)
                .kv("fills", fills.to_string()).kv("failed-try fees", format!("{:.4} SOL", fee as f64 / 1e9)).kv("realized", format!("{:+.4} SOL", rz as f64 / 1e9)));
        }
    }

    /// the preload file changed: a usable one replaces the model and BT1's numbers; a refused one changes nothing
    fn bt_preload_check(&mut self) {
        let Some(d) = self.bt.as_mut() else { return };
        let Some(path) = d.cfg.preload.clone() else { return };
        let Some((mt0, at)) = d.pre_ctl else { return };
        if at.elapsed() < Duration::from_secs(10) { return; }
        let mt = std::fs::metadata(&path).and_then(|m| m.modified()).ok();
        d.pre_ctl = Some((mt, Instant::now()));
        if mt == mt0 || mt.is_none() { return; }
        let l = load_preload(Some(&path), unix_now());
        let now = arbx::feeds::clock::now_ns();
        if l.no_model.is_some() && d.no_model.is_none() {
            let line = format!("  DIP57 BT PRELOAD CHANGED on disk and is NOT usable ({}): the model in use stays", l.json["err"].as_str().unwrap_or("?"));
            self.rec(serde_json::json!({"ev": "presend_live_bt_preload", "kind": "bt", "ok": false, "loaded": l.json, "kept": true, "t": now}));
            self.line(line);
            return;
        }
        let was_none = d.no_model.is_some();
        d.no_model = l.no_model; d.built = l.built; d.pre_cut = l.cut; d.loaded = l.json.clone();
        // BT2 gets its model for the first time: its mode follows the control key again (log unless it says otherwise)
        if was_none && l.no_model.is_none() && d.cfg.on[1] { d.mode[1] = M3::Log; }
        let (m, bt1, built) = (l.model, l.bt1, l.built);
        d.send(Msg::Model(Box::new((m, bt1, built))));
        self.rec(serde_json::json!({"ev": "presend_live_bt_preload", "kind": "bt", "ok": true, "loaded": l.json, "t": now}));
        for x in l.lines { self.line(format!("  DIP57 BT PRELOAD RELOADED: {x}")); }
        self.bt_push_p();
    }

    // ---- the feed ------------------------------------------------------------------------------------------------------

    /// EVERY ARRIVAL (on_arrival): our own slot clock's changes; the executed feed entering a new slot = the bt thread's clock
    #[inline]
    pub(super) fn bt_arrival(&mut self, a: &arbx::feeds::Arrival, slot_now: u64) {
        let Some(d) = self.bt.as_mut() else { return };
        if slot_now > d.slot_now {
            d.slot_now = slot_now;
            d.slot_t.push_back((slot_now, arbx::fast::mono_ns()));
            if d.slot_t.len() > 8 { d.slot_t.pop_front(); }
        }
        if a.executed.is_none() || a.slot <= d.exec_clock { return; }
        d.exec_clock = a.slot;
        // dip61: when it entered (the lead's anchor), before the slot itself
        d.sh.t61.exec_t.store(arbx::fast::mono_ns(), Ordering::Relaxed);
        d.sh.exec_slot.store(a.slot, Ordering::Relaxed);
        // how long after the slot started on our own clock the executed feed got here (0: the executed feed was first)
        let now = arbx::fast::mono_ns();
        let wait = d.slot_t.iter().find(|x| x.0 >= a.slot).map_or(0.0, |x| now.saturating_sub(x.1) as f64 / 1e6);
        d.send(Msg::Clock { slot: a.slot, t_ns: a.t_rx, wait_ms: wait as f32 });
        // dip59: the exits that decide on a complete slot (the quiet sell goes now: within the slot after the quiet one)
        if !d.xq.is_empty() { self.bt_xq_clock(a.slot); }
        let Some(d) = self.bt.as_mut() else { return };
        // the tokens past the age leave the set
        while d.young_q.front().is_some_and(|q| q.0 + b1::MAX_AGE < a.slot) { if let Some((s, m)) = d.young_q.pop_front() { if d.young.get(&m).is_some_and(|x| x.0 == s) { d.young.remove(&m); } } }
    }

    /// ONE EXECUTED TX (on_exec): the creates, the followed tokens' trades (queued for the bt thread, never a wait); a live window's
    /// cut / cross; the thread's plans
    #[inline]
    pub(super) fn bt_exec(&mut self, a: &arbx::feeds::Arrival, x: &arbx::feeds::ExecInfo, launch_of: &dyn Fn(&Pk) -> Option<Launch>, reactive_open: &dyn Fn(&Pk) -> bool) {
        let user = self.user;
        let Some(d) = self.bt.as_mut() else { return };
        if x.ok {
            for c in &x.creates {
                if d.young.contains_key(&c.mint) { continue; }
                d.young.insert(c.mint, (a.slot, launch_of(&c.mint))); d.young_q.push_back((a.slot, c.mint));
                d.send(Msg::Create { mint: c.mint, slot: a.slot, creator: Some(c.creator) });
            }
            if !x.trades.is_empty() {
                let bt = if a.t_rx > 1_000_000_000_000_000_000 { a.t_rx / 1_000_000_000 } else { unix_now() };
                for k in 0..x.trades.len() {
                    let e = &x.trades[k];
                    let Some(d) = self.bt.as_mut() else { return };
                    // dip59: the exit tracks (a buy that is not ours; the curve)
                    if !d.xq.is_empty() && e.vsol != 0 { for q in d.xq.iter_mut().filter(|q| q.mint == e.mint) { if e.buy && e.user != user { q.last_buy = q.last_buy.max(a.slot); } q.vsol = e.vsol; } }
                    if e.vsol == 0 || !d.young.contains_key(&e.mint) { continue; }
                    d.fed += 1;
                    d.send(Msg::Trade(b1::Tr { slot: a.slot, idx: x.index as u32, k: k as u16, mint: e.mint, user: e.user, buy: e.buy, sol: e.sol, tok: e.tok, vsol: e.vsol, vtok: e.vtok, bt, fr: b1::fee_rate(e.fbps, e.cbps), t_ns: a.t_rx, own: e.user == user }));
                    if !d.by_mint.is_empty() { self.bt_live_trade(a.slot, x.index as u32, e); }
                }
            }
        }
        let Some(d) = self.bt.as_ref() else { return };
        if !d.up_rx.is_empty() { self.bt_ups(Some(launch_of), reactive_open); }
    }

    /// a trade of a token with a live window: in an armed slot -> the window ends with that slot (and the cross is noted); of the
    /// state's own slot or older (a late delivery) -> the reference is stale: no try until the thread's new plan
    fn bt_live_trade(&mut self, slot: u64, idx: u32, e: &arbx::dip::TradeEvent) {
        if e.user == self.user { return; }
        let Some(d) = self.bt.as_mut() else { return };
        let Some(&id) = d.by_mint.get(&e.mint) else { return };
        let Some(w) = d.wins.get_mut(&id) else { return };
        let mut set_hi: Option<u64> = None;
        if slot <= w.s {
            if w.hi != 0 { w.hi = 0; set_hi = Some(0); }
        } else if slot >= w.lo && slot <= w.hi {
            if (e.vsol as f64) <= w.lim {
                if let Some(s) = d.ids.get_mut(&id) {
                    if !s.units.iter().any(|u| u.s == w.s) && s.units.len() < 16 {
                        s.units.push(Unit { s: w.s, arm: s.cur.1, score: s.cur.2, rf: w.rf, cross: Some((slot, idx, e.user, e.vsol)), lands: Vec::new(), paper: None, at: Instant::now(), fill: false, lim: w.frac, xs: Some((e.sol, e.tok)) });
                        d.st[w.kind].crossed += 1;
                        if !d.pend.contains(&id) { d.pend.push_back(id); }
                    }
                }
            }
            if w.hi > slot { w.hi = slot; set_hi = Some(slot); }
        }
        if let Some(h) = set_hi {
            if let Some(b) = self.sh.wins.lock().unwrap().iter_mut().find(|s| s.id == id).and_then(|s| s.bt.as_mut()) { b.hi = h; }
        }
    }

    /// the bt thread's messages: plans (the record's live half; a live arm / update when a rule that armed the state is live and
    /// nothing blocks it), cancels, paper records of our live windows
    pub(super) fn bt_ups(&mut self, launch_of: Option<&dyn Fn(&Pk) -> Option<Launch>>, reactive_open: &dyn Fn(&Pk) -> bool) {
        loop {
            let Some(d) = self.bt.as_mut() else { return };
            let Ok(u) = d.up_rx.try_recv() else { return };
            match u {
                b1::Up::Plan(p) => self.bt_plan(p, launch_of, reactive_open),
                b1::Up::Cancel { mint, s, .. } => {
                    let Some(&id) = d.by_mint.get(&mint) else { continue };
                    let Some(w) = d.wins.get_mut(&id).filter(|w| w.s == s) else { continue };
                    w.hi = 0;
                    *d.st[w.kind].skips.entry("late_state").or_default() += 1;
                    if let Some(b) = self.sh.wins.lock().unwrap().iter_mut().find(|x| x.id == id).and_then(|x| x.bt.as_mut()) { b.hi = 0; }
                }
                b1::Up::Paper { s, w, rec, .. } => { if let Some(u) = d.ids.get_mut(&w).and_then(|st| st.units.iter_mut().find(|u| u.s == s)) { u.paper = Some(*rec); } }
            }
        }
    }

    /// ONE ARMED STATE from the bt thread: what the main loop knows about the token (the record's `armed_other`, `other_pos`,
    /// `launch`, `bl`), and the live window when a live rule armed it
    fn bt_plan(&mut self, p: b1::Plan, launch_of: Option<&dyn Fn(&Pk) -> Option<Launch>>, reactive_open: &dyn Fn(&Pk) -> bool) {
        // dip62h: the creator-exit annotation counts / says its verdict (log only: nothing below reads it)
        self.cx62_plan(&p);
        let (kind, own, mut launch, modes) = {
            let Some(d) = self.bt.as_mut() else { return };
            d.notes += 1;
            let m = d.mode;
            // dip60: a kind whose holder skip fired does not arm (BT2 first, as before)
            let kind = if p.arm[1] && m[1] == M3::Live && p.skip[1].is_none() { Some(1usize) } else if p.arm[0] && m[0] == M3::Live && p.skip[0].is_none() { Some(0) } else { None };
            (kind, d.by_mint.get(&p.mint).copied(), d.young.get(&p.mint).and_then(|x| x.1.clone()), m)
        };
        // dip60: every live kind that armed the state was skipped by its holder rule: (the kind, the key)
        let hskip = if kind.is_some() { None } else { [1usize, 0].into_iter().find(|k| p.arm[*k] && modes[*k] == M3::Live && p.skip[*k].is_some()).map(|k| (k, p.skip[k].unwrap_or("bt_holder"))) };
        if launch.is_none() {
            if let Some(f) = launch_of {
                launch = f(&p.mint);
                if let (Some(l), Some(y)) = (launch.as_ref(), self.bt.as_mut().and_then(|d| d.young.get_mut(&p.mint))) { y.1 = Some(l.clone()); }
            }
        }
        // an account of ours that BT opened and that is gone again is no longer "ours"
        if !self.atas.contains_key(&p.mint) && !self.pos.contains_key(&p.mint) { if let Some(d) = self.bt.as_mut() { d.own_atas.remove(&p.mint); } }
        let (armed_other, other_pos) = self.bt_other(&p.mint);
        let lwhy = psrearm::launch_refusal(launch.as_ref(), self.allow_holder);
        let blh = if self.bl.is_some() { self.bl_hit(&p.mint, &self.user, "bt", Some(0)) } else { None };
        let bl = blh.as_ref().map(|h| format!("{}:{}", h.1, &b58(&h.0)[..8]));
        let mut live_skip: Option<&'static str> = None;
        let mut w_id: Option<u64> = None;
        match kind {
            Some(k) => {
                if let Some(d) = self.bt.as_mut() { d.st[k].plans += 1; }
                match self.bt_block(&p, own, lwhy, blh.is_some(), reactive_open) {
                    Some(why) => {
                        live_skip = Some(why);
                        if let Some(d) = self.bt.as_mut() { *d.st[k].skips.entry(why).or_default() += 1; }
                        // the live window standing on the token's earlier state ends with what blocks the new one
                        if let Some(id) = own { self.disarm(id, why); }
                    }
                    None => w_id = Some(match own { Some(id) => { self.bt_update(id, &p, k); id } None => self.bt_arm(&p, k, launch.clone().expect("checked: a launch refusal otherwise")) }),
                }
            }
            // dip60: the holder skip (the token's live window on an earlier state ends with it)
            None if hskip.is_some() => {
                let (k, why) = hskip.unwrap_or((0, "bt_holder"));
                live_skip = Some(why);
                if let Some(d) = self.bt.as_mut() { d.st[k].plans += 1; *d.st[k].skips.entry(why).or_default() += 1; }
                if let Some(id) = own { self.disarm(id, why); }
            }
            // no live rule arms this state (any more): a live window on the token's earlier state ends
            None => { if let Some(id) = own { self.disarm(id, "bt_mode"); } }
        }
        let note = b1::Note { armed_other, other_pos, launch: lwhy, bl, live_skip, w: w_id, mode: [modes[0].s(), modes[1].s()] };
        if let Some(d) = self.bt.as_mut() { d.send(Msg::Note(Box::new((p.mint, p.s, note)))); }
    }

    /// what keeps an armed state from a live window now (None: it arms / its window is updated)
    fn bt_block(&mut self, p: &b1::Plan, own: Option<u64>, lwhy: Option<&'static str>, bl: bool, reactive_open: &dyn Fn(&Pk) -> bool) -> Option<&'static str> {
        let d = self.bt.as_ref()?;
        let (night, v) = (d.night, d.v);
        let (n_wins, open_pos) = (d.wins.len() as u64, d.sh.open_pos.load(Ordering::Relaxed));
        if self.sh.cur_slot() > p.hi { return Some("bt_late"); }
        if self.stopped.is_some() || DIP_NO_FIRE.load(Ordering::Relaxed) { return Some("stopped"); }
        if breaker_paused(&self.sh) { return Some("breaker"); }
        // dip62l TOOLMARK: live = no BT window on a marked token; log = counted
        if self.tm62_block(&p.mint, "bt") { return Some("toolmark"); }
        // the run's pause window, as every kind (unless bt_night is on); asked without counting into the T2 skips
        if !night && self.paused47_peek() { return Some("pause_window"); }
        let mint = &p.mint;
        // one position per token across all kinds: the kind that is there keeps it
        if self.armed.get(mint).is_some_and(|id| Some(*id) != own) { return Some("blocked_armed"); }
        if self.pos.contains_key(mint) || self.free_at.get(mint).is_some_and(|f| Instant::now() < *f) { return Some("blocked_position"); }
        if self.atas.contains_key(mint) { return Some("blocked_ata_open"); }
        // a try of another window of this token can still land at or after this window's first armed slot (a BT try's deadline is
        // its own armed slot: an earlier BT window never reaches the next one)
        if own.is_none() && self.quiet.get(mint).is_some_and(|&q| q >= p.lo) { return Some("blocked_inflight"); }
        if reactive_open(mint) { return Some("reactive_position"); }
        if let Some(w) = lwhy { return Some(w); }
        if bl && self.d43.g.blocklist_arm { return Some("blocklist"); }
        // BT's own caps last (the token's own reasons above say more)
        if own.is_none() && n_wins >= v.max_windows { return Some("bt_cap_windows"); }
        if open_pos >= v.max_positions { return Some("bt_cap_positions"); }
        None
    }

    fn bt_w_of(&self, p: &b1::Plan, k: usize) -> Option<BtW> {
        let d = self.bt.as_ref()?;
        Some(BtW { kind: k as u8, s: p.s, lo: p.lo, hi: p.hi, rf: (p.ref_vsol, p.ref_vtok), fr: p.fr, size: d.size_of(k), drop: b1::drop_of(d.lim[k]), prio: (p.arm[1], (p.score.unwrap_or(-1.0) * 1e12) as i64), sh: d.sh.clone() })
    }

    /// ARM a live BT window now: the sender's window, the probe's window, its record
    fn bt_arm(&mut self, p: &b1::Plan, k: usize, launch: Launch) -> u64 {
        self.wid += 1;
        let id = self.wid;
        let st_ns = arbx::fast::mono_ns();
        let slot_ns = arbx::feeds::entries::SLOT_US.load(Ordering::Relaxed) * 1_000;
        let now = arbx::feeds::clock::now_ns();
        let slot = self.sh.cur_slot();
        let blk = self.bl_send_hit(&p.mint);
        let Some(bw) = self.bt_w_of(p, k) else { return id };
        let open: FxHashSet<u64> = self.pos.values().map(|x| x.w).collect();
        let Some(d) = self.bt.as_mut() else { return id };
        // dip61: the kind's own k ("bt1_k" / "bt2_k" not set: bt_k, as before); the deadline slots its tries can carry
        // dip62f: the kind's own size ("bt1_size" / "bt2_size" not set: bt_size, as before)
        let v = Vals { k: d.sh.t61.k(k), size: d.size_of(k), ..d.v };
        let dl = d.sh.t61.dl();
        let (frac, show, xk, show_x, show_h) = (d.lim[k], d.show_lim, d.x[k], d.show_x, d.show_h);
        d.wins.insert(id, LiveW { mint: p.mint, kind: k, s: p.s, idx: p.idx, lo: p.lo, hi: p.hi, hi_max: p.hi, rf: (p.ref_vsol, p.ref_vtok), lim: p.ref_vsol as f64 * frac, frac, dl });
        d.by_mint.insert(p.mint, id);
        d.ids.insert(id, Story { mint: p.mint, kind: k, t_arm: now, size: v.size, k: v.k, exit_slots: v.exit_slots, states: 1, sent: 0, results: Default::default(), lim: frac, x: xk, cur: (p.s, p.arm, p.score, (p.ref_vsol, p.ref_vtok)), h: p.h, led: false, refs: VecDeque::from([(p.s, (p.ref_vsol, p.ref_vtok))]),
            units: Vec::new(), end: None, ended: None, fill: None, exit: None, close: None, closed: None, realized: None, dl1w: false });
        d.ids_q.push_back(id);
        // old stories go; never one that is armed, waits for its comparison record or holds a position
        let mut tries = 0;
        while d.ids_q.len() > IDS && tries < 64 {
            tries += 1;
            let Some(o) = d.ids_q.pop_front() else { break };
            if d.wins.contains_key(&o) || d.pend.contains(&o) || open.contains(&o) { d.ids_q.push_back(o); continue; }
            d.ids.remove(&o);
        }
        d.st[k].armed += 1;
        self.launches.insert(p.mint, launch.clone());
        // no T2 / re-arm filter state on this window: no FP-NOBOT cell, no fee arm, no bot depth copy, no holder floors, no fleet /
        // rival snapshot. The global rules stay (send_gate, the caps, the deadline, the ATA guard, the per-send blocklist)
        self.sh.wins.lock().unwrap().push(SWin { id, mint: p.mint, launch, st_ns, stop_ns: u64::MAX, en_slot: p.hi + 1, vsol: p.ref_vsol, vtok: p.ref_vtok, fr: p.fr, pos: (p.s, p.idx, 0), pace: pl::Pace::new(st_ns, v.k, slot_ns), n: 0,
            done: false, spend: v.size, rearm: false, ob6: 0.0, grd: Grd::default(), fpg: None, fab: None, blk, bd: None, g43: Default::default(), p46: None, rfl: Default::default(), rg: Default::default(), pd7: None, mh1: None, bt: Some(bw), wf1: None });
        self.armed.insert(p.mint, id);
        self.f47_arm(id);
        self.tapes.entry(p.mint).or_insert_with(|| (VecDeque::new(), 0));
        let user = self.user;
        self.wins.insert(id, Win { id, mint: p.mint, whale: user, trig_slot: p.s, en_slot: p.hi + 1, armed_at: Instant::now(), stop_at: None, sent: 0, resolved: 0, unseen: 0,
            last_deadline: 0, disarmed: None, filled: false, checked: false, quiet: 0, qj: None, qkey: None, q_others: None, dl: None, excl: Vec::new() });
        let mut r = serde_json::json!({"ev": "presend_live_bt_arm", "kind": KEY[k], "w": id, "mint": b58(&p.mint), "state": p.s, "idx": p.idx, "arm": {"bt1": p.arm[0], "bt2": p.arm[1]}, "score": p.score, "armed": [p.lo, p.hi], "slot": slot,
            "ref": {"vsol": p.ref_vsol, "vtok": p.ref_vtok}, "size": v.size, "k": v.k, "exit_slots": v.exit_slots, "fr": p.fr, "upd": p.upd, "t": now});
        if show { r["limit"] = frac.into(); r["drop_price"] = b1::drop_of(frac).into(); r["lim_vsol"] = ((p.ref_vsol as f64 * frac) as u64).into(); }
        if show_x { r["exit"] = xk.json(); }
        // dip60: the holders at the arm (always); the skip per kind once a holder value is or was set
        r["hold"] = p.h.json(); r["would_skip"] = b1::would_skip(&p.arm, &p.h).into();
        if show_h { r["skip_k"] = serde_json::json!({"bt1": p.skip[0], "bt2": p.skip[1]}); }
        // dip61: the timing the window's tries go with now (only once a dip61 value is or was set)
        if self.d61.show { let c = &self.d61.cur; r["d61"] = serde_json::json!({"gap_ms": c.gap_ms, "lead_ms": c.lead_ms, "dl": c.dl, "cu_price": c.bt_cu}); }
        // dip62h: the creator-exit verdict at the arm (only with the annotation on)
        if let Some(c) = p.cr { r["crexit"] = c.json(); }
        self.rec(r);
        id
    }

    /// the token's next armed state while its live window is still up: the window moves on in place (new reference, new slots; the
    /// first try of the new slot goes at once)
    fn bt_update(&mut self, id: u64, p: &b1::Plan, k: usize) {
        let slot_ns = arbx::feeds::entries::SLOT_US.load(Ordering::Relaxed) * 1_000;
        let blk = self.bl_send_hit(&p.mint);
        let Some(bw) = self.bt_w_of(p, k) else { return };
        let Some(d) = self.bt.as_mut() else { return };
        // dip62f: the kind's own size ("bt1_size" / "bt2_size" not set: bt_size, as before)
        let v = Vals { k: d.sh.t61.k(k), size: d.size_of(k), ..d.v };
        let dl = d.sh.t61.dl();
        let (frac, xk) = (d.lim[k], d.x[k]);
        if let Some(w) = d.wins.get_mut(&id) { w.dl = w.dl.max(dl); w.kind = k; w.s = p.s; w.idx = p.idx; w.lo = p.lo; w.hi = p.hi; w.hi_max = w.hi_max.max(p.hi); w.rf = (p.ref_vsol, p.ref_vtok); w.lim = p.ref_vsol as f64 * frac; w.frac = frac; }
        if let Some(s) = d.ids.get_mut(&id) {
            s.kind = k; s.size = v.size; s.lim = frac; s.x = xk; s.k = v.k; s.exit_slots = v.exit_slots; s.cur = (p.s, p.arm, p.score, (p.ref_vsol, p.ref_vtok)); s.h = p.h;
            // (a late trade's update replaces the same state's reference)
            match s.refs.back_mut() { Some(x) if x.0 == p.s => x.1 = (p.ref_vsol, p.ref_vtok), _ => { s.states += 1; s.refs.push_back((p.s, (p.ref_vsol, p.ref_vtok))); if s.refs.len() > 8 { s.refs.pop_front(); } } }
        }
        d.st[k].updates += 1;
        if let Some(s) = self.sh.wins.lock().unwrap().iter_mut().find(|s| s.id == id) {
            s.vsol = p.ref_vsol; s.vtok = p.ref_vtok; s.fr = p.fr; s.pos = (p.s, p.idx, 0); s.en_slot = p.hi + 1; s.spend = v.size; s.blk = blk;
            s.pace = pl::Pace::new(arbx::fast::mono_ns(), v.k, slot_ns);
            s.bt = Some(bw);
        }
        if let Some(w) = self.wins.get_mut(&id) { w.en_slot = p.hi + 1; w.trig_slot = p.s; }
    }

    /// a T2 / wide trigger arms on `mint`, a re-arm check runs on it, or PD7 arms it: an armed BT window gives the token up
    pub(super) fn bt_take_over(&mut self, mint: &Pk) {
        let Some(d) = self.bt.as_ref() else { return };
        if let Some(&id) = d.by_mint.get(mint) { if self.armed.get(mint) == Some(&id) { self.disarm(id, "superseded"); } }
    }

    /// disarm(): a BT window ended: its record's part (None: not one)
    pub(super) fn bt_end(&mut self, id: u64, why: &'static str) -> Option<(&'static str, serde_json::Value)> {
        let d = self.bt.as_mut()?;
        let w = d.wins.remove(&id)?;
        if d.by_mint.get(&w.mint) == Some(&id) { d.by_mint.remove(&w.mint); }
        let s = d.ids.get_mut(&id)?;
        s.end = Some(why); s.ended = Some(Instant::now());
        *d.st[s.kind].ends.entry(why).or_default() += 1;
        if !s.units.is_empty() && !d.pend.contains(&id) { d.pend.push_back(id); }
        let mut j = serde_json::json!({"state": w.s, "armed": [w.lo, w.hi], "states": s.states, "end": why, "crosses": s.units.len()});
        if d.show_lim { j["limit"] = w.frac.into(); }
        Some((KEY[s.kind], j))
    }

    // ---- the tries -----------------------------------------------------------------------------------------------------

    /// drain_atts: a registered BT try (its own counts; the T2 per-path / per-client counts never see it)
    pub(super) fn bt_att(&mut self, a: &Att) {
        let Some(d) = self.bt.as_mut() else { return };
        let Some(s) = d.ids.get_mut(&a.w) else { return };
        s.sent += 1;
        d.st[s.kind].per_path.entry(a.path.clone()).or_default()[0] += 1;
    }

    /// resolve(): a BT try's result (its own counts)
    pub(super) fn bt_resolved(&mut self, att: &Att, res: &str) {
        let Some(d) = self.bt.as_mut() else { return };
        let Some(s) = d.ids.get_mut(&att.w) else { return };
        *s.results.entry(res.to_string()).or_default() += 1;
        let st = &mut d.st[s.kind];
        *st.landed.entry(res.to_string()).or_default() += 1;
        let c = st.per_path.entry(att.path.clone()).or_default();
        if res == "ok" { c[1] += 1; } else if res != "unseen" { c[2] += 1; }
    }

    /// on_arrival: a landed FAILED BT try's fee (its kind's own budget; never the run's 24 h fee budget)
    pub(super) fn bt_failed(&mut self, w: u64, fee: u64) {
        if let Some(d) = self.bt.as_mut() { if let Some(k) = d.ids.get(&w).map(|s| s.kind) { d.st[k].fee_failed += fee; } }
        self.bt_budget_check();
    }

    /// who traded the token between the crossing trade and our tx (the tape): the record's "behind"
    fn bt_behind(&self, mint: &Pk, cross: (u64, u32), ours: (u64, u32)) -> serde_json::Value {
        let Some((tp, _)) = self.tapes.get(mint) else { return serde_json::Value::Null };
        let (mut buys, mut sells, mut first): (u32, u32, Vec<serde_json::Value>) = (0, 0, Vec::new());
        let mut seen: FxHashSet<(u64, u32, i32)> = FxHashSet::default();
        let mut v: Vec<&pl::Trade> = tp.iter().filter(|t| (t.s, t.i) > cross && (t.s, t.i) < ours && t.user != self.user).collect();
        v.sort_by_key(|t| t.pos());
        for t in v {
            if !seen.insert(t.pos()) { continue; }
            if t.buy { buys += 1; } else { sells += 1; }
            if first.len() < 6 { first.push(serde_json::json!({"slot": t.s, "idx": t.i, "user": b58(&t.user)[..8].to_string(), "buy": t.buy, "sol": t.sol})); }
        }
        serde_json::json!({"n": buys + sells, "buys": buys, "sells": sells, "first": first})
    }

    /// tick: a BT try's landing record: its kind, the armed slot it was signed for, where it landed against the crossing sell
    pub(super) fn bt_land_rec(&mut self, r: &mut serde_json::Value, l: &Land) {
        let Some(kind) = self.bt_kind(l.att.w) else { return };
        r["kind"] = kind.into();
        // dip61: the slot the try was signed for (its armed slot; = its deadline while "bt_deadline_slots" is 0)
        let (sign, late_ok) = (l.att.slot, l.att.deadline > l.att.slot);
        // the reference of the armed slot it was signed for (the state of the last slot before it, at most 2 back); the curve at its signing
        let rf = self.bt.as_ref().and_then(|d| d.ids.get(&l.att.w)).and_then(|s| s.ref_of(sign));
        let mut j = serde_json::json!({"armed_slot": sign, "spend": l.att.x46.spend, "state": rf.map(|x| x.0), "ref_vsol": rf.map(|x| x.1.0), "ref_vtok": rf.map(|x| x.1.1), "sign_vsol": l.att.x46.sv, "min_out": l.att.min_out});
        // the crossing sell of its armed slot (dip61: a try with a longer deadline that landed later: else the one of the slot it landed in)
        let cslot = self.bt.as_ref().and_then(|d| d.ids.get(&l.att.w)).and_then(|s| unit_slot(s, sign, late_ok.then_some(l.slot)));
        let cross = self.bt.as_ref().and_then(|d| d.ids.get(&l.att.w)).and_then(|s| s.units.iter().find(|u| cslot.is_some() && u.cross.is_some_and(|c| Some(c.0) == cslot))).and_then(|u| u.cross);
        if let (Some(c), Some(idx), true) = (cross, l.idx, l.res != "unseen") {
            j["cross"] = serde_json::json!({"slot": c.0, "idx": c.1, "vsol": c.3});
            j["slots_after_cross"] = (l.slot as i64 - c.0 as i64).into();
            if l.slot == c.0 { j["pos_after_cross"] = (idx as i64 - c.1 as i64).into(); }
            if (l.slot, idx as u32) > (c.0, c.1) { j["behind"] = self.bt_behind(&l.att.mint, (c.0, c.1), (l.slot, idx as u32)); }
        }
        if let Some(d) = self.bt.as_ref().filter(|d| d.show_lim) { if let Some(s) = d.ids.get(&l.att.w) { j["limit"] = s.lim.into(); } }
        // dip61 THE SLOT+1 SHADOW (log only): where it landed against the slot it was signed for; a try that died at a one-slot deadline
        // exactly one slot late: would its buy have passed its limit at its position (the tape's curve just before it)
        if let (Some(idx), true) = (l.idx, l.res != "unseen") {
            // (the token's last trade on the tape before its position; none since the arm: the curve the try was signed on)
            let tape = self.tapes.get(&l.att.mint).and_then(|(tp, _)| tp.iter().filter(|t| (t.s, t.i as u64) < (l.slot, idx)).max_by_key(|t| (t.s, t.i, t.j))).map(|t| (t.vsol, t.vtok));
            let (pre, src) = match tape { Some(x) => (Some(x), "tape"), None => (Some((l.att.x46.sv, l.att.x46.st)).filter(|x| x.0 > 0 && x.1 > 0), "sign") };
            if let Some(d) = self.bt.as_mut() {
                if let Some(s) = d.ids.get_mut(&l.att.w) {
                    let mut x = ps61::dl1(sign, l.att.deadline, l.slot, &l.res, pre, l.att.x46.spend, l.att.x46.fr, l.att.x46.min, s.fill.is_some());
                    if x.get("would_fill").is_some_and(|v| !v.is_null()) { x["pre"] = src.into(); }
                    if d.st[s.kind].dl1.add(&x, !s.dl1w) { s.dl1w = true; }
                    j["dl1"] = x;
                }
            }
        }
        r["bt"] = j.clone();
        let (n, res, slot, idx, path) = (l.att.n, l.res.clone(), l.slot, l.idx, l.att.path.clone());
        if let Some(u) = self.bt.as_mut().and_then(|d| d.ids.get_mut(&l.att.w)).and_then(|s| s.units.iter_mut().find(|u| cslot.is_some() && u.cross.is_some_and(|c| Some(c.0) == cslot))) {
            if u.lands.len() < 12 { j["n"] = n.into(); j["res"] = res.into(); j["slot"] = slot.into(); j["idx"] = idx.into(); j["path"] = path.into(); u.lands.push(j); }
        }
    }

    // ---- the position --------------------------------------------------------------------------------------------------

    /// fill_inner: a BT try filled (its kind's own counts; the story's fill)
    pub(super) fn bt_fill(&mut self, att: &Att, t: &pl::Trade, fee: u64, window_open: bool) -> Option<(&'static str, serde_json::Value)> {
        if !self.bt_w(att.w) { return None; }
        // dip61: the slot the try was signed for (= its deadline while "bt_deadline_slots" is 0); a fill a slot later belongs to the crossing
        // sell of its own armed slot, else to the one of the slot it landed in
        let sign = att.slot;
        let cslot = self.bt.as_ref().and_then(|d| d.ids.get(&att.w)).and_then(|s| unit_slot(s, sign, (att.deadline > sign).then_some(t.s)));
        let cu = self.bt.as_ref().and_then(|d| d.ids.get(&att.w)).and_then(|s| s.units.iter().find(|u| cslot.is_some() && u.cross.is_some_and(|c| Some(c.0) == cslot))).map(|u| (u.cross, u.xs));
        let (cross, xs) = (cu.and_then(|x| x.0), cu.and_then(|x| x.1));
        let behind = cross.filter(|c| (t.s, t.i) > (c.0, c.1)).map(|c| self.bt_behind(&t.mint, (c.0, c.1), (t.s, t.i)));
        let d = self.bt.as_mut()?;
        d.own_atas.insert(t.mint);
        let show = d.show_lim;
        let s = d.ids.get_mut(&att.w)?;
        let st = &mut d.st[s.kind];
        st.fills += 1; st.fee_fills += fee; st.tips += att.tip;
        if !window_open { st.late_fills += 1; }
        let entry = t.sol as f64 / (t.tok as f64).max(1.0);
        let rf = s.ref_of(sign);
        // THE PRICE CHECK: the tokens the paper's own formula gives for this SOL at the level we really landed on (standard curve)
        let v_pre = t.vsol.saturating_sub(t.sol) as f64;
        let tokens_curve = if v_pre > 0.0 { ((b1::K_STD / v_pre) * t.sol as f64 / (v_pre + t.sol as f64)).floor() as u64 } else { 0 };
        let mut j = serde_json::json!({"state": rf.map_or(s.cur.0, |x| x.0), "arm": {"bt1": s.cur.1[0], "bt2": s.cur.1[1]}, "score": s.cur.2, "armed_slot": sign, "slot": t.s, "idx": t.i, "tokens": t.tok, "sol_in": t.sol, "p_entry": entry,
            "vsol_pre": if t.buy { t.vsol.saturating_sub(t.sol) } else { t.vsol },
            "tokens_curve": tokens_curve, "ref_vsol": rf.map(|x| x.1.0), "sign_vsol": att.x46.sv, "min_out": att.min_out, "limit_p": att.lim, "exit_slots": s.exit_slots, "path": att.path, "tip": att.tip, "fee": fee});
        match cross {
            Some(c) => {
                j["cross"] = serde_json::json!({"slot": c.0, "idx": c.1, "vsol": c.3});
                // dip60: the crossing sell (log only, never a rule): its wallet, SOL and % of the supply
                if let Some((sol, tok)) = xs { j["cross_sell"] = serde_json::json!({"user": b58(&c.2), "sol": sol as f64 / 1e9, "pct": tok as f64 / b1::SUPPLY * 100.0}); }
                j["slots_after_cross"] = (t.s as i64 - c.0 as i64).into();
                if t.s == c.0 { j["pos_after_cross"] = (t.i as i64 - c.1 as i64).into(); st.same_slot += 1; st.pos_sum += (t.i as u64).saturating_sub(c.1 as u64); st.pos_n += 1; } else { st.later_slot += 1; }
            }
            // the crossing trade was not seen before our fill (it can still arrive): the fill gets its own unit
            None => { if t.s > sign { st.later_slot += 1; } else { st.same_slot += 1; } }
        }
        if let Some(b) = behind { j["behind"] = b; }
        if show { j["limit"] = s.lim.into(); j["drop_price"] = b1::drop_of(s.lim).into(); }
        // dip61: a fill of a try with a longer deadline says so (the slots it landed after the slot it was signed for)
        if att.deadline > sign { j["dl"] = (att.deadline - sign).into(); j["late"] = (t.s as i64 - sign as i64).into(); }
        if d.show_x { j["exit_cfg"] = s.x.json(); }
        // dip60: the holders of the state the fill stands on (the window's newest state)
        j["hold"] = s.h.json(); j["would_skip"] = b1::would_skip(&s.cur.1, &s.h).into();
        // dip59: the exit track of this position (both exits; one per window)
        if !d.xq.iter().any(|q| q.w == att.w) && d.xq.len() < 64 {
            d.xq.push(Xq { w: att.w, mint: t.mint, kind: s.kind, x: s.x, exit_slots: s.exit_slots, land: t.s, land_vsol: t.vsol, last_buy: t.s, vsol: t.vsol, timer: None, quiet: None, open: true, sold: None });
        }
        s.fill = Some(j.clone());
        let (us, urf) = rf.unwrap_or((s.cur.0, s.cur.3));
        match s.units.iter_mut().find(|u| (cslot.is_some() && u.cross.is_some_and(|c| Some(c.0) == cslot)) || u.s == us) {
            Some(u) => u.fill = true,
            None => s.units.push(Unit { s: us, arm: s.cur.1, score: s.cur.2, rf: urf, cross: None, lands: Vec::new(), paper: None, at: Instant::now(), fill: true, lim: s.lim, xs: None }),
        }
        let kind = KEY[s.kind];
        if !d.pend.contains(&att.w) { d.pend.push_back(att.w); }
        Some((kind, j))
    }

    /// the cap's count for the sender (after a fill / a close)
    pub(super) fn bt_pos_sync(&mut self) {
        let Some(d) = self.bt.as_ref() else { return };
        let n = self.pos.values().filter(|p| d.is_win(p.w)).count() as u64;
        d.sh.open_pos.store(n, Ordering::Relaxed);
    }

    /// exit(): a BT position's exit decision
    pub(super) fn bt_exit_note(&mut self, w: u64, why: &'static str, slot: u64, val: f64, held: i64) {
        let Some(d) = self.bt.as_mut() else { return };
        let Some(s) = d.ids.get_mut(&w) else { return };
        *d.st[s.kind].exits.entry(why).or_default() += 1;
        if s.exit.is_none() { s.exit = Some(serde_json::json!({"why": why, "slot": slot, "slots_held": held, "value": if val.is_nan() { serde_json::Value::Null } else { serde_json::json!(val) }})); }
    }

    /// close_pos: a BT position is done: its kind's counts, the fast loss estimate (the feed's curve P&L less the buys' fees and tips)
    pub(super) fn bt_close(&mut self, p: &PPos, sold: bool) {
        if !self.bt_w(p.w) { return; }
        let est = p.curve_pnl().map(|c| c - p.fees() as i64 - p.tips() as i64);
        let j = serde_json::json!({"result": if sold { "sold" } else { "UNSOLD" }, "curve_pnl": p.curve_pnl(), "sol_in": p.sol_in(), "sol_out": (!p.sell_lands.is_empty()).then(|| p.sol_out()), "sell_land": p.sell_lands.last(),
            "sell_slot": p.sell_lands.last().map(|x| x.0), "sell_slots_after_fill": p.sell_lands.last().map(|x| x.0 as i64 - p.land.0 as i64), "rounds": p.round, "sells": p.sells.len(), "held_s": p.opened.elapsed().as_secs_f64(),
            "fees": p.fees(), "tips": p.tips()});
        if let Some(d) = self.bt.as_mut() {
            if let Some(s) = d.ids.get_mut(&p.w) {
                let st = &mut d.st[s.kind];
                st.closed += 1;
                if !sold { st.unsold += 1; }
                // an UNSOLD position counts at its whole cost until its realized result is in
                st.est += est.unwrap_or(-(p.sol_in() as i64));
                s.close = Some(j); s.closed = Some(Instant::now());
            }
            // dip59: the exit track goes on until both exits have decided (its shadow record then)
            let why = p.exit.map_or("closed", |e| e.0);
            let slot = p.exit.map_or(0, |e| e.1);
            if let Some(q) = d.xq.iter_mut().find(|q| q.w == p.w) { q.open = false; q.sold = Some((why, slot)); }
        }
        self.bt_pos_sync();
        self.bt_budget_check();
    }

    /// a real fill of ANOTHER kind on a followed token (the paper record's `other_fill`)
    pub(super) fn bt_our_fill(&mut self, mint: &Pk, slot: u64, w: u64) {
        if self.bt.is_none() || self.bt_w(w) { return; }
        let kind = if self.rearm_w(w) { "rearm" } else if self.pd7_w(w) { self.pd7_kind(w) } else if self.mh1_w(w) { "mh1" } else if self.wd_win(w).is_some() { "wide" } else { "t2" };
        let Some(d) = self.bt.as_mut() else { return };
        if d.young.contains_key(mint) { d.send(Msg::OurFill { mint: *mint, slot, kind }); }
    }

    // ---- dip59: the exits ----------------------------------------------------------------------------------------------

    /// the executed feed entered slot `n` (slot n - 1 is complete): each track's timer / quiet decision; a quiet-mode position's
    /// sell at once; the shadow record of a closed position whose two exits have both decided
    pub(super) fn bt_xq_clock(&mut self, n: u64) {
        let Some(d) = self.bt.as_mut() else { return };
        let mut sell: Vec<(Pk, u64, usize)> = Vec::new();
        for q in d.xq.iter_mut() {
            if q.timer.is_none() && n >= q.land + q.exit_slots { q.timer = Some((n, q.vsol)); }
            if q.quiet.is_none() {
                if quiet_due(&q.x, n, q.land, q.last_buy) {
                    q.quiet = Some((n, q.vsol, "quiet"));
                    if q.x.quiet && q.open { sell.push((q.mint, q.w, q.kind)); }
                } else if n >= q.land + q.x.cap { q.quiet = Some((n, q.vsol, "cap")); }
            }
        }
        for (m, w, k) in sell {
            if self.pos.get(&m).is_some_and(|p| p.w == w && p.exit.is_none()) {
                if let Some(d) = self.bt.as_mut() { d.x_quiet_sells[k] += 1; }
                self.exit(&m, "bt-quiet", n, f64::NAN, arbx::feeds::clock::now_ns());
            }
        }
        self.bt_xq_flush(false);
    }

    /// the shadow records of the tracks that are done (`all`: the run's end: every track, what it has)
    fn bt_xq_flush(&mut self, all: bool) {
        let Some(d) = self.bt.as_mut() else { return };
        let (done, keep): (Vec<Xq>, Vec<Xq>) = std::mem::take(&mut d.xq).into_iter().partition(|q| all || (!q.open && q.timer.is_some() && q.quiet.is_some()));
        d.xq = keep;
        d.x_shadows += done.len() as u64;
        let now = arbx::feeds::clock::now_ns();
        for q in done {
            let px = |v: u64| if q.land_vsol > 0 { (v as f64 / q.land_vsol as f64).powi(2) } else { f64::NAN };
            let r = serde_json::json!({"ev": "presend_live_bt_exit_shadow", "kind": KEY[q.kind], "w": q.w, "mint": b58(&q.mint), "mode": q.x.mode(), "exit": q.x.json(), "exit_slots": q.exit_slots, "land_slot": q.land, "land_vsol": q.land_vsol,
                "timer": q.timer.map(|t| serde_json::json!({"slot": t.0, "held": t.0 - q.land, "vsol": t.1, "price_x": px(t.1)})),
                "quiet": q.quiet.map(|t| serde_json::json!({"slot": t.0, "held": t.0 - q.land, "vsol": t.1, "price_x": px(t.1), "by": t.2})),
                "quiet_vs_timer": match (q.quiet, q.timer) { (Some(a), Some(b)) if b.1 > 0 => serde_json::json!((a.1 as f64 / b.1 as f64).powi(2)), _ => serde_json::Value::Null },
                "real": q.sold.map(|s| serde_json::json!({"why": s.0, "slot": s.1})), "open": q.open, "complete": q.timer.is_some() && q.quiet.is_some(), "t": now});
            self.rec(r);
        }
    }

    // ---- tick / status / finish ----------------------------------------------------------------------------------------

    /// tick: the control keys, the preload's file, the thread's messages, the realized results, the budgets, the comparison records
    pub(super) fn bt_tick(&mut self) {
        if self.bt.is_none() { return; }
        self.bt_ctl_check(false);
        self.bt_preload_check();
        if self.bt.as_ref().is_some_and(|d| !d.up_rx.is_empty()) { self.bt_ups(None, &|_| false); }
        if let Some(d) = self.bt.as_mut() {
            let mut led_up: Vec<(Pk, (u64, i64))> = Vec::new();
            while let Ok((w, pnl)) = d.rz_rx.try_recv() {
                let Some(s) = d.ids.get_mut(&w) else { continue };
                let st = &mut d.st[s.kind];
                st.realized += pnl; st.realized_n += 1;
                if pnl > 0 { st.wins += 1; }
                s.realized = Some(s.realized.unwrap_or(0) + pnl);
                // dip60: the BT creator ledger (one position per window; every realized part summed)
                if let Some(cr) = s.h.creator {
                    let e = d.led.entry(cr).or_insert((0, 0));
                    if !s.led { e.0 += 1; s.led = true; }
                    e.1 += pnl;
                    led_up.push((cr, *e));
                    d.led_dirty = true;
                }
            }
            for (cr, v) in led_up { d.send(Msg::Led(cr, v)); }
        }
        self.bt_bots_check();
        self.bt_led_save(false);
        self.bt_pos_sync();
        self.bt_budget_check();
        self.bt_cmp(false);
        self.bt_dl1_rec(false);
    }

    /// dip61: the slot+1 shadow's running counts (log only): one record every 10 min while they move; `all`: the run's end
    fn bt_dl1_rec(&mut self, all: bool) {
        let Some(d) = self.bt.as_mut() else { return };
        let cur = [d.st[0].dl1, d.st[1].dl1];
        if cur == d.dl1_last || (!all && d.dl1_at.is_some_and(|t| t.elapsed() < Duration::from_secs(600))) { return; }
        d.dl1_last = cur; d.dl1_at = Some(Instant::now());
        let lead = d.sh.t61.lead_sent.load(Ordering::Relaxed);
        let v = self.d61.cur;
        self.rec(serde_json::json!({"ev": "presend_live_bt_dl1", "kind": "bt", "bt1": cur[0].json(), "bt2": cur[1].json(), "lead_tries": lead, "values": v.json(), "t": arbx::feeds::clock::now_ns()}));
    }

    /// dip60: the FP-NOBOT list changed on disk (checked every 30 s): reloaded for BT; a bad read keeps the last good list
    fn bt_bots_check(&mut self) {
        let Some(d) = self.bt.as_mut() else { return };
        let Some(path) = d.cfg.bots.clone() else { return };
        let Some((mt0, at)) = d.bots_ctl else { return };
        if at.elapsed() < Duration::from_secs(30) { return; }
        let mt = std::fs::metadata(&path).and_then(|m| m.modified()).ok();
        d.bots_ctl = Some((mt, Instant::now()));
        if mt == mt0 || mt.is_none() { return; }
        let now = arbx::feeds::clock::now_ns();
        match bots_load(&path) {
            Ok((set, m)) => {
                let was = d.bots_n;
                d.bots_n = set.len(); d.bots_meta = m.clone();
                d.send(Msg::Bots(set));
                self.rec(serde_json::json!({"ev": "presend_live_bt_bots", "ok": true, "path": path, "list": m, "was_n": was, "t": now}));
            }
            Err(e) => { let kept = d.bots_n; self.rec(serde_json::json!({"ev": "presend_live_bt_bots", "ok": false, "path": path, "err": e, "kept_n": kept, "t": now})); }
        }
    }

    /// dip60: the BT creator ledger to its state file (every 60 s when it changed; `all`: now). Never over a file that did not read
    fn bt_led_save(&mut self, all: bool) {
        let Some(d) = self.bt.as_mut() else { return };
        let Some(path) = d.cfg.cr_state.clone() else { return };
        if d.led_bad.is_some() || !d.led_dirty || (!all && d.led_saved.is_some_and(|t| t.elapsed() < Duration::from_secs(60))) { return; }
        let tmp = format!("{path}.tmp");
        let body = led_json(&d.led).to_string();
        let ok = std::fs::write(&tmp, body).and_then(|_| std::fs::rename(&tmp, &path));
        d.led_saved = Some(Instant::now());
        match ok {
            Ok(()) => { d.led_dirty = false; d.led_saves += 1; }
            Err(e) => { let now = arbx::feeds::clock::now_ns(); let n = d.led.len(); self.rec(serde_json::json!({"ev": "presend_live_bt_ledger", "ok": false, "path": path, "err": e.to_string(), "creators": n, "t": now})); }
        }
    }

    /// the comparison records of the crossed / filled states whose story is complete (`all`: the run's end)
    fn bt_cmp(&mut self, all: bool) {
        let mut out: Vec<serde_json::Value> = Vec::new();
        if let Some(d) = self.bt.as_mut() {
            let show = d.show_lim;
            let mut keep = VecDeque::new();
            while let Some(id) = d.pend.pop_front() {
                let Some(s) = d.ids.get_mut(&id) else { continue };
                let old = |t: Option<Instant>, secs: u64| t.is_some_and(|t| t.elapsed() >= Duration::from_secs(secs));
                let (realized, closed, kind, size) = (s.realized, s.closed, s.kind, s.size);
                let sz = if size >= 425_000_000 { "0.50" } else { "0.35" };
                let mut left = Vec::new();
                for u in std::mem::take(&mut s.units) {
                    let ready = all || if u.fill { (realized.is_some() && u.paper.is_some()) || old(closed, 60) } else { u.paper.is_some() || u.at.elapsed() >= Duration::from_secs(30) };
                    if !ready { left.push(u); continue; }
                    let fill = if u.fill { s.fill.clone() } else { None };
                    let cells = u.paper.as_ref().map(|p| p["cells"].clone());
                    // the paper cell our fill is nearest to: the first row at least as far behind the dump as we landed (a later slot: "next")
                    let near_row = fill.as_ref().map(|f| match f["pos_after_cross"].as_i64() { Some(p) if p >= 0 => b1::ROWS.iter().find(|r| **r >= 0 && **r as i64 >= p).copied().unwrap_or(40), _ => -1 });
                    let c20 = cells.as_ref().map(|c| c[format!("20|{sz}")].clone());
                    let near = match (near_row, cells.as_ref()) { (Some(r), Some(c)) => { let mut x = c[format!("{r}|{sz}")].clone(); x["row"] = r.into(); Some(x) } _ => None };
                    let st = &mut d.st[kind];
                    if let Some(c) = c20.as_ref().filter(|c| c["fill"] == true) { st.paper_fills += 1; st.paper_pnl += c["pnl"].as_f64().unwrap_or(0.0); }
                    let vs = match (&fill, &near) {
                        (Some(f), Some(n)) if n["fill"] == true => Some(serde_json::json!({"tokens_ratio": f["tokens"].as_f64().unwrap_or(0.0) / n["tokens"].as_f64().unwrap_or(1.0).max(1.0),
                            "price_check": f["tokens"].as_f64().unwrap_or(0.0) / f["tokens_curve"].as_f64().unwrap_or(1.0).max(1.0), "own_trades_in_paper_tape": u.paper.as_ref().map(|p| p["own_trades"].clone()),
                            "vsol_at_fill_live": f["vsol_pre"].as_f64().map(|v| v / 1e9), "vsol_at_fill_paper": n["vsol"], "realized_sol": realized.map(|x| x as f64 / 1e9), "paper_pnl": n["pnl"],
                            "paper_net": n["pnl"].as_f64().map(|x| x - b1::TRIP_FEE as f64 / 1e9), "paper_exit_slot": n["exit_slot"]})),
                        _ => None,
                    };
                    let mut r = serde_json::json!({"ev": "presend_live_bt_cmp", "kind": KEY[kind], "w": id, "mint": b58(&s.mint), "slot": u.s, "arm": {"bt1": u.arm[0], "bt2": u.arm[1]}, "score": u.score, "ref_vsol": u.rf.0,
                        "lim_vsol": (u.rf.0 as f64 * u.lim) as u64, "size": size, "k": s.k, "exit_slots": s.exit_slots, "t_arm": s.t_arm, "end": s.end,
                        "cross": u.cross.map(|c| serde_json::json!({"slot": c.0, "idx": c.1, "user": b58(&c.2), "vsol": c.3})), "tries": {"sent_window": s.sent, "results_window": s.results, "lands": u.lands},
                        "filled": u.fill, "fill": fill, "exit": if u.fill { s.exit.clone() } else { None }, "close": if u.fill { s.close.clone() } else { None }, "realized": if u.fill { realized } else { None },
                        "realized_sol": if u.fill { realized.map(|x| x as f64 / 1e9) } else { None }, "paper": u.paper.as_ref().map(|p| serde_json::json!({"cells": p["cells"], "paper_pos": p["paper_pos"], "gap": p["gap"], "dump": p["dump"]})),
                        "paper_20": c20, "paper_near": near, "vs_paper": vs, "t": arbx::feeds::clock::now_ns()});
                    if show { r["limit"] = u.lim.into(); }
                    out.push(r);
                    st.cmp += 1;
                }
                s.units = left;
                if !s.units.is_empty() { keep.push_back(id); }
            }
            d.pend = keep;
        }
        for r in out { self.rec(r); }
    }

    /// the 60 s status line's part ("" without the flags)
    pub(super) fn bt_status(&self) -> String {
        let Some(d) = self.bt.as_ref() else { return String::new() };
        let s = match d.inline.as_ref() { Some(w) => Snap { cnt: w.core.cnt.clone(), tokens: w.core.tokens(), wins: w.core.windows_open(), papers: w.core.papers_open(), recs: w.recs }, None => d.snap.lock().map(|s| s.clone()).unwrap_or_default() };
        let c = &s.cnt;
        let si = if d.v.size >= 425_000_000 { 1 } else { 0 };
        let mut o = String::new();
        for q in 0..2 {
            let name = KEY[q].to_uppercase();
            if !d.cfg.on[q] { continue; }
            let x = &c.seq[q];
            o += &format!(" | {name} {}{}{}: paper windows {} (armed slots {}, tries {} = {:.4} SOL) dumps {} | +20 {} SOL: {} fills {:+.4} net {:+.4} (stress {:+.4}); +40 net {:+.4}; next slot net {:+.4}",
                d.mode[q].s().to_uppercase(), d.latch[q].map(|w| format!(" (held: {w})")).unwrap_or_default(), if q == 1 { d.no_model.map(|c| format!(" ({c})")).unwrap_or_default() } else { String::new() },
                x.windows, x.armed_slots, x.tries, x.tries as f64 * b1::FAIL_FEE as f64 / 1e9, x.dumps, if si == 1 { "0.5" } else { "0.35" }, x.fills[b1::ROW20][si], x.pnl[b1::ROW20][si], x.net(b1::ROW20, si, b1::FAIL_FEE),
                x.stress[b1::ROW20][si], x.net(2, si, b1::FAIL_FEE), x.net(3, si, b1::FAIL_FEE));
            if d.cfg.allow {
                let (t, v) = (&d.st[q], &d.v);
                o += &format!(" | {name} LIVE: plans {} armed {} (+{} moved on) not-armed {{{}}} ends {{{}}} crossed {} | tries sent {} dry {} results {:?} | fills {}/{} (same slot {}, later {}, mean {} behind) exits {{{}}} closed {} unsold {} | failed-try fees {:.6}/{:.6} SOL, fill fees {:.6}, tips {:.6} | realized {:+.6} SOL over {} ({} wins; estimate {:+.6}), loss cap {:.3}{} | paper +20 of the crossed live windows: {} fills {:+.4} | budget trips {}",
                    t.plans, t.armed, t.updates, sorted(&t.skips), sorted(&t.ends), t.crossed, d.sh.sent[q].load(Ordering::Relaxed), d.sh.dry[q].load(Ordering::Relaxed), t.landed, t.fills, v.max_fills, t.same_slot, t.later_slot,
                    if t.pos_n > 0 { format!("{:.0}", t.pos_sum as f64 / t.pos_n as f64) } else { "?".into() }, sorted(&t.exits), t.closed, t.unsold, t.fee_failed as f64 / 1e9, v.fee_budget as f64 / 1e9, t.fee_fills as f64 / 1e9, t.tips as f64 / 1e9,
                    t.realized as f64 / 1e9, t.realized_n, t.wins, t.est as f64 / 1e9, v.loss_cap as f64 / 1e9, if v.minutes > 0 { format!(", time limit {} min", v.minutes) } else { String::new() }, t.paper_fills, t.paper_pnl, t.trips);
            }
        }
        let e = &c.seq[2];
        o += &format!(" | BT either rule: windows {} dumps {} fills {} net {:+.4} | on a token another kind had: windows {} fills {} ({:+.4}) | armed at once max {} (over {}: {} slots) | states {} tokens {} open {} papers {} | fed {} dropped {} late {} | size {:.2} k {} exit {} cut {} model {} | records {}{}",
            e.windows, e.dumps, e.fills[b1::ROW20][si], e.net(b1::ROW20, si, b1::FAIL_FEE), e.other, e.other_fills, e.other_pnl, c.at_once_max, d.v.max_windows, c.over_cap_slots, c.states, s.tokens, s.wins, s.papers, d.fed, d.dropped, c.late,
            d.v.size as f64 / 1e9, d.v.k, d.v.exit_slots, d.cut(), d.model_age_h().map_or("none".to_string(), |h| format!("{h:.1} h old")), s.recs, if d.ctl_errors > 0 { format!(" (control errors {})", d.ctl_errors) } else { String::new() });
        if d.show_size { o += &format!(" | BT SIZE BT1 {} BT2 {} SOL (per-kind keys; the paper: bt_size)", d.size_of(0) as f64 / 1e9, d.size_of(1) as f64 / 1e9); }
        if d.show_lim {
            // dip59: per kind the active limit's paper (+20, the run's size) against the reference 0.96's
            o += " | BT LIMIT";
            for q in 0..2 {
                if !d.cfg.on[q] { continue; }
                let x = &c.seq[q];
                o += &format!(" {} {}: +20 net {:+.4} ({} fills) vs 0.96 {:+.4} ({} fills, {} dumps vs {});", KEY[q].to_uppercase(), d.lim[q], x.net(b1::ROW20, si, b1::FAIL_FEE), x.fills[b1::ROW20][si], x.r96.net(b1::ROW20, si, x.tries, b1::FAIL_FEE), x.r96.fills[b1::ROW20][si], x.dumps, x.r96.dumps);
            }
        }
        if d.show_x {
            o += &format!(" | BT EXIT BT1 {} BT2 {} (quiet slots / min hold / cap: {}/{}/{}, {}/{}/{}) | quiet sells {} / {} | exit shadows {} (open {})", d.x[0].mode(), d.x[1].mode(), d.x[0].q, d.x[0].min_hold, d.x[0].cap,
                d.x[1].q, d.x[1].min_hold, d.x[1].cap, d.x_quiet_sells[0], d.x_quiet_sells[1], d.x_shadows, d.xq.len());
        }
        if d.show_h {
            // dip60: the holder skip per kind: the values, the paper windows it took and their +20 cells (the paper is not filtered)
            o += " | BT HOLD";
            for q in 0..2 {
                if !d.cfg.on[q] { continue; }
                let (h, x) = (&d.h[q], &c.seq[q].hskip);
                o += &format!(" {} top1>={} bund>={} age<{}: skipped holder {} bundle {} age {} (dumps {}) +20 fills {} net {:+.4} stress {:+.4};", KEY[q].to_uppercase(), h.holder, h.bundle, h.min_age, x.windows[0], x.windows[1], x.windows[2], x.dumps,
                    x.fills, x.pnl - x.fills as f64 * b1::TRIP_FEE as f64 / 1e9, x.stress);
                if h.min_fpnb > 0 || h.cr_n > 0 || x.windows[3] + x.windows[4] > 0 { o += &format!(" bots>={} in {} slots: skipped {}; creator {}: skipped {};", h.min_fpnb, d.fp_slots, x.windows[3], h.cr_txt(), x.windows[4]); }
            }
            o += &format!(" ledger {} creator(s){} | FP-NOBOT list {} bot(s);", d.led.len(), if d.led_bad.is_some() { " (STATE FILE UNREADABLE: not written)" } else { "" }, d.bots_n);
        }
        // dip61: the slot+1 shadow (log only; once a live try landed)
        if d.cfg.allow && d.st.iter().any(|t| t.dl1.landed > 0) {
            o += " | BT DL+1 SHADOW";
            for q in 0..2 {
                let x = &d.st[q].dl1;
                if x.landed == 0 { continue; }
                o += &format!(" {} landed {}: in its slot {}, one slot late {} (would fill {} in {} windows, would not {}, unknown {}), later {};", KEY[q].to_uppercase(), x.landed, x.on_time, x.late1, x.would_fill, x.would_fill_windows, x.would_no, x.unknown, x.later);
            }
        }
        if d.cfg.allow {
            o += &format!(" | BT LIVE now: windows {}/{} positions {}/{} | not-sent {{{}}} | pause window {}", d.wins.len(), d.v.max_windows, d.sh.open_pos.load(Ordering::Relaxed), d.v.max_positions, sorted(&d.sh.skips.lock().unwrap()),
                if d.night { "not respected" } else { "respected" });
        }
        o
    }

    /// run_end's BT totals: the open windows / papers written, the comparison records, the thread's totals (None without the flags)
    pub(super) fn bt_finish(&mut self) -> Option<serde_json::Value> {
        self.bt.as_ref()?;
        self.bt_tick();
        self.bt_cmp(true);
        self.bt_xq_flush(true);
        self.bt_dl1_rec(true);
        let d = self.bt.as_mut()?;
        let tot = match (d.tx.take(), d.inline.as_mut()) {
            (Some(tx), _) => {
                let (atx, arx) = crossbeam_channel::bounded(1);
                let _ = tx.send_timeout(Msg::Stop(atx), Duration::from_secs(3));
                arx.recv_timeout(Duration::from_secs(5)).unwrap_or_else(|_| serde_json::json!({"err": "the bt thread did not answer"}))
            }
            (None, Some(w)) => { let (atx, arx) = crossbeam_channel::bounded(1); w.handle(Msg::Stop(atx)); arx.try_recv().unwrap_or_default() }
            _ => serde_json::Value::Null,
        };
        let live = |q: usize| {
            let (s, v) = (&d.st[q], &d.v);
            serde_json::json!({"mode": d.mode[q].s(), "held": d.latch[q], "plans": s.plans, "armed": s.armed, "updates": s.updates, "not_armed": map_json(&s.skips), "ends": map_json(&s.ends), "crossed": s.crossed,
                "tries": {"sent": d.sh.sent[q].load(Ordering::Relaxed), "dry": d.sh.dry[q].load(Ordering::Relaxed), "results": s.landed, "per_path_sent_ok_failed": s.per_path}, "fills": s.fills, "late_fills": s.late_fills,
                "landing": {"same_slot": s.same_slot, "later_slot": s.later_slot, "pos_mean": (s.pos_n > 0).then(|| s.pos_sum as f64 / s.pos_n as f64), "pos_n": s.pos_n}, "exits": map_json(&s.exits), "closed": s.closed, "unsold": s.unsold,
                "fee_failed": s.fee_failed, "fee_fills": s.fee_fills, "tips": s.tips, "realized": s.realized, "realized_sol": s.realized as f64 / 1e9, "realized_n": s.realized_n, "wins": s.wins, "realized_est": s.est,
                "paper_20": {"fills": s.paper_fills, "pnl": r6(s.paper_pnl)}, "cmp_records": s.cmp, "budget_trips": s.trips, "limits": {"max_fills": v.max_fills, "fee_budget": v.fee_budget, "loss_cap": v.loss_cap, "minutes": v.minutes},
                // dip61: the slot+1 shadow of this kind's landed tries (log only)
                "dl1_shadow": s.dl1.json()})
        };
        let mut j = serde_json::json!({"kind": "bt", "cfg": d.cfg.json(), "mode": {"bt1": d.mode[0].s(), "bt2": d.mode[1].s()}, "values": d.v.json(), "cut": d.cut(), "night": d.night, "no_model": d.no_model, "loaded": d.loaded,
            "model_age_h": d.model_age_h(), "fed": d.fed, "dropped": d.dropped, "plans_noted": d.notes, "ctl_changes": d.ctl_changes, "ctl_errors": d.ctl_errors, "totals": tot,
            "live": d.cfg.allow.then(|| serde_json::json!({"bt1": live(0), "bt2": live(1), "not_sent": map_json(&d.sh.skips.lock().unwrap())}))});
        if d.show_lim { j["limits"] = serde_json::json!({"bt1": d.lim[0], "bt2": d.lim[1], "start": {"bt1": d.cfg.lim[0], "bt2": d.cfg.lim[1]}}); }
        if d.show_size { j["sizes"] = serde_json::json!({"bt1": d.size_of(0), "bt2": d.size_of(1), "bt_size": d.v.size, "keys": {"bt1": d.size_k[0], "bt2": d.size_k[1]}}); }
        if d.show_x { j["exits"] = serde_json::json!({"bt1": d.x[0].json(), "bt2": d.x[1].json(), "quiet_sells": {"bt1": d.x_quiet_sells[0], "bt2": d.x_quiet_sells[1]}, "shadows": d.x_shadows}); }
        if d.show_h { j["hold"] = serde_json::json!({"bt1": d.h[0].json(), "bt2": d.h[1].json(), "fpnb_slots": d.fp_slots, "start": {"bt1": d.cfg.h[0].json(), "bt2": d.cfg.h[1].json()}}); }
        let (lp, ln, lbad, lsaves, bn) = (d.cfg.cr_state.clone(), d.led.len(), d.led_bad.clone(), d.led_saves, d.bots_n);
        if lp.is_some() || d.show_h {
            self.bt_led_save(true);
            let saves = self.bt.as_ref().map_or(lsaves, |d| d.led_saves);
            j["creator_ledger"] = serde_json::json!({"path": lp, "creators": ln, "bad": lbad, "saves": saves});
            j["fpnb_bots"] = bn.into();
        }
        Some(j)
    }

    /// the filter state's BT part (only with the flags)
    pub(super) fn bt_fs(&self) -> Option<serde_json::Value> {
        let d = self.bt.as_ref()?;
        let mut j = serde_json::json!({"bt1": d.mode[0].s(), "bt2": d.mode[1].s(), "cut": d.cut(), "size": d.v.size, "k": d.v.k, "exit_slots": d.v.exit_slots});
        if d.cfg.allow { j["live"] = d.v.json(); j["night"] = d.night.into(); }
        if d.show_lim { j["bt1_limit"] = d.lim[0].into(); j["bt2_limit"] = d.lim[1].into(); }
        if d.show_x { j["bt1_exit"] = d.x[0].json(); j["bt2_exit"] = d.x[1].json(); }
        // dip62f: only once a per-kind size key is or was set (else dip62e's state, its hash unchanged)
        if d.show_size { j["bt1_size"] = d.size_of(0).into(); j["bt2_size"] = d.size_of(1).into(); }
        if d.show_h { j["bt1_hold"] = d.h[0].json(); j["bt2_hold"] = d.h[1].json(); j["bt_fpnb_slots"] = d.fp_slots.into(); }
        Some(j)
    }
}
