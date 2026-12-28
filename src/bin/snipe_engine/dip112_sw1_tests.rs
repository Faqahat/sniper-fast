// =====================================================================================================================
// dip112 engine tests: THE SWEEP ARM "sw1", names, paper and log (ps113_sw1.rs, ps113_keys.rs; its pure core's own tests: src/sweep/*; the tapes: src/bin/sweep_replay.rs)
//  * the keys, the defaults, refusals, misspelled keys, a half-written file
//  * the files: sha256, age, another kind: refused aloud, the old one stays; a swap between two slots; its own save as the start file
//  * the kernel without a thread: the slot clock, the names for the main loop, holes, warming up, the records and what stands in them, the paper and the main loop's facts
//  * THE GOLDEN: absent / off = the engine without the key; log = the same once its own records are cut, with SELLER off and with SELLER on log
//  * the threads: every order of switching the three arms; a full queue; a panic ends SWEEP alone
// =====================================================================================================================
use super::super::dip26_tests::golden_pass;
use super::super::dip65_tests::{ctl_file, cut_key, norm_wall, ra_digest, ra_flags, CTL_R124ISH};
use super::super::ps111_sl2::dip111_sl2_tests::{at, recs, w, Coin, Files, H, MS, S, USER};
use super::*;
use arbx::dip::TradeEvent;
use arbx::feeds::ExecInfo;
use arbx::seller::two::load::{GW_FALSE, GW_TRUE};
use arbx::seller_live::OFF;
use arbx::sweep::{model, rec::Ev};

type POut = pslive::Out;
pub fn parse(j: &str) -> CtlW { ctl_parse(j.as_bytes(), &KeysW::default(), S).unwrap() }

