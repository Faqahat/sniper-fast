// =====================================================================================================================
// dip111 engine tests: THE SELLER2 ARM "sl2", scoring and logging (ps111_sl2.rs; its pure core's own tests: src/seller2*.rs; the tapes: src/bin/sl2_replay.rs)
//  * the keys, the defaults, refusals, misspelled keys, a half-written file
//  * the files: sha256, age, other inputs: refused aloud, the old one stays; a swap between two slots; a model and a table as a pair
//  * the kernel without a thread: the slot clock, SELLER always first, late tries, holes, warming up, the records and what stands in them, the saved records
//  * THE GOLDEN: absent / off = the engine without the key; log = the same once its own records are cut, with SELLER off and with SELLER on log
//  * the threads: every order of switching the two arms; SELLER never waits for SELLER2; a full queue; a panic in SELLER2 ends SELLER2 alone
// =====================================================================================================================
use super::super::dip26_tests::golden_pass;
use super::super::dip65_tests::{ctl_file, cut_key, norm_wall, ra_digest, ra_flags, CTL_R124ISH};
use super::*;
use arbx::dip::TradeEvent;
use arbx::feeds::ExecInfo;
use arbx::seller::two::model::{pack, sha_hex};
use arbx::seller::two::load::{GW_FALSE, GW_TRUE};
use arbx::seller::T1;
use arbx::seller_both::{self as sb, Both};

type POut = pslive::Out;
pub const USER: Pk = [0x5Au8; 32];
pub const S: u64 = 1_000_000_000;
pub const MS: u64 = 1_000_000;
pub const T0: u64 = 1_798_100_000 * S;
pub const SMALL: &str = include_str!("../../sl2_tables/small.json");
pub const V3: &str = include_str!("../../sl2_tables/v3.json");
pub const V1: &str = include_str!("../../sl2_tables/v1.json");
pub fn w(k: u8) -> Pk { [k; 32] }
pub fn parse(j: &str) -> std::result::Result<Ctl2, String> { ctl_parse(j.as_bytes(), &Keys2::default(), S) }
pub fn recs(rx: &crossbeam_channel::Receiver<POut>) -> Vec<serde_json::Value> { rx.try_iter().filter_map(|o| o.rec()).collect() }
pub fn at(slot: u32, ms: u64) -> u64 { T0 + slot as u64 % 1_000_000 * 216 * MS + ms * MS }

