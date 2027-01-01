// =====================================================================================================================
// dip121 engine tests: CV's notes "cv_mode" (ps128_cv.rs; the pure core's own tests: src/cv_tests.rs; the feed's side: src/feeds/grpc_cv.rs; the tapes: src/bin/cv_replay.rs)
//  * the keys, the defaults, refusals: "live" is REFUSED ALOUD (CV has no sending part); off <-> log while it runs; log -> off at once
//  * the kernel without a thread: files (sha256, missing: said once), a would-buy with its records and times, its paper, the pool, the day's turn, holes, a sick table
//  * (NOTHING CAN BE SENT, who names it: since dip122 `dip122_cv_has_one_way_out`, dip122_cvlive_tests.rs)
//  * THE GOLDEN: absent / off = the engine without the key; log = the same once its own records are cut
//  * the threads: its own queue and thread; the side channel; a full queue; a panic ends CV alone
// =====================================================================================================================
use super::super::dip26_tests::golden_pass;
use super::super::dip65_tests::{ctl_file, cut_key, norm_wall, ra_digest, ra_flags, CTL_R124ISH};
use super::super::ps111_sl2::dip111_sl2_tests::{engine, recs, Files};
use super::*;
use arbx::cv::{Lgb, PoolEv, NX};
use arbx::dip::{CreateEvent, TradeEvent};
use arbx::feeds::ExecInfo;

