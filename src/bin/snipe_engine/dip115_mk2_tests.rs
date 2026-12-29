// =====================================================================================================================
// dip115 engine tests: MARKHOR 2's NOTES "mk2_mode" (ps120_mk2.rs; its pure core's own tests: src/markhor_tests.rs; the tapes: src/bin/mk2_replay.rs)
//  * the keys, the defaults, refusals: "live" is refused aloud; the pools' keys are not this part's; a half-written file changes nothing
//  * the files: sha256, age, another kind; the old model stays; a swap between two slots; its own save, written a piece a slot, is the next start file
//  * the kernel without a thread: a pick is made at the end of slot s-2 of what was told by then; the records; holes, lost and missing tries, late slots, refused launches
//  * NOTHING CAN BE SENT: the text of its two files, who reads them, the engine's word
//  * THE GOLDEN: absent / off = the engine without the key; log = the same once its own records are cut
//  * the threads: its own queue and thread with every other arm on or off; a full queue; a panic ends MARKHOR alone
// =====================================================================================================================
use super::super::dip26_tests::golden_pass;
use super::super::dip65_tests::{ctl_file, cut_key, norm_wall, ra_digest, ra_flags, CTL_R124ISH};
use super::super::ps111_sl2::dip111_sl2_tests::{at, engine, recs, w, Coin, Files, H, MS, S, USER};
use super::*;
use arbx::dip::TradeEvent;
use arbx::feeds::ExecInfo;
use arbx::markhor::COST;
include!("../../markhor_test_file.rs");