// ---- small files: a model of one input (the coin's age): the chance 0.5, the money `lo` up to `cut` slots old, `hi` over it
pub fn model_bytes(name: &str, cut: f32, lo: f32, hi: f32, outs: [&str; 2], input: &str) -> Vec<u8> { model_of(name, cut, &[(outs[0], true, 0.0, 0.0), (outs[1], false, lo, hi)], input) }
/// any number of outputs, each one tree: (name, a chance?, its value up to `cut` slots old, over it)
pub fn model_of(name: &str, cut: f32, outs: &[(&str, bool, f32, f32)], input: &str) -> Vec<u8> {
    let e: Vec<u8> = [cut, 1e9].iter().flat_map(|x: &f32| x.to_le_bytes()).collect();
    let mut m = (outs.len() as i32).to_le_bytes().to_vec();
    for (_, lg, l, r) in outs {
        for x in [*lg as i32, 1, 3] { m.extend(x.to_le_bytes()); }
        m.extend(0f32.to_le_bytes());
        for a in [[0i16, -1, -1], [1, 0, 0], [2, 0, 0]] { for x in a { m.extend(x.to_le_bytes()); } }
        m.extend([0u8, 0, 0]);
        for x in [0f32, *l, *r] { m.extend(x.to_le_bytes()); }
    }
    pack(&e, &m, &[input.to_string()], &outs.iter().map(|o| o.0.to_string()).collect::<Vec<_>>(), serde_json::json!({"name": name, "slot": 1_000_000})).unwrap()
}
/// the study's twelve outputs: every chance 0.5; the money of (limit, size) over 20 slots old: `v`, 0 up to then
pub fn model12(name: &str, v: [f32; 8]) -> Vec<u8> {
    let n: Vec<String> = [5, 8, 10, 15].iter().map(|l| format!("chance_limit{l}")).chain([5, 8, 10, 15].iter().flat_map(|l| ["0.49", "1"].map(|z| format!("cautious_limit{l}_size{z}")))).collect();
    model_of(name, 20.5, &n.iter().enumerate().map(|(i, n)| if i < 4 { (n.as_str(), true, 0.0, 0.0) } else { (n.as_str(), false, 0.0, v[i - 4]) }).collect::<Vec<_>>(), "age")
}
pub struct Files { pub d: std::path::PathBuf }
impl Files {
    pub fn new(tag: &str) -> Files { let d = std::env::temp_dir().join(format!("sl2_{tag}_{}", std::process::id())); let _ = std::fs::remove_dir_all(&d); std::fs::create_dir_all(&d).unwrap(); Files { d } }
    pub fn p(&self, n: &str) -> String { self.d.join(n).display().to_string() }
    /// writes it -> (path, sha256)
    pub fn put(&self, n: &str, b: &[u8]) -> (String, String) { std::fs::write(self.p(n), b).unwrap(); (self.p(n), sha_hex(b)) }
    pub fn sha(&self, n: &str) -> (String, String) { (self.p(n), sha_hex(&std::fs::read(self.p(n)).unwrap())) }
    /// both start files, up to `slot`
    pub fn start(&self, slot: u32) {
        let mut wl = Wallets::new(1 << 10);
        for i in 1..50u64 { let g = wl.id(i * 7_919); let mut a = [0f32; sl::WSN]; a[0] = i as f32; *wl.mt(g) = sl::Ws::from_arr(&a); }
        seller_pre::save(&self.p("y.sl1s"), &wl, slot, 0, serde_json::json!({})).unwrap();
        let mut t = Wts::default(); t.put(77, two::Wt { tn: 3.0, tv1: 0.5, tv10: 0.25, slot });
        two::pre::save(&self.p("t.sl2s"), &t, slot, 0, serde_json::json!({})).unwrap();
    }
}
impl Drop for Files { fn drop(&mut self) { let _ = std::fs::remove_dir_all(&self.d); } }
/// the control keys that name these files; `more`: further keys
pub fn keys_of(f: &Files, model: &str, table: &str, more: &str) -> String {
    let q = |k: &str, n: &str| { let (p, s) = f.sha(n); format!(r#""{k}": "{p}", "{k}_sha256": "{s}""#) };
    format!(r#"{{"sl2": "log", {}, {}, {}, {}{}}}"#, q("sl2_model", model), q("sl2_table", table), q("sl2_state", "t.sl2s"), q("sl2_state_y", "y.sl1s"), if more.is_empty() { String::new() } else { format!(", {more}") })
}
pub fn files(tag: &str) -> Files {
    let f = Files::new(tag);
    f.put("a.sl2m", &model_bytes("A", 20.5, 0.0, 0.05, ["p_c", "c49"], "age"));
    f.put("small.json", SMALL.as_bytes());
    f.start(999_000);
    f
}

/// a coin born in `born`: the holder H buys 8 SOL three slots later and sells it all in `sale`, a 5 SOL buy behind it
pub const H: Pk = [0x11; 32];
pub struct Coin { pub m: Pk, pub born: u32, pub sale: u32, v: f64, bag: f64 }
impl Coin {
    pub fn new(m: Pk, born: u32, sale: u32) -> Coin { Coin { m, born, sale, v: 30e9, bag: 0.0 } }
    fn t(&mut self, user: Pk, dv: f64) -> T1 { let a = sl::KC / self.v; self.v += dv; let b = sl::KC / self.v; T1 { mint: self.m, user, sol: dv.abs() as u64, tok: (a - b).abs() as u64, vsol: self.v as u64, vtok: b as u64, buy: dv > 0.0 } }
    /// its txs of slot s
    pub fn slot(&mut self, s: u32) -> Vec<STx> {
        let one = |i: u32, cr: Vec<(Pk, Pk, bool)>, tr: Vec<(T1, Option<(Pk, u64)>)>| STx { slot: s, idx: i, fee: 5_000, cr, tr };
        let (b, m) = (self.born, self.m);
        if s == b { let t = self.t(w(0xC0), 1e9); return vec![one(5, vec![(m, w(0xC0), false)], vec![(t, None)])]; }
        if s == b + 1 { return vec![one(6, vec![], vec![(self.t(w(0xC2), 4e9), None)]), one(9, vec![], vec![(self.t(w(0xC3), 3e9), None)])]; }
        if s == b + 3 { let t = self.t(H, 8e9); self.bag = t.tok as f64; return vec![one(4, vec![], vec![(t, Some((w(0xAA), t.tok)))])]; }
        if s == self.sale { let d = sl::KC / (sl::KC / self.v + self.bag) - self.v; let a = self.t(H, d); let z = self.t(w(0xC5), 5e9); return vec![one(30, vec![], vec![(a, Some((w(0xAA), 0)))]), one(90, vec![], vec![(z, None)])]; }
        // (a coin nobody trades falls out of the core's list)
        if s > b + 4 && (s - b) % 4 == 0 { return vec![one(3, vec![], vec![(self.t(w(0xC6), 1e7), None)])]; }
        vec![]
    }
}
pub struct K { pub k: Box<Ker2>, rx: crossbeam_channel::Receiver<POut>, pub r: Vec<serde_json::Value>, pub l: Vec<String> }
impl K {
    pub fn new(keys: &str) -> K {
        let (tx, rx) = crossbeam_channel::unbounded();
        let c = parse(keys).unwrap(); assert!(c.errs.is_empty(), "{:?}", c.errs);
        let mut k = Box::new(Ker2::new(c.k, USER, tx, Arc::new(Sh2::default()))); k.inline = true;
        K { k, rx, r: Vec::new(), l: Vec::new() }
    }
    pub fn pump(&mut self) { for o in self.rx.try_iter() { match o { POut::Rec(v) => self.r.push(v), POut::Line(l) => self.l.push(l) } } }
    pub fn of(&self, ev: &str) -> Vec<&serde_json::Value> { self.r.iter().filter(|r| r["ev"] == ev).collect() }
    pub fn n(&self, ev: &str) -> usize { self.of(ev).len() }
    pub fn set(&mut self, keys: &str) { let c = parse(keys).unwrap(); assert!(c.errs.is_empty(), "{:?}", c.errs); self.k.set(c.k); }
    /// slots a..=b with these coins, each slot closed in time
    pub fn play(&mut self, coins: &mut [Coin], a: u32, b: u32) { for s in a..=b { self.k.try_(&TryTx { slot: s as u64, idx: 0, payer: 1, keys: vec![] }, at(s, 1)); for (i, x) in coins.iter_mut().flat_map(|c| c.slot(s)).enumerate() { self.k.tx(&x, at(s, 5 + i as u64)); } self.k.tick(at(s, 60), s as u64, None); } self.pump(); }
}

#[test]
fn dip111_sl2_keys() {
    let c = parse(r#"{"size_rearm": 0.3, "sl": 1, "sl1": "log"}"#).unwrap();
    assert!(!c.any && c.mode == Kv::Absent && c.errs.is_empty() && c.k == Keys2::default());
    let d = Keys2::default();
    assert_eq!(d.state().iter().map(|x| x.0).collect::<Vec<_>>(), KEYS.into_iter().chain(LKEYS2).collect::<Vec<_>>(), "every key has its value in the state");
    assert_eq!((d.by_score, d.log_mb, d.own_save, d.l.dl, d.l.give_way, d.l.k, d.l.max_tries, d.l.bl_live), (false, 120.0, true, 0, GW_TRUE, 8, 20, true), "late tries are off, giving way is on");
    assert_eq!((d.size_max, d.own, d.bar, d.size, d.log_bar, d.log_share, d.age_h, d.grace_ms, d.grace2_ms), (0.49, OwnM::Leave, None, None, 0.010, 0.0625, 24.0, 10, 25));
    let h = "Ab".repeat(32);
    let full = format!(r#"{{"sl2": "log", "sl2_model": " /a ", "sl2_model_sha256": "{h}", "sl2_table": "/b", "sl2_table_sha256": "{h}", "sl2_state": "/c", "sl2_state_sha256": "{h}", "sl2_state_y": "seller", "sl2_state_y_sha256": "{h}", "sl2_max_age_h": 12, "sl2_model_age_h": 48,
        "sl2_save": "/e", "sl2_save_min": 5, "sl2_grace_ms": 0, "sl2_grace2_ms": 9, "sl2_ours": ["{}"], "sl2_bar": 0.03, "sl2_limit": 0.07, "sl2_share": 0.5, "sl2_size": 0.2, "sl2_size_max": 0.3, "sl2_own": "take", "sl2_place": 12, "sl2_log_bar": 0.02, "sl2_log_share": 0.5,
        "sl2_order": "score", "sl2_log_mb": 5, "sl2_state_from": "files", "sl2_k": 13, "sl2_max_tries": 26, "sl2_start_ms": 150, "sl2_gap_ms": 9, "sl2_deadline_slots": 1, "sl2_quiet": 3, "sl2_hold": 20, "sl2_max_fills": "off", "sl2_fee_cap": 2.5, "sl2_loss_cap": 1.5, "sl2_loss_from": "peak",
        "sl2_cu_price": 100, "sl2_ra_look": "try", "sl2_yield": "own", "sl2_inflight": "wait", "sl2_give_way": false, "sl2_plan_cell": "sl1", "sl2_blocklist": "log"}}"#, b58(&w(7)));
    let c = parse(&full).unwrap();
    assert!(c.errs.is_empty() && c.mode == Kv::Val(M3::Log), "{:?}", c.errs);
    assert!(c.k.state().iter().zip(d.state()).all(|(a, b)| a.1 != b.1), "every key took its value: {:?}", c.k.state());
    assert_eq!((c.k.model.path.as_deref(), c.k.model.sha.clone()), (Some("/a"), Some("ab".repeat(32))));
    // refused: the value in force stays, the rest is taken; a misspelled key is refused aloud; back to the table's number by the word
    let cur = c.k.clone();
    for (j, key) in [(r#""sl2": "on""#, "sl2"), (r#""sl2_size": 1.5"#, "sl2_size"), (r#""sl2_size": "all""#, "sl2_size"), (r#""sl2_size_max": 2"#, "sl2_size_max"), (r#""sl2_bar": -1"#, "sl2_bar"), (r#""sl2_limit": 0"#, "sl2_limit"), (r#""sl2_share": 1"#, "sl2_share"), (r#""sl2_own": "yes""#, "sl2_own"),
        (r#""sl2_model_sha256": "12""#, "sl2_model_sha256"), (r#""sl2_table": 3"#, "sl2_table"), (r#""sl2_ours": ["x"]"#, "sl2_ours"), (r#""sl2_log_share": 2"#, "sl2_log_share"), (r#""sl2_order": "ours""#, "sl2_order"), (r#""sl2_deadline_slots": 2"#, "sl2_deadline_slots"), (r#""sl2_give_way": 14"#, "sl2_give_way"), (r#""sl2_give_way": "8""#, "sl2_give_way"), (r#""sl2_max_tries": 49"#, "sl2_max_tries"), (r#""sl2_fee_cap": 11"#, "sl2_fee_cap"), (r#""sl2_loss_cap": "OFF""#, "sl2_loss_cap"), (r#""sl2_give_way": "yes""#, "sl2_give_way"), (r#""sl2_plan_cell": "t2""#, "sl2_plan_cell"),
        (r#""sl2_max_fills": 0"#, "sl2_max_fills"), (r#""sl2-size": 0.1"#, "sl2-size"), (r#""sl2_sise": 0.1"#, "sl2_sise")] {
        let c = ctl_parse(format!("{{{j}, \"sl2_place\": 7}}").as_bytes(), &cur, S).unwrap();
        assert!(c.any && c.errs.len() == 1 && c.errs[0].0 == key && c.k.place == 7, "{j}: {:?}", c.errs);
        if KEYS.contains(&key) || LKEYS2.contains(&key) { let v = |k: &Keys2| k.state().into_iter().find(|x| x.0 == key).unwrap().1; assert_eq!(v(&c.k), v(&cur), "{key} keeps the value in force"); }
    }
    let c = ctl_parse(br#"{"sl2_size": "table", "sl2_bar": "table"}"#, &cur, S).unwrap(); assert!(c.errs.is_empty() && c.k.size.is_none() && c.k.bar.is_none());
    for b in ["[]", "{", "", r#"{"sl2": "log", "sl2_si"#] { assert!(parse(b).is_err(), "a half-written file is no control file: {b}"); }
    // NO DEFAULTS FOR MONEY: what the file does not say itself, or said wrongly, is unset
    assert_eq!(parse(r#"{"sl2": "live", "sl2_size": "table", "sl2_loss_cap": "off", "sl2_fee_cap": 99}"#).unwrap().unset, vec!["sl2_fee_cap"]); assert_eq!(parse(r#"{"sl2": "live"}"#).unwrap().unset, MONEY2.to_vec());
    // the run's per-buy cap is under the default bound: the bound follows it
    assert_eq!(ctl_parse(b"{}", &d, 100_000_000).unwrap().k.size_max, 0.1);
}

/// refused aloud, once for each reason, and what runs goes on; right files are taken between two slots
#[test]
fn dip111_sl2_files() {
    let f = files("files");
    f.put("b.sl2m", &model_bytes("B", 20.5, 0.0, 0.08, ["p_c", "c49"], "age"));
    f.put("other_outs.sl2m", &model_bytes("O", 20.5, 0.0, 0.08, ["p_c", "c100"], "age"));
    f.put("other_in.sl2m", &model_bytes("X", 20.5, 0.0, 0.08, ["p_c", "c49"], "agee"));
    f.put("t100.json", SMALL.replace("\"c49\"", "\"c100\"").as_bytes());
    f.put("bad.json", b"{\"v\": 1}");
    // ---- nothing said: every file is asked for by name, nothing is scored
    let mut c = K::new(r#"{"sl2": "log"}"#);
    c.play(&mut [], 1_000_000, 1_000_003);
    assert!(!c.k.ready() && c.of("sl2_file").iter().map(|r| (r["what"].as_str().unwrap(), r["err"].as_str().unwrap())).collect::<Vec<_>>() == vec![("state", "no \"sl2_state\""), ("model", "no \"sl2_model\""), ("table", "no \"sl2_table\"")], "{:?}", c.r);
    assert!(c.l.iter().all(|l| l.contains("nothing is scored until it is there")));
    // ---- a path without its sha256; another content; too old; from the future; the traders' file missing
    let no = |keys: String, what: &str, why: &str| {
        let mut c = K::new(&keys); c.play(&mut [], 1_000_000, 1_000_002);
        let bad: Vec<_> = c.of("sl2_file").into_iter().filter(|r| r["ok"] == false).collect();
        assert!(bad.len() == 1 && bad[0]["what"] == what && bad[0]["err"].as_str().unwrap().contains(why) && !c.k.ready(), "{what} {why}: {bad:?}");
    };
    let k = keys_of(&f, "a.sl2m", "small.json", "");
    let sha = |n: &str| f.sha(n).1;
    no(k.replace(&format!(r#", "sl2_model_sha256": "{}""#, sha("a.sl2m")), ""), "model", "no \"sl2_model_sha256\"");
    no(k.replace(&sha("a.sl2m"), &"0".repeat(64)), "model", "the control file says 000000000000");
    no(k.replace(&sha("small.json"), &"0".repeat(64)), "table", "the control file says 000000000000");
    no(k.replace(&sha("t.sl2s"), &"0".repeat(64)), "state", "the control file says 000000000000");
    no(k.replace(&sha("y.sl1s"), &"0".repeat(64)), "state_y", "the control file says 000000000000");
    no(keys_of(&f, "other_in.sl2m", "small.json", ""), "model", "is none of this engine's");
    no(keys_of(&f, "a.sl2m", "bad.json", ""), "table", "");
    f.start(500_000); no(keys_of(&f, "a.sl2m", "small.json", ""), "state", "30.0 h old (sl2_max_age_h 24)");
    f.start(1_000_500); no(keys_of(&f, "a.sl2m", "small.json", ""), "state", "ahead of the chain's");
    f.start(999_000);
    // a model's age is asked for only by its own key
    let mut c = K::new(&keys_of(&f, "a.sl2m", "small.json", r#""sl2_model_age_h": 0.5"#)); c.play(&mut [], 1_000_000, 1_000_002); assert!(c.k.ready());
    let mut c = K::new(&keys_of(&f, "a.sl2m", "small.json", r#""sl2_model_age_h": 0.5"#)); c.play(&mut [], 1_010_000, 1_010_002); assert!(!c.k.ready() && c.of("sl2_file").iter().any(|r| r["what"] == "model" && r["err"].as_str().unwrap().contains("sl2_model_age_h 0.5")), "{:?}", c.of("sl2_file"));

    // ---- all right: loaded with what it says about itself
    let mut c = K::new(&keys_of(&f, "a.sl2m", "small.json", ""));
    let mut coins = [Coin::new(w(0x71), 1_000_002, 0)];
    c.play(&mut coins, 1_000_000, 1_000_030);
    let r = c.of("sl2_file");
    assert!(c.k.ready() && r.iter().all(|r| r["ok"] == true) && r.len() == 3 && r[0]["what"] == "start" && r[0]["wallets"] == 49 && r[0]["triers"] == 1 && r[0]["slot"] == 999_000 && r[1]["sha256"] == sha("a.sl2m"), "{r:?}");
    // (older than 20 slots: 0.05 - the costs; one offer a slot, by model A)
    let p = c.of("sl2_pick"); assert!(!p.is_empty() && p.iter().all(|p| p["model"].as_str() == Some(&sha("a.sl2m")[..8]) && (p["score"].as_f64().unwrap() - (0.05 - 0.0023 - 8.148e-5 / 0.5)).abs() < 1e-6), "{:?}", p[0]);
    // ---- one that is refused leaves the old one; the next look (30 s) says nothing new
    let n = c.n("sl2_pick");
    c.set(&keys_of(&f, "b.sl2m", "small.json", "").replace(&sha("b.sl2m"), &"1".repeat(64)));
    c.play(&mut coins, 1_000_031, 1_000_200);
    assert!(c.n("sl2_pick") > n && c.of("sl2_pick").last().unwrap()["model"].as_str() == Some(&sha("a.sl2m")[..8]));
    assert_eq!(c.l.iter().filter(|l| l.contains("model NOT loaded") && l.contains("the old one stays")).count(), 1);
    // ---- the right one: in force from the slot it says on, nothing in between
    let mut coins = [Coin::new(w(0x72), 1_000_202, 0)];
    c.play(&mut coins, 1_000_201, 1_000_240);
    let n = c.r.len();
    c.set(&keys_of(&f, "b.sl2m", "small.json", ""));
    c.play(&mut coins, 1_000_241, 1_000_250);
    let from: u32 = c.l.iter().find(|l| l.contains("SL2 model") && l.contains("-> B")).unwrap().split("the end of slot ").nth(1).unwrap().split(' ').next().unwrap().parse().unwrap();
    let mut seen = [0, 0];
    for p in c.r[n..].iter().filter(|r| r["ev"] == "sl2_pick") { let b = p["slot"].as_u64().unwrap() as u32 >= from + 2; seen[b as usize] += 1; assert_eq!(p["model"].as_str(), Some(&sha(if b { "b.sl2m" } else { "a.sl2m" })[..8]), "slot {} (from {from})", p["slot"]); }
    assert!(seen[0] >= 1 && seen[1] >= 5 && c.k.n.swaps == 1, "{seen:?}");
    // ---- a table that asks for outputs the model has not: refused; with a model that has them: both in one
    c.set(&keys_of(&f, "b.sl2m", "t100.json", "")); c.play(&mut coins, 1_000_251, 1_000_255);
    assert!(c.l.iter().any(|l| l.contains("table NOT loaded (the model B has no output \"c100\"") && l.contains("the old one stays")) && c.k.t.as_ref().unwrap().0.outs[1] == "c49");
    c.set(&keys_of(&f, "other_outs.sl2m", "small.json", "")); c.play(&mut coins, 1_000_256, 1_000_260);
    assert!(c.k.m.as_ref().unwrap().0.name == "B" && c.l.iter().any(|l| l.contains("model NOT loaded (the model O has no output \"c49\"")));
    c.set(&keys_of(&f, "other_outs.sl2m", "t100.json", "")); c.play(&mut coins, 1_000_261, 1_000_265);
    assert!(c.k.m.as_ref().unwrap().0.name == "O" && c.k.t.as_ref().unwrap().0.outs[1] == "c100" && c.k.ready() && c.of("sl2_pick").last().unwrap()["slot"] == 1_000_266);
    // ---- back to the files in force after others were refused: said, one line for each that was asked for (the switch script waits for it), nothing left standing as an error
    let back = |c: &K, what: &str| c.l.iter().filter(|l| l.contains(&format!("SL2 {what} ")) && l.contains("in force again")).count();
    let r0 = c.k.n.swaps;
    assert_eq!((back(&c, "table"), back(&c, "model")), (1, 0), "(the table small, asked for again after t100 did not fit B)");
    c.set(&keys_of(&f, "other_outs.sl2m", "small.json", "")); c.play(&mut coins, 1_000_266, 1_000_270); assert_eq!((back(&c, "table"), back(&c, "model"), c.k.json()["err"]["table"].is_string()), (1, 0, true));
    c.set(&keys_of(&f, "other_outs.sl2m", "t100.json", "")); c.play(&mut coins, 1_000_271, 1_000_275); assert_eq!((back(&c, "table"), back(&c, "model"), c.k.json()["err"].as_object().unwrap().len()), (2, 0, 0), "{:?}", c.l);
    // (a pair of which one is refused: neither is taken; both are said when the old pair is asked for again)
    let bad = keys_of(&f, "b.sl2m", "small.json", "").replace(&sha("small.json"), &"2".repeat(64));
    c.set(&bad); c.play(&mut coins, 1_000_276, 1_000_280); c.set(&keys_of(&f, "other_outs.sl2m", "t100.json", "")); c.play(&mut coins, 1_000_281, 1_000_285);
    assert_eq!((back(&c, "table"), back(&c, "model"), c.k.n.swaps, c.k.json()["err"].as_object().unwrap().len()), (3, 1, r0, 0), "{:?}", c.l);
    assert_eq!(c.r.iter().filter(|r| r["ev"] == "sl2_file" && r["ok"] == true && r["again"] == true).count(), 4);
    // ---- other start files count at the next start only
    f.start(999_500); c.set(&keys_of(&f, "other_outs.sl2m", "t100.json", "")); c.play(&mut coins, 1_000_286, 1_000_287);
    assert!(c.k.s.as_ref().unwrap().slot == (999_000, 999_000) && c.l.last().unwrap().contains("they count from the next start"), "{:?}", c.l.last());
}

/// when a slot is closed (as SELLER's), holes, warming up; the tries told late: counted by slot and by how late, and by whether their coin is young
#[test]
fn dip111_sl2_clock_and_late_tries() {
    let f = files("clock");
    let mut c = K::new(&keys_of(&f, "a.sl2m", "small.json", ""));
    let m = w(0x51);
    let b = |s: u32, i: u32| STx { slot: s, idx: i, fee: 5_000, cr: vec![], tr: vec![(T1 { mint: m, user: w(2), sol: S, tok: 1, vsol: 31 * S, vtok: (sl::KC / 31e9) as u64, buy: true }, None)] };
    let q = 1_000_000u32;
    c.k.tx(&STx { cr: vec![(m, w(2), false)], ..b(q, 5) }, at(q, 60)); c.k.tick(at(q, 90), q as u64, None); assert_eq!(c.k.closed, q - 1);
    c.k.tx(&b(q + 1, 1), at(q + 1, 40)); c.k.tick(at(q + 1, 49), q as u64 + 1, None); assert_eq!(c.k.closed, q - 1);
    c.k.tick(at(q + 1, 50), q as u64 + 1, None); assert_eq!(c.k.closed, q, "10 ms after the first trade of the next slot");
    let t = |s: u32, i: u64, p: u64, k: Vec<u64>| TryTx { slot: s as u64, idx: i, payer: p, keys: k };
    c.k.try_(&t(q + 2, 7, 1, vec![1]), at(q + 2, 30));
    c.k.tick(at(q + 2, 54), q as u64 + 2, None); assert_eq!(c.k.closed, q);
    c.k.tick(at(q + 2, 55), q as u64 + 2, None); assert_eq!(c.k.closed, q + 1);
    c.k.tick(at(q + 4, 10), q as u64 + 4, None); assert_eq!((c.k.closed, c.k.n.forced, c.k.n.closed_late), (q + 2, 1, 1), "our clock closes it at the latest");
    // SELLER beside it: never past the slot SELLER has closed
    let (tx, _rx) = crossbeam_channel::unbounded();
    let sel = Ker::new(super::super::ps100_sl1::Keys::default(), USER, tx, Default::default());
    c.k.tx(&b(q + 8, 1), at(q + 8, 40)); c.k.tick(at(q + 8, 200), q as u64 + 8, Some(&Side { closed: sel.closed(), ..Default::default() })); assert_eq!((sel.closed(), c.k.closed), (0, q + 2), "SELLER has not closed them");
    c.k.tick(at(q + 8, 200), q as u64 + 8, None); assert_eq!(c.k.closed, q + 7);
    // warming up counts from the start files; a hole starts it again
    let warm = |c: &K| c.k.sh.warm.load(Ordering::Relaxed) as u32;
    assert!(warm(&c) >= q + WARM && warm(&c) <= q + 2 + WARM, "{}", warm(&c));
    c.k.tx(&b(q + 34, 1), at(q + 34, 40)); assert_eq!((c.k.n.holes, warm(&c)), (1, q + 34 + WARM));
    c.k.sh.tap_drop.store(3, Ordering::Relaxed); c.k.tx(&b(q + 35, 1), at(q + 35, 40)); assert_eq!(c.k.n.holes, 2);
    c.k.tx(&b(q + 5_000, 1), at(q + 35, 50)); assert_eq!(c.k.n.bad_slot, 1, "a slot far ahead of our clock is no slot");

    // ---- the tries: told once; in time or late; of a young coin or of another
    let mut c = K::new(&keys_of(&f, "a.sl2m", "small.json", ""));
    let (m2, m3) = (w(0x62), w(0x63));
    c.k.tick(at(q, 0), q as u64 - 1, None); assert!(c.k.ready(), "the start files are there before the coins are born");
    c.k.tx(&STx { slot: q, idx: 1, fee: 1, cr: [m, m2, m3].iter().map(|m| (*m, w(2), false)).collect(), tr: b(q, 1).tr }, at(q, 1)); c.k.tick(at(q, 2), q as u64, None);
    let h = |k: &Pk| sl::id8(k);
    c.play(&mut [], q + 1, q + 1);
    for (i, k) in [vec![10, h(&m), 99, h(&m)], vec![10, h(&m), h(&m2)], vec![11, h(&m), h(&m2), h(&m3)], vec![11, 98]].into_iter().enumerate() { for _ in 0..2 { c.k.try_(&t(q + 1, 1 + i as u64, 10, k.clone()), at(q + 1, 90)); } }
    c.k.try_(&t(q + 1, 9, h(&USER), vec![h(&USER), h(&m)]), at(q + 1, 90)); // ours: counted here, never for the inputs
    let n = &c.k.n; assert_eq!((n.tries, n.tries_twice, n.tries_many, n.tries_other), (3, 4, 1, 2)); // (other: the clock's empty one too)
    assert_eq!((n.in_time, n.late), ([3 + 1, 1 + 1], [0, 0]), "3 coins named: young, but it counts nowhere");
    c.play(&mut [], q + 2, q + 2); // q + 1 is judged at 60 ms of q + 2 (the test's clock)
    assert_eq!(c.k.s.as_ref().unwrap().two.n.tries, 3);
    let judged = c.k.t_closed[(q + 1) as usize % 64]; assert_eq!(judged.0, q + 1);
    for (i, ms) in [(20u64, 4u64), (21, 30), (22, 180), (23, 9_000)] { c.k.try_(&t(q + 1, i, 12, vec![12, h(&m)]), judged.1 + ms * MS); }
    c.k.try_(&t(q + 1, 24, 12, vec![12, 98]), judged.1 + 60 * MS);
    assert_eq!((c.k.n.late, c.k.n.late_ms), ([4, 1], [[1, 0, 1, 0, 1, 0, 1], [0, 0, 0, 1, 0, 0, 0]]));
    // by slot, a block of 256 at a time
    c.play(&mut [], q + 3, q + 280);
    let n = &c.k.s.as_ref().unwrap().two.n; assert_eq!((n.tries, n.late, n.too_late), (7, 4, 0), "a late one still counts for the next slots");
    let b = c.of("sl2_tries"); assert_eq!((b.len(), b[0]["from"].as_u64(), b[0]["in"].as_array().unwrap().len()), (1, Some(q as u64), 256));
    assert_eq!((b[0]["in"][1].as_u64(), b[0]["late"][1].as_u64(), b[0]["late_other"][1].as_u64(), b[0]["late"].as_array().unwrap().iter().map(|x| x.as_u64().unwrap()).sum::<u64>()), (Some(4), Some(4), Some(1), 4));
    // a status each minute, with the tries that came without logs
    c.k.tick(at(q + 281, 0) + 61 * S, q as u64 + 281, None); c.pump(); assert!(c.n("sl2_status") >= 1 && c.of("sl2_status")[0]["tries"].get("feed_nologs").is_some() && c.l.iter().any(|l| l.starts_with("SL2 status: LOG |") && l.contains("no logs")), "{:?} {:?}", c.l, c.of("sl2_status"));
}

/// WHAT A PICK'S RECORD SAYS: the 156 inputs themselves (bit for bit), their hash, the bar, the limit, his real balance and B; 26 slots later what it would have made;
/// a share of the rows that were not picked with their inputs too
#[test]
fn dip111_sl2_records() {
    let f = files("recs");
    let mut c = K::new(&keys_of(&f, "a.sl2m", "small.json", r#""sl2_log_share": 1.0, "sl2_log_bar": 0.0"#));
    let mut coins = [Coin::new(w(0x71), 1_000_002, 1_000_040)];
    c.play(&mut coins, 1_000_000, 1_000_110);
    let p = c.of("sl2_pick").into_iter().filter(|p| p["slot"] == 1_000_030).collect::<Vec<_>>();
    assert_eq!(p.len(), 1, "{:?}", c.of("sl2_pick").iter().map(|p| (p["slot"].clone(), p["mint"].clone())).collect::<Vec<_>>());
    let p = p[0];
    let b = base64::engine::general_purpose::STANDARD_NO_PAD.decode(p["x"].as_str().unwrap()).unwrap();
    let x: Vec<f32> = b.chunks_exact(4).map(|b| f32::from_le_bytes(b.try_into().unwrap())).collect();
    let mut a = [0f32; NF2]; a.copy_from_slice(&x);
    assert_eq!((x.len(), x[0], format!("{:016x}", two::row_hash(&a))), (156, 28.0, p["h"].as_str().unwrap().to_string()));
    let real = p["real"].as_u64().unwrap();
    assert_eq!((p["bar"].as_f64(), p["limit"].as_f64(), p["size"].as_f64(), p["share"].as_f64(), p["own"].as_bool(), p["own_before"].as_bool(), p["acct"].as_str().map(String::from), p["b"].as_f64(), p["no"].is_null()), (Some(0.02), Some(0.05), Some(0.49), Some(0.99), Some(false), Some(false), Some(b58(&w(0xAA))), Some((real as f64 * 0.99).floor()), true));
    assert!(p["vsol"].as_f64().unwrap() > 46e9 && (p["lim_vsol"].as_f64().unwrap() - p["vsol"].as_f64().unwrap() * 0.95f64.sqrt()).abs() < 2.0 && p["warm"] == false && p["lead"] == "rest");
    // the sale of slot 40: filled once, the record says from which pick
    // (tries good for the next slot too: those of slot 39 had it a slot later, at the same place)
    let fl = c.of("sl2_would_fill"); assert_eq!(fl.iter().map(|f| (f["slot"].as_u64().unwrap(), f["tried_by"].clone(), f["pays"]["s"].is_null(), f["pays"]["s1"].is_null())).collect::<Vec<_>>(), vec![(1_000_039, serde_json::json!(["s", "s1"]), true, false), (1_000_040, serde_json::json!(["s"]), false, true)], "{fl:?}");
    assert_eq!((fl[0]["next"]["open"].as_bool(), fl[0]["next"]["trig"].as_u64(), &fl[0]["pays"]["s1"]), (Some(false), Some(30), &fl[1]["pays"]["s"]));
    let fl = &fl[1..]; assert!(fl[0]["early"] == false && fl[0]["pays"]["s"][0].as_f64().unwrap() > 0.0 && c.of("sl2_pick").iter().any(|p| p["h"] == fl[0]["h"] && p["slot"] == 1_000_040));
    // the rows that are no offers (the coin's other holders): every one at share 1, none twice, none of a pick
    let rows = c.of("sl2_row"); assert!(rows.len() > 20 && rows.iter().all(|r| r["x"].is_string() && r["score"].as_f64().unwrap() > 0.0 && !c.of("sl2_pick").iter().any(|p| p["slot"] == r["slot"] && p["holder"] == r["holder"])));
    let bytes: usize = c.of("sl2_pick").iter().map(|p| p.to_string().len()).sum::<usize>() / c.n("sl2_pick");
    eprintln!("dip111: a pick's record {bytes} bytes, a sampled row {}", rows[0].to_string().len());
    assert!(bytes < 1_700);
    // the share is a share, the same rows every time
    let some = |sh: f64| { let mut c = K::new(&keys_of(&f, "a.sl2m", "small.json", &format!(r#""sl2_log_share": {sh}, "sl2_log_bar": 0.0"#))); c.play(&mut [Coin::new(w(0x71), 1_000_002, 1_000_040)], 1_000_000, 1_000_110); c.of("sl2_row").iter().map(|r| r["h"].as_str().unwrap().to_string()).collect::<Vec<_>>() };
    let (a, b) = (some(0.3), some(0.3)); assert!(a == b && !a.is_empty() && a.len() < rows.len()); assert!(some(0.0).is_empty());
}

/// THE BEST CHOICE of a model with twelve outputs; a change of version = a model and a table in ONE step: both, or, when one of them is refused, neither
#[test]
fn dip111_sl2_versions_as_a_pair() {
    let f = files("pair");
    let (p, q) = (0.0023 + 8.148e-5 / 0.5, |x: f32| x as f64);
    // P: 8 % at 0.49 is the best of 0.49, 10 % at 1.0 the best of all; Q: 15 % at 0.49
    f.put("p.sl2m", &model12("P", [0.02, 0.03, 0.04, 0.05, 0.03, 0.09, 0.01, 0.02])); f.put("q.sl2m", &model12("Q", [0.02, 0.03, 0.01, 0.05, 0.03, 0.04, 0.07, 0.02]));
    f.put("v3.json", V3.as_bytes()); f.put("v1.json", V1.as_bytes());
    let last = |c: &K| { let p = *c.of("sl2_pick").last().unwrap(); (p["model"].as_str().unwrap().to_string(), p["table"].as_str().unwrap().to_string(), p["limit"].as_f64().unwrap(), p["size"].as_f64().unwrap(), p["score"].as_f64().unwrap()) };
    let h = |n: &str| f.sha(n).1[..8].to_string();
    let near = |a: f64, b: f64| assert!((a - b).abs() < 1e-7, "{a} {b}");
    let mut c = K::new(&keys_of(&f, "p.sl2m", "v3.json", ""));
    let mut coins = [Coin::new(w(0x71), 1_000_002, 0)];
    c.play(&mut coins, 1_000_000, 1_000_040);
    let a = last(&c); assert_eq!((a.0, a.1, a.2, a.3), (h("p.sl2m"), h("v3.json"), 0.08, 0.49)); near(a.4, q(0.04) - p);
    assert_eq!(c.of("sl2_pick").last().unwrap()["bar"].as_f64(), Some(0.006));
    let r = c.of("sl2_file"); assert!(r.iter().any(|r| r["what"] == "model" && r["tries_inputs"] == 0) && r.iter().any(|r| r["what"] == "table" && r["ways"] == 4 && r["outputs"].as_array().unwrap().len() == 8), "{r:?}");
    // V1's table needs the upper bound of the size: under 0.49 it is V3's
    c.set(&keys_of(&f, "p.sl2m", "v1.json", "")); c.play(&mut coins, 1_000_041, 1_000_045);
    let a = last(&c); assert_eq!((a.1, a.2, a.3), (h("v1.json"), 0.08, 0.49));
    c.set(&keys_of(&f, "p.sl2m", "v1.json", r#""sl2_size_max": 1.0"#)); c.play(&mut coins, 1_000_046, 1_000_050);
    let a = last(&c); assert_eq!((a.2, a.3), (0.10, 1.0)); near(a.4, q(0.09) - p);
    // ---- both changed, the model's sha256 wrong: the table alone would fit the old model: it is NOT taken
    let both = keys_of(&f, "q.sl2m", "v3.json", r#""sl2_size_max": 1.0"#);
    c.set(&both.replace(&f.sha("q.sl2m").1, &"0".repeat(64))); c.play(&mut coins, 1_000_051, 1_000_055);
    let a = last(&c); assert_eq!((a.0, a.1, a.3), (h("p.sl2m"), h("v1.json"), 1.0)); assert!(c.l.iter().any(|l| l.contains("SL2 table: changed together with the one that was refused: not taken either")), "{:?}", c.l);
    // ---- the table's wrong: the model neither
    c.set(&both.replace(&f.sha("v3.json").1, &"0".repeat(64))); c.play(&mut coins, 1_000_056, 1_000_060);
    let a = last(&c); assert_eq!((a.0, a.1), (h("p.sl2m"), h("v1.json")));
    // ---- both right: from one slot on, no slot between with one new and one old
    let n = c.r.len();
    c.set(&both); c.play(&mut coins, 1_000_061, 1_000_070);
    let seen: Vec<(String, String)> = c.r[n..].iter().filter(|r| r["ev"] == "sl2_pick").map(|p| (p["model"].as_str().unwrap().into(), p["table"].as_str().unwrap().into())).collect();
    assert!(seen.len() > 5 && seen.iter().all(|x| *x == (h("p.sl2m"), h("v1.json")) || *x == (h("q.sl2m"), h("v3.json"))) && seen.last().unwrap().0 == h("q.sl2m"), "{seen:?}");
    let a = last(&c); assert_eq!((a.2, a.3), (0.15, 0.49));
    // ---- the older kind of version beside it: another model AND another table, one step
    c.set(&keys_of(&f, "a.sl2m", "small.json", "")); c.play(&mut coins, 1_000_071, 1_000_075);
    let a = last(&c); assert_eq!((a.0, a.1, a.2), (h("a.sl2m"), h("small.json"), 0.05));
    // the same twelve outputs without the table's names: refused as a pair, said for both
    c.set(&keys_of(&f, "p.sl2m", "small.json", "")); c.play(&mut coins, 1_000_076, 1_000_080);
    assert!(last(&c).0 == h("a.sl2m") && c.l.iter().any(|l| l.contains("the model P has no output \"p_c\"")));
    // the numbers of the control file on this kind: one limit = the choices that have it; a bar moves the choice
    c.set(&keys_of(&f, "p.sl2m", "v3.json", r#""sl2_limit": 0.10, "sl2_bar": 0.02"#)); c.play(&mut coins, 1_000_081, 1_000_085);
    let a = last(&c); assert_eq!((a.0, a.2), (h("p.sl2m"), 0.10)); assert_eq!(c.of("sl2_pick").last().unwrap()["bar"].as_f64(), Some(0.02));
}

/// THE PICKS FOR THE MAIN LOOP: none unless it asks for them (live); then every slot's offers that can be tried, without their inputs, as soon as the slot is judged;
/// a main loop that stands still finds no old ones
#[test]
fn dip111_sl2_picks_for_the_main_loop() {
    let f = files("hand");
    let mut c = K::new(&keys_of(&f, "a.sl2m", "small.json", ""));
    let mut coins = [Coin::new(w(0x71), 1_000_002, 0), Coin::new(w(0x72), 1_000_002, 0)];
    c.play(&mut coins, 1_000_000, 1_000_030);
    assert!(c.n("sl2_pick") > 4 && c.k.sh.picks.lock().unwrap().is_empty() && c.k.sh.n_picks.load(Ordering::Relaxed) == 0);
    c.k.sh.want.store(true, Ordering::Release);
    c.play(&mut coins, 1_000_031, 1_000_050);
    let t = c.k.sh.closed.load(Ordering::Relaxed);
    let g = std::mem::take(&mut *c.k.sh.picks.lock().unwrap());
    assert_eq!((g.len(), c.k.sh.n_picks.load(Ordering::Relaxed)), (3, 3), "20 slots nobody fetched: those before slot {t} are gone");
    for (i, (v, _)) in g.iter().enumerate() {
        let s = t as u32 + i as u32;
        let r: Vec<_> = c.of("sl2_pick").into_iter().filter(|p| p["slot"] == s && p["no"].is_null()).map(|p| (p["mint"].as_str().unwrap().to_string(), p["score"].as_f64().unwrap())).collect();
        assert!(!v.is_empty() && v.iter().all(|p| p.slot == s && p.x.is_none() && p.no.is_none()) && v.iter().map(|p| (b58(&p.mint), p.score)).collect::<Vec<_>>().iter().zip(&r).all(|(a, b)| a.0 == b.0 && (a.1 - b.1).abs() < 1e-5) && v.len() == r.len(), "{s}: {r:?}");
    }
}

/// THE LOAD: what a live arm would have sent, each minute and in all: one coin-slot in a slot, held back by the open position, the lanes, the fee cap, the give-way
/// rule; and the journal's room for inputs
#[test]
fn dip111_sl2_load_and_room() {
    let f = files("load");
    let run = |cap: Cap, more: &str, armed: bool| {
        let mut c = K::new(&keys_of(&f, "a.sl2m", "small.json", more));
        *c.k.sh.cap.lock().unwrap() = Some(cap); c.k.sh.cap_new.store(true, Ordering::Relaxed);
        (c, armed)
    };
    let cap = Cap { k: [20; 4], lanes: [2; 4], rate: 130.0, lane_rate: 40.0, give_way: GW_TRUE, fee_cap: f64::INFINITY };
    let go = |(mut c, armed): (K, bool)| { let mut coins = [Coin::new(w(0x71), 1_000_002, 1_000_060), Coin::new(w(0x72), 1_000_050, 0)]; for s in 1_000_000..=1_000_400u32 { if armed { c.k.sh.others.add(s as u64, 3); if s % 2 == 0 { c.k.sh.armed.add(s as u64, 1); } } c.play(&mut coins, s, s); } c };
    let c = go(run(cap, "", false));
    let j = c.k.json();
    let (a, m) = (&j["paper"]["s"]["load"], &j["paper"]["s"]["all"]);
    assert!(a["wanted"].as_u64().unwrap() > 200 && a["sent"] == m["slots"] && (a["fees"].as_f64().unwrap() - m["fees"].as_f64().unwrap()).abs() < 1e-9 && a["open"].as_u64().unwrap() >= 1, "{j}");
    // 20 tries a slot over two lanes of 40 a second: 80 of 93 fit
    assert!(a["lane_limit"].as_u64().unwrap() > 50 && a["tries_dropped"].as_u64().unwrap() > 300 && a["give_way"] == 0, "{a}");
    assert_eq!(a["tries"].as_u64().unwrap() + a["tries_dropped"].as_u64().unwrap(), 20 * a["sent"].as_u64().unwrap());
    let r = c.of("sl2_load"); assert!(r.len() == 1 && r[0]["main"] == "s" && r[0]["s"]["wanted"].as_u64().unwrap() > 0, "a minute: {r:?}");
    assert!(c.l.iter().any(|l| l.contains("this minute wanted ") && l.contains("start files 0.1 h old at the start")), "{:?}", c.l.last());
    let c = go(run(cap, "", true)); let j = c.k.json(); let l = &j["paper"]["s"]["load"]; let g = l["give_way"].as_u64().unwrap(); assert!(g > 200 && l["sent"] == g && l["tries"] == 8 * g, "while another arm is armed: {l}");
    let c = go(run(Cap { fee_cap: 0.002, ..cap }, r#""sl2_deadline_slots": 1"#, false)); let j = c.k.json(); assert!(j["paper"]["main"] == "s1" && j["paper"]["s1"]["load"]["fee_cap"].as_u64().unwrap() > 100 && j["paper"]["s1"]["load"]["fees"].as_f64().unwrap() < 0.0021, "{j}");
    // the journal: 0.05 MB a day = 5 kB at once: a few picks with their inputs, every pick's record without them
    let c = go(run(cap, r#""sl2_log_mb": 0.05, "sl2_log_share": 1.0, "sl2_log_bar": 0.0"#, false)); let p = c.of("sl2_pick");
    let x = p.iter().filter(|p| p["x"].is_string()).count(); assert!(x >= 1 && x < 8 && p.len() > 200 && c.n("sl2_row") < 5 && c.k.json()["log_mb"]["left_out"].as_u64().unwrap() > 200, "{x} of {}", p.len());
    // the main loop's side: the send plan is off here: the arm's own number of tries, the run's one route
    let _acct = ACCT_TESTS.lock().unwrap_or_else(|e| e.into_inner());
    let (mut p, _rx) = engine(&[]);
    p.sl2_apply(parse(r#"{"sl2": "log", "sl2_k": 13, "sl2_max_tries": 10, "sl2_fee_cap": 2.5}"#), "t"); p.sl2_tick();
    let c = p.sl2.sh.cap.lock().unwrap().unwrap(); assert_eq!((c.k, c.lanes, c.rate, c.lane_rate, c.give_way, c.fee_cap), ([10; 4], [1; 4], 20.0, 10.0, GW_TRUE, 2.5));
    p.sl2_apply(ctl_parse(br#"{"sl2": "log", "sl2_fee_cap": "off"}"#, &p.sl2.k.clone(), S), "t"); p.sl2_tick(); let c = p.sl2.sh.cap.lock().unwrap().unwrap(); assert!(c.fee_cap.is_infinite() && c.k == [8; 4]);
    p.sl2_other_try(5, 77); p.sl2_other_try(6, 77); assert_eq!((p.sl2.sh.others.get(77), p.sl2.sh.others.get(77 + 64)), (2, 0));
}

/// SELLER's own picks stand first: told by SELLER's thread for the slot they are for; "off" leaves them out; without a SELLER there are none
#[test]
fn dip111_sl2_sellers_own_first() {
    let f = files("own");
    let run = |more: &str, sel: bool| {
        let mut c = K::new(&keys_of(&f, "a.sl2m", "small.json", more));
        let (tx, _rx) = crossbeam_channel::unbounded();
        let mut s = Ker::new(super::super::ps100_sl1::Keys::default(), USER, tx, Default::default());
        s.give(true);
        let (mut side, mut was) = (Side::default(), 0);
        let (mut a, mut b) = (Coin::new(w(0x71), 1_000_002, 0), Coin::new(w(0x72), 1_000_010, 0));
        for q in 1_000_000..1_000_030u32 {
            let t = TryTx { slot: q as u64, idx: 0, payer: 1, keys: vec![] };
            s.try_ref(&t, at(q, 1)); c.k.try_(&t, at(q, 1));
            for (i, x) in a.slot(q).iter().chain(&b.slot(q)).enumerate() { s.tx_ref(x, at(q, 5 + i as u64)); c.k.tx(x, at(q, 5 + i as u64)); }
            s.tick(at(q, 60), q as u64);
            // (what both of SELLER's models armed at the end of q - 1, for q + 1: the young coin 0x72, which SELLER2's own model pays nothing for)
            if q == 1_000_022 { s.own_put(q + 1, vec![OwnPick { mint: w(0x72), holder: sl::id8(&H), holder_pk: H, bag: 1e12, v: 46e9, age: 13, xd: 0.0, broken: false }]); }
            side.hear(told(&s, was)); was = s.closed();
            c.k.tick(at(q, 60), q as u64, sel.then_some(&side));
        }
        c.pump(); c
    };
    let of = |c: &K, s: u32| c.of("sl2_pick").into_iter().filter(|p| p["slot"] == s).map(|p| (p["mint"].as_str().unwrap().to_string(), p["nth"].as_u64().unwrap(), p["own"].as_bool().unwrap(), p["own_before"].as_bool().unwrap(), p["limit"].as_f64().unwrap(), p["share"].as_f64().unwrap())).collect::<Vec<_>>();
    let (a, b) = (b58(&w(0x71)), b58(&w(0x72)));
    let c = run("", true);
    assert_eq!(of(&c, 1_000_023), vec![(b.clone(), 0, true, false, 0.08, 0.501), (a.clone(), 1, false, true, 0.05, 0.99)]);
    assert_eq!(of(&c, 1_000_024), vec![(a.clone(), 0, false, false, 0.05, 0.99)]);
    assert!(c.of("sl2_pick").iter().any(|p| p["own"] == true && p["x"].is_string() && p["real"].is_u64()), "his row and his balance stand there too");
    let c = run(r#""sl2_own": "off""#, true); assert_eq!(of(&c, 1_000_023), vec![(a.clone(), 0, false, false, 0.05, 0.99)]);
    let c = run("", false); assert_eq!(of(&c, 1_000_023), vec![(a, 0, false, false, 0.05, 0.99)]);
}

/// what SELLER's thread tells: its own picks of every slot it closed since the last time (eight slots at most), each once
#[test]
fn dip111_sl2_what_seller_tells() {
    let (tx, _rx) = crossbeam_channel::unbounded();
    let mut s = Ker::new(super::super::ps100_sl1::Keys { grace_ms: 0, grace2_ms: 0, ..Default::default() }, USER, tx, Default::default()); s.give(true);
    for q in 1_000_000..1_000_020u32 { s.tx_ref(&STx { slot: q, idx: 1, fee: 1, cr: vec![], tr: vec![] }, at(q, 5)); s.tick(at(q, 60), q as u64); }
    let c = s.closed(); assert!(c > 1_000_010);
    let p = |k: u8| vec![OwnPick { mint: w(k), holder: 1, holder_pk: H, bag: 1e12, v: 46e9, age: 13, xd: 0.0, broken: false }];
    for (k, t) in [(1u8, c - 9), (2, c - 1), (3, c)] { s.own_put(t + 2, p(k)); }
    let of = |was: u32| { let (z, v) = told(&s, was); assert_eq!(z, c); v.iter().map(|x| (x.0, x.1[0].mint[0])).collect::<Vec<_>>() };
    assert_eq!((of(c - 2), of(c - 1), of(c), of(0)), (vec![(c + 1, 2), (c + 2, 3)], vec![(c + 2, 3)], vec![], vec![(c + 1, 2), (c + 2, 3)]));
}

/// the arm's own save: both files, whole, with the slot they go up to; an arm started from them has the same records
#[test]
fn dip111_sl2_save_and_load() {
    let f = files("save");
    let mut c = K::new(&keys_of(&f, "a.sl2m", "small.json", &format!(r#""sl2_save": "{}", "sl2_save_min": 1"#, f.p("kept"))));
    c.play(&mut [Coin::new(w(0x71), 1_000_002, 1_000_040)], 1_000_000, 1_000_290);
    let s = c.of("sl2_file").into_iter().filter(|r| r["what"] == "saved").count(); assert_eq!(s, 1, "a minute = 278 slots");
    let r = c.of("sl2_file").into_iter().find(|r| r["what"] == "saved").unwrap().clone(); assert!(r["ok"] == true && r["triers"][0] == 1, "{r}");
    let (a, h) = seller_pre::load(&f.p("kept.sl1s"), 1 << 10).unwrap(); let (t, ts, _) = two::pre::load(&f.p("kept.sl2s"), 1 << 10).unwrap();
    assert!(h.slot + 1 == ts && ts == r["slot"].as_u64().unwrap() as u32 && t.get(77).tn == 3.0 && a.find(sl::id8(&H)).is_some(), "{} {ts}", h.slot);
    let j = c.k.finish(); assert!(j["ready"] == true, "{j}"); c.pump();
    let last = c.of("sl2_file").last().unwrap()["slot"].clone(); assert_eq!(last, 1_000_289);
    f.put("y.sl1s", &std::fs::read(f.p("kept.sl1s")).unwrap()); f.put("t.sl2s", &std::fs::read(f.p("kept.sl2s")).unwrap());
    let mut d = K::new(&keys_of(&f, "a.sl2m", "small.json", "")); d.play(&mut [], 1_000_291, 1_000_293);
    assert!(d.k.ready() && d.k.s.as_ref().unwrap().slot == (1_000_289, 1_000_289), "{:?}", d.l);

    // ---- THE NEWEST FILE OF EACH KIND: the control file names older ones, the arm's own save is newer: it is taken, and said
    f.start(999_000);
    let with = |more: &str| keys_of(&f, "a.sl2m", "small.json", &format!(r#""sl2_save": "{}"{more}"#, f.p("kept")));
    let start = |k: &str, at: u32| { let mut d = K::new(k); d.play(&mut [], at, at + 2); let r = d.of("sl2_file").into_iter().find(|r| r["what"] == "start").cloned().unwrap_or_default(); (d, r) };
    let (d, r) = start(&with(""), 1_000_300); assert!(r["from"] == serde_json::json!(["own save", "own save"]) && r["slot"] == 1_000_289 && r["slot_y"] == 1_000_289 && r["state"] == f.p("kept.sl2s"), "{r}");
    assert!(d.l.iter().any(|l| l.contains("start files loaded") && l.contains("own save")) && !d.l.iter().any(|l| l.contains("WARNING")));
    // "files": only the control file's; without the keys of any start file its own save is enough
    let (_, r) = start(&with(r#", "sl2_state_from": "files""#), 1_000_300); assert!(r["from"] == serde_json::json!(["control file", "control file"]) && r["slot"] == 999_000);
    let cut = |k: String| { let mut j: serde_json::Value = serde_json::from_str(&k).unwrap(); for x in ["sl2_state", "sl2_state_sha256", "sl2_state_y", "sl2_state_y_sha256"] { j.as_object_mut().unwrap().remove(x); } j.to_string() };
    let (_, r) = start(&cut(with("")), 1_000_300); assert_eq!(r["from"], serde_json::json!(["own save", "own save"]));
    // the control file's are the newer ones
    f.start(1_000_295); let (_, r) = start(&with(""), 1_000_300); assert_eq!(r["from"], serde_json::json!(["control file", "control file"])); f.start(999_000);
    // over 2 h old: a clear warning, and every status line says it
    let (d, r) = start(&with(""), 1_060_000); assert!((r["gap_h"].as_f64().unwrap() - 3.6).abs() < 0.1 && d.l.iter().any(|l| l.contains("SL2 WARNING: THE START FILES ARE 3.6 h OLD")), "{:?}", d.l);
    let mut d = d; d.k.tick(at(1_060_300, 0) + 61 * S, 1_060_300, None); d.pump(); assert!(d.l.iter().any(|l| l.contains("3.6 h old at the start (OVER 2 h")) && d.of("sl2_status")[0]["start_age_h"].as_f64().unwrap() > 3.5);
    // one of its two files is damaged (a save cut short): said, that one is the control file's
    let b = std::fs::read(f.p("kept.sl2s")).unwrap(); std::fs::write(f.p("kept.sl2s"), &b[..b.len() - 1]).unwrap();
    let (d, r) = start(&with(""), 1_000_300); assert!(r["from"] == serde_json::json!(["own save", "control file"]) && r["slot"] == 999_000 && r["slot_y"] == 1_000_289 && d.l.iter().any(|l| l.contains("its own save is NOT taken")), "{r} {:?}", d.l);
    std::fs::write(f.p("kept.json"), "{").unwrap(); let (_, r) = start(&with(""), 1_000_300); assert_eq!(r["from"], serde_json::json!(["control file", "control file"]));
}

pub fn engine(extra: &[&str]) -> (PsLive, crossbeam_channel::Receiver<POut>) {
    let mut a: Vec<String> = ["snipe_engine", "--dip", "--live", "--presend-shadow", "--presend-live", "--presend-live-routes", "default=helius-ps", "--presend-live-size-sol", "0.4"].iter().map(|s| s.to_string()).collect();
    a.extend(extra.iter().map(|s| s.to_string()));
    let cfg = Cfg::from_argv(&a, &arbx::presend::Params::default(), true, S).unwrap().unwrap();
    let (p, _atx, orx) = PsLive::for_test(cfg, USER);
    recs(&orx);
    (p, orx)
}
fn sl1_ctl(j: &str) -> std::result::Result<super::super::ps100_sl1::Ctl, String> { super::super::ps100_sl1::ctl_parse(j.as_bytes(), &Default::default(), S) }
fn buy(s: u64) -> ExecInfo { ExecInfo { index: s, fee: 5_000, ok: true, trades: vec![TradeEvent { mint: w(0x41), user: w(4), buy: true, sol: S, tok: 1_000, vsol: 32 * S, vtok: (sl::KC / 32e9) as u64, fbps: 95, cbps: 30 }], creates: vec![], mayhem: false } }

/// absent / off: nothing at all; every change one line old -> new; a bad file changes nothing and is said; the thread gets the keys
#[test]
fn dip111_sl2_modes_and_changes() {
    let _acct = ACCT_TESTS.lock().unwrap_or_else(|e| e.into_inner());
    let (mut p, rx) = engine(&[]);
    p.sl2_apply(parse(r#"{"sl1": "off"}"#), "t"); p.sl2_apply(parse(r#"{"sl2": "off", "sl2_size": 0.2}"#), "t"); p.sl2_apply(parse("{"), "t");
    assert!(!p.sl2.used && p.sl2.tap.is_none() && recs(&rx).is_empty() && p.sl2_fs().is_none() && p.sl2_finish().is_none());
    p.sl2_apply(parse(r#"{"sl2": "log", "sl2_bar": 0.03}"#), "t");
    let r = recs(&rx); assert!(p.sl2.tap.is_some() && r.len() == 1 && r[0]["ev"] == "presend_live_ledger_mode" && r[0]["dip111"]["sl2"] == "log" && r[0]["was"]["dip111"]["sl2"] == "off" && r[0]["was"]["dip111"]["sl2_bar"] == "table", "{r:?}");
    for (j, k, was, now) in [(r#"{"sl2": "log", "sl2_bar": 0.04}"#, "sl2_bar", serde_json::json!(0.03), serde_json::json!(0.04)), (r#"{"sl2": "log"}"#, "sl2_bar", serde_json::json!(0.04), serde_json::json!("table")), (r#"{"sl2": "log", "sl2_own": "off"}"#, "sl2_own", serde_json::json!("leave"), serde_json::json!("off"))] {
        p.sl2_apply(ctl_parse(j.as_bytes(), &p.sl2.k.clone(), S), "t");
        let r = recs(&rx); assert!(r.len() == 1 && r[0]["dip111"][k] == now && r[0]["was"]["dip111"][k] == was && r[0]["dip111"].as_object().unwrap().len() == 1, "{r:?}");
    }
    // the same file again: silent; one that is half written: said, nothing changes
    p.sl2_apply(ctl_parse(br#"{"sl2": "log", "sl2_own": "off"}"#, &p.sl2.k.clone(), S), "t"); assert!(recs(&rx).is_empty());
    let k0 = p.sl2.k.clone();
    p.sl2_apply(ctl_parse(br#"{"sl2": "off", "sl2_ow"#, &p.sl2.k.clone(), S), "t");
    let r = recs(&rx); assert!(r.len() == 1 && r[0]["ok"] == false && r[0]["key"] == "the file" && p.sl2.k == k0 && p.sl2.mode == M3::Log);
    // a word that is no mode: what runs goes on
    p.sl2_apply(ctl_parse(br#"{"sl2": "yes", "sl2_own": "off"}"#, &p.sl2.k.clone(), S), "t"); assert!(p.sl2.mode == M3::Log && p.sl2.ctl_errors == 2);
    let (mut k, q) = p.sl2.parked.take().unwrap();
    let n = q.try_iter().filter(|m| if let SIn::Set2(x) = m { k.set((**x).clone()); true } else { false }).count();
    assert!(n == 3 && k.k == p.sl2.k && p.sl2_fs().unwrap()["sl2_own"] == "off");
    p.sl2_apply(parse("{}"), "t"); assert!(p.sl2.mode == M3::Off && p.sl2.tap.is_none());
}

/// dip65's golden passes with this test's own tags (see dip100_sl1_tests.rs)
fn passes(ctl_json: &str) -> Vec<(u8, Vec<String>)> {
    [(112u8, 5u64), (113, 0)].into_iter().map(|(tag, fe)| {
        let ctl = ctl_file(&format!("d111sl{tag}"), ctl_json);
        let fl = ra_flags(&ctl);
        let ex: Vec<&str> = fl.iter().map(|s| s.as_str()).collect();
        let l = golden_pass(tag, &ex, arbx::presend::Params { whale_pct: 6.0, tp: 0.20, ..Default::default() }, fe).expect("testdata/presend_parity.json");
        let _ = std::fs::remove_file(&ctl);
        (tag, l.into_iter().map(|l| norm_wall(&l.replace(&ctl, "<ctl>"))).collect())
    }).collect()
}
fn same(a: &[(u8, Vec<String>)], b: &[(u8, Vec<String>)], what: &str) {
    let cut = |s: &str, i: usize| s.chars().skip(i.saturating_sub(60)).take(200).collect::<String>();
    let d: Vec<_> = a.iter().zip(b).flat_map(|(x, y)| x.1.iter().zip(&y.1)).filter(|(p, q)| p != q).map(|(p, q)| { let i = p.chars().zip(q.chars()).position(|(a, b)| a != b).unwrap_or(0); (cut(p, i), cut(q, i)) }).collect();
    assert!(d.is_empty(), "{what}: {} lines differ, the first: {:#?}", d.len(), &d[..d.len().min(3)]);
    assert_eq!(ra_digest(a), ra_digest(b), "{what}");
}
/// off: the bytes of an engine without an "sl2" key; log: nothing but its own records and lines, with SELLER off and with SELLER on log
#[test]
fn dip111_golden_sl2_absent_off_and_log() {
    let _acct = ACCT_TESTS.lock().unwrap_or_else(|e| e.into_inner());
    arbx::feeds::own_fail_watch([0x5Au8; 32]);
    let rt = tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap();
    let _g2 = rt.enter();
    let with = |x: &str| format!("{}, {x}}}", CTL_R124ISH.trim_end().trim_end_matches('}'));
    // SELLER's own status record holds times of this machine: with SELLER on log it is cut on both sides (its picks and papers stay)
    let cut = |p: Vec<(u8, Vec<String>)>, own: &mut usize| -> Vec<(u8, Vec<String>)> { p.into_iter().map(|(t, lines)| (t, lines.into_iter().filter_map(|l| {
        if let Some(j) = l.strip_prefix("R ") {
            let v: serde_json::Value = serde_json::from_str(j).unwrap();
            if v["ev"].as_str().is_some_and(|e| e.starts_with("sl2_")) || v.get("dip111").is_some() { *own += 1; return None; }
            if v["ev"] == "sl1_status" { return None; }
            Some(l)
        } else if let Some(j) = l.strip_prefix("F ") { let j = cut_key(j, "dip111_seller2").unwrap_or_else(|| j.to_string()); Some(format!("F {}", cut_key(&j, "dip100_seller").unwrap_or(j))) }
        else if l.starts_with("L ") && (l.contains("LEDGER MODES dip111") || l.starts_with("L SL2 status") || l.starts_with("L   SL2")) { *own += 1; None }
        else if l.starts_with("L SL1 status") { None } else { Some(l) }
    }).collect())).collect() };
    let mut z = 0;
    for sel in [None, Some(r#""sl1": "log""#)] {
        let j = |x: &str| match (sel, x) { (None, "") => CTL_R124ISH.to_string(), (Some(s), "") => with(s), (None, x) => with(x), (Some(s), x) => with(&format!("{s}, {x}")) };
        let base = if sel.is_none() { passes(&j("")) } else { cut(passes(&j("")), &mut z) };
        let (d0, n0, arms0, fills0) = ra_digest(&base);
        assert!(n0 > 30_000 && arms0 > 0 && fills0 > 0);
        let off = passes(&j(r#""sl2": "off", "sl2_size": 0.2, "sl2_own": "off""#));
        same(&base, &if sel.is_none() { off } else { cut(off, &mut z) }, "off: nothing written");
        assert_eq!(z, 0, "off writes nothing of its own");
        let mut own = 0;
        let p = cut(passes(&j(r#""sl2": "log""#)), &mut own);
        eprintln!("dip111 golden, sl2 log, SELLER {}: {} lines after the cut ({own} own records / lines), sha256 {d0}", sel.map_or("off", |_| "log"), ra_digest(&p).1);
        assert!(own >= 2);
        same(&base, &p, "sl2 log must not change any other record");
    }
}

/// what on_exec hands over with SELLER off: the same feed; a queue nobody reads costs a count for each arm that is on
#[test]
fn dip111_sl2_tap() {
    let _acct = ACCT_TESTS.lock().unwrap_or_else(|e| e.into_inner());
    let (mut p, _rx) = engine(&[]);
    p.sl2_apply(parse(r#"{"sl2": "log"}"#), "t"); p.sl1_exec(700, &buy(1));
    let q = p.sl2.parked.take().unwrap().1; assert!(q.try_iter().filter(|m| matches!(m, SIn::Tx(x) if x.slot == 700)).count() == 1);
    for i in 0..(super::super::ps100_sl1::Q_TAP as u64 + 100) { p.sl1_exec(600 + i, &buy(1)); }
    assert_eq!(p.sl2.sh.tap_drop.load(Ordering::Relaxed), 100);
}

fn wait(what: &str, mut f: impl FnMut() -> bool) { let t = Instant::now(); while !f() { assert!(t.elapsed() < Duration::from_secs(10), "{what}: not within 10 s"); std::thread::sleep(Duration::from_millis(3)); } }
fn threads(name: &str) -> usize { std::fs::read_dir("/proc/self/task").unwrap().filter_map(|t| t.ok()).filter(|t| std::fs::read_to_string(t.path().join("comm")).is_ok_and(|c| c.trim() == name)).count() }

/// EVERY ORDER OF SWITCHING THE TWO ARMS on the real threads: SELLER's while either is on, SELLER2's own while it is on, each arm fed while it is on, the other one never touched, none after the last
#[test]
fn dip111_two_arms_one_thread() {
    let _acct = ACCT_TESTS.lock().unwrap_or_else(|e| e.into_inner());
    let (mut p, rx) = engine(&[]);
    p.sl1.no_threads = false; p.sl2.no_threads = false;
    let (base, base2) = (threads("sl1-core"), threads("sl2-core"));
    let (s1, s0) = (r#"{"sl1": "log", "sl1_model": "/nonexistent/m"}"#, r#"{"sl1": "off"}"#);
    let mut slot = 700u64;
    let sh1 = |p: &PsLive| p.sl1.sh.closed.load(Ordering::Relaxed);
    let sh2 = |p: &PsLive| p.sl2.sh.closed.load(Ordering::Relaxed);
    // the records' files are not there: SELLER closes its slots all the same; SELLER2 says so by its shared state only once it has records
    let f = files("two");
    let k2 = keys_of(&f, "a.sl2m", "small.json", r#""sl2_max_age_h": 240"#);
    f.start(600); let k2 = { let _ = k2; keys_of(&f, "a.sl2m", "small.json", "") };
    let mut feed = |p: &mut PsLive, n: u64| { for _ in 0..n { slot += 1; p.sh.slot.store(slot, Ordering::Relaxed); p.sl1_exec(slot, &buy(1)); p.sl1_tick(); p.sl2_tick(); std::thread::sleep(Duration::from_millis(4)); } slot };
    for order in [["1", "2", "-1", "-2"], ["1", "2", "-2", "-1"], ["2", "1", "-1", "-2"], ["2", "1", "-2", "-1"]] {
        let (mut on1, mut on2) = (false, false);
        for x in order {
            match x { "1" => { p.sl1_apply(sl1_ctl(s1), "t"); on1 = true; } "-1" => { p.sl1_apply(sl1_ctl(s0), "t"); on1 = false; } "2" => { p.sl2_apply(parse(&k2), "t"); on2 = true; } _ => { p.sl2_apply(parse(r#"{"sl2": "off"}"#), "t"); on2 = false; } }
            assert_eq!((p.sl1.tap.is_some(), p.sl2.tap.is_some(), arbx::feeds::try_tap_on()), (on1, on2, on1 || on2), "{order:?} at {x}");
            let s = feed(&mut p, 12);
            if on1 { wait("SELLER closes its slots", || sh1(&p) + 4 > s); }
            if on2 { wait("SELLER2 loads its files", || p.sl2.sh.ready.load(Ordering::Relaxed)); let s = feed(&mut p, 12); wait("SELLER2 closes its slots", || sh2(&p) + 4 > s); if on1 { assert!(sh2(&p) <= sh1(&p) + 1, "SELLER first"); } }
            wait("one thread while either is on, SELLER2's own beside it while it is on", || threads("sl1-core") == base + (on1 || on2) as usize && threads("sl2-core") == base2 + on2 as usize);
        }
    }
    assert!(!p.sl1.dead && !p.sl2.dead);
    // ---- the run's end: each arm answers for itself, whichever is asked first
    for first in [1, 2] {
        p.sl1_apply(sl1_ctl(s1), "t"); p.sl2_apply(parse(&k2), "t"); feed(&mut p, 12);
        wait("ready", || p.sl2.sh.ready.load(Ordering::Relaxed));
        let (a, b) = if first == 1 { let a = p.sl1_finish().unwrap(); (a, p.sl2_finish().unwrap()) } else { let b = p.sl2_finish().unwrap(); (p.sl1_finish().unwrap(), b) };
        assert!(a["tx"].as_u64().unwrap() >= 12 && a["mode"] == "log" && b["tx"].as_u64().unwrap() >= 12 && b["ready"] == true && b["mode"] == "log", "{a} {b}");
        assert!(!arbx::feeds::try_tap_on()); wait("no thread any more", || threads("sl1-core") == base && threads("sl2-core") == base2);
        p.sl1_apply(sl1_ctl(s0), "t"); p.sl2_apply(parse(r#"{"sl2": "off"}"#), "t");
    }
    assert!(recs(&rx).iter().any(|r| r["ev"] == "sl2_file" && r["what"] == "start" && r["ok"] == true));
}

/// SELLER's thread with a SELLER whose slots end at once, SELLER2 beside it on its own thread. -> (the pair, the clock both read, SELLER2's shared part)
fn pair_of(f: &Files, tx: &crossbeam_channel::Sender<POut>, more: impl FnOnce(&mut Ker2)) -> (Pair, Arc<AtomicU64>, Arc<Sh2>) {
    let sh = Arc::new(Sh2::default());
    let mut k = Box::new(Ker2::new(parse(&keys_of(f, "a.sl2m", "small.json", r#""sl2_grace_ms": 0, "sl2_grace2_ms": 0"#)).unwrap().k, USER, tx.clone(), sh.clone())); k.inline = true; more(&mut k);
    let s = Box::new(Ker::new(super::super::ps100_sl1::Keys { grace_ms: 0, grace2_ms: 0, ..Default::default() }, USER, tx.clone(), Default::default()));
    let clock = Arc::new(AtomicU64::new(0));
    let c = clock.clone();
    let mut p = Pair::new(Arc::new(move || c.load(Ordering::Relaxed)));
    assert!(p.msg(SIn::On(s)) && p.msg(SIn::On2(k)));
    (p, clock, sh)
}
/// the first slot: SELLER2's thread runs and has its files
fn first(p: &mut Pair, clock: &AtomicU64, sh: &Sh2, q: u32) { clock.store(q as u64, Ordering::Relaxed); assert!(p.msg(empty(q))); let t0 = Instant::now(); while !sh.ready.load(Ordering::Relaxed) { assert!(t0.elapsed() < Duration::from_secs(5)); p.tick(); std::thread::sleep(Duration::from_millis(1)); } }
fn empty(q: u32) -> SIn { SIn::Tx(STx { slot: q, idx: 1, fee: 1, cr: vec![], tr: vec![] }) }

/// SELLER NEVER WAITS FOR SELLER2: while SELLER2 stands still in one slot's work SELLER takes its txs and closes its slots; SELLER2 comes behind it, no slot left out, none ahead of SELLER's
#[test]
fn dip111_sl2_seller_never_waits() {
    let _one = ACCT_TESTS.lock().unwrap_or_else(|e| e.into_inner());
    let (tx, rx) = crossbeam_channel::unbounded();
    let f = files("waits");
    let (mut p, clock, sh) = pair_of(&f, &tx, |k| k.nap = (1_000_004, 1_500));
    let t0 = Instant::now();
    let mut seen = 0;
    first(&mut p, &clock, &sh, 1_000_000); p.try_(TryTx { slot: 1_000_000, idx: 3, payer: 1, keys: vec![9] });
    for q in 1_000_001..1_000_040u32 {
        clock.store(q as u64, Ordering::Relaxed); assert!(p.msg(empty(q))); p.try_(TryTx { slot: q as u64, idx: 3, payer: 1, keys: vec![9] }); p.tick();
        assert!(sh.closed.load(Ordering::Relaxed) <= p.k.as_ref().unwrap().closed() as u64, "never ahead of SELLER");
        if q == 1_000_010 { while sh.closed.load(Ordering::Relaxed) < 1_000_003 { assert!(t0.elapsed() < Duration::from_secs(5)); std::thread::sleep(Duration::from_millis(1)); } seen = 1; }
    }
    assert!(seen == 1 && p.k.as_ref().unwrap().closed() == 1_000_038 && sh.closed.load(Ordering::Relaxed) <= 1_000_004, "SELLER is through, SELLER2 stands: {} {}", p.k.as_ref().unwrap().closed(), sh.closed.load(Ordering::Relaxed));
    while sh.closed.load(Ordering::Relaxed) < 1_000_038 { assert!(t0.elapsed() < Duration::from_secs(8), "{}", sh.closed.load(Ordering::Relaxed)); p.tick(); std::thread::sleep(Duration::from_millis(1)); }
    // the run's end: SELLER2 answers with everything it was given
    let (a, b) = crossbeam_channel::bounded(1); assert!(p.msg(SIn::Finish2(a)), "SELLER stays");
    let j = b.recv_timeout(Duration::from_secs(5)).unwrap(); assert!(j["tx"] == 40 && j["closed"] == 39 && j["tries"]["other"] == 40 && j["holes"] == 0 && j["tap_drop"] == 0, "{j}");
    let _ = recs(&rx);
}

/// "sl2_state_y": "seller": SELLER2 starts from the running SELLER's records as they are, copied by SELLER's thread behind a slot; SELLER goes on with its own
#[test]
fn dip111_sl2_starts_from_sellers_records() {
    let _one = ACCT_TESTS.lock().unwrap_or_else(|e| e.into_inner());
    let (tx, rx) = crossbeam_channel::unbounded();
    let f = files("records");
    let (y, _) = f.sha("y.sl1s");
    let keys = keys_of(&f, "a.sl2m", "small.json", r#""sl2_grace_ms": 0, "sl2_grace2_ms": 0"#).replace(&y, "seller");
    let wl = |n: u64| { let mut wl = Wallets::new(1 << 10); for i in 1..=n { let g = wl.id(i * 7_919); let mut a = [0f32; sl::WSN]; a[0] = i as f32; *wl.mt(g) = sl::Ws::from_arr(&a); } wl };
    let (mut p, clock, sh) = pair_of(&f, &tx, |k| { let c = parse(&keys).unwrap(); assert!(c.errs.is_empty(), "{:?}", c.errs); k.set(c.k); });
    for q in 1_000_000..1_000_006u32 { clock.store(q as u64, Ordering::Relaxed); assert!(p.msg(empty(q))); p.tick(); std::thread::sleep(Duration::from_millis(20)); }
    assert!(!sh.ready.load(Ordering::Relaxed) && recs(&rx).iter().any(|r| r["what"] == "state_y" && r["err"].as_str().is_some_and(|e| e.contains("has no records yet"))), "said, and asked for again");
    p.k.as_mut().unwrap().b = Some(sb::Both::new(Core::new(None, wl(123), &[], true), None, sb::Keys::default()));
    let t0 = Instant::now(); let mut q = 1_000_006u32;
    while !sh.ready.load(Ordering::Relaxed) { assert!(t0.elapsed() < Duration::from_secs(8)); clock.store(q as u64, Ordering::Relaxed); assert!(p.msg(empty(q))); p.tick(); q += 1; std::thread::sleep(Duration::from_millis(50)); }
    let r = recs(&rx); let s = r.iter().find(|r| r["what"] == "start").unwrap();
    assert!(s["ok"] == true && s["wallets"] == 123 && s["state_y"] == "seller" && s["slot_y"].as_u64().unwrap() >= 1_000_004 && s["gap_h_y"].as_f64().unwrap() < 0.01, "{s}");
    assert!(p.k.as_ref().unwrap().b.as_ref().unwrap().y.w.len() == 123, "SELLER keeps its own");
}

/// a full queue to SELLER2's thread: SELLER goes on, what was lost is counted and SELLER2 forgets the coins (a hole); the control words are never lost
#[test]
fn dip111_sl2_a_full_queue_is_a_hole() {
    let _one = ACCT_TESTS.lock().unwrap_or_else(|e| e.into_inner());
    let (tx, _rx) = crossbeam_channel::unbounded();
    let f = files("full");
    let (mut p, clock, sh) = pair_of(&f, &tx, |k| k.nap = (1_000_002, 2_000));
    first(&mut p, &clock, &sh, 1_000_000);
    for q in 1_000_001..1_000_004u32 { clock.store(q as u64, Ordering::Relaxed); assert!(p.msg(empty(q))); p.tick(); }
    let t0 = Instant::now(); while sh.closed.load(Ordering::Relaxed) < 1_000_001 { assert!(t0.elapsed() < Duration::from_secs(5)); std::thread::sleep(Duration::from_millis(1)); }
    for _ in 0..Q_TWO + 500 { assert!(p.msg(empty(1_000_003))); }
    assert!(sh.tap_drop.load(Ordering::Relaxed) >= 400 && p.k.as_ref().unwrap().json()["tx"].as_u64().unwrap() >= Q_TWO as u64 + 504);
    let k = parse(&keys_of(&f, "a.sl2m", "small.json", r#""sl2_log_mb": 7, "sl2_grace_ms": 0, "sl2_grace2_ms": 0"#)).unwrap().k;
    assert!(p.msg(SIn::Set2(Box::new(k))));
    for q in 1_000_004..1_000_010u32 { clock.store(q as u64, Ordering::Relaxed); std::thread::sleep(Duration::from_millis(400)); assert!(p.msg(empty(q))); p.tick(); }
    let (a, b) = crossbeam_channel::bounded(1); assert!(p.msg(SIn::Finish2(a)));
    let j = b.recv_timeout(Duration::from_secs(5)).unwrap(); assert!(j["holes"].as_u64().unwrap() >= 1 && j["log_mb"]["a_day"] == 7.0, "{j}");
    // the run ends while a word still waits for room: it goes first
    let (mut p, clock, sh) = pair_of(&f, &tx, |k| k.nap = (1_000_002, 600));
    first(&mut p, &clock, &sh, 1_000_000);
    for q in 1_000_001..1_000_004u32 { clock.store(q as u64, Ordering::Relaxed); assert!(p.msg(empty(q))); p.tick(); }
    for _ in 0..Q_TWO + 500 { assert!(p.msg(empty(1_000_003))); }
    let k = parse(&keys_of(&f, "a.sl2m", "small.json", r#""sl2_log_mb": 7, "sl2_grace_ms": 0, "sl2_grace2_ms": 0"#)).unwrap().k; assert!(p.msg(SIn::Set2(Box::new(k))));
    let (a, b) = crossbeam_channel::bounded(1); assert!(p.msg(SIn::Finish2(a))); let j = b.recv_timeout(Duration::from_secs(5)).unwrap(); assert_eq!(j["log_mb"]["a_day"], 7.0, "{j}");
}

/// a panic in SELLER2's part ends SELLER2 alone: SELLER goes on, the main loop says it once and stops feeding it
#[test]
fn dip111_sl2_dies_alone() {
    let (tx, rx) = crossbeam_channel::unbounded();
    let f = files("dies");
    let _acct = ACCT_TESTS.lock().unwrap_or_else(|e| e.into_inner());
    let (mut p, clock, sh) = pair_of(&f, &tx, |k| k.panic_at = 1_000_005);
    let t0 = Instant::now();
    first(&mut p, &clock, &sh, 1_000_000);
    for q in 1_000_001..1_000_012u32 { clock.store(q as u64, Ordering::Relaxed); assert!(p.msg(empty(q))); p.tick(); if q == 1_000_008 { while !sh.dead.load(Ordering::Relaxed) { assert!(t0.elapsed() < Duration::from_secs(5)); std::thread::sleep(Duration::from_millis(1)); } } }
    assert!(p.k.as_ref().unwrap().closed() == 1_000_010 && !sh.ready.load(Ordering::Relaxed));
    let r = recs(&rx); assert_eq!(r.iter().filter(|r| r["ev"] == "sl2_file" && r["what"] == "arm died" && r["err"] == "asked for by a test").count(), 1, "{r:?}");
    let (a, b) = crossbeam_channel::bounded(1); assert!(p.msg(SIn::Finish2(a)) && b.recv().unwrap()["err"] == "it died", "SELLER stays");
    // the main loop's side
    let (mut p, rx) = engine(&[]);
    p.sl2.no_threads = false; p.sl2_apply(parse(r#"{"sl2": "log"}"#), "t"); recs(&rx);
    p.sl2.sh.dead.store(true, Ordering::Relaxed); p.sl2_tick(); p.sl2_tick();
    assert!(p.sl2.dead && p.sl2.tap.is_none() && !arbx::feeds::try_tap_on() && recs(&rx).iter().filter(|r| r["what"] == "thread died").count() == 1 && p.sl2_finish().unwrap()["dead"] == true);
}