type POut = pslive::Out;
/// the feed's side channel is one switch for the whole process: the tests that turn it or look at it go one at a time
pub static TAP: Mutex<()> = Mutex::new(());
const S: u64 = 1_000_000_000;
const MS: u64 = 1_000_000;
const T0: u64 = 1_800_000_000 * S;
const KC: f64 = 30e9 * 1.073e15;
pub fn pk(n: u32, kind: u8) -> Pk { let mut p = [kind; 32]; p[..4].copy_from_slice(&n.to_le_bytes()); p[8..12].copy_from_slice(&(n ^ 0x5bd1_e995).to_le_bytes()); p }
fn parse(j: &str) -> CtlV { ctl_parse(j.as_bytes(), &KeysV::default()).unwrap() }
fn lgb_text(feat: usize, thr: f64, lo: f64, hi: f64) -> String {
    format!("tree\nversion=v4\nnum_class=1\nnum_tree_per_iteration=1\nlabel_index=0\nmax_feature_idx=136\nobjective=regression\n\nTree=0\nnum_leaves=2\nnum_cat=0\nsplit_feature={feat}\nsplit_gain=1\nthreshold={thr:?}\ndecision_type=2\nleft_child=-1\nright_child=-2\nleaf_value={lo:?} {hi:?}\nshrinkage=1\n\n\nend of trees\n")
}
/// the toy models: a trade over .9 SOL forecasts +0.2, a smaller one -0.1
fn model_file() -> Vec<u8> {
    let t: Vec<String> = (0..4).map(|h| if h == 0 { lgb_text(10, 0.9, -0.1, 0.2) } else { lgb_text(10, 0.9, -0.2, 0.1) }).collect(); let m: Vec<Lgb> = t.iter().map(|x| Lgb::parse(x).unwrap()).collect();
    let rows: Vec<([f32; NX], [f64; 4])> = (0..8).map(|k| { let mut x = [0f32; NX]; x[10] = 0.3 * k as f32; (x, [m[0].predict(&x), m[1].predict(&x), m[2].predict(&x), m[3].predict(&x)]) }).collect();
    let names = ["m5b_toy_0.txt", "m5b_toy_1.txt", "m5b_toy_2.txt", "m5b_toy_3.txt"]; let tx: Vec<(&str, &str)> = names.iter().zip(&t).map(|(n, x)| (*n, x.as_str())).collect(); Models::pack("toy", &tx, &rows)
}
/// every landing: 3 places behind the trigger, in its slot. The tables end at slot `last`
fn table_file(p: &str, last: u32) { let head = serde_json::json!({"asof": "20261230_0350", "last_tape": "20261229_0353", "last_slot": last, "w_tapes": ["20261222_0355", "20261229_0353"], "roll_tapes": ["20261220_0405", "20261229_0353"], "group_sizes": [1, 0, 0, 0], "land": (0..64).map(|_| serde_json::json!([100, 0, 3])).collect::<Vec<_>>(), "ours": [cv::key(&pk(777, 2))], "tips": [bs58::encode(pk(7, 9)).into_string()]}); Table::write(p, head, &[(cv::key(&pk(5, 2)), [0.01, 0.02, 0.03, 0.04, 0.05, 0.06], 0), (cv::key(&pk(6, 2)), [0.0; 6], 1)]).unwrap(); }
fn files(tag: &str) -> (Files, String) {
    let f = Files::new(&format!("cv{tag}")); let (m, ms) = f.put("a.cvm", &model_file()); let t = f.p("a.cvt"); table_file(&t, 1_000); let ts = sha_file(&t).unwrap();
    (f, format!(r#"{{"cv_mode": "log", "cv_model": "{m}", "cv_model_sha256": "{ms}", "cv_table": "{t}", "cv_table_sha256": "{ts}", "cv_by": "a test"}}"#))
}
/// a pump trade that moves the coin's reserve from `v0` to `v1` SOL on the standard curve
fn ct(coin: u32, user: u32, v0: f64, v1: f64) -> CT { let (a, b) = ((v0 * 1e9) as u64, (v1 * 1e9) as u64); let (q0, q1) = ((KC / a as f64).round() as u64, (KC / b as f64).round() as u64); CT { mint: pk(coin, 1), user: pk(user, 2), buy: b > a, sol: b.abs_diff(a), tok: q1.abs_diff(q0), vsol: b, vtok: q1, fbp: 125 } }
fn note(tip: u64) -> Option<feed::Note> { Some(feed::Note { tip, n12: 255, create: None }) }
/// one pump tx as its thread gets it, `ms` after T0 (a replay's kind of time: no clock of the day)
fn vtx(slot: u32, idx: u32, ms: u64, tr: Vec<CT>) -> VTx { VTx { slot, idx, fee: 5_000, t_rx: T0 + ms * MS, to_tap_us: 7.0, at: Instant::now(), virt: true, payer: tr.first().map_or(pk(1, 2), |t| t.user), mayhem: false, note: note(0), tr, cr: vec![], lok: u64::MAX } }
/// the create of `coin` by `creator`, as the side channel tells it
fn create(slot: u32, idx: u32, ms: u64, coin: u32, creator: u32, name: &str) -> VTx { let mut m = vtx(slot, idx, ms, vec![]); m.cr = vec![(pk(coin, 1), pk(creator, 2))]; m.fee = 1_610_000; m.note = Some(feed::Note { tip: 0, n12: 255, create: Some(feed::Create { nix: 12, refused: false, mayhem: false, names: vec![(pk(coin, 1), cv::name_key(name.as_bytes()))] }) }); m }
/// (a test that loaded CV's files turned the feed's side channel on: off again at its end)
struct Off;
impl Drop for Off { fn drop(&mut self) { feed::tap_set(false, None); } }
pub struct K { pub k: KerV, pub rx: crossbeam_channel::Receiver<POut>, _f: Files }
impl K {
    pub fn new(tag: &str, more: &str) -> K { let (f, j) = files(tag); let j = format!("{}{more}}}", j.trim_end_matches('}')); let (tx, rx) = crossbeam_channel::unbounded(); K { k: KerV::new(parse(&j).k, tx, Arc::new(ShV::default())), rx, _f: f } }
    pub fn recs(&self) -> Vec<serde_json::Value> { recs(&self.rx).into_iter().filter(|r| r["ev"] != "cv_status").collect() }
    /// coin `c` launched at slot 1100 and bought up to 40 SOL
    fn coin(&mut self, c: u32) { self.k.tx(&create(1100, c, 100, c, 900 + c, "Dog")); self.k.tx(&vtx(1101, c, 200, vec![ct(c, 11, 30.0, 40.0)])); }
}
fn of<'a>(r: &'a [serde_json::Value], ev: &str) -> Vec<&'a serde_json::Value> { r.iter().filter(|x| x["ev"] == ev).collect() }

#[test]
fn dip121_cv_keys_and_live_is_refused() {
    let c = parse("{}"); assert_eq!((c.on, c.any, c.errs.len()), (Some(false), false, 0)); assert_eq!(c.k, KeysV::default()); assert!(c.k.pools && c.k.turn_utc == 225 && c.k.model.path.is_none());
    assert_eq!(parse(r#"{"cv_mode": "off"}"#).on, Some(false)); assert_eq!(parse(r#"{"cv_mode": null}"#).on, Some(false)); let c = parse(r#"{"cv_mode": "log", "cv_pools": "off", "cv_turn_utc": "04:10", "cv_feed": "ys2", "cv_by": "owner", "cv_ours": ["11111111111111111111111111111112"]}"#); assert_eq!((c.on, c.k.pools, c.k.turn_utc, c.k.feed.as_deref(), c.k.by.as_deref(), c.k.ours.len(), c.errs.len()), (Some(true), false, 250, Some("ys2"), Some("owner"), 1, 0));
    // "live": refused aloud, the mode in force stays (None); so is every other word
    let c = parse(r#"{"cv_mode": "live"}"#); assert_eq!(c.on, None); assert!(c.errs.len() == 1 && c.errs[0].0 == K_MODE && c.errs[0].1.contains("REFUSED: CV has no sending part"), "{:?}", c.errs);
    for w in [r#""LIVE""#, r#""on""#, "1", "true", r#""log ""#] { let c = parse(&format!(r#"{{"cv_mode": {w}}}"#)); assert!(c.on.is_none() && c.errs.len() == 1, "{w}"); }
    // a bad value is refused, the value in force stays; an unknown cv key is refused aloud; other arms' keys are not its business
    let cur = parse(r#"{"cv_mode": "log", "cv_pools": "off", "cv_turn_utc": "04:10", "cv_model_sha256": "AA11223344556677889900aabbccddeeff00112233445566778899aabbccddee"}"#).k; assert_eq!(cur.model.sha.as_deref(), Some("aa11223344556677889900aabbccddeeff00112233445566778899aabbccddee"));
    let c = ctl_parse(br#"{"cv_mode": "log", "cv_pools": "maybe", "cv_turn_utc": "25:00", "cv_model_sha256": "xyz", "cv_size": 0.5, "cv_budget": 3, "cv_ours": ["nope"], "crew_mode": "log", "sl1": "live"}"#, &cur).unwrap();
    assert_eq!((c.on, c.k.pools, c.k.turn_utc, c.k.model.sha.clone()), (Some(true), false, 250, cur.model.sha.clone())); let bad: Vec<&str> = c.errs.iter().map(|e| e.0.as_str()).collect(); assert_eq!(bad, ["cv_pools", "cv_model_sha256", "cv_turn_utc", "cv_ours", "cv_budget", "cv_size"], "no size key, no budget key: there is nothing to unlock");
    assert!(ctl_parse(b"[1]", &cur).is_err() && ctl_parse(b"{\"cv_mode\": \"lo", &cur).is_err(), "a half-written file changes nothing");
}
/// the engine's word: off <-> log while it runs; "live" refused aloud, what is in force stays; log -> off ends it in the same call
#[test]
fn dip121_cv_the_engine_takes_the_keys() {
    let _tap = TAP.lock().unwrap_or_else(|e| e.into_inner());
    let _acct = ACCT_TESTS.lock().unwrap_or_else(|e| e.into_inner()); let (mut p, rx) = engine(&[]); let a = |p: &mut PsLive, j: &str| { let k = p.cv.k.clone(); p.cv_apply(ctl_parse(j.as_bytes(), &k), "t"); };
    a(&mut p, "{}"); a(&mut p, r#"{"cv_mode": "off"}"#); a(&mut p, r#"{"cv_mode": "off", "cv_pools": "off"}"#); assert!(!p.cv.used && p.cv.tap.is_none() && recs(&rx).is_empty() && p.cv_fs().is_none() && p.cv_finish().is_none(), "absent and off: nothing");
    a(&mut p, r#"{"cv_mode": "live"}"#); assert!(p.cv.used && !p.cv.on && p.cv.tap.is_none(), "live from off: refused, it stays off"); let r = recs(&rx); assert!(of(&r, "cv_switch").len() == 1 && r.iter().all(|x| x["ok"] == false && x["err"].as_str().unwrap().contains("no sending part")), "{r:?}");
    a(&mut p, r#"{"cv_mode": "log", "cv_by": "the owner"}"#); assert!(p.cv.on && p.cv.tap.is_some()); let r = recs(&rx); let s = of(&r, "cv_switch"); assert!(s.len() == 1 && s[0]["ok"] == true && s[0]["dip121"]["cv_mode"] == "log" && s[0]["was"]["dip121"]["cv_mode"] == "off" && s[0]["by"] == "the owner", "{r:?}"); assert_eq!(of(&r, "presend_live_ledger_mode").len(), 1);
    a(&mut p, r#"{"cv_mode": "live", "cv_by": "the owner"}"#); assert!(p.cv.on && p.cv.tap.is_some(), "live from log: refused, it stays on log"); let r = recs(&rx); assert!(of(&r, "cv_switch").len() == 1 && of(&r, "cv_switch")[0]["ok"] == false && of(&r, "cv_switch")[0]["key"] == "cv_mode", "{r:?}"); assert_eq!(p.cv_state()["cv_mode"], "log");
    a(&mut p, r#"{"cv_mode": "log", "cv_by": "the owner", "cv_nonce": 1}"#); assert!(of(&recs(&rx), "cv_switch").iter().all(|x| x["ok"] == false && x["key"] == "cv_nonce"));
    // pools off while it runs: said; log -> off: its queue is gone when the call returns, the side channel is off
    a(&mut p, r#"{"cv_mode": "log", "cv_by": "the owner", "cv_pools": "off"}"#); let r = recs(&rx); assert!(of(&r, "cv_switch").len() == 1 && of(&r, "cv_switch")[0]["dip121"]["cv_pools"] == "off"); assert_eq!(p.cv_fs().unwrap()["cv_pools"], "off");
    feed::tap_set(true, None); a(&mut p, r#"{"cv_mode": "off"}"#); assert!(!p.cv.on && p.cv.tap.is_none() && !feed::tap_is_on()); let r = recs(&rx); assert!(of(&r, "cv_switch").len() == 1 && of(&r, "cv_switch")[0]["dip121"]["cv_mode"] == "off");
    a(&mut p, r#"{"cv_mode": "log"}"#); assert!(p.cv.tap.is_some(), "and on again"); a(&mut p, "{}"); assert!(p.cv.tap.is_none(), "the key gone from the file = off"); assert_eq!(p.cv.ctl_changes, 5); assert!(p.cv.ctl_errors >= 3);
}
/// a would-buy: its records, its times, the paper buy and sale, what every record says of the tables
#[test]
fn dip121_cv_a_would_buy_its_records_and_its_paper() {
    let _tap = TAP.lock().unwrap_or_else(|e| e.into_inner()); let _off = Off;
    let mut k = K::new("pick", ""); k.coin(4); let r = k.recs(); assert!(of(&r, "cv_file").iter().any(|x| x["what"] == "table" && x["ok"] == true && x["wallets"] == 2 && x["last_tape"] == "20261229_0353") && of(&r, "cv_file").iter().any(|x| x["what"] == "model" && x["ok"] == true && x["test_rows_the_same"] == 8), "{r:?}");
    let st = of(&r, "cv_start"); assert!(st.len() == 1 && st[0]["mode"] == "log" && st[0]["by"] == "a test" && st[0]["model"]["sha256"].as_array().unwrap().len() == 4 && st[0]["model"]["block"] == "toy" && st[0]["w_tapes"][1] == "20261229_0353" && st[0]["label"] == "MODELLED", "{st:?}"); assert!(k.k.ready());
    // 6 slots on: a buy of 1 SOL (forecast +0.2): a would-buy. Its landing is drawn 3 places behind it
    k.k.tx(&vtx(1106, 10, 1_300, vec![ct(4, 12, 40.0, 41.0)])); let r = k.recs(); let p = of(&r, "cv_pick"); assert_eq!(p.len(), 1); let p = p[0];
    assert!(p["slot"] == 1106 && p["place"] == 10 && p["venue"] == "curve" && p["V"] == 41.0 && p["age"] == 6.0 && p["side"] == "buy" && p["size"] == 1.0 && p["mint"] == b58(&pk(4, 1)) && p["bags_open"] == 1 && p["label"] == "MODELLED" && p["landing_drawn"] == serde_json::json!([1106, 13]) && p["holed"] == false, "{p}");
    assert_eq!(p["p4"], serde_json::json!([0.2, 0.1, 0.1, 0.1])); assert!(p["p"] == 0.2 && p["p_book"] == cv::half(0.2) && p["x"].as_array().unwrap().len() == 137 && p["x_hash"].as_str().unwrap().len() == 16); assert!(p["us"]["to_tap"] == 7.0 && p["us"]["ready"].as_f64().unwrap() >= 7.0 && p["us"]["compute"].as_f64().unwrap() > 0.0);
    // what EVERY record says: how old the tables are (they end at slot 1,000), pools, since when the day's tables run
    assert!(p["cv"]["tables_end"] == "20261229_0353" && p["cv"]["pools"] == "on" && p["cv"]["since_slot"] == 1100 && p["cv"]["late_start"] == true && p["cv"]["holes"] == 0, "{p}"); assert_eq!(p["cv"]["table_age_d"], ((106.0f64 * 0.2163 / 86_400.0) * 100.0).round() / 100.0);
    // the input "fee" is the tx's fee and its tips; "cfee", "nix", "same" come from the create's note
    let mut m = vtx(1106, 20, 1_310, vec![ct(4, 13, 41.0, 42.5)]); m.note = note(995_000); k.k.tx(&m); let r = k.recs(); let l = of(&r, "cv_land"); assert!(l.len() == 1 && l[0]["bought"] == true && l[0]["behind"]["place"] == 10 && l[0]["coin_rows_in_front"] == 0 && l[0]["label"] == "MODELLED", "{l:?}");
    k.k.tx(&vtx(1107, 5, 1_500, vec![ct(4, 14, 42.5, 42.0)])); assert!(of(&k.recs(), "cv_exit").is_empty(), "decided, not landed yet"); k.k.tx(&vtx(1108, 1, 1_700, vec![ct(4, 15, 42.0, 42.1)])); let r = k.recs(); let e = of(&r, "cv_exit"); assert_eq!(e.len(), 1); let e = e[0];
    assert!(e["why"] == "forecast" && e["slot"] == 1107 && e["p_book"] == cv::half(-0.1) && e["side"] == "sell" && e["x"].as_array().unwrap().len() == 137 && e["trigger_of_the_buy"]["slot"] == 1106 && e["bought_behind"]["place"] == 10 && e["sold_at"]["slot"] == 1107 && e["never_sold"] == false && e["curve_to_pool"] == false && e["slots_held"] == 2 && e["label"] == "MODELLED" && e["us"]["to_tap"] == 7.0, "{e}");
    let (net, trig) = (e["net_at_landing"].as_f64().unwrap(), e["net_at_trigger"].as_f64().unwrap()); assert!(net > 0.0 && net < 0.05 && trig == net, "bought at 41, sold at 42, fees off; trigger = landing here: {net} {trig}"); assert_eq!(e["x"][12], ((5_000.0f64) / 1e9) as f32 as f64);
    // the status: every 10 minutes (30 s after the first trade); the run's end closes nothing by itself here
    k.k.tx(&vtx(1120, 1, 40_000, vec![ct(4, 16, 42.1, 42.15)])); let s: Vec<serde_json::Value> = recs(&k.rx).into_iter().filter(|r| r["ev"] == "cv_status").collect(); assert_eq!(s.len(), 1); let s = &s[0];
    assert!(s["moments"] == 3 && s["forecasts"] == 3 && s["cv"]["holes"] == 0 && s["decisions"]["would_buys"] == 1 && s["decisions"]["closed"] == 1 && s["paper"]["bags"] == 1 && s["paper"]["net_at_landing"] == e["net_at_landing"] && s["drops"]["lost_at_the_queue"] == 0 && s["drops"]["tips_not_told"] == 0 && s["seen"]["launches"] == 1 && s["memory"]["coins"] == 1 && s["label"] == "MODELLED" && s["ready"] == true && s["pool_stream"]["on"] == true && s["us"]["ready"][0].as_f64().unwrap() >= 7.0, "{s}");
    let x = of(&r, "cv_after"); assert!(x.is_empty()); let j = k.k.finish(1120); assert_eq!(j["moments"], 3); let r = recs(&k.rx); assert!(of(&r, "cv_after").len() == 1 && of(&r, "cv_after")[0]["next_1_row"]["sol_bought"] == 1.5 && of(&r, "cv_status").len() == 1 && of(&r, "cv_status")[0]["end"] == true, "{r:?}");
    // the tips reach the input: the row at place 20 carried 995,000 lamports of tips
    let mut k = K::new("tip", ""); k.coin(4); k.recs(); let mut m = vtx(1106, 10, 1_300, vec![ct(4, 12, 40.0, 41.0)]); m.note = note(995_000); k.k.tx(&m); let r = k.recs(); let p = of(&r, "cv_pick")[0]; assert_eq!(p["x"][12], (1_000_000.0f64 / 1e9) as f32 as f64, "{p}"); assert_eq!((p["x"][111].as_f64().unwrap(), p["x"][112].as_f64().unwrap(), p["x"][110].as_f64().unwrap()), ((1_610_000.0f64 / 1e9) as f32 as f64, 12.0, 0.0));
    // the tables' age: they end at slot 1,000; 998,613 slots on they are 2.5 days old, and every record says so
    k.k.tx(&vtx(999_613, 1, 2_000, vec![ct(4, 14, 41.0, 41.05)])); let j = k.k.finish(999_613); assert_eq!(j["cv"]["table_age_d"], 2.5, "{}", j["cv"]); let r = k.recs(); assert!(r.iter().filter(|x| x["ev"] != "cv_start").all(|x| x["cv"]["tables_end"] == "20261229_0353") && r.iter().any(|x| x["cv"]["table_age_d"] == 2.5), "{r:?}");
    // more than 12 events: the 13th is not in the study's tape, so it is not taken
    let mut k = K::new("cap", ""); k.coin(4); let mut m = vtx(1106, 10, 1_300, vec![ct(4, 12, 40.0, 40.2), ct(4, 12, 40.2, 41.0)]); m.note = Some(feed::Note { tip: 0, n12: 1, create: None }); k.k.tx(&m); assert_eq!((k.k.n.capped, k.k.core.as_ref().unwrap().n.moments), (1, 1)); assert!(of(&k.recs(), "cv_pick").is_empty(), "the row ends at 40.2: a trade of .2 SOL, no would-buy");
}
/// FAIL CLOSED: no file, a wrong sum, a launch the side channel did not tell, a hole, a table that cannot be read: no would-buy, said once
#[test]
fn dip121_cv_fails_closed() {
    let _tap = TAP.lock().unwrap_or_else(|e| e.into_inner()); let _off = Off;
    let buy = |k: &mut K, slot: u32, c: u32| { k.k.tx(&vtx(slot, 10, slot as u64, vec![ct(c, 12, 40.0, 41.5)])); k.k.tx(&vtx(slot, 30, slot as u64 + 1, vec![ct(c, 13, 41.5, 41.6)])); };
    // no files at all; a wrong sha256: said once, nothing is forecast
    let (tx, rx) = crossbeam_channel::unbounded(); let mut k0 = KerV::new(parse(r#"{"cv_mode": "log"}"#).k, tx, Arc::new(ShV::default())); for s in 0..3 { k0.tx(&vtx(1100 + s, 1, s as u64, vec![ct(4, 11, 30.0, 40.0)])); } let r = recs(&rx); assert!(of(&r, "cv_file").len() == 1 && of(&r, "cv_file")[0]["ok"] == false && of(&r, "cv_file")[0]["what"] == "table" && !k0.ready() && k0.core.is_none(), "{r:?}");
    let (f, j) = files("sha"); let j2 = j.replacen("cv_model_sha256\": \"", "cv_model_sha256\": \"00", 1); let j2 = { let i = j2.find("cv_model_sha256").unwrap(); let mut s = j2.clone(); s.replace_range(i + 19 + 64..i + 19 + 66, ""); s }; let (tx, rx) = crossbeam_channel::unbounded(); let mut k1 = KerV::new(parse(&j2).k, tx, Arc::new(ShV::default())); for s in 0..3 { k1.tx(&vtx(1100 + s, 1, s as u64, vec![ct(4, 11, 30.0, 40.0)])); }
    let r = recs(&rx); assert!(of(&r, "cv_file").iter().filter(|x| x["what"] == "model" && x["ok"] == false && x["err"].as_str().unwrap().contains("sha256")).count() == 1 && of(&r, "cv_start").is_empty() && !k1.ready() && k1.core.as_ref().unwrap().n.forecasts == 0, "{r:?}"); drop(f);
    // a launch the side channel did not tell (it was not on yet): the coin has no known launch: moments, no forecast, never a would-buy
    let mut k = K::new("fc", ""); let mut c = create(1100, 4, 100, 4, 904, "Dog"); c.note = None; k.k.tx(&c); k.k.tx(&vtx(1101, 4, 200, vec![ct(4, 11, 30.0, 40.0)])); buy(&mut k, 1106, 4); let n = k.k.core.as_ref().unwrap().n; assert_eq!((k.k.n.launch_no_note, n.launches, n.moments, n.no_launch, n.forecasts, n.picks), (1, 0, 2, 2, 0, 0));
    // a mayhem launch is no launch for the study
    let mut c = create(1100, 5, 100, 5, 905, "Cat"); c.mayhem = true; k.k.tx(&c); assert_eq!((k.k.n.launch_mayhem, k.k.core.as_ref().unwrap().n.launches), (1, 0)); let mut c = create(1100, 6, 100, 6, 906, "Cat"); c.note.as_mut().unwrap().create.as_mut().unwrap().mayhem = true; k.k.tx(&c); assert_eq!(k.k.n.launch_mayhem, 2);
    // a wrapped launch: known, refused: never a moment
    let mut c = create(1100, 7, 100, 7, 907, "Cat"); c.note.as_mut().unwrap().create.as_mut().unwrap().refused = true; k.k.tx(&c); k.k.tx(&vtx(1101, 7, 200, vec![ct(7, 11, 30.0, 40.0)])); let m0 = k.k.core.as_ref().unwrap().n.moments; buy(&mut k, 1106, 7); assert_eq!((k.k.core.as_ref().unwrap().n.moments, k.k.core.as_ref().unwrap().n.refused), (m0, 1));
    // trades lost at its queue: a hole, said once; the coins alive then give no would-buy any more, a coin born behind it does
    k.coin(8); k.recs(); k.k.sh.tap_drop.store(3, Ordering::Relaxed); buy(&mut k, 1106, 8); let r = k.recs(); assert!(of(&r, "cv_file").iter().filter(|x| x["what"] == "hole").count() == 1 && of(&r, "cv_pick").is_empty(), "{r:?}"); assert_eq!(k.k.core.as_ref().unwrap().n.holed_buys, 1);
    k.k.tx(&create(1107, 9, 300, 9, 909, "Pig")); k.k.tx(&vtx(1108, 9, 400, vec![ct(9, 11, 30.0, 40.0)])); buy(&mut k, 1113, 9); let r = k.recs(); assert!(of(&r, "cv_pick").len() == 1 && of(&r, "cv_pick")[0]["cv"]["holes"] == 1 && of(&r, "cv_file").is_empty(), "{r:?}");
    // no pump trade for more than 25 slots: a hole too
    k.k.tx(&vtx(1138, 1, 900, vec![ct(9, 11, 41.6, 41.7)])); assert_eq!(k.k.n.holes, 1, "25 slots: not yet"); k.k.tx(&vtx(1164, 1, 901, vec![ct(9, 11, 41.7, 41.8)])); assert_eq!(k.k.n.holes, 2);
    // a sleeping record of the tables that cannot be read: sick, not ready, nothing more is forecast; said once
    let mut k = K::new("sick", ""); k.coin(4); assert!(k.k.ready()); k.k.core.as_ref().unwrap().tab.cut_for_test(0); k.k.tx(&vtx(1106, 10, 1_300, vec![ct(4, 6, 40.0, 41.5)])); assert!(k.k.core.as_ref().unwrap().sick() && !k.k.ready()); let f0 = k.k.core.as_ref().unwrap().n.forecasts; buy(&mut k, 1107, 4); buy(&mut k, 1108, 4);
    let r = k.recs(); assert!(of(&r, "cv_file").iter().filter(|x| x["what"] == "tables" && x["ok"] == false).count() == 1 && k.k.core.as_ref().unwrap().n.forecasts == f0, "{r:?}");
    // the two replay keys in a run: refused aloud
    let mut k = K::new("rep", r#", "cv_tape": "/nowhere/x.cvx", "cv_dump": "/nowhere/d""#); let mut m = vtx(1100, 1, 1, vec![ct(4, 11, 30.0, 40.0)]); m.virt = false; k.k.tx(&m); let r = k.recs(); assert!(of(&r, "cv_file").iter().any(|x| x["what"] == "tape" && x["err"].as_str().unwrap().contains("replay only")) && of(&r, "cv_file").iter().any(|x| x["what"] == "dump" && x["err"].as_str().unwrap().contains("replay only")), "{r:?}");
}
fn ptx(slot: u32, idx: u32, evs: Vec<PoolEv>, mints: Vec<(u64, Pk)>) -> feed::PTx { feed::PTx { lv: vec![], slot: slot as u64, idx, t: T0 + slot as u64 * MS, fee: 5_000, tip: 0, evs, mints, beyond: 0 } }
/// its own PumpSwap stream: a pool that opens, its trades, a would-buy in the pool; "cv_pools" off: curve trades only, said in every record; a stream that came back is a hole; the day's turn
#[test]
fn dip121_cv_the_pool_the_pools_key_and_the_days_turn() {
    let _tap = TAP.lock().unwrap_or_else(|e| e.into_inner()); let _off = Off;
    let big = 200_000_000_000_000u64; let g = 1_000_000_000u64; let pool = 31u64; let coin = cv::key(&pk(4, 1));
    let tr = |buy: bool, q: u64, y: u64, x: u64| PoolEv::Trade { pool, user: cv::key(&pk(12, 2)), buy, base: if buy { (y as u128 * q as u128 / (x + q) as u128) as u64 } else { q }, q: if buy { q } else { (x as u128 * q as u128 / (y + q) as u128) as u64 }, y, x, virt: 0, lp_bps: 0 };
    let mut k = K::new("pool", ""); k.coin(4); k.k.conn(); k.k.pool(&ptx(1200, 1, vec![PoolEv::Create { pool, coin, wsol: true, base: big, quote: 84 * g }], vec![(coin, pk(4, 1))]), Instant::now()); assert_eq!(k.k.core.as_ref().unwrap().pools(), 1);
    k.k.pool(&ptx(1201, 4, vec![tr(true, 2 * g, big, 84 * g)], vec![]), Instant::now()); k.k.pool(&ptx(1201, 9, vec![tr(true, g / 10, big - 4_000_000_000_000, 86 * g)], vec![]), Instant::now()); let r = k.recs(); let p = of(&r, "cv_pick");
    assert!(p.len() == 1 && p[0]["venue"] == "pool" && p[0]["V"] == 86.0 && p[0]["size"] == 2.0 && p[0]["mint"] == b58(&pk(4, 1)) && p[0]["coin_rows"] == 2 && p[0]["cv"]["pools"] == "on", "{r:?}"); assert!(of(&r, "cv_land").len() == 1 && of(&r, "cv_land")[0]["behind"]["venue"] == "pool"); assert_eq!((k.k.n.pool_txs, k.k.core.as_ref().unwrap().n.moments_pool), (3, 1));
    // the stream came back: what came in between is missing: a hole
    k.k.conn(); assert_eq!(k.k.n.holes, 1); assert!(of(&k.recs(), "cv_file").iter().any(|x| x["what"] == "hole" && x["err"].as_str().unwrap().contains("pool stream came back")));
    // cv_pools off while it runs: pool trades are not taken any more, every record says so
    let mut off = k.k.k.clone(); off.pools = false; k.k.set(off); let n = k.k.core.as_ref().unwrap().n.rows; k.k.pool(&ptx(1202, 1, vec![tr(true, 3 * g, big - 5_000_000_000_000, 86 * g + g / 10)], vec![]), Instant::now()); assert_eq!(k.k.core.as_ref().unwrap().n.rows, n); let r = k.recs(); assert!(of(&r, "cv_file").iter().any(|x| x["what"] == "hole" && x["cv"]["pools"] == "off: curve trades only"), "{r:?}");
    let j = k.k.finish(1203); assert!(j["pool_stream"]["on"] == false && j["cv"]["pools"] == "off: curve trades only" && j["decisions"]["closed"] == 1, "{j}"); let r = recs(&k.rx); assert!(of(&r, "cv_exit").len() == 1 && of(&r, "cv_exit")[0]["why"] == "run_end" && of(&r, "cv_exit")[0]["cv"]["pools"] == "off: curve trades only");
    // ---- the day's turn (a run, by the feed's clock): "cv_turn_utc" 03:45
    let day = 86_400 * S; let t = T0 / day * day + 3 * 3_600 * S + 40 * 60 * S; let mut k = K::new("turn", ""); let at = |slot: u32, t_rx: u64, tr: Vec<CT>| { let mut m = vtx(slot, slot, 0, tr); m.virt = false; m.t_rx = t_rx; m };
    let mut c = create(1100, 4, 0, 4, 904, "Dog"); c.virt = false; c.t_rx = t; k.k.tx(&c); k.k.tx(&at(1101, t + S, vec![ct(4, 11, 30.0, 40.0)])); k.k.tx(&at(1110, t + 2 * S, vec![ct(4, 12, 40.0, 41.5)])); k.k.tx(&at(1111, t + 3 * S, vec![ct(4, 13, 41.5, 41.6)])); let r = k.recs(); assert!(of(&r, "cv_pick").len() == 1 && of(&r, "cv_land").len() == 1 && of(&r, "cv_pick")[0]["cv"]["late_start"] == true);
    k.k.tx(&at(1120, t + 4 * 60 * S, vec![ct(4, 13, 41.6, 41.7)])); assert!(of(&k.recs(), "cv_file").is_empty(), "03:44: not yet"); k.k.tx(&at(1900, t + 5 * 60 * S + S, vec![ct(4, 13, 41.7, 41.8)])); let r = k.recs();
    let tu = of(&r, "cv_file"); assert!(tu.iter().any(|x| x["what"] == "turn" && x["slot"] == 1900 && x["coins_forgotten"] == 1), "{r:?}"); let e = of(&r, "cv_exit"); assert!(e.len() == 1 && e[0]["why"] == "day_turn" && e[0]["sold_at"]["slot"] == 1900, "the open bag is valued at the coin's last row: {e:?}");
    let c = k.k.core.as_ref().unwrap(); assert_eq!((c.coins(), c.launches(), c.since(), c.n.turns), (0, 0, (1900, false), 1)); k.k.tx(&at(1901, t + 6 * 60 * S, vec![ct(4, 13, 41.8, 43.8)])); assert!(of(&k.recs(), "cv_pick").is_empty(), "launched before the turn: not known any more"); assert_eq!(k.k.core.as_ref().unwrap().n.no_launch, 1);
    k.k.tx(&at(9_000, t + day + 5 * 60 * S + S, vec![ct(4, 13, 43.8, 43.9)])); assert_eq!(k.k.core.as_ref().unwrap().n.turns, 2, "and the next day's");
}
fn passes(ctl_json: &str) -> Vec<(u8, Vec<String>)> {
    [(121u8, 5u64), (122, 0)].into_iter().map(|(tag, fe)| {
        let ctl = ctl_file(&format!("d121cv{tag}"), ctl_json); let fl = ra_flags(&ctl); let ex: Vec<&str> = fl.iter().map(|s| s.as_str()).collect();
        let l = golden_pass(tag, &ex, arbx::presend::Params { whale_pct: 6.0, tp: 0.20, ..Default::default() }, fe).expect("testdata/presend_parity.json"); let _ = std::fs::remove_file(&ctl); (tag, l.into_iter().map(|l| norm_wall(&l.replace(&ctl, "<ctl>"))).collect())
    }).collect()
}
/// absent or off: the bytes of an engine without a cv key; log: nothing but its own records and lines more: THE OTHER ARMS CHOOSE AND SEND THE SAME
#[test]
fn dip121_golden_cv_absent_off_and_log() {
    let _tap = TAP.lock().unwrap_or_else(|e| e.into_inner());
    let _acct = ACCT_TESTS.lock().unwrap_or_else(|e| e.into_inner()); arbx::feeds::own_fail_watch([0x5Au8; 32]); let rt = tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap(); let _g = rt.enter();
    let with = |x: &str| format!("{}, {x}}}", CTL_R124ISH.trim_end().trim_end_matches('}'));
    let cut = |p: Vec<(u8, Vec<String>)>, own: &mut usize| -> Vec<(u8, Vec<String>)> { p.into_iter().map(|(t, l)| (t, l.into_iter().filter_map(|l| {
        if let Some(j) = l.strip_prefix("R ") { let v: serde_json::Value = serde_json::from_str(j).unwrap(); if v["ev"].as_str().is_some_and(|e| e.starts_with("cv_")) || v.get("dip121").is_some() { *own += 1; return None; } Some(l) }
        else if let Some(j) = l.strip_prefix("F ") { Some(format!("F {}", cut_key(j, "dip121_cv").unwrap_or_else(|| j.to_string()))) } else if l.starts_with("L ") && (l.contains("LEDGER MODES dip121") || l.contains("  CV ") || l.contains("  CV:")) { *own += 1; None } else { Some(l) }
    }).collect())).collect() };
    let base = passes(CTL_R124ISH); let (d0, n0, arms, fills) = ra_digest(&base); assert!(n0 > 30_000 && arms > 0 && fills > 0); assert_eq!(ra_digest(&passes(&with(r#""cv_mode": "off""#))), ra_digest(&base), "off: nothing written"); assert_eq!(ra_digest(&passes(&with(r#""cv_mode": "off", "cv_pools": "off", "cv_turn_utc": "01:00", "cv_model": "/nowhere/x""#))), ra_digest(&base), "off with keys: nothing written");
    let mut own = 0; let p = cut(passes(&with(r#""cv_mode": "log""#)), &mut own); let d: Vec<_> = base.iter().zip(&p).flat_map(|(x, y)| x.1.iter().zip(&y.1)).filter(|(a, b)| a != b).take(3).collect(); assert!(own >= 2 && d.is_empty() && ra_digest(&p) == ra_digest(&base), "{own} {d:#?}");
    let (f, kw) = files("gold"); let mut own2 = 0; let p = cut(passes(&with(kw.trim_start_matches('{').trim_end_matches('}'))), &mut own2); let d: Vec<_> = base.iter().zip(&p).flat_map(|(x, y)| x.1.iter().zip(&y.1)).filter(|(a, b)| a != b).take(3).collect(); assert!(own2 >= 2 && d.is_empty() && ra_digest(&p) == ra_digest(&base), "with its files: {own2} {d:#?}"); drop(f);
    eprintln!("dip121 golden: {n0} lines, sha256 {d0}, {own} / {own2} own"); feed::tap_set(false, None);
}
fn arrival(slot: u64, n: u8) -> arbx::feeds::Arrival { let mut sig = [n; 64]; sig[..8].copy_from_slice(&slot.to_be_bytes()); let t = arbx::feeds::clock::now_ns(); arbx::feeds::Arrival { feed: 0, slot, t_rx: t, t_decoded: t, executed: Some(true), tx: arbx::tx::Tx { sig, keys: vec![pk(4, 2)], ..Default::default() }, poh: None, raw: arbx::feeds::RawTx::None, exec: None } }
fn buy(s: u64) -> ExecInfo { ExecInfo { index: s, fee: 5_000, ok: true, trades: vec![TradeEvent { mint: pk(0x41, 1), user: pk(4, 2), buy: true, sol: S, tok: 1_000, vsol: 32 * S, vtok: (KC / 32e9) as u64, fbps: 95, cbps: 30 }], creates: vec![], mayhem: false } }
fn wait(what: &str, mut f: impl FnMut() -> bool) { let t = Instant::now(); while !f() { assert!(t.elapsed() < Duration::from_secs(10), "{what}: not within 10 s"); std::thread::sleep(Duration::from_millis(3)); } }
fn threads(name: &str) -> usize { std::fs::read_dir("/proc/self/task").unwrap().filter_map(|t| t.ok()).filter(|t| std::fs::read_to_string(t.path().join("comm")).is_ok_and(|c| c.trim() == name)).count() }
/// the feed's note of a tx, as the decoder would make it
fn feed_note(a: &arbx::feeds::Arrival, tip: u64, create: bool) { let keys = [pk(4, 2), pk(7, 9)]; let u = feed::synth(a.slot, 1, true, 5_000, &keys, &[(100, 90), (10, 10 + tip)], &[], if create { &["Program log: Instruction: CreateV2", "Program log: Instruction: Buy"] } else { &[] }); let i = u.transaction.unwrap(); feed::note(&a.tx.sig, &i.meta.unwrap(), &i.transaction.unwrap(), &[], &[], create); }
/// its own queue: a failed tx is not told, what the feed noted goes with the tx, a full queue costs this arm a count and nobody waits; off: nothing is built, the feed's note is not even looked at
#[test]
fn dip121_cv_its_queue_and_the_side_channel() {
    let _tap = TAP.lock().unwrap_or_else(|e| e.into_inner());
    let _acct = ACCT_TESTS.lock().unwrap_or_else(|e| e.into_inner()); let (mut p, _rx) = engine(&[]); let a = |p: &mut PsLive, j: &str| { let k = p.cv.k.clone(); p.cv_apply(ctl_parse(j.as_bytes(), &k), "t"); };
    assert!(!feed::tap_is_on()); feed_note(&arrival(699, 1), 5, false); assert!(feed::take(&arrival(699, 1).tx.sig).is_none(), "off: the note is not looked at"); p.cv_exec(&arrival(699, 1), &buy(1), &|_| None);
    a(&mut p, r#"{"cv_mode": "log"}"#); assert!(!feed::tap_is_on(), "the side channel goes on when its thread has the tables (their tip accounts), not before"); feed::tap_set(true, Some(vec![pk(7, 9)]));
    let ar = arrival(700, 1); feed_note(&ar, 123_456, false); p.cv_exec(&ar, &buy(7), &|_| None); let mut bad = buy(2); bad.ok = false; p.cv_exec(&arrival(700, 2), &bad, &|_| None); p.cv_exec(&arrival(701, 3), &buy(3), &|_| None);
    let mut cr = buy(4); cr.trades.clear(); cr.creates = vec![CreateEvent { mint: pk(0x42, 1), bonding_curve: pk(1, 3), user: pk(4, 2), creator: pk(9, 2) }]; cr.fee = 1_610_000; let ac = arrival(702, 4); feed_note(&ac, 0, true); p.cv_exec(&ac, &cr, &|_| None); let mut empty = buy(5); empty.trades.clear(); p.cv_exec(&arrival(702, 5), &empty, &|_| None);
    let q = p.cv.parked.take().unwrap().1; let got: Vec<VTx> = q.try_iter().filter_map(|m| match m { VIn::Tx(x) => Some(*x), _ => None }).collect(); assert_eq!(got.len(), 3, "a failed tx and one without a trade or a create are not told");
    assert!(got[0].slot == 700 && got[0].idx == 7 && got[0].note.as_ref().is_some_and(|n| n.tip == 123_456 && n.n12 == 255 && n.create.is_none()) && got[0].payer == pk(4, 2) && got[0].tr.len() == 1 && got[0].tr[0].vsol == 32 * S && got[0].fee == 5_000 && !got[0].virt && got[0].to_tap_us >= 0.0); assert!(got[1].note.is_none(), "a tx the feed told nothing of");
    assert!(got[2].cr == vec![(pk(0x42, 1), pk(9, 2))] && got[2].fee == 1_610_000 && got[2].note.as_ref().unwrap().create.as_ref().is_some_and(|c| c.nix == 2 && !c.refused && !c.mayhem));
    let n = Q_TAP as u64; let t = Instant::now(); for i in 0..n + 100 { p.cv_exec(&arrival(800 + i, 5), &buy(1), &|_| None); } let lost = p.cv.sh.tap_drop.load(Ordering::Relaxed); assert!((100..=103).contains(&lost), "{lost}"); assert!(t.elapsed() < Duration::from_secs(5), "nobody waits");
    a(&mut p, r#"{"cv_mode": "off"}"#); p.cv_exec(&arrival(9_000_000, 6), &buy(1), &|_| None); assert_eq!(q.try_iter().filter(|m| matches!(m, VIn::Tx(x) if x.slot == 9_000_000)).count(), 0); assert!(!feed::tap_is_on());
    // the feed's map is bounded and emptied when the channel goes off
    feed::tap_set(true, None); for i in 0..feed::MAX as u64 + 10 { feed_note(&arrival(i, 9), i, false); } assert!(feed::take(&arrival(3, 9).tx.sig).is_none(), "the oldest left"); assert!(feed::take(&arrival(5_000, 9).tx.sig).is_some()); assert!(feed::take(&arrival(5_000, 9).tx.sig).is_none(), "taken once"); feed::tap_set(false, None); feed::tap_set(true, None); assert!(feed::take(&arrival(6_000, 9).tx.sig).is_none()); feed::tap_set(false, None);
}
/// on the real thread: on and off again, a thread of its own each time; the run's end; a panic ends CV alone
#[test]
fn dip121_cv_its_thread() {
    let _tap = TAP.lock().unwrap_or_else(|e| e.into_inner());
    let _acct = ACCT_TESTS.lock().unwrap_or_else(|e| e.into_inner()); let (mut p, rx) = engine(&[]); p.cv.no_threads = false; let base = threads("cv-core"); let (f, kw) = files("thr"); let slot = std::cell::Cell::new(700u64);
    let a = |p: &mut PsLive, j: &str| { let k = p.cv.k.clone(); p.cv_apply(ctl_parse(j.as_bytes(), &k), "t"); };
    let feedn = |p: &mut PsLive, n: u64| { for _ in 0..n { slot.set(slot.get() + 1); p.sh.slot.store(slot.get(), Ordering::Relaxed); if p.cv.tap.is_some() { p.cv_exec(&arrival(slot.get(), 1), &buy(1), &|_| None); } p.cv_tick(); std::thread::sleep(Duration::from_millis(3)); } };
    for _ in 0..3 { a(&mut p, &kw); feedn(&mut p, 10); wait("its thread", || threads("cv-core") == base + 1); wait("the side channel", feed::tap_is_on); a(&mut p, r#"{"cv_mode": "off"}"#); assert!(p.cv.tap.is_none() && !feed::tap_is_on(), "log -> off: at once"); feedn(&mut p, 3); wait("its thread ends", || threads("cv-core") == base); }
    a(&mut p, &kw); feedn(&mut p, 12); let j = p.cv_finish().unwrap(); assert!(j["ready"] == true && j["mode"] == "log" && j["seen"]["pump_txs"].as_u64().unwrap() >= 12 && j["dead"] == false && j["keys"]["cv_mode"] == "log" && j["tap_lost"] == 0 && j["tap_us"][0].as_f64().unwrap() >= 0.0, "{j}"); wait("its thread ends", || threads("cv-core") == base);
    let r = recs(&rx); assert!(r.iter().any(|r| r["ev"] == "cv_file" && r["what"] == "table" && r["ok"] == true) && r.iter().any(|r| r["ev"] == "cv_start") && r.iter().any(|r| r["ev"] == "cv_status" && r["end"] == true) && r.iter().any(|r| r["ev"] == "cv_file" && r["what"] == "pool stream" && r["ok"] == false), "no yellowstone feed in a test: said, curve trades only: {r:?}");
    // a panic
    a(&mut p, r#"{"cv_mode": "off"}"#); p.cv.no_threads = true; a(&mut p, &kw); let (mut k, q) = p.cv.parked.take().unwrap(); k.panic_at = slot.get() as u32 + 12; let (clock, sh) = (p.sh.clone(), p.cv.sh.clone()); let h = std::thread::Builder::new().name("cv-core".into()).spawn(move || core_thread(k, q, clock)).unwrap(); p.cv.no_threads = false; p.cv.h = Some(h);
    feedn(&mut p, 40); wait("it died", || { p.cv_tick(); p.cv.dead }); let r = recs(&rx);
    assert_eq!((r.iter().filter(|r| r["ev"] == "cv_file" && r["what"] == "arm died" && r["err"] == "asked for by a test").count(), r.iter().filter(|r| r["ev"] == "cv_file" && r["what"] == "thread died").count()), (1, 1)); assert!(sh.dead.load(Ordering::Relaxed) && p.cv.tap.is_none() && !feed::tap_is_on());
    a(&mut p, r#"{"cv_mode": "off"}"#); a(&mut p, &kw); assert!(p.cv.tap.is_none(), "off for this run"); assert_eq!(p.cv_finish().unwrap()["dead"], true); drop(f);
}
// ---------------------------------------------------------------------------------------------------------------- dip122: what the notes hand to the live part
fn tied(tag: &str) -> (K, Arc<lv::Tie>, crossbeam_channel::Receiver<lv::LIn>) { let mut k = K::new(tag, ""); let (tx, rx) = crossbeam_channel::bounded(1_000); let tie = Arc::new(lv::Tie::default()); *tie.tx.lock().unwrap() = Some(tx); let _ = tie.user.set([0x5A; 32]); k.k.lv = Some(Box::new(LvT { tie: tie.clone(), ..Default::default() })); (k, tie, rx) }
/// PICKS only while they are wanted, one a coin until it is let go; every later trade of the coin; no pick behind a hole or of a launch the live gate refuses; the coin's pool, its addresses and state; our own trades are no rows; the day's turn
#[test]
fn dip122_what_the_notes_hand_over() {
    let _tap = TAP.lock().unwrap_or_else(|e| e.into_inner()); let _off = Off; let (mut k, tie, rx) = tied("hand"); let got = |rx: &crossbeam_channel::Receiver<lv::LIn>| rx.try_iter().collect::<Vec<_>>(); k.coin(4); assert!(k.k.sh.ready.load(Ordering::SeqCst)); k.k.tx(&vtx(1106, 10, 1_300, vec![ct(4, 12, 40.0, 41.0)])); assert!(got(&rx).is_empty() && of(&k.recs(), "cv_pick").len() == 1, "nobody asks for picks: the paper alone"); tie.want.store(true, Ordering::SeqCst);
    k.k.tx(&vtx(1108, 7, 1_700, vec![ct(4, 13, 41.0, 41.5), ct(4, 14, 41.5, 42.5)])); let g = got(&rx); let lv::LIn::Pick(p) = &g[0] else { panic!() }; let x = ct(4, 14, 41.5, 42.5); assert!(g.len() == 1 && p.mint == pk(4, 1) && p.coin == cv::key(&pk(4, 1)) && (p.slot, p.idx) == (1108, 7) && p.curve == (x.vsol, x.vtok) && p.v == 42.5 && p.fbp == 125 && p.creator == Some(pk(904, 2)) && p.pool.is_none() && p.p == cv::half(0.2) && p.user == pk(14, 2) && p.t_ready > 0, "the state behind the coin's last trade of the transaction: {p:?}");
    // while the live part has it: every trade, with a forecast where there is one, and no second pick
    k.k.tx(&vtx(1109, 1, 1_900, vec![ct(4, 15, 42.5, 44.0)])); k.k.tx(&vtx(1109, 2, 1_901, vec![ct(4, 15, 44.0, 43.95)])); k.k.tx(&vtx(1109, 3, 1_902, vec![ct(4, 15, 43.95, 43.5)])); k.k.tx(&vtx(1109, 4, 1_903, vec![ct(5, 15, 30.0, 30.01)])); let g: Vec<_> = got(&rx).into_iter().map(|m| if let lv::LIn::Row(r) = m { (r.slot, r.idx, r.dec, r.v, r.pool.is_some()) } else { panic!() }).collect(); assert_eq!(g, [(1109, 1, Some(cv::half(0.2)), 44.0, false), (1109, 2, None, 43.95, false), (1109, 3, Some(cv::half(-0.1)), 43.5, false)]);
    // our wallet's own trade: the state goes over, the study's rows do not know it
    let n = k.k.core.as_ref().unwrap().n.rows; let mut m = vtx(1109, 9, 1_904, vec![ct(4, 1, 43.5, 44.0)]); m.payer = [0x5A; 32]; m.tr[0].user = [0x5A; 32]; k.k.tx(&m); let g = got(&rx); assert!(k.k.core.as_ref().unwrap().n.rows == n && g.len() == 1 && matches!(&g[0], lv::LIn::Row(r) if r.dec.is_none() && r.v == 44.0), "{:?}", k.k.core.as_ref().unwrap().n);
    // let go: picked again
    tie.gone.lock().unwrap().push(cv::key(&pk(4, 1))); tie.gone_n.store(1, Ordering::SeqCst); k.k.tx(&vtx(1111, 1, 2_300, vec![ct(4, 15, 44.0, 45.5)])); assert!(matches!(&got(&rx)[..], [lv::LIn::Pick(_)]));
    // its pool opens and trades: the addresses a transaction of ours names
    let big = 200_000_000_000_000u64; let g9 = 1_000_000_000u64; let coin = cv::key(&pk(4, 1)); let pa = pk(31, 7); let pool = cv::key(&pa); let st = arbx::gd::PoolSt { base: big - 7, quote: 86 * g9, vq: 0, lp: 20, proto: 5, cr: 100 }; let mut o = ptx(1200, 1, vec![PoolEv::Create { pool, coin, wsol: true, base: big, quote: 84 * g9 }], vec![(coin, pk(4, 1))]); let plv = |mint: Option<Pk>, fee_to: Pk| feed::PoolLv { pool: pa, mint, prog: *pda::TOKEN_2022, st, creator: pk(8, 8), fee_to, user: pk(12, 2) }; o.lv = vec![plv(Some(pk(4, 1)), [0; 32])]; k.k.conn(); k.k.pool(&o, Instant::now()); let g = got(&rx); assert!(matches!(&g[..], [lv::LIn::Pool(c, p)] if *c == coin && p.pool == pa && p.creator == pk(8, 8) && p.prog == *pda::TOKEN_2022), "{}", g.len());
    let trade = |q: u64| PoolEv::Trade { pool, user: cv::key(&pk(12, 2)), buy: true, base: big / 50, q, y: big, x: 84 * g9, virt: 0, lp_bps: 20 }; let mut t = ptx(1201, 4, vec![trade(2 * g9)], vec![]); t.lv = vec![plv(None, pk(6, 6))]; k.k.pool(&t, Instant::now()); let g = got(&rx); let lv::LIn::Row(r) = &g[0] else { panic!() }; let (p, s) = r.pool.unwrap(); assert!(g.len() == 1 && p.fee_to == pk(6, 6) && s == st && r.dec == Some(cv::half(0.2)) && r.slot == 1201);
    // a buy in the pool: the same, as a pick, with the slot of the pool's first trade
    tie.gone.lock().unwrap().push(coin); tie.gone_n.store(1, Ordering::SeqCst); let mut t = ptx(1203, 4, vec![trade(3 * g9)], vec![]); t.lv = vec![plv(None, pk(6, 6))]; k.k.pool(&t, Instant::now()); let g = got(&rx); let lv::LIn::Pick(p) = &g[0] else { panic!() }; assert!(p.pool.unwrap().0.pool == pa && p.first == Some(1201) && p.mint == pk(4, 1) && p.slot == 1203);
    // a launch the live gate refuses: no accounts for a buy; a coin that lived through a hole: no pick
    let mut c = create(1204, 6, 900, 6, 906, "Cat"); c.lok = 0; k.k.tx(&c); k.k.tx(&vtx(1205, 6, 901, vec![ct(6, 11, 30.0, 40.0)])); k.k.tx(&vtx(1210, 10, 902, vec![ct(6, 12, 40.0, 41.5)])); let g = got(&rx); assert!(matches!(&g[..], [lv::LIn::Pick(p)] if p.mint == pk(6, 1) && p.creator.is_none()), "{}", g.len()); k.k.tx(&create(1210, 7, 903, 7, 907, "Pig")); k.k.tx(&vtx(1211, 7, 904, vec![ct(7, 11, 30.0, 40.0)])); k.k.sh.tap_drop.store(3, Ordering::Relaxed); k.k.tx(&vtx(1216, 10, 905, vec![ct(7, 12, 40.0, 41.5)])); assert!(got(&rx).is_empty(), "trades were lost: the coins alive then are not bought");
    k.k.turn(1_300); assert!(matches!(&got(&rx)[..], [lv::LIn::Turn])); let l = k.k.lv.as_ref().unwrap(); assert!(l.makers.is_empty() && l.pools.is_empty() && !l.watch.is_empty(), "the day is forgotten, the coins the live part has are not");
}
/// NEW FILES while it runs: the old tables are gone before the new ones are read; the paper's open bag ends there; a bad file leaves the old ones in place. (An own save does not exist: the newest file given is the one that counts)
#[test]
fn dip122_new_files_take_the_place_of_the_old() {
    let _tap = TAP.lock().unwrap_or_else(|e| e.into_inner()); let _off = Off; let mut k = K::new("nf", ""); k.coin(4); k.k.tx(&vtx(1106, 10, 1_300, vec![ct(4, 12, 40.0, 41.0)])); k.recs(); let d = std::env::temp_dir().join(format!("cvnf-{}", std::process::id())); std::fs::create_dir_all(&d).unwrap(); let t = d.join("new.cvt").to_str().unwrap().to_string(); table_file(&t, 1_050); let sha = sha_file(&t).unwrap(); let was = k.k.k.clone();
    let mut bad = was.clone(); bad.table = FlV { path: Some(t.clone()), sha: Some("0".repeat(64)) }; k.k.set(bad); let r = k.recs(); assert!(of(&r, "cv_file").iter().any(|x| x["what"] == "table" && x["ok"] == false) && k.k.core.as_ref().is_some_and(|c| c.tab.last_slot == 1_000 && c.coins() == 1), "a wrong sum: the old tables and coins stay");
    let mut good = was.clone(); good.table = FlV { path: Some(t), sha: Some(sha) }; k.k.set(good); let r = k.recs(); let c = k.k.core.as_ref().unwrap(); assert!(c.tab.last_slot == 1_050 && c.coins() == 0 && c.model.is_some() && k.k.ready(), "the fresh day's tables, and it says which"); assert!(of(&r, "cv_exit").iter().any(|x| x["why"] == "new_files") && of(&r, "cv_file").iter().any(|x| x["what"] == "table" && x["ok"] == true && x["last_slot"] == 1_050) && of(&r, "cv_start").len() == 1, "{r:?}"); std::fs::remove_dir_all(&d).ok();
}
