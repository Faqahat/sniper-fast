// =====================================================================================================================
// dip104 engine tests: SIZER at LOG (ps104_sz1.rs; the pure part's own tests: src/sizer.rs; the instruction's: program/snipe-guard src/tests.rs and
// program/snipe-guard-svm tests/size104.rs)
//  * the keys: ranges, refusals, "live" REFUSED by this build, a key left out; the list's file: read, refused, too old, grown old while running
//  * THE LOG from end to end: a try registered -> the two names and the bag from the book of real balances; a failed landing and a fill -> what the
//    instruction would have read, the cell, the size; the result -> the paper at that size; every cell of the table; no key = no record, no line
//  * the simulator's input (`--ignored`): the engine's exact tries with the SIZE instruction for a real token's recorded accounts
// =====================================================================================================================
use super::*;
use super::super::ps43_guard as g43m;
use arbx::jitotip as jt;
use arbx::ps43_book::{TBook, TokBal};
type POut = pslive::Out;

const ME: Pk = [0x5A; 32];
const S: u64 = 1_000_000_000;
const TOK: u64 = 1_000_000;
struct C { p: PsLive, atx: crossbeam_channel::Sender<Att>, orx: crossbeam_channel::Receiver<POut>, recs: Vec<serde_json::Value>, lines: Vec<String>, seq: u64, dir: std::path::PathBuf }
impl C {
    fn new(tag: &str) -> C {
        let a: Vec<String> = ["snipe_engine", "--dip", "--live", "--presend-shadow", "--presend-live", "--presend-live-routes", "default=helius-ps", "--presend-live-size-sol", "0.49", "--presend-live-cu-limit", "110000", "--presend-live-tbal", "on", "--presend-live-fam-log"].iter().map(|s| s.to_string()).collect();
        let mut cfg = Cfg::from_argv(&a, &arbx::presend::Params::default(), true, 1_000_000_000).unwrap().unwrap();
        cfg.dry = true;
        let (mut p, atx, orx) = PsLive::for_test(cfg, ME);
        p.d43.book = Some(TBook::new());
        let dir = std::env::temp_dir().join(format!("dip104_sz1_{}_{tag}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let mut c = C { p, atx, orx, recs: Vec::new(), lines: Vec::new(), seq: 0, dir };
        c.drain(); c.recs.clear(); c.lines.clear();
        c
    }
    fn keys(&mut self, j: &str) {
        self.p.sz1_apply(ctl_parse(format!("{{{j}}}").as_bytes(), self.p.cfg.size_cap), "t");
        let t = Instant::now();
        while self.p.bh90.sz1.loading { self.p.sz1_tick(); std::thread::sleep(Duration::from_millis(1)); assert!(t.elapsed() < Duration::from_secs(5)); }
        self.drain();
    }
    fn drain(&mut self) { for o in self.orx.try_iter() { match o { POut::Rec(v) => self.recs.push(v), POut::Line(l) => self.lines.push(l) } } let _ = self.p.take_cmds(); }
    fn g(&self) -> &Sz1 { &self.p.bh90.sz1 }
    /// the program check polls NOW and its answer is taken
    fn poll(&mut self) {
        self.p.bh90.sz1.gd.asked = None;
        self.p.sz1_tick();
        let t = Instant::now();
        while self.p.bh90.sz1.gd.loading { self.p.sz1_tick(); std::thread::sleep(Duration::from_millis(1)); assert!(t.elapsed() < Duration::from_secs(5)); }
        self.p.sz1_tick();
        self.drain();
    }
    fn ev(&self, k: &str) -> Vec<serde_json::Value> { self.recs.iter().filter(|r| r["ev"] == k).cloned().collect() }
    /// a list file of `paid` wallets built `age_h` hours ago; -> its key
    fn list(&self, name: &str, paid: &[Pk], age_h: f64) -> String {
        let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_secs();
        let days: Vec<String> = (0..7).map(|i| format!("run_2026121{i}_0400")).collect();
        let j = serde_json::json!({"day": "run_20261226_0340", "built_from": days, "built_unix": now - (age_h * 3600.0) as u64, "n_sellers": paid.len() + 5, "n_paid": paid.len(),
            "paid": paid.iter().map(|k| (bs58::encode(k).into_string(), serde_json::json!([4, 0.012]))).collect::<serde_json::Map<_, _>>(), "known": {}});
        let f = self.dir.join(name);
        std::fs::write(&f, j.to_string()).unwrap();
        format!("\"sz1_ledger\": \"{}\"", f.display())
    }
    fn book(&mut self) -> &mut TBook { self.p.d43.book.as_mut().unwrap() }
    fn hold(&mut self, mint: Pk, owner: Pk, amount: u64, slot: u64) { let mut acct = owner; acct[0] ^= 0xFF; self.book().post(&TokBal { mint, owner, acct, amount }, slot); }
    /// one registered try of window `w` signed at the curve (vsol, vtok) with the limit price `lim`. -> its signature
    fn tri(&mut self, w: u64, n: u32, mint: Pk, slot: u64, vsol: u64, vtok: u64, lim: f64) -> [u8; 64] {
        self.seq += 1;
        let mut sig = [0u8; 64]; sig[..8].copy_from_slice(&self.seq.to_be_bytes()); sig[8] = 0x04; sig[9] = 0x51;
        self.atx.send(Att { sp: None, w, n, mint, sig, tag: pl::PS_TAG | (0xD104 << 32) | self.seq, path: "helius-ps".into(), client: "AgaveBam".into(), slot, deadline: slot + 1, lim, min_out: 1, p_sign: vsol as f64 / vtok as f64,
            sign_pos: (slot, 0, 0), t_send: slot * 1_000_000, roles: pl::Roles { guard: Some(2), ata: Some(3), buy: Some(5), tip: Some(6) }, tip: 1_000_000, wst: "written", ob6: 0.0, grd: pslive::Grd::default(), fa: None, bd: None,
            x46: psprobe46::X46 { spend: 490_000_000, fr: 0.0125, sv: vsol, st: vtok, min: 1, ..Default::default() }, rf: None, rg: None, rv7: None }).unwrap();
        self.p.drain_atts();
        sig
    }
    /// another wallet's trade of the coin lands (the curve after it: vsol)
    fn trade(&mut self, mint: Pk, user: Pk, buy: bool, sol: u64, tok: u64, vsol: u64, vtok: u64, slot: u64, idx: u64, l: &Launch) {
        self.seq += 1;
        let mut sig = [0u8; 64]; sig[..8].copy_from_slice(&self.seq.to_be_bytes()); sig[8] = 0x77;
        let x = arbx::feeds::ExecInfo { index: idx, fee: 5_000, ok: true, trades: vec![arbx::dip::TradeEvent { mint, sol, tok, buy, user, vsol, vtok, fbps: 95, cbps: 30 }], creates: vec![], mayhem: false };
        let a = arbx::feeds::Arrival { feed: 0, slot, t_rx: slot * 1_000_000 + idx, t_decoded: slot * 1_000_000 + idx, executed: Some(true), tx: arbx::tx::Tx { sig, keys: vec![user], ..Default::default() }, poh: None, raw: arbx::feeds::RawTx::None, exec: Some(Arc::new(x.clone())) };
        let l = l.clone();
        self.p.on_exec(&a, &x, slot, move |_: &Pk| Some(l.clone()), &|_| false, None);
        self.drain();
    }
    /// our try lands failed
    fn fails(&mut self, sig: [u8; 64], slot: u64, idx: u64) {
        let x = arbx::feeds::ExecInfo { index: idx, fee: 5_110, ok: false, trades: vec![], creates: vec![], mayhem: false };
        let a = arbx::feeds::Arrival { feed: 0, slot, t_rx: slot * 1_000_000 + idx, t_decoded: slot * 1_000_000 + idx, executed: Some(false), tx: arbx::tx::Tx { sig, keys: vec![ME], ..Default::default() }, poh: None, raw: arbx::feeds::RawTx::None, exec: Some(Arc::new(x)) };
        self.p.on_arrival(&a, slot);
        self.drain();
    }
    /// our try lands with a buy of `sol` for `tok` at the curve (vsol, vtok) before it
    fn fills(&mut self, sig: [u8; 64], mint: Pk, sol: u64, tok: u64, vsol: u64, vtok: u64, slot: u64, idx: u64, l: &Launch) -> serde_json::Value {
        let buy = arbx::dip::TradeEvent { mint, sol, tok, buy: true, user: ME, vsol: vsol + sol, vtok: vtok - tok, fbps: 95, cbps: 30 };
        let x = arbx::feeds::ExecInfo { index: idx, fee: 5_110, ok: true, trades: vec![buy], creates: vec![], mayhem: false };
        let a = arbx::feeds::Arrival { feed: 0, slot, t_rx: slot * 1_000_000 + idx, t_decoded: slot * 1_000_000 + idx, executed: Some(true), tx: arbx::tx::Tx { sig, keys: vec![ME], ..Default::default() }, poh: None, raw: arbx::feeds::RawTx::None, exec: Some(Arc::new(x.clone())) };
        self.p.on_arrival(&a, slot);
        let l = l.clone();
        self.p.on_exec(&a, &x, slot, move |_: &Pk| Some(l.clone()), &|_| false, None);
        self.drain();
        self.ev("presend_live_fill").pop().expect("a fill")
    }
}
impl Drop for C { fn drop(&mut self) { let _ = std::fs::remove_dir_all(&self.dir); } }
/// CROWDEXIT's guard as r148 carries it (our program, the wallet through the allowlist account)
fn g43() -> g43m::G43 { g43m::G43 { mode: g43m::Mode::Holders, program: arbx::tx::pk(super::super::ps68_cx::PROGRAM_DEF), n: 16, theta: 0.9, max_leavers: 2, min_pct: 0.3, ab: false, allowlist: Some(arbx::tx::pk("GCvd3m9sBRXyceWQAC3nJSgViHcYFXCXMwjvsDch2zxp")), max_age_ms: 600_000, curve_deep: None, floor_rearm: true } }

#[test]
fn dip104_sz1_ctl_parse() {
    let cap = 1_000_000_000;
    let c = ctl_parse(format!(r#"{{"sz1": "log", "sz1_who": "paid", "sz1_top": 0.75, "sz1_ledger": "/x/l.json", "sz1_ledger_max_age_h": 30, "sz1_guard_sha256": "{}", "sz1_guard_poll_s": 30, "other": 1}}"#, "Ab".repeat(32)).as_bytes(), cap).unwrap();
    assert!(c.any && c.errs.is_empty() && c.vals.iter().all(|v| matches!(v.1, Kv::Val(_))));
    let c = ctl_parse(br#"{"other": 1, "sp1": "log"}"#, cap).unwrap();
    assert!(!c.any && c.vals.iter().all(|v| matches!(v.1, Kv::Absent)));
    for (k, v) in [("sz1", "\"on\""), ("sz1", "1"), ("sz1_who", "\"both\""), ("sz1_who", "1"), ("sz1_top", "0"), ("sz1_top", "1.01"), ("sz1_top", "0.75001"), ("sz1_top", "\"0.75\""), ("sz1_top", "-1"), ("sz1_ledger", "\"\""), ("sz1_ledger", "3"),
        ("sz1_ledger_max_age_h", "0.5"), ("sz1_ledger_max_age_h", "169"), ("sz1_guard_sha256", "\"abc\""), ("sz1_guard_sha256", "7"), ("sz1_guard_poll_s", "4"), ("sz1_guard_poll_s", "601"), ("sz1_guard_poll_s", "20.5"), ("sz1_guard", "\"x\""), ("sz1_mid", "0.6"), ("sz1_low", "0.1"), ("sz1_left", "0.5"), ("sz1_mode", "\"live\""), ("sizer", "\"live\"")] {
        let c = ctl_parse(format!("{{\"{k}\": {v}}}").as_bytes(), cap).unwrap();
        assert_eq!((c.any, c.errs.len(), c.errs[0].0.as_str()), (true, 1, k), "{k}: {v}");
    }
    // the top size: up to the run's per-buy cap, on the instruction's unit
    for (v, ok) in [("0.0001", true), ("0.49", true), ("0.75", true), ("1.0", true), ("1.5", false)] { assert_eq!(ctl_parse(format!("{{\"sz1_top\": {v}}}").as_bytes(), cap).unwrap().errs.is_empty(), ok, "{v}"); }
    assert!(ctl_parse(br#"{"sz1_top": 1.5}"#, 2 * cap).unwrap().errs.is_empty() && !ctl_parse(br#"{"sz1_top": 6.6}"#, 10 * cap).unwrap().errs.is_empty());
    assert!(ctl_parse(b"[1]", cap).is_err() && ctl_parse(b"{", cap).is_err());
    assert!(!RELEASED, "this build's lock");
}

/// THE KEYS, THE LOCK, THE LIST
#[test]
fn dip104_sz1_keys_lock_and_list() {
    let _acct = ACCT_TESTS.lock().unwrap_or_else(|e| e.into_inner());
    let mut c = C::new("keys");
    // no key: nothing at all; "off": nothing
    c.keys("\"dip_x\": 1");
    assert!(!c.g().used && c.recs.is_empty() && c.lines.is_empty());
    c.keys("\"sz1\": \"off\", \"sz1_top\": 0.75");
    assert!(!c.g().used && c.recs.is_empty() && c.lines.is_empty() && c.p.sz1_fs().is_none() && c.p.sz1_finish().is_none());
    // log: said; the default name is the biggest holder, the top size 0.49
    c.keys("\"sz1\": \"log\"");
    assert!(c.g().used && c.g().eff.0 == M3::Log && c.g().k.who == Who::Top && c.g().k.top == 490_000_000 && !c.g().refused);
    assert!(c.lines.iter().any(|l| l.contains("SIZER LOG: every try as today") && l.contains("the biggest holder") && l.contains("top 0.4900 / middle 0.49 / low 0.25")), "{:?}", c.lines);
    // LIVE IS REFUSED BY THIS BUILD: said aloud, a record, it runs as log; said once, and again after the key read something else
    let n = c.lines.len();
    c.keys("\"sz1\": \"live\", \"sz1_who\": \"paid\", \"sz1_top\": 0.75");
    assert!(c.g().eff.0 == M3::Log && c.g().refused && c.g().k.mode == M3::Live && c.g().k.who == Who::Paid && c.g().k.top == 750_000_000);
    assert!(c.lines[n..].iter().any(|l| l.contains("\"live\" is REFUSED: this build has no sending part")) && c.lines[n..].iter().any(|l| l.contains("SIZER LOG (live REFUSED by this build)") && l.contains("the biggest paid dumper")), "{:?}", &c.lines[n..]);
    let r = c.ev("presend_live_ledger_mode").into_iter().find(|r| r["ok"] == false && r["err"] == "live is refused by this build").expect("the refusal's record");
    assert_eq!((r["key"].as_str(), r["kept"].as_str()), (Some("sz1"), Some("log")));
    let n = c.lines.len();
    c.keys("\"sz1\": \"live\", \"sz1_who\": \"paid\", \"sz1_top\": 0.75");
    assert_eq!(c.lines.len(), n, "the same file again: nothing more is said");
    c.keys("\"sz1\": \"log\", \"sz1_who\": \"paid\", \"sz1_top\": 0.75"); c.keys("\"sz1\": \"live\", \"sz1_who\": \"paid\", \"sz1_top\": 0.75");
    assert!(c.g().refused && c.g().eff.0 == M3::Log && c.lines[n..].iter().filter(|l| l.contains("is REFUSED: this build")).count() == 1);
    // bad values: refused aloud, the old ones stay; a key left out is its default
    let n = c.lines.len();
    c.keys("\"sz1\": \"log\", \"sz1_who\": \"biggest\", \"sz1_top\": 1.5, \"sz1_mid\": 0.6");
    assert!(c.g().k.who == Who::Paid && c.g().k.top == 750_000_000 && ["\"sz1_who\" REFUSED", "\"sz1_top\" REFUSED", "\"sz1_mid\" REFUSED"].iter().all(|w| c.lines[n..].iter().any(|l| l.contains(w))), "{:?}", &c.lines[n..]);
    c.keys("\"sz1\": \"log\"");
    assert!(c.g().k.who == Who::Top && c.g().k.top == 490_000_000);
    // THE LIST: read; a second file that is too old: refused aloud and NO list stays; a broken one; a missing one
    let (a, b) = ([0xA1u8; 32], [0xB2u8; 32]);
    let f = c.list("l1.json", &[a, b], 2.0);
    c.keys(&format!("\"sz1\": \"log\", {f}"));
    assert!(c.g().led.as_ref().is_some_and(|l| l.paid.len() == 2 && l.is_paid(&a)) && c.g().led_err.is_none());
    let r = c.ev("sz1_ledger").pop().unwrap();
    assert!(r["ok"] == true && r["paid"] == 2 && r["day"] == "run_20261226_0340" && (r["age_h"].as_f64().unwrap() - 2.0).abs() < 0.01, "{r}");
    assert!(c.lines.iter().any(|l| l.contains("SIZER LIST of run_20261226_0340: 2 paid dumpers")));
    let f2 = c.list("l2.json", &[a], 40.0);
    c.keys(&format!("\"sz1\": \"log\", {f2}"));
    assert!(c.g().led.is_none() && c.g().led_err.as_ref().is_some_and(|e| e.contains("40.0 h old: older than \"sz1_ledger_max_age_h\" 36")), "{:?}", c.g().led_err);
    assert!(c.lines.iter().any(|l| l.contains("SIZER LIST REFUSED") && l.contains("no paid-dumper name until a good list is there")));
    c.keys(&format!("\"sz1\": \"log\", {f2}, \"sz1_ledger_max_age_h\": 48"));
    assert!(c.g().led.is_some(), "the same file under a longer limit");
    std::fs::write(c.dir.join("l3.json"), "{\"day\": \"x\"}").unwrap();
    c.keys(&format!("\"sz1\": \"log\", \"sz1_ledger\": \"{}\"", c.dir.join("l3.json").display()));
    assert!(c.g().led.is_none() && c.g().led_err.as_ref().is_some_and(|e| e.contains("built_unix")));
    c.keys(&format!("\"sz1\": \"log\", \"sz1_ledger\": \"{}\"", c.dir.join("none.json").display()));
    assert!(c.g().led.is_none() && c.g().led_err.as_ref().is_some_and(|e| e.contains("No such file")));
    // A LIST THAT GROWS OLD WHILE RUNNING is dropped aloud at the next status
    let f = c.list("l4.json", &[a], 35.999);
    c.keys(&format!("\"sz1\": \"log\", {f}"));
    assert!(c.g().led.is_some());
    c.p.bh90.sz1.led = c.g().led.as_ref().map(|l| Arc::new(Ledger { built_unix: l.built_unix - 60, ..(**l).clone() }));
    let n = c.lines.len();
    c.p.bh90.sz1.status_at_zero(); c.p.sz1_tick(); c.drain();
    assert!(c.g().led.is_none() && c.lines[n..].iter().any(|l| l.contains("SIZER LIST REFUSED") && l.contains("older than")), "{:?}", &c.lines[n..]);
    let s = c.ev("sz1_status").pop().unwrap();
    assert!(s["mode"] == "log" && s["ledger"]["err"].as_str().unwrap().contains("older than") && s["ledger"]["day"].is_null() && s["rule"]["left"] == 0.75 && s["rule"]["d1"] == 0.75 && s["rule"]["d2"] == 1.5, "{s}");
    assert_eq!(c.p.sz1_fs().unwrap()["sz1"], "log");
    // off again: silent from then on
    c.keys("\"sz1\": \"off\"");
    assert!(c.g().eff.0 == M3::Off && c.g().led.is_none() && c.lines.iter().any(|l| l.contains("SIZER OFF")));
}

/// THE LOG FROM END TO END, every cell. A coin at 40 SOL of reserve; tries signed with a limit 12 % under the price; the biggest holder H (30 M tokens, not on
/// the list), the paid dumper P (20 M, on the list, 0.94 SOL of push at 40 SOL... so the test's curve stands higher), a small one
#[test]
fn dip104_sz1_log_end_to_end() {
    let _acct = ACCT_TESTS.lock().unwrap_or_else(|e| e.into_inner());
    let _h = super::super::ps79_cx2::Hold::take(); // the live floor sets are one per process
    arbx::feeds::own_fail_watch(ME);
    let mut c = C::new("log");
    let (h, p, q) = ([0xA1u8; 32], [0xB2u8; 32], [0xC3u8; 32]);
    let f = c.list("l.json", &[p], 1.0);
    c.keys(&format!("\"sz1\": \"log\", \"sz1_top\": 0.75, {f}"));
    let k = 30e9 * 1.073e15;
    let cv = |v: u64| (v, (k / v as f64) as u64);
    let (v0, t0) = cv(60 * S);
    let lim = (v0 as f64 / t0 as f64) * 0.88;
    let vl = sz::vl_of(lim, v0, t0);
    assert!((vl as f64 / 1e9 - 60.0 * 0.88f64.sqrt()).abs() < 1e-6);
    // a run of windows, each on its own coin with the same holders: (he sold?, depth at the landing in SOL) -> the cell under each name
    let cases: [(u64, u64, f64, &str, &str); 6] = [
        // (H's balance at the landing in M tokens, P's, depth, the cell by the biggest holder, by the paid dumper)
        (30, 20, 0.30, "LOW", "LOW"), (30, 20, 1.00, "LOW", "LOW"), (30, 20, 2.00, "MIDDLE", "MIDDLE"),
        (10, 20, 0.30, "MIDDLE", "LOW"), (10, 15, 1.00, "TOP", "TOP"), (30, 0, 2.00, "MIDDLE", "TOP")];
    for (i, (hb, pb, depth, top, paid)) in cases.into_iter().enumerate() {
        let (w, mint, slot) = (101 + i as u64, [0x30 + i as u8; 32], 5_000 + 10 * i as u64);
        let l = snipe_build::launch_from_target(mint, [0x0C; 32]);
        c.book().create(mint, slot - 100, l.bonding_curve);
        c.hold(mint, h, 30_000_000 * TOK, slot - 50); c.hold(mint, p, 20_000_000 * TOK, slot - 50); c.hold(mint, q, 5_000_000 * TOK, slot - 50); c.hold(mint, ME, 99_000_000 * TOK, slot - 50);
        // (the first window has CROWDEXIT's live floor set, and the biggest holder's token account is one of its floors: SIZE would need no new key for him)
        if i == 0 { let mut hs = g43m::HSet::default(); let mut ha = h; ha[0] ^= 0xFF; hs.f[0] = (ha, 27_000_000, h); hs.f[1] = ([0xEE; 32], 1_000_000, [0xEF; 32]); hs.n = 2; hs.why = g43m::WHY_OK; hs.t_snap = arbx::fast::mono_ns();
            super::super::ps79_cx2::test_live_set(w, Some(Arc::new(super::super::ps68_cx::CxLive { g: g43(), h: hs, nosnap: false, ga: None }))); }
        // two tries signed in `slot`; then the dump: the holders' balances and the curve as the landing finds them
        let s1 = c.tri(w, 1, mint, slot, v0, t0, lim);
        let s2 = c.tri(w, 2, mint, slot, v0, t0, lim);
        c.hold(mint, h, hb * 1_000_000 * TOK, slot); c.hold(mint, p, pb * 1_000_000 * TOK, slot);
        let (vd, td) = cv(vl - (depth * 1e9) as u64);
        c.trade(mint, q, false, v0 - vd, td - t0, vd, td, slot, 3, &l);
        // try 1 lands failed, try 2 fills behind it
        c.fails(s1, slot, 7);
        let sol = 484_000_000u64;
        let tok = (td as u128 * sol as u128 / (vd as u128 + sol as u128)) as u64;
        let fr = c.fills(s2, mint, sol, tok, vd, td, slot, 9, &l);
        if i == 0 { super::super::ps79_cx2::test_live_set(w, None); }
        let z = &fr["sz1"];
        assert_eq!((z["top"]["in_floors"].as_bool(), z["paid"]["in_floors"].as_bool()), if i == 0 { (Some(true), Some(false)) } else { (None, None) }, "case {i}: {z}");
        assert_eq!((z["who"].as_str(), z["cell"].as_str(), z["top"]["cell"].as_str(), z["paid"]["cell"].as_str(), z["top"]["cell_plan"].as_str(), z["paid"]["cell_plan"].as_str()), (Some("top"), Some(top), Some(top), Some(paid), Some(top), Some(paid)), "case {i}: {z}");
        assert_eq!((z["top"]["wallet"].as_str().unwrap(), z["paid"]["wallet"].as_str().unwrap(), z["top"]["bag"].as_u64(), z["paid"]["bag"].as_u64(), z["pd_n"].as_u64(), z["holders"].as_u64()), (&b58(&h)[..], &b58(&p)[..], Some(30_000_000 * TOK), Some(20_000_000 * TOK), Some(1), Some(3)), "our own wallet is not a holder: {z}");
        assert_eq!((z["top"]["held"].as_u64(), z["paid"]["held"].as_u64(), z["top"]["sold"].as_bool(), z["paid"]["sold"].as_bool()), (Some(hb * 1_000_000 * TOK), Some(pb * 1_000_000 * TOK), Some(hb <= 22), Some(pb <= 15)));
        assert!((z["D"].as_f64().unwrap() - depth).abs() < 2e-4 && (z["d"].as_f64().unwrap() - depth).abs() < 2e-4 && z["vl"].as_u64() == Some(vl), "the depth by the plan's formula and by the instruction's reading: {z}");
        let size = |cell: &str| match cell { "TOP" => 0.75, "MIDDLE" => 0.49, _ => 0.25 };
        assert_eq!((z["size"].as_f64(), z["top"]["size"].as_f64(), z["paid"]["size"].as_f64()), (Some(size(top)), Some(size(top)), Some(size(paid))));
        // the failed try's landing: the same reading two places earlier
        c.p.tick(slot + 30, None); c.drain();
        let lr = c.ev("presend_attempt_land").into_iter().find(|r| r["w"] == w && r["n"] == 1).expect("the failed try's landing");
        assert_eq!((lr["sz1"]["cell"].as_str(), lr["sz1"]["paid"]["cell"].as_str(), lr["sz1"]["vsol"].as_u64()), (Some(top), Some(paid), Some(vd)), "{lr}");
        // THE RESULT: sold two slots later a little higher; the paper at the table's size beside the real money
        let mut sl = serde_json::json!({"ev": "presend_live_sell_land", "w": w, "mint": b58(&mint), "sol": 505_000_000u64});
        c.p.sz1_rec(&mut sl);
        let mut rz = serde_json::json!({"ev": "presend_live_realized", "w": w, "mint": b58(&mint), "pnl": 9_000_000i64, "buys": [{"sig": "x"}]});
        c.p.sz1_rec(&mut rz);
        let r = &rz["sz1"];
        assert_eq!((r["cell"].as_str(), r["pnl"].as_f64(), r["size"].as_f64()), (Some(top), Some(0.009), Some(size(top))), "{r}");
        let fl = sz::Fill { s: 0.484, tok: tok as f64, v: vd as f64 / 1e9, sell: 0.505, pnl: 0.009 };
        let want = sz::pnl_at(&fl, size(top));
        assert!((r["paper"].as_f64().unwrap() - want.0).abs() < 2e-5 && (r["paper_cautious"].as_f64().unwrap() - want.1).abs() < 2e-5, "{r} {want:?}");
        // a winner: the bigger size earns more on paper, the smaller one less
        let pp = r["paper"].as_f64().unwrap();
        assert!(match top { "TOP" => pp > 0.009, "LOW" => pp < 0.009, _ => (pp - 0.009).abs() < 1e-3 }, "{top}: {pp}");
    }
    // the counts: by the biggest holder TOP 1 / MIDDLE 3 / LOW 2; by the paid dumper TOP 2 / MIDDLE 1 / LOW 3; the plan's formula agrees on all six
    c.p.bh90.sz1.status_at_zero(); c.p.sz1_tick(); c.drain();
    let s = c.ev("sz1_status").pop().unwrap();
    let n = |k: &str, cell: &str, f: &str| s[k][cell][f].as_u64().unwrap();
    assert_eq!([n("top", "TOP", "fills"), n("top", "MIDDLE", "fills"), n("top", "LOW", "fills"), n("top", "NONE", "fills")], [1, 3, 2, 0], "{s}");
    assert_eq!([n("paid", "TOP", "fills"), n("paid", "MIDDLE", "fills"), n("paid", "LOW", "fills"), n("top", "TOP", "tries"), n("top", "LOW", "results")], [2, 1, 3, 2, 2]);
    assert_eq!((s["plan_formula"]["same"].as_u64(), s["plan_formula"]["other"].as_u64(), s["sizes"][0].as_f64(), s["who"].as_str()), (Some(6), Some(0), Some(0.75), Some("top")));
    assert_eq!((s["window_slots"]["named"].as_u64(), s["window_slots"]["with_floors"].as_u64(), s["window_slots"]["top_is_a_floor"].as_u64(), s["window_slots"]["paid_is_a_floor"].as_u64()), (Some(6), Some(1), Some(1), Some(0)));
    assert!((s["top"]["MIDDLE"]["pnl"].as_f64().unwrap() - 0.027).abs() < 1e-9 && s["top"]["TOP"]["paper"].as_f64().unwrap() > 0.009);
    assert!(c.lines.iter().any(|l| l.starts_with("SZ1 status: LOG | the name: top | sizes 0.7500 / 0.49 / 0.25 | TOP 1 fills")), "{:?}", c.lines.last());
    if let Ok(f) = std::env::var("DIP104_SZ1_STATUS") { std::fs::write(f, c.ev("sz1_status").iter().map(|x| x.to_string() + "\n").collect::<String>()).unwrap(); } // for the monitor's test
    let fin = c.p.finish(9_000, None);
    assert_eq!(fin["dip104_sizer"]["top"]["LOW"]["fills"].as_u64(), Some(2));
    // "sz1_who": "paid": the cell on the record is the paid dumper's; a coin without a paid dumper among the 16: "NONE", today's size
    c.keys(&format!("\"sz1\": \"log\", \"sz1_who\": \"paid\", \"sz1_top\": 0.75, {f}"));
    let (w, mint, slot) = (201u64, [0x61u8; 32], 7_000u64);
    let l = snipe_build::launch_from_target(mint, [0x0C; 32]);
    c.book().create(mint, slot - 100, l.bonding_curve);
    c.hold(mint, h, 30_000_000 * TOK, slot - 50); c.hold(mint, q, 5_000_000 * TOK, slot - 50);
    let s1 = c.tri(w, 1, mint, slot, v0, t0, lim);
    let (vd, td) = cv(vl - 2 * S);
    c.trade(mint, q, false, v0 - vd, td - t0, vd, td, slot, 3, &l);
    let fr = c.fills(s1, mint, 484_000_000, (td as u128 * 484_000_000 / (vd as u128 + 484_000_000)) as u64, vd, td, slot, 9, &l);
    let z = &fr["sz1"];
    assert_eq!((z["who"].as_str(), z["cell"].as_str(), z["size"].as_f64(), z["top"]["cell"].as_str(), z["paid"].is_null(), z["pd_n"].as_u64()), (Some("paid"), Some("NONE"), Some(0.49), Some("MIDDLE"), true, Some(0)), "{z}");
    // a coin the book does not know: said on the record, no cell
    let s1 = c.tri(301, 1, [0x62; 32], 7_100, v0, t0, lim);
    c.fails(s1, 7_100, 4); c.p.tick(7_140, None); c.drain();
    let lr = c.ev("presend_attempt_land").into_iter().find(|r| r["w"] == 301).unwrap();
    assert_eq!((lr["sz1"]["why"].as_str(), lr["sz1"]["cell"].as_str(), lr["sz1"]["top"].is_null()), (Some("not_in_book"), Some("NONE"), true), "{lr}");
}

/// NO KEY = NOT ONE RECORD, LINE OR FIELD OF THIS PART: the same tries, landing and fill without "sz1"
#[test]
fn dip104_sz1_absent_is_silent() {
    let _acct = ACCT_TESTS.lock().unwrap_or_else(|e| e.into_inner());
    arbx::feeds::own_fail_watch(ME);
    let run = |key: Option<&str>| {
        let mut c = C::new(if key.is_some() { "on" } else { "absent" });
        if let Some(k) = key { c.keys(k); }
        let (mint, slot, v0, t0) = ([0x41u8; 32], 6_000u64, 60 * S, (30e9 * 1.073e15 / 60e9) as u64);
        let l = snipe_build::launch_from_target(mint, [0x0C; 32]);
        c.book().create(mint, slot - 100, l.bonding_curve);
        c.hold(mint, [0xA1; 32], 30_000_000 * TOK, slot - 50);
        let lim = v0 as f64 / t0 as f64 * 0.88;
        let (s1, s2) = (c.tri(1, 1, mint, slot, v0, t0, lim), c.tri(1, 2, mint, slot, v0, t0, lim));
        c.fails(s1, slot, 7);
        c.fills(s2, mint, 484_000_000, 3_000_000 * TOK, 55 * S, (30e9 * 1.073e15 / 55e9) as u64, slot, 9, &l);
        c.p.tick(slot + 30, None); c.p.sz1_tick(); c.drain();
        let fin = c.p.finish(slot + 100, None);
        (std::mem::take(&mut c.recs), std::mem::take(&mut c.lines), fin)
    };
    let (r0, l0, f0) = run(None);
    assert!(r0.iter().all(|r| r.get("sz1").is_none() && !r["ev"].as_str().unwrap_or("").starts_with("sz1") && r.get("dip104").is_none()) && l0.iter().all(|l| !l.contains("SIZER") && !l.contains("SZ1")) && f0.get("dip104_sizer").is_none());
    assert!(r0.iter().any(|r| r["ev"] == "presend_live_fill") && r0.iter().any(|r| r["ev"] == "presend_attempt_land"));
    // with "sz1": "off" the same; with "log" the same records plus this part's own, and nothing else differs
    let (r1, l1, _) = run(Some("\"sz1\": \"off\""));
    assert_eq!((r1.len(), l1.len()), (r0.len(), l0.len()));
    let (r2, _, f2) = run(Some("\"sz1\": \"log\""));
    // (the filter state's own record says the new switch, and its version "fv" / fingerprint "fh" on other records move with it: this part's too)
    let own = |r: &serde_json::Value| r["ev"].as_str().unwrap_or("").starts_with("sz1") || r.get("dip104").is_some() || r["ev"] == "presend_live_filter_state";
    let cut = |v: &[serde_json::Value]| v.iter().filter(|r| !own(r)).map(|r| { let mut o = r.as_object().unwrap().clone(); o.remove("sz1"); for k in ["t", "t_rx", "at", "fh", "fv"] { o.remove(k); } (r["ev"].as_str().unwrap_or("").to_string(), serde_json::Value::Object(o).to_string()) }).collect::<Vec<_>>();
    let (a, b) = (cut(&r0), cut(&r2));
    assert_eq!(a.iter().map(|x| &x.0).collect::<Vec<_>>(), b.iter().map(|x| &x.0).collect::<Vec<_>>(), "the same records in the same order");
    for (x, y) in a.iter().zip(&b) { assert!(x.1 == y.1 || x.0 == "run_end", "{} differs:\n{}\n{}", x.0, x.1, y.1); }
    assert!(r2.iter().filter(|r| own(r)).all(|r| r["ev"] != "presend_live_filter_state" || r.to_string().contains("dip104_sizer")), "a filter state record only for this part's own switch");
    assert!(r2.iter().any(|r| r["ev"] == "presend_live_fill" && r["sz1"]["cell"].is_string()) && f2["dip104_sizer"]["mode"] == "log");
}

/// a chain for the check's reader: accounts by key; "down" = every read fails
#[derive(Default)]
struct Chain { accts: FxHashMap<Pk, (Pk, Vec<u8>)>, down: Option<String>, calls: u32 }
fn mock(ch: &Arc<Mutex<Chain>>) -> Reader {
    let c = ch.clone();
    Arc::new(move |keys: &[Pk]| { let mut g = c.lock().unwrap(); g.calls += 1; if let Some(e) = &g.down { return Err(e.clone()); } Ok(keys.iter().map(|k| g.accts.get(k).cloned()).collect()) })
}
/// `so` is deployed at `program` in `slot` with this upgrade authority (None: final), in a data account with room behind the code
fn deploy(ch: &Arc<Mutex<Chain>>, program: Pk, so: &[u8], slot: u64, auth: Option<Pk>) {
    let (p, d) = gh::accounts_of(&program, so, slot, auth, 45 + 40_000);
    let k = gh::keys(&program);
    let mut g = ch.lock().unwrap();
    g.accts.insert(k[0], (gh::LOADER_V3, p)); g.accts.insert(k[1], (gh::LOADER_V3, d));
}

/// THE GUARD PROGRAM'S CHECK with a mock read RPC: the right hash, a wrong one, none; a change while running (the code, the upgrade authority alone, the same
/// code deployed again); the RPC down at the start and while live; a program nobody can upgrade; no reader at all. The build's lock is lifted for these
/// engines only, so that "live" can be seen to come and go; the last part keeps the lock: both refusals stand side by side
#[test]
fn dip104_sz1_guard_program_check() {
    let _acct = ACCT_TESTS.lock().unwrap_or_else(|e| e.into_inner());
    const V06: &[u8] = include_bytes!("../../../program/snipe-guard/release/snipe_guard_v06.so");
    const V05: &[u8] = include_bytes!("../../../program/snipe-guard/release/snipe_guard_v05.so");
    let (h6, h5) = ("d70fbd2084c4f37657af914cd7841879dd5f5670127db7b28904600a35841533", "b49c36f8d4dd4448585b30170804423f17c8db8264e5d27c960e15fc7f3934ce");
    let (a1, a2) = ([0x11u8; 32], [0x12u8; 32]);
    let new = |tag: &str, unlock: bool| { let mut c = C::new(tag); let ch = Arc::new(Mutex::new(Chain::default())); c.p.bh90.sz1.gd.reader = Some(mock(&ch)); c.p.bh90.sz1.unlocked = unlock; (c, ch) };
    let key = |m: &str, h: &str| format!("\"sz1\": \"{m}\", \"sz1_guard_sha256\": \"{h}\"");
    let has = |c: &C, n: usize, w: &str| c.lines[n..].iter().any(|l| l.contains(w));
    let (mut c, ch) = new("guard", true);
    let prog = c.p.cx68.program;
    deploy(&ch, prog, V06, 485_000_000, Some(a1));
    // ---- OFF, and LOG without the key: nothing is read, nothing is said
    c.keys(&key("off", h6)); c.poll();
    c.keys("\"sz1\": \"log\""); c.poll();
    assert!(c.p.sz1_fs().unwrap().get("sz1_guard_sha256").is_none(), "no key = the switch list of the build before");
    assert!(ch.lock().unwrap().calls == 0 && c.ev("sz1_guard").is_empty() && !has(&c, 0, "GUARD PROGRAM") && c.ev("sz1_status").iter().all(|s| s.get("guard").is_none()), "{:?}", c.lines);
    // ---- LOG WITH THE KEY: the program is read and shown: its hash, who can upgrade it. Nothing else changes
    let n = c.lines.len();
    c.keys(&key("log", h6)); c.poll();
    assert!(has(&c, n, &format!("SIZER GUARD PROGRAM {}: code sha256 {h6} (24200 bytes), deployed in slot 485000000, UPGRADEABLE: its upgrade authority is {} | the expected hash: MATCH", b58(&prog), b58(&a1))), "{:?}", &c.lines[n..]);
    let r = c.ev("sz1_guard").pop().unwrap();
    assert!(r["ok"] == true && r["first"] == true && r["match"] == true && r["upgradeable"] == true && r["sha256"] == h6 && r["authority"] == b58(&a1) && r["slot"] == 485_000_000u64 && r["code_len"] == 24_200, "{r}");
    assert!(c.g().eff.0 == M3::Log && !c.g().gd.held);
    assert_eq!(c.p.sz1_fs().unwrap()["sz1_guard_sha256"], h6, "the switch list names the expected hash");
    // ---- LIVE with the right hash: live (this engine's lock is lifted)
    c.keys(&key("live", h6)); c.poll();
    assert!(c.g().eff.0 == M3::Live && c.p.sz1_guard_no().is_none(), "{:?}", c.lines.last());
    // ---- CHANGED WHILE RUNNING: another code on chain: at the next poll back to log, HELD, with a record, a line and an alert's worth
    let n = c.lines.len();
    deploy(&ch, prog, V05, 485_000_500, Some(a1)); c.poll();
    assert!(c.g().eff.0 == M3::Log && c.g().gd.held);
    assert!(has(&c, n, "CHANGED (code, deployment slot)") && has(&c, n, "SIZER BACK TO LOG, HELD: the guard program changed on chain") && has(&c, n, "\"live\" is REFUSED: THE GUARD PROGRAM IS NOT VERIFIED (held"), "{:?}", &c.lines[n..]);
    assert!(c.ev("sz1_guard_hold").len() == 1 && c.ev("sz1_guard").pop().unwrap()["changed"] == serde_json::json!(["code", "deployment slot"]));
    // the same file again: held. log, then live: the chain's code is not the expected one: refused. With the chain's hash written: live again
    c.keys(&key("live", h6)); c.poll();
    assert!(c.g().eff.0 == M3::Log && c.g().gd.held);
    let n = c.lines.len();
    c.keys(&key("log", h6)); c.keys(&key("live", h6)); c.poll();
    assert!(c.g().eff.0 == M3::Log && !c.g().gd.held && has(&c, n, &format!("the program's code on chain is {h5}, \"sz1_guard_sha256\" says {h6}")), "{:?}", &c.lines[n..]);
    let n = c.lines.len();
    c.keys(&key("log", h5)); c.keys(&key("live", h5)); c.poll();
    assert_eq!(c.g().eff.0, M3::Live);
    assert!(has(&c, n, &format!("code sha256 {h5} (20904 bytes), deployed in slot 485000500, UPGRADEABLE: its upgrade authority is {} | the expected hash: MATCH (read ", b58(&a1))), "another expected hash written: the program is said beside it: {:?}", &c.lines[n..]);
    // ---- THE UPGRADE AUTHORITY ALONE CHANGES (the same code, the same slot): held
    deploy(&ch, prog, V05, 485_000_500, Some(a2)); c.poll();
    assert!(c.g().eff.0 == M3::Log && c.g().gd.held && c.ev("sz1_guard").pop().unwrap()["changed"] == serde_json::json!(["upgrade authority"]) && c.ev("sz1_guard_hold").len() == 2);
    // ---- THE SAME CODE DEPLOYED AGAIN (only the slot moves): held too: a change is never trusted by itself
    c.keys(&key("log", h5)); c.keys(&key("live", h5)); c.poll();
    assert_eq!(c.g().eff.0, M3::Live);
    deploy(&ch, prog, V05, 485_000_900, Some(a2)); c.poll();
    assert!(c.g().eff.0 == M3::Log && c.g().gd.held && c.ev("sz1_guard").pop().unwrap()["changed"] == serde_json::json!(["deployment slot"]));
    // ---- THE RPC DOWN WHILE LIVE: one lost poll is said; no good read for more than 3 polls: back to log, held
    c.keys(&key("log", h5)); c.keys(&key("live", h5)); c.poll();
    assert_eq!(c.g().eff.0, M3::Live);
    let n = c.lines.len();
    ch.lock().unwrap().down = Some("connection refused".into()); c.poll();
    assert!(c.g().eff.0 == M3::Live && has(&c, n, "COULD NOT BE READ (connection refused): not trusted until a good read") && c.g().gd.fails == 1);
    c.poll();
    assert_eq!(c.lines[n..].iter().filter(|l| l.contains("COULD NOT BE READ")).count(), 1, "the same failure is said once");
    c.p.bh90.sz1.gd.ok_at = Instant::now().checked_sub(Duration::from_secs(61));
    c.p.bh90.sz1.gd.eval = None; c.poll();
    assert!(c.g().eff.0 == M3::Log && c.g().gd.held && has(&c, n, "no good read of the program for more than 60 s (connection refused)") && has(&c, n, "SIZER BACK TO LOG, HELD"), "{:?}", &c.lines[n..]);
    c.p.bh90.sz1.status_at_zero(); c.p.sz1_tick(); c.drain();
    let s = c.ev("sz1_status").pop().unwrap();
    assert!(s["guard"]["held"] == true && s["guard"]["fails"].as_u64().unwrap() >= 2 && s["guard"]["poll_s"] == 20 && s["guard"]["live_no"].as_str().unwrap().contains("held") && s["mode"] == "log", "{s}");
    // ---- THE RPC DOWN AT THE START: never trusted; when it answers with the right code: live (it never was live, so nothing is held)
    let (mut c, ch) = new("guard2", true);
    deploy(&ch, prog, V06, 485_000_000, Some(a1));
    ch.lock().unwrap().down = Some("timed out".into());
    c.keys(&key("live", h6)); c.poll();
    assert!(c.g().eff.0 == M3::Log && has(&c, 0, "THE GUARD PROGRAM IS NOT VERIFIED (the program could not be read: timed out)"), "{:?}", c.lines);
    ch.lock().unwrap().down = None; c.poll();
    assert!(c.g().eff.0 == M3::Live && !c.g().gd.held);
    // ---- A WRONG HASH AT THE START; a program nobody can upgrade; no hash written; no program at the address
    let (mut c, ch) = new("guard3", true);
    deploy(&ch, prog, V06, 485_000_000, None);
    c.keys(&key("live", h5)); c.poll();
    assert!(c.g().eff.0 == M3::Log && has(&c, 0, "NOT upgradeable (no upgrade authority: final)") && has(&c, 0, &format!("the expected hash {h5} : DIFFERENT")) && has(&c, 0, &format!("THE GUARD PROGRAM IS NOT VERIFIED (the program's code on chain is {h6}, \"sz1_guard_sha256\" says {h5})")), "{:?}", c.lines);
    assert!(c.ev("presend_live_ledger_mode").iter().any(|r| r["ok"] == false && r["err"] == "the guard program is not verified" && r["kept"] == "log"));
    let n = c.lines.len();
    c.keys("\"sz1\": \"live\""); c.poll();
    assert!(c.g().eff.0 == M3::Log && has(&c, n, "no expected hash: write \"sz1_guard_sha256\""), "{:?}", &c.lines[n..]);
    ch.lock().unwrap().accts.clear();
    let (mut c2, ch2) = new("guard4", true);
    let _ = ch2;
    c2.keys(&key("live", h6)); c2.poll();
    assert!(c2.g().eff.0 == M3::Log && has(&c2, 0, "the program could not be read: no such program account"), "{:?}", c2.lines);
    // ---- NO READER (a replay, a test engine): never trusted
    let mut c3 = C::new("guard5"); c3.p.bh90.sz1.unlocked = true;
    c3.keys(&key("live", h6)); c3.poll();
    assert!(c3.g().eff.0 == M3::Log && has(&c3, 0, "this run has no read RPC: the program cannot be read"));
    // ---- BEFORE THE FIRST ANSWER: log, waiting, no refusal said; a reader that never answers: said after 3 polls. A WATCH THAT BEGINS AGAIN (log without
    // the key in between: nothing read) does not take its old read for a fresh one, and says no stale refusal either
    let (mut c, ch) = new("guard7", true);
    deploy(&ch, prog, V06, 485_000_000, Some(a1));
    c.keys(&key("live", h6));
    assert!(c.g().eff.0 == M3::Log && c.p.sz1_guard_v() == Gv::Wait && !has(&c, 0, "NOT VERIFIED") && has(&c, 0, "live waits for the first read of the guard program"), "{:?}", c.lines);
    c.p.bh90.sz1.gd.asked = Instant::now().checked_sub(Duration::from_secs(61));
    assert_eq!(c.p.sz1_guard_v(), Gv::No("no answer from the read RPC for more than 60 s".into()));
    c.poll();
    assert!(c.g().eff.0 == M3::Live && !has(&c, 0, "NOT VERIFIED"), "{:?}", c.lines);
    c.keys("\"sz1\": \"log\"");
    let calls = ch.lock().unwrap().calls;
    c.poll(); c.poll();
    assert_eq!(ch.lock().unwrap().calls, calls, "log without the key reads nothing");
    c.p.bh90.sz1.gd.ok_at = Instant::now().checked_sub(Duration::from_secs(3_600));
    let n = c.lines.len();
    c.keys(&key("live", h6));
    assert!(c.g().eff.0 == M3::Log && c.p.sz1_guard_v() == Gv::Wait && !has(&c, n, "NOT VERIFIED"), "{:?}", &c.lines[n..]);
    c.poll();
    assert!(c.g().eff.0 == M3::Live && !c.g().gd.held && !has(&c, n, "NOT VERIFIED"));
    // the key's hash changed while live to one the chain does not have, or taken away: back to log, held
    c.keys(&key("live", h5));
    assert!(c.g().eff.0 == M3::Log && c.g().gd.held);
    c.keys(&key("log", h6)); c.keys(&key("live", h6)); c.poll();
    assert_eq!(c.g().eff.0, M3::Live);
    c.keys("\"sz1\": \"live\"");
    assert!(c.g().eff.0 == M3::Log && c.g().gd.held);
    // ---- THE TICK'S OWN COST while the watch runs (the main loop's share: no read is on it), measured
    c.keys(&key("log", h6)); c.keys(&key("live", h6)); c.poll();
    c.p.bh90.sz1.gd.asked = Some(Instant::now());
    let t = Instant::now();
    for _ in 0..200_000 { c.p.sz1_tick(); }
    let ns = t.elapsed().as_nanos() as f64 / 200_000.0;
    println!("dip104 guard watch: the tick's added work while watching, no read due: {ns:.0} ns a tick (200,000 ticks)");
    assert!(ns < 20_000.0);
    // ---- THE BUILD'S LOCK STANDS BEFORE IT: the right hash, a good read, and still log: this build has no sending part
    let (mut c, ch) = new("guard6", false);
    deploy(&ch, prog, V06, 485_000_000, Some(a1));
    c.keys(&key("live", h6)); c.poll();
    assert!(c.g().eff.0 == M3::Log && c.g().refused && has(&c, 0, "\"live\" is REFUSED: this build has no sending part") && has(&c, 0, "the expected hash: MATCH") && c.p.sz1_guard_no().is_none() && !RELEASED);
}

/// a JSON-RPC server on this machine for the engine's own RPC object: getMultipleAccounts answers from the chain; "down": the connection is closed
/// without an answer; `hang`: no answer at all
fn serve(ch: &Arc<Mutex<Chain>>, hang: Arc<std::sync::atomic::AtomicBool>) -> String {
    use std::io::{Read, Write};
    use base64::Engine as _;
    let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let port = l.local_addr().unwrap().port();
    let ch = ch.clone();
    std::thread::spawn(move || {
        for s in l.incoming() {
            let Ok(mut s) = s else { break };
            let (ch, hang) = (ch.clone(), hang.clone());
            std::thread::spawn(move || {
                let mut buf: Vec<u8> = Vec::new();
                let mut tmp = [0u8; 65536];
                loop {
                    let he = loop {
                        if let Some(p) = buf.windows(4).position(|w| w == b"\r\n\r\n") { break p; }
                        match s.read(&mut tmp) { Ok(0) | Err(_) => return, Ok(n) => buf.extend_from_slice(&tmp[..n]) }
                    };
                    let head = String::from_utf8_lossy(&buf[..he]).to_ascii_lowercase();
                    let cl: usize = head.lines().find_map(|l| l.strip_prefix("content-length:").map(|v| v.trim().parse().unwrap_or(0))).unwrap_or(0);
                    while buf.len() < he + 4 + cl { match s.read(&mut tmp) { Ok(0) | Err(_) => return, Ok(n) => buf.extend_from_slice(&tmp[..n]) } }
                    let req: serde_json::Value = serde_json::from_slice(&buf[he + 4..he + 4 + cl]).unwrap_or_default();
                    buf.drain(..he + 4 + cl);
                    if hang.load(std::sync::atomic::Ordering::Relaxed) { std::thread::sleep(Duration::from_secs(30)); return; }
                    let value: Vec<serde_json::Value> = {
                        let mut g = ch.lock().unwrap();
                        g.calls += 1;
                        if g.down.is_some() || req["method"] != "getMultipleAccounts" { return; }
                        req["params"][0].as_array().cloned().unwrap_or_default().iter().map(|k| match g.accts.get(&arbx::tx::pk(k.as_str().unwrap_or(""))) {
                            Some((owner, data)) => serde_json::json!({"owner": b58(owner), "executable": data.len() == 36, "lamports": 1, "rentEpoch": 0, "space": data.len(), "data": [base64::engine::general_purpose::STANDARD.encode(data), "base64"]}),
                            None => serde_json::Value::Null,
                        }).collect()
                    };
                    let body = serde_json::json!({"jsonrpc": "2.0", "id": req["id"].clone(), "result": {"context": {"slot": 485_000_999u64}, "value": value}}).to_string();
                    if s.write_all(format!("HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\r\n{body}", body.len()).as_bytes()).is_err() { return; }
                }
            });
        }
    });
    format!("http://127.0.0.1:{port}")
}

/// THE SAME CHECK THROUGH THE ENGINE'S OWN RPC OBJECT (what a run does: Rpc::accounts on the engine's runtime) against a JSON-RPC server on this
/// machine: the right hash = live; the program upgraded while running = back to log, held; the server down = one lost read is said, then no good read
/// for more than 3 polls = held; a server that never answers = the read ends by itself and nothing is trusted
#[test]
fn dip104_sz1_guard_through_the_engines_rpc() {
    let _acct = ACCT_TESTS.lock().unwrap_or_else(|e| e.into_inner());
    const V06: &[u8] = include_bytes!("../../../program/snipe-guard/release/snipe_guard_v06.so");
    const V05: &[u8] = include_bytes!("../../../program/snipe-guard/release/snipe_guard_v05.so");
    let h6 = "d70fbd2084c4f37657af914cd7841879dd5f5670127db7b28904600a35841533";
    let rt = tokio::runtime::Builder::new_multi_thread().worker_threads(1).enable_all().build().unwrap();
    let _in = rt.enter();
    let ch = Arc::new(Mutex::new(Chain::default()));
    let hang = Arc::new(std::sync::atomic::AtomicBool::new(false));
    let url = serve(&ch, hang.clone());
    let mut c = C::new("guardrpc");
    c.p.rpc = Arc::new(arbx::rpc::Rpc::new(url));
    c.p.sz1_reader_rpc();
    c.p.bh90.sz1.unlocked = true;
    let prog = c.p.cx68.program;
    let a1 = [0x11u8; 32];
    deploy(&ch, prog, V06, 485_000_000, Some(a1));
    let key = |m: &str| format!("\"sz1\": \"{m}\", \"sz1_guard_sha256\": \"{h6}\", \"sz1_guard_poll_s\": 5");
    let has = |c: &C, n: usize, w: &str| c.lines[n..].iter().any(|l| l.contains(w));
    c.keys(&key("live")); c.poll();
    assert!(c.g().eff.0 == M3::Live && has(&c, 0, &format!("code sha256 {h6} (24200 bytes), deployed in slot 485000000, UPGRADEABLE: its upgrade authority is {} | the expected hash: MATCH", b58(&a1))), "{:?}", c.lines);
    assert_eq!(ch.lock().unwrap().calls, 1, "one request a poll");
    // upgraded while running
    let n = c.lines.len();
    deploy(&ch, prog, V05, 485_000_700, Some(a1)); c.poll();
    assert!(c.g().eff.0 == M3::Log && c.g().gd.held && has(&c, n, "CHANGED (code, deployment slot)") && has(&c, n, "SIZER BACK TO LOG, HELD"), "{:?}", &c.lines[n..]);
    // back to the expected code, re-armed by the owner: live. Then the server goes down
    deploy(&ch, prog, V06, 485_000_800, Some(a1)); c.poll();
    c.keys(&key("log")); c.keys(&key("live")); c.poll();
    assert_eq!(c.g().eff.0, M3::Live);
    let n = c.lines.len();
    ch.lock().unwrap().down = Some("down".into()); c.poll();
    assert!(c.g().eff.0 == M3::Live && c.g().gd.fails == 1 && has(&c, n, "COULD NOT BE READ"), "{:?}", &c.lines[n..]);
    c.p.bh90.sz1.gd.ok_at = Instant::now().checked_sub(Duration::from_secs(16));
    c.p.bh90.sz1.gd.eval = None; c.poll();
    assert!(c.g().eff.0 == M3::Log && c.g().gd.held && has(&c, n, "no good read of the program for more than 15 s"), "{:?}", &c.lines[n..]);
    // the server answers again: still held (the owner re-arms); re-armed: live
    ch.lock().unwrap().down = None; c.poll();
    assert!(c.g().eff.0 == M3::Log && c.g().gd.held);
    c.keys(&key("log")); c.keys(&key("live")); c.poll();
    assert_eq!(c.g().eff.0, M3::Live);
    // a server that takes the request and never answers: the read ends by itself (READ_MAX) with an error
    hang.store(true, std::sync::atomic::Ordering::Relaxed);
    let t = Instant::now();
    c.p.bh90.sz1.gd.asked = None; c.p.sz1_tick();
    assert!(c.g().gd.loading);
    let f0 = c.g().gd.fails;
    // (the next read starts in the tick that takes this one's end: the failure count says when it ended)
    while c.g().gd.fails == f0 { c.p.sz1_tick(); std::thread::sleep(Duration::from_millis(20)); assert!(t.elapsed() < READ_MAX + Duration::from_secs(5)); }
    c.drain();
    assert!(t.elapsed() >= READ_MAX - Duration::from_secs(1) && c.g().gd.err.as_deref() == Some("no answer in 10 s"), "{:?} {:?}", t.elapsed(), c.g().gd.err);
}

/// THE ADDED WORK ON THE MAIN LOOP (measured, printed): a try's registration without the part and with it at log, for a coin with 2,000 holders: the first try
/// of a window's slot reads the coin's holders once; every later try of that slot is one look-up
#[test]
fn dip104_sz1_speed() {
    let _acct = ACCT_TESTS.lock().unwrap_or_else(|e| e.into_inner());
    let run = |on: bool| {
        let mut c = C::new(if on { "speed_on" } else { "speed_off" });
        if on { c.keys("\"sz1\": \"log\""); }
        let (mint, v0, t0) = ([0x51u8; 32], 60 * S, (30e9 * 1.073e15 / 60e9) as u64);
        let l = snipe_build::launch_from_target(mint, [0x0C; 32]);
        c.book().create(mint, 7_000, l.bonding_curve);
        for i in 0..2_000u32 { let mut k = [0x70u8; 32]; k[..4].copy_from_slice(&i.to_le_bytes()); c.hold(mint, k, (i as u64 + 1) * 1_000 * TOK, 7_001); }
        let lim = v0 as f64 / t0 as f64 * 0.88;
        let (mut first, mut next) = (Vec::new(), Vec::new());
        for w in 0..300u64 {
            for n in 1..=4u32 { let t = Instant::now(); c.tri(10_000 + w, n, mint, 8_000 + w, v0, t0, lim); (if n == 1 { &mut first } else { &mut next }).push(t.elapsed().as_nanos() as f64 / 1e3); }
            c.drain(); c.recs.clear();
        }
        let med = |v: &mut Vec<f64>| { v.sort_by(|a, b| a.total_cmp(b)); (v[v.len() / 2], v[v.len() * 99 / 100]) };
        (med(&mut first), med(&mut next), c.g().named)
    };
    let (off, on) = (run(false), run(true));
    println!("SZ1 speed, a try's whole registration (us, median / p99), a coin with 2,000 holders: without the part: first try of a slot {:.1} / {:.1}, later tries {:.1} / {:.1} | at log: first {:.1} / {:.1}, later {:.1} / {:.1} | the part adds {:.1} us to a slot's first try and {:.1} us to each later one (medians)",
        off.0.0, off.0.1, off.1.0, off.1.1, on.0.0, on.0.1, on.1.0, on.1.1, on.0.0 - off.0.0, on.1.0 - off.1.0);
    assert_eq!((off.2, on.2), (0, 300));
    assert!(on.0.0 - off.0.0 < 1_500.0 && on.1.0 - off.1.0 < 30.0, "the names cost too much: {on:?} v {off:?}");
}

/// THE SIMULATOR'S INPUT (`--ignored`; not a test of its own): the engine's exact tries with the SIZE instruction for a real token's recorded accounts, written
/// to $DIP104_SVM/tx.txt ("tx name hex", "acct key owner lamports hex", ...). program/snipe-guard-svm/tests/size104.rs runs them against the real pump
/// program and our guard v0.6. The wallet is the recorded buyer's address (the simulator checks no signature); nothing here is ever sent
#[test]
#[ignore]
fn dip104_dump_svm() {
    let dir = std::env::var("DIP104_SVM").expect("DIP104_SVM: the output folder");
    let fx = std::env::var("DIP104_FIX").expect("DIP104_FIX: pump_buy_accounts.json");
    let j: serde_json::Value = serde_json::from_slice(&std::fs::read(fx).unwrap()).unwrap();
    use base64::Engine as _;
    let d64 = |v: &serde_json::Value| base64::engine::general_purpose::STANDARD.decode(v.as_str().unwrap()).unwrap();
    let a: Vec<Pk> = j["accounts"].as_array().unwrap().iter().map(|x| arbx::tx::pk(x.as_str().unwrap())).collect();
    let curve = d64(&j["snap"][b58(&a[5])]["data_b64"]);
    let (user, mint) = (a[8], a[1]);
    let creator: Pk = curve[49..81].try_into().unwrap();
    let mut l = snipe_build::launch_from_target(mint, creator);
    l.buyback_fee_recipient = a[13];
    let bx = snipe_build::buy_ix(user, &l, 1, 1, true);
    for k in (0..a.len()).filter(|k| *k != 9) { assert_eq!(b58(&bx.accounts[k].key), b58(&a[k]), "account {k}"); }
    let u8_ = |o: usize| u64::from_le_bytes(curve[o..o + 8].try_into().unwrap());
    let (vtok, vsol) = (u8_(8), u8_(16));
    let hex = |b: &[u8]| b.iter().map(|x| format!("{x:02x}")).collect::<String>();
    let mut out = String::new();
    for (k, v) in j["snap"].as_object().unwrap() { out += &format!("acct {k} {} {} {}\n", v["owner"].as_str().unwrap(), v["lamports"], hex(&d64(&v["data_b64"]))); }
    out += &format!("who {} {} {} {} {}\n", b58(&user), b58(&bx.accounts[9].key), b58(&a[10]), b58(&a[5]), b58(&mint));
    // CROWDEXIT's 8 floors as r148 carries them (our guard, the wallet through the allowlist account)
    let g = g43();
    let mut h = g43m::HSet::default();
    for i in 0..8u8 { h.f[i as usize] = ([0xA0 + i; 32], 9_000_000 + i as u32, [0xB0 + i; 32]); }
    h.n = 8; h.why = g43m::WHY_OK; h.t_snap = arbx::fast::mono_ns();
    for i in 0..8 { out += &format!("holder {} {}\n", b58(&h.f[i].0), h.f[i].1); }
    let named: Pk = [0xD7; 32];
    let lane = Some((arbx::tx::pk(send::known_tip_accounts(config::SendKind::Helius)[0]), 1_000_000u64));
    out += &format!("tips {} {}\nnamed {}\n", b58(&lane.unwrap().0), b58(&jt::account(2)), b58(&named));
    // the limit 10 % ABOVE the recorded price (the simulation's own: the buy must pass at the recorded state); his bag 10 M tokens; the plan's sizes with top 0.75
    let sizes = Sizes([750_000_000, sz::MID, sz::LOW]);
    let (min_mid, lim, vl) = pl::limit_min_out(vsol, vtok, sz::MID, 0.0125, -0.10).unwrap();
    assert!(sz::vl_of(lim, vsol, vtok).abs_diff(vl) <= 2);
    let args = sz::args(10_000_000 * TOK, vl, &sizes, sz::min_outs(vl, vsol, vtok, &sizes, 0.0125)).unwrap();
    out += &format!("curve {vsol} {vtok} {vl} {}\nargs {}\n", min_mid, hex(&snipe_guard::client::size_data(&args)));
    let key = SigningKey::from_bytes(&[0x63; 32]);
    let (slot, prog) = (1_000u64, g.program);
    // one try: `nf` floors in our guard; the buy: today's (None) or SIZE with his account; a Jito tip of 2,500,000 behind the run's loaded-data limit
    let one = |nf: usize, holder: Option<Pk>, jito: bool| -> Vec<u8> {
        let gi = g.ix_ga(user, slot + 1, &h, nf, None, None);
        let (mut v, _) = match holder { Some(hk) => sz::attempt_ixs(user, &l, 110_000, 1_000, gi, sz::size_ix(prog, user, &l, hk, &args), lane), None => pl::attempt_ixs(user, &l, sz::MID, min_mid, 110_000, 1_000, gi, lane) };
        speed16::add_ll(&mut v, Some(16 << 20));
        if jito { v.push(build::transfer_ix(user, jt::account(2), 2_500_000)); }
        build::sign(&build::compile_v0(user, &v, BH104, &[], &[]).unwrap(), &key)
    };
    for nf in (0..=8usize).rev() {
        for (nm, holder) in [("today", None), ("new", Some(named)), ("in", Some(h.f[0].0))] {
            for (tn, jito) in [("plain", false), ("tip", true)] {
                if holder.is_some() && nm == "in" && nf == 0 { continue; }
                let raw = one(nf, holder, jito);
                out += &format!("tx {nm}.{tn}.f{nf} {}\n", hex(&raw));
            }
        }
    }
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(format!("{dir}/tx.txt"), out).unwrap();
}
const BH104: [u8; 32] = [0x5A; 32];
