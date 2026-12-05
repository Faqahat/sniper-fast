// ===================================================================================================================
// dip62 tests: WF1 LIVE (ps62_wf1.rs; the pure parts and their tests: src/wf1_live.rs; the v1 message: src/build.rs; the guard
// program and its SVM tests: ~/sniper-wf1guard). Declared in pslive.rs.
//   the flags and the interlock (nothing without it: dip61; live needs it AND the guard program AND the key written during the
//   run); the hot keys and their ranges; the split of the list and the creator / holder exclusion on the engine's own plan; the
//   try's bytes (v1: guard first, 40 watched, 60 keys, ~2.2 KB; legacy: 9 watched in one packet) and the sender's decision; the
//   live window: arm, move on in place, the other kinds' tokens, the take-over, the pause; a failed try by guard error class and
//   the fee budget; a fill, the paper's 2-slot exit, the close; every budget; the catch rate on the same triggers as the paper;
//   the lane probe (cannot exist without both flags; can never fill); off = dip61 on the recorded tapes
// ===================================================================================================================
use super::*;
use super::ps55_mh1::{Kv, M3};
use super::ps62_wf1::{self as p62, LiveCfg, Vals};
use arbx::dip::{CreateEvent, TradeEvent};
use arbx::wf1 as w1;
use arbx::wf1_live as wl;

const USER: Pk = [0x5Au8; 32];
const CREATOR: Pk = [0xC7u8; 32];
const S: u64 = 1_000_000_000;
/// a made-up guard program id (nothing is ever sent in a test)
const GUARD: &str = "GuardWF1test1111111111111111111111111111111";
fn args(extra: &[&str]) -> Vec<String> {
    let mut a: Vec<String> = ["snipe_engine", "--dip", "--live", "--presend-shadow", "--presend-live", "--presend-live-routes", "default=helius-ps", "--presend-live-max-fills", "100",
        "--presend-live-fee-budget-sol", "0.1", "--presend-live-size-sol", "0.35"].iter().map(|s| s.to_string()).collect();
    a.extend(extra.iter().map(|s| s.to_string()));
    a
}
fn cfg_cap(extra: &[&str], cap: u64) -> Result<Option<Cfg>> { Cfg::from_argv(&args(extra), &arbx::presend::Params { whale_pct: 6.0, ..Default::default() }, true, cap) }
fn cfg(extra: &[&str]) -> Result<Option<Cfg>> { cfg_cap(extra, S) }
fn w(i: u8) -> Pk { let mut k = [i; 32]; k[0] = 0xA0; k }
fn now_unix() -> u64 { std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_secs() }
fn list_n(n: u8) -> Vec<Pk> { (1..=n).map(w).collect() }
fn preload_file(name: &str, list: &[Pk]) -> String { let now = now_unix(); preload_file_at(name, list, now - 60, now - 120, 287.5) }
/// ... built at `built`, its last slot at `slot_unix`, with `hist` hours of history (the same name = the same file, rewritten)
fn preload_file_at(name: &str, list: &[Pk], built: u64, slot_unix: u64, hist_h: f64) -> String {
    let on: Vec<serde_json::Value> = list.iter().enumerate().map(|(i, k)| serde_json::json!({"wallet": b58(k), "rank": i + 1, "t": 3.0, "mean": 0.05, "n": 9, "why": "on"})).collect();
    let hist: serde_json::Map<String, serde_json::Value> = list.iter().map(|k| (b58(k), serde_json::json!([[1, 2, 0.1, "abcdefgh", 3]]))).collect();
    let j = serde_json::json!({"wf1_list": 1, "rule": {"name": "WF1 list v1"}, "built_unix": built, "built_pkt": "test", "slot": 471_726_540u64, "slot_unix": slot_unix, "hist_hours": hist_h, "on": on, "off": [], "ata": "...",
        "hist": hist, "src": ["test"]});
    // (never the system temp folder: the build's own test folder)
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("target").join("tmp-tests");
    std::fs::create_dir_all(&dir).unwrap();
    let p = dir.join(format!("wfl_{}_{}.json", name, std::process::id()));
    std::fs::write(&p, j.to_string()).unwrap();
    p.to_string_lossy().to_string()
}
fn list80() -> Vec<Pk> { (1..=80u8).map(w).collect() }
fn ev(mint: Pk, user: Pk, buy: bool, sol: u64, tok: u64, vsol: u64, vtok: u64) -> TradeEvent { TradeEvent { mint, sol, tok, buy, user, vsol, vtok, fbps: 95, cbps: 30 } }
fn cr(m: Pk, creator: Pk) -> CreateEvent { CreateEvent { mint: m, bonding_curve: [0x99; 32], user: creator, creator } }
/// a buy of `sol` on a pump curve at `v` -> the trade event (the curve after it)
fn buy(m: Pk, user: Pk, v: &mut u64, sol: u64) -> TradeEvent {
    let k = (w1::K0 / *v as f64) as u64; let nv = *v + sol; let nk = (w1::K0 / nv as f64) as u64; *v = nv;
    ev(m, user, true, sol, k - nk, nv, nk)
}

