// =====================================================================================================================
// dip115 engine tests: MARKHOR 2's POOLS NOTES "mk2_pools" (ps121_mk2p.rs; its cores src/markhor_pools.rs + markhor_poolbook.rs are held against the study's own tables, tape by tape: tools/mk2p_par.py)
//  * the keys: its own, whatever "mk2_mode" is; "live" is refused aloud; a half-written file changes nothing
//  * the files: sha256, age, another kind; the old model stays; its own save, a piece a slot, is the next start file
//  * the kernel without a thread, fed with the program's own event bytes: a pick is made at the end of slot s-2; its money is the core's price; what the sending part will need (where he sold, from which account)
//  * a cut stream; holes, silence, lost txs, late slots, a pool not seen whole, refused launches
//  * NOTHING CAN BE SENT: the text of its files, who names them; THE GOLDEN: absent / off = the engine without the key, log = the same once its own records are cut; the threads
// =====================================================================================================================
use super::super::dip26_tests::golden_pass;
use super::super::dip65_tests::{ctl_file, cut_key, norm_wall, ra_digest, ra_flags, CTL_R124ISH};
use super::super::ps111_sl2::dip111_sl2_tests::{at, engine, recs, w, Files, S, USER};
use super::super::ps121_rep::{ptx, raw_create, raw_trade, wallet};
use super::*;
use arbx::markhor_pools::names;
use arbx::pool::PTx;
include!("../../markhor_pool_test_file.rs");
type POut = pslive::Out;
fn parse(j: &str) -> CtlP { ctl_parse(j.as_bytes(), &KeysP::default()).unwrap() }
fn put(f: &Files, n: &str, name: &str, slot: u32, p: f32, v: f32) { let q: Vec<String> = names().iter().map(|s| s.to_string()).collect(); f.put(n, &mk2q_file(&q, name, slot, 0.5, p, v, 0.8, (0, 255))); }
fn some(i: u64) -> Vec<u8> { let mut b = vec![0u8; REC_BYTES]; b[..4].copy_from_slice(&(3.0f32 + i as f32).to_le_bytes()); b[4 * 27 + 12..].copy_from_slice(&999_000u32.to_le_bytes()); b }
fn files(tag: &str) -> Files { let f = Files::new(&format!("mkp{tag}")); put(&f, "a.mk2p", "A", 999_000, 0.3, 0.05); put(&f, "b.mk2p", "B", 999_001, 0.3, 0.08); put(&f, "no.mk2p", "NO", 999_002, 0.3, 0.001); f.put("s.pls", &mk2w_file(999_000, &(1..50).map(|i| (i * 7_919, some(i))).collect::<Vec<_>>())); f }
fn keys_of(f: &Files, model: &str, more: &str) -> String { let q = |k: &str, n: &str| { let (p, s) = f.sha(n); format!(r#""{k}": "{p}", "{k}_sha256": "{s}""#) }; format!(r#"{{"mk2_pools": "log", {}, {}{}}}"#, q("mk2p_model", model), q("mk2p_state", "s.pls"), if more.is_empty() { String::new() } else { format!(", {more}") }) }
const A0: u32 = 1_000_000;
const HIS: u8 = 0x61;
const BAG: u64 = 20_000_000_000_000;
/// one coin: born at `b`, two buys on the curve, a pool at `o`; a small trade in it every slot; the holder sells `part` of his at slot `sale`, place 300, out of the account `from`; others buy it up behind him
#[derive(Clone)]
struct World { b: u32, o: u32, sale: u32, part: f64, from: u8, m: Pk, pool: Pk, y: u64, q: u64 }
impl World {
    fn new(k: u8, b: u32, sale: u32) -> World { World { b, o: b + 10, sale, part: 1.0, from: 0xA1, m: w(k), pool: w(k ^ 0x0F), y: 206_900_000_000_000, q: 85_000_000_000 } }
    fn tr(&mut self, buy: bool, user: u8, acct: u8, base: u64, held: u64) -> (u8, Vec<u8>) {
        let (y, q) = (self.y, self.q); let sol = if buy { (q as u128 * base as u128 / (y - base) as u128) as u64 } else { (q as u128 * base as u128 / (y + base) as u128) as u64 }; let mut r = raw_trade(buy, &self.pool, &w(user), base, sol, held, y, q, 0, 20); r[184..216].copy_from_slice(&w(acct)); if buy { self.y -= base; self.q += sol; } else { self.y += base; self.q -= sol; } (0, r)
    }
    /// the curve's side of slot s, as the main loop tells it: launches, trades
    fn curve(&self, s: u32) -> (Vec<Pk>, Vec<(Pk, Cv)>) { let c = |i: u16, u: u8, tok: f64| (self.m, Cv { s, i, buy: true, own: false, u: pool::id(&w(u)), sol: 3e9, tok }); if s == self.b { (vec![self.m], vec![c(5, 0x31, 9e12)]) } else if s == self.b + 3 { (vec![], vec![c(7, HIS, BAG as f64)]) } else { (vec![], vec![]) } }
    fn txs(&mut self, s: u32) -> Vec<PTx> {
        let mut v = Vec::new(); if s < self.o { return v; } if s == self.o { v.push(ptx(s, 50, vec![(0, raw_create(&self.pool, &self.m, &arbx::gd::WSOL, &w(0x33), self.y, self.q))], w(9), vec![arbx::pda::ata(&self.pool, &self.m, &arbx::pda::TOKEN_2022)])); }
        let k = (s % 7) as u8 + 0x40; let e = self.tr(true, k, k, 40_000_000_000 + s as u64 % 5 * 1_000_000_000, 0); v.push(ptx(s, 60, vec![e], w(k), vec![]));
        for (i, x) in [(200u32, 0x71u8), (340, 0x72), (400, 0x73)] { v.push(ptx(s, i, vec![], w(x), vec![w(9), self.m])); }
        if s == self.sale { let t = (BAG as f64 * self.part) as u64; let e = self.tr(false, HIS, self.from, t, BAG); v.push(ptx(s, 300, vec![e], w(HIS), vec![])); } if s > self.sale && s < self.sale + 12 { let e = self.tr(true, 0x50 + (s % 5) as u8, 0x50, 2_000_000_000_000, 0); v.push(ptx(s, 90, vec![e], w(9), vec![])); }
        v.sort_by_key(|x| x.idx); v
    }
}
struct K { k: Box<KerP>, rx: crossbeam_channel::Receiver<POut>, r: Vec<serde_json::Value>, l: Vec<String>, book: arbx::ps43_book::TBook, launch: Option<Option<&'static str>> }
impl K {
    fn new(keys: &str) -> K { let (tx, rx) = crossbeam_channel::unbounded(); let c = parse(keys); assert!(c.errs.is_empty(), "{:?}", c.errs); let mut k = Box::new(KerP::new(c.k, USER, tx, Arc::new(ShP::default()), Arc::new(FeedSh::default()))); k.inline = true; K { k, rx, r: Vec::new(), l: Vec::new(), book: Default::default(), launch: Some(None) } }
    fn pump(&mut self) { for o in self.rx.try_iter() { match o { POut::Rec(v) => self.r.push(v), POut::Line(l) => self.l.push(l) } } }
    fn of(&self, ev: &str) -> Vec<&serde_json::Value> { self.r.iter().filter(|r| r["ev"] == ev).collect() }
    fn said(&self, what: &str) -> Vec<&serde_json::Value> { self.of("mk2_file").into_iter().filter(|r| r["what"] == what).collect() }
    fn set(&mut self, keys: &str) { let c = parse(keys); assert!(c.errs.is_empty(), "{:?}", c.errs); self.k.set(c.k); }
    fn slots(&self) -> Vec<u32> { self.of("mk2_pick").iter().map(|r| r["slot"].as_u64().unwrap() as u32).collect() }
    fn tell(&mut self, v: &mut [World], s: u32, ms: u64) {
        for x in v.iter_mut() {
            let (c, t) = x.curve(s); if s == x.b { self.book.create(x.m, s as u64, [1; 32]); } for (m, e) in &t { let u = if e.i == 7 { HIS } else { 0x31 }; self.book.post(&arbx::feeds::TokBal { mint: *m, owner: w(u), acct: if u == HIS { w(0xA1) } else { w(0xB1) }, amount: e.tok as u64 }, s as u64); }
            if !c.is_empty() || !t.is_empty() { self.k.curve(s, 5, &c, &t, at(s, ms)); }
        }
        let mut n = vec![ptx(s, 0, vec![], w(9), vec![]), ptx(s, 1_200, vec![], w(9), vec![])]; for x in v.iter_mut() { n.extend(x.txs(s)); } n.sort_by_key(|x| x.idx); for x in n { self.k.feed(x, None, at(s, ms)); }
    }
    /// slots a..=b, each closed in time; the main loop answers
    fn play(&mut self, v: &mut [World], a: u32, b: u32) { for s in a..=b { self.tell(v, s, 1); let l = self.launch; if let Some(l) = l { self.k.sh.launch.answer(|_| l); } self.k.tick(at(s, 80), s as u64); self.k.sh.accts.answer(Some(&self.book)); } self.pump(); }
}
fn close(a: &serde_json::Value, b: f64) -> bool { (a.as_f64().unwrap() - b).abs() < 1e-6 }
fn ran(f: &Files, model: &str, sale: u32, to: u32, ed: impl Fn(&mut World, &mut K)) -> K { let mut c = K::new(&keys_of(f, model, "")); let mut v = [World::new(0x71, A0 + 5, sale)]; ed(&mut v[0], &mut c); c.play(&mut v, A0, to); c }

#[test]
fn dip115_mk2p_keys() {
    let c = parse(r#"{"mk2_mode": "log", "sl1": "live"}"#); assert_eq!((c.on, c.any, c.errs.len(), &c.k), (Some(false), false, 0, &KeysP::default())); assert_eq!(parse(r#"{"mk2_pools": "off"}"#).on, Some(false));
    let sha = "ab".repeat(32); let j = format!(r#"{{"mk2_pools": "log", "mk2p_model": "/a", "mk2p_model_sha256": "{}", "mk2p_model_age_h": 12.5, "mk2p_state": "/b", "mk2p_state_sha256": "{sha}", "mk2p_state_age_h": 3.0, "mk2p_state_from": "files", "mk2p_save": "/d", "mk2p_save_min": 5, "mk2p_feed": "ys", "mk2p_grace_ms": 20, "mk2p_stale_ms": 900, "mk2p_ours": ["{}"]}}"#, sha.to_uppercase(), b58(&w(9)));
    let c = parse(&j); assert!(c.errs.is_empty() && c.on == Some(true) && c.any, "{:?}", c.errs); let said: BTreeMap<_, _> = c.k.state().into_iter().collect(); let v: serde_json::Value = serde_json::from_str(&j.replace(&sha.to_uppercase(), &sha)).unwrap(); for k in KEYS { assert_eq!(said[k], v[k], "{k}"); assert_ne!(KeysP::default().state().into_iter().find(|x| x.0 == k).unwrap().1, v[k], "{k}: another value than the default"); }
    let was = c.k.clone();
    for (k, v) in [("mk2p_model", "5"), ("mk2p_model_sha256", r#""xy""#), ("mk2p_model_age_h", "0"), ("mk2p_state", r#""""#), ("mk2p_state_sha256", "1"), ("mk2p_state_age_h", "241"), ("mk2p_state_from", r#""pp1""#), ("mk2p_save", "0"), ("mk2p_save_min", "0"), ("mk2p_feed", "1"), ("mk2p_grace_ms", "201"), ("mk2p_stale_ms", "1"), ("mk2p_ours", r#"["x"]"#)] {
        let c = ctl_parse(format!(r#"{{"mk2_pools": "log", "{k}": {v}}}"#).as_bytes(), &was).unwrap(); assert_eq!((c.errs.len(), c.errs[0].0.as_str(), c.on), (1, k, Some(true)), "{k} {v}"); assert_eq!(c.k.state().into_iter().find(|x| x.0 == k), was.state().into_iter().find(|x| x.0 == k), "{k}");
    }
    for (j, k, w) in [(r#"{"mk2_pools": "live"}"#, K_POOLS, "cannot be live in this run"), (r#"{"mk2_pools": 1}"#, K_POOLS, "off | log"), (r#"{"mk2p_size": 1}"#, "mk2p_size", "unknown")] { let c = parse(j); assert!(c.errs.len() == 1 && c.errs[0].0 == k && c.errs[0].1.contains(w), "{j} {:?}", c.errs); }
    assert!(ctl_parse(br#"{"mk2_pools": "#, &was).is_err() && ctl_parse(b"[]", &was).is_err());
    // the two parts of MARKHOR do not answer for each other's keys
    let c = super::super::ps120_mk2::ctl_parse(j.as_bytes(), &Default::default()).unwrap(); assert!(!c.any && c.errs.is_empty() && c.on == Some(false)); assert!(!parse(r#"{"mk2_mode": "log", "mk2_model": "/x", "mk2_oops": 1}"#).any);
}
/// the engine: every change one line old -> new; pools on, curve off, and the other way round
#[test]
fn dip115_mk2p_the_engine_and_live() {
    let _acct = ACCT_TESTS.lock().unwrap_or_else(|e| e.into_inner()); let (mut p, rx) = engine(&[]); let a = |p: &mut PsLive, j: &str| { let k = p.mk2p.k.clone(); p.mk2p_apply(ctl_parse(j.as_bytes(), &k), "t"); };
    a(&mut p, r#"{"sl2": "off", "mk2_mode": "log"}"#); assert!(recs(&rx).is_empty() && p.mk2p_fs().is_none() && p.mk2p_finish().is_none() && !p.mk2p.used);
    a(&mut p, r#"{"mk2_pools": "live"}"#); let r = recs(&rx); assert!(r.len() == 1 && r[0]["ok"] == false && r[0]["key"] == "mk2_pools" && r[0]["err"].as_str().unwrap().contains("cannot be live in this run") && p.mk2p.tap.is_none() && !p.mk2p.on, "{r:?}");
    a(&mut p, r#"{"mk2_pools": "log"}"#); let r = recs(&rx); assert!(r.len() == 1 && r[0]["ok"] == true && r[0]["dip115p"] == serde_json::json!({"mk2_pools": "log"}) && r[0]["was"]["dip115p"]["mk2_pools"] == "off" && p.mk2p.tap.is_some() && p.mk2.tap.is_none() && !p.mk2.used, "{r:?}");
    a(&mut p, r#"{"mk2_pools": "live"}"#); assert!(recs(&rx).len() == 1 && p.mk2p.on, "log stays log"); a(&mut p, r#"{"mk2_pools": "log", "mk2p_grace_ms": 12}"#); let r = recs(&rx); assert!(r[0]["dip115p"] == serde_json::json!({"mk2p_grace_ms": 12})); let (mut k, q, _) = p.mk2p.parked.take().unwrap(); for m in q.try_iter() { if let PIn::Set(x) = m { k.set(*x); } } assert_eq!(k.k, p.mk2p.k);
    a(&mut p, r#"{"mk2_pools": "off", "mk2p_gra"#); let r = recs(&rx); assert!(r.len() == 1 && r[0]["key"] == "the file" && p.mk2p.on);
    // what it asks of the main loop: a launch, the accounts of a coin's holders
    p.mk2p.sh.launch.ask(1_000_010, [w(0x55)].into_iter()); p.launch115(&|_| None); assert_eq!(p.mk2p.sh.launch.get(&w(0x55), 1_000_010), Some(Some("no_launch_accounts")));
    a(&mut p, "{}"); let r = recs(&rx); assert!(r.len() == 1 && r[0]["dip115p"]["mk2_pools"] == "off" && p.mk2p.tap.is_none() && !p.mk2p.on); assert_eq!(p.mk2p_finish().unwrap()["mode"], "off");
}
/// THE FILES: refused aloud and once, the old model stays; a good one takes over between two slots; the records' age; nothing is picked without them
#[test]
fn dip115_mk2p_files() {
    let f = files("files"); let key = |m: &str, x: &str| keys_of(&f, m, x); let mut c = K::new(&key("a.mk2p", "")); c.play(&mut [], A0, A0 + 3); let m = c.said("model")[0]; assert!(m["ok"] == true && m["name"] == "A" && m["trees"] == 13 && m["part"] == "pools", "{m}"); let s = c.said("start")[0]; assert!(s["wallets"] == 49 && s["from"] == "control file" && s["slot"] == 999_000 && c.k.ready(), "{s}"); assert_eq!(c.k.c.as_ref().unwrap().w.len(), 49);
    let bad = key("a.mk2p", "").replace(&f.sha("a.mk2p").1, &"0".repeat(64)); c.set(&bad); c.play(&mut [], A0 + 4, A0 + 8); assert!(c.said("model").len() == 2 && c.said("model")[1]["err"].as_str().unwrap().contains("the control file says") && c.k.ready() && c.k.m.as_ref().unwrap().0.name == "A" && c.l.iter().any(|l| l.contains("the old one stays")));
    let b = std::fs::read(f.p("a.mk2p")).unwrap(); f.put("cut.mk2p", &b[..b.len() - 10]); f.put("other.mk2p", b"MK2M\x01\0\0\0 more"); let mut q: Vec<String> = names().iter().map(|s| s.to_string()).collect(); q.swap(3, 4); f.put("inputs.mk2p", &mk2q_file(&q, "X", 999_000, 0.5, 0.3, 0.05, 0.8, (0, 255))); put(&f, "old.mk2p", "OLD", 300_000, 0.3, 0.05); put(&f, "ahead.mk2p", "AHEAD", 9_000_000, 0.3, 0.05);
    let mut t = A0 + 9; for (n, w) in [("cut.mk2p", "ends too early"), ("other.mk2p", "MK2Q"), ("inputs.mk2p", "inputs"), ("old.mk2p", "h old"), ("ahead.mk2p", "ahead of the chain")] { c.set(&key(n, "")); c.play(&mut [], t, t + 1); t += 2; assert!(c.said("model").last().unwrap()["err"].as_str().unwrap().contains(w), "{n} {:?}", c.said("model").last()); assert_eq!(c.k.m.as_ref().unwrap().0.name, "A"); }
    c.set(&key("b.mk2p", "")); c.play(&mut [], t, t + 1); assert!(c.k.m.as_ref().unwrap().0.name == "B" && c.k.n.swaps == 1 && c.said("model").last().unwrap()["was"] == f.sha("a.mk2p").1);
    // the records: cut, another kind, too old, not there
    let b = std::fs::read(f.p("s.pls")).unwrap(); for (n, x, w) in [("s1.pls", b[..b.len() - 1].to_vec(), "length"), ("s2.pls", b"MK2Q\x01\0\0\0aaaa".to_vec(), "too long"), ("s3.pls", { let mut b = b.clone(); let n = b.len(); b[n - 124..n - 120].copy_from_slice(&f32::NAN.to_le_bytes()); b }, "no number")] { let (p, s) = f.put(n, &x); let (p0, s0) = f.sha("s.pls"); let mut c = K::new(&key("a.mk2p", "").replace(&p0, &p).replace(&s0, &s)); c.play(&mut [World::new(0x71, A0 + 1, 0)], A0, A0 + 20); assert!(!c.k.ready() && c.said("state")[0]["err"].as_str().unwrap().contains(w) && c.said("state").len() == 1 && c.of("mk2_pick").is_empty() && !c.k.sh.ready.load(Ordering::Relaxed), "{n} {:?}", c.said("state")); }
    let mut c = K::new(&key("a.mk2p", r#""mk2p_state_age_h": 0.1"#)); c.play(&mut [], A0 + 3_000, A0 + 3_002); assert!(!c.k.ready() && c.said("state")[0]["err"].as_str().unwrap().contains("h old")); let mut c = K::new(r#"{"mk2_pools": "log"}"#); c.play(&mut [], A0, A0 + 5); assert_eq!((c.said("model").len(), c.said("state").len()), (1, 1));
}
/// ITS OWN SAVE: a piece a slot, the engine's own reader takes it, the next start prefers it; the same wallets as in memory
#[test]
fn dip115_mk2p_its_own_save() {
    let f = files("save"); let key = keys_of(&f, "a.mk2p", &format!(r#""mk2p_save": "{}", "mk2p_save_min": 1"#, f.p("own"))); let mut c = K::new(&key); let mut v = [World::new(0x71, A0 + 5, A0 + 40)]; c.play(&mut v, A0, A0 + 400); assert!(c.said("saved").iter().filter(|r| r["ok"] == true).count() >= 1, "{:?}", c.said("saved"));
    { let w = &c.k.c.as_ref().unwrap().w; let (tx, rx) = crossbeam_channel::unbounded(); let one = |p: &str, k: usize| { let mut z = Saver::new(f.p(p), 1_000_400, w).unwrap(); let mut n = 1; while !z.step(w, k).unwrap() { n += 1; } z.end(&tx); assert_eq!(rx.try_recv().unwrap().rec().unwrap()["ok"], true); n }; assert!(one("p7", 7) > 5 && one("p9", 1 << 30) == 3); assert_eq!(std::fs::read(f.p("p7.pls")).unwrap(), std::fs::read(f.p("p9.pls")).unwrap());
      let r = rec_load(&f.p("p7.pls")).unwrap(); assert!(r.1 == 1_000_400 && r.2 >= 49 && (1..=r.0.len() as u32).all(|g| { let k = (1..=w.len() as u32).find(|k| w.key(*k) == r.0.key(g)).unwrap(); w.get(k) == r.0.get(g) })); }
    let end = c.k.finish(); c.pump(); assert!(end["saves"].as_u64().unwrap() >= 2 && end["save_errs"] == 0); let last = c.said("saved").last().unwrap()["slot"].clone();
    let mut d = K::new(&key); d.play(&mut [], A0 + 410, A0 + 411); let s = d.said("start")[0]; assert!(s["from"] == "own save" && s["slot"] == last, "{s}"); let mut d = K::new(&key.replace("\"mk2p_save\"", "\"mk2p_state_from\": \"files\", \"mk2p_save\"")); d.play(&mut [], A0 + 410, A0 + 411); assert_eq!(d.said("start")[0]["from"], "control file"); std::fs::write(f.p("own.pls"), b"x").unwrap(); let mut d = K::new(&key); d.play(&mut [], A0 + 410, A0 + 411); assert!(d.said("own save").len() == 1 && d.said("start")[0]["from"] == "control file");
}
/// A PICK, ITS MONEY AND WHAT THE SENDING PART WILL NEED
#[test]
fn dip115_mk2p_picks_and_money() {
    let f = files("pick"); let sale = A0 + 60; let c = ran(&f, "a.mk2p", sale, sale + 27, |_, _| {}); let s = c.slots(); let o = A0 + 15; assert!(!s.is_empty(), "{} {:?}", c.k.json(), c.r.iter().filter(|r| r["ev"] != "mk2_pick").collect::<Vec<_>>()); assert!(s[0] >= o + 2 && s.contains(&sale) && s.windows(2).all(|x| x[0] < x[1]), "{s:?}"); assert!(c.of("mk2_buy").iter().all(|r| r["slot"].as_u64().unwrap() < sale as u64), "slot s+28 is not over");
    let p = c.of("mk2_pick").into_iter().find(|r| r["slot"] == sale).unwrap().clone(); assert!(p["part"] == "pools" && p["mint"] == b58(&w(0x71)) && p["pool"] == b58(&w(0x7E)) && p["names"][0]["id"] == format!("{:016x}", pool::id(&w(HIS)).swap_bytes()) && close(&p["names"][0]["chance"], 0.3) && close(&p["names"][0]["share"], 0.8) && p["size"] == 1.5 && p["limit"] == 0.1 && p["label"] == "MODELLED" && p["late"] == false && p["whole"] == true && p["names"][0]["account"] == "seen on the curve", "{p}"); assert!((p["names"][0]["tokens"].as_f64().unwrap() / BAG as f64 - 1.0).abs() < 1e-6 && close(&p["value"], 0.05 / 0.8));
    let c = ran(&f, "a.mk2p", sale, sale + 60, |_, _| {}); let b = c.of("mk2_buy"); let x = b.iter().find(|r| r["slot"] == sale).unwrap(); assert!(x["his_sale"] == serde_json::json!({"slot": sale, "place": 300, "name": 1}) && x["open_at"] == 300 && x["next_try_behind"] == 40 && x["others_tries"] == 3 && x["still_under_the_limit"]["yes"] == serde_json::json!([true, true, true]) && x["sold_from"][0] == "the known account" && x["lost"].is_null() && x["refused_launch"].is_null() && x["bought_in_draws"].as_u64().unwrap() > 0, "{x}");
    let l = &x["part_that_buys_normal_cautious"]; assert!(l.as_object().unwrap().len() == LINES.len() && l["one_name_a_try"][0].as_f64().unwrap() > 0.0 && l["study_two_names"][0].as_f64().unwrap() >= l["one_name_a_try"][0].as_f64().unwrap() && l["one_name_a_try"][1].as_f64().unwrap() > 0.0, "{l}");
    let j = c.k.json(); assert!(j["picks"]["picks"] == c.slots().len() && j["picks"]["priced"].as_u64().unwrap() > 0 && j["picks"]["launch_open"] == 0 && j["holes"] == serde_json::json!({}) && j["picks"]["accounts"]["sold_from_the_known_one"].as_u64().unwrap() >= 1 && j["picks"]["accounts"]["sold_from_another"] == 0, "{j}"); let m = &j["money"]; assert!(m["main"] == "one_name_a_try" && m["label"] == "MODELLED" && m["pools"]["one_name_a_try"]["at"][1]["buys"].as_f64().unwrap() > 0.0 && m["pools"].as_object().unwrap().len() == 9);
    // half of it, an eighth: the rule asks for 90 %; the price has fallen all the same: the line without a check buys
    let c = ran(&f, "a.mk2p", sale, sale + 60, |w, _| w.part = 0.85); let b = c.of("mk2_buy"); let x = b.iter().find(|r| r["slot"] == sale).unwrap(); let l = &x["part_that_buys_normal_cautious"]; assert!(l["one_name_a_try"][0] == 0.0 && l["study_two_names"][0] == 0.0 && l["price_limit_alone"][0].as_f64().unwrap() > 0.0 && x["his_sale"].is_null() && x["bought_in_draws"] == 0, "{x}");
    // out of another account than the one we know; two accounts; nothing known; a balance that does not fit
    let c = ran(&f, "a.mk2p", sale, sale + 60, |w, _| w.from = 0xA9); assert_eq!(c.of("mk2_buy").iter().find(|r| r["slot"] == sale).unwrap()["sold_from"][0], "another account"); let j = c.k.json(); assert!(j["picks"]["accounts"]["sold_from_another"].as_u64().unwrap() >= 1);
    for (why, k) in [(NO_ACCT, 0), (TWO_ACCTS, 1), (OTHER_BAL, 2)] { let mut c = K::new(&keys_of(&f, "a.mk2p", "")); let mut v = [World::new(0x71, A0 + 5, sale)]; c.play(&mut v, A0, A0 + 10); let b = |a: u8, q: u64| arbx::feeds::TokBal { mint: w(0x71), owner: w(HIS), acct: w(a), amount: q }; match k { 0 => c.book = Default::default(), 1 => c.book.post(&b(0xA2, 5), 1), _ => c.book.post(&b(0xA1, BAG * 2), 1) } c.play(&mut v, A0 + 11, sale + 60); let p = c.of("mk2_pick").into_iter().find(|r| r["slot"] == sale).unwrap(); assert_eq!(p["names"][0]["account"], why); assert_eq!(c.of("mk2_buy").iter().find(|r| r["slot"] == sale).unwrap()["sold_from"][0], "no account was known"); }
    // a model that promises too little; a launch the live gate refuses (noted, no name of it is ever tried later); one nobody answers for
    assert!(ran(&f, "no.mk2p", sale, sale, |_, _| {}).of("mk2_pick").is_empty()); for (l, refused, open) in [(Some(Some("no_launch_accounts")), true, false), (None, false, true)] { let c = ran(&f, "a.mk2p", sale, sale + 60, |_, c| c.launch = l); let j = c.k.json(); assert_eq!((j["picks"]["refused_launch"].as_u64().unwrap() > 0, j["picks"]["launch_open"].as_u64().unwrap() > 0), (refused, open)); }
}
/// WHAT IS KNOWN AT THE MOMENT OF THE PICK: a stream that is cut behind slot s-2 gives the same picks for slot s as one that goes on, even when slot s-1 is told before slot s-2 is judged
#[test]
fn dip115_mk2p_a_cut_stream() {
    let f = files("cut"); let key = keys_of(&f, "a.mk2p", ""); let sale = A0 + 60; let mk = || [World::new(0x71, A0 + 5, sale), World::new(0x72, A0 + 9, 0)]; let bare = |r: &serde_json::Value| { let mut r = r.clone(); for k in ["t", "clock"] { r.as_object_mut().unwrap().remove(k); } /* (where his account is known from: said as of the moment of the record, no input of the pick) */ for n in r["names"].as_array_mut().into_iter().flatten() { n.as_object_mut().unwrap().remove("account"); } r };
    let mut a = K::new(&key); a.play(&mut mk(), A0, sale + 5); let whole: Vec<_> = a.of("mk2_pick").into_iter().map(bare).collect(); let mut seen = 0;
    for t in [A0 + 30, sale - 2, sale - 1, sale, sale + 2] {
        let mut b = K::new(&key); let mut v = mk(); b.play(&mut v, A0, t); b.k.feed(ptx(t + 1, 0, vec![], w(9), vec![]), None, at(t + 1, 1)); b.k.tick(at(t + 1, 80), t as u64 + 1); b.pump(); assert_eq!(b.k.closed, t); let of = |v: &[serde_json::Value]| v.iter().filter(|r| r["slot"] == t + 2).cloned().collect::<Vec<_>>(); let cut = of(&b.of("mk2_pick").into_iter().map(bare).collect::<Vec<_>>()); assert_eq!(cut, of(&whole), "slot {}", t + 2); seen += cut.len();
    }
    assert!(seen >= 5, "{seen}"); let mut b = K::new(&key); let mut v = mk(); for s in A0..=sale + 5 { b.tell(&mut v, s, 1); b.k.tick(at(s, 80), s as u64); b.k.sh.accts.answer(Some(&b.book)); } b.pump(); assert_eq!(b.of("mk2_pick").into_iter().map(bare).collect::<Vec<_>>(), whole);
}
/// FAIL CLOSED: after a lost tx, a new connection or silence no open pool counts, said once; a pool that opens later does; a coin not seen born; a late slot
#[test]
fn dip115_mk2p_fails_closed() {
    let f = files("fail"); let key = keys_of(&f, "a.mk2p", ""); let sale = A0 + 60; let good = |c: &K| c.of("mk2_pick").iter().filter(|r| r["whole"] == true).count();
    let hurt = |what: u8| { let mut c = K::new(&key); let mut v = [World::new(0x71, A0 + 5, sale), World::new(0x72, A0 + 80, 0)]; c.play(&mut v, A0, A0 + 40); let n = good(&c); assert!(n > 5); match what { 0 => c.k.broke(), 1 => { c.k.fsh.drop.fetch_add(3, Ordering::Relaxed); } 2 => { c.k.fsh.tap_drop.fetch_add(1, Ordering::Relaxed); } _ => { c.k.tick(at(A0 + 40, 80) + 3_000_000_000, A0 as u64 + 40); c.pump(); } } c.play(&mut v, A0 + 41, A0 + 140); (n, c) };
    for (w_, why) in [(0, "a new connection"), (1, "txs dropped"), (2, "curve trades dropped"), (3, "silent")] { let (n, c) = hurt(w_); assert!(c.said("hole").len() == 1 && c.said("hole")[0]["why"].as_str().unwrap().contains(why), "{why} {:?}", c.said("hole")); if w_ == 2 { continue; } let v = c.of("mk2_pick"); let m1 = b58(&w(0x71)); assert!(v.iter().filter(|r| r["mint"] == m1 && r["whole"] == true).count() <= n + 1 && v.iter().any(|r| r["mint"] == m1 && r["whole"] == false), "{why}"); let j = c.k.json(); assert!(j["picks"]["not_whole"].as_u64().unwrap() > 0 && v.iter().any(|r| r["mint"] == b58(&w(0x72)) && r["whole"] == true), "{why} {j}"); }
    // the coin's launch was not seen: followed, never counted
    let mut c = K::new(&key); let mut v = [World::new(0x71, A0 - 2, sale)]; c.play(&mut v, A0, sale + 40); let p = c.of("mk2_pick"); assert!(p.iter().all(|r| r["whole"] == false) && c.k.json()["picks"]["priced"] == 0 && c.of("mk2_pool")[0]["whole"] == false);
    // LATE: slot s has begun when slot s-2 is judged
    let mut c = K::new(&key); let mut v = [World::new(0x71, A0 + 5, sale)]; c.play(&mut v, A0, A0 + 40); let n = c.slots().len(); for s in A0 + 41..=sale + 60 { c.tell(&mut v, s, 1); c.k.tick(at(s, 80), s as u64 + 1); } c.pump(); let q = c.of("mk2_pick"); assert!(q.len() > n && q[n..].iter().all(|r| r["late"] == true)); let j = c.k.json(); assert!(j["picks"]["late"].as_u64().unwrap() > 0 && j["money"]["pools"]["one_name_a_try"]["worst"]["buys"] == 0.0, "{j}");
    // a slot far ahead of the clock is dropped; a pool with another quote coin or too little in it is none of ours; our own tries are not other people's
    let d = c.k.n.bad_slot; c.k.feed(ptx(A0 + 9_000, 1, vec![], w(9), vec![]), None, at(sale + 61, 1)); assert_eq!(c.k.n.bad_slot, d + 1); let s = sale + 61; let n = c.k.n.not_ours; for (q, sol) in [(w(5), 85_000_000_000u64), (*arbx::gd::WSOL, 40_000_000_000)] { c.k.feed(ptx(s, 9, vec![(0, raw_create(&w(0x99), &w(0x98), &q, &w(1), 206_900_000_000_000, sol))], w(9), vec![]), None, at(s, 1)); } assert_eq!(c.k.n.not_ours, n + 2); let t = c.k.n.tries; c.k.feed(ptx(s, 10, vec![], USER, vec![w(0x71)]), None, at(s, 1)); assert!(c.k.n.tries == t && c.k.n.tries_ours == 1); let _ = wallet(1);
}

fn code(t: &str) -> String { t.lines().map(|l| match l.find("//") { Some(i) if !l[..i].ends_with(':') => &l[..i], _ => l }).collect::<Vec<_>>().join("\n") }
/// NOTHING CAN BE SENT FOR THE POOLS: the texts name nothing the sending parts are made of; the rest of the engine touches this part at its few hooks alone, none reads a pick
#[test]
fn dip115_pools_nothing_can_be_sent() {
    for (n, t) in [("ps121_mk2p.rs", include_str!("ps121_mk2p.rs")), ("ps121_rep.rs", include_str!("ps121_rep.rs")), ("markhor_pools.rs", include_str!("../../markhor_pools.rs")), ("markhor_poolbook.rs", include_str!("../../markhor_poolbook.rs"))] {
        let c = code(t).replace("ps95_live::PoolId", ""); for bad in ["Sh2", "Lv2", "ps102", "ps106", "ps112", "ps114", "ps116", "ps119", "ps62", "ps95_live", "crate::send", "arbx::send", "Paths", "ALL_PATHS", "SigningKey", "Keypair", "sign(", "BLOCKHASH", "TcpStream", "UdpSocket", "reqwest", "hyper", "tokio", "http", "send_tx", "sendTransaction", "Attempt", "atx", ".wins", "Command::new", ".yes", "unsafe", ".sl1.", ".sl2.", ".sl3.", ".sw1.", ".pp1", "buy_tx", "buy_ix", "compile_v0"] { assert!(!c.contains(bad), "{n} names {bad}"); }
    }
    let d = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src/bin/snipe_engine"); let mut who = Vec::new();
    for e in std::fs::read_dir(&d).unwrap().flatten() { let n = e.file_name().into_string().unwrap(); if !n.ends_with(".rs") || n.contains("_tests") || n.contains("_svm") || n.starts_with("ps121") || n.starts_with("ps122") || n.starts_with("ps123") { continue; } let c = code(&std::fs::read_to_string(e.path()).unwrap()); for l in c.lines().filter(|l| l.contains("mk2p") || l.contains("ps121")) { who.push((n.clone(), l.trim().to_string())); } }
    let ok = ["mk2p_start()", "mk2p_tick()", "mk2p_exec(a.slot, x)", "mk2p_finish()", "mk2p_fs()", "self.mk2p.tap.is_some()", "self.mk2p.sh.launch", "pub mod ps121_", "mk2p: ps121_mk2p::Mk2p,", "mk2p: Default::default()", "p.mk2p.feed_tx", "ps121_rep::Tables::read(&p, s as u64)", "ps121_rep::Tape::open", "ps121_mk2p::K_POOLS", "ps122_mk2plive::open(", "ps122_mk2plive;", "pub mod ps123_mk2ptab;", "#[path = \"ps123_mk2ptab.rs\"]", "ps122_mk2plive::FLAG", "mk2pl_block()", "mk2pl_idle()", "mk2pl_open()", "mk2pl_why()", "(p.mk2p.on && p.mk2p.k.state.path.is_some() && p.mk2p.k.model.path.is_some(),"]; /* dip122: CV's live part asks whether the pools are live and what they may have out (what it leaves them of the balance), no more */ who.retain(|(n, l)| !(n == "ps129_cvlive.rs" && l.contains("self.mk2p.k.l.out_cap"))); for (n, l) in &who { assert!(ok.iter().any(|x| l.contains(x)) || (n == "ps100_replay.rs" && (l.contains("mk2p.sh.ready.load(Ordering::Acquire)") || l.contains("p.mk2p.lv.caps_path = Some(f6);"))), "{n}: {l}"); } let mut f: Vec<_> = who.iter().map(|x| x.0.as_str()).collect(); f.sort(); f.dedup(); assert_eq!(f, ["ps100_replay.rs", "ps115_launch.rs", "ps120_mk2.rs", "psctl47.rs", "pslive.rs"]);
}
fn passes(ctl_json: &str) -> Vec<(u8, Vec<String>)> {
    [(118u8, 5u64), (119, 0)].into_iter().map(|(tag, fe)| {
        let ctl = ctl_file(&format!("d115mkp{tag}"), ctl_json); let fl = ra_flags(&ctl); let ex: Vec<&str> = fl.iter().map(|s| s.as_str()).collect(); let l = golden_pass(tag, &ex, arbx::presend::Params { whale_pct: 6.0, tp: 0.20, ..Default::default() }, fe).expect("testdata/presend_parity.json"); let _ = std::fs::remove_file(&ctl); (tag, l.into_iter().map(|l| norm_wall(&l.replace(&ctl, "<ctl>"))).collect())
    }).collect()
}
/// off: the bytes of an engine without the key; log: nothing but its own records and lines more: THE OTHER ARMS CHOOSE AND SEND THE SAME
#[test]
fn dip115_golden_mk2p_absent_off_and_log() {
    let _acct = ACCT_TESTS.lock().unwrap_or_else(|e| e.into_inner()); arbx::feeds::own_fail_watch([0x5Au8; 32]); let rt = tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap(); let _g = rt.enter(); let with = |x: &str| format!("{}, {x}}}", CTL_R124ISH.trim_end().trim_end_matches('}'));
    let cut = |p: Vec<(u8, Vec<String>)>, own: &mut usize| -> Vec<(u8, Vec<String>)> { p.into_iter().map(|(t, l)| (t, l.into_iter().filter_map(|l| {
        if let Some(j) = l.strip_prefix("R ") { let v: serde_json::Value = serde_json::from_str(j).unwrap(); if v["ev"].as_str().is_some_and(|e| e.starts_with("mk2_")) || v.get("dip115p").is_some() { *own += 1; return None; } Some(l) }
        else if let Some(j) = l.strip_prefix("F ") { Some(format!("F {}", cut_key(j, "dip115_markhor2_pools").unwrap_or_else(|| j.to_string()))) } else if l.starts_with("L ") && (l.contains("LEDGER MODES dip115 pools") || l.contains("MK2")) { *own += 1; None } else { Some(l) }
    }).collect())).collect() };
    let base = passes(CTL_R124ISH); let (d0, n0, arms, fills) = ra_digest(&base); assert!(n0 > 30_000 && arms > 0 && fills > 0); assert_eq!(ra_digest(&passes(&with(r#""mk2_pools": "off", "mk2p_grace_ms": 20"#))), ra_digest(&base), "off: nothing written");
    let mut own = 0; let p = cut(passes(&with(r#""mk2_pools": "log""#)), &mut own); let d: Vec<_> = base.iter().zip(&p).flat_map(|(x, y)| x.1.iter().zip(&y.1)).filter(|(a, b)| a != b).take(3).collect(); assert!(own >= 2 && d.is_empty() && ra_digest(&p) == ra_digest(&base), "{own} {d:#?}"); eprintln!("dip115 pools golden: {n0} lines, sha256 {d0}, {own} own");
}
fn wait(what: &str, mut f: impl FnMut() -> bool) { let t = Instant::now(); while !f() { assert!(t.elapsed() < Duration::from_secs(10), "{what}: not within 10 s"); std::thread::sleep(Duration::from_millis(3)); } }
fn threads(name: &str) -> usize { std::fs::read_dir("/proc/self/task").unwrap().filter_map(|t| t.ok()).filter(|t| std::fs::read_to_string(t.path().join("comm")).is_ok_and(|c| c.trim() == name)).count() }
fn buy(s: u64) -> arbx::feeds::ExecInfo { arbx::feeds::ExecInfo { index: s, fee: 5_000, ok: true, trades: vec![arbx::dip::TradeEvent { mint: w(0x41), user: w(4), buy: true, sol: S, tok: 1_000, vsol: 32 * S, vtok: (arbx::seller::KC / 32e9) as u64, fbps: 95, cbps: 30 }], creates: vec![], mayhem: false } }
/// its queue: a full one costs this part a count and nobody waits; on the real thread: on, off, on; the run's end; a panic ends this part alone
#[test]
fn dip115_mk2p_its_queue_and_thread() {
    let _acct = ACCT_TESTS.lock().unwrap_or_else(|e| e.into_inner()); let (mut p, rx) = engine(&[]); let a = |p: &mut PsLive, j: &str| { let k = p.mk2p.k.clone(); p.mk2p_apply(ctl_parse(j.as_bytes(), &k), "t"); };
    p.mk2p_exec(699, &buy(1)); a(&mut p, r#"{"mk2_pools": "log"}"#); let mut bad = buy(2); bad.ok = false; p.mk2p_exec(700, &bad); let t = Instant::now(); for i in 0..Q_TAP as u64 + 100 { p.mk2p_exec(800 + i, &buy(1)); } assert_eq!(p.mk2p.fsh.tap_drop.load(Ordering::Relaxed), 100); assert!(t.elapsed() < Duration::from_secs(5)); a(&mut p, r#"{"mk2_pools": "off"}"#); p.mk2p.parked = None;
    let f = files("thr"); let kw = keys_of(&f, "a.mk2p", ""); p.mk2p.no_threads = false; p.mk2p.no_stream = true; let base = threads("mk2p-core"); let mut slot = A0 as u64;
    let mut feed = |p: &mut PsLive, n: u64| { for _ in 0..n { slot += 1; p.sh.slot.store(slot, Ordering::Relaxed); if let Some(q) = p.mk2p.feed_tx.as_ref() { let _ = q.try_send(Some((ptx(slot as u32, 3, vec![], w(9), vec![]), None))); } if p.mk2p.tap.is_some() { p.mk2p_exec(slot, &buy(1)); } p.mk2p_tick(); std::thread::sleep(Duration::from_millis(5)); } slot };
    for x in ["on", "off", "on"] { a(&mut p, if x == "on" { &kw } else { r#"{"mk2_pools": "off"}"# }); feed(&mut p, 12); let on = p.mk2p.tap.is_some(); if on { wait("it loads its files", || p.mk2p.sh.ready.load(Ordering::Relaxed)); let s = feed(&mut p, 30); wait("it closes its slots", || p.mk2p.sh.closed.load(Ordering::Relaxed) + 4 > s); } wait("its thread", || threads("mk2p-core") == base + on as usize); }
    let j = p.mk2p_finish().unwrap(); assert!(j["ready"] == true && j["mode"] == "log" && j["tx"].as_u64().unwrap() >= 12 && j["dead"] == false && j["keys"]["mk2_pools"] == "log", "{j}"); wait("its thread ends", || threads("mk2p-core") == base); recs(&rx);
    a(&mut p, r#"{"mk2_pools": "off"}"#); p.mk2p.no_threads = true; a(&mut p, &kw); let (mut k, q, fq) = p.mk2p.parked.take().unwrap(); k.panic_at = slot_of(&p) + 12; let (clock, sh) = (p.sh.clone(), p.mk2p.sh.clone()); let h = std::thread::Builder::new().name("mk2p-core".into()).spawn(move || core_thread(k, q, fq, clock)).unwrap(); p.mk2p.no_threads = false; p.mk2p.h = Some(h); let mut slot = slot_of(&p) as u64;
    for _ in 0..40 { slot += 1; p.sh.slot.store(slot, Ordering::Relaxed); if let Some(q) = p.mk2p.feed_tx.as_ref() { let _ = q.try_send(Some((ptx(slot as u32, 3, vec![], w(9), vec![]), None))); } p.mk2p_tick(); std::thread::sleep(Duration::from_millis(5)); } wait("it died", || { p.mk2p_tick(); p.mk2p.dead }); let r = recs(&rx); assert_eq!((r.iter().filter(|r| r["what"] == "arm died" && r["err"] == "asked for by a test").count(), r.iter().filter(|r| r["what"] == "thread died").count()), (1, 1)); assert!(sh.dead.load(Ordering::Relaxed) && p.mk2p.tap.is_none()); a(&mut p, &kw); assert!(p.mk2p.tap.is_none()); assert_eq!(p.mk2p_finish().unwrap()["dead"], true);
}
fn slot_of(p: &PsLive) -> u32 { p.sh.cur_slot() as u32 }
/// THE END OF SLOT t IS JUDGED BY SLOT t ALONE (the way of dip114's own test of it). The engine closes t some ms into t + 1, so trades and tries of t + 1 lie there already. Three orders of the same tape: t + 1 begins with
/// an empty tx and nothing else of it comes before t is closed (as a tape run hands it over) · all of t + 1 is there first · t's last ones come mixed among the first of t + 1. The 201 inputs of every row behind the
/// gate at each close, by their bits, the picks with their names and values and the settled notes must be the same. That this looks: with half of each slot's txs told as the slot's before, nothing of it is
#[test]
fn dip115_mk2p_a_slot_is_judged_without_the_next_one() {
    let f = files("order"); let q: Vec<String> = names().iter().map(|s| s.to_string()).collect(); let t5 = q.iter().position(|n| n == "t0n").unwrap() as i16; f.put("t.mk2p", &mk2q_file(&q, "T", 999_000, 0.5, 0.3, 0.05, 0.8, (t5, 4))); let key = keys_of(&f, "t.mk2p", "");
    // THE TAPE: three pools, one after the other; the holder's sale, others who buy, sell and try at random; drawn once
    let mut x = 88_172_645_463_325_252u64; let mut rnd = move |n: u64| { x ^= x << 13; x ^= x >> 7; x ^= x << 17; x % n }; let (a, z) = (A0, A0 + 130);
    let mut v = [World::new(0x71, A0 + 5, A0 + 70), World::new(0x72, A0 + 9, A0 + 41), World::new(0x73, A0 + 22, A0 + 118)]; let mut bag = vec![[0u64; 3]; 12]; let mut tape: Vec<Vec<PTx>> = Vec::new();
    for s in a..=z {
        let mut n = Vec::new(); for (k, x) in v.iter_mut().enumerate() {
            let mut i = 500; n.extend(x.txs(s)); if s <= x.o { continue; }
            for _ in 0..rnd(4) { let u = rnd(12) as usize; let id = 0x80 + u as u8; let ac = 0xC0 + u as u8; i += 1 + rnd(90) as u32; let h = bag[u][k]; let e = if h > 0 && rnd(3) == 0 { let t = if rnd(2) == 0 { h } else { h / 2 }; bag[u][k] = h - t; x.tr(false, id, ac, t, h) } else { let t = (1 + rnd(30)) * 200_000_000_000; bag[u][k] = h + t; x.tr(true, id, ac, t, h) }; n.push(ptx(s, i, vec![e], w(id), vec![])); }
            for _ in 0..rnd(7) { i += 1 + rnd(30) as u32; n.push(ptx(s, i, vec![], w(0x80 + rnd(12) as u8), vec![x.m])); }
        }
        n.sort_by_key(|x| x.idx); tape.push(n);
    }
    let go = |order: u8, fault: bool| {
        let mut c = K::new(&key); let w3 = [World::new(0x71, A0 + 5, 0), World::new(0x72, A0 + 9, 0), World::new(0x73, A0 + 22, 0)]; let (mut rows, mut held, mut early) = (Vec::new(), Vec::<PTx>::new(), 0usize);
        for (n, txs) in tape.iter().enumerate() {
            let s = a + n as u32; let mut all = txs.clone(); if fault { for x in all.iter_mut().step_by(2).filter(|x| x.evs.first().is_none_or(|e| !matches!(pool::event(&e.1), Some(pool::Ev::Create(_))))) { x.slot -= 1; } }
            // (the curve's side comes from the main loop, before the pool: the same in all three)
            for x in &w3 { let (cr, t) = x.curve(s); if s == x.b { c.book.create(x.m, s as u64, [1; 32]); } for (m, e) in &t { let his = e.i == 7; c.book.post(&arbx::feeds::TokBal { mint: *m, owner: w(if his { HIS } else { 0x31 }), acct: w(if his { 0xA1 } else { 0xB1 }), amount: e.tok as u64 }, s as u64); } if !cr.is_empty() || !t.is_empty() { c.k.curve(s, 5, &cr, &t, at(s, 0)); } }
            c.k.feed(ptx(s, 0, vec![], w(9), vec![]), None, at(s, 1)); let tell = |c: &mut K, v: Vec<PTx>, ms: u64| for (i, x) in v.into_iter().enumerate() { c.k.feed(x, None, at(s, ms + i as u64 / 4)); }; let mut late = Vec::new();
            match order {
                0 => late = all,
                1 => { early += all.len(); tell(&mut c, all, 2); }
                _ => { let rest = all.split_off(all.len() / 2); let (mut old, mut new) = (std::mem::replace(&mut held, rest).into_iter(), all.into_iter()); let mut mix = Vec::new(); loop { let (x, y) = (new.next(), old.next()); if x.is_none() && y.is_none() { break; } early += x.is_some() as usize; mix.extend(x); mix.extend(y); } tell(&mut c, mix, 2); }
            }
            c.k.tick(at(s, 90), s as u64); assert!(n == 0 || c.k.closed == s - 1, "slot {} is closed while slot {s} runs: {}", s - 1, c.k.closed);
            if let Some(core) = c.k.c.as_ref() { let nx = names().len(); for (i, r) in c.k.rows.iter().enumerate() { rows.push((s - 1, *r, core.x[nx * i..nx * (i + 1)].iter().map(|x| x.to_bits()).collect::<Vec<u32>>())); } }
            c.k.sh.launch.answer(|_| None); c.k.sh.accts.answer(Some(&c.book)); tell(&mut c, late, 91);
        }
        c.pump(); let bare = |ev: &str| -> Vec<String> { c.of(ev).into_iter().map(|r| { let mut r = r.clone(); for k in ["t", "clock"] { r.as_object_mut().unwrap().remove(k); } for n in r["names"].as_array_mut().into_iter().flatten() { n.as_object_mut().unwrap().remove("account"); } r.as_object_mut().unwrap().remove("sold_from"); r.to_string() }).collect() };
        (rows, bare("mk2_pick"), bare("mk2_buy"), early)
    };
    let (clean, before, mixed) = (go(0, false), go(1, false), go(2, false)); eprintln!("TEST rows {} | picks {} | settled {} | of the next slot before a close: {} / {} / {}", clean.0.len(), clean.1.len(), clean.2.len(), clean.3, before.3, mixed.3);
    assert!(clean.0.len() > 500 && clean.1.len() > 40 && clean.1.len() < 3 * 125 && !clean.2.is_empty() && clean.3 == 0 && before.3 > 600 && mixed.3 > 300);
    for (n, o) in [("all of t + 1 first", &before), ("mixed", &mixed)] {
        for (x, y) in clean.0.iter().zip(&o.0) { assert!(x == y, "{n}: slot {} {:?} / {:?}: {:?}", x.0, x.1, y.1, (0..x.2.len()).filter(|i| x.2[*i] != y.2[*i]).map(|i| (names()[i], f32::from_bits(x.2[i]), f32::from_bits(y.2[i]))).collect::<Vec<_>>()); } assert_eq!(clean.0.len(), o.0.len());
        assert_eq!(clean.1, o.1, "{n}: the picks"); assert_eq!(clean.2, o.2, "{n}: the settled ones");
    }
    let bad = go(1, true); assert!(clean.0 != bad.0 && clean.1 != bad.1 && clean.2 != bad.2, "the fault made on purpose is not seen");
}

/// WHICH PICKS THE BUYING PART GETS: those of coins seen whole, made in time; none else. A coin whose curve trades were partly lost before its pool opened is not whole; an entry without an account is no account
#[test]
fn dip115_mk2p_what_the_buying_part_gets() {
    let f = files("give"); let key = keys_of(&f, "a.mk2p", ""); let sale = A0 + 60;
    let play = |b: u32, late: bool, hole: Option<u32>| { let mut c = K::new(&key); let (tx, rx) = crossbeam_channel::unbounded(); let sh = Arc::new(LSh::default()); sh.live.store(true, Ordering::SeqCst); c.k.lv = Some((tx, sh)); let mut v = [World::new(0x71, b, sale)];
        for s in A0..=sale { if hole == Some(s) { c.k.fsh.tap_drop.fetch_add(1, Ordering::Relaxed); /* (the loss is seen with the next trade of any coin: a full queue holds thousands) */ c.k.curve(s, 1, &[], &[(w(0x7D), Cv { s, i: 1, buy: true, own: false, u: pool::id(&w(0x31)), sol: 1e9, tok: 1e12 })], at(s, 0)); } if !late { c.play(&mut v, s, s); } else { c.tell(&mut v, s, 1); c.k.sh.launch.answer(|_| None); c.k.tick(at(s, 80), s as u64 + 1); c.k.sh.accts.answer(Some(&c.book)); } } c.pump(); let arms = rx.try_iter().filter(|m| matches!(m, LIn::Arm(_))).count(); (arms, c.of("mk2_pick").len(), c.of("mk2_pick").iter().filter(|r| r["whole"] == true).count()) };
    let (a, n, w_) = play(A0 + 5, false, None); assert!(a > 5 && a == n && w_ == n, "{a} {n} {w_}"); let (a, n, _) = play(A0 - 2, false, None); assert!(a == 0 && n > 5, "launch not seen: {a} {n}"); let (a, n, w_) = play(A0 + 5, true, None); assert!(a == 0 && n > 5 && w_ == n, "late: {a} {n} {w_}");
    let (a, n, w_) = play(A0 + 5, false, Some(A0 + 10)); assert!(a == 0 && n > 5 && w_ == 0, "curve trades lost before the pool: {a} {n} {w_}");
    let mut c = K::new(&key); c.k.held.insert((0, 5), Default::default()); assert!(c.k.acct(0, 5, 0.0) == Err(NO_ACCT) && c.k.acct(0, 6, 0.0) == Err(NO_ACCT));
}