/// a small model file: the chance 0.5 up to `age` slots old, else 0.018; the worth `v` for the coin's biggest holder (input 29 "rank" 0; over 5 = named), 1 for the others
pub fn model_bytes(name: &str, age: f64, v: f64) -> Vec<u8> {
    let node = |v: f64, cut: f64, f: u16, l: u16, r: u16, fl: u16| { let mut b = Vec::new(); b.extend(v.to_le_bytes()); b.extend(cut.to_le_bytes()); for x in [f, l, r, fl] { b.extend(x.to_le_bytes()); } b };
    let h = serde_json::json!({"name": name, "inputs": model::INPUTS.to_vec(), "h": {"base": -3.0, "trees": 1, "nodes": 3}, "v": {"base": 0.0, "trees": 1, "nodes": 3}, "patterns": 3, "tries": 5, "sub": 2, "rule": {"h": 0.02, "v": 5.0, "late": 1, "quiet": 1, "cap": 6}, "slot": 990_000, "trained_on": "a test"});
    let h = serde_json::to_vec(&h).unwrap();
    let mut b = model::MAGIC.to_vec(); b.extend((h.len() as u32).to_le_bytes()); b.extend(&h);
    b.extend(0u32.to_le_bytes()); b.extend(node(0.0, age, 1, 1, 2, 0)); b.extend(node(3.0, 0.0, 0, 0, 0, 1)); b.extend(node(-1.0, 0.0, 0, 0, 0, 1));
    b.extend(0u32.to_le_bytes()); b.extend(node(0.0, 0.5, 29, 1, 2, 0)); b.extend(node(v, 0.0, 0, 0, 0, 1)); b.extend(node(1.0, 0.0, 0, 0, 0, 1));
    // (tries at a half, three quarters of the slot and at its very start; one pattern buys nothing)
    b.extend([2u8, 0, 3]); b.extend([0u8, 1, 255, 0, 1]); for x in [0.5f64, 0.01, 0.75, 0.5, 0.9] { b.extend(x.to_le_bytes()); } for x in [0u16, 2] { b.extend(x.to_le_bytes()); }
    b
}
/// the sellers' records up to `slot`: 49 sellers of one sale each
fn start(f: &Files, n: &str, slot: u32) { let mut r = Recs::default(); for i in 1..50u64 { r.add(Ev { g: i * 7_919, m: i, s: slot - 60, f: 0.5, p: 0.01, a: 0.005, q: 1.0, kind: 0, gap: 3 }); } rec::save(&f.p(n), &r, slot, 0, serde_json::json!({})).unwrap(); }
pub fn files(tag: &str) -> Files { let f = Files::new(&format!("w{tag}")); f.put("a.sw1m", &model_bytes("A", 40.0, 9.0)); f.put("b.sw1m", &model_bytes("B", 40.0, 3.0)); start(&f, "s.sw1s", 999_000); f }
/// the control keys that name these files; `more`: further keys
pub fn keys_of(f: &Files, model: &str, more: &str) -> String {
    let q = |k: &str, n: &str| { let (p, s) = f.sha(n); format!(r#""{k}": "{p}", "{k}_sha256": "{s}""#) };
    format!(r#"{{"sw1": "log", {}, {}{}}}"#, q("sw1_model", model), q("sw1_state", "s.sw1s"), if more.is_empty() { String::new() } else { format!(", {more}") })
}
pub struct K { pub k: Box<Ker>, rx: crossbeam_channel::Receiver<POut>, pub r: Vec<serde_json::Value>, pub l: Vec<String> }
impl K {
    pub fn new(keys: &str) -> K {
        let (tx, rx) = crossbeam_channel::unbounded();
        let c = parse(keys); assert!(c.errs.is_empty(), "{:?}", c.errs);
        let mut k = Box::new(Ker::new(c.k, USER, S, tx, Arc::new(ShW::default()))); k.inline = true;
        K { k, rx, r: Vec::new(), l: Vec::new() }
    }
    pub fn pump(&mut self) { for o in self.rx.try_iter() { match o { POut::Rec(v) => self.r.push(v), POut::Line(l) => self.l.push(l) } } }
    pub fn of(&self, ev: &str) -> Vec<&serde_json::Value> { self.r.iter().filter(|r| r["ev"] == ev).collect() }
    pub fn n(&self, ev: &str) -> usize { self.of(ev).len() }
    pub fn set(&mut self, keys: &str) { let c = parse(keys); assert!(c.errs.is_empty(), "{:?}", c.errs); self.k.set(c.k); }
    /// slots a..=b with these coins, each slot closed in time
    pub fn play(&mut self, coins: &mut [Coin], a: u32, b: u32) { for s in a..=b { for (i, x) in coins.iter_mut().flat_map(|c| c.slot(s)).enumerate() { self.k.tx(&x, at(s, 5 + i as u64)); } self.k.tx(&empty_tx(s), at(s, 1)); self.k.tick(at(s, 60), s as u64); } self.pump(); }
}
fn empty_tx(q: u32) -> STx { STx { slot: q, idx: 1, fee: 1, cr: vec![], tr: vec![] } }

#[test]
fn dip112_sw1_keys() {
    let c = parse(r#"{"sl1": "live", "sl2": "log"}"#); assert_eq!((c.mode.clone(), c.any, c.errs.len(), &c.k), (Kv::Absent, false, 0, &KeysW::default()));
    assert_eq!(c.unset, MONEY.to_vec());
    // every key once, read and said back
    let all = [("sw1_model", r#""/a""#), ("sw1_state", r#""/b""#), ("sw1_state_from", r#""files""#), ("sw1_max_age_h", "3.5"), ("sw1_save", r#""/c""#), ("sw1_save_min", "5"), ("sw1_grace_ms", "20"), ("sw1_chance", "0.05"), ("sw1_worth", "-2.5"), ("sw1_late", "0"), ("sw1_quiet", "3"), ("sw1_cap", "9"), ("sw1_limit", "0.1"), ("sw1_share", "0.3"),
        ("sw1_size", "0.3"), ("sw1_loss", "0.7"), ("sw1_fees", "0.2"), ("sw1_buys", "12"), ("sw1_loss_from", r#""peak""#), ("sw1_tries", "5"), ("sw1_start_ms", "120"), ("sw1_gap_ms", "7"), ("sw1_cu_price", "9000"), ("sw1_gbx", "2"), ("sw1_plan_cell", r#""sl1""#), ("sw1_blocklist", r#""log""#), ("sw1_wait_ms", "30"), ("sw1_ra_look", r#""try""#), ("sw1_yield", r#""own""#), ("sw1_inflight", r#""wait""#), ("sw1_give_way", "3")];
    let sha = "ab".repeat(32); let j = format!(r#"{{"sw1": "log", "sw1_model_sha256": "{}", "sw1_state_sha256": "{sha}", "sw1_ours": ["{}"], {}}}"#, sha.to_uppercase(), b58(&w(9)), all.iter().map(|(k, v)| format!(r#""{k}": {v}"#)).collect::<Vec<_>>().join(", "));
    let c = parse(&j); assert!(c.errs.is_empty() && c.unset.is_empty() && c.mode == Kv::Val(M3::Log), "{:?}", c.errs);
    let s: BTreeMap<_, _> = c.k.state().into_iter().collect(); assert_eq!(s.len(), KEYS.len()); for (k, v) in all { assert_eq!(s[k].to_string(), v, "{k}"); } assert_eq!((s["sw1_model_sha256"].as_str(), s["sw1_ours"][0].as_str()), (Some(sha.as_str()), Some(b58(&w(9)).as_str())));
    // (what is said is what is read: the round trip keeps the keys; so does a value refused beside them)
    let back = serde_json::to_string(&s).unwrap(); assert_eq!(parse(&back).k, c.k);
    let was = c.k.clone();
    for (k, v) in [("sw1_model", "5"), ("sw1_model_sha256", r#""xy""#), ("sw1_state_from", r#""x""#), ("sw1_max_age_h", "0"), ("sw1_save_min", "0"), ("sw1_grace_ms", "201"), ("sw1_ours", r#"["x"]"#), ("sw1_chance", "0"), ("sw1_chance", r#""table""#), ("sw1_worth", "301"), ("sw1_late", "2"), ("sw1_quiet", "0"), ("sw1_cap", "61"), ("sw1_limit", "0.95"), ("sw1_share", "1"),
        ("sw1_size", "1.1"), ("sw1_size", r#""off""#), ("sw1_size", "0"), ("sw1_loss", "0"), ("sw1_loss", "true"), ("sw1_fees", "11"), ("sw1_buys", "0"), ("sw1_loss_from", "1"), ("sw1_tries", "0"), ("sw1_tries", "49"), ("sw1_start_ms", "401"), ("sw1_gbx", "3"), ("sw1_plan_cell", r#""sl2""#), ("sw1_blocklist", "1"), ("sw1_wait_ms", "201"), ("sw1_give_way", "14"), ("sw1_give_way", r#""no""#)] {
        let c = ctl_parse(format!(r#"{{"sw1": "log", "{k}": {v}}}"#).as_bytes(), &was, S).unwrap();
        assert_eq!((c.errs.len(), c.errs[0].0.as_str()), (1, k), "{k} {v}"); assert_eq!(c.k.state().into_iter().find(|x| x.0 == k), was.state().into_iter().find(|x| x.0 == k), "{k} {v}: the value in force stays");
        if MONEY.contains(&k) { assert!(c.unset.contains(&k), "a refused one is not written"); }
    }
    // "off" for the last three of the money keys, "model" for the rule's five
    let c = parse(r#"{"sw1_loss": "off", "sw1_fees": "off", "sw1_buys": "off", "sw1_chance": "model", "sw1_worth": "model", "sw1_late": "model", "sw1_quiet": "model", "sw1_cap": "model", "sw1_give_way": false}"#);
    assert_eq!((c.k.l.loss, c.k.l.fees, c.k.l.buys, c.k.chance, c.k.l.give_way, c.unset.clone(), c.errs.len()), (OFF, OFF, OFF, None, GW_FALSE, vec!["sw1_size"], 0)); assert_eq!(KeysW::default().l.give_way, GW_TRUE);
    let r = arbx::sweep::model::Rule { h: 0.02, v: 5.0, late: 1, quiet: 1, cap: 6 };
    let z = c.k.set(&r, S); assert_eq!((z.h, z.v, z.size, z.drop, z.share, z.late, z.quiet, z.cap), (0.02, 5.0, 490_000_000, 0.08, 0.501, 1, 1, 6)); let z = was.set(&r, 200_000_000); assert_eq!((z.h, z.v, z.size, z.late, z.quiet, z.cap), (0.05, -2.5, 200_000_000, 0, 3, 9), "the keys win; the run's cap wins over the size");
    // no mode, an unknown key, a file cut short, a run with a smaller cap
    let c = ctl_parse(br#"{"sw1": "lve", "sw1_typo": 1}"#, &was, S).unwrap(); assert_eq!((c.mode, c.errs.len()), (Kv::Bad, 2)); assert!(ctl_parse(br#"{"sw1": "#, &was, S).is_err() && ctl_parse(b"[]", &was, S).is_err());
    assert_eq!(ctl_parse(b"{}", &was, 100_000_000).unwrap().k.size, 0.1);
}

/// a wrong hash, another kind, too old, not there: refused aloud and once, the old model stays; a good one takes over between two slots
#[test]
fn dip112_sw1_files() {
    let f = files("files");
    let mut c = K::new(&keys_of(&f, "a.sw1m", "")); assert!(!c.k.ready());
    let mut coin = [Coin::new(w(0x71), 1_000_002, 0)];
    c.play(&mut coin, 1_000_000, 1_000_010); assert!(c.k.ready() && c.k.sh.ready.load(Ordering::Relaxed));
    let r = c.of("sw1_file"); let m = r.iter().find(|r| r["what"] == "model").unwrap(); let s = r.iter().find(|r| r["what"] == "start").unwrap();
    assert!(m["ok"] == true && m["name"] == "A" && m["trees"] == 2 && m["rule"]["v"] == 5.0 && s["sales"] == 49 && s["wallets"] == 49 && s["slot"] == 999_000 && s["from"] == "control file", "{m} {s}");
    assert_eq!(c.k.sh.warm.load(Ordering::Relaxed), 1_000_000 + WARM as u64);
    let named = |c: &K, a: u32, b: u32| c.of("sw1_pick").iter().filter(|p| (a..=b).contains(&(p["slot"].as_u64().unwrap() as u32))).count();
    assert!(named(&c, 0, u32::MAX) > 3);
    // WRONG HASH: said once, the old one stays and names on
    let good = f.sha("a.sw1m"); let bad = keys_of(&f, "a.sw1m", "").replace(&good.1, &"00".repeat(32));
    c.set(&bad); c.play(&mut coin, 1_000_011, 1_000_014); let e: Vec<_> = c.of("sw1_file").into_iter().filter(|r| r["ok"] == false).cloned().collect(); assert!(e.len() == 1 && e[0]["what"] == "model" && e[0]["err"].as_str().unwrap().contains("the control file says 000000000000"), "{e:?}");
    assert!(c.k.m.as_ref().unwrap().0.name == "A" && named(&c, 1_000_014, 1_000_016) >= 2 && c.l.iter().any(|l| l.contains("NOT loaded") && l.contains("the old one stays")) && c.k.json()["err"]["model"].is_string());
    // the file in force is asked for again: it never left, and that is said (the switch script waits for it)
    c.set(&keys_of(&f, "a.sw1m", "")); c.play(&mut coin, 1_000_015, 1_000_016); assert!(c.l.iter().any(|l| l.contains("is in force again")) && c.k.json()["err"].as_object().unwrap().is_empty());
    // another kind of file, one that is cut, one that is not there
    f.put("x.sw1m", b"SL2M\x01\0\0\0 more"); let b = std::fs::read(f.p("a.sw1m")).unwrap(); f.put("y.sw1m", &b[..b.len() - 3]);
    for (n, w) in [("x.sw1m", "not an SW1M"), ("y.sw1m", "too early")] { c.set(&keys_of(&f, n, "")); let t = c.k.closed + 2; c.play(&mut coin, t, t + 1); assert!(c.of("sw1_file").last().unwrap()["err"].as_str().unwrap().contains(w)); assert_eq!(c.k.m.as_ref().unwrap().0.name, "A"); }
    c.set(&keys_of(&f, "a.sw1m", "").replace("a.sw1m", "gone")); let t = c.k.closed + 2; c.play(&mut coin, t, t + 1); assert!(c.of("sw1_file").last().unwrap()["err"].as_str().unwrap().contains("No such file"));
    // A SWAP: from the next slot on the new one's word (B pays nobody 5)
    let t = c.k.closed + 2; c.set(&keys_of(&f, "b.sw1m", "")); c.play(&mut coin, t, t + 5);
    assert!(c.k.m.as_ref().unwrap().0.name == "B" && c.k.n.swaps == 1 && named(&c, t + 3, t + 9) == 0 && c.k.ready() && c.k.n.holes == 0, "{} {:?}", named(&c, t + 3, t + 9), c.of("sw1_pick").last());
    let r = c.of("sw1_file"); assert_eq!(r.last().unwrap()["was"], good.1);
    // B with a bar of its own: names again, by a key, hot
    c.set(&keys_of(&f, "b.sw1m", r#""sw1_worth": 2.9, "sw1_size": 0.2"#)); c.play(&mut coin, t + 6, t + 9); let p = c.of("sw1_pick").last().unwrap().to_owned().clone(); assert!(p["bars"][1] == 2.9f32 && p["size"] == 0.2 && p["model"] == f.sha("b.sw1m").1[..8], "{p}");
    // another start file while it runs: said, it counts from the next start of the arm
    start(&f, "s2.sw1s", 999_500); c.set(&keys_of(&f, "b.sw1m", "").replace("s.sw1s", "s2.sw1s").replace(&f.sha("s.sw1s").1, &f.sha("s2.sw1s").1)); c.play(&mut coin, t + 10, t + 11); assert!(c.l.iter().any(|l| l.contains("it counts from the next start of the arm")) && c.k.c.as_ref().unwrap().recs.len() >= 49);

    // ---- no start: too old, ahead of the chain, no key; without a model the records wait
    let mut c = K::new(&keys_of(&f, "a.sw1m", r#""sw1_max_age_h": 0.1"#)); c.play(&mut [], 1_003_000, 1_003_003); assert!(!c.k.ready() && c.of("sw1_file").last().unwrap()["err"].as_str().unwrap().contains("h old") && !c.k.sh.ready.load(Ordering::Relaxed));
    let mut c = K::new(&keys_of(&f, "a.sw1m", "")); c.play(&mut [], 900_000, 900_003); assert!(!c.k.ready() && c.of("sw1_file").last().unwrap()["err"].as_str().unwrap().contains("ahead of the chain"));
    let mut c = K::new(r#"{"sw1": "log"}"#); c.play(&mut [Coin::new(w(0x71), 1_000_002, 0)], 1_000_000, 1_000_012); assert!(!c.k.ready() && c.n("sw1_pick") == 0 && c.of("sw1_file").iter().map(|r| r["what"].as_str().unwrap()).collect::<Vec<_>>() == ["model", "state"]);
    // over 2 h old: taken, with a clear warning, and every status line says it
    let mut c = K::new(&keys_of(&f, "a.sw1m", "")); c.play(&mut [], 1_060_000, 1_060_002); assert!(c.k.ready() && c.l.iter().any(|l| l.contains("SW1 WARNING: THE START FILE IS 3.7 h OLD")), "{:?}", c.l);
    c.k.tick(at(1_060_300, 0) + 61 * S, 1_060_300); c.pump(); assert!(c.l.iter().any(|l| l.contains("(OVER 2 h)")));
}

/// THE NAMES FOR THE MAIN LOOP: only while it wants them (live), best first, for the slot after next, with his balance and the moment slot s-1 began; a name that is late is no offer;
/// what stands in a record can be scored again
#[test]
fn dip112_sw1_names_for_the_main_loop() {
    let f = files("names");
    let mut c = K::new(&keys_of(&f, "a.sw1m", "")); let mut coins = [Coin::new(w(0x71), 1_000_002, 0), Coin::new(w(0x72), 1_000_004, 0)];
    c.play(&mut coins, 1_000_000, 1_000_020); assert!(c.n("sw1_pick") > 10 && c.k.sh.n_picks.load(Ordering::Relaxed) == 0, "nobody asked");
    c.k.sh.want.store(true, Ordering::Release); c.play(&mut coins, 1_000_021, 1_000_021);
    let g = std::mem::take(&mut *c.k.sh.picks.lock().unwrap()); c.k.sh.n_picks.store(0, Ordering::Release); assert_eq!(g.len(), 1);
    // (played slot 21: slot 20 is over; the names are for 22, slot 21 began with its first tx)
    let (v, t) = &g[0]; assert!(v.len() == 2 && v.iter().all(|p| p.r.s == 1_000_022 && !p.late) && *t == at(1_000_021, 1).min(at(1_000_021, 5)), "{} {t}", v[0].r.s);
    let p = &v[0]; assert!(p.r.holder == H && p.real.is_some_and(|r| r.0 == w(0xAA) && r.1 > 0) && p.b_max() == (p.real.unwrap().1 as f64 * 0.501).floor() as u64 && (p.h, p.v) == (0.5, 9.0), "{p:?}");
    // its record: the row's 62 numbers, the balances, the bars; the model's word on those numbers is the same
    let r = c.of("sw1_pick").into_iter().find(|r| r["slot"] == 1_000_022 && r["mint"] == b58(&p.r.mint)).unwrap().clone();
    assert!(r["holder"] == b58(&H) && r["nth"] == 0 && r["of"] == 2 && r["real"] == p.real.unwrap().1 && r["b"] == p.b_max() && r["acct"] == b58(&w(0xAA)) && r["named_late"] == false && r["warm"] == false, "{r}");
    let b = base64::engine::general_purpose::STANDARD_NO_PAD.decode(r["x"].as_str().unwrap()).unwrap(); let mut x = [0f32; NF]; for (o, c) in x.iter_mut().zip(b.chunks_exact(4)) { *o = f32::from_le_bytes(c.try_into().unwrap()); }
    assert!(x.iter().zip(&p.r.x).all(|(a, b)| a.to_bits() == b.to_bits()) && c.k.m.as_ref().unwrap().0.both(&x) == (0.5, 9.0));
    // a main loop that stands still: what is older than the slot at hand is dropped
    c.play(&mut coins, 1_000_022, 1_000_030); assert_eq!((c.k.sh.n_picks.load(Ordering::Relaxed), c.k.sh.picks.lock().unwrap()[0].0[0].r.s), (2, 1_000_030));
    c.k.sh.picks.lock().unwrap().clear(); c.k.sh.n_picks.store(0, Ordering::Release);
    // LATE: our clock stands two slots on when a slot is closed: said, no offer
    let n = c.n("sw1_pick"); c.k.tx(&empty_tx(1_000_033), at(1_000_033, 1)); c.k.tick(at(1_000_033, 60), 1_000_033); c.pump(); assert!(c.n("sw1_pick") > n && c.k.sh.n_picks.load(Ordering::Relaxed) == 1 && c.k.n.closed_late > 0);
    assert!(c.of("sw1_pick")[n..].iter().any(|r| r["named_late"] == true));
    // an account that is empty by the chain is "not known", as one we never saw: the record says so and it is counted
    { let mut c = K::new(&keys_of(&f, "a.sw1m", "")); let mut o = [Coin::new(w(0x71), 1_000_002, 0)]; c.play(&mut o, 1_000_000, 1_000_012); let nil = |c: &K| c.of("sw1_pick").iter().filter(|p| p["real"].is_null()).count(); let n0 = nil(&c); assert!(c.k.n.no_balance == n0 as u64 && c.of("sw1_pick").last().unwrap()["real"].as_u64() > Some(0), "{n0} {} {}", c.k.n.no_balance, c.of("sw1_pick").last().unwrap());
      let s = c.k.closed; c.k.real.note(s, &w(0x71), &H, Some((w(0xAA), 0))); c.play(&mut o, 1_000_013, 1_000_016); let n = nil(&c); assert!(n > n0 && c.k.n.no_balance == n as u64, "{n} {n0} {}", c.k.n.no_balance); }
    // our own wallet, and a further one of ours, are never named
    let mut c = K::new(&keys_of(&f, "a.sw1m", &format!(r#""sw1_ours": ["{}"]"#, b58(&H)))); c.play(&mut [Coin::new(w(0x71), 1_000_002, 0)], 1_000_000, 1_000_020); assert!(c.n("sw1_pick") > 5 && c.of("sw1_pick").iter().all(|p| p["holder"] != b58(&H)));
}

/// a slot is over 10 ms after the first tx of a later one, or when our clock stands two slots on; a gap in what it saw is a hole: coins forgotten, records kept, a hundred slots without an offer
#[test]
fn dip112_sw1_clock_and_holes() {
    let f = files("clock");
    let mut c = K::new(&keys_of(&f, "a.sw1m", "")); let mut coins = [Coin::new(w(0x71), 1_000_002, 0)];
    c.play(&mut coins, 1_000_000, 1_000_020);
    let z = 1_000_021; for x in coins[0].slot(z) { c.k.tx(&x, at(z, 5)); } c.k.tx(&empty_tx(z), at(z, 7)); c.k.tick(at(z, 16), 1_000_021); assert_eq!(c.k.closed, 1_000_019); c.k.tick(at(z, 17), 1_000_021); assert_eq!(c.k.closed, 1_000_020, "10 ms behind the first tx of a later one");
    c.k.tick(at(1_000_022, 1), 1_000_022); assert_eq!((c.k.closed, c.k.n.forced), (1_000_020, 0)); c.k.tick(at(1_000_023, 1), 1_000_023); assert_eq!((c.k.closed, c.k.n.forced), (1_000_021, 1), "no later tx: two slots on");
    // a tx of a slot that cannot be: left out
    c.k.tx(&empty_tx(1_009_000), at(1_000_023, 2)); assert_eq!((c.k.n.bad_slot, c.k.n.holes), (1, 0));
    // HOLES: txs dropped at a full queue; no trade for 25 slots
    let coins0 = c.k.c.as_ref().unwrap().coins(); assert_eq!(coins0, 1); let sales = c.k.c.as_ref().unwrap().recs.len();
    c.k.sh.tap_drop.store(3, Ordering::Relaxed); c.k.tx(&empty_tx(1_000_023), at(1_000_023, 3)); c.k.tick(at(1_000_023, 20), 1_000_023); c.pump();
    assert_eq!((c.k.n.holes, c.k.c.as_ref().unwrap().coins(), c.k.c.as_ref().unwrap().recs.len(), c.k.sh.warm.load(Ordering::Relaxed)), (1, 0, sales, 1_000_023 + WARM as u64)); assert!(c.of("sw1_file").last().unwrap()["why"] == "txs dropped at a full queue");
    c.k.tx(&empty_tx(1_000_060), at(1_000_060, 3)); c.k.tick(at(1_000_060, 20), 1_000_060); c.pump(); assert_eq!((c.k.n.holes, c.k.sh.warm.load(Ordering::Relaxed)), (2, 1_000_060 + WARM as u64));
    // the coin born before the hole is not trusted any more; a new one is
    let n = c.n("sw1_pick"); c.play(&mut coins, 1_000_061, 1_000_090); assert_eq!(c.n("sw1_pick"), n); c.play(&mut [Coin::new(w(0x73), 1_000_092, 0)], 1_000_091, 1_000_110); assert!(c.n("sw1_pick") > n);
    assert!(c.of("sw1_pick").last().unwrap()["warm"] == false); c.play(&mut [Coin::new(w(0x74), 1_000_160, 0)], 1_000_111, 1_000_170); assert_eq!(c.of("sw1_pick").last().unwrap()["warm"], true);
}

/// THE PAPER: told 8 slots later, once every slot of the hold is over; one coin a slot, one position; what the main loop knew: a window of T2 / RA / BOTH on the coin, a position of
/// another arm, SELLER's slot while SELLER is live; his sale in the slot before
#[test]
fn dip112_sw1_paper_and_the_facts() {
    let f = files("paper");
    let run = |facts: &dyn Fn(&ShW, u32), n1: Option<Vec<Pk>>| {
        let mut c = K::new(&keys_of(&f, "a.sw1m", "")); let s1 = Arc::new(Sh1::default()); if let Some(v) = n1 { s1.names.lock().unwrap().push_back((1_000_010, v.iter().map(sl::id8).collect())); *c.k.sh.sl1.lock().unwrap() = Some(s1); }
        // (both coins born in the same slot: from 1_000_005 on both are named; he sells in 1_000_010)
        let mut coins = [Coin::new(w(0x71), 1_000_002, 1_000_010), Coin::new(w(0x72), 1_000_002, 1_000_010)];
        for s in 1_000_000..=1_000_022 { facts(&c.k.sh, s); c.play(&mut coins, s, s); } c
    };
    let of = |c: &K, s: u32| c.of("sw1_would").into_iter().filter(|r| r["slot"] == s).map(|r| (r["mint"].as_str().unwrap() == b58(&w(0x71)), r["why"].as_str().unwrap_or("tried").to_string())).collect::<Vec<_>>();
    let s = 1_000_010u32;
    let c = run(&|_, _| {}, None); let y = of(&c, s); assert_eq!((y.len(), y[1].1.as_str()), (2, "other coin")); assert!(y[0].1 == "tried" || y[0].1 == "position", "{y:?}");
    let t0 = c.of("sw1_would").into_iter().find(|r| r["slot"] == s).unwrap().clone(); assert!(t0["sold"][1].as_f64().unwrap() > 0.9 && t0["sold"][0] == 0.0 && t0["f"].as_f64().unwrap() > 0.0 && t0["draw"].is_object() && t0["net"].is_array() && t0["txs"][0].as_u64().unwrap() >= 90, "{t0}");
    assert!(c.k.b.waiting() > 0 && !c.of("sw1_would").iter().any(|r| r["slot"].as_u64().unwrap() > 1_000_014), "told once slot s + 1 + 6 is over");
    // his sale in s-1: he is still named for 11 if anything is left; nothing would go out
    assert!(of(&c, s + 1).iter().all(|x| x.1 != "tried"), "{:?}", of(&c, s + 1));
    // a window of T2's on the first coin when slot 1_000_009 began: the slot's second coin takes its place
    let id = |k: u8| sl::id8(&w(k)); let a = y[0].0; let (first, other) = if a { (0x71u8, 0x72u8) } else { (0x72, 0x71) };
    let c = run(&|h, q| h.fact_put(SlotFact { slot: q as u64, armed: if q == s - 1 { vec![id(first)] } else { vec![] }, pos: false, sl1_live: false }), None); let y = of(&c, s); assert!(y[0].1 == "window" && y[1].1 != "other coin" && (y[1].0 == (other == 0x71)), "{y:?}"); assert!(c.of("sw1_would").iter().any(|r| r["slot"] == s && r["window"] == true));
    // a position of another arm over slot s
    let c = run(&|h, q| h.fact_put(SlotFact { slot: q as u64, armed: vec![], pos: q == s, sl1_live: false }), None); assert_eq!(of(&c, s)[0].1, "position"); assert!(c.of("sw1_would").iter().any(|r| r["position"] == true));
    // SELLER's slot: only while SELLER is live; a pick of its is marked either way
    let live = |l: bool| move |h: &ShW, q: u32| h.fact_put(SlotFact { slot: q as u64, armed: vec![], pos: false, sl1_live: l });
    let c = run(&live(true), Some(vec![w(first)])); let y = of(&c, s); assert_eq!((y[0].1.as_str(), y[1].1.as_str()), ("seller", "other coin")); let r: Vec<_> = c.of("sw1_would").into_iter().filter(|r| r["slot"] == s).collect(); assert!(r[0]["sl1_pick"] == true && r[0]["sl1_live"] == true && r[0]["sl1_slot"] == true && r[1].get("sl1_pick").is_none() && c.k.n.sl1_picks == 1);
    let c = run(&live(false), Some(vec![w(first)])); let y = of(&c, s); assert!(y[0].1 == "tried" || y[0].1 == "position", "SELLER at log keeps nobody out: {y:?}"); assert!(c.of("sw1_would").iter().any(|r| r["slot"] == s && r["sl1_pick"] == true && r.get("sl1_live").is_none()));
    // the status line and the run's end: the same sums
    let mut c = c; let j = c.k.json(); let last = c.of("sw1_would").last().unwrap()["net"][0].as_f64().unwrap(); assert!((j["paper"]["net"].as_f64().unwrap() - last).abs() < 1e-4 && j["names"]["tried"].as_u64().unwrap() > 0 && j["names"]["waiting"].as_u64().unwrap() > 0, "{j}");
    c.k.tick(at(1_000_022, 0) + 200 * S, 1_000_022); c.pump(); assert!(c.n("sw1_status") == 1 && c.l.iter().any(|l| l.starts_with("SW1 status: LOG | ")), "{:?}", c.l.last());
}

/// the arm's own save: whole, with the slot it goes up to; an arm started from it has the same records; the newest of the two is taken; a damaged one is said
#[test]
fn dip112_sw1_save_and_load() {
    let f = files("save"); let more = format!(r#""sw1_save": "{}", "sw1_save_min": 1"#, f.p("kept"));
    let mut c = K::new(&keys_of(&f, "a.sw1m", &more)); c.play(&mut [Coin::new(w(0x71), 1_000_002, 1_000_020)], 1_000_000, 1_000_290);
    let s: Vec<_> = c.of("sw1_file").into_iter().filter(|r| r["what"] == "saved").cloned().collect(); assert!(s.len() == 1 && s[0]["ok"] == true && s[0]["sales"].as_u64().unwrap() > 49, "a minute = 278 slots: {s:?}");
    let j = c.k.finish(); c.pump(); assert!(j["ready"] == true && c.of("sw1_file").last().unwrap()["slot"] == 1_000_289, "{j}");
    let (r, h) = rec::parse(&std::fs::read(f.p("kept.sw1s")).unwrap()).unwrap(); assert_eq!((r.len(), h.slot), (c.k.c.as_ref().unwrap().recs.len(), 1_000_289));
    let go = |more: &str, at_: u32| { let mut d = K::new(&keys_of(&f, "a.sw1m", more)); d.play(&mut [], at_, at_ + 2); let r = d.of("sw1_file").into_iter().find(|r| r["what"] == "start").cloned().unwrap_or_default(); (d, r) };
    let (d, r) = go(&more, 1_000_300); assert!(r["from"] == "own save" && r["slot"] == 1_000_289 && d.k.c.as_ref().unwrap().recs.len() == c.k.c.as_ref().unwrap().recs.len(), "{r}");
    let (_, r) = go(&format!(r#"{more}, "sw1_state_from": "files""#), 1_000_300); assert_eq!((r["from"].as_str(), r["slot"].as_u64()), (Some("control file"), Some(999_000)));
    // the control file's is the newer one
    start(&f, "s.sw1s", 1_000_295); let (_, r) = go(&more, 1_000_300); assert_eq!((r["from"].as_str(), r["slot"].as_u64()), (Some("control file"), Some(1_000_295))); start(&f, "s.sw1s", 999_000);
    // a save that was cut short: said, the control file's
    let b = std::fs::read(f.p("kept.sw1s")).unwrap(); std::fs::write(f.p("kept.sw1s"), &b[..b.len() - 1]).unwrap();
    let (d, r) = go(&more, 1_000_300); assert!(r["from"] == "control file" && r["slot"] == 999_000 && d.l.iter().any(|l| l.contains("its own save is NOT taken")), "{r}");
    std::fs::write(f.p("kept.json"), "{").unwrap(); let (_, r) = go(&more, 1_000_300); assert_eq!(r["from"], "control file");
    // no start file in the control file: its own save is enough
    let _ = c.k.finish(); let k = { let mut j: serde_json::Value = serde_json::from_str(&keys_of(&f, "a.sw1m", &more)).unwrap(); for x in ["sw1_state", "sw1_state_sha256"] { j.as_object_mut().unwrap().remove(x); } j.to_string() };
    let mut d = K::new(&k); d.play(&mut [], 1_000_300, 1_000_302); assert!(d.k.ready(), "{:?}", d.l);
}

fn engine(extra: &[&str]) -> (PsLive, crossbeam_channel::Receiver<POut>) {
    let mut a: Vec<String> = ["snipe_engine", "--dip", "--live", "--presend-shadow", "--presend-live", "--presend-live-routes", "default=helius-ps", "--presend-live-size-sol", "0.4"].iter().map(|s| s.to_string()).collect();
    a.extend(extra.iter().map(|s| s.to_string()));
    let cfg = Cfg::from_argv(&a, &arbx::presend::Params::default(), true, S).unwrap().unwrap();
    let (p, _atx, orx) = PsLive::for_test(cfg, USER);
    recs(&orx);
    (p, orx)
}
fn buy(s: u64) -> ExecInfo { ExecInfo { index: s, fee: 5_000, ok: true, trades: vec![TradeEvent { mint: w(0x41), user: w(4), buy: true, sol: S, tok: 1_000, vsol: 32 * S, vtok: (sl::KC / 32e9) as u64, fbps: 95, cbps: 30 }], creates: vec![], mayhem: false } }
fn sl1_ctl(m: &str) -> std::result::Result<super::super::ps100_sl1::Ctl, String> { super::super::ps100_sl1::ctl_parse(format!(r#"{{"sl1": "{m}", "sl1_model": "/nonexistent/m"}}"#).as_bytes(), &Default::default(), S) }
fn sl2_ctl(m: &str) -> std::result::Result<super::super::ps111_sl2::Ctl2, String> { super::super::ps111_sl2::ctl_parse(format!(r#"{{"sl2": "{m}"}}"#).as_bytes(), &Default::default(), S) }
fn set(p: &mut PsLive, j: &str) { let k = p.sw1.k.clone(); p.sw1_apply(ctl_parse(j.as_bytes(), &k, S), "t"); }

/// absent / off: nothing at all; every change one line old -> new; a bad file changes nothing and is said; the thread gets the keys
#[test]
fn dip112_sw1_modes_and_changes() {
    let _acct = ACCT_TESTS.lock().unwrap_or_else(|e| e.into_inner());
    let (mut p, rx) = engine(&[]);
    set(&mut p, r#"{"sl1": "off"}"#); set(&mut p, r#"{"sw1": "off", "sw1_size": 0.2}"#); set(&mut p, "{");
    assert!(!p.sw1.used && p.sw1.tap.is_none() && recs(&rx).is_empty() && p.sw1_fs().is_none() && p.sw1_finish().is_none());
    set(&mut p, r#"{"sw1": "log", "sw1_worth": 3}"#);
    let r = recs(&rx); assert!(p.sw1.tap.is_some() && r.len() == 1 && r[0]["ev"] == "presend_live_ledger_mode" && r[0]["dip112"]["sw1"] == "log" && r[0]["was"]["dip112"]["sw1"] == "off" && r[0]["was"]["dip112"]["sw1_worth"] == "model", "{r:?}");
    for (j, k, was, now) in [(r#"{"sw1": "log", "sw1_worth": 4}"#, "sw1_worth", serde_json::json!(3.0), serde_json::json!(4.0)), (r#"{"sw1": "log"}"#, "sw1_worth", serde_json::json!(4.0), serde_json::json!("model")), (r#"{"sw1": "log", "sw1_gbx": 2}"#, "sw1_gbx", serde_json::json!(0), serde_json::json!(2))] {
        set(&mut p, j); let r = recs(&rx); assert!(r.len() == 1 && r[0]["dip112"][k] == now && r[0]["was"]["dip112"][k] == was && r[0]["dip112"].as_object().unwrap().len() == 1, "{r:?}");
    }
    // the same file again: silent; one that is half written: said, nothing changes; a word that is no mode: what runs goes on
    set(&mut p, r#"{"sw1": "log", "sw1_gbx": 2}"#); assert!(recs(&rx).is_empty()); let k0 = p.sw1.k.clone();
    set(&mut p, r#"{"sw1": "off", "sw1_gb"#); let r = recs(&rx); assert!(r.len() == 1 && r[0]["ok"] == false && r[0]["key"] == "the file" && p.sw1.k == k0 && p.sw1.mode == M3::Log);
    set(&mut p, r#"{"sw1": "yes", "sw1_gbx": 2}"#); assert!(p.sw1.mode == M3::Log && p.sw1.ctl_errors == 2);
    let (mut k, q) = p.sw1.parked.take().unwrap();
    let n = q.try_iter().filter(|m| if let XIn::Set(x) = m { k.set((**x).clone()); true } else { false }).count();
    assert!(n == 3 && k.k == p.sw1.k && p.sw1_fs().unwrap()["sw1_gbx"] == 2);
    set(&mut p, "{}"); assert!(p.sw1.mode == M3::Off && p.sw1.tap.is_none());
}

/// dip65's golden passes with this test's own tags (see dip100_sl1_tests.rs)
fn passes(ctl_json: &str) -> Vec<(u8, Vec<String>)> {
    [(114u8, 5u64), (115, 0)].into_iter().map(|(tag, fe)| {
        let ctl = ctl_file(&format!("d112sw{tag}"), ctl_json);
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
/// off: the bytes of an engine without an "sw1" key; log: nothing but its own records and lines, with SELLER off and with SELLER on log: THE OTHER ARMS CHOOSE THE SAME
#[test]
fn dip112_golden_sw1_absent_off_and_log() {
    let _acct = ACCT_TESTS.lock().unwrap_or_else(|e| e.into_inner());
    arbx::feeds::own_fail_watch([0x5Au8; 32]);
    let rt = tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap();
    let _g2 = rt.enter();
    let with = |x: &str| format!("{}, {x}}}", CTL_R124ISH.trim_end().trim_end_matches('}'));
    // SELLER's own status record holds times of this machine: with SELLER on log it is cut on both sides (its picks and papers stay)
    let cut = |p: Vec<(u8, Vec<String>)>, own: &mut usize| -> Vec<(u8, Vec<String>)> { p.into_iter().map(|(t, lines)| (t, lines.into_iter().filter_map(|l| {
        if let Some(j) = l.strip_prefix("R ") {
            let v: serde_json::Value = serde_json::from_str(j).unwrap();
            if v["ev"].as_str().is_some_and(|e| e.starts_with("sw1_")) || v.get("dip112").is_some() { *own += 1; return None; }
            if v["ev"] == "sl1_status" { return None; }
            Some(l)
        } else if let Some(j) = l.strip_prefix("F ") { let j = cut_key(j, "dip112_sweep").unwrap_or_else(|| j.to_string()); Some(format!("F {}", cut_key(&j, "dip100_seller").unwrap_or(j))) }
        else if l.starts_with("L ") && (l.contains("LEDGER MODES dip112") || l.starts_with("L SW1 status") || l.starts_with("L   SW1")) { *own += 1; None }
        else if l.starts_with("L SL1 status") { None } else { Some(l) }
    }).collect())).collect() };
    let mut z = 0;
    for sel in [None, Some(r#""sl1": "log""#)] {
        let j = |x: &str| match (sel, x) { (None, "") => CTL_R124ISH.to_string(), (Some(s), "") => with(s), (None, x) => with(x), (Some(s), x) => with(&format!("{s}, {x}")) };
        let base = if sel.is_none() { passes(&j("")) } else { cut(passes(&j("")), &mut z) };
        let (d0, n0, arms0, fills0) = ra_digest(&base);
        assert!(n0 > 30_000 && arms0 > 0 && fills0 > 0);
        let off = passes(&j(r#""sw1": "off", "sw1_size": 0.2, "gbx_sl1": "off""#));
        same(&base, &if sel.is_none() { off } else { cut(off, &mut z) }, "off: nothing written");
        assert_eq!(z, 0, "off writes nothing of its own");
        let mut own = 0;
        let p = cut(passes(&j(r#""sw1": "log""#)), &mut own);
        eprintln!("dip112 golden, sw1 log, SELLER {}: {} lines after the cut ({own} own records / lines), sha256 {d0}", sel.map_or("off", |_| "log"), ra_digest(&p).1);
        assert!(own >= 2);
        same(&base, &p, "sw1 log must not change any other record");
    }
}

fn wait(what: &str, mut f: impl FnMut() -> bool) { let t = Instant::now(); while !f() { assert!(t.elapsed() < Duration::from_secs(10), "{what}: not within 10 s"); std::thread::sleep(Duration::from_millis(3)); } }
fn threads(name: &str) -> usize { std::fs::read_dir("/proc/self/task").unwrap().filter_map(|t| t.ok()).filter(|t| std::fs::read_to_string(t.path().join("comm")).is_ok_and(|c| c.trim() == name)).count() }

/// its own queue: fed with SELLER off, with SELLER on both get every tx; a queue nobody reads costs a count and SELLER's stays whole
#[test]
fn dip112_sw1_tap() {
    let _acct = ACCT_TESTS.lock().unwrap_or_else(|e| e.into_inner());
    let (mut p, _rx) = engine(&[]);
    set(&mut p, r#"{"sw1": "log"}"#); p.sl1_exec(700, &buy(1)); let of = |q: &crossbeam_channel::Receiver<XIn>, s: u32| q.try_iter().filter(|m| matches!(m, XIn::Tx(x) if x.slot == s)).count();
    let q = p.sw1.parked.take().unwrap().1; assert_eq!(of(&q, 700), 1);
    p.sl1_apply(sl1_ctl("log"), "t"); p.sl1_exec(701, &buy(1)); assert_eq!(of(&q, 701), 1); let q1 = p.sl1.parked.take().unwrap().1; assert_eq!(q1.try_iter().filter(|m| matches!(m, super::super::ps100_sl1::SIn::Tx(x) if x.slot == 701)).count(), 1);
    for i in 0..(Q_TAP as u64 + 100) { p.sl1_exec(800 + i, &buy(1)); if i % 1000 == 0 { let _ = q1.try_iter().count(); } } assert_eq!((p.sw1.sh.tap_drop.load(Ordering::Relaxed), p.sl1.sh.tap_drop.load(Ordering::Relaxed)), (100, 0));
    // (without any of the three nothing is built for them)
    set(&mut p, r#"{"sw1": "off"}"#); p.sl1_exec(702, &buy(1)); assert_eq!(q.try_iter().filter(|m| matches!(m, XIn::Tx(x) if x.slot == 702)).count(), 0);
}

/// EVERY ORDER OF SWITCHING THE THREE ARMS on the real threads: each has its own, fed while it is on, the others never touched, none left after the last
#[test]
fn dip112_three_arms_their_threads() {
    let _acct = ACCT_TESTS.lock().unwrap_or_else(|e| e.into_inner());
    let (mut p, rx) = engine(&[]);
    p.sl1.no_threads = false; p.sl2.no_threads = false; p.sw1.no_threads = false;
    let base = ["sl1-core", "sl2-core", "sw1-core"].map(threads);
    let f = files("three"); start(&f, "s.sw1s", 600); let kw = keys_of(&f, "a.sw1m", "");
    let mut slot = 700u64;
    let mut feed = |p: &mut PsLive, n: u64| { for _ in 0..n { slot += 1; p.sh.slot.store(slot, Ordering::Relaxed); p.sl1_exec(slot, &buy(1)); p.sl1_tick(); p.sl2_tick(); p.sw1_tick(); std::thread::sleep(Duration::from_millis(4)); } slot };
    for order in [["1", "w", "-1", "-w"], ["w", "1", "-w", "-1"], ["w", "1", "-1", "-w"], ["1", "w", "-w", "-1"], ["2", "w", "-2", "-w"], ["w", "2", "-w", "-2"]] {
        let mut on = [false; 3];
        for x in order {
            match x { "1" => { p.sl1_apply(sl1_ctl("log"), "t"); on[0] = true; } "-1" => { p.sl1_apply(sl1_ctl("off"), "t"); on[0] = false; } "2" => { p.sl2_apply(sl2_ctl("log"), "t"); on[1] = true; } "-2" => { p.sl2_apply(sl2_ctl("off"), "t"); on[1] = false; } "w" => { set(&mut p, &kw); on[2] = true; } _ => { set(&mut p, r#"{"sw1": "off"}"#); on[2] = false; } }
            assert_eq!((p.sl1.tap.is_some(), p.sl2.tap.is_some(), p.sw1.tap.is_some()), (on[0], on[1], on[2]), "{order:?} at {x}");
            let s = feed(&mut p, 12);
            if on[0] { wait("SELLER closes its slots", || p.sl1.sh.closed.load(Ordering::Relaxed) + 4 > s); }
            if on[2] { wait("SWEEP loads its files", || p.sw1.sh.ready.load(Ordering::Relaxed)); let s = feed(&mut p, 12); wait("SWEEP closes its slots", || p.sw1.sh.closed.load(Ordering::Relaxed) + 4 > s);
                // it hears SELLER's names while SELLER runs, whatever its mode; without SELLER it needs nothing of it
                assert_eq!((p.sw1.sh.sl1.lock().unwrap().is_some(), p.sl1.sh.tell.load(Ordering::Relaxed)), (on[0], on[0])); if on[0] { wait("SELLER tells", || p.sl1.sh.told.load(Ordering::Relaxed) + 4 > s); } }
            wait("the threads that should run", || [threads("sl1-core"), threads("sl2-core"), threads("sw1-core")] == [base[0] + (on[0] || on[1]) as usize, base[1] + on[1] as usize, base[2] + on[2] as usize]);
        }
    }
    assert!(!p.sl1.dead && !p.sl2.dead && !p.sw1.dead);
    // the run's end: SWEEP answers for itself
    set(&mut p, &kw); feed(&mut p, 12); wait("ready", || p.sw1.sh.ready.load(Ordering::Relaxed)); let j = p.sw1_finish().unwrap(); assert!(j["ready"] == true && j["mode"] == "log" && j["tx"].as_u64().unwrap() >= 12 && j["dead"] == false, "{j}"); wait("its thread ends", || threads("sw1-core") == base[2]);
    let _ = recs(&rx);
}

/// a panic in SWEEP's thread ends SWEEP alone: SELLER goes on, the main loop says it once and stops feeding it
#[test]
fn dip112_sw1_dies_alone() {
    let _acct = ACCT_TESTS.lock().unwrap_or_else(|e| e.into_inner());
    let f = files("dies"); start(&f, "s.sw1s", 600);
    let (mut p, rx) = engine(&[]); p.sl1.no_threads = false; p.sl1_apply(sl1_ctl("log"), "t"); set(&mut p, &keys_of(&f, "a.sw1m", ""));
    // (the parked kernel, on a thread as the engine starts one, asked to panic at a slot)
    let (mut k, q) = p.sw1.parked.take().unwrap(); k.panic_at = 712; let clock = p.sh.clone(); let sh = p.sw1.sh.clone(); let h = std::thread::Builder::new().name("sw1-core".into()).spawn(move || core_thread(k, q, clock)).unwrap(); p.sw1.no_threads = false; p.sw1.h = Some(h);
    for s in 700..740u64 { p.sh.slot.store(s, Ordering::Relaxed); p.sl1_exec(s, &buy(1)); p.sl1_tick(); p.sw1_tick(); std::thread::sleep(Duration::from_millis(5)); }
    wait("it died", || { p.sw1_tick(); p.sw1.dead }); let r = recs(&rx);
    assert_eq!((r.iter().filter(|r| r["ev"] == "sw1_file" && r["what"] == "arm died" && r["err"] == "asked for by a test").count(), r.iter().filter(|r| r["ev"] == "sw1_file" && r["what"] == "thread died").count()), (1, 1));
    assert!(sh.dead.load(Ordering::Relaxed) && p.sw1.tap.is_none() && !p.sl1.dead && p.sl1.tap.is_some()); wait("SELLER goes on", || p.sl1.sh.closed.load(Ordering::Relaxed) >= 737);
    set(&mut p, r#"{"sw1": "off"}"#); set(&mut p, &keys_of(&f, "a.sw1m", "")); assert!(p.sw1.tap.is_none(), "off for this run"); assert_eq!(p.sw1_finish().unwrap()["dead"], true);
    p.sl1_apply(sl1_ctl("off"), "t");
}