struct Ctx { p: PsLive, atx: crossbeam_channel::Sender<Att>, orx: crossbeam_channel::Receiver<Out>, recs: Vec<serde_json::Value>, lines: Vec<String>, cmds: Vec<Cmd>, n: u64, t0: u64 }
impl Ctx {
    fn new(extra: &[&str]) -> Ctx { let (p, atx, orx) = PsLive::for_test(cfg(extra).unwrap().unwrap(), USER); let mut c = Ctx { p, atx, orx, recs: Vec::new(), lines: Vec::new(), cmds: Vec::new(), n: 0, t0: 1_700_000_000_000_000_000 }; c.pump(); c }
    /// WF1 on with the interlock, a guard program and a fresh preload of 80 wallets w(1)..w(80); `extra` flags after them
    fn allow(name: &str, extra: &[&str]) -> Ctx {
        let f = preload_file(name, &list80());
        let mut a = vec!["--presend-live-wf1", "on", "--presend-live-wf1-preload", f.as_str(), "--presend-live-wf1-live-allow", "on", "--presend-live-wf1-guard-program", GUARD];
        // (most tests run SPEC 9.4's three tries: 2 rank blocks of an 80-wallet list + the active-first try; the default is OFF)
        if !extra.contains(&"--presend-live-wf1-active-try") { a.extend_from_slice(&["--presend-live-wf1-active-try", "on"]); }
        a.extend_from_slice(extra);
        let mut c = Ctx::new(&a);
        // (as if this run's lane probe had ended with a landing the engine saw on the test's lane: live needs that)
        c.l().sh.test_seen(&["helius-ps"]);
        c
    }
    /// ... and the mode live (the key written during the run)
    fn live(name: &str, extra: &[&str]) -> Ctx { let mut c = Ctx::allow(name, extra); c.key(br#"{"wf1": "live"}"#); assert!(c.l().live, "{:?}", c.lines); c }
    fn pump(&mut self) { for o in self.orx.try_iter() { match o { Out::Rec(v) => self.recs.push(v), Out::Line(l) => self.lines.push(l) } } self.cmds.extend(self.p.take_cmds()); }
    fn ev(&self, k: &str) -> Vec<serde_json::Value> { self.recs.iter().filter(|r| r["ev"] == k).cloned().collect() }
    fn sig(&mut self) -> [u8; 64] { self.n += 1; let mut s = [0u8; 64]; s[..8].copy_from_slice(&self.n.to_be_bytes()); s[8] = 0x62; s }
    fn arr(&mut self, slot: u64, idx: u64, payer: Pk, executed: Option<bool>, x: Option<&arbx::feeds::ExecInfo>, sig: [u8; 64]) -> arbx::feeds::Arrival {
        arbx::feeds::Arrival { feed: if executed == Some(true) { 0 } else { 7 }, slot, t_rx: self.t0 + slot * 400_000_000 + idx * 1_000_000, t_decoded: 0, executed,
            tx: arbx::tx::Tx { sig, keys: vec![payer], ..Default::default() }, poh: None, raw: arbx::feeds::RawTx::None, exec: x.map(|x| Arc::new(x.clone())) }
    }
    fn tx_sig(&mut self, slot: u64, idx: u64, payer: Pk, trades: Vec<TradeEvent>, creates: Vec<CreateEvent>, sig: [u8; 64]) {
        let x = arbx::feeds::ExecInfo { index: idx, fee: 5_000, ok: true, trades, creates, mayhem: false };
        let a = self.arr(slot, idx, payer, Some(true), Some(&x), sig);
        let slot_now = slot.max(self.p.sh.slot.load(Ordering::Relaxed));
        self.p.on_arrival(&a, slot_now);
        self.p.on_exec(&a, &x, slot_now, |m: &Pk| Some(snipe_build::launch_from_target(*m, CREATOR)), &|_| false, None);
        self.pump();
    }
    fn tx(&mut self, slot: u64, idx: u64, payer: Pk, trades: Vec<TradeEvent>, creates: Vec<CreateEvent>) { let s = self.sig(); self.tx_sig(slot, idx, payer, trades, creates, s) }
    /// the executed feed enters `slot` (another, unknown token's trade): the wf1 thread's clock, then its plans
    fn clock(&mut self, slot: u64) { self.tx(slot, 0, [0x2F; 32], vec![ev([0x7F; 32], [0x2F; 32], true, 1_000_000, 30_000_000_000, 31 * S, 1_000_000_000_000_000)], vec![]) }
    fn tick(&mut self, slot: u64) { self.p.tick(slot, None); self.pump(); }
    fn l(&mut self) -> &mut p62::Live { self.p.wf1l.as_mut().expect("the interlock is on") }
    fn key(&mut self, b: &[u8]) { let (cap, g) = (self.l().cfg.cap, self.l().cfg.gcap); self.p.wf1l_ctl(p62::ctl_parse(b, cap, g), "test", false); self.pump(); }
    fn swin(&self, id: u64) -> Option<SWin> { self.p.sh.wins.lock().unwrap().iter().find(|s| s.id == id).cloned() }
    fn skip(&mut self, why: &str) -> u64 { self.l().skips().get(why).copied().unwrap_or(0) }
    /// token `m` created at 1000 by `creator`, 12 SOL bought at 1001 (curve 42 SOL): rule A1 holds from slot 1003 on. -> the curve
    fn token(&mut self, m: Pk, creator: Pk) -> u64 { self.token_at(m, creator, 1000) }
    /// (eight buys of 1.5 SOL by eight wallets: none holds the 6% that would arm a T2 window on the token)
    fn token_at(&mut self, m: Pk, creator: Pk, s0: u64) -> u64 {
        self.tx(s0, 1, creator, vec![], vec![cr(m, creator)]);
        let mut v = 30 * S;
        let tr: Vec<TradeEvent> = (0..8u8).map(|i| buy(m, w(150 + i), &mut v, 3 * S / 2)).collect();
        self.tx(s0 + 1, 1, w(150), tr, vec![]);
        assert_eq!(v, 42 * S);
        v
    }
    /// a try of window `id` registered as the sender does: try `n` of the window, signed in `slot`
    fn att(&mut self, id: u64, m: Pk, slot: u64, n: u32) -> [u8; 64] {
        let sw = self.swin(id).expect("armed");
        let x = sw.wf1.clone().expect("a WF1 window");
        let (spend, min_out, lim, _, _) = p62::att_plan(&x, slot, n, 0).expect("the sender would send");
        let mut sg = self.sig(); sg[9] = 0xA7;
        self.atx.send(Att { sp: None, w: id, n, mint: m, sig: sg, tag: pl::PS_TAG | 0x62, path: "helius-ps".into(), client: "JitoLabs".into(), slot, deadline: slot + x.dl, lim, min_out,
            p_sign: x.rf.0 as f64 / x.rf.1 as f64, sign_pos: sw.pos, t_send: self.t0 + slot * 400_000_000, roles: pl::Roles { guard: Some(0), ata: Some(1), buy: Some(3), tip: None }, tip: 0, wst: "written",
            ob6: 0.0, grd: Grd::default(), fa: None, bd: None, x46: psprobe46::X46 { spend, fr: sw.fr, sv: sw.vsol, st: sw.vtok, min: min_out, ..Default::default() }, rf: None, rg: None, rv7: None }).unwrap();
        x.sh.sent.fetch_add(1, Ordering::Relaxed);
        self.p.drain_atts();
        self.pump();
        sg
    }
    /// one of our tries failed on chain at instruction `ix` with custom error `code`
    fn failed(&mut self, slot: u64, idx: u64, sig: [u8; 64], ix: u8, code: u32, fee: u64) {
        arbx::feeds::own_fail_watch(USER);
        let c = code.to_le_bytes();
        arbx::feeds::own_fail_note(&sig, Some(&USER[..]), slot, idx, fee, &[8, 0, 0, 0, ix, 25, 0, 0, 0, c[0], c[1], c[2], c[3]]);
        let a = self.arr(slot, idx, USER, Some(false), None, sig);
        let slot_now = slot.max(self.p.sh.slot.load(Ordering::Relaxed));
        self.p.on_arrival(&a, slot_now);
        self.pump();
    }
    /// a probe try of ours landed AS THE FEED DELIVERED IT ON r110: the v1 probe's instructions (guard at 0, tip at 1) with v1 = FALSE,
    /// failed at instruction `ix` with `code`
    fn probe_failed(&mut self, slot: u64, idx: u64, sig: [u8; 64], ix: u8, code: u32, fee: u64) {
        arbx::feeds::own_fail_watch(USER);
        let c = code.to_le_bytes();
        arbx::feeds::own_fail_note(&sig, Some(&USER[..]), slot, idx, fee, &[8, 0, 0, 0, ix, 25, 0, 0, 0, c[0], c[1], c[2], c[3]]);
        let mut a = self.arr(slot, idx, USER, Some(false), None, sig);
        let (ixs, _) = arbx::wf1_live::probe_ixs(USER, guard_pk(), 1, 40, 16, Some(([0x77; 32], 1_000_000)));
        let m = arbx::build::compile_v1(USER, &ixs, [3; 32], 5_000, 5, 16 << 20).unwrap();
        let mut raw = m.bytes; raw.extend(sig);
        let (mut tx, _) = arbx::tx::parse_wire(&raw).unwrap();
        tx.v1 = false;
        a.tx = tx;
        let slot_now = slot.max(self.p.sh.slot.load(Ordering::Relaxed));
        self.p.on_arrival(&a, slot_now);
        self.pump();
    }
    /// one of our tries failed on chain with a TRANSACTION-level error (bincode TransactionError variant `v`, e.g. 32)
    fn failed_tx(&mut self, slot: u64, idx: u64, sig: [u8; 64], v: u32, fee: u64) {
        arbx::feeds::own_fail_watch(USER);
        arbx::feeds::own_fail_note(&sig, Some(&USER[..]), slot, idx, fee, &v.to_le_bytes());
        let a = self.arr(slot, idx, USER, Some(false), None, sig);
        let slot_now = slot.max(self.p.sh.slot.load(Ordering::Relaxed));
        self.p.on_arrival(&a, slot_now);
        self.pump();
    }
    /// OUR buy of `spend` landing at (slot, idx) with the signature of a registered try
    fn fill(&mut self, m: Pk, v: &mut u64, slot: u64, idx: u64, spend: u64, sg: [u8; 64]) -> u64 {
        let e = buy(m, USER, v, (spend as f64 / 1.0125) as u64);
        let tok = e.tok;
        self.tx_sig(slot, idx, USER, vec![e], vec![], sg);
        tok
    }
}
fn guard_pk() -> Pk { w1::pk(GUARD).unwrap() }

/// THE FLAGS AND THE INTERLOCK: off by default; every WF1 live flag needs the interlock; the interlock needs WF1 on; the size's range
/// and the run's per-buy cap; the guard program; the format; the probe's two flags; known to the start-up flag check
#[test]
fn dip62_flags_and_interlock() {
    let c0 = cfg(&[]).unwrap().unwrap();
    assert_eq!(c0.wf1x, LiveCfg::off());
    assert!(c0.json().get("wf1_live").is_none());
    let f = preload_file("flags", &list80());
    let on = ["--presend-live-wf1", "on", "--presend-live-wf1-preload", f.as_str()];
    let with = |extra: &[&str]| { let mut a = on.to_vec(); a.extend_from_slice(extra); cfg(&a) };
    // WF1 on without the interlock: the live config is off (dip61)
    assert_eq!(with(&[]).unwrap().unwrap().wf1x, LiveCfg::off());
    // every other flag needs the interlock
    for fl in D62FLAGS[1..].iter() {
        let e = with(&[fl, "1"]).unwrap_err().to_string();
        assert!(e.contains("needs --presend-live-wf1-live-allow on"), "{fl}: {e}");
    }
    // the interlock needs WF1 on; on | off only
    assert!(cfg(&["--presend-live-wf1-live-allow", "on"]).unwrap_err().to_string().contains("needs --presend-live-wf1 on"));
    assert!(with(&["--presend-live-wf1-live-allow", "yes"]).is_err());
    assert_eq!(with(&["--presend-live-wf1-live-allow", "off"]).unwrap().unwrap().wf1x, LiveCfg::off());
    // the interlock alone: the first step's values, v1, NO guard program (live will be refused)
    let a = ["--presend-live-wf1-live-allow", "on"];
    let x = with(&a).unwrap().unwrap().wf1x;
    assert!(x.allow && x.guard.is_none() && !x.legacy && x.probe == 0);
    assert_eq!(x.v, Vals { tps: 20, ..Vals::FIRST }, "the tries-per-second cap never above the run's global cap (20)");
    assert_eq!((Vals::FIRST.size, Vals::FIRST.k, Vals::FIRST.exit_slots, Vals::FIRST.max_windows, Vals::FIRST.max_positions, Vals::FIRST.dl), (S, 3, 2, 5, 1, 1), "SPEC 9.7 / 9.4 / the paper's exit");
    assert_eq!(x.per(), 40);
    let j = with(&a).unwrap().unwrap().json();
    assert_eq!((j["wf1_live"]["format"].as_str(), j["wf1_live"]["per_try"].as_u64(), j["wf1_live"]["guard_program"].is_null()), (Some("v1"), Some(40), true));
    let all = |extra: &[&str]| { let mut v = a.to_vec(); v.extend_from_slice(extra); with(&v) };
    // the guard program: a public key, never a known program
    assert_eq!(all(&["--presend-live-wf1-guard-program", GUARD]).unwrap().unwrap().wf1x.guard, Some(guard_pk()));
    assert!(all(&["--presend-live-wf1-guard-program", "nope"]).is_err());
    assert!(all(&["--presend-live-wf1-guard-program", "6EF8rrecthR5Dkzon8Nwu78hRvfCKubJ14M5uBEwF6P"]).unwrap_err().to_string().contains("not a guard program"));
    assert!(all(&["--presend-live-wf1-guard-program", "11111111111111111111111111111111"]).is_err());
    // the size: 0.05 .. 1.0 SOL
    assert_eq!(all(&["--presend-live-wf1-size-sol", "0.35"]).unwrap().unwrap().wf1x.v.size, 350_000_000);
    assert_eq!(all(&["--presend-live-wf1-size-sol", "0.05"]).unwrap().unwrap().wf1x.v.size, 50_000_000);
    for bad in ["0.049", "1.01", "3", "-1", "x"] { assert!(all(&["--presend-live-wf1-size-sol", bad]).is_err(), "{bad}"); }
    // THE RUN'S PER-BUY CAP: the default 1.0 SOL on a run capped at 0.7 is refused (never a silent smaller size); a named size under the cap is taken
    let capped = |extra: &[&str]| { let mut v = on.to_vec(); v.extend_from_slice(&a); v.extend_from_slice(extra); cfg_cap(&v, 700_000_000) };
    let e = capped(&[]).unwrap_err().to_string();
    assert!(e.contains("exceeds --max-sol") && e.contains("--presend-live-wf1-size-sol"), "{e}");
    assert_eq!(capped(&["--presend-live-wf1-size-sol", "0.5"]).unwrap().unwrap().wf1x.v.size, 500_000_000);
    assert!(capped(&["--presend-live-wf1-size-sol", "0.8"]).is_err());
    // the other values and their ranges
    let x = all(&["--presend-live-wf1-k", "2", "--presend-live-wf1-exit-slots", "3", "--presend-live-wf1-max-windows", "4", "--presend-live-wf1-max-positions", "2", "--presend-live-wf1-max-per-sec", "9",
        "--presend-live-wf1-max-fills", "7", "--presend-live-wf1-fee-budget-sol", "0.25", "--presend-live-wf1-loss-cap-sol", "0.4", "--presend-live-wf1-minutes", "90", "--presend-live-wf1-max-tries", "1000",
        "--presend-live-wf1-deadline-slots", "2", "--presend-live-wf1-format", "legacy", "--presend-live-wf1-cu-limit", "110000", "--presend-live-wf1-cu-price-micro", "1700", "--presend-live-wf1-loaded-data-limit", "20000000", "--presend-live-wf1-tip-lamports", "1000000",
        "--presend-live-wf1-lanes", "helius-ps", "--presend-live-wf1-sell-cu-price-micro", "5000"]).unwrap().unwrap().wf1x;
    assert_eq!(x.v, Vals { size: S, k: 2, exit_slots: 3, max_windows: 4, max_positions: 2, tps: 9, max_fills: 7, fee_budget: 250_000_000, loss_cap: 400_000_000, minutes: 90, max_tries: 1000, dl: 2, active: 0, loaded: 20_000_000 });
    assert_eq!((x.v.loaded_eff(), x.v.loaded_legacy()), (20_000_000, Some(20_000_000)));
    assert_eq!((Vals::FIRST.loaded_eff(), Vals::FIRST.loaded_legacy()), (16 << 20, None), "default: 16 MiB on v1, nothing on legacy (no --loaded-data-limit in a test)");
    assert_eq!((x.legacy, x.per(), x.cu_limit, x.cu_price, x.tip, x.lanes.clone(), x.sell_cu_price), (true, 9, Some(110_000), Some(1_700), Some(1_000_000), Some(vec!["helius-ps".to_string()]), Some(5_000)));
    for (fl, bad) in [("--presend-live-wf1-k", "0"), ("--presend-live-wf1-k", "13"), ("--presend-live-wf1-exit-slots", "0"), ("--presend-live-wf1-max-windows", "6"), ("--presend-live-wf1-max-positions", "6"),
        ("--presend-live-wf1-max-per-sec", "21"), ("--presend-live-wf1-max-fills", "0"), ("--presend-live-wf1-fee-budget-sol", "0"), ("--presend-live-wf1-loss-cap-sol", "25"), ("--presend-live-wf1-max-tries", "0"),
        ("--presend-live-wf1-deadline-slots", "4"), ("--presend-live-wf1-format", "v2"), ("--presend-live-wf1-cu-limit", "1000"), ("--presend-live-wf1-cu-limit", "65000"), ("--presend-live-wf1-lanes", ","),
        ("--presend-live-wf1-loaded-data-limit", "1048576"), ("--presend-live-wf1-loaded-data-limit", "70000000"), ("--presend-live-wf1-loaded-data-limit", "x")] {
        assert!(all(&[fl, bad]).is_err(), "{fl} {bad}");
    }
    // the active-first try: on | off, off by default
    assert_eq!(all(&["--presend-live-wf1-active-try", "on"]).unwrap().unwrap().wf1x.v.active, 1);
    assert_eq!(all(&["--presend-live-wf1-active-try", "off"]).unwrap().unwrap().wf1x.v.active, 0);
    assert!(all(&["--presend-live-wf1-active-try", "1"]).is_err());
    assert_eq!((Vals::FIRST.active, all(&[]).unwrap().unwrap().wf1x.paper_tries(), all(&["--presend-live-wf1-active-try", "on", "--presend-live-wf1-k", "2"]).unwrap().unwrap().wf1x.paper_tries()), (0, 3, 3));
    // a lane that is not one of the run's routes; a tip under a lane's minimum
    assert!(all(&["--presend-live-wf1-lanes", "nolane"]).unwrap().unwrap().wf1x.check_routes(&[("helius-ps".into(), Some(200_000))]).is_err());
    assert!(all(&["--presend-live-wf1-tip-lamports", "100000"]).unwrap().unwrap().wf1x.check_routes(&[("helius-ps".into(), Some(200_000))]).is_err());
    assert!(all(&["--presend-live-wf1-tip-lamports", "200000"]).unwrap().unwrap().wf1x.check_routes(&[("helius-ps".into(), Some(200_000))]).is_ok());
    // every flag is known to the start-up flag check
    let known = src_flags("\"");
    for f in D62FLAGS { assert!(known.contains(f), "{f} unknown to check_flags"); }
}

/// THE LANE PROBE CANNOT EXIST WITHOUT BOTH FLAGS, the interlock and the guard program; its transaction has no buy
#[test]
fn dip62_lane_probe_is_explicit_and_cannot_fill() {
    let f = preload_file("probe", &list80());
    let base = ["--presend-live-wf1", "on", "--presend-live-wf1-preload", f.as_str()];
    let with = |extra: &[&str]| { let mut a = base.to_vec(); a.extend_from_slice(extra); cfg(&a) };
    let allow = ["--presend-live-wf1-live-allow", "on"];
    let guard = ["--presend-live-wf1-guard-program", GUARD];
    let cat = |xs: &[&[&'static str]]| -> Vec<&'static str> { xs.iter().flat_map(|x| x.iter().copied()).collect() };
    // without the interlock: refused
    assert!(with(&["--presend-live-wf1-lane-probe", "5", "--presend-live-wf1-lane-probe-confirm", "fees-only"]).unwrap_err().to_string().contains("needs --presend-live-wf1-live-allow on"));
    // the count alone: refused, with what it costs
    let e = with(&cat(&[&allow, &guard, &["--presend-live-wf1-lane-probe", "5"]])).unwrap_err().to_string();
    assert!(e.contains("sends real (failing) transactions") && e.contains("fees-only"), "{e}");
    // the confirmation alone, or a wrong word
    assert!(with(&cat(&[&allow, &guard, &["--presend-live-wf1-lane-probe-confirm", "fees-only"]])).unwrap_err().to_string().contains("needs --presend-live-wf1-lane-probe N"));
    assert!(with(&cat(&[&allow, &guard, &["--presend-live-wf1-lane-probe", "5", "--presend-live-wf1-lane-probe-confirm", "yes"]])).is_err());
    // without the guard program: refused
    assert!(with(&cat(&[&allow, &["--presend-live-wf1-lane-probe", "5", "--presend-live-wf1-lane-probe-confirm", "fees-only"]])).unwrap_err().to_string().contains("needs --presend-live-wf1-guard-program"));
    // 1..20 tries per lane
    for bad in ["0", "21", "x"] { assert!(with(&cat(&[&allow, &guard, &["--presend-live-wf1-lane-probe", bad, "--presend-live-wf1-lane-probe-confirm", "fees-only"]])).is_err(), "{bad}"); }
    let x = with(&cat(&[&allow, &guard, &["--presend-live-wf1-lane-probe", "5", "--presend-live-wf1-lane-probe-confirm", "fees-only"]])).unwrap().unwrap().wf1x;
    assert_eq!(x.probe, 5);
    // no probe state without the flags, whatever the mode; no lane given = nothing to send
    let mut c = Ctx::live("probe_off", &[]);
    assert!(c.l().probe.is_none());
    c.p.wf1l_probe_init(Vec::new());
    assert!(c.l().probe.is_none(), "probe_init without the flags does nothing");
    for s in 1000..1004 { c.clock(s); c.tick(s); }
    assert!(c.ev("presend_live_wf1_lane_probe").is_empty() && c.ev("presend_live_wf1_lane_probe_done").is_empty());
    // with the flags and no lane: it ends at once with an empty summary, nothing sent
    let mut c = Ctx::allow("probe_on", &["--presend-live-wf1-lane-probe", "5", "--presend-live-wf1-lane-probe-confirm", "fees-only"]);
    c.p.wf1l_probe_init(Vec::new());
    assert!(c.l().probe.as_ref().is_some_and(|p| p.n == 5 && !p.finished));
    c.clock(1000); c.tick(1000);
    assert!(c.l().probe.as_ref().unwrap().finished);
    assert_eq!(c.ev("presend_live_wf1_lane_probe_done").len(), 1);
    assert!(c.ev("presend_attempt").is_empty() && c.cmds.is_empty());
    // THE PROBE'S BYTES (v1 and legacy): our guard and a tip, NO pump instruction, the watched accounts are made-up keys, T = u64::MAX
    let key = SigningKey::from_bytes(&[7u8; 32]);
    let user: Pk = key.verifying_key().to_bytes();
    for legacy in [false, true] {
        let lc = LiveCfg { allow: true, guard: Some(guard_pk()), legacy, ..LiveCfg::off() };
        let (raw, sig) = PsLive::wf1l_probe_tx(&lc, user, &key, 77, Some(([0x77; 32], 1_000_000)), 1_000, [3; 32], 16 << 20).unwrap();
        let (tx, used) = arbx::tx::parse_wire(&raw).unwrap();
        assert_eq!(used, raw.len());
        assert_eq!(tx.sig, sig);
        assert_eq!(tx.v1, !legacy);
        assert!(tx.ixs.iter().all(|ix| tx.keys[ix.program as usize] != *arbx::snipe::PUMP) && !tx.keys.contains(&arbx::pda::TOKEN_2022), "no buy instruction, no token program in a probe");
        // the pump program is only NAMED (an ignored read-only account of the guard): the feeds deliver the probe as they deliver a try
        assert!(tx.keys.contains(&arbx::snipe::PUMP));
        assert!(arbx::tx::scan(&raw, &|k| *k == *arbx::snipe::PUMP, &|_| false).unwrap().hit);
        let g = tx.ixs.iter().find(|ix| tx.keys[ix.program as usize] == guard_pk()).expect("the guard");
        assert_eq!(u64::from_le_bytes(g.data[9..17].try_into().unwrap()), u64::MAX);
        assert_eq!(u64::from_le_bytes(g.data[1..9].try_into().unwrap()), 0);
        assert_eq!(send::tip_paid(&tx, &[[0x77; 32]]), 1_000_000);
        if !legacy { assert_eq!(arbx::wf1_live::v1_loaded_limit(&raw), Some(16 << 20), "the probe carries the try's loaded-data limit (r109: 1 MiB failed)"); }
        if legacy { assert!(raw.len() <= 1232); } else { assert!((2_050..=2_250).contains(&raw.len()), "{}", raw.len()); assert_eq!(tx.keys.len(), 60); assert_eq!(tx.ixs.len(), 2); }
    }
    assert!(PsLive::wf1l_probe_tx(&LiveCfg::off(), user, &key, 1, None, 0, [0; 32], 16 << 20).is_err(), "no guard program: no probe transaction");
}

/// THE HOT KEYS: the mode (live only with the interlock, the guard program, and written DURING the run), every value key and its
/// range, a bad value refused with a record while the old one stays, absent = the start flag's value
#[test]
fn dip62_hot_keys_and_modes() {
    // pure: the parser
    let c = p62::ctl_parse(br#"{"wf1": "live", "wf1_size": 0.5, "wf1_k": 2, "wf1_exit_slots": 3, "wf1_max_windows": 2, "wf1_max_positions": 2, "wf1_tps": 12, "wf1_max_fills": 9, "wf1_fee_budget": 0.2,
        "wf1_loss_cap": 0.3, "wf1_minutes": 30, "wf1_max_tries": 5000, "wf1_deadline_slots": 2, "wf1_active_try": "on", "wf1_loaded_data_limit": 16777216}"#, S, 20).unwrap();
    assert_eq!(c.mode, Kv::Val(M3::Live));
    assert_eq!(c.kv, [500_000_000, 2, 3, 2, 2, 12, 9, 200_000_000, 300_000_000, 30, 5000, 2, 1, 16_777_216].map(Kv::Val));
    assert!(c.errs.is_empty());
    let c = p62::ctl_parse(br#"{"wf1": "on", "wf1_size": 1.5, "wf1_k": 0, "wf1_tps": 21, "wf1_max_windows": 6, "wf1_deadline_slots": 9, "wf1_fee_budget": "x", "wf1_active_try": 1}"#, S, 20).unwrap();
    assert_eq!(c.mode, Kv::Bad);
    assert_eq!((c.kv[0], c.kv[1], c.kv[5], c.kv[3], c.kv[11], c.kv[7], c.kv[2]), (Kv::Bad, Kv::Bad, Kv::Bad, Kv::Bad, Kv::Bad, Kv::Bad, Kv::Absent));
    assert_eq!((c.errs.len(), c.kv[12]), (8, Kv::Bad));
    // the size key is held to the run's per-buy cap
    assert_eq!(p62::ctl_parse(br#"{"wf1_size": 0.8}"#, 700_000_000, 20).unwrap().kv[0], Kv::Bad);
    assert!(p62::ctl_parse(b"[1]", S, 20).is_err() && p62::ctl_parse(b"{", S, 20).is_err());

    // the engine: starts at LOG; a "live" found at the start is held
    let mut c = Ctx::allow("keys", &[]);
    assert!(c.lines.iter().any(|l| l.contains("DIP62 WF1 LIVE is ALLOWED") && l.contains("STARTS AT LOG") && l.contains("break-even catch rate at +30 [PAPER]: 22%")), "{:?}", c.lines);
    let st = c.ev("presend_live_wf1_live_start");
    assert_eq!((st.len(), st[0]["mode"].as_str(), st[0]["cfg"]["guard_program"].as_str(), st[0]["fail_fee"].as_u64()), (1, Some("log"), Some(GUARD), Some(5_000 + build::v1_priority_fee(c.p.cfg.cu_limit, c.p.cfg.cu_price))));
    assert!(!c.l().live && !c.l().on.load(Ordering::Relaxed));
    let (cap, g) = (c.l().cfg.cap, c.l().cfg.gcap);
    c.p.wf1l_ctl(p62::ctl_parse(br#"{"wf1": "live"}"#, cap, g), "test", true);
    c.pump();
    assert!(!c.l().live && c.l().latch == Some("start"));
    assert!(c.lines.iter().any(|l| l.contains("\"wf1\": \"live\" is HELD at log") && l.contains("when the run started")));
    // still "live" in the file: stays held; "log", then "live": LIVE
    c.key(br#"{"wf1": "live"}"#);
    assert!(!c.l().live);
    c.key(br#"{"wf1": "log"}"#);
    c.key(br#"{"wf1": "live", "wf1_k": 2}"#);
    assert!(c.l().live && c.l().on.load(Ordering::Relaxed) && c.l().sh.live.load(Ordering::Relaxed));
    assert_eq!(c.l().v.k, 2);
    assert!(c.lines.iter().any(|l| l.contains("wf1 log -> live") && l.contains("real WF1 tries are sent now")));
    assert!(c.ev("presend_live_ledger_mode").iter().any(|r| r["ok"] == true && r["dip62"]["wf1"] == "live"));
    assert_eq!(c.p.fs_map()["wf1"], "live");
    assert_eq!(c.p.fs_map()["wf1_live"]["wf1_k"], 2);
    // a bad value: refused with a record, the old one stays; an absent key goes back to the start flag's value
    c.key(br#"{"wf1": "live", "wf1_k": 99, "wf1_size": 0.5}"#);
    assert_eq!((c.l().v.k, c.l().v.size), (2, 500_000_000));
    assert!(c.ev("presend_live_ledger_mode").iter().any(|r| r["ok"] == false && r["key"] == "wf1_k"));
    c.key(br#"{"wf1": "live"}"#);
    assert_eq!((c.l().v.k, c.l().v.size), (3, S));
    // the sender's shared values follow the keys
    c.key(br#"{"wf1": "live", "wf1_max_positions": 3, "wf1_max_tries": 77}"#);
    assert_eq!((c.l().sh.max_pos.load(Ordering::Relaxed), c.l().sh.max_tries.load(Ordering::Relaxed)), (3, 77));
    // off: nothing fed, nothing armed; the log mode's key still works
    c.key(br#"{"wf1": "off"}"#);
    assert!(!c.l().live && c.p.wf1.as_ref().unwrap().mode == ps56_wf1::Mode::Off);
    assert_eq!(c.p.fs_map()["wf1"], "off");

    // WITHOUT THE GUARD PROGRAM "live" is refused, however it is written
    let f = preload_file("noguard", &list80());
    let mut c = Ctx::new(&["--presend-live-wf1", "on", "--presend-live-wf1-preload", f.as_str(), "--presend-live-wf1-live-allow", "on"]);
    assert!(c.lines.iter().any(|l| l.contains("guard program NONE (live is refused)")));
    c.key(br#"{"wf1": "log"}"#);
    c.key(br#"{"wf1": "live"}"#);
    assert!(!c.l().live && !c.l().on.load(Ordering::Relaxed));
    assert!(c.lines.iter().any(|l| l.contains("\"wf1\": \"live\" is REFUSED at log") && l.contains("no --presend-live-wf1-guard-program")), "{:?}", c.lines);
    assert!(c.ev("presend_live_ledger_mode").iter().any(|r| r["ok"] == false && r["err"] == "live held (no_guard_program)"));

    // WITHOUT THE INTERLOCK: dip61's refusal, word for word; no live state at all
    let f = preload_file("nolock", &list80());
    let mut c = Ctx::new(&["--presend-live-wf1", "on", "--presend-live-wf1-preload", f.as_str()]);
    assert!(c.p.wf1l.is_none() && !c.p.wf1l_on());
    c.p.wf1_ctl_apply(ps56_wf1::ctl_parse(br#"{"wf1": "live"}"#), "test");
    c.pump();
    assert!(c.lines.iter().any(|l| l.contains("\"wf1\" REFUSED (WF1 live is not built (log only in this build)): stays log")), "{:?}", c.lines);
    assert!(c.p.fs_map().get("wf1_live").is_none());
    assert_eq!(c.p.wf1l_status(), "");
    assert!(c.p.wf1l_finish().is_none());
}

/// THE PLAN, THE SPLIT AND THE EXCLUSIONS on the engine's own state: a live window's tries carry SPEC 9.4's slices and NEVER a wallet
/// that is the token's creator or already holds >= T; the guard's B and T; the try's bytes in both formats
#[test]
fn dip62_split_exclusion_and_try_bytes() {
    let mut c = Ctx::live("split", &[]);
    let m = [0x31u8; 32];
    // the token's creator is the listed wallet of rank 3; rank 41 buys 1 SOL at slot 1002 (it holds >= T afterwards); rank 12 buys
    // 0.95 SOL on ANOTHER young token (it is "active")
    let other = [0x32u8; 32];
    let mut vo = c.token_other(other);
    let mut v = c.token(m, w(3));
    let e = buy(m, w(41), &mut v, S); c.tx(1002, 5, w(41), vec![e], vec![]);
    let e = buy(other, w(12), &mut vo, 950_000_000); c.tx(1002, 7, w(12), vec![e], vec![]);
    // slot 1003: armed
    c.clock(1003);
    let arm = c.ev("presend_live_wf1_arm");
    assert_eq!(arm.len(), 1, "{:?}", c.p.wf1l_status());
    let id = arm[0]["w"].as_u64().unwrap();
    assert_eq!((arm[0]["mint"].as_str(), arm[0]["armed_slot"].as_u64(), arm[0]["B"].as_u64(), arm[0]["excl"].as_u64(), arm[0]["tries"].as_u64()), (Some(b58(&m).as_str()), Some(1003), Some(v + S), Some(2), Some(3)));
    let sw = c.swin(id).unwrap();
    let x = sw.wf1.clone().unwrap();
    // B = the curve at the slot's start + 1 SOL; T = 0.989 SOL worth at B; the last valid slot = armed slot + 1
    assert_eq!((x.slot, x.rf.0, x.b, x.dl, x.guard, x.legacy), (1003, v, v + S, 1, guard_pk(), false));
    assert_eq!(x.t, wl::t_of(v + S, 0.989e9));
    assert_eq!(arm[0]["T"].as_u64(), Some(x.t));
    // 2 rank blocks (the third block of k 3 is past the 80-wallet list) + the active-first try (rank 12 first)
    assert_eq!(x.slices.len(), 3);
    assert_eq!((x.slices[0].len(), x.slices[1].len(), x.slices[2].len()), (39, 39, 40), "the blocks do not shift: each lost its excluded wallet");
    assert!(x.active);
    assert_eq!(x.slices[2][0], 11, "rank 12 was active: first of the active-first try");
    for s in x.slices.iter() { assert!(!s.contains(&2) && !s.contains(&40), "the creator (rank 3) and the holder (rank 41) are never carried: {s:?}"); }
    for r in 0..80u8 { if r != 2 && r != 40 { assert!(x.slices.iter().any(|s| s.contains(&r)), "rank {} is in no try", r + 1); } }
    // the watched accounts = the associated Token-2022 accounts of those wallets for THIS mint (SPEC 9.3)
    let ws = p62::watched(&x, 0);
    assert_eq!(ws.len(), 39);
    assert_eq!(ws[0], arbx::pda::ata(&w(1), &m, &arbx::pda::TOKEN_2022));
    assert!(!ws.contains(&arbx::pda::ata(&w(3), &m, &arbx::pda::TOKEN_2022)));
    // THE SENDER'S DECISION: try 1, 2, 3 of the slot take slices 0, 1, 2; a 4th is not built; outside the armed slot nothing
    for n in 1..=3u32 { assert_eq!(p62::att_plan(&x, 1003, n, 0).unwrap().4, n as usize - 1); }
    assert_eq!(p62::att_plan(&x, 1003, 4, 0).unwrap_err(), "wf1_slot_done");
    assert_eq!(p62::att_plan(&x, 1004, 1, 0).unwrap_err(), "window_over");
    assert_eq!(p62::att_plan(&x, 1002, 1, 0).unwrap_err(), "window_over");
    let (spend, min_out, _, vl, _) = p62::att_plan(&x, 1003, 1, 0).unwrap();
    assert_eq!(spend, S);
    assert_eq!(vl, ((v + S) as f64 * 1.135) as u64, "the buy's limit: the curve at B x 1.135");
    assert_eq!(min_out, wl::min_out(x.rf.0, x.rf.1, x.b, 1.135, S, x.fr).unwrap().0);
    // THE TRY'S BYTES, v1: the guard is instruction 0 with this slice, our own account and the curve; then creation, WSOL, buy, tip
    let key = SigningKey::from_bytes(&[7u8; 32]);
    let user: Pk = key.verifying_key().to_bytes();
    let la = sw.launch.clone();
    let (raw, roles, sig) = p62::build_try(&x, user, &key, &la, 2, spend, min_out, 65_000, 1_000, Some(([0x77; 32], 1_000_000)), [9; 32], None).unwrap();
    assert_eq!((roles.guard, roles.ata, roles.buy, roles.tip), (Some(0), Some(1), Some(3), Some(4)));
    let (tx, used) = arbx::tx::parse_wire(&raw).unwrap();
    assert_eq!((used, tx.v1, tx.sig == sig, tx.keys.len(), raw.len()), (raw.len(), true, true, 60, 2_201));
    assert_eq!((tx.cu_limit, tx.cu_price_micro), (Some(65_000), Some(65)));
    let g = &tx.ixs[0];
    assert_eq!(tx.keys[g.program as usize], guard_pk());
    assert_eq!(g.data, wl::guard_data(1004, x.t, x.b, 40, 3));
    let gk: Vec<Pk> = g.accounts.iter().map(|i| tx.keys[*i as usize]).collect();
    assert_eq!(gk[..40], p62::watched(&x, 2)[..]);
    assert_eq!((gk[40], gk[41]), (arbx::pda::ata(&user, &m, &arbx::pda::TOKEN_2022), la.bonding_curve));
    assert_eq!(tx.keys[tx.ixs[3].program as usize], *arbx::snipe::PUMP);
    assert_eq!(u64::from_le_bytes(tx.ixs[3].data[16..24].try_into().unwrap()), min_out, "the buy's min tokens out");
    // a v1 try without a run-level loaded-data limit carries 16 MiB; with one, the run's
    assert!(p62::build_try(&x, user, &key, &la, 0, spend, min_out, 65_000, 1_000, None, [9; 32], Some(20_000_000)).is_ok());
    // LEGACY: the same window in the fallback format cannot hold 40 watched accounts
    let mut xl = x.clone(); xl.legacy = true;
    assert!(p62::build_try(&xl, user, &key, &la, 0, spend, min_out, 65_000, 1_000, Some(([0x77; 32], 1_000_000)), [9; 32], None).unwrap_err().contains("bytes (legacy)"));
    // ... a legacy window's slices hold 9: one packet, the guard at index 2
    xl.slices = Arc::new(wl::slices(80, &w1::Mask::default(), &(0..80).collect::<Vec<u8>>(), 3, wl::PER_LEGACY, false));
    let (raw, roles, sig) = p62::build_try(&xl, user, &key, &la, 0, spend, min_out, 65_000, 1_000, Some(([0x77; 32], 1_000_000)), [9; 32], Some(16_777_216)).unwrap();
    assert!(raw.len() <= 1232, "{}", raw.len());
    assert_eq!((roles.guard, roles.ata, roles.buy), (Some(2), Some(3), Some(5)));
    let (tx, _) = arbx::tx::parse_wire(&raw).unwrap();
    assert!(!tx.v1 && tx.sig == sig);
    assert_eq!((tx.keys[tx.ixs[2].program as usize], tx.ixs[2].data[25], tx.ixs[2].accounts.len()), (guard_pk(), 9, 21));
    assert_eq!(tx.ixs[2].data[0], 0x57, "the merged program's WF1 op");
    // the failed try's fee in both formats (5,000 + the priority fee)
    assert_eq!(p62::fail_fee(false, 65_000, 1_000), 5_065);
    assert_eq!(p62::fail_fee(true, 65_000, 1_000), psfeeab::fail_fee(65_000, 1_000));
    // THE LEGACY FORMAT end to end: 3 rank blocks of 9 (+ the active try); the start line says what is NOT carried
    let mut c = Ctx::live("legacy", &["--presend-live-wf1-format", "legacy"]);
    assert!(c.lines.iter().any(|l| l.contains("DIP62 WF1 LIVE SPLIT: list 80 wallets | 3 rank block(s) of 9 per try + the active-first try = 4 tries") && l.contains("NOT CARRIED: 53 wallets (ranks 28..80): raise wf1_k to 9")), "{:?}", c.lines);
    c.token(m, CREATOR);
    c.clock(1003);
    let id = *c.p.armed.get(&m).expect("armed");
    let x = c.swin(id).unwrap().wf1.unwrap();
    assert!(x.legacy && x.slices.len() == 4 && x.slices.iter().all(|s| s.len() == 9));
    assert_eq!(x.slices[..3].concat(), (0..27).collect::<Vec<u8>>());
}

impl Ctx {
    /// another young token (created at 990, 9 SOL bought at 991: 39 SOL, under A1's 10 SOL bought: never armed). -> its curve
    fn token_other(&mut self, m: Pk) -> u64 {
        self.tx(990, 2, CREATOR, vec![], vec![cr(m, CREATOR)]);
        let mut v = 30 * S;
        let tr: Vec<TradeEvent> = (0..9u8).map(|i| buy(m, w(160 + i), &mut v, S)).collect();
        self.tx(991, 2, w(160), tr, vec![]);
        v
    }
}

/// THE SPLIT IS A SETTING: by default k rank blocks and NO active-first try; the list may hold up to 240 wallets; wallets beyond
/// k x 40 are not carried and the start says so once; the hot keys change it; every record names the split in use
#[test]
fn dip62_split_setting_default_and_240_wallets() {
    let m = [0x31u8; 32];
    // DEFAULT on an 80-wallet list: k 3 -> the 2 blocks that exist, no active try: 2 tries per armed token-slot
    let mut c = Ctx::live("def", &["--presend-live-wf1-active-try", "off"]);
    assert_eq!((c.l().v.k, c.l().v.active, c.l().n_list, c.l().split()), (3, 0, 80, (2, 80, 0)));
    assert!(c.lines.iter().any(|l| l.contains("DIP62 WF1 LIVE SPLIT: list 80 wallets | 3 rank block(s) of 40 per try (no active-first try) = 2 tries per armed token-slot | carried 80") && !l.contains("NOT CARRIED")), "{:?}", c.lines);
    let st = c.ev("presend_live_wf1_live_start");
    assert_eq!(st[0]["split"], serde_json::json!({"k": 3, "per": 40, "active_try": false, "list": 80, "tries": 2, "carried": 80, "not_carried": 0}));
    // (2 tries: the paper's break-even is the 2-try one, 14% at 1.0 SOL)
    assert!(c.lines.iter().any(|l| l.contains("break-even catch rate at +30 [PAPER]: 14%") || l.contains("break-even catch rate at +30 [PAPER]: 15%")), "{:?}", c.lines);
    let be = st[0]["break_even_30"].as_f64().unwrap();
    assert!((be - wl::break_even(S, 2, st[0]["fail_fee"].as_u64().unwrap(), true)).abs() < 1e-12 && be > 0.13 && be < 0.16, "{be}");
    c.token(m, CREATOR);
    c.clock(1003);
    let id = *c.p.armed.get(&m).expect("armed");
    let x = c.swin(id).unwrap().wf1.unwrap();
    assert_eq!((x.slices.len(), x.active, x.slices[0].clone(), x.slices[1].clone()), (2, false, (0..40).collect::<Vec<u8>>(), (40..80).collect::<Vec<u8>>()));
    assert_eq!(p62::att_plan(&x, 1003, 3, 0).unwrap_err(), "wf1_slot_done");
    assert_eq!(c.ev("presend_live_wf1_arm")[0]["tries"], 2);
    assert_eq!(c.ev("presend_live_wf1_arm")[0]["active_try"], false);
    // THE HOT KEYS: the active try on (k + 1 tries from the next armed slot on); k 1 (ranks 41-80 not carried any more)
    c.key(br#"{"wf1": "live", "wf1_active_try": "on"}"#);
    assert_eq!((c.l().v.active, c.l().split()), (1, (3, 80, 0)));
    assert!(c.ev("presend_live_ledger_mode").iter().any(|r| r["ok"] == true && r["dip62"]["wf1_active_try"] == "on"));
    c.clock(1004);
    let x = c.swin(id).unwrap().wf1.unwrap();
    assert_eq!((x.slices.len(), x.active, x.slices[2].len()), (3, true, 40));
    c.key(br#"{"wf1": "live", "wf1_k": 1}"#);
    assert_eq!((c.l().v.active, c.l().split()), (0, (1, 40, 40)), "an absent key is the start flag's value again");
    assert_eq!(c.p.fs_map()["wf1_live"]["wf1_active_try"], "off");
    c.key(br#"{"wf1": "live", "wf1_active_try": "yes"}"#);
    assert!(c.ev("presend_live_ledger_mode").iter().any(|r| r["ok"] == false && r["key"] == "wf1_active_try"));

    // A 240-WALLET LIST (and 16 more in the file: cut at 240): k 3 carries ranks 1-120 and SAYS that 120 are not carried
    let f = preload_file("big", &list_n(255));
    let big = ["--presend-live-wf1", "on", "--presend-live-wf1-preload", f.as_str(), "--presend-live-wf1-live-allow", "on", "--presend-live-wf1-guard-program", GUARD];
    let mut c = Ctx::new(&big);
    c.l().sh.test_seen(&["helius-ps"]);
    assert_eq!((c.l().n_list, c.l().split()), (240, (3, 120, 120)));
    assert!(c.lines.iter().any(|l| l.contains("list 240 wallets | 3 rank block(s) of 40 per try (no active-first try) = 3 tries") && l.contains("NOT CARRIED: 120 wallets (ranks 121..240): raise wf1_k to 6") && l.contains("[WARNING]")), "{:?}", c.lines);
    assert!(c.lines.iter().any(|l| l.contains("WF1 PRELOAD") && l.contains("the first 240 are used")), "{:?}", c.lines);
    c.key(br#"{"wf1": "live", "wf1_k": 6}"#);
    assert_eq!(c.l().split(), (6, 240, 0));
    // the creator is rank 130, rank 239 holds: neither is carried; rank 240's buy is THE trigger and its try (block 6) carries it
    let mut v = c.token(m, w(130));
    let e = buy(m, w(239), &mut v, S); c.tx(1002, 5, w(239), vec![e], vec![]);
    c.clock(1003);
    let id = *c.p.armed.get(&m).expect("armed");
    let x = c.swin(id).unwrap().wf1.unwrap();
    // (block 4 = ranks 121-160 also loses ranks 150-157: the token's eight first buyers are listed here and hold >= T)
    assert_eq!((x.slices.len(), x.atas.len(), x.slices[5].len(), x.slices[3].len()), (6, 240, 39, 31));
    assert!((149..157).all(|r| !x.slices[3].contains(&r)));
    assert!(!x.slices[3].contains(&129) && !x.slices[5].contains(&238) && x.slices[5].contains(&239));
    assert_eq!(p62::watched(&x, 5).last(), Some(&arbx::pda::ata(&w(240), &m, &arbx::pda::TOKEN_2022)));
    for n in 1..=6u32 { c.att(id, m, 1003, n); }
    let e = buy(m, w(240), &mut v, S); c.tx(1003, 10, w(240), vec![e], vec![]);
    for s in 1004..=1008 { c.clock(s); c.tick(s); }
    let k = c.ev("presend_live_wf1_catch");
    assert_eq!(k.len(), 1, "{k:?}");
    assert_eq!((k[0]["rank"].as_u64(), k[0]["carried"].as_bool(), k[0]["sent"].as_u64(), k[0]["filled"].as_bool()), (Some(240), Some(true), Some(6), Some(false)));
    assert_eq!(k[0]["split"], serde_json::json!({"k": 6, "per": 40, "active_try": false}));
    // WITHOUT THE INTERLOCK the list is the log build's 80 (dip61)
    let mut c = Ctx::new(&["--presend-live-wf1", "on", "--presend-live-wf1-preload", f.as_str()]);
    assert_eq!(c.p.wf1.as_ref().unwrap().listed_n(), 80);
    c.pump();
    assert!(c.lines.iter().any(|l| l.contains("the first 80 are used")));
}

/// THE LIVE WINDOW: nothing arms in log mode; armed on the plan; moved on in place in the next armed slot; ends one slot after its
/// last armed slot; another kind's token is never taken; a T2 trigger takes the token over; WF1's own caps
#[test]
fn dip62_window_arm_move_on_block_and_end() {
    // log mode with the interlock: the rule runs, NOTHING arms, no plan is even sent
    let mut c = Ctx::allow("log", &[]);
    let m = [0x31u8; 32];
    c.token(m, CREATOR);
    c.clock(1003);
    assert!(c.p.wf1.as_mut().unwrap().inline.as_mut().unwrap().core.is_armed(&m, 1003), "the paper's rule holds");
    assert!(c.p.armed.is_empty() && c.ev("presend_live_wf1_arm").is_empty() && c.p.sh.wins.lock().unwrap().is_empty());
    assert_eq!(c.l().armed_now(), 0);
    // live from the next slot on: armed for 1004
    c.key(br#"{"wf1": "live"}"#);
    c.clock(1004);
    let id = *c.p.armed.get(&m).expect("armed");
    assert!(c.p.wf1l_w(id) && !c.p.bt_w(id) && !c.p.mh1_w(id));
    assert_eq!(c.p.wf1l_exit(id), Some((2, 0)), "THE PAPER'S EXIT: 2 slots after the fill");
    assert!(c.p.wf1l_wall(id).is_some() && c.p.wf1l_spend(id) == Some(S) && c.p.wf1l_hi(id) == Some(1005));
    let sw = c.swin(id).unwrap();
    assert_eq!((sw.wf1.as_ref().unwrap().slot, sw.en_slot, sw.spend, sw.mh1.is_none() && sw.bt.is_none() && sw.pd7.is_none()), (1004, 1005, S, true));
    // 1005: still armed (last trade 1001 is 4 slots back: A1's dt 3 fails) -> no plan: the window stays for its slot of grace
    // a trade keeps the token armed: the window MOVES ON in place (same id, the new slot's reference, the try counter kept)
    let mut v = 42 * S;
    let e = buy(m, w(182), &mut v, S / 2); c.tx(1004, 7, w(182), vec![e], vec![]);
    c.att(id, m, 1004, 1);
    c.p.sh.wins.lock().unwrap().iter_mut().for_each(|s| s.n = 1);
    c.clock(1005);
    assert_eq!(c.p.armed.get(&m), Some(&id), "the same window");
    let x = c.swin(id).unwrap().wf1.unwrap();
    assert_eq!((x.slot, x.rf.0, x.b, x.n0), (1005, v, v + S, 1));
    assert_eq!(p62::att_plan(&x, 1005, 2, 0).unwrap().4, 0, "the new slot's first try takes slice 0 again");
    assert_eq!(c.ev("presend_live_wf1_arm").len(), 1);
    // no trade since 1004: A1 fails at 1008 (dt 4); the window expires one slot after its last armed slot
    for s in 1006..=1009 { c.clock(s); c.tick(s); }
    assert!(c.p.armed.get(&m).is_none());
    let d = c.ev("presend_live_disarm");
    assert_eq!((d.len(), d[0]["kind"].as_str(), d[0]["why"].as_str()), (1, Some("wf1"), Some("expired")), "{d:?}");
    assert!(d[0]["wf1"]["slots"].as_u64().unwrap() >= 2);
    // ANOTHER KIND'S TOKEN: a T2 window (as if) armed on a token WF1's rule arms: never taken; counted
    let m2 = [0x41u8; 32];
    let mut v2 = c.token_at(m2, CREATOR, 1010);
    c.p.armed.insert(m2, 4242);
    c.clock(1013);
    assert_eq!(c.p.armed.get(&m2), Some(&4242));
    assert_eq!(c.skip("blocked_armed"), 1);
    c.p.armed.remove(&m2);
    // a position of ours just closed on it (any kind's): blocked too
    c.p.free_at.insert(m2, Instant::now() + Duration::from_secs(60));
    let e = buy(m2, w(192), &mut v2, S / 2); c.tx(1013, 9, w(192), vec![e], vec![]);
    c.clock(1014);
    assert_eq!(c.skip("blocked_position"), 1);
    c.p.free_at.remove(&m2);
    // free again: armed; then a T2 / re-arm / PD7 arm on the token TAKES IT OVER
    let e = buy(m2, w(193), &mut v2, S / 2); c.tx(1014, 9, w(193), vec![e], vec![]);
    c.clock(1015);
    let id2 = *c.p.armed.get(&m2).expect("armed");
    c.p.wf1l_take_over(&m2);
    c.pump();
    assert!(c.p.armed.get(&m2).is_none());
    assert!(c.ev("presend_live_disarm").iter().any(|r| r["w"] == id2 && r["why"] == "superseded" && r["kind"] == "wf1"));
    // WF1's own caps: the tries budget stops the arming
    c.key(br#"{"wf1": "live", "wf1_max_tries": 1}"#);
    let e = buy(m2, w(194), &mut v2, S / 2); c.tx(1015, 9, w(194), vec![e], vec![]);
    c.clock(1016);
    assert!(c.p.armed.get(&m2).is_none(), "1 try was sent in this run: the budget of 1 is spent");
    // (the budget check on the next tick takes WF1 back to log)
    c.tick(1016);
    assert!(!c.l().live && c.l().latch == Some("max_tries"));
    assert!(c.ev("presend_live_wf1_budget").iter().any(|r| r["budget"] == "max_tries"));
    // leaving live ends every armed window; the mode key "off" too
    let mut c = Ctx::live("modeoff", &[]);
    c.token(m, CREATOR);
    c.clock(1003);
    assert!(c.p.armed.contains_key(&m));
    c.key(br#"{"wf1": "log"}"#);
    assert!(c.p.armed.is_empty());
    assert!(c.ev("presend_live_disarm").iter().any(|r| r["why"] == "wf1_mode"));
    // THE RUN'S STOP: nothing arms
    let mut c = Ctx::live("stopped", &[]);
    c.token(m, CREATOR);
    c.p.stopped = Some("test");
    c.clock(1003);
    assert!(c.p.armed.is_empty());
    assert_eq!(c.skip("stopped"), 1);
}

/// A FAILED TRY BY GUARD ERROR CLASS, ITS OWN FEE BUDGET; A FILL, THE PAPER'S 2-SLOT EXIT, THE CLOSE; THE CATCH RATE on the same
/// trigger as the paper; none of it in the T2 counts
#[test]
fn dip62_tries_fill_exit_and_catch_rate() {
    let _acct = ACCT_TESTS.lock().unwrap_or_else(|e| e.into_inner());
    let mut c = Ctx::live("fill", &[]);
    let m = [0x31u8; 32];
    let mut v = c.token(m, CREATOR);
    c.clock(1003);
    let id = *c.p.armed.get(&m).expect("armed");
    // three tries of the slot; the first two land BEFORE the listed wallet's buy: the guard's error 1 (nobody holds T yet)
    let (a1, a2, a3) = (c.att(id, m, 1003, 1), c.att(id, m, 1003, 2), c.att(id, m, 1003, 3));
    assert_eq!(c.l().sh.sent.load(Ordering::Relaxed), 3);
    c.failed(1003, 3, a1, 0, 1, 5_065);
    c.failed(1003, 6, a2, 0, 1, 5_065);
    assert_eq!(c.l().fee_failed(), 10_130);
    // THE TRIGGER: rank 7 buys 1 SOL at idx 10; our third try lands at idx 22, behind it: the guard passes, the buy fills
    let e = buy(m, w(7), &mut v, S); c.tx(1003, 10, w(7), vec![e], vec![]);
    let e2 = buy(m, w(183), &mut v, S / 2); c.tx(1003, 20, w(183), vec![e2], vec![]);
    let tok = c.fill(m, &mut v, 1003, 22, S, a3);
    let f = c.ev("presend_live_fill");
    assert_eq!((f.len(), f[0]["kind"].as_str(), f[0]["wf1"]["armed_slot"].as_u64(), f[0]["wf1"]["slot"].as_u64(), f[0]["wf1"]["idx"].as_u64(), f[0]["wf1"]["tokens"].as_u64()), (1, Some("wf1"), Some(1003), Some(1003), Some(22), Some(tok)), "{f:?}");
    assert_eq!(c.l().fills(), 1);
    assert!(c.p.pos.contains_key(&m) && c.p.armed.get(&m).is_none());
    assert_eq!(c.l().sh.open_pos.load(Ordering::Relaxed), 1);
    // NOT in the T2 counts: the run's fills, the one-position pause, the run's failed-fee budget
    assert_eq!(c.p.st.fills, 0);
    assert!(!c.p.sh.pause_pos.load(Ordering::Relaxed), "a WF1 position never sets the one-position pause");
    assert_eq!(c.p.fee_24h, 0, "a failed WF1 try's fee is in WF1's own budget only");
    // while the position is open: no new WF1 window on the token (SPEC 7)
    c.clock(1004);
    assert!(c.p.armed.get(&m).is_none());
    assert!(c.skip("blocked_position") >= 1);
    // THE PAPER'S EXIT: the sell goes when the slot clock reaches fill slot + 2
    c.tick(1004);
    assert!(c.ev("presend_live_exit").is_empty(), "held 1 slot: not yet");
    c.clock(1005); c.tick(1005);
    let x = c.ev("presend_live_exit");
    assert_eq!((x.len(), x[0]["kind"].as_str()), (1, Some("wf1")), "{x:?}");
    assert!(c.cmds.iter().any(|q| matches!(q, Cmd::Sell { mint, .. } if *mint == m)), "the plain sell round");
    assert!(c.lines.iter().any(|l| l.contains("PRESEND LIVE EXIT") && l.contains("[wf1]")));
    // the landed tries' records say wf1, their class and how many slots after the armed slot
    c.clock(1006); c.tick(1006);
    let lands = c.ev("presend_attempt_land");
    assert_eq!(lands.iter().filter(|r| r["kind"] == "wf1" && r["res"] == "g1_no_holder").count(), 2, "{lands:?}");
    assert!(lands.iter().any(|r| r["kind"] == "wf1" && r["res"] == "ok" && r["wf1"]["slots_after"] == 0));
    // THE TRIGGER'S PAPER is done 3 slots after it: the catch record on the SAME trigger
    c.clock(1007); c.tick(1007);
    let k = c.ev("presend_live_wf1_catch");
    assert_eq!(k.len(), 1, "{k:?}");
    let r = &k[0];
    assert_eq!((r["slot"].as_u64(), r["idx"].as_u64(), r["wallet"].as_str(), r["rank"].as_u64(), r["window"].as_u64(), r["sent"].as_u64()), (Some(1003), Some(10), Some(b58(&w(7)).as_str()), Some(7), Some(id), Some(3)));
    assert_eq!((r["in15"].as_bool(), r["in30"].as_bool(), r["carried"].as_bool(), r["filled"].as_bool(), r["fill"]["pos_after"].as_i64()), (Some(true), Some(true), Some(true), Some(true), Some(12)));
    assert_eq!((r["results"]["g1_no_holder"].as_u64(), r["results"]["ok"].as_u64()), (Some(2), Some(1)));
    assert_eq!((r["catch_30"]["n"].as_u64(), r["catch_30"]["filled"].as_u64(), r["catch_30"]["pct"].as_f64()), (Some(1), Some(1), Some(100.0)));
    // the paper next to it: its 0.5 SOL result at +15 / +30, scaled to our 1.0 SOL; the nearest row to our landing (+12 -> the +15 row)
    assert_eq!(r["paper"]["near_row"].as_i64(), Some(15));
    assert_eq!(r["paper"]["scaled_30"].as_i64(), Some(r["paper"]["p05_30"].as_i64().unwrap() * 2));
    assert_eq!(c.l().catch(), (1, 1, 1, 1, 1, 1));
    // the status line and run_end carry the catch rate, the break-even for the size in use and the go-on line
    let s = c.p.wf1l_status();
    assert!(s.contains("WF1 LIVE LIVE") && s.contains("CATCH RATE +30: 1 of 1 = 100.0%") && s.contains("break-even 22% PAPER, go-on line 32%") && s.contains("\"g1_no_holder\": 2"), "{s}");
    let fin = c.p.wf1l_finish().unwrap();
    assert_eq!((fin["fills"].as_u64(), fin["fee_failed"].as_u64(), fin["tries"]["sent"].as_u64(), fin["tries"]["results"]["g1_no_holder"].as_u64()), (Some(1), Some(10_130), Some(3), Some(2)));
    assert_eq!((fin["catch"]["in30"].as_u64(), fin["catch"]["filled30"].as_u64(), fin["catch"]["gate"].as_str(), fin["catch"]["gate_triggers"].as_u64()), (Some(1), Some(1), Some("not enough triggers"), Some(300)));
    assert!((fin["catch"]["break_even_30_pct"].as_f64().unwrap() - 21.5).abs() < 1.0, "{}", fin["catch"]["break_even_30_pct"]);
    assert_eq!(fin["exits"].as_object().unwrap().values().filter_map(|x| x.as_u64()).sum::<u64>(), 1);
    // the dipmon sample (ops/tui-go/internal/core/testdata/dip62): DIP62_DUMP=path writes this run's records and its run_end
    if let Ok(p) = std::env::var("DIP62_DUMP") {
        c.pump();
        let mut out = String::new();
        for r in &c.recs { out.push_str(&r.to_string()); out.push('\n'); }
        out.push_str(&serde_json::json!({"ev": "run_end", "presend_live": {"wf1_live": fin}}).to_string()); out.push('\n');
        std::fs::write(p, out).unwrap();
    }
}

/// A TRIGGER WE DID NOT FILL counts against the catch rate; the classes of the other guard errors; triggers seen in LOG mode are
/// not counted
#[test]
fn dip62_missed_trigger_and_error_classes() {
    let mut c = Ctx::live("miss", &[]);
    let m = [0x31u8; 32];
    let mut v = c.token(m, CREATOR);
    c.clock(1003);
    let id = *c.p.armed.get(&m).expect("armed");
    let (a1, a2, a3) = (c.att(id, m, 1003, 1), c.att(id, m, 1003, 2), c.att(id, m, 1003, 3));
    // the trigger at idx 10; our tries: one before it (error 1), one a slot too late (error 2), one into a pumped curve (6042)
    c.failed(1003, 3, a1, 0, 1, 5_065);
    let e = buy(m, w(7), &mut v, S); c.tx(1003, 10, w(7), vec![e], vec![]);
    c.clock(1004);
    c.failed(1005, 2, a2, 0, 2, 5_065);
    c.failed(1004, 4, a3, 3, 6042, 5_065);
    for s in 1005..=1008 { c.clock(s); c.tick(s); }
    let k = c.ev("presend_live_wf1_catch");
    assert_eq!(k.len(), 1, "{k:?}");
    assert_eq!((k[0]["in30"].as_bool(), k[0]["filled"].as_bool(), k[0]["window"].as_u64(), k[0]["carried"].as_bool()), (Some(true), Some(false), Some(id), Some(true)));
    assert_eq!((k[0]["results"]["g1_no_holder"].as_u64(), k[0]["results"]["g2_slot"].as_u64(), k[0]["results"]["6042"].as_u64()), (Some(1), Some(1), Some(1)));
    assert_eq!(c.l().catch(), (1, 1, 1, 1, 1, 0), "in the band, covered, carried, NOT filled: 0 of 1");
    assert_eq!(c.l().fee_failed(), 3 * 5_065);
    let s = c.p.wf1l_status();
    assert!(s.contains("CATCH RATE +30: 0 of 1 = 0.0%"), "{s}");
    // every guard error has its class (the legacy try: the guard at index 2)
    let r0 = pl::Roles { guard: Some(0), ata: Some(1), buy: Some(3), tip: Some(4) };
    assert_eq!([1u32, 2, 3, 4, 5, 6, 9].map(|c| wl::classify(&format!("ix0:custom:0x{c:x}"), &r0)), ["g1_no_holder", "g2_slot", "g3_own", "g4_data", "g5_accounts", "g6_floor", "g_other"]);
    // LOG MODE: the same trigger is in the paper's record, NOT in the catch counts (no try existed)
    let mut c = Ctx::allow("logtrig", &[]);
    let mut v = c.token(m, CREATOR);
    c.clock(1003);
    let e = buy(m, w(7), &mut v, S); c.tx(1003, 10, w(7), vec![e], vec![]);
    for s in 1004..=1008 { c.clock(s); c.tick(s); }
    assert_eq!(c.ev("presend_live_wf1_trig").len(), 1);
    assert!(c.ev("presend_live_wf1_catch").is_empty());
    assert_eq!(c.l().catch(), (0, 0, 0, 0, 0, 0));
}

/// EVERY BUDGET takes WF1 back to LOG by itself and holds it there until the key is written "log", then "live" again
#[test]
fn dip62_budgets() {
    let m = [0x31u8; 32];
    // the failed-try fee budget
    let mut c = Ctx::live("fee", &["--presend-live-wf1-fee-budget-sol", "0.001"]);
    c.token(m, CREATOR);
    c.clock(1003);
    let id = *c.p.armed.get(&m).expect("armed");
    let a1 = c.att(id, m, 1003, 1);
    c.failed(1003, 3, a1, 0, 1, 600_000);
    assert!(c.l().live);
    let a2 = c.att(id, m, 1003, 2);
    c.failed(1003, 5, a2, 0, 1, 600_000);
    assert!(!c.l().live && c.l().latch == Some("fee_budget") && c.l().trips() == 1);
    assert!(!c.l().on.load(Ordering::Relaxed) && !c.l().sh.live.load(Ordering::Relaxed));
    assert!(c.p.armed.is_empty(), "its armed windows end");
    let b = c.ev("presend_live_wf1_budget");
    assert_eq!((b.len(), b[0]["budget"].as_str(), b[0]["fee_failed"].as_u64()), (1, Some("fee_budget"), Some(1_200_000)));
    assert!(c.lines.iter().any(|l| l.contains("PRESEND LIVE WF1 BUDGET REACHED (fee_budget")));
    // "live" again is held; raising the budget, "log", then "live": live
    c.key(br#"{"wf1": "live"}"#);
    assert!(!c.l().live);
    assert!(c.lines.iter().any(|l| l.contains("HELD at log") && l.contains("the fee_budget budget tripped")));
    c.key(br#"{"wf1": "log", "wf1_fee_budget": 0.01}"#);
    c.key(br#"{"wf1": "live", "wf1_fee_budget": 0.01}"#);
    assert!(c.l().live);
    // ... and a budget still exhausted trips again at once
    c.key(br#"{"wf1": "log"}"#);
    c.key(br#"{"wf1": "live"}"#);
    assert!(!c.l().live && c.l().trips() == 2, "back at the start flag's 0.001 SOL: spent");

    // max fills
    let _acct = ACCT_TESTS.lock().unwrap_or_else(|e| e.into_inner());
    let mut c = Ctx::live("fills", &["--presend-live-wf1-max-fills", "1"]);
    let mut v = c.token(m, CREATOR);
    c.clock(1003);
    let id = *c.p.armed.get(&m).expect("armed");
    let a1 = c.att(id, m, 1003, 1);
    let e = buy(m, w(7), &mut v, S); c.tx(1003, 10, w(7), vec![e], vec![]);
    c.fill(m, &mut v, 1003, 14, S, a1);
    assert!(!c.l().live && c.l().latch == Some("max_fills"));
    assert!(c.p.pos.contains_key(&m), "the open position finishes its exit");
    c.clock(1005); c.tick(1005);
    assert_eq!(c.ev("presend_live_exit").len(), 1);

    // the time limit; the loss cap (pure on the state)
    let mut c = Ctx::live("time", &["--presend-live-wf1-minutes", "30"]);
    c.l().test_live_min = 29;
    assert!(c.l().budget_hit().is_none());
    c.l().test_live_min = 30;
    assert_eq!(c.l().budget_hit().map(|b| b.0), Some("time_limit"));
    c.tick(1000);
    assert!(!c.l().live && c.l().latch == Some("time_limit"));
    let mut c = Ctx::live("loss", &["--presend-live-wf1-loss-cap-sol", "0.2"]);
    c.l().rz_test().send((1, -150_000_000)).unwrap();
    c.tick(1000);
    assert!(c.l().live && c.l().realized().0 == -150_000_000);
    c.l().rz_test().send((2, -60_000_000)).unwrap();
    c.tick(1000);
    assert!(!c.l().live && c.l().latch == Some("loss_cap"));
    // the sender's own stops (pure): not live, the position cap, the tries budget
    let mut c = Ctx::live("plan", &[]);
    c.token(m, CREATOR);
    c.clock(1003);
    let id = *c.p.armed.get(&m).expect("armed");
    let x = c.swin(id).unwrap().wf1.unwrap();
    assert!(p62::att_plan(&x, 1003, 1, 0).is_ok());
    x.sh.open_pos.store(1, Ordering::Relaxed);
    assert_eq!(p62::att_plan(&x, 1003, 1, 0).unwrap_err(), "wf1_cap_positions");
    x.sh.open_pos.store(0, Ordering::Relaxed);
    x.sh.sent.store(450_000, Ordering::Relaxed);
    assert_eq!(p62::att_plan(&x, 1003, 1, 0).unwrap_err(), "wf1_cap_tries");
    x.sh.sent.store(0, Ordering::Relaxed);
    x.sh.live.store(false, Ordering::Relaxed);
    assert_eq!(p62::att_plan(&x, 1003, 1, 0).unwrap_err(), "wf1_not_live");
    // the rate rule: room above half of the lane's and the global bucket
    let (mut g, mut lane) = (send::TokenBucket::new(40.0, 10), send::TokenBucket::new(40.0, 10));
    assert!(p62::rate_ok(&g, &lane, 0).is_ok());
    for _ in 0..5 { lane.try_take(0); }
    assert_eq!(p62::rate_ok(&g, &lane, 0).unwrap_err(), "wf1_reserve_lane");
    let lane = send::TokenBucket::new(40.0, 10);
    for _ in 0..5 { g.try_take(0); }
    assert_eq!(p62::rate_ok(&g, &lane, 0).unwrap_err(), "wf1_reserve_global");
}

impl Ctx {
    /// the engine looks at its preload file now (as 10 s later with a changed file)
    fn reload(&mut self, slot: u64) { self.p.wf1.as_mut().unwrap().test_force_reload(); self.tick(slot); }
    fn core_list(&mut self, k: &Pk) -> Option<u32> { self.p.wf1.as_mut().unwrap().inline.as_mut().unwrap().core.list.get(k).copied() }
}

/// THE LIST IS RE-READ DURING A RUN when its file changes: accepted only when it passes the acceptance line and is newer; a bad or
/// an older file is refused and the old list stays; the tokens' state, the paper under way and the open live position are kept;
/// live arming stops on a list older than 30 h and a reload renews it (the NEWEST accepted list's build time); log mode too
#[test]
fn dip62_list_reload() {
    let _acct = ACCT_TESTS.lock().unwrap_or_else(|e| e.into_inner());
    let now = now_unix();
    let mut c = Ctx::live("rl", &["--presend-live-wf1-active-try", "off", "--presend-live-wf1-max-positions", "3"]);
    let built0 = c.p.wf1.as_ref().unwrap().built_unix;
    assert_eq!((built0, c.l().n_list, c.l().split()), (now - 60, 80, (2, 80, 0)));
    // NOTHING happens while the file does not change (the default)
    for s in 990..994 { c.clock(s); c.tick(s); }
    assert!(c.ev("presend_live_wf1_reload").is_empty());
    // a live position and a paper under way: token m, the trigger of rank 7 at 1003, our fill behind it
    let m = [0x31u8; 32];
    let mut v = c.token(m, CREATOR);
    c.clock(1003);
    let id = *c.p.armed.get(&m).expect("armed");
    let a1 = c.att(id, m, 1003, 1);
    let e = buy(m, w(7), &mut v, S); c.tx(1003, 10, w(7), vec![e], vec![]);
    c.fill(m, &mut v, 1003, 14, S, a1);
    assert!(c.p.pos.contains_key(&m));
    // THE RELOAD: 120 wallets w(41)..w(160): 40 stay, 80 are new, 40 are dropped
    let l2: Vec<Pk> = (41..=160u8).map(w).collect();
    preload_file_at("rl", &l2, now + 5, now, 300.0);
    c.reload(1003);
    let r = c.ev("presend_live_wf1_reload");
    assert_eq!(r.len(), 1, "{r:?}");
    assert_eq!((r[0]["ok"].as_bool(), r[0]["wallets"].as_u64(), r[0]["new"].as_u64(), r[0]["dropped"].as_u64(), r[0]["built_unix"].as_u64(), r[0]["was"]["wallets"].as_u64(), r[0]["was"]["built_unix"].as_u64()),
        (Some(true), Some(120), Some(80), Some(40), Some(now + 5), Some(80), Some(built0)));
    assert_eq!(r[0]["split"]["tries"], 3, "k 3 now carries ranks 1-120");
    assert!(c.lines.iter().any(|l| l.contains("WF1 LIST RELOADED | wallets on 120 | new 80 | dropped 40")), "{:?}", c.lines.last());
    assert_eq!((c.p.wf1.as_ref().unwrap().built_unix, c.p.wf1.as_ref().unwrap().listed_n(), c.l().n_list, c.l().split()), (now + 5, 120, 120, (3, 120, 0)));
    assert_eq!((c.core_list(&w(41)), c.core_list(&w(160)), c.core_list(&w(7))), (Some(1), Some(120), None));
    // KEPT: the live position (its exit comes at fill slot + 2), the token's state (still armed by the rule), the paper under way
    assert!(c.p.pos.contains_key(&m));
    c.clock(1004);
    assert!(c.p.wf1.as_mut().unwrap().inline.as_mut().unwrap().core.is_armed(&m, 1004), "the token's state survived");
    // a NEW wallet (w(100), rank 60 now) buys on the token that existed at the reload: its holding there is unknown -> no trigger
    let e = buy(m, w(100), &mut v, S); c.tx(1004, 9, w(100), vec![e], vec![]);
    c.clock(1005); c.tick(1005);
    assert_eq!(c.ev("presend_live_exit").len(), 1, "the position's exit, 2 slots after the fill");
    for s in 1006..=1009 { c.clock(s); c.tick(s); }
    let t = c.ev("presend_live_wf1_trig");
    assert_eq!(t.len(), 1, "{t:?}");
    assert_eq!((t[0]["wallet"].as_str(), t[0]["rank"].as_u64(), t[0]["slot"].as_u64()), (Some(b58(&w(7)).as_str()), Some(7), Some(1003)), "the paper under way finished with its own rank");
    let k = c.ev("presend_live_wf1_catch");
    assert_eq!((k.len(), k[0]["filled"].as_bool()), (1, Some(true)));
    // ... on a token created AFTER the reload the new wallet triggers with its new rank, and block 2 of the live window carries it;
    // a dropped wallet (w(5)) is nothing any more
    let m3 = [0x33u8; 32];
    let mut v3 = c.token_at(m3, CREATOR, 1010);
    c.clock(1013);
    let id3 = *c.p.armed.get(&m3).expect("armed");
    let x = c.swin(id3).unwrap().wf1.unwrap();
    assert_eq!((x.slices.len(), x.atas.len()), (3, 120));
    assert_eq!(x.atas[59], arbx::pda::ata(&w(100), &m3, &arbx::pda::TOKEN_2022));
    let e = buy(m3, w(100), &mut v3, S); c.tx(1013, 8, w(100), vec![e], vec![]);
    let e = buy(m3, w(5), &mut v3, S); c.tx(1013, 10, w(5), vec![e], vec![]);
    for s in 1014..=1018 { c.clock(s); c.tick(s); }
    let t = c.ev("presend_live_wf1_trig");
    assert_eq!(t.len(), 2, "{t:?}");
    assert_eq!((t[1]["wallet"].as_str(), t[1]["rank"].as_u64(), t[1]["armed"].as_u64()), (Some(b58(&w(100)).as_str()), Some(60), Some(1)));

    // REFUSED, the list in use stays: not JSON; too few wallets; a short history; an OLDER file; the same build again
    let f = preload_file_at("rl", &l2, now + 5, now, 300.0);
    std::fs::write(&f, "{ not json").unwrap();
    c.reload(1018);
    preload_file_at("rl", &list_n(30), now + 50, now, 300.0);
    c.reload(1018);
    preload_file_at("rl", &list80(), now + 50, now, 60.0);
    c.reload(1018);
    preload_file_at("rl", &list80(), now - 30, now, 300.0);
    c.reload(1018);
    preload_file_at("rl", &list80(), now + 5, now, 300.0);
    c.reload(1018);
    let r = c.ev("presend_live_wf1_reload");
    assert_eq!(r.len(), 6, "{r:?}");
    assert!(r[1..].iter().all(|x| x["ok"] == false && x["kept"]["wallets"] == 120 && x["kept"]["built_unix"] == now + 5));
    let errs: Vec<String> = r[1..].iter().map(|x| x["err"].as_str().unwrap_or("").to_string()).collect();
    assert!(errs[0].contains("bad JSON") && errs[1].contains("30 wallets on") && errs[2].contains("history 60 h") && errs[3].contains("not newer") && errs[4].contains("not newer"), "{errs:?}");
    assert_eq!((c.p.wf1.as_ref().unwrap().listed_n(), c.p.wf1.as_ref().unwrap().built_unix, c.p.wf1.as_ref().unwrap().reloads, c.p.wf1.as_ref().unwrap().reload_refused), (120, now + 5, 1, 5));
    assert_eq!(c.core_list(&w(41)), Some(1));
    assert_eq!(c.lines.iter().filter(|l| l.contains("WF1 LIST RELOAD REFUSED")).count(), 5);

    // THE 30 H RULE: 31 hours later the list in use is too old: no live arm (the paper goes on)
    c.p.wf1.as_mut().unwrap().test_now_add = 31 * 3600;
    assert!(c.p.wf1.as_ref().unwrap().list_age_h() > 30.9);
    let m4 = [0x34u8; 32];
    let mut v4 = c.token_at(m4, CREATOR, 1020);
    c.clock(1023);
    assert!(c.p.armed.get(&m4).is_none());
    assert_eq!(c.skip("wf1_list_old"), 1);
    assert!(c.p.wf1.as_mut().unwrap().inline.as_mut().unwrap().core.is_armed(&m4, 1023), "the paper's rule still runs");
    // a file that is itself older than 30 h then: refused
    preload_file_at("rl", &list80(), now + 600, now + 600, 300.0);
    c.reload(1023);
    assert!(c.ev("presend_live_wf1_reload").last().unwrap()["err"].as_str().unwrap().contains("limit 30 h"));
    assert_eq!(c.skip("wf1_list_old"), 1);
    // A FRESH LIST renews it: the newest accepted list's build time counts
    let later = now + 31 * 3600;
    preload_file_at("rl", &list80(), later - 60, later - 120, 300.0);
    c.reload(1023);
    let r = c.ev("presend_live_wf1_reload");
    assert_eq!((r.last().unwrap()["ok"].as_bool(), r.last().unwrap()["wallets"].as_u64()), (Some(true), Some(80)), "{:?}", r.last());
    assert!(c.p.wf1.as_ref().unwrap().list_age_h() < 0.1);
    let e = buy(m4, w(193), &mut v4, S / 2); c.tx(1023, 9, w(193), vec![e], vec![]);
    c.clock(1024);
    assert!(c.p.armed.get(&m4).is_some(), "armed again: {}", c.p.wf1l_status());
    assert_eq!(c.skip("wf1_list_old"), 1);
    let fin = c.p.wf1_finish().unwrap();
    assert_eq!((fin["reloads"].as_u64(), fin["reloads_refused"].as_u64()), (Some(2), Some(6)));

    // LOG MODE (no interlock): the same reload, the list held to the log build's 80 wallets
    let f = preload_file("rllog", &list80());
    let mut c = Ctx::new(&["--presend-live-wf1", "on", "--presend-live-wf1-preload", f.as_str()]);
    c.clock(1000);
    preload_file_at("rllog", &l2, now + 5, now, 300.0);
    c.reload(1000);
    let r = c.ev("presend_live_wf1_reload");
    assert_eq!((r.len(), r[0]["ok"].as_bool(), r[0]["wallets"].as_u64(), r[0]["new"].as_u64(), r[0]["dropped"].as_u64()), (1, Some(true), Some(80), Some(40), Some(40)));
    assert!(r[0]["split"].is_null());
    assert_eq!((c.p.wf1.as_ref().unwrap().listed_n(), c.core_list(&w(120)), c.core_list(&w(121))), (80, Some(80), None));
}

/// THE HARD SAFETY: "live" is refused unless a lane probe of THIS run ended with a try the ENGINE saw land; WF1 uses only the lanes
/// it saw landing; a probe try the engine does not see ends as unseen. THE WATCHDOGS take WF1 back to LOG: acked tries never
/// seen, a token account not confirmed empty after a window, a balance no seen fill explains
#[test]
fn dip62_live_needs_a_seen_probe_and_watchdogs() {
    let f = preload_file("gate", &list80());
    let base = ["--presend-live-wf1", "on", "--presend-live-wf1-preload", f.as_str(), "--presend-live-wf1-live-allow", "on", "--presend-live-wf1-guard-program", GUARD, "--presend-live-wf1-active-try", "on"];
    // NO PROBE in this run: live is refused, whatever is written
    let mut c = Ctx::new(&base);
    c.key(br#"{"wf1": "log"}"#);
    c.key(br#"{"wf1": "live"}"#);
    assert!(!c.l().live && !c.l().on.load(Ordering::Relaxed));
    assert!(c.lines.iter().any(|l| l.contains("\"wf1\": \"live\" is REFUSED at log") && l.contains("this run has no lane probe")), "{:?}", c.lines.last());
    assert!(c.ev("presend_live_ledger_mode").iter().any(|r| r["ok"] == false && r["err"] == "live held (no_lane_probe)"));
    assert!(!c.l().sh.lane_ok("helius-ps"), "no lane may be used before a probe ended");
    // A PROBE UNDER WAY: refused until it has ended. Two tries: lane-a's is SEEN by the engine (our failed tx arrives on the feed with
    // the WF1 code), lane-b's never is
    let (sa, sb) = (c.sig(), c.sig());
    c.l().test_probe_try(sa, "lane-a");
    c.l().test_probe_try(sb, "lane-b");
    c.key(br#"{"wf1": "log"}"#);
    c.key(br#"{"wf1": "live"}"#);
    assert!(!c.l().live);
    assert!(c.lines.iter().any(|l| l.contains("REFUSED at log") && l.contains("the lane probe has not ended yet")));
    // (the r110 arrival: the v1 probe's instructions, delivered with v1 = false, the guard's error at ix0)
    c.probe_failed(1_000, 7, sa, 0, snipe_guard::client::wf1_code(1), 5_005);
    let r = c.ev("presend_live_wf1_lane_probe");
    assert_eq!((r.len(), r[0]["what"].as_str(), r[0]["lane"].as_str(), r[0]["res"].as_str(), r[0]["fee"].as_u64()), (1, Some("landed"), Some("lane-a"), Some("g1_no_holder"), Some(5_005)), "{r:?}");
    c.tick(1_000);
    assert!(!c.l().probe.as_ref().unwrap().finished, "lane-b's try is still open");
    // 45 s without seeing it: the chain is asked (no RPC in a test: no answer), then it ends as unseen
    c.l().test_probe_age(46);
    c.tick(1_001);
    c.l().test_probe_age(31);
    c.tick(1_002);
    let d = c.ev("presend_live_wf1_lane_probe_done");
    assert_eq!(d.len(), 1, "{:?}", c.ev("presend_live_wf1_lane_probe"));
    assert_eq!((d[0]["lanes_seen"].clone(), d[0]["live_possible"].as_bool(), d[0]["lanes"]["lane-a"]["landed_guard"].as_u64(), d[0]["lanes"]["lane-b"]["unseen"].as_u64(), d[0]["lanes"]["lane-b"]["landed_guard"].as_u64()),
        (serde_json::json!(["lane-a"]), Some(true), Some(1), Some(1), Some(0)));
    assert!(c.lines.iter().any(|l| l.contains("lanes the engine SAW landing: lane-a (WF1 live may use these and only these)")), "{:?}", c.lines.last());
    assert!(c.ev("presend_live_wf1_lane_probe").iter().any(|r| r["what"] == "unseen" && r["lane"] == "lane-b"));
    // NOW live is possible, and ONLY on the lane the engine saw
    c.key(br#"{"wf1": "log"}"#);
    c.key(br#"{"wf1": "live"}"#);
    assert!(c.l().live, "{:?}", c.lines.last());
    assert!(c.l().sh.lane_ok("lane-a") && !c.l().sh.lane_ok("lane-b") && !c.l().sh.lane_ok("helius-ps"));
    assert!(c.p.wf1l_status().contains("lanes seen landing lane-a"));
    // A PROBE THAT SAW NOTHING: live stays refused for the whole run
    let mut c = Ctx::new(&base);
    let sx = c.sig();
    c.l().test_probe_try(sx, "lane-a");
    c.l().test_probe_age(46); c.tick(1_000);
    c.l().test_probe_age(31); c.tick(1_001);
    assert!(c.lines.iter().any(|l| l.contains("THE ENGINE SAW NO PROBE TRY LAND: WF1 LIVE STAYS REFUSED")), "{:?}", c.lines.last());
    c.key(br#"{"wf1": "log"}"#);
    c.key(br#"{"wf1": "live"}"#);
    assert!(!c.l().live);
    assert!(c.lines.iter().any(|l| l.contains("the engine saw NO probe try land")));

    // A PROBE TRY THAT ENDS OTHER THAN AT THE GUARD (r109: MaxLoadedAccountsDataSizeExceeded = tx32): a STOP line, that lane is not usable
    let mut c = Ctx::new(&base);
    let (s1, s2) = (c.sig(), c.sig());
    c.l().test_probe_try(s1, "lane-a");
    c.l().test_probe_try(s2, "lane-b");
    c.failed_tx(1_000, 4, s1, 32, 5_005);
    c.probe_failed(1_000, 5, s2, 0, snipe_guard::client::wf1_code(1), 5_005);
    let r = c.ev("presend_live_wf1_lane_probe");
    assert!(r.iter().any(|x| x["lane"] == "lane-a" && x["res"] == "loaded_data_exceeded" && x["err"] == "tx32"), "{r:?}");
    assert!(c.lines.iter().any(|l| l.contains("lane-a #1") && l.contains("MaxLoadedAccountsDataSizeExceeded") && l.contains("[STOP]")), "{:?}", c.lines);
    c.tick(1_001);
    let d = c.ev("presend_live_wf1_lane_probe_done");
    assert_eq!((d[0]["stop"].as_bool(), d[0]["lanes_seen"].clone(), d[0]["other_results"][0]["res"].as_str(), d[0]["loaded_data_limit"].as_u64()), (Some(true), serde_json::json!(["lane-b"]), Some("loaded_data_exceeded"), Some(16 << 20)));
    assert!(c.lines.iter().any(|l| l.contains("DIP62 WF1 LANE PROBE: STOP: 1 probe tries landed with ANOTHER result") && l.contains("raise wf1_loaded_data_limit")), "{:?}", c.lines);
    c.key(br#"{"wf1": "log"}"#);
    c.key(br#"{"wf1": "live"}"#);
    assert!(c.l().live && c.l().sh.lane_ok("lane-b") && !c.l().sh.lane_ok("lane-a"));
    // the hot key: the limit a try carries
    c.key(br#"{"wf1": "live", "wf1_loaded_data_limit": 1048576}"#);
    assert_eq!(c.l().v.loaded, 0, "a too-small limit is refused");
    assert!(c.lines.iter().any(|l| l.contains("\"wf1_loaded_data_limit\" REFUSED")), "{:?}", c.lines.last());
    c.key(br#"{"wf1": "live", "wf1_loaded_data_limit": 20971520}"#);
    assert_eq!(c.l().v.loaded_eff(), 20_971_520);
    assert!(c.lines.iter().any(|l| l.contains("wf1_loaded_data_limit 0 -> 20971520")), "{:?}", c.lines.last());

    // WATCHDOG 1: twelve ACKED tries in a row never seen -> LOG (a seen one in between starts the count again; a try that was not
    // acked does not count)
    let mut c = Ctx::live("wd1", &[]);
    for _ in 0..11 { c.p.wf1l_seen_note(false, true); }
    c.p.wf1l_seen_note(true, true);
    for _ in 0..11 { c.p.wf1l_seen_note(false, true); }
    for _ in 0..50 { c.p.wf1l_seen_note(false, false); }
    assert!(c.l().live && c.l().unseen_run == 11);
    c.p.wf1l_seen_note(false, true);
    c.pump();
    assert!(!c.l().live && c.l().latch == Some("tries_unseen"));
    assert!(c.ev("presend_live_wf1_budget").iter().any(|r| r["budget"] == "tries_unseen"));
    // (after "log" then "live" it runs again: the count starts at 0)
    c.key(br#"{"wf1": "log"}"#); c.key(br#"{"wf1": "live"}"#);
    assert!(c.l().live && c.l().unseen_run == 0);

    // WATCHDOG 2 + 3: a window with a try sent ends -> its token-account check is owed. Read as empty: verified. A balance nobody
    // explains: an UNSEEN FILL -> LOG. No answer in 120 s: LOG
    let m = [0x31u8; 32];
    let mut c = Ctx::live("wd2", &[]);
    c.token(m, CREATOR);
    c.clock(1003);
    let id = *c.p.armed.get(&m).expect("armed");
    c.att(id, m, 1003, 1);
    c.p.disarm(id, "expired");
    c.pump();
    assert!(c.p.wf1l_status().contains("windows verified empty 0 (waiting 1)"), "{}", c.p.wf1l_status());
    c.p.wf1l_window_read(id, 0, false);
    assert!(c.l().live && c.l().checks_ok == 1);
    assert!(c.p.wf1l_status().contains("windows verified empty 1 (waiting 0)"));
    // (a balance that a position of ours explains is verified too)
    c.p.wf1l_window_read(id, 5_000, true);
    assert!(c.l().live && c.l().checks_ok == 2);
    c.p.wf1l_window_read(id, 5_000, false);
    c.pump();
    assert!(!c.l().live && c.l().latch == Some("unseen_fill"));
    assert!(c.lines.iter().any(|l| l.contains("PRESEND LIVE WF1 BUDGET REACHED (unseen_fill") && l.contains("5000 tokens in our account that no fill the engine saw explains")));
    let mut c = Ctx::live("wd3", &[]);
    c.token(m, CREATOR);
    c.clock(1003);
    let id = *c.p.armed.get(&m).expect("armed");
    c.att(id, m, 1003, 1);
    c.p.disarm(id, "expired");
    c.tick(1003);
    assert!(c.l().live, "the check has 120 s");
    c.l().test_age_s = 121;
    c.tick(1004);
    assert!(!c.l().live && c.l().latch == Some("window_unverified"));
    // a window WITHOUT a try owes no check
    let mut c = Ctx::live("wd4", &[]);
    c.token(m, CREATOR);
    c.clock(1003);
    let id = *c.p.armed.get(&m).expect("armed");
    c.p.disarm(id, "expired");
    c.l().test_age_s = 500;
    c.tick(1004);
    assert!(c.l().live);
}

/// OFF = dip61: without the new flags the recorded passes have dip61's fingerprints; with WF1 on in LOG (no interlock) nothing of
/// dip62 exists; with the interlock at LOG the passes differ from the base only by WF1's own lines and records
#[test]
fn dip62_off_is_dip61() {
    let _acct = ACCT_TESTS.lock().unwrap_or_else(|e| e.into_inner());
    arbx::feeds::own_fail_watch(USER);
    let rt = tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap();
    let _g = rt.enter();
    // the fingerprints the dip56 .. dip61 builds pin (dip57_tests DIP56_FINGERPRINTS)
    const FP: [(u8, usize, u64); 2] = [(1, 33_656, 13_851_215_782_879_886_040), (3, 8_005, 13_468_301_345_749_381_121)];
    let fp = dip57_tests::golden_fingerprints().expect("testdata/presend_parity.json is missing");
    assert_eq!(fp, FP.to_vec(), "the recorded passes differ from the dip61 build's");
    let f = preload_file("gold", &list80());
    let log = ["--presend-live-wf1", "on", "--presend-live-wf1-preload", f.as_str()];
    let lock = ["--presend-live-wf1", "on", "--presend-live-wf1-preload", f.as_str(), "--presend-live-wf1-live-allow", "on", "--presend-live-wf1-guard-program", GUARD];
    // (the checkout's own folder name holds "dip62": only what the build itself writes counts)
    let is62 = |l: &str| l.contains("DIP62") || l.contains("\"dip62\"") || l.contains("dip62:") || l.contains("wf1_live") || l.contains("WF1 LIVE");
    let strip = |l: &str| -> Option<String> {
        let (tag, body) = l.split_at(2.min(l.len()));
        if tag != "R " && tag != "F " { return (!is62(l) || l.contains(" | WF1 LIVE ")).then(|| l.to_string().replace("wf1 (dip62: off | log | live; absent = log) + wf1_size / wf1_k / ... (its budgets)", "wf1 (dip56: off | log; absent = log; live refused)")); }
        let Ok(mut v) = serde_json::from_str::<serde_json::Value>(body) else { return Some(l.to_string()) };
        if v["ev"].as_str().is_some_and(|e| e == "presend_live_wf1_live_start") { return None; }
        fn deep(v: &mut serde_json::Value) {
            match v { serde_json::Value::Object(o) => { o.remove("wf1_live"); o.remove("fh"); for x in o.values_mut() { deep(x); } } serde_json::Value::Array(a) => a.iter_mut().for_each(deep), _ => {} }
        }
        deep(&mut v);
        Some(format!("{tag}{v}"))
    };
    let mut n = 0u32;
    for (tag, fe) in [(1u8, 7u64), (3, 0)] {
        let base = dip26_tests::golden_pass(tag, &[], arbx::presend::Params::default(), fe).unwrap();
        assert!(!base.iter().any(|l| is62(l)), "pass {tag}: a dip62 trace without the flags: {:?}", base.iter().find(|l| is62(l)));
        // WF1 on in log, no interlock, against the same with the interlock at LOG: only WF1 LIVE's own lines / records differ
        let a = dip26_tests::golden_pass(tag, &log, arbx::presend::Params::default(), fe).unwrap();
        assert!(!a.iter().any(|l| is62(l)), "pass {tag}: a dip62 trace without the interlock: {:?}", a.iter().find(|l| is62(l)));
        let b = dip26_tests::golden_pass(tag, &lock, arbx::presend::Params::default(), fe).unwrap();
        assert!(b.iter().any(|l| l.contains("DIP62 WF1 LIVE is ALLOWED")), "pass {tag}: the interlock's start line is missing");
        let (sa, sb): (Vec<String>, Vec<String>) = (a.iter().filter_map(|l| strip(l)).collect(), b.iter().filter_map(|l| strip(l)).collect());
        // (the preload's temp name, the hourly / run-time numbers are the same run's: compared whole)
        assert_eq!(sa.len(), sb.len(), "pass {tag}: line counts differ");
        for (x, y) in sa.iter().zip(sb.iter()) {
            if x == y { continue; }
            // the status line: the interlock adds its own part (" | WF1 LIVE LOG: ..."), nothing else moves
            let ok = y.find(" | WF1 LIVE ").is_some_and(|i| x.starts_with(&y[..i]) && y.ends_with(&x[i..]));
            if ok { n += 1; continue; }
            panic!("pass {tag}: the interlock at LOG changed a line:\n  {x}\n  {y}");
        }
    }
    eprintln!("dip62 off = dip61: {n} status lines carry the interlock's own part, nothing else differs");
}

// dip62g (the "lanes_off" hot key): WF1's lane probe half, a child of this one (it uses these helpers)
#[path = "dip62g_wf1_tests.rs"]
mod dip62g_wf1;