type POut = pslive::Out;
fn parse(j: &str) -> CtlM { ctl_parse(j.as_bytes(), &KeysM::default()).unwrap() }
fn put(f: &Files, n: &str, name: &str, slot: u32, v: [f32; 2]) { f.put(n, &mk2_file(&two::input_names2(), name, slot, 0.5, 0.02, v, (0, 255))); }
fn files(tag: &str, slot: u32) -> Files { let f = Files::new(&format!("mk{tag}")); put(&f, "a.mk2m", "A", slot, [0.05, 0.03]); put(&f, "b.mk2m", "B", slot + 1, [0.09, 0.08]); put(&f, "no.mk2m", "NO", slot + 2, [-0.5, -0.5]); f.start(slot); f }
fn keys_of(f: &Files, model: &str, more: &str) -> String {
    let q = |k: &str, n: &str| { let (p, s) = f.sha(n); format!(r#""{k}": "{p}", "{k}_sha256": "{s}""#) };
    format!(r#"{{"mk2_mode": "log", {}, {}, {}{}}}"#, q("mk2_model", model), q("mk2_state_y", "y.sl1s"), q("mk2_state", "t.sl2s"), if more.is_empty() { String::new() } else { format!(", {more}") })
}
struct K { k: Box<KerM>, rx: crossbeam_channel::Receiver<POut>, r: Vec<serde_json::Value>, l: Vec<String> }
impl K {
    fn new(keys: &str) -> K { let (tx, rx) = crossbeam_channel::unbounded(); let c = parse(keys); assert!(c.errs.is_empty(), "{:?}", c.errs); let mut k = Box::new(KerM::new(c.k, USER, tx, Arc::new(ShM::default()))); k.inline = true; K { k, rx, r: Vec::new(), l: Vec::new() } }
    fn pump(&mut self) { for o in self.rx.try_iter() { match o { POut::Rec(v) => self.r.push(v), POut::Line(l) => self.l.push(l) } } }
    fn of(&self, ev: &str) -> Vec<&serde_json::Value> { self.r.iter().filter(|r| r["ev"] == ev).collect() }
    fn said(&self, what: &str) -> Vec<&serde_json::Value> { self.of("mk2_file").into_iter().filter(|r| r["what"] == what).collect() }
    fn set(&mut self, keys: &str) { let c = parse(keys); assert!(c.errs.is_empty(), "{:?}", c.errs); self.k.set(c.k); }
    fn slots(&self) -> Vec<u64> { self.of("mk2_pick").iter().map(|r| r["slot"].as_u64().unwrap()).collect() }
    /// slot s: a try of somebody, its txs, a tx of nobody's coin
    fn feed(&mut self, coins: &mut [Coin], s: u32, ms: u64) { self.k.try_(&TryTx { slot: s as u64, idx: 0, payer: 1, keys: vec![] }, at(s, ms)); for (i, x) in coins.iter_mut().flat_map(|c| c.slot(s)).enumerate() { self.k.tx(&x, at(s, ms + 4 + i as u64)); } self.k.tx(&STx { slot: s, idx: 99, fee: 1, cr: vec![], tr: vec![] }, at(s, ms)); }
    /// slots a..=b, each slot closed in time
    fn play(&mut self, coins: &mut [Coin], a: u32, b: u32) { for s in a..=b { self.feed(coins, s, 1); self.k.tick(at(s, 60), s as u64); self.k.sh.launch.answer(|_| None); } self.pump(); }
}
const A0: u32 = 1_000_000;
/// the first slot whose end may give a pick
const GO: u32 = A0 - 1 + WARM;
fn warm(keys: &str) -> K { let mut c = K::new(keys); c.play(&mut [], A0, GO); assert!(c.k.ready(), "{:?}", c.r); c }
fn close(a: &serde_json::Value, b: f64) -> bool { (a.as_f64().unwrap() - b).abs() < 1e-6 }

#[test]
fn dip115_mk2_keys() {
    let c = parse(r#"{"sl1": "live", "sl2": "log", "sl3_mode": "log"}"#); assert_eq!((c.on, c.any, c.errs.len(), &c.k), (Some(false), false, 0, &KeysM::default())); assert_eq!(parse(r#"{"mk2_mode": "off", "mk2_pools": "off"}"#).on, Some(false));
    let sha = "ab".repeat(32); let j = format!(r#"{{"mk2_mode": "log", "mk2_model": "/a", "mk2_model_sha256": "{}", "mk2_model_age_h": 12.5, "mk2_state": "/b", "mk2_state_sha256": "{sha}", "mk2_state_y": "/c", "mk2_state_y_sha256": "{sha}", "mk2_state_age_h": 3.0, "mk2_state_from": "files", "mk2_save": "/d", "mk2_save_min": 5, "mk2_grace_ms": 20, "mk2_grace2_ms": 30, "mk2_ours": ["{}"]}}"#, sha.to_uppercase(), b58(&w(9)));
    let c = parse(&j); assert!(c.errs.is_empty() && c.on == Some(true) && c.any, "{:?}", c.errs); let said: BTreeMap<_, _> = c.k.state().into_iter().collect(); assert_eq!(said.len(), KEYS.len()); let v: serde_json::Value = serde_json::from_str(&j.replace(&sha.to_uppercase(), &sha)).unwrap(); for k in KEYS { assert_eq!(said[k], v[k], "{k}"); assert_ne!(KeysM::default().state().into_iter().find(|x| x.0 == k).unwrap().1, v[k], "{k}: not its default"); } assert_eq!(parse(&serde_json::to_string(&said).unwrap()).k, c.k);
    // a wrong value: refused by name, the one in force stays
    let was = c.k.clone();
    for (k, v) in [("mk2_model", "5"), ("mk2_model_sha256", r#""xy""#), ("mk2_model_age_h", "0"), ("mk2_state", r#""""#), ("mk2_state_sha256", "1"), ("mk2_state_y", "[]"), ("mk2_state_y_sha256", r#""z""#), ("mk2_state_age_h", "241"), ("mk2_state_from", r#""seller""#), ("mk2_save", "0"), ("mk2_save_min", "0"), ("mk2_grace_ms", "201"), ("mk2_grace2_ms", "-1"), ("mk2_ours", r#"["x"]"#)] {
        let c = ctl_parse(format!(r#"{{"mk2_mode": "log", "{k}": {v}}}"#).as_bytes(), &was).unwrap(); assert_eq!((c.errs.len(), c.errs[0].0.as_str(), c.on), (1, k, Some(true)), "{k} {v}"); assert_eq!(c.k.state().into_iter().find(|x| x.0 == k), was.state().into_iter().find(|x| x.0 == k), "{k}");
    }
    // LIVE: refused aloud; another word; a misspelled key
    for (j, k, w) in [(r#"{"mk2_mode": "live"}"#, K_MODE, "was not started with"), (r#"{"mk2_mode": 1}"#, K_MODE, "off | log"), (r#"{"mk2_size": 1}"#, "mk2_size", "unknown")] { let c = parse(j); assert!(c.errs.len() == 1 && c.errs[0].0 == k && c.errs[0].1.contains(w), "{j} {:?}", c.errs); assert_eq!(c.on, match j { j if j.contains(r#"mode": "log"#) => Some(true), j if j.contains("mk2_mode") => None, _ => Some(false) }, "{j}"); }
    assert!(ctl_parse(br#"{"mk2_mode": "#, &was).is_err() && ctl_parse(b"[]", &was).is_err());
}

/// the engine: every change one line old -> new; "live" never takes hold; a half-written file changes nothing
#[test]
fn dip115_mk2_the_engine_and_live() {
    let _acct = ACCT_TESTS.lock().unwrap_or_else(|e| e.into_inner());
    let (mut p, rx) = engine(&[]); let a = |p: &mut PsLive, j: &str| { let k = p.mk2.k.clone(); p.mk2_apply(ctl_parse(j.as_bytes(), &k), "t"); };
    a(&mut p, r#"{"sl2": "off"}"#); assert!(recs(&rx).is_empty() && p.mk2_fs().is_none() && p.mk2_finish().is_none() && !p.mk2.used);
    // OFF TAKES NOTHING, its files named or not: no thread, no queue, none of them opened (they do not exist: a look would be said), no second copy of the others' tries
    let gone = format!(r#"{{"mk2_mode": "off", "mk2_model": "/no/such.mk2m", "mk2_model_sha256": "{0}", "mk2_state_y": "/no/such.sl1s", "mk2_state_y_sha256": "{0}", "mk2_state": "/no/such.sl2s", "mk2_state_sha256": "{0}"}}"#, "a".repeat(64));
    a(&mut p, &gone); let r = recs(&rx); assert!(r.iter().all(|r| r["ok"] == true && !r.to_string().contains("mk2_file")) && p.mk2.tap.is_none() && p.mk2.h.is_none() && p.mk2.parked.is_none() && !p.mk2.on, "{r:?}"); for _ in 0..200 { p.mk2_tick(); } assert!(recs(&rx).is_empty() && p.mk2.h.is_none() && p.mk2_fs().is_none()); a(&mut p, "{}"); recs(&rx);
    a(&mut p, r#"{"mk2_mode": "live"}"#); let r = recs(&rx); assert!(r.len() == 1 && r[0]["ok"] == false && r[0]["key"] == "mk2_mode" && r[0]["err"].as_str().unwrap().contains("was not started with") && p.mk2.tap.is_none() && !p.mk2.on, "{r:?}");
    a(&mut p, r#"{"mk2_mode": "log"}"#); let r = recs(&rx); assert!(r.len() == 1 && r[0]["ok"] == true && r[0]["dip115"] == serde_json::json!({"mk2_mode": "log"}) && r[0]["was"]["dip115"]["mk2_mode"] == "off" && p.mk2.tap.is_some(), "{r:?}");
    a(&mut p, r#"{"mk2_mode": "live"}"#); let r = recs(&rx); assert!(r.len() == 1 && r[0]["ok"] == false && p.mk2.on, "log stays log");
    a(&mut p, r#"{"mk2_mode": "log", "mk2_grace_ms": 12}"#); let r = recs(&rx); assert!(r.len() == 1 && r[0]["dip115"] == serde_json::json!({"mk2_grace_ms": 12})); let (mut k, q) = p.mk2.parked.take().unwrap(); for m in q.try_iter() { if let MIn::Set(x) = m { k.set(*x); } } assert_eq!(k.k, p.mk2.k);
    a(&mut p, r#"{"mk2_mode": "off", "mk2_gra"#); let r = recs(&rx); assert!(r.len() == 1 && r[0]["key"] == "the file" && p.mk2.on); a(&mut p, r#"{"mk2_mode": "log", "mk2_grace_ms": 12}"#); assert!(recs(&rx).is_empty());
    // what it asks of a launch the main loop answers with the live gate's own word: nobody saw this coin launch
    p.mk2.sh.launch.ask(1_000_010, [w(0x55)].into_iter()); p.launch115(&|_| None); assert_eq!(p.mk2.sh.launch.get(&w(0x55), 1_000_010), Some(Some("no_launch_accounts")));
    a(&mut p, "{}"); let r = recs(&rx); assert!(r.len() == 1 && r[0]["dip115"]["mk2_mode"] == "off" && p.mk2.tap.is_none() && !p.mk2.on); assert_eq!(p.mk2_finish().unwrap()["mode"], "off");
}

/// THE FILES: refused aloud and once, the old model stays; a good one takes over between two slots; the records' age; its own save
#[test]
fn dip115_mk2_files() {
    let f = files("files", 999_000); let key = |m: &str, x: &str| keys_of(&f, m, x);
    let mut c = warm(&key("a.mk2m", "")); let m = c.said("model")[0]; assert!(m["ok"] == true && m["name"] == "A" && m["trees"] == 12 && m["slot"] == 999_000 && m["places"] == Places::embedded().sha256, "{m}"); let s = c.said("start")[0]; assert!(s["wallets"] == 49 && s["triers"] == 1 && s["from"] == serde_json::json!(["control file", "control file"]) && s["slot"] == 999_000, "{s}");
    let bad = key("a.mk2m", "").replace(&f.sha("a.mk2m").1, &"0".repeat(64)); c.set(&bad); c.play(&mut [], GO + 1, GO + 3); assert!(c.said("model").len() == 2 && c.said("model")[1]["err"].as_str().unwrap().contains("the control file says") && c.k.ready() && c.k.m.as_ref().unwrap().0.name == "A"); assert!(c.l.iter().any(|l| l.contains("the old one stays")));
    c.set(&key("a.mk2m", "")); c.play(&mut [], GO + 4, GO + 5); assert!(c.said("model").last().unwrap()["again"] == true && c.k.json()["err"].as_object().unwrap().is_empty());
    let b = std::fs::read(f.p("a.mk2m")).unwrap(); f.put("cut.mk2m", &b[..b.len() - 100]); f.put("other.mk2m", b"SL2M\x01\0\0\0 more"); put(&f, "old.mk2m", "OLD", 300_000, [0.05, 0.03]); put(&f, "ahead.mk2m", "AHEAD", 9_000_000, [0.05, 0.03]);
    let mut t = GO + 6; for (n, w) in [("cut.mk2m", "step 2"), ("other.mk2m", "not a MK2M"), ("old.mk2m", "h old"), ("ahead.mk2m", "ahead of the chain")] { c.set(&key(n, "")); c.play(&mut [], t, t + 1); t += 2; assert!(c.said("model").last().unwrap()["err"].as_str().unwrap().contains(w), "{n} {:?}", c.said("model").last()); assert_eq!(c.k.m.as_ref().unwrap().0.name, "A"); }
    c.set(&key("b.mk2m", "")); c.play(&mut [], t, t + 1); assert!(c.k.m.as_ref().unwrap().0.name == "B" && c.k.n.swaps == 1 && c.k.n.holes == 0 && c.said("model").last().unwrap()["was"] == f.sha("a.mk2m").1);
    // the records: too old, not there, no key
    for (more, w) in [(r#""mk2_state_age_h": 0.05"#, "h old")] { let c0 = parse(&key("a.mk2m", more)); assert_eq!(c0.errs.len(), 1, "{w}"); } let mut c = K::new(&key("a.mk2m", r#""mk2_state_age_h": 0.1"#)); c.play(&mut [], 1_003_000, 1_003_002); assert!(!c.k.ready() && c.said("state")[0]["err"].as_str().unwrap().contains("h old"));
    let mut c = K::new(&key("a.mk2m", "").replace("y.sl1s", "gone.sl1s")); c.play(&mut [Coin::new(w(0x71), A0 + 2, 0)], A0, A0 + 9); assert!(!c.k.ready() && c.said("state").len() == 1 && c.of("mk2_pick").is_empty()); let mut c = K::new(r#"{"mk2_mode": "log"}"#); c.play(&mut [], A0, A0 + 5); assert_eq!((c.said("model").len(), c.said("state").len()), (1, 1)); assert!(!c.k.sh.ready.load(Ordering::Relaxed));
}
/// ITS OWN SAVE: a piece a slot, the engine's own reader takes it, the next start prefers it; the same wallets as in memory
#[test]
fn dip115_mk2_its_own_save() {
    let f = files("save", 999_000); let key = keys_of(&f, "a.mk2m", &format!(r#""mk2_save": "{}", "mk2_save_min": 1"#, f.p("own"))); let mut c = warm(&key); let mut coins = [Coin::new(w(0x71), GO + 2, GO + 30)]; c.play(&mut coins, GO + 1, GO + 60); assert!(c.said("saved").iter().filter(|r| r["ok"] == true).count() >= 1, "{:?}", c.said("saved"));
    // pieces of 7 wallets a time = the file of one piece
    { let w = &c.k.s.as_ref().unwrap().core.w; let two = c.k.s.as_ref().unwrap().two.w.clone(); let (tx, rx) = crossbeam_channel::unbounded(); let one = |p: &str, k: usize| { let mut z = Saver::new(f.p(p), 5, w, two.clone()).unwrap(); let mut n = 1; while !z.step(w, k).unwrap() { n += 1; } z.end(&tx); let r = rx.try_recv().unwrap().rec().unwrap(); assert_eq!(r["ok"], true, "{r}"); n };
      assert!(one("p7", 7) > 5 && one("p9", 1 << 30) == 1); let (a, b) = (seller_pre::load(&f.p("p7.sl1s"), 64).unwrap().0, seller_pre::load(&f.p("p9.sl1s"), 64).unwrap().0); let v = |w: &sl::Wallets| { let mut v: Vec<(u64, Vec<u32>)> = w.iter().filter(|x| !x.1.is_empty()).map(|x| (x.0, x.1.to_arr().iter().map(|y| y.to_bits()).collect())).collect(); v.sort(); v }; assert!(v(&a) == v(&b) && v(&a) == v(w) && v(w).len() > 49, "{} {}", v(&a).len(), v(w).len()); }
    let end = c.k.finish(); c.pump(); assert!(end["saves"].as_u64().unwrap() >= 2 && end["save_errs"] == 0 && c.said("saved").last().unwrap()["slot"] == GO + 59);
    let mut d = K::new(&key); d.play(&mut [], GO + 70, GO + 71); let s = d.said("start")[0]; assert!(s["from"] == serde_json::json!(["own save", "own save"]) && s["slot_y"] == GO + 59 && s["wallets"].as_u64().unwrap() > 49, "{s}");
    let mut d = K::new(&key.replace("\"mk2_save\"", "\"mk2_state_from\": \"files\", \"mk2_save\"")); d.play(&mut [], GO + 70, GO + 71); assert_eq!(d.said("start")[0]["from"][0], "control file"); std::fs::write(f.p("own.sl1s"), b"x").unwrap(); let mut d = K::new(&key); d.play(&mut [], GO + 70, GO + 71); assert!(d.said("own save").len() == 1 && d.said("start")[0]["from"] == serde_json::json!(["control file", "own save"]), "{:?}", d.r);
}

/// A PICK AND ITS MONEY: made at the end of slot s-2 for slot s; written once; its money when slot s+26 is over, as the core's price says, MODELLED on every record of money
#[test]
fn dip115_mk2_picks_and_money() {
    let f = files("pick", 999_000); let mut c = warm(&keys_of(&f, "a.mk2m", "")); let sale = GO + 40; let mut coins = [Coin::new(w(0x71), GO + 2, sale)]; c.play(&mut coins, GO + 1, sale);
    // (slot `sale` is played, slot sale-1 is over: the last pick is for slot sale+1)
    let s = c.slots(); assert!(*s.last().unwrap() == sale as u64 + 1 && s.contains(&(sale as u64)) && s.windows(2).all(|x| x[0] < x[1]) && c.of("mk2_buy").is_empty(), "{s:?}");
    let p = c.of("mk2_pick").into_iter().find(|r| r["slot"] == sale).unwrap().clone(); let u = (0.75 * (0.032 - COST) + 0.25 * (0.052 - COST)) / 0.49; assert!(p["part"] == "curve" && p["mint"] == b58(&w(0x71)) && p["holder"] == b58(&H) && p["size"] == 1.0 && p["limit"] == 0.05 && close(&p["value"], u) && close(&p["chance"], 0.02) && p["label"] == "MODELLED" && p["late"] == false && p["rank"] == 0, "{p}");
    c.play(&mut coins, sale + 1, sale + 26); assert!(c.of("mk2_buy").is_empty(), "slot s+26 is not over"); c.play(&mut coins, sale + 27, sale + 60);
    let n = [c.k.ntx.txs(sale - 1), c.k.ntx.txs(sale)]; let b = c.of("mk2_buy"); assert!(!b.is_empty() && b.iter().all(|x| x["label"] == "MODELLED")); let x = b.iter().find(|r| r["slot"] == sale).unwrap(); let (a, l) = (&x["all_tries_leave"], &x["tries_that_really_leave"]); assert!(a["part_that_buys"].as_f64().unwrap() > l["part_that_buys"].as_f64().unwrap() && l["part_that_buys"].as_f64().unwrap() > 0.0 && a["normal"].as_f64().unwrap() >= a["cautious"].as_f64().unwrap(), "{x}");
    // the same number from the core's price, asked here
    { let k = &c.k.s.as_ref().unwrap().core; let t = k.trades_of(&w(0x71)).unwrap(); let g = k.wallet(sl::id8(&H)).unwrap(); let q = arbx::markhor::price(t, g, sale, 0.05, 1.0, p["lead"].as_str().map(|n| LEAD.iter().position(|y| *y == n).unwrap()).unwrap(), n, Places::embedded()); assert!(close(&a["normal"], q.mean(0)[1]) && close(&a["cautious"], q.mean(0)[2]), "{x} {:?}", q.mean(0)); }
    let j = c.k.json(); assert!(j["picks"]["picks"] == c.slots().len() && j["picks"]["priced"].as_u64().unwrap() > 0 && j["picks"]["launch_open"] == 0 && j["holes"] == 0 && j["money"]["curve"]["all_tries_leave"]["at"].as_array().unwrap().len() == 3, "{j}");
    let m = &j["money"]["curve"]["all_tries_leave"]["worst"]; assert!(m["buys"].as_f64().unwrap() > 0.0 && m["fees"].as_f64().unwrap() > j["money"]["curve"]["tries_that_really_leave"]["worst"]["fees"].as_f64().unwrap() && j["money"]["label"] == "MODELLED"); c.k.finish(); c.pump(); assert_eq!(c.of("mk2_sum").len(), 1);
    // a model that promises a loss: nobody is picked, though the gate lets the holders through
    let mut c = warm(&keys_of(&f, "no.mk2m", "")); c.play(&mut [Coin::new(w(0x71), GO + 2, sale)], GO + 1, sale); let j = c.k.json(); assert!(c.of("mk2_pick").is_empty() && j["picks"]["gate"].as_u64().unwrap() > 20 && j["picks"]["looked_at"] == 0);
    // a launch the live gate refuses: noted as refused, no money; one nobody answers for: taken, counted
    for (answer, refused) in [(true, true), (false, false)] { let mut c = warm(&keys_of(&f, "a.mk2m", "")); let mut coins = [Coin::new(w(0x71), GO + 2, sale)]; for s in GO + 1..=sale + 60 { c.feed(&mut coins, s, 1); c.k.tick(at(s, 60), s as u64); if answer { c.k.sh.launch.answer(|_| Some("no_launch_accounts")); } } c.pump(); let j = c.k.json(); let p = &j["picks"]; assert_eq!((p["refused_launch"].as_u64().unwrap() > 0, p["priced"].as_u64().unwrap() > 0, p["launch_open"].as_u64().unwrap() > 0, c.of("mk2_buy").is_empty()), (refused, !refused, !refused, refused), "{j}"); }
}
/// WHAT IS KNOWN AT THE MOMENT OF THE PICK: a stream that is cut behind slot s-2 gives the same picks for slot s as one that goes on, even when slot s-1 is told before slot s-2 is judged
#[test]
fn dip115_mk2_a_cut_stream() {
    let f = files("cut", 999_000); let key = keys_of(&f, "a.mk2m", ""); let sale = GO + 30; let coin = || [Coin::new(w(0x71), GO + 2, sale), Coin::new(w(0x72), GO + 6, 0)]; let bare = |r: &serde_json::Value| { let mut r = r.clone(); for k in ["t", "clock"] { r.as_object_mut().unwrap().remove(k); } r };
    let mut a = warm(&key); a.play(&mut coin(), GO + 1, sale + 5); let whole: Vec<_> = a.of("mk2_pick").into_iter().map(bare).collect(); let mut seen = 0;
    for t in [GO + 9, sale - 2, sale - 1, sale, sale + 2] {
        // cut: nothing behind slot t but one empty tx that says slot t+1 has begun
        let mut b = warm(&key); let mut c = coin(); b.play(&mut c, GO + 1, t); b.k.tx(&STx { slot: t + 1, idx: 0, fee: 1, cr: vec![], tr: vec![] }, at(t + 1, 1)); b.k.tick(at(t + 1, 60), t as u64 + 1); b.pump(); assert_eq!(b.k.closed, t);
        let of = |v: &[serde_json::Value]| v.iter().filter(|r| r["slot"] == t + 2).cloned().collect::<Vec<_>>(); let cut: Vec<_> = of(&b.of("mk2_pick").into_iter().map(bare).collect::<Vec<_>>()); assert_eq!(cut, of(&whole), "slot {}", t + 2); seen += cut.len();
    }
    assert!(seen >= 5, "{seen}");
    // slot t+1 told whole within the grace: judged by slot t's end all the same
    let mut b = warm(&key); let mut c = coin(); for s in GO + 1..=sale + 5 { b.feed(&mut c, s, 1); if s > GO + 1 { b.k.tick(at(s, 60), s as u64); } } b.pump(); assert_eq!(b.of("mk2_pick").into_iter().map(bare).collect::<Vec<_>>(), whole);
}
/// FAIL CLOSED: txs lost, silence, tries lost, no tries at all: no pick, said once; the picks come back; a late slot's picks are noted and never counted
#[test]
fn dip115_mk2_fails_closed() {
    let f = files("fail", 999_000); let key = keys_of(&f, "a.mk2m", ""); let coin = |b: u32| [Coin::new(w(0x71), b, 0)];
    let mut c = warm(&key); let mut k = coin(GO + 2); c.play(&mut k, GO + 1, GO + 20); let n = c.slots().len(); assert!(n > 10); c.k.sh.tap_drop.fetch_add(3, Ordering::Relaxed); c.play(&mut k, GO + 21, GO + 60); assert!(c.said("hole").len() == 1 && c.said("hole")[0]["why"].as_str().unwrap().contains("full queue") && c.slots().len() <= n + 1 && c.k.n.holes == 1);
    let from = GO + 20 + WARM + 4; let mut k2 = [Coin::new(w(0x72), from, 0)]; c.play(&mut k2, GO + 61, from + 20); assert!(c.slots().len() > n + 5, "{:?} {n} {}", c.slots(), c.k.json()); assert!(*c.slots().iter().find(|s| **s > GO as u64 + 30).unwrap() > GO as u64 + WARM as u64);
    // no trade for a while
    let mut c = warm(&key); c.play(&mut coin(GO + 2), GO + 1, GO + 10); c.play(&mut [], GO + 10 + SILENT + 2, GO + 10 + SILENT + 3); assert!(c.said("hole").len() == 1 && c.said("hole")[0]["why"] == "no trade for a while");
    // the others' tries: lost at a full queue; none told for a while (the coins go on)
    let mut c = warm(&key); let mut k = coin(GO + 2); c.play(&mut k, GO + 1, GO + 20); let n = c.slots().len(); c.k.drops2 = c.k.drops2.wrapping_sub(5); c.play(&mut k, GO + 21, GO + 21 + BLIND - 1); assert!(c.slots().len() == n && c.said("tries lost").len() == 1 && c.said("tries lost")[0]["n"] == 5, "{} {n}", c.slots().len()); c.play(&mut k, GO + 21 + BLIND, GO + 40); assert!(c.slots().len() > n + 5);
    let mut c = warm(&key); let mut k = coin(GO + 2); c.play(&mut k, GO + 1, GO + 5); for s in GO + 6..=GO + 60 { for (i, x) in k[0].slot(s).iter().enumerate() { c.k.tx(x, at(s, 5 + i as u64)); } c.k.tx(&STx { slot: s, idx: 99, fee: 1, cr: vec![], tr: vec![] }, at(s, 1)); c.k.tick(at(s, 60), s as u64); } c.pump(); assert!(c.said("no tries").len() == 1 && *c.slots().last().unwrap() <= (GO + 5 + SILENT + 2) as u64 && c.k.n.blind > 20, "{:?}", c.slots());
    // LATE: slot s has begun when slot s-2 is judged
    let mut c = warm(&key); let mut k = coin(GO + 2); c.play(&mut k, GO + 1, GO + 10); let n = c.slots().len(); for s in GO + 11..=GO + 60 { c.feed(&mut k, s, 1); c.k.tick(at(s, 60), s as u64 + 1); } c.pump(); let v = c.of("mk2_pick"); assert!(v.len() > n && v[n..].iter().all(|r| r["late"] == true) && v[..n].iter().all(|r| r["late"] == false)); let j = c.k.json(); assert!(j["picks"]["late"].as_u64().unwrap() > 0 && j["picks"]["priced"].as_u64().unwrap() <= n as u64, "{j}");
    // a coin nobody saw born is no coin of ours; a slot far ahead of the clock is dropped
    let mut c = warm(&key); let mut k = coin(GO + 2); for s in GO + 1..=GO + 20 { let v = k[0].slot(s); for mut x in v { x.cr.clear(); c.k.tx(&x, at(s, 5)); } c.k.try_(&TryTx { slot: s as u64, idx: 0, payer: 1, keys: vec![] }, at(s, 1)); c.k.tick(at(s, 60), s as u64); } c.pump(); assert!(c.of("mk2_pick").is_empty()); c.k.tx(&STx { slot: GO + 9_000, idx: 1, fee: 1, cr: vec![], tr: vec![] }, at(GO + 21, 1)); assert!(c.k.n.bad_slot == 1 && c.k.n.holes == 0);
}

fn code(t: &str) -> String { t.lines().map(|l| match l.find("//") { Some(i) if !l[..i].ends_with(':') => &l[..i], _ => l }).collect::<Vec<_>>().join("\n") }
/// THE ONE WAY OUT: its notes' two files name nothing the sending parts are made of; a list of picks leaves its thread in one place, asked for by one flag, and one file of the engine takes it and sets the flag; the rest of the engine touches this arm
/// at its few hooks alone
#[test]
fn dip115_the_one_way_out() {
    for (n, t) in [("ps120_mk2.rs", include_str!("ps120_mk2.rs")), ("markhor.rs", include_str!("../../markhor.rs"))] {
        let c = code(t); let c = if n == "ps120_mk2.rs" { c.replace("super::ps124_mk2live::", "") } else { c }; for bad in ["Sh2", "Lv2", "ps102", "ps106", "ps112", "ps114", "ps116", "ps119", "ps62", "crate::send", "arbx::send", "Paths", "ALL_PATHS", "SigningKey", "Keypair", "sign(", "BLOCKHASH", "TcpStream", "UdpSocket", "reqwest", "hyper", "tokio", "http", "send_tx", "sendTransaction", "Attempt", "atx", "n_picks", ".wins", "Command::new", ".yes", "unsafe", ".sl1.", ".sl2.", ".sl3.", ".sw1.", "want.store"] { assert!(!c.contains(bad), "{n} names {bad}"); }
    }
    // what its thread and the main loop share: counters, flags, the coins whose launch is asked for, and the one list
    let c = code(include_str!("ps120_mk2.rs")); let i = c.find("pub struct ShM").unwrap(); let sh = &c[i..i + c[i..].find("}\n").unwrap()]; assert_eq!((sh.matches("Mutex").count(), sh.matches("offers: Mutex<Vec<(u32, Vec<YesM>, u64)>>").count(), sh.matches("want: AtomicBool").count()), (1, 1, 1), "{sh}"); assert!(sh.contains("launch: super::ps115_launch::Ask") && !sh.contains("Pick"), "{sh}");
    assert_eq!((c.matches("offers.lock()").count(), c.matches("n_offers.store").count(), c.matches(".give(").count(), c.matches("fn give(").count()), (1, 1, 1, 1)); assert_eq!(c.matches("Sender<").count(), c.matches("Sender<Out>").count() + c.matches("Sender<MIn>").count() + c.matches("Sender<serde_json::Value>").count());
    // who names this arm at all, and how
    let d = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src/bin/snipe_engine"); let (mut who, mut take, mut want) = (Vec::new(), Vec::new(), Vec::new());
    for e in std::fs::read_dir(&d).unwrap().flatten() {
        let n = e.file_name().into_string().unwrap(); if !n.ends_with(".rs") || n.contains("_tests") || n == "ps120_mk2.rs" || n.starts_with("ps121") || n.starts_with("ps122") || n.starts_with("ps123") || n.contains("_svm") { continue; } let c = code(&std::fs::read_to_string(e.path()).unwrap());
        if c.contains("offers.lock()") { take.push(n.clone()); } if c.contains("mk2.sh") && c.contains("want.store(") || c.contains("mk2.sh.want") { want.push(n.clone()); } if n == "ps124_mk2live.rs" { continue; } if c.contains("ShM") || c.contains("YesM") { panic!("{n} names the list"); } if c.replace("mk2p", "").contains("mk2") { who.push(n); }
    }
    assert_eq!((take, want), (vec!["ps124_mk2live.rs".to_string()], vec!["ps124_mk2live.rs".to_string()])); who.sort(); assert_eq!(who, WHO);
}
/// the files that have a hook of the curve part: the queues, the clock and the end; the sender's own queue and count; who goes first; what a fill, a sale and a read of tokens belong to
const WHO: [&str; 9] = ["ps100_replay.rs", "ps101_sim.rs", "ps101_sl1live.rs", "ps115_launch.rs", "ps119_sl3live.rs", "ps43.rs", "ps90_x.rs", "psctl47.rs", "pslive.rs"];

fn passes(ctl_json: &str) -> Vec<(u8, Vec<String>)> {
    [(116u8, 5u64), (117, 0)].into_iter().map(|(tag, fe)| {
        let ctl = ctl_file(&format!("d115mk{tag}"), ctl_json); let fl = ra_flags(&ctl); let ex: Vec<&str> = fl.iter().map(|s| s.as_str()).collect();
        let l = golden_pass(tag, &ex, arbx::presend::Params { whale_pct: 6.0, tp: 0.20, ..Default::default() }, fe).expect("testdata/presend_parity.json"); let _ = std::fs::remove_file(&ctl); (tag, l.into_iter().map(|l| norm_wall(&l.replace(&ctl, "<ctl>"))).collect())
    }).collect()
}
/// off: the bytes of an engine without an mk2 key; log: nothing but its own records and lines more, whatever SELLER and SELLER2 do: THE OTHER ARMS CHOOSE AND SEND THE SAME
#[test]
fn dip115_golden_mk2_absent_off_and_log() {
    let _acct = ACCT_TESTS.lock().unwrap_or_else(|e| e.into_inner()); arbx::feeds::own_fail_watch([0x5Au8; 32]); let rt = tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap(); let _g = rt.enter();
    let with = |x: &str| format!("{}, {x}}}", CTL_R124ISH.trim_end().trim_end_matches('}'));
    let cut = |p: Vec<(u8, Vec<String>)>, own: &mut usize| -> Vec<(u8, Vec<String>)> { p.into_iter().map(|(t, l)| (t, l.into_iter().filter_map(|l| {
        if let Some(j) = l.strip_prefix("R ") { let v: serde_json::Value = serde_json::from_str(j).unwrap(); if v["ev"].as_str().is_some_and(|e| e.starts_with("mk2_")) || v.get("dip115").is_some() { *own += 1; return None; } Some(l) }
        else if let Some(j) = l.strip_prefix("F ") { Some(format!("F {}", cut_key(j, "dip115_markhor2").unwrap_or_else(|| j.to_string()))) } else if l.starts_with("L ") && (l.contains("LEDGER MODES dip115") || l.contains("MK2")) { *own += 1; None } else { Some(l) }
    }).collect())).collect() };
    let base = passes(CTL_R124ISH); let (d0, n0, arms, fills) = ra_digest(&base); assert!(n0 > 30_000 && arms > 0 && fills > 0); assert_eq!(ra_digest(&passes(&with(r#""mk2_mode": "off", "mk2_pools": "off""#))), ra_digest(&base), "off: nothing written"); assert_eq!(ra_digest(&passes(&with(r#""mk2_mode": "off", "mk2_grace_ms": 20"#))), ra_digest(&base), "off with keys: nothing written");
    let mut own = 0; let p = cut(passes(&with(r#""mk2_mode": "log""#)), &mut own); let d: Vec<_> = base.iter().zip(&p).flat_map(|(x, y)| x.1.iter().zip(&y.1)).filter(|(a, b)| a != b).take(3).collect(); assert!(own >= 2 && d.is_empty() && ra_digest(&p) == ra_digest(&base), "{own} {d:#?}"); eprintln!("dip115 golden: {n0} lines, sha256 {d0}, {own} own");
}

fn buy(s: u64) -> ExecInfo { ExecInfo { index: s, fee: 5_000, ok: true, trades: vec![TradeEvent { mint: w(0x41), user: w(4), buy: true, sol: S, tok: 1_000, vsol: 32 * S, vtok: (sl::KC / 32e9) as u64, fbps: 95, cbps: 30 }], creates: vec![], mayhem: false } }
fn wait(what: &str, mut f: impl FnMut() -> bool) { let t = Instant::now(); while !f() { assert!(t.elapsed() < Duration::from_secs(10), "{what}: not within 10 s"); std::thread::sleep(Duration::from_millis(3)); } }
fn threads(name: &str) -> usize { std::fs::read_dir("/proc/self/task").unwrap().filter_map(|t| t.ok()).filter(|t| std::fs::read_to_string(t.path().join("comm")).is_ok_and(|c| c.trim() == name)).count() }
/// its own queue: a failed tx is not told, a full queue costs this arm a count and nobody waits; off: nothing is built
#[test]
fn dip115_mk2_its_queue() {
    let _acct = ACCT_TESTS.lock().unwrap_or_else(|e| e.into_inner()); let (mut p, _rx) = engine(&[]); let a = |p: &mut PsLive, j: &str| { let k = p.mk2.k.clone(); p.mk2_apply(ctl_parse(j.as_bytes(), &k), "t"); };
    p.mk2_exec(699, &buy(1)); a(&mut p, r#"{"mk2_mode": "log"}"#); p.mk2_exec(700, &buy(1)); let mut bad = buy(2); bad.ok = false; p.mk2_exec(700, &bad); let q = p.mk2.parked.take().unwrap().1; assert_eq!(q.try_iter().filter(|m| matches!(m, MIn::Tx(x) if x.slot == 700 && x.tr.len() == 1)).count(), 1);
    let n = super::super::ps100_sl1::Q_TAP as u64; let t = Instant::now(); for i in 0..n + 100 { p.mk2_exec(800 + i, &buy(1)); } assert_eq!(p.mk2.sh.tap_drop.load(Ordering::Relaxed), 100); assert!(t.elapsed() < Duration::from_secs(5)); assert!(p.sl1.tap.is_none() && p.sl2.tap.is_none());
    a(&mut p, r#"{"mk2_mode": "off"}"#); p.mk2_exec(702, &buy(1)); assert_eq!(q.try_iter().filter(|m| matches!(m, MIn::Tx(x) if x.slot == 702)).count(), 0);
}
/// on the real threads: on and off again beside SELLER and SELLER2, its own thread each time; a panic ends it alone; the run's end
#[test]
fn dip115_mk2_its_thread() {
    let _acct = ACCT_TESTS.lock().unwrap_or_else(|e| e.into_inner()); let (mut p, rx) = engine(&[]); p.sl1.no_threads = false; p.mk2.no_threads = false; let base = threads("mk2-core"); let f = files("thr", 600); let kw = keys_of(&f, "a.mk2m", ""); let mut slot = 700u64;
    let a = |p: &mut PsLive, j: &str| { let k = p.mk2.k.clone(); p.mk2_apply(ctl_parse(j.as_bytes(), &k), "t"); }; let s1 = |p: &mut PsLive, m: &str| p.sl1_apply(super::super::ps100_sl1::ctl_parse(format!(r#"{{"sl1": "{m}"}}"#).as_bytes(), &Default::default(), S), "t");
    let mut feed = |p: &mut PsLive, n: u64| { for _ in 0..n { slot += 1; p.sh.slot.store(slot, Ordering::Relaxed); p.sl1_exec(slot, &buy(1)); if p.mk2.tap.is_some() { p.mk2_exec(slot, &buy(1)); } p.sl1_tick(); p.mk2_tick(); std::thread::sleep(Duration::from_millis(4)); } slot };
    for order in [["1", "m", "-1", "-m"], ["m", "1", "-m", "-1"], ["m", "1", "-1", "-m"]] { for x in order {
        match x { "1" => s1(&mut p, "log"), "-1" => s1(&mut p, "off"), "m" => a(&mut p, &kw), _ => a(&mut p, r#"{"mk2_mode": "off"}"#) } let s = feed(&mut p, 12);
        if p.mk2.tap.is_some() { wait("it loads its files", || p.mk2.sh.ready.load(Ordering::Relaxed)); let s = feed(&mut p, 12); wait("it closes its slots", || p.mk2.sh.closed.load(Ordering::Relaxed) + 4 > s); assert!(arbx::feeds::try_taps_on()); } if p.sl1.tap.is_some() { wait("SELLER closes its slots", || p.sl1.sh.closed.load(Ordering::Relaxed) + 4 > s); }
        let on = p.mk2.tap.is_some() as usize; wait("its thread", || threads("mk2-core") == base + on);
    } }
    a(&mut p, &kw); feed(&mut p, 12); wait("ready", || p.mk2.sh.ready.load(Ordering::Relaxed)); let j = p.mk2_finish().unwrap(); assert!(j["ready"] == true && j["mode"] == "log" && j["tx"].as_u64().unwrap() >= 12 && j["dead"] == false && j["keys"]["mk2_mode"] == "log", "{j}"); wait("its thread ends", || threads("mk2-core") == base); recs(&rx);
    // a panic
    a(&mut p, r#"{"mk2_mode": "off"}"#); p.mk2.no_threads = true; a(&mut p, &kw); let (mut k, q) = p.mk2.parked.take().unwrap(); k.panic_at = slot as u32 + 12; let (clock, sh, t) = (p.sh.clone(), p.mk2.sh.clone(), arbx::feeds::try_tap2_rx()); let h = std::thread::Builder::new().name("mk2-core".into()).spawn(move || core_thread(k, q, t, clock)).unwrap(); p.mk2.no_threads = false; p.mk2.h = Some(h); s1(&mut p, "log");
    let mut feed = |p: &mut PsLive, n: u64| { for _ in 0..n { slot += 1; p.sh.slot.store(slot, Ordering::Relaxed); p.sl1_exec(slot, &buy(1)); if p.mk2.tap.is_some() { p.mk2_exec(slot, &buy(1)); } p.sl1_tick(); p.mk2_tick(); std::thread::sleep(Duration::from_millis(5)); } slot }; let s = feed(&mut p, 40); wait("it died", || { p.mk2_tick(); p.mk2.dead }); let r = recs(&rx);
    assert_eq!((r.iter().filter(|r| r["ev"] == "mk2_file" && r["what"] == "arm died" && r["err"] == "asked for by a test").count(), r.iter().filter(|r| r["ev"] == "mk2_file" && r["what"] == "thread died").count()), (1, 1)); assert!(sh.dead.load(Ordering::Relaxed) && p.mk2.tap.is_none() && !p.sl1.dead); wait("SELLER goes on", || p.sl1.sh.closed.load(Ordering::Relaxed) + 4 > s);
    a(&mut p, r#"{"mk2_mode": "off"}"#); a(&mut p, &kw); assert!(p.mk2.tap.is_none(), "off for this run"); assert_eq!(p.mk2_finish().unwrap()["dead"], true); s1(&mut p, "off"); let _ = MS;
}
/// THE END OF SLOT t IS JUDGED BY SLOT t ALONE (the way of dip114's own test of it): the same trades and tries in three orders of arrival, the 156 inputs of every holder at each close by their bits, the picks with
/// their values, sizes and limits, the settled notes: the same. With half of each slot told as the slot's before, nothing of it is
#[test]
fn dip115_mk2_a_slot_is_judged_without_the_next_one() {
    use arbx::seller::{KC, T1};
    let f = files("order", 999_000); let q = two::input_names2(); let t0n = q.iter().position(|n| *n == "t0n").unwrap(); f.put("t.mk2m", &mk2_file(&q, "T", 999_000, 0.5, 0.02, [0.05, 0.03], (t0n, 3))); let key = keys_of(&f, "t.mk2m", "");
    let (a, z, ids) = (GO + 1, GO + 131, 14u8); let who = |i: u8| w(0x20 + i); let coins = [w(0x71), w(0x72), w(0x73)]; let mut x = 88_172_645_463_325_252u64; let mut rnd = move |n: u64| { x ^= x << 13; x ^= x >> 7; x ^= x << 17; x % n };
    let mut v = [30e9f64; 3]; let mut bag = vec![[0f64; 3]; ids as usize]; let mut tape: Vec<(Vec<STx>, Vec<TryTx>)> = Vec::new();
    for s in a..=z {
        let (mut tx, mut tr, mut i) = (Vec::new(), Vec::new(), 0u32);
        for q in 0..3 {
            let born = a + 2 + 3 * q as u32; if s < born { continue; }
            for n in 0..if s == born { 1 } else { rnd(4) } {
                let u = rnd(ids as u64) as usize; let tok = |v: f64| KC / v; let old = v[q]; let big = bag[u][q]; let sell = n > 0 && big > 0.0 && (rnd(3) == 0 || old > 75e9) && old > 33e9;
                if sell { let part = if rnd(2) == 0 { big } else { big / 2.0 }; v[q] = KC / (tok(old) + part); bag[u][q] = big - part; } else { v[q] = old + if s == born { 1e9 } else { 2e8 + rnd(30) as f64 * 1e8 }; bag[u][q] += tok(old) - tok(v[q]); }
                i += 1 + rnd(90) as u32; let t = T1 { mint: coins[q], user: who(u as u8), sol: (v[q] - old).abs() as u64, tok: (tok(old) - tok(v[q])).abs() as u64, vsol: v[q] as u64, vtok: tok(v[q]) as u64, buy: !sell };
                tx.push(STx { slot: s, idx: i, fee: 5_000, cr: if s == born { vec![(coins[q], who(u as u8), false)] } else { vec![] }, tr: vec![(t, Some((w(0x90 + u as u8 * 3 + q as u8), bag[u][q] as u64)))] });
            }
            for _ in 0..rnd(7) { tr.push(TryTx { slot: s as u64, idx: 1_000 + rnd(1_000_000), payer: sl::id8(&who(rnd(ids as u64) as u8)), keys: vec![sl::id8(&coins[q])] }); }
        }
        tape.push((tx, tr));
    }
    enum E { X(STx), Y(TryTx) }
    let go = |order: u8, fault: bool| {
        let mut c = warm(&key); let (mut ins, mut held, mut early) = (Vec::new(), Vec::<E>::new(), 0usize); let first = c.k.closed; assert_eq!(first, a - 2);
        for (n, (tx, tr)) in tape.iter().enumerate() {
            let s = a + n as u32; let mut all: Vec<E> = Vec::new(); let (mut p, mut q) = (tx.iter(), tr.iter()); loop { let (x, y) = (p.next(), q.next()); if x.is_none() && y.is_none() { break; } all.extend(x.map(|x| E::X(x.clone()))); all.extend(y.map(|y| E::Y(y.clone()))); }
            if fault { for e in all.iter_mut().step_by(2) { match e { E::X(x) if x.cr.is_empty() => x.slot -= 1, E::Y(y) => y.slot -= 1, _ => {} } } }
            c.k.try_(&TryTx { slot: s as u64, idx: 0, payer: 1, keys: vec![] }, at(s, 1)); let tell = |c: &mut K, v: Vec<E>, ms: u64| for (i, e) in v.into_iter().enumerate() { match e { E::X(x) => c.k.tx(&x, at(s, ms + i as u64 / 4)), E::Y(y) => c.k.try_(&y, at(s, ms + i as u64 / 4)) } }; let mut late = Vec::new();
            match order {
                0 => late = all,
                1 => { early += all.len(); tell(&mut c, all, 2); }
                _ => { let rest = all.split_off(all.len() / 2); let (mut old, mut new) = (std::mem::replace(&mut held, rest).into_iter(), all.into_iter()); let mut mix = Vec::new(); loop { let (x, y) = (new.next(), old.next()); if x.is_none() && y.is_none() { break; } early += x.is_some() as usize; mix.extend(x); mix.extend(y); } tell(&mut c, mix, 2); }
            }
            c.k.tick(at(s, 60), s as u64); assert_eq!(c.k.closed, s - 1, "slot {} is closed while slot {s} runs", s - 1);
            { let st = c.k.s.as_ref().unwrap(); for (n, x) in c.k.named.iter().zip(st.core.keep_x.as_ref().unwrap()) { let mut row = [0f32; two::NF2]; st.two.row(&st.core, n, x, &mut row); ins.push((s - 1, n.mint[0], n.rank, n.holder, n.broken, row.map(f32::to_bits))); } }
            c.k.sh.launch.answer(|_| None); tell(&mut c, late, 61);
        }
        c.pump(); let bare = |ev: &str| -> Vec<String> { c.of(ev).into_iter().map(|r| { let mut r = r.clone(); for k in ["t", "clock"] { r.as_object_mut().unwrap().remove(k); } r.to_string() }).collect() }; (ins, bare("mk2_pick"), bare("mk2_buy"), early)
    };
    let (clean, before, mixed) = (go(0, false), go(1, false), go(2, false)); eprintln!("TEST holders {} | picks {} | settled {} | of the next slot before a close: {} / {} / {}", clean.0.len(), clean.1.len(), clean.2.len(), clean.3, before.3, mixed.3);
    assert!(clean.0.len() > 800 && clean.1.len() > 60 && !clean.2.is_empty() && clean.3 == 0 && before.3 > 600 && mixed.3 > 300);
    for (n, o) in [("all of t + 1 first", &before), ("mixed", &mixed)] {
        for (x, y) in clean.0.iter().zip(&o.0) { assert!(x == y, "{n}: slot {} coin {:x} rank {}: {:?}", x.0, x.1, x.2, (0..two::NF2).filter(|i| x.5[*i] != y.5[*i]).map(|i| (q[i], f32::from_bits(x.5[i]), f32::from_bits(y.5[i]))).collect::<Vec<_>>()); } assert_eq!(clean.0.len(), o.0.len());
        assert_eq!(clean.1, o.1, "{n}: the picks"); assert_eq!(clean.2, o.2, "{n}: the settled ones");
    }
    let bad = go(1, true); assert!(clean.0 != bad.0 && clean.1 != bad.1 && clean.2 != bad.2, "the fault made on purpose is not seen");
}
