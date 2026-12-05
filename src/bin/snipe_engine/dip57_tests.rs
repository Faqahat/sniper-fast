// ===================================================================================================================
// dip57 tests: BT1 / BT2 (src/bt.rs = the rule, its own tests there against the study's golden vectors and score rows;
// ps57_bt.rs = the engine's arm kinds "bt1" / "bt2": log on the thread "bt", a live path behind an interlock). Declared in
// pslive.rs.
//   the flags, the interlock and the hot keys; the preload's refusals (the model's self-test, its age); the engine's own
//   path against the rule on every golden token; the log records on the probe (window + paper, the live half of the
//   record, through the pause window); a live window (arm, moved on in place, cut, expiry, the stale-reference guard,
//   late trades); a fill, its timer exit and its accounting; the budgets back to LOG per kind; one position per token
//   across kinds; the sender's order and reserve; the sender thread itself, dry; off = dip56 on the recorded tapes; the
//   main loop's cost
// ===================================================================================================================
use super::*;
use super::ps55_mh1::{Kv, M3};
use super::ps57_bt::*;
use super::ps57_bt::Msg;
use arbx::bt as b1;
use arbx::dip::{CreateEvent, TradeEvent};

const USER: Pk = [0x5Au8; 32];
const CREATOR: Pk = [0xC7u8; 32];
const S: u64 = 1_000_000_000;
fn args(extra: &[&str]) -> Vec<String> {
    let mut a: Vec<String> = ["snipe_engine", "--dip", "--live", "--presend-shadow", "--presend-live", "--presend-live-routes", "default=helius-ps", "--presend-live-max-fills", "100",
        "--presend-live-fee-budget-sol", "0.1", "--presend-live-size-sol", "0.35"].iter().map(|s| s.to_string()).collect();
    a.extend(extra.iter().map(|s| s.to_string()));
    a
}
fn cfg(extra: &[&str]) -> Result<Option<Cfg>> { Cfg::from_argv(&args(extra), &arbx::presend::Params { whale_pct: 6.0, exit_slots: 3, ..Default::default() }, true, S) }
fn w(i: u8) -> Pk { let mut k = [i; 32]; k[0] = 0xB7; k }
fn now_unix() -> u64 { std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_secs() }
fn tmp(name: &str) -> String { std::env::temp_dir().join(format!("dip57_{}_{}.json", name, std::process::id())).to_string_lossy().to_string() }

/// the tests' BT2 model: score +0.02 when bs15 > 3.5 SOL and nb2 <= 7.5, else -0.02 (so: a busy close with 6 or 7 buys in 3 slots
/// arms both rules, with 8 or more only BT1, with fewer than 6 only BT2)
fn toy_model() -> serde_json::Value { serde_json::json!({"base": 0.0, "trees": [{"f": [2, -1, 8, -1, -1], "t": [3.5, 0.0, 7.5, 0.0, 0.0], "l": [1, 0, 3, 0, 0], "r": [2, 0, 4, 0, 0], "v": [0.0, -0.02, 0.0, 0.02, -0.02]}]}) }
/// a preload as bt_preload.py writes it, built `built_ago` s ago, with `model` (its self-test rows computed here unless `break_selftest`)
fn preload_file(name: &str, built_ago: u64, model: &serde_json::Value, break_selftest: bool) -> String {
    let feats = serde_json::json!(b1::NAMES[..14]);
    let m = b1::Model::from_parts(&feats, model).expect("a usable model");
    let rows: Vec<serde_json::Value> = (0..20).map(|i| {
        let x: Vec<f64> = (0..14).map(|j| ((i * 7 + j * 3) % 11) as f64 + 0.5).collect();
        serde_json::json!({"x": x, "score": m.score_vec(&x) + if break_selftest { 1e-6 } else { 0.0 }})
    }).collect();
    let j = serde_json::json!({"bt_preload": 1, "built": (now_unix() - built_ago) as f64, "built_pkt": "test", "last_slot": 471_531_244u64, "fit_days": ["2026-11-18", "2026-11-19"], "rows": 1000, "features": feats, "model": model,
        "cut": 0.01, "bt1": {"bs15_min": 4.0, "ss5_min": 0.75, "nb2_min": 6, "nb150_max": 180}, "try": {}, "check": {}, "selftest": rows});
    let p = tmp(name);
    std::fs::write(&p, j.to_string()).unwrap();
    p
}
fn toy(name: &str) -> String { preload_file(name, 60, &toy_model(), false) }
fn leak(v: Vec<String>) -> Vec<&'static str> { v.into_iter().map(|s| &*Box::leak(s.into_boxed_str())).collect() }
/// both kinds on in LOG with the toy model (+ `extra`)
fn log_flags(name: &str, extra: &[&str]) -> Vec<&'static str> { let mut v = vec!["--presend-live-bt1".to_string(), "on".into(), "--presend-live-bt2".into(), "on".into(), "--presend-live-bt-preload".into(), toy(name)]; v.extend(extra.iter().map(|s| s.to_string())); leak(v) }
/// the same with the live interlock
fn live_flags(name: &str, extra: &[&str]) -> Vec<&'static str> { let mut e = vec!["--presend-live-bt-live-allow", "on"]; e.extend_from_slice(extra); log_flags(name, &e) }

/// a pump token on a standard curve
struct Tk { mint: Pk, v: u64, t: u64, n: u8 }
impl Tk {
    fn new(k: u8) -> Tk { let mut mint = [k; 32]; mint[31] = 0x57; Tk { mint, v: 30 * S, t: 1_073_000_000_000_000, n: 0 } }
    fn buy(&mut self, user: Pk, sol: u64) -> TradeEvent {
        let q = (self.t as u128 * sol as u128 / (self.v + sol) as u128) as u64;
        self.v += sol; self.t -= q;
        TradeEvent { mint: self.mint, sol, tok: q, buy: true, user, vsol: self.v, vtok: self.t, fbps: 95, cbps: 30 }
    }
    /// a sell that takes `sol` out of the curve
    fn sell(&mut self, user: Pk, sol: u64) -> TradeEvent {
        let q = (self.t as u128 * sol as u128 / (self.v - sol) as u128) as u64;
        self.v -= sol; self.t += q;
        TradeEvent { mint: self.mint, sol, tok: q, buy: false, user, vsol: self.v, vtok: self.t, fbps: 95, cbps: 30 }
    }
    fn create(&self) -> CreateEvent { CreateEvent { mint: self.mint, bonding_curve: [0x99; 32], user: CREATOR, creator: CREATOR } }
    /// a fresh wallet of this token
    fn wal(&mut self) -> Pk { self.n += 1; let mut k = [self.n; 32]; k[0] = 0xD0; k[1] = self.mint[0]; k }
}

struct Ctx { p: PsLive, atx: crossbeam_channel::Sender<Att>, orx: crossbeam_channel::Receiver<Out>, recs: Vec<serde_json::Value>, lines: Vec<String>, cmds: Vec<Cmd>, n: u64, launch: bool, t0: u64 }
impl Ctx {
    fn new(extra: &[&str]) -> Ctx { let (p, atx, orx) = PsLive::for_test(cfg(extra).unwrap().unwrap(), USER); let mut c = Ctx { p, atx, orx, recs: Vec::new(), lines: Vec::new(), cmds: Vec::new(), n: 0, launch: true, t0: 1_700_000_000_000_000_000 }; c.pump(); c }
    fn pump(&mut self) { for o in self.orx.try_iter() { match o { Out::Rec(v) => self.recs.push(v), Out::Line(l) => self.lines.push(l) } } self.cmds.extend(self.p.take_cmds()); }
    fn ev(&self, k: &str) -> Vec<serde_json::Value> { self.recs.iter().filter(|r| r["ev"] == k).cloned().collect() }
    fn sig(&mut self) -> [u8; 64] { self.n += 1; let mut s = [0u8; 64]; s[..8].copy_from_slice(&self.n.to_be_bytes()); s[8] = 0x57; s }
    fn arr(&mut self, slot: u64, idx: u64, payer: Pk, executed: Option<bool>, x: Option<&arbx::feeds::ExecInfo>, sig: [u8; 64]) -> arbx::feeds::Arrival {
        arbx::feeds::Arrival { feed: if executed == Some(true) { 0 } else { 7 }, slot, t_rx: self.t0 + slot * 400_000_000 + idx * 1_000_000, t_decoded: 0, executed,
            tx: arbx::tx::Tx { sig, keys: vec![payer], ..Default::default() }, poh: None, raw: arbx::feeds::RawTx::None, exec: x.map(|x| Arc::new(x.clone())) }
    }
    /// one executed tx (the launch accounts of any token: derived, unless `launch` is off)
    fn tx_sig(&mut self, slot: u64, idx: u64, payer: Pk, trades: Vec<TradeEvent>, creates: Vec<CreateEvent>, sig: [u8; 64]) {
        let x = arbx::feeds::ExecInfo { index: idx, fee: 5_000, ok: true, trades, creates, mayhem: false };
        let a = self.arr(slot, idx, payer, Some(true), Some(&x), sig);
        let slot_now = slot.max(self.p.sh.slot.load(Ordering::Relaxed));
        self.p.on_arrival(&a, slot_now);
        let l = self.launch;
        self.p.on_exec(&a, &x, slot_now, |m: &Pk| l.then(|| snipe_build::launch_from_target(*m, CREATOR)), &|_| false, None);
        self.pump();
    }
    fn tx(&mut self, slot: u64, idx: u64, e: TradeEvent) { let s = self.sig(); let u = e.user; self.tx_sig(slot, idx, u, vec![e], vec![], s) }
    /// the executed feed at `slot` (another, unknown token's trade): the bt thread's clock, then the plans it made
    fn clock(&mut self, slot: u64) { self.tx(slot, 900, TradeEvent { mint: [0x7F; 32], sol: 1_000_000, tok: 30_000_000_000, buy: true, user: [0x2F; 32], vsol: 31 * S, vtok: 1_000_000_000_000_000, fbps: 95, cbps: 30 }) }
    /// OUR slot clock at `slot` without the executed feed (a shred: not executed)
    fn shred(&mut self, slot: u64) { let s = self.sig(); let a = self.arr(slot, 0, [0x2E; 32], None, None, s); self.p.on_arrival(&a, slot); self.pump(); }
    fn tick(&mut self, slot: u64) { self.p.tick(slot, None); self.pump(); }
    fn create(&mut self, tk: &Tk, slot: u64) { let s = self.sig(); self.tx_sig(slot, 1, CREATOR, vec![], vec![tk.create()], s); }
    /// a busy slot of `tk`: `buys` buys of 1 SOL by fresh wallets, then the first of them sells 1 SOL worth (idx from `idx0`)
    fn busy(&mut self, tk: &mut Tk, slot: u64, idx0: u64, buys: u64) {
        let first = tk.wal();
        for i in 0..buys { let u = if i == 0 { first } else { tk.wal() }; let e = tk.buy(u, S); self.tx(slot, idx0 + i, e); }
        let e = tk.sell(first, S); self.tx(slot, idx0 + buys, e);
    }
    fn d(&mut self) -> &mut Bt { self.p.bt.as_mut().expect("bt on") }
    /// the live plans of kind `q` not armed for `why`
    fn skip(&self, q: usize, why: &str) -> u64 { self.p.bt.as_ref().expect("bt on").skips(q).get(why).copied().unwrap_or(0) }
    fn core(&mut self) -> &mut b1::Core { &mut self.d().inline.as_mut().expect("inline").core }
    fn key(&mut self, b: &[u8]) { let (cap, g) = (self.d().cfg.cap, self.d().cfg.gcap); self.p.bt_ctl_apply(ctl_parse(b, cap, g), "test", false); self.pump(); }
    fn swin(&self, id: u64) -> Option<SWin> { self.p.sh.wins.lock().unwrap().iter().find(|s| s.id == id).cloned() }
    fn wid(&self, m: &Pk) -> u64 { *self.p.armed.get(m).unwrap_or_else(|| panic!("no window armed: {}", self.p.bt_status())) }
    /// a try of window `id` registered as the sender does (signed in slot `slot` for that slot on the window's reference)
    fn att(&mut self, id: u64, m: Pk, slot: u64, n: u32) -> [u8; 64] {
        let sw = self.swin(id).expect("armed");
        let b = sw.bt.clone().expect("a BT window");
        let (min_out, lim, _) = pl::limit_min_out(b.rf.0, b.rf.1, b.size, b.fr, b1::DROP_PRICE).unwrap();
        let mut sg = self.sig(); sg[9] = 0xA7;
        self.atx.send(Att { sp: None, w: id, n, mint: m, sig: sg, tag: pl::PS_TAG | 0x57, path: "helius-ps".into(), client: "JitoLabs".into(), slot, deadline: slot, lim, min_out,
            p_sign: b.rf.0 as f64 / b.rf.1 as f64, sign_pos: sw.pos, t_send: self.t0 + slot * 400_000_000, roles: pl::Roles { guard: Some(2), ata: Some(3), buy: Some(5), tip: None }, tip: 0, wst: "written",
            ob6: 0.0, grd: Grd::default(), fa: None, bd: None, x46: psprobe46::X46 { spend: b.size, fr: sw.fr, sv: sw.vsol, st: sw.vtok, min: min_out, ..Default::default() }, rf: None, rg: None, rv7: None }).unwrap();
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
    /// OUR buy of `spend` landing now (slot, idx) with the signature of a registered try
    fn fill(&mut self, tk: &mut Tk, slot: u64, idx: u64, spend: u64, sg: [u8; 64]) -> u64 {
        let e = tk.buy(USER, (spend as f64 / 1.0125) as u64);
        let tok = e.tok;
        self.tx_sig(slot, idx, USER, vec![e], vec![], sg);
        tok
    }
    /// the whole way to an open BT2 position on a fresh token `k`: created at s0, busy at s0 + 1 (both rules arm), live window for
    /// s0 + 2 .. s0 + 3, a 2 SOL dump at s0 + 2 idx 10, our try for s0 + 2 filling at idx `at`. -> (token, window, tokens bought)
    fn open(&mut self, k: u8, s0: u64, at: u64) -> (Tk, u64, u64) {
        let mut tk = Tk::new(k);
        self.create(&tk, s0);
        self.busy(&mut tk, s0 + 1, 10, 6);
        self.clock(s0 + 2);
        let id = self.wid(&tk.mint);
        let sg = self.att(id, tk.mint, s0 + 2, 1);
        let dumper = tk.wal();
        let e = tk.sell(dumper, 2 * S); self.tx(s0 + 2, 10, e);
        let size = self.d().v.size;
        let tok = self.fill(&mut tk, s0 + 2, at, size, sg);
        (tk, id, tok)
    }
}
fn sold(c: Option<u64>, sigs: &[&str]) -> SellOut { SellOut { sold_at: c, sigs: sigs.iter().map(|s| (s.to_string(), true, 0)).collect(), last: None, attempts: sigs.len() as u32, last_qty: (0, true), first_send_us: None } }

/// THE FLAGS AND THE INTERLOCK: off by default; the kinds' flags; the value flags need a kind, the live-only flags the interlock;
/// ranges; known to the start-up flag check
#[test]
fn dip57_flags_and_interlock() {
    let c0 = cfg(&[]).unwrap().unwrap();
    assert_eq!(c0.bt, BtCfg::off());
    assert!(c0.json().get("bt").is_none() && !c0.bt.any());
    let c = cfg(&["--presend-live-bt1", "on"]).unwrap().unwrap().bt;
    assert_eq!((c.on, c.allow, c.v, c.night, c.preload.clone()), ([true, false], false, Vals { tps: 20, ..Vals::FIRST }, false, None), "the tries-per-second cap never above the global one (20 here)");
    let c = cfg(&["--presend-live-bt2", "on", "--presend-live-bt-preload", "/root/dip/bt_preload_r102.json", "--presend-live-bt-size-sol", "0.5", "--presend-live-bt-k", "10", "--presend-live-bt-exit-slots", "7"]).unwrap().unwrap().bt;
    assert_eq!((c.on, c.allow, c.v.size, c.v.k, c.v.exit_slots, c.preload.as_deref()), ([false, true], false, 500_000_000, 10, 7, Some("/root/dip/bt_preload_r102.json")));
    assert_eq!(Vals::FIRST, Vals { size: 350_000_000, k: 5, exit_slots: 6, max_windows: 3, max_positions: 1, tps: 25, max_fills: 100, fee_budget: 500_000_000, loss_cap: 500_000_000, minutes: 0 }, "SPEC 14: the first live step");
    let live = ["--presend-live-bt1", "on", "--presend-live-bt2", "on", "--presend-live-bt-live-allow", "on", "--presend-live-max-per-sec", "80"];
    let with = |e: &[&str]| { let mut v = live.to_vec(); v.extend_from_slice(e); cfg(&v) };
    let c = with(&["--presend-live-bt-max-windows", "2", "--presend-live-bt-max-positions", "3", "--presend-live-bt-max-per-sec", "40", "--presend-live-bt-max-fills", "50", "--presend-live-bt-fee-budget-sol", "0.2",
        "--presend-live-bt-loss-cap-sol", "0.3", "--presend-live-bt-minutes", "240", "--presend-live-bt-night", "on", "--presend-live-bt-cu-limit", "120000", "--presend-live-bt-cu-price-micro", "2000", "--presend-live-bt-tip-lamports", "200000",
        "--presend-live-bt-lanes", "helius-ps", "--presend-live-bt-sell-cu-price-micro", "400000"]).unwrap().unwrap().bt;
    assert_eq!((c.allow, c.v, c.night), (true, Vals { size: 350_000_000, k: 5, exit_slots: 6, max_windows: 2, max_positions: 3, tps: 40, max_fills: 50, fee_budget: 200_000_000, loss_cap: 300_000_000, minutes: 240 }, true));
    assert_eq!((c.cu_limit, c.cu_price, c.tip, c.lanes.clone(), c.sell_cu_price, c.gcap), (Some(120_000), Some(2_000), Some(200_000), Some(vec!["helius-ps".to_string()]), Some(400_000), 80));
    assert_eq!(with(&[]).unwrap().unwrap().bt.v.tps, 25);
    // refusals
    for bad in [vec!["--presend-live-bt1", "live"], vec!["--presend-live-bt1"], vec!["--presend-live-bt-preload", "/x"], vec!["--presend-live-bt-live-allow", "on"], vec!["--presend-live-bt-size-sol", "0.35"],
        vec!["--presend-live-bt1", "off", "--presend-live-bt-k", "5"], vec!["--presend-live-bt1", "on", "--presend-live-bt-max-fills", "10"], vec!["--presend-live-bt2", "on", "--presend-live-bt-night", "on"],
        vec!["--presend-live-bt1", "on", "--presend-live-bt-lanes", "helius-ps"], vec!["--presend-live-bt1", "on", "--presend-live-bt-k", "0"], vec!["--presend-live-bt1", "on", "--presend-live-bt-k", "21"],
        vec!["--presend-live-bt1", "on", "--presend-live-bt-exit-slots", "41"], vec!["--presend-live-bt1", "on", "--presend-live-bt-size-sol", "2.5"], vec!["--presend-live-bt1", "on", "--presend-live-bt-size-sol", "0.001"]] {
        assert!(cfg(&bad).is_err(), "{bad:?}");
    }
    assert!(cfg(&["--presend-live-bt1", "on", "--presend-live-bt-max-fills", "10"]).unwrap_err().to_string().contains("needs --presend-live-bt-live-allow on"));
    assert!(cfg(&["--presend-live-bt-k", "5"]).unwrap_err().to_string().contains("needs --presend-live-bt1 on or --presend-live-bt2 on"));
    for bad in [vec!["--presend-live-bt-max-windows", "0"], vec!["--presend-live-bt-max-per-sec", "81"], vec!["--presend-live-bt-fee-budget-sol", "6"], vec!["--presend-live-bt-cu-limit", "50000"], vec!["--presend-live-bt-night", "yes"],
        vec!["--presend-live-bt-size-sol", "1.5"]] { assert!(with(&bad).is_err(), "{bad:?}"); }
    assert!(with(&["--presend-live-bt-size-sol", "1.5"]).unwrap_err().to_string().contains("refused"), "above --max-sol (1 SOL in these tests)");
    // a lane that is not one of the run's routes / a tip under a lane's minimum: refused at the routes check
    let c = with(&["--presend-live-bt-lanes", "nope"]).unwrap().unwrap().bt;
    assert!(c.check_routes(&[("helius-ps".to_string(), Some(200_000))]).unwrap_err().to_string().contains("nope is not a lane"));
    let c = with(&["--presend-live-bt-tip-lamports", "100000"]).unwrap().unwrap().bt;
    assert!(c.check_routes(&[("helius-ps".to_string(), Some(200_000))]).unwrap_err().to_string().contains("below lane helius-ps's minimum tip"));
    assert!(c.check_routes(&[("helius-ps".to_string(), Some(100_000)), ("plain".to_string(), None)]).is_ok());
    // the start-up flag check knows every flag
    let known = src_flags("\"");
    for f in D57FLAGS { assert!(known.contains(f), "{f} unknown to check_flags"); }
    assert!(check_flags(&args(&["--presend-live-bt1", "on", "--presend-live-bt2", "on", "--presend-live-bt-preload", "/root/dip/x.json", "--presend-live-bt-live-allow", "on", "--presend-live-bt-night", "off", "--presend-live-mh1", "on",
        "--presend-live-wf1", "on"])).is_ok());
    assert!(check_flags(&args(&["--presend-live-bt", "on"])).is_err(), "the spec's draft name is not a flag of this build");
}

/// THE HOT KEYS (pure): the two modes, the values with their ranges, the cut, the night key; a bad value is an error of its key only
#[test]
fn dip57_hot_key_parse() {
    let p = |b: &[u8]| ctl_parse(b, S, 80);
    let c = p(br#"{"mh1": "live", "wf1": "log", "predl7": "live"}"#).unwrap();
    assert_eq!((c.mode, c.kv, c.cut, c.night, c.errs.len()), ([Kv::Absent; 2], [Kv::Absent; 10], Kv::Absent, Kv::Absent, 0), "the other kinds' keys are not BT's business");
    let c = p(br#"{"bt1": "log", "bt2": "live", "bt_size": 0.5, "bt_k": 10, "bt_exit_slots": 7, "bt_max_windows": 2, "bt_max_positions": 3, "bt_tps": 40, "bt_max_fills": 400, "bt_fee_budget": 1.0, "bt_loss_cap": 0.75,
        "bt_minutes": 240, "bt_cut": 0.02, "bt_night": "on"}"#).unwrap();
    assert_eq!(c.mode, [Kv::Val(M3::Log), Kv::Val(M3::Live)]);
    assert_eq!(c.kv, [Kv::Val(500_000_000), Kv::Val(10), Kv::Val(7), Kv::Val(2), Kv::Val(3), Kv::Val(40), Kv::Val(400), Kv::Val(1_000_000_000), Kv::Val(750_000_000), Kv::Val(240)]);
    assert_eq!((c.cut, c.night, c.errs.len()), (Kv::Val(0.02), Kv::Val(true), 0));
    assert_eq!((p(br#"{"bt_night": false}"#).unwrap().night, p(br#"{"bt_night": "off"}"#).unwrap().night, p(br#"{"bt1": null, "bt_cut": null}"#).unwrap().mode[0]), (Kv::Val(false), Kv::Val(false), Kv::Absent));
    // every bad value: its key Bad, an error, the others taken
    let c = p(br#"{"bt1": "on", "bt2": 1, "bt_size": 3.0, "bt_k": 0, "bt_exit_slots": 41, "bt_max_windows": 17, "bt_max_positions": 0, "bt_tps": 81, "bt_max_fills": 0, "bt_fee_budget": 6, "bt_loss_cap": "x", "bt_minutes": 20000,
        "bt_cut": 2, "bt_night": "yes", "bt_k2": 5}"#).unwrap();
    assert_eq!((c.mode, c.kv, c.cut, c.night, c.errs.len()), ([Kv::Bad; 2], [Kv::Bad; 10], Kv::Bad, Kv::Bad, 14));
    assert!(c.errs.iter().any(|e| e.0 == "bt1" && e.1.contains("off | log | live")) && c.errs.iter().any(|e| e.0 == "bt_size" && e.1.contains("0.01 .. 1")), "{:?}", c.errs);
    let c = p(br#"{"bt_k": 21, "bt_size": 0.4}"#).unwrap();
    assert_eq!((c.kv[1], c.kv[0], c.errs.len()), (Kv::Bad, Kv::Val(400_000_000), 1));
    assert!(p(b"[1]").is_err() && p(b"{").is_err());
    // the other readers of the same control file take BT's keys without an error
    assert!(psctl47::ctl47_parse(br#"{"bt1": "log", "bt2": "live", "bt_k": 5, "bt_night": "on"}"#).is_ok() && ps53_mh1::ctl_parse(br#"{"bt2": "live"}"#) == Ok(None) && ps56_wf1::ctl_parse(br#"{"bt2": "live"}"#) == Ok(None)
        && ps55_mh1::ctl_parse(br#"{"bt2": "live", "bt_size": 0.5}"#, S, 20).unwrap().errs.is_empty());
}

/// THE PRELOAD at the start: no path / no file / not a preload -> BT2 does not run, BT1 runs on the built-in numbers; a model whose
/// self-test does not reproduce or that is malformed -> BT2 off with its code, BT1 from the preload; an old model -> log only
#[test]
fn dip57_preload_cases() {
    let now = now_unix();
    let ok = toy("ok");
    let l = load_preload(Some(&ok), now);
    assert_eq!((l.no_model, l.model.is_some(), l.cut, l.bt1, l.json["ok"].as_bool(), l.json["trees"].as_u64(), l.json["selftest"]["rows"].as_u64(), l.json["bt1_from_preload"].as_bool()), (None, true, 0.01, b1::Bt1::V1, Some(true), Some(1), Some(20), Some(true)));
    assert!(l.lines[0].starts_with("BT PRELOAD OK | built test (0.0 h ago) | last slot 471531244 | fit days 2 (2026-11-18..2026-11-19), 1000 rows | 1 trees, 14 inputs, cut 0.01 | BT1 numbers from the preload") && l.lines.len() == 1, "{:?}", l.lines);
    // the real sample of the study: accepted, 120 trees
    let l = load_preload(Some(&format!("{}/testdata/bt/bt_preload_r102_sample.json", env!("CARGO_MANIFEST_DIR"))), 1_795_180_148 + 600);
    assert_eq!((l.no_model, l.json["trees"].as_u64(), l.json["selftest"]["rows"].as_u64(), l.json["fit_days"].as_array().map(|a| a.len())), (None, Some(120), Some(20), Some(10)));
    assert!(l.json["selftest"]["max_diff"].as_f64().unwrap() <= 1e-9 && l.lines[0].contains("BT PRELOAD OK"));
    // nothing usable: BT2 off, BT1 built-in
    let foreign = tmp("foreign");
    std::fs::write(&foreign, r#"{"wf1_list": 1, "on": []}"#).unwrap();
    for (path, code, what) in [(None, "bt2_no_model", "no --presend-live-bt-preload"), (Some("/nonexistent/bt.json"), "bt2_no_model", "/nonexistent/bt.json"), (Some(foreign.as_str()), "bt2_bad_preload", "not a BT preload")] {
        let l = load_preload(path, now);
        assert_eq!((l.no_model, l.model.is_none(), l.bt1, l.json["ok"].as_bool(), l.json["bt2"].as_str()), (Some(code), true, b1::Bt1::V1, Some(false), Some(code)), "{path:?}");
        assert!(l.lines[0].starts_with("BT PRELOAD REFUSED (") && l.lines[0].contains(what) && l.lines[0].contains("BT2 does NOT run") && l.lines[0].contains("BT1 runs on the built-in numbers"), "{}", l.lines[0]);
    }
    // the self-test does not reproduce (1e-6 off): the model is refused, BT1 keeps the preload's numbers
    let bad = preload_file("selftest", 60, &toy_model(), true);
    let l = load_preload(Some(&bad), now);
    assert_eq!((l.no_model, l.model.is_none(), l.json["bt2"].as_str(), l.json["bt1_from_preload"].as_bool()), (Some("bt2_selftest"), true, Some("bt2_selftest"), Some(true)));
    assert!(l.lines[0].contains("THE BT2 MODEL IS REFUSED (bt2_selftest: the self-test differs by 1.000e-6") && l.lines[0].contains("BT2 stays OFF in this run; BT1 is not affected"), "{}", l.lines[0]);
    // a malformed tree
    let mut j: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(&ok).unwrap()).unwrap();
    j["model"]["trees"][0]["l"][0] = 0.into();
    let mal = tmp("malformed");
    std::fs::write(&mal, j.to_string()).unwrap();
    assert_eq!(load_preload(Some(&mal), now).no_model, Some("bt2_bad_preload"));
    // older than 72 h: loaded (log), a loud line; live is refused on the probe (below)
    let old = preload_file("old", 73 * 3600, &toy_model(), false);
    let l = load_preload(Some(&old), now);
    assert!(l.no_model.is_none() && l.lines.len() == 2 && l.lines[1].contains("the model is 73.0 h old (> 72 h): BT2 runs in LOG only"), "{:?}", l.lines);

    // ON THE PROBE: a refused model -> BT2 OFF for the run, BT1 logs; "bt2": "log" / "live" cannot switch it on
    let mut c = Ctx::new(&leak(vec!["--presend-live-bt1".into(), "on".into(), "--presend-live-bt2".into(), "on".into(), "--presend-live-bt-preload".into(), bad.clone(), "--presend-live-bt-live-allow".into(), "on".into()]));
    assert_eq!((c.d().mode, c.d().no_model, c.core().p.on), ([M3::Log, M3::Off], Some("bt2_selftest"), [true, false]));
    assert!(c.lines.iter().any(|l| l.starts_with("DIP57 BT1 / BT2") && l.contains("BT1 LOG | BT2 OFF (bt2_selftest)")) && c.lines.iter().any(|l| l.contains("THE BT2 MODEL IS REFUSED")), "{:?}", c.lines);
    let st = c.ev("presend_live_bt_start");
    assert_eq!((st.len(), st[0]["mode"]["bt1"].as_str(), st[0]["mode"]["bt2"].as_str(), st[0]["loaded"]["bt2"].as_str()), (1, Some("log"), Some("off"), Some("bt2_selftest")));
    c.key(br#"{"bt2": "live"}"#);
    let m = c.ev("presend_live_ledger_mode");
    assert_eq!((c.d().mode[1], m.last().unwrap()["ok"].as_bool(), m.last().unwrap()["key"].as_str(), m.last().unwrap()["kept"].as_str()), (M3::Off, Some(false), Some("bt2"), Some("off")));
    assert!(m.last().unwrap()["err"].as_str().unwrap().contains("no usable model (bt2_selftest)"));
    // BT1 still arms on the built-in rule and can go live by itself
    c.key(br#"{"bt1": "live"}"#);
    assert_eq!(c.d().mode, [M3::Live, M3::Off]);
    // an old model: BT2 logs; live refused with the age; BT1 unaffected
    let mut c = Ctx::new(&leak(vec!["--presend-live-bt1".into(), "on".into(), "--presend-live-bt2".into(), "on".into(), "--presend-live-bt-preload".into(), old, "--presend-live-bt-live-allow".into(), "on".into()]));
    assert_eq!((c.d().mode, c.core().p.on), ([M3::Log, M3::Log], [true, true]));
    c.key(br#"{"bt1": "live", "bt2": "live"}"#);
    assert_eq!(c.d().mode, [M3::Live, M3::Log]);
    let m = c.ev("presend_live_ledger_mode");
    assert!(m.iter().any(|r| r["ok"] == false && r["key"] == "bt2" && r["err"].as_str().unwrap().contains("the model is 73.0 h old (> 72 h); log continues")), "{m:?}");
    assert!(c.lines.iter().any(|l| l.contains("\"bt2\": \"live\" is REFUSED: the model is 73.0 h old")));
}

/// THE PRELOAD FILE CHANGES DURING A RUN: a usable one replaces the model (and its cut) without a restart; one whose model is
/// refused changes nothing (the model in use stays); a run that started without a usable model gets BT2 when a good file appears
#[test]
fn dip57_preload_reload_during_the_run() {
    let f = toy("reload");
    let mut c = Ctx::new(&leak(vec!["--presend-live-bt1".into(), "on".into(), "--presend-live-bt2".into(), "on".into(), "--presend-live-bt-preload".into(), f.clone()]));
    assert_eq!((c.d().mode, c.core().p.cut, c.core().model.as_ref().map(|m| m.trees())), ([M3::Log, M3::Log], 0.01, Some(1)));
    // a file whose self-test does not reproduce: refused, the model in use stays
    let bad = preload_file("reload_bad", 60, &toy_model(), true);
    std::fs::copy(&bad, &f).unwrap();
    c.d().test_force_preload_check();
    c.p.bt_tick(); c.pump();
    let r = c.ev("presend_live_bt_preload");
    assert_eq!((r.len(), r[0]["ok"].as_bool(), r[0]["kept"].as_bool(), r[0]["loaded"]["bt2"].as_str(), c.d().no_model, c.core().model.is_some(), c.d().mode[1]), (1, Some(false), Some(true), Some("bt2_selftest"), None, true, M3::Log));
    assert!(c.lines.iter().any(|l| l.contains("BT PRELOAD CHANGED on disk and is NOT usable") && l.contains("the model in use stays")));
    // a good file with two trees and another cut: in use from the next tick
    let mut m2 = toy_model();
    let t0 = m2["trees"][0].clone();
    m2["trees"].as_array_mut().unwrap().push(t0);
    let good = preload_file("reload_good", 120, &m2, false);
    let mut j: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(&good).unwrap()).unwrap();
    j["cut"] = 0.03.into();
    std::fs::write(&f, j.to_string()).unwrap();
    c.d().test_force_preload_check();
    c.p.bt_tick(); c.pump();
    let r = c.ev("presend_live_bt_preload");
    assert_eq!((r.len(), r[1]["ok"].as_bool(), r[1]["loaded"]["trees"].as_u64(), c.core().model.as_ref().map(|m| m.trees()), c.core().p.cut, c.d().cut()), (2, Some(true), Some(2), Some(2), 0.03, 0.03));
    assert!(c.lines.iter().any(|l| l.contains("DIP57 BT PRELOAD RELOADED: BT PRELOAD OK")));
    // the cut key still wins over the preload's
    c.key(br#"{"bt_cut": 0.015}"#);
    assert_eq!((c.d().cut(), c.core().p.cut), (0.015, 0.015));
    // A RUN THAT STARTED WITHOUT A USABLE MODEL: BT2 off; a good file later: BT2 logs
    let f2 = tmp("reload_late");
    std::fs::copy(&bad, &f2).unwrap();
    let mut c = Ctx::new(&leak(vec!["--presend-live-bt1".into(), "on".into(), "--presend-live-bt2".into(), "on".into(), "--presend-live-bt-preload".into(), f2.clone()]));
    assert_eq!((c.d().mode, c.core().p.on, c.d().no_model), ([M3::Log, M3::Off], [true, false], Some("bt2_selftest")));
    std::fs::copy(&good, &f2).unwrap();
    c.d().test_force_preload_check();
    c.p.bt_tick(); c.pump();
    assert_eq!((c.d().mode, c.core().p.on, c.d().no_model, c.core().model.is_some()), ([M3::Log, M3::Log], [true, true], None, true));
}

/// THE REAL THREAD: the bt thread polls its queue, judges the close when the clock message comes, sends the plan to the main loop,
/// takes the main loop's note, writes the window and paper records through the probe's writer, answers the stop with its totals
#[test]
fn dip57_bt_thread_round_trip() {
    let c0 = cfg(&log_flags("thread", &[])).unwrap().unwrap();
    let (otx, orx) = crossbeam_channel::unbounded::<Out>();
    let mut b = Bt::open(&c0.bt, &otx, true);
    assert!(b.inline.is_none(), "a thread, not the inline worker");
    let mut tk = Tk::new(1);
    b.test_send(Msg::Clock { slot: 1000, t_ns: 0, wait_ms: 0.0 });
    b.test_send(Msg::Create { mint: tk.mint, slot: 1000, creator: None });
    let mut idx = 10u32;
    let mut feed = |b: &mut Bt, slot: u64, e: TradeEvent| { idx += 1; b.test_send(Msg::Trade(b1::Tr { slot, idx, k: 0, mint: e.mint, user: e.user, buy: e.buy, sol: e.sol, tok: e.tok, vsol: e.vsol, vtok: e.vtok, bt: 1_795_000_000, fr: 0.0125, t_ns: 0, own: false })); };
    let first = tk.wal();
    for i in 0..6 { let u = if i == 0 { first } else { tk.wal() }; let e = tk.buy(u, S); feed(&mut b, 1001, e); }
    let e = tk.sell(first, S); feed(&mut b, 1001, e);
    let t0 = Instant::now();
    b.test_send(Msg::Clock { slot: 1002, t_ns: 0, wait_ms: 12.5 });
    let b1::Up::Plan(p) = b.test_up(Duration::from_secs(5)).expect("the plan") else { panic!("not a plan") };
    assert!(t0.elapsed() < Duration::from_millis(500), "the plan within a few ms of the clock: {:?}", t0.elapsed());
    assert_eq!((p.mint, p.s, p.lo, p.hi, p.ref_vsol, p.arm, p.score, p.n), (tk.mint, 1001, 1002, 1003, 35 * S, [true, true], Some(0.02), 1002));
    b.test_send(Msg::Note(Box::new((tk.mint, 1001, b1::Note { armed_other: None, other_pos: false, launch: None, bl: None, live_skip: None, w: Some(77), mode: ["log", "live"] }))));
    let d = tk.wal(); let e = tk.sell(d, 2 * S); feed(&mut b, 1002, e);
    b.test_send(Msg::Clock { slot: 1003, t_ns: 0, wait_ms: 0.0 });
    b.test_send(Msg::Clock { slot: 1010, t_ns: 0, wait_ms: 0.0 });
    // the paper record of a window the main loop armed comes back to it too
    let mut paper_up = false;
    for _ in 0..4 { match b.test_up(Duration::from_secs(5)) { Some(b1::Up::Paper { s: 1001, w: 77, .. }) => { paper_up = true; break; } Some(_) => {} None => break } }
    assert!(paper_up, "the paper record of live window 77 for the main loop");
    let (atx, arx) = crossbeam_channel::bounded(1);
    b.test_send(Msg::Stop(atx));
    let tot = arx.recv_timeout(Duration::from_secs(5)).expect("the thread's totals");
    assert_eq!((tot["either"]["windows"].as_u64(), tot["either"]["dumps"].as_u64(), tot["either"]["rows"][1]["fills_035"].as_u64(), tot["trades"].as_u64(), tot["win_recs"].as_u64(), tot["paper_recs"].as_u64()), (Some(1), Some(1), Some(1), Some(8), Some(2), Some(1)));
    let recs: Vec<serde_json::Value> = orx.try_iter().filter_map(|o| o.rec()).collect();
    let w = recs.iter().find(|r| r["ev"] == "presend_live_bt_win" && r["slot"] == 1001).expect("the window record");
    assert_eq!((w["end"].as_str(), w["w"].as_u64(), w["mode"]["bt2"].as_str(), w["ref_wait_ms"].as_f64(), w["noted"].as_bool()), (Some("dump"), Some(77), Some("live"), Some(12.5), Some(true)));
    assert!(recs.iter().any(|r| r["ev"] == "presend_live_bt_paper" && r["slot"] == 1001 && r["w"] == 77) && recs.iter().all(|r| r["t"].as_u64().is_some()));
    let s = b.test_snap();
    assert!(s.cnt.armed_states >= 1 && s.tokens == 1, "the status snapshot follows the thread");
    assert_eq!(b.dropped, 0);
}

/// THE MODES ON THE PROBE: log at the start; without the interlock "live" is refused with a record and a line; with it a "live" in
/// the control file at the start is HELD at log and going live needs a key change during the run; a bad value is refused and the old
/// one stays; a kind without its flag cannot be switched on; the value keys reach the bt thread; the filter state and the key line
#[test]
fn dip57_modes_and_interlock_on_the_probe() {
    // nothing without the flags
    let mut c = Ctx::new(&[]);
    assert!(c.p.bt.is_none() && !c.p.fs_map().contains_key("bt") && c.ev("presend_live_bt_start").is_empty() && !c.lines.iter().any(|l| l.contains("BT1") || l.contains("BT2")) && c.p.bt_status().is_empty());
    assert!(!c.p.status().contains("BT"));
    // LOG, no interlock
    let mut c = Ctx::new(&log_flags("modes", &[]));
    assert_eq!((c.d().mode, c.d().cfg.allow, c.core().p), ([M3::Log, M3::Log], false, b1::P { on: [true, true], cut: 0.01, k: 5, size: 350_000_000, exit_slots: 6, max_windows: 3, fail_fee: 5_110 }));
    let fs = c.p.fs_map();
    assert_eq!((fs["bt"]["bt1"].as_str(), fs["bt"]["bt2"].as_str(), fs["bt"]["cut"].as_f64(), fs["bt"].get("live").is_none()), (Some("log"), Some("log"), Some(0.01), true));
    assert!(c.lines.iter().any(|l| l.starts_with("DIP57 BT1 / BT2") && l.contains("BT1 LOG | BT2 LOG (cut 0.01)") && l.contains("(live refused: no --presend-live-bt-live-allow on)")));
    assert!(!c.lines.iter().any(|l| l.contains("BT LIVE is ALLOWED")));
    c.key(br#"{"bt2": "live"}"#);
    let m = c.ev("presend_live_ledger_mode");
    assert_eq!((c.d().mode, m.len(), m[0]["ok"].as_bool(), m[0]["key"].as_str(), m[0]["kept"].as_str()), ([M3::Log, M3::Log], 1, Some(false), Some("bt2"), Some("log")));
    assert!(m[0]["err"].as_str().unwrap().contains("REFUSED: live needs --presend-live-bt-live-allow on") && c.lines.iter().any(|l| l.contains("\"bt2\": \"live\" is REFUSED: live needs --presend-live-bt-live-allow on at the start: stays log")));
    assert!(!c.d().sh.live[1].load(Ordering::SeqCst));
    // off and back; the worker follows
    c.key(br#"{"bt1": "off"}"#);
    assert_eq!((c.d().mode, c.core().p.on, c.p.fs_map()["bt"]["bt1"].as_str().map(String::from)), ([M3::Off, M3::Log], [false, true], Some("off".into())));
    c.key(b"{}");
    assert_eq!((c.d().mode, c.core().p.on), ([M3::Log, M3::Log], [true, true]), "absent = log");
    // the value keys: the paper's ones reach the thread; a bad one is refused and the old one stays; a live-only one says it has no effect
    c.key(br#"{"bt_size": 0.5, "bt_k": 10, "bt_exit_slots": 7, "bt_cut": 0.03, "bt_max_fills": 7}"#);
    assert_eq!((c.d().v.size, c.d().v.k, c.d().v.exit_slots, c.d().cut(), c.d().v.max_fills), (500_000_000, 10, 7, 0.03, 7));
    assert_eq!(c.core().p, b1::P { on: [true, true], cut: 0.03, k: 10, size: 500_000_000, exit_slots: 7, max_windows: 3, fail_fee: 5_110 });
    assert!(c.lines.iter().any(|l| l.contains("bt_max_fills 100 -> 7") && l.contains("no effect without --presend-live-bt-live-allow on")) && c.lines.iter().any(|l| l.contains("bt_cut 0.01 -> 0.03 (the key")));
    c.key(br#"{"bt_size": 0.5, "bt_k": 99, "bt_exit_slots": 7, "bt_cut": 5, "bt_max_fills": 7}"#);
    assert_eq!((c.d().v.k, c.d().cut(), c.core().p.k), (10, 0.03, 10), "refused: the old values stay");
    assert!(c.lines.iter().any(|l| l.contains("\"bt_k\" REFUSED") && l.contains("the old value stays")) && c.lines.iter().any(|l| l.contains("\"bt_cut\" REFUSED")));
    c.key(b"{}");
    assert_eq!((c.d().v, c.d().cut(), c.core().p.size), (Vals { tps: 20, ..Vals::FIRST }, 0.01, 350_000_000), "absent = the start values, the preload's cut");
    c.key(b"[");
    assert!(c.lines.iter().any(|l| l.contains("dip57: the control file REFUSED")));

    // only BT2's flag: "bt1" cannot be switched on
    let mut c = Ctx::new(&leak(vec!["--presend-live-bt2".into(), "on".into(), "--presend-live-bt-preload".into(), toy("only2")]));
    assert_eq!(c.d().mode, [M3::Off, M3::Log]);
    c.key(br#"{"bt1": "log"}"#);
    assert_eq!(c.d().mode, [M3::Off, M3::Log]);
    assert!(c.lines.iter().any(|l| l.contains("\"bt1\": \"log\" REFUSED (--presend-live-bt1 on was not given at the start): stays off")));

    // THE INTERLOCK ON. A control file that says live at the start: held at LOG
    let f = tmp("ctl_live");
    std::fs::write(&f, r#"{"bt1": "live", "bt2": "live", "bt_k": 4}"#).unwrap();
    let mut c = Ctx::new(&live_flags("held", &["--presend-live-wh-loss", "2:0.05", "--presend-live-ledger-control", &f]));
    assert_eq!((c.d().mode, c.d().latch, c.d().v.k), ([M3::Log, M3::Log], [Some("start"), Some("start")], 4));
    assert!(!c.d().sh.live[0].load(Ordering::SeqCst) && !c.d().sh.live[1].load(Ordering::SeqCst));
    assert!(c.lines.iter().any(|l| l.starts_with("DIP57 BT LIVE is ALLOWED") && l.contains("STARTS AT LOG") && l.contains("pause window: respected (bt_night off)")));
    assert_eq!(c.lines.iter().filter(|l| l.contains("is HELD: it was in the control file when the run started: stays log (write \"log\", then \"live\" again to go live)")).count(), 2, "{:?}", c.lines);
    let held = c.ev("presend_live_ledger_mode").iter().filter(|r| r["ok"] == false && r["err"].as_str().is_some_and(|e| e.starts_with("live HELD"))).count();
    assert_eq!(held, 2);
    // the same content read again during the run: still held (the latch); log, then live: LIVE
    c.key(br#"{"bt1": "live", "bt2": "live", "bt_k": 4}"#);
    assert_eq!(c.d().mode, [M3::Log, M3::Log]);
    c.key(br#"{"bt1": "log", "bt2": "log", "bt_k": 4}"#);
    assert_eq!(c.d().latch, [None, None]);
    c.key(br#"{"bt2": "live", "bt_k": 4}"#);
    assert_eq!((c.d().mode, c.d().sh.live[0].load(Ordering::SeqCst), c.d().sh.live[1].load(Ordering::SeqCst)), ([M3::Log, M3::Live], false, true));
    assert!(c.lines.iter().any(|l| l.contains("dip57: bt2 log -> live (test) | LIVE: real BT2 tries are sent now")));
    let fs = c.p.fs_map();
    assert_eq!((fs["bt"]["bt2"].as_str(), fs["bt"]["live"]["bt_max_fills"].as_u64(), fs["bt"]["night"].as_bool()), (Some("live"), Some(100), Some(false)));
    // the night key and a live-only value
    c.key(br#"{"bt2": "live", "bt_night": "on", "bt_max_positions": 3, "bt_tps": 12}"#);
    assert_eq!((c.d().night, c.d().v.max_positions, c.d().sh.max_pos.load(Ordering::Relaxed), c.d().v.tps, c.d().v.k), (true, 3, 3, 12, 5));
    assert!(c.lines.iter().any(|l| l.contains("bt_night off -> on") && l.contains("does NOT respect the run's pause window")));
    // back to log: nothing live any more
    c.key(br#"{"bt2": "log"}"#);
    assert_eq!((c.d().mode, c.d().sh.live[1].load(Ordering::SeqCst), c.d().night), ([M3::Log, M3::Log], false, false));
    assert!(c.lines.iter().any(|l| l.contains("bt2 live -> log (test) | nothing more is sent for BT2")));
    let st = c.p.status();
    assert!(st.contains(" | BT1 LOG: paper windows 0") && st.contains(" | BT2 LOG: paper windows 0") && st.contains("BT2 LIVE: plans 0 armed 0") && st.contains("BT LIVE now: windows 0/3 positions 0/1"), "{st}");
}

/// THE ENGINE'S OWN PATH EQUALS THE RULE: every golden token fed through on_arrival / on_exec (one executed tx per (slot, tx index),
/// the block time as the receive time) gives the same window and paper records as the rule fed directly (src/bt.rs, itself equal to
/// the study's vectors), with the study's model loaded from a preload file
#[test]
fn dip57_engine_path_equals_the_rule_on_golden() {
    let dir = format!("{}/testdata/bt/golden", env!("CARGO_MANIFEST_DIR"));
    let load = |p: &str| -> serde_json::Value { serde_json::from_str(&std::fs::read_to_string(p).unwrap()).unwrap() };
    let gm = load(&format!("{dir}/model.json"));
    let model = serde_json::json!({"base": gm["base"], "trees": gm["trees"]});
    let pre = preload_file("golden", 600, &model, false);
    let wallet = |name: &str| -> Pk { let n: u32 = name[1..].parse().unwrap(); let mut k = [0u8; 32]; k[..4].copy_from_slice(&n.to_le_bytes()); k[31] = 0xAA; k };
    let strip = |mut r: serde_json::Value| -> serde_json::Value { for k in ["t", "mode", "armed_other", "other_pos", "launch", "bl", "noted", "live_skip", "w", "late", "ref_wait_ms", "other_fill"] { r.as_object_mut().unwrap().remove(k); } r };
    let ix = load(&format!("{dir}/index.json"));
    let (mut nw, mut np, mut nn) = (0, 0, 0);
    for f in ix["files"].as_array().unwrap() {
        let j = load(&format!("{dir}/{}", f["file"].as_str().unwrap()));
        let mint = { let mut m = [0x42u8; 32]; m[0] = 0x57; m };
        let cs = j["create_slot"].as_u64().unwrap();
        let ev = j["events"].as_array().unwrap();
        let tr = |e: &serde_json::Value| TradeEvent { mint, sol: e["sol"].as_u64().unwrap(), tok: e["tok"].as_u64().unwrap(), buy: e["is_buy"].as_bool().unwrap(), user: wallet(e["user"].as_str().unwrap()), vsol: e["vsol"].as_u64().unwrap(),
            vtok: e["vtok"].as_u64().unwrap(), fbps: 95, cbps: 30 };
        // the rule, directly
        let mut core = b1::Core::new(b1::P::V1, b1::Bt1::V1, Some(b1::Model::from_parts(&gm["features"], &model).unwrap()));
        // dip60: the engine's create names the creator (the records' hold.dev); the rule fed directly gets it too
        core.create_by(mint, cs, Some(CREATOR));
        let mut clock = cs;
        for e in ev {
            let slot = e["slot"].as_u64().unwrap();
            if slot > clock { for n in clock + 1..=slot { core.clock(n, 0, 0.0); } clock = slot; }
            let t = tr(e);
            core.trade(&b1::Tr { slot, idx: e["idx"].as_u64().unwrap() as u32, k: e["k"].as_u64().unwrap() as u16, mint, user: t.user, buy: t.buy, sol: t.sol, tok: t.tok, vsol: t.vsol, vtok: t.vtok, bt: e["bt"].as_u64().unwrap(), fr: b1::FEE, t_ns: 0, own: false });
        }
        let end = ev.last().unwrap()["slot"].as_u64().unwrap();
        core.clock(end + 40, 0, 0.0);
        core.finish();
        let want: Vec<serde_json::Value> = core.take().into_iter().map(&strip).collect();
        // the engine: a clock tx per slot (another token), the token's txs grouped by (slot, tx index)
        let mut c = Ctx::new(&leak(vec!["--presend-live-bt1".into(), "on".into(), "--presend-live-bt2".into(), "on".into(), "--presend-live-bt-preload".into(), pre.clone()]));
        c.launch = false;
        c.t0 = 0;
        let s0 = c.sig();
        let x = arbx::feeds::ExecInfo { index: 0, fee: 5_000, ok: true, trades: vec![], creates: vec![CreateEvent { mint, bonding_curve: [0x99; 32], user: CREATOR, creator: CREATOR }], mayhem: false };
        let a = arbx::feeds::Arrival { feed: 0, slot: cs, t_rx: ev[0]["bt"].as_u64().unwrap() * 1_000_000_000, t_decoded: 0, executed: Some(true), tx: arbx::tx::Tx { sig: s0, keys: vec![CREATOR], ..Default::default() }, poh: None,
            raw: arbx::feeds::RawTx::None, exec: Some(Arc::new(x.clone())) };
        c.p.on_arrival(&a, cs); c.p.on_exec(&a, &x, cs, |_: &Pk| None, &|_| false, None);
        let mut i = 0;
        while i < ev.len() {
            let (slot, idx) = (ev[i]["slot"].as_u64().unwrap(), ev[i]["idx"].as_u64().unwrap());
            let mut trades = Vec::new();
            while i < ev.len() && ev[i]["slot"].as_u64().unwrap() == slot && ev[i]["idx"].as_u64().unwrap() == idx { assert_eq!(ev[i]["k"].as_u64().unwrap() as usize, trades.len(), "event order inside the tx"); trades.push(tr(&ev[i])); i += 1; }
            let sg = c.sig();
            let x = arbx::feeds::ExecInfo { index: idx, fee: 5_000, ok: true, trades, creates: vec![], mayhem: false };
            let a = arbx::feeds::Arrival { feed: 0, slot, t_rx: ev[i - 1]["bt"].as_u64().unwrap() * 1_000_000_000 + idx, t_decoded: 0, executed: Some(true), tx: arbx::tx::Tx { sig: sg, keys: vec![[0x31; 32]], ..Default::default() }, poh: None,
                raw: arbx::feeds::RawTx::None, exec: Some(Arc::new(x.clone())) };
            c.p.on_arrival(&a, slot); c.p.on_exec(&a, &x, slot, |_: &Pk| None, &|_| false, None);
        }
        let sg = c.sig();
        let a = arbx::feeds::Arrival { feed: 0, slot: end + 40, t_rx: 1_800_000_000_000_000_000, t_decoded: 0, executed: Some(true), tx: arbx::tx::Tx { sig: sg, keys: vec![[0x31; 32]], ..Default::default() }, poh: None,
            raw: arbx::feeds::RawTx::None, exec: None };
        c.p.on_arrival(&a, end + 40);
        let fin = c.p.bt_finish().expect("bt on");
        c.pump();
        let got: Vec<serde_json::Value> = c.recs.iter().filter(|r| r["ev"] == "presend_live_bt_win" || r["ev"] == "presend_live_bt_paper").cloned().map(&strip).collect();
        if got.len() != want.len() { eprintln!("lens got {} want {}", got.len(), want.len()); for i in 0..got.len().max(want.len()) { if got.get(i) != want.get(i) { eprintln!("first difference at {i}:\n want {:?}\n got  {:?}", want.get(i), got.get(i)); break; } } }
        assert_eq!(got.len(), want.len(), "{}", f["file"]);
        for (g, w) in got.iter().zip(&want) { assert_eq!(g, w, "{}", f["file"]); }
        // every armed state got the main loop's half of its record (no launch accounts here: the refusal is on the record). Only a state
        // whose two armed slots were over before the executed feed moved on (this test's clock ticks only where the token trades) was
        // written at once, before the main loop's answer
        let wins = c.ev("presend_live_bt_win");
        assert!(wins.iter().all(|r| (r["noted"] == true && r["launch"] == "no_launch_accounts" && r["mode"]["bt2"] == "log" && r["live_skip"].is_null() && r["w"].is_null()) || (r["noted"] == false && r["end"] == "expired")), "{}", f["file"]);
        nn += wins.iter().filter(|r| r["noted"] == true).count();
        assert_eq!((fin["totals"]["win_recs"].as_u64().unwrap() as usize, fin["totals"]["paper_recs"].as_u64().unwrap() as usize, fin["dropped"].as_u64()), (wins.len(), got.len() - wins.len(), Some(0)));
        nw += wins.len(); np += got.len() - wins.len();
        assert!(c.p.armed.is_empty() && c.p.sh.wins.lock().unwrap().is_empty() && c.ev("presend_attempt").is_empty(), "log: nothing armed, nothing sent");
    }
    eprintln!("dip57 engine path = the rule on 24 golden tokens: {nw} window records ({nn} with the main loop's half), {np} paper records identical");
    assert!(nw >= 158 && np >= 35 && nn * 10 >= nw * 8);
}

/// LOG MODE ON THE PROBE: the window and paper records with the main loop's half (another kind's window / position on the token,
/// the launch refusal, a real fill of another kind near the dump), the status line, the hourly record and run_end; it keeps
/// recording through the run's pause window; a full queue drops and counts, never waits
#[test]
fn dip57_log_records_on_the_probe() {
    let mut c = Ctx::new(&log_flags("log", &[]));
    let mut tk = Tk::new(1);
    c.create(&tk, 1000);
    assert_eq!(c.d().tokens(), 1);
    // a trade of a token never seen created is not fed; a followed one is
    c.clock(1001);
    assert_eq!(c.d().fed, 0);
    // the pause window ON (manual pause): log mode keeps recording
    c.p.ctl47_apply(&psctl47::ctl47_parse(br#"{"pause_now": "on"}"#).unwrap(), "test");
    c.busy(&mut tk, 1001, 10, 6);
    assert_eq!((c.d().fed, c.core().state(&tk.mint).map(|s| (s.bt1, s.score, s.x[8], s.x[0]))), (7, Some((true, Some(0.02), 6.0, 6.0))));
    // another kind (T2) holds a window on the token when the state arms
    c.p.armed.insert(tk.mint, 4242);
    c.clock(1002);
    assert_eq!((c.core().windows_open(), c.core().cnt.armed_states, c.p.sh.wins.lock().unwrap().len(), c.ev("presend_live_bt_arm").len()), (1, 1, 0, 0), "log: a paper window, no sender window");
    // slot 1002: a 2 SOL dump (35 -> 33 SOL: under 0.96 x 35 = 33.6), a buy back; a real T2 fill on the token is told to the thread
    let (d1, b1_) = (tk.wal(), tk.wal());
    let e = tk.sell(d1, 2 * S); c.tx(1002, 20, e);
    let e = tk.buy(b1_, S / 4); c.tx(1002, 25, e);
    let b2_ = tk.wal();
    let e = tk.buy(b2_, S / 4); c.tx(1002, 26, e);
    c.p.bt_our_fill(&tk.mint, 1004, 4242);
    c.p.armed.remove(&tk.mint);
    c.clock(1003);
    let wr = c.ev("presend_live_bt_win");
    assert_eq!(wr.len(), 1);
    let r = &wr[0];
    assert_eq!((r["kind"].as_str(), r["slot"].as_u64(), r["arm"]["bt1"].as_bool(), r["arm"]["bt2"].as_bool(), r["score"].as_f64(), r["end"].as_str(), r["armed_slots"].as_u64(), r["tries"].as_u64(), r["try_fee"].as_u64()),
        (Some("bt2"), Some(1001), Some(true), Some(true), Some(0.02), Some("dump"), Some(1), Some(5), Some(5_110)));
    assert_eq!((r["mode"]["bt1"].as_str(), r["mode"]["bt2"].as_str(), r["armed_other"].as_str(), r["other_pos"].as_bool(), r["launch"].as_str(), r["live_skip"].is_null(), r["w"].is_null(), r["paper_pos"].as_bool(), r["noted"].as_bool()),
        (Some("log"), Some("log"), Some("t2"), Some(false), None, true, true, Some(false), Some(true)), "{r}");
    assert_eq!((r["ref_vsol"].as_u64(), r["lim_vsol"].as_u64(), r["spend"].as_u64(), r["first_slot"].as_u64(), r["last_slot"].as_u64(), r["x"].as_array().map(|a| a.len())), (Some(35 * S), Some(33_600_000_000), Some(350_000_000), Some(1002), Some(1003), Some(14)));
    assert_eq!(r["min_out"].as_u64(), Some(pl::limit_min_out(35 * S, r["ref_vtok"].as_u64().unwrap(), 350_000_000, 0.0125, b1::DROP_PRICE).unwrap().0));
    // the paper record when its exit slot is on the tape (dump slot + 1 + 6 = 1009)
    for s in 1004..=1009 { c.clock(s); }
    let pr = c.ev("presend_live_bt_paper");
    assert_eq!(pr.len(), 1);
    let p = &pr[0];
    assert_eq!((p["kind"].as_str(), p["slot"].as_u64(), p["gap"].as_u64(), p["dump"]["slot"].as_u64(), p["dump"]["idx"].as_u64(), p["dump"]["vsol"].as_u64(), p["dump"]["user"].as_str(), p["armed_other"].as_str(), p["opens_pos"].as_bool()),
        (Some("bt2"), Some(1001), Some(1), Some(1002), Some(20), Some(33 * S), Some(b58(&d1).as_str()), Some("t2"), Some(true)));
    assert_eq!((p["other_fill"]["kind"].as_str(), p["other_fill"]["slot"].as_u64(), p["cells"].as_object().map(|o| o.len())), (Some("t2"), Some(1004), Some(8)));
    let c20 = &p["cells"]["20|0.35"];
    assert_eq!((c20["fill"].as_bool(), c20["fill_slot"].as_u64(), c20["exit_slot"].as_u64(), c20["vsol"].as_f64()), (Some(true), Some(1002), Some(1008), Some(33.5)), "landed behind the buys back (idx 25, 26 <= 20 + 20)");
    assert!(c20["pnl"].as_f64().is_some() && c20["pnl_stress"].as_f64().is_some());
    // the state of slot 1002 (8 buys in 3 slots: BT1 only) was written with the paper position open
    let w2 = c.ev("presend_live_bt_win").into_iter().find(|r| r["slot"] == 1002).expect("the next state's window");
    assert_eq!((w2["kind"].as_str(), w2["arm"]["bt2"].as_bool(), w2["paper_pos"].as_bool(), w2["paper_pos_k"]["bt1"].as_bool(), w2["end"].as_str(), w2["armed_other"].is_null()), (Some("bt1"), Some(false), Some(true), Some(true), Some("expired"), true));
    // NOTHING of it in the T2 counts, the filters' history or the pause's skipped arms; nothing armed, nothing sent
    assert_eq!((c.p.st.triggers, c.p.st.fills, c.p.st.skips.get("pause_window"), c.p.f47.pause_skips, c.p.armed.len(), c.ev("presend_attempt").len()), (0, 0, None, 0, 0, 0));
    assert!(c.ev("presend_live_arm").is_empty() && c.ev("presend_live_disarm").is_empty());
    // the status line: per kind and both together
    let st = c.p.status();
    assert!(st.contains(" | BT1 LOG: paper windows 1 (armed slots 1, tries 5 = 0.0000 SOL) dumps 1 | +20 0.35 SOL: 1 fills") && st.contains(" | BT2 LOG: paper windows 1 (armed slots 1, tries 5")
        && st.contains(" | BT either rule: windows 1 dumps 1 fills 1 net") && st.contains("on a token another kind had: windows 1 fills 1") && st.contains("armed at once max 1 (over 3: 0 slots)") && !st.contains("BT LIVE"), "{st}");
    // run_end: the totals per sequence
    let fin = c.p.bt_finish().unwrap();
    c.pump();
    let t = &fin["totals"];
    assert_eq!((fin["kind"].as_str(), fin["mode"]["bt1"].as_str(), fin["live"].is_null(), fin["fed"].as_u64(), fin["dropped"].as_u64(), fin["plans_noted"].as_u64()), (Some("bt"), Some("log"), true, Some(10), Some(0), Some(2)));
    assert_eq!((t["bt1"]["windows"].as_u64(), t["bt1"]["blocked_pos"].as_u64(), t["bt2"]["windows"].as_u64(), t["bt2"]["blocked_pos"].as_u64(), t["either"]["windows"].as_u64(), t["either"]["tries"].as_u64(), t["either"]["dumps"].as_u64()),
        (Some(1), Some(1), Some(1), Some(0), Some(1), Some(5), Some(1)));
    assert_eq!((t["either"]["rows"][1]["fills_035"].as_u64(), t["either"]["ends"]["dump"].as_u64(), t["either"]["gap"]["first"].as_u64(), t["either"]["other"].as_u64(), t["either"]["other_fills"].as_u64(), t["at_once"]["max"].as_u64()),
        (Some(1), Some(1), Some(1), Some(1), Some(1), Some(1)));
    let net = t["either"]["rows"][1]["net_035"].as_f64().unwrap();
    assert!((net - (t["either"]["rows"][1]["sum_035"].as_f64().unwrap() - 0.0036 - 5.0 * 5110.0 / 1e9)).abs() < 2e-6, "net = the cell less 0.0036 a fill less 5,110 lamports a try");
    assert!(c.ev("presend_live_bt_hour").len() <= 1);

    // THE QUEUE: full -> dropped and counted, the main loop never waits
    let mut c = Ctx::new(&log_flags("queue", &[]));
    let _rx = c.d().test_stuck_queue(4);
    let mut tk = Tk::new(2);
    c.create(&tk, 1000);
    c.busy(&mut tk, 1001, 10, 6);
    let (fed, dropped) = (c.d().fed, c.d().dropped);
    assert!(dropped >= 5 && fed == 7, "fed {fed} dropped {dropped}");
}

/// A LIVE WINDOW: armed by the thread's plan when a live rule armed the state (the sender's window: armed slots, the reference, the
/// size, the limit, the slot deadline); moved on in place by the token's next armed state; cut by a trade in an armed slot; silent
/// outside its armed slots; over one slot after its last armed slot; the stale-reference guard; a late trade silences it; the blocks
#[test]
fn dip57_live_window_arm_move_on_and_ends() {
    let mut c = Ctx::new(&live_flags("win", &[]));
    let mut tk = Tk::new(1);
    c.create(&tk, 1000);
    // BT2 live, BT1 log
    c.key(br#"{"bt2": "live"}"#);
    c.busy(&mut tk, 1001, 10, 6);
    assert!(c.p.armed.is_empty(), "nothing before the slot is complete on the executed feed");
    c.clock(1002);
    let id = c.wid(&tk.mint);
    let sw = c.swin(id).unwrap();
    let b = sw.bt.clone().unwrap();
    let rf = (35 * S, tk.t);
    assert_eq!((b.kind, b.s, b.lo, b.hi, b.rf, b.size, b.prio.0, sw.en_slot, sw.spend, sw.vsol, sw.vtok, sw.pos), (1, 1001, 1002, 1003, rf, 350_000_000, true, 1004, 350_000_000, rf.0, rf.1, (1001, 16, 0)));
    assert_eq!((sw.rearm, sw.fpg.is_none(), sw.fab, sw.bd.is_none(), sw.pd7.is_none(), sw.mh1.is_none(), sw.p46), (false, true, None, true, true, true, None));
    assert_eq!(sw.pace.iv, arbx::feeds::entries::SLOT_US.load(Ordering::Relaxed) * 1_000 / 5, "5 tries per slot");
    assert_eq!(c.d().sh.exec_slot.load(Ordering::Relaxed), 1002);
    let a = c.ev("presend_live_bt_arm");
    assert_eq!((a.len(), a[0]["kind"].as_str(), a[0]["w"].as_u64(), a[0]["state"].as_u64(), a[0]["armed"][0].as_u64(), a[0]["armed"][1].as_u64(), a[0]["arm"]["bt1"].as_bool(), a[0]["size"].as_u64(), a[0]["k"].as_u64(), a[0]["exit_slots"].as_u64()),
        (1, Some("bt2"), Some(id), Some(1001), Some(1002), Some(1003), Some(true), Some(350_000_000), Some(5), Some(6)));
    assert!(c.p.bt_w(id) && c.p.bt_kind(id) == Some("bt2") && c.p.bt_exit(id) == Some((6, 0)) && c.p.bt_wall(id) == Some(5_400) && c.p.w_spend(id) == 350_000_000);
    // THE SENDER'S DECISION: in an armed slot with the executed feed there: the limit of the reference, the size; outside / before: not sent
    let want = pl::limit_min_out(rf.0, rf.1, 350_000_000, 0.0125, b1::DROP_PRICE).unwrap();
    assert_eq!(att_plan(&b, 1002, 0), Ok((350_000_000, want.0, want.1, want.2)));
    assert_eq!((want.2, sw.fr, b.fr), (33_600_000_000, 0.0125, 0.0125), "curve <= 0.96 x the close");
    assert_eq!((att_plan(&b, 1001, 0), att_plan(&b, 1004, 0)), (Err("window_over"), Err("window_over")));
    // THE STALE-REFERENCE GUARD: our slot clock is in 1003, the executed feed still in 1002: no try for 1003
    c.shred(1003);
    assert_eq!((c.p.sh.cur_slot(), c.d().sh.exec_slot.load(Ordering::Relaxed), att_plan(&b, 1003, 0)), (1003, 1002, Err("bt_ref_wait")));
    // the caps and the mode in the decision
    c.d().sh.open_pos.store(1, Ordering::Relaxed);
    assert_eq!(att_plan(&b, 1002, 0), Err("bt_cap_positions"));
    c.d().sh.open_pos.store(0, Ordering::Relaxed);
    c.d().sh.live[1].store(false, Ordering::Relaxed);
    assert_eq!(att_plan(&b, 1002, 0), Err("bt_not_live"));
    c.d().sh.live[1].store(true, Ordering::Relaxed);
    // the window record of this state says which live window it is
    // A TRADE IN THE ARMED SLOT 1002 without a dump: the window ends with that slot (hi cut on the sender at once) ...
    let u = tk.wal(); let e = tk.buy(u, S / 10); c.tx(1002, 30, e);
    assert_eq!((c.swin(id).unwrap().bt.unwrap().hi, att_plan(&c.swin(id).unwrap().bt.unwrap(), 1003, 0)), (1002, Err("window_over")));
    // ... and the token's next armed state (close of 1002: 7 buys in 3 slots, both rules) MOVES THE SAME WINDOW ON when the executed
    // feed enters 1003: new reference, slots 1003..1004, the first try of the new slot at once
    c.clock(1003);
    assert_eq!(c.wid(&tk.mint), id, "the same window");
    let sw = c.swin(id).unwrap();
    let b = sw.bt.clone().unwrap();
    assert_eq!((b.s, b.lo, b.hi, b.rf, sw.vsol, sw.en_slot, sw.pos.0), (1002, 1003, 1004, (35 * S + S / 10, tk.t), 35 * S + S / 10, 1005, 1002));
    assert!(att_plan(&b, 1003, 0).is_ok());
    assert_eq!((c.ev("presend_live_bt_arm").len(), c.ev("presend_live_disarm").len()), (1, 0), "moved on in place: no second arm record, no disarm");
    let wr = c.ev("presend_live_bt_win");
    assert_eq!((wr.len(), wr[0]["slot"].as_u64(), wr[0]["end"].as_str(), wr[0]["w"].as_u64(), wr[0]["live_skip"].is_null(), wr[0]["mode"]["bt2"].as_str(), wr[0]["mode"]["bt1"].as_str()), (1, Some(1001), Some("traded"), Some(id), true, Some("live"), Some("log")));
    // no trade in 1003: the window stays for 1004 on the same reference (the guard passes once the executed feed is in 1004)
    c.shred(1004);
    assert_eq!(att_plan(&b, 1004, 0), Err("bt_ref_wait"));
    c.clock(1004);
    assert!(att_plan(&c.swin(id).unwrap().bt.unwrap(), 1004, 0).is_ok());
    // nothing more: silent in 1005 (one slot of grace), over when our clock passes it
    c.clock(1005);
    assert!(c.p.armed.contains_key(&tk.mint) && att_plan(&c.swin(id).unwrap().bt.unwrap(), 1005, 0) == Err("window_over"));
    c.clock(1006); c.tick(1006);
    let d = c.ev("presend_live_disarm");
    assert_eq!((d.len(), d[0]["w"].as_u64(), d[0]["why"].as_str(), d[0]["kind"].as_str(), d[0]["bt"]["states"].as_u64(), d[0]["bt"]["end"].as_str()), (1, Some(id), Some("expired"), Some("bt2"), Some(2), Some("expired")));
    assert!(c.p.armed.is_empty() && c.p.sh.wins.lock().unwrap().is_empty() && c.d().armed_now() == 0);
    assert_eq!(c.p.quiet[&tk.mint], 1004, "no try of a BT window can land after its last armed slot");

    // A LATE TRADE of the state's own slot after the arm (BT1 off here: only BT2 judges): the reference is stale -> silent at once;
    // the thread's new plan (the same state on its new reference) moves the window on
    c.key(br#"{"bt1": "off", "bt2": "live"}"#);
    let mut tk2 = Tk::new(2);
    c.create(&tk2, 1010);
    c.busy(&mut tk2, 1011, 10, 6);
    c.clock(1012);
    let id2 = c.wid(&tk2.mint);
    let v0 = c.swin(id2).unwrap().bt.unwrap().rf.0;
    let u = tk2.wal(); let e = tk2.buy(u, S / 4);
    let sg = c.sig();
    // (the late trade is delivered while the executed feed is already in 1012)
    c.tx_sig(1011, 40, u, vec![e], vec![], sg);
    let b2 = c.swin(id2).unwrap().bt.unwrap();
    assert_eq!((b2.s, b2.lo, b2.hi, b2.rf.0), (1011, 1012, 1013, v0 + S / 4), "the same state on its new reference: 7 buys, BT2 still passes");
    assert_eq!((c.core().cnt.late, c.d().st_updates(1)), (1, 2));
    // a second late buy: 8 buys -> BT2 fails: the thread cancels; no try any more (the window stays until it expires)
    let u = tk2.wal(); let e = tk2.buy(u, S / 4);
    let sg = c.sig();
    c.tx_sig(1011, 41, u, vec![e], vec![], sg);
    assert_eq!(c.swin(id2).unwrap().bt.unwrap().hi, 0, "silenced");
    assert_eq!((att_plan(&c.swin(id2).unwrap().bt.unwrap(), 1012, 0), c.skip(1, "late_state")), (Err("window_over"), 1));
    let lr = c.ev("presend_live_bt_win").into_iter().find(|r| r["mint"] == b58(&tk2.mint)).expect("the late state's record");
    assert_eq!((lr["end"].as_str(), lr["late"]["n"].as_u64(), lr["w"].as_u64()), (Some("late_state"), Some(2), Some(id2)));
    c.key(br#"{"bt2": "live"}"#);

    // THE BLOCKS at the arm (each counted per kind, on the window record's live_skip)
    let mut n = 20u8;
    let mut fresh = |c: &mut Ctx, s0: u64| -> Tk { n += 1; let mut t = Tk::new(n); c.create(&t, s0); c.busy(&mut t, s0 + 1, 10, 6); t };
    // another kind's window on the token: it keeps the token
    let t = fresh(&mut c, 1020);
    c.p.armed.insert(t.mint, 4242);
    c.clock(1022);
    assert_eq!((c.skip(1, "blocked_armed"), c.p.armed[&t.mint]), (1, 4242));
    c.p.armed.remove(&t.mint);
    c.clock(1026); c.tick(1026);
    let wr = c.ev("presend_live_bt_win").into_iter().find(|r| r["mint"] == b58(&t.mint) && r["slot"] == 1021).unwrap();
    assert_eq!((wr["live_skip"].as_str(), wr["armed_other"].as_str(), wr["w"].is_null()), (Some("blocked_armed"), Some("t2"), true));
    // an open token account of ours on it
    let t = fresh(&mut c, 1030);
    c.p.atas.insert(t.mint, Ata { st: AtaSt::Idle, not_before: None, min_slot: 0, reads: 0, closes: 0 });
    c.clock(1032);
    assert_eq!(c.skip(1, "blocked_ata_open"), 1);
    c.p.atas.remove(&t.mint);
    c.clock(1036); c.tick(1036);
    // no launch accounts
    c.launch = false;
    let t = fresh(&mut c, 1040);
    c.clock(1042);
    assert_eq!(c.skip(1, "no_launch_accounts"), 1);
    c.launch = true;
    c.clock(1046); c.tick(1046);
    let _ = t;
    // THE PAUSE WINDOW: respected by default (not one count in the T2 skips); bt_night on: not respected
    c.p.ctl47_apply(&psctl47::ctl47_parse(br#"{"pause_now": "on"}"#).unwrap(), "test");
    let t = fresh(&mut c, 1050);
    c.clock(1052);
    assert_eq!((c.skip(1, "pause_window"), c.p.st.skips.get("pause_window"), c.p.f47.pause_skips, c.p.armed.contains_key(&t.mint)), (1, None, 0, false));
    c.clock(1056); c.tick(1056);
    c.key(br#"{"bt2": "live", "bt_night": "on"}"#);
    let t = fresh(&mut c, 1060);
    c.clock(1062);
    assert!(c.p.armed.contains_key(&t.mint), "bt_night on: BT arms through the pause window");
    c.key(br#"{"bt2": "live"}"#);
    c.p.ctl47_apply(&psctl47::ctl47_parse(b"{}").unwrap(), "test");
    c.clock(1066); c.tick(1066);
    assert!(c.p.armed.is_empty());
    // the windows cap (1 here): the second token is refused while the first is armed
    c.key(br#"{"bt2": "live", "bt_max_windows": 1}"#);
    let (ta, tb) = (fresh(&mut c, 1070), fresh(&mut c, 1070));
    c.clock(1072);
    assert_eq!((c.p.armed.len(), c.skip(1, "bt_cap_windows")), (1, 1));
    let _ = (ta, tb);
    c.clock(1076); c.tick(1076);
    // a stop of the stream
    c.p.stop("test");
    let t = fresh(&mut c, 1080);
    c.clock(1082);
    assert_eq!((c.skip(1, "stopped"), c.p.armed.contains_key(&t.mint)), (1, false));
    let st = c.p.status();
    assert!(st.contains("BT2 LIVE: plans") && st.contains("not-armed {blocked_armed 1, blocked_ata_open 1, bt_cap_windows 1, late_state 1, no_launch_accounts 1, pause_window 1, stopped 1}"), "{st}");
    // BT1 never armed live (log), and the T2 side saw none of it
    assert_eq!((c.d().st_armed(0), c.p.st.triggers, c.p.st.fills), (0, 0, 0));
}

/// A FILL, ITS EXIT AND ITS ACCOUNTING: a failed try before the dump, the fill behind it (the landing annotation: slots and positions
/// behind the crossing sell, who traded in between), BT's own accounting (nothing in the T2 counts, the 24 h fee budget, the
/// one-position pause, the filters' input); no price exit; the 6-slot timer (not the run's 3 slots, not earlier); the sell, the
/// close, the realized result; the comparison record next to the paper cell
#[test]
fn dip57_fill_timer_exit_and_accounting() {
    let _acct = ACCT_TESTS.lock().unwrap_or_else(|e| e.into_inner());
    // (the run's ledgers and logs that learn from T2 / re-arm results are ON: none of them may see a BT fill)
    let mut c = Ctx::new(&live_flags("fill", &["--presend-live-exit-ms", "2000", "--presend-live-exact-exit", "on", "--presend-live-cr-loss", "2:0.0345", "--presend-live-wh-loss", "2:0.05", "--presend-live-holder-loss", "2:0.069:0.0345",
        "--presend-live-mint-ledger", "0.069", "--presend-live-ann", "on", "--presend-live-fam-log", "--presend-live-cascade", "on", "--presend-live-shadow-exit", "on", "--presend-live-shadows43", "on", "--presend-live-q4-log", "--presend-live-eqgrp-log"]));
    c.p.cfg.tp = 0.2; c.p.cfg.sl = 0.3;
    c.key(br#"{"bt1": "live", "bt2": "live"}"#);
    let mut tk = Tk::new(1);
    c.create(&tk, 1000);
    c.busy(&mut tk, 1001, 10, 6);
    c.clock(1002);
    let id = c.wid(&tk.mint);
    let (s1, s2) = (c.att(id, tk.mint, 1002, 1), c.att(id, tk.mint, 1002, 2));
    // try 1 lands BEFORE the dump: the limit fails (6042 at the buy): BT2's fee, BT2's result
    c.failed(1002, 4, s1, 5, 6042, 5_110);
    // the dump at idx 10 (35 -> 33 SOL), two other wallets behind it, then try 2 fills at idx 14
    let dumper = tk.wal();
    let e = tk.sell(dumper, 2 * S); c.tx(1002, 10, e);
    let (u1, u2) = (tk.wal(), tk.wal());
    let e = tk.buy(u1, S / 10); c.tx(1002, 11, e);
    let e = tk.sell(u2, S / 20); c.tx(1002, 12, e);
    assert_eq!(c.swin(id).unwrap().bt.unwrap().hi, 1002, "the window ends with the slot the token traded in");
    let v_pre = tk.v;
    // try 3 is signed AFTER the dump (the window's curve copy has moved on; its limit is still the state's reference)
    let sw = c.swin(id).unwrap();
    assert_eq!((sw.vsol, sw.bt.as_ref().unwrap().rf.0, sw.bt.as_ref().unwrap().fr), (v_pre, 35 * S, 0.0125));
    assert_eq!(att_plan(sw.bt.as_ref().unwrap(), 1002, 0).unwrap().1, pl::limit_min_out(35 * S, sw.bt.as_ref().unwrap().rf.1, 350_000_000, 0.0125, b1::DROP_PRICE).unwrap().0);
    let s3 = c.att(id, tk.mint, 1002, 3);
    let tok = c.fill(&mut tk, 1002, 14, 350_000_000, s2);
    let f = c.ev("presend_live_fill");
    assert_eq!((f.len(), f[0]["kind"].as_str(), f[0]["spend"].as_u64(), f[0]["w"].as_u64(), f[0]["n"].as_u64(), f[0]["tokens"].as_u64()), (1, Some("bt2"), Some(350_000_000), Some(id), Some(2), Some(tok)), "{f:?}");
    let j = &f[0]["bt"];
    assert_eq!((j["state"].as_u64(), j["armed_slot"].as_u64(), j["cross"]["slot"].as_u64(), j["cross"]["idx"].as_u64(), j["cross"]["vsol"].as_u64(), j["slots_after_cross"].as_i64(), j["pos_after_cross"].as_i64(), j["vsol_pre"].as_u64(), j["ref_vsol"].as_u64()),
        (Some(1001), Some(1002), Some(1002), Some(10), Some(33 * S), Some(0), Some(4), Some(v_pre), Some(35 * S)));
    assert_eq!((j["behind"]["n"].as_u64(), j["behind"]["buys"].as_u64(), j["behind"]["sells"].as_u64(), j["behind"]["first"][0]["user"].as_str()), (Some(2), Some(1), Some(1), Some(&b58(&u1)[..8])));
    let d = c.ev("presend_live_disarm");
    assert_eq!((d[0]["why"].as_str(), d[0]["kind"].as_str()), (Some("filled"), Some("bt2")));
    assert!(c.lines.iter().any(|l| l.contains("PRESEND LIVE FILL") && l.ends_with("fills 1/100 [bt2]")), "{:?}", c.lines.iter().filter(|l| l.contains("FILL")).collect::<Vec<_>>());
    let p = &c.p.pos[&tk.mint];
    assert_eq!((p.w, p.spend, p.tokens, p.land.0, p.rearm), (id, 350_000_000, tok, 1002, false));
    // SEPARATE ACCOUNTING: nothing in the T2 counts, the 24 h fee budget, the one-position pause; BT2's own (not BT1's)
    assert_eq!((c.p.st.fills, c.p.st.fees, c.p.st.fee_fills, c.p.fee_24h, c.p.st.landed.len(), c.p.st.per_path.len(), c.p.st.late_fills), (0, 0, 0, 0, 0, 0, 0));
    assert!(!c.p.sh.pause_pos.load(Ordering::Relaxed) && c.p.blocks_reactive(&[0x77; 32]).is_none(), "a BT position never pauses T2 / re-arm / PD7");
    assert_eq!((c.d().fills(1), c.d().fee_failed(1), c.d().fills(0), c.d().fee_failed(0), c.d().sh.open_pos.load(Ordering::Relaxed)), (1, 5_110, 0, 0, 1));
    // try 3 (signed before the fill) lands at the ATA guard: no second buy
    c.failed(1002, 20, s3, 3, 0, 5_110);
    assert_eq!((c.d().fee_failed(1), c.p.pos[&tk.mint].buys.len()), (10_220, 1));
    // the token's next armed states while we hold: blocked by our position (one position per token), counted
    let u = tk.wal(); let e = tk.buy(u, S / 10); c.tx(1002, 30, e);
    c.clock(1003);
    // (our own buy is one of the token's buys: 9 in 3 slots now, so the close of 1002 is BT1's alone)
    assert_eq!((c.skip(0, "blocked_position"), c.skip(1, "blocked_position")), (1, 0), "{}", c.p.bt_status());
    // the cap: no window on another token while the position is open (max positions 1)
    let mut t2 = Tk::new(2);
    c.create(&t2, 1003);
    c.busy(&mut t2, 1003, 40, 6);
    c.clock(1004);
    assert!(!c.p.armed.contains_key(&t2.mint) && c.skip(1, "bt_cap_positions") == 1);
    // NO PRICE EXIT (the run's take-profit is 20%, its stop-loss 30%): the price runs up 28% and falls 40% from there; the run's ms
    // timer (2 s) and slot timer (3 slots) are not BT's
    for i in 0..4 { let u = tk.wal(); let e = tk.buy(u, S); c.tx(1004, 30 + i, e); }
    for i in 0..8 { let u = tk.wal(); let e = tk.sell(u, S); c.tx(1005, 30 + i, e); }
    assert!(c.p.cfg.exact_exit && c.p.cfg.exit_ms == 2000 && c.p.cfg.tp > 0.0 && c.p.next_exit_in().is_none(), "the feed wait is never shortened by a BT position");
    for s in [1005, 1006, 1007] { c.clock(s); c.tick(s); }
    assert!(c.ev("presend_live_exit").is_empty() && c.cmds.iter().all(|x| !matches!(x, Cmd::Sell { .. })), "5 slots in: no exit: {:?}", c.ev("presend_live_exit"));
    // slot 1008 = fill + 6: the timer; the plain sell round with the exact tokens
    c.clock(1008); c.tick(1008);
    let e = c.ev("presend_live_exit");
    assert_eq!((e.len(), e[0]["why"].as_str(), e[0]["slots_held"].as_i64(), e[0]["kind"].as_str(), e[0]["tokens"].as_u64()), (1, Some("time-limit"), Some(6), Some("bt2"), Some(tok)));
    assert!(c.cmds.iter().any(|x| matches!(x, Cmd::Sell { known: Some(t), read_first: false, x43: None, .. } if *t == tok)), "the plain sell, exact tokens, no RPC first");
    // our sell lands in 1008; the round's answer closes the position
    let pid = c.p.pos[&tk.mint].pid;
    let sg = c.sig();
    let es = TradeEvent { mint: tk.mint, sol: 340_000_000, tok, buy: false, user: USER, vsol: tk.v - 340_000_000, vtok: tk.t + tok, fbps: 95, cbps: 30 };
    tk.v -= 340_000_000; tk.t += tok;
    c.tx_sig(1008, 5, USER, vec![es], vec![], sg);
    assert_eq!(c.ev("presend_live_sell_land")[0]["kind"], "bt2");
    c.p.on_msg(PsMsg::Sold(tk.mint, pid, 1, sold(Some(1008), &["SELL1"])), &|_| false); c.pump();
    let cl = c.ev("presend_live_close");
    assert_eq!((cl.len(), cl[0]["kind"].as_str(), cl[0]["result"].as_str(), cl[0]["exit_why"].as_str()), (1, Some("bt2"), Some("sold"), Some("time-limit")));
    assert!(c.p.pos.is_empty() && c.d().sh.open_pos.load(Ordering::Relaxed) == 0 && c.p.st.closed == 0 && c.p.st.exits == 1);
    let rz = c.cmds.iter().find_map(|x| match x { Cmd::Realized { wd, w, cr, ab, wh, hl, l38, .. } => Some((*w, wd.as_ref().map(|k| (k.0, k.1)), cr.is_none(), ab.is_none(), wh.is_none(), hl.is_empty(), l38.is_none())), _ => None }).expect("the realized lookup");
    assert_eq!(rz, (id, Some(("bt2", "bt")), true, true, true, true, true), "its realized record is tagged kind bt2; no creator / whale / holder ledger key, no fee arm, no anti-bait view rides on it");
    // THE T2 FILTERS' INPUTS never saw it: the mint ledger, the shadows' and annotations' counts, the exit shadow, the cascade
    assert_eq!((c.p.ml_view43(&tk.mint), c.p.d43.ml.len(), c.ev("presend_live_mint_ledger").len()), (Some((0, 0, false)), 0, 0), "the mint ledger is on and has nothing of this token");
    assert_eq!((c.p.d43.shx.len(), c.p.d43.casc_fills, c.p.st.ann_st, c.p.st.ann_grp, c.p.st.ann_guard, c.p.d43.bh_fills, c.p.d43.armslot_fills), (0, 0, 0, 0, 0, 0, 0));
    let fr = &c.ev("presend_live_fill")[0];
    assert!(fr.get("ann").is_none() && fr.get("cascade").is_none() && fr.get("mint_ledger").is_none() && fr.get("eqgrp").is_none() && fr.get("fam2").is_none(), "{fr}");
    assert!(c.ev("presend_live_shadow_exit").is_empty());
    // the realized result (as the realized task sends it): BT2's own total
    c.p.bt_rz(id).unwrap().send((id, -12_345_678)).unwrap();
    c.p.bt_tick(); c.pump();
    let sol_in = (350_000_000f64 / 1.0125) as i64;
    assert_eq!((c.d().realized(1), c.d().realized(0)), ((-12_345_678, 340_000_000 - sol_in - 5_000, 1), (0, 0, 0)));
    // our token account stays open until the engine closes it: the token's next armed state is refused (no cooldown beyond that)
    assert!(c.p.atas.contains_key(&tk.mint));
    // the landing records: kind bt2, the armed slot, where each landed against the crossing sell
    for s in 1009..1013 { c.clock(s); c.tick(s); }
    let lands: Vec<serde_json::Value> = c.ev("presend_attempt_land").into_iter().filter(|r| r["w"] == id).collect();
    assert_eq!(lands.len(), 3);
    assert!(lands.iter().all(|r| r["kind"] == "bt2" && r["bt"]["armed_slot"] == 1002 && r["bt"]["state"] == 1001 && r["bt"]["ref_vsol"] == 35 * S), "{lands:?}");
    let l1 = lands.iter().find(|r| r["res"] == "6042").unwrap();
    assert_eq!((l1["bt"]["slots_after_cross"].as_i64(), l1["bt"]["pos_after_cross"].as_i64(), l1["bt"].get("behind").is_none()), (Some(0), Some(-6), true), "before the dump");
    let l3 = lands.iter().find(|r| r["res"] == "ata_exists").unwrap();
    assert_eq!((l3["bt"]["pos_after_cross"].as_i64(), l3["bt"]["behind"]["n"].as_u64(), l3["bt"]["sign_vsol"].as_u64(), l1["bt"]["sign_vsol"].as_u64()), (Some(10), Some(2), Some(v_pre), Some(35 * S)), "signed after / before the dump");
    // THE COMPARISON RECORD: the live fill next to the paper cells of the same state (written once the paper exit is on the tape)
    let cm = c.ev("presend_live_bt_cmp");
    assert_eq!(cm.len(), 1, "{:?}", c.d().pend_len());
    let r = &cm[0];
    assert_eq!((r["kind"].as_str(), r["w"].as_u64(), r["slot"].as_u64(), r["filled"].as_bool(), r["cross"]["idx"].as_u64(), r["fill"]["pos_after_cross"].as_i64(), r["exit"]["why"].as_str(), r["exit"]["slots_held"].as_i64(), r["realized"].as_i64()),
        (Some("bt2"), Some(id), Some(1001), Some(true), Some(10), Some(4), Some("time-limit"), Some(6), Some(-12_345_678)));
    assert_eq!((r["close"]["sell_slots_after_fill"].as_i64(), r["tries"]["lands"].as_array().map(|a| a.len()), r["paper_near"]["row"].as_i64(), r["paper_near"]["fill"].as_bool(), r["paper_20"]["fill"].as_bool(), r["paper"]["gap"].as_u64()),
        (Some(6), Some(3), Some(10), Some(true), Some(true), Some(1)), "landed 4 positions behind: the +10 row is the nearest");
    assert!(r["vs_paper"]["paper_exit_slot"] == 1008 && r["vs_paper"]["realized_sol"].as_f64() == Some(-0.012345678), "{}", r["vs_paper"]);
    // our own buy and sell are NOT in the paper's tape (2 trades left out; the paper cell is the dump's own followers), and the price
    // check: the tokens we got = the paper's formula at the level we landed on (to a rounding)
    assert_eq!((r["paper"]["dump"]["idx"].as_u64(), r["vs_paper"]["own_trades_in_paper_tape"].as_u64()), (Some(10), Some(2)));
    assert!((r["vs_paper"]["price_check"].as_f64().unwrap() - 1.0).abs() < 1e-6 && (r["vs_paper"]["tokens_ratio"].as_f64().unwrap() - 1.0).abs() < 0.01, "{}", r["vs_paper"]);
    assert_eq!(r["paper_near"]["vsol"].as_f64(), Some(v_pre as f64 / 1e9), "the +10 cell lands where we did: behind the two wallets that followed the dump");
    let st = c.p.status();
    assert!(st.contains("BT2 LIVE: plans") && st.contains("fills 1/100 (same slot 1, later 0, mean 4 behind) exits {time-limit 1} closed 1 unsold 0") && st.contains("realized -0.012346 SOL over 1 (0 wins")
        && st.contains("paper +20 of the crossed live windows: 1 fills"), "{st}");
    // the fills budget lowered to 1 during the run: BT2 (1 fill) goes back to LOG at the next tick, BT1 stays live
    c.key(br#"{"bt1": "live", "bt2": "live", "bt_max_fills": 1}"#);
    c.p.bt_tick(); c.pump();
    assert_eq!((c.d().mode, c.ev("presend_live_bt_budget").len()), ([M3::Live, M3::Log], 1));
    // run_end's live totals per kind
    let fin = c.p.bt_finish().unwrap();
    c.pump();
    let l2 = &fin["live"]["bt2"];
    assert_eq!((l2["fills"].as_u64(), l2["fee_failed"].as_u64(), l2["realized"].as_i64(), l2["landing"]["same_slot"].as_u64(), l2["landing"]["pos_mean"].as_f64(), l2["tries"]["results"]["ok"].as_u64(), l2["cmp_records"].as_u64(), fin["live"]["bt1"]["fills"].as_u64()),
        (Some(1), Some(10_220), Some(-12_345_678), Some(1), Some(4.0), Some(1), Some(1), Some(0)));
    // the dipmon sample (ops/tui-go/internal/core/testdata/dip57): DIP57_DUMP=path writes this run's records, with what only a real run
    // writes added by hand: the sender's presend_attempt records and the realized task's record
    if let Ok(p) = std::env::var("DIP57_DUMP") {
        let mut out = String::new();
        let f = &c.ev("presend_live_fill")[0];
        for n in 1..=3 {
            out.push_str(&serde_json::json!({"ev": "presend_attempt", "w": f["w"], "n": n, "mint": f["mint"], "sig": if n == 2 { f["sig"].clone() } else { format!("try{n}").into() }, "path": "helius-ps", "client": "JitoLabs", "slot": 1002,
                "deadline": 1002, "spend": 350_000_000, "tip": 0, "kind": "bt2", "dry": false, "bt": {"state": 1001, "armed": [1002, 1003], "armed_slot": 1002, "ref_vsol": 35 * S, "size": 350_000_000, "exec_slot": 1002}, "t": f["t"]}).to_string());
            out.push('\n');
        }
        for r in &c.recs { out.push_str(&r.to_string()); out.push('\n'); }
        out.push_str(&serde_json::json!({"ev": "presend_live_realized", "w": f["w"], "pid": 1, "mint": f["mint"], "pnl": -12_345_678, "src": "tx", "buys_found": 1, "sells_found": 1, "sells": 1, "kind": "bt2",
            "bt": {"slot": 1001, "arm": {"bt1": true, "bt2": true}, "score": 0.02, "states": 1}, "t": f["t"]}).to_string()); out.push('\n');
        out.push_str(&serde_json::json!({"ev": "run_end", "presend_live": {"bt": fin}}).to_string()); out.push('\n');
        std::fs::write(p, out).unwrap();
    }
}

/// EVERY BUDGET SWITCHES ITS KIND BACK TO LOG BY ITSELF (a record, a line, an alert; open positions keep their exit) and holds it
/// there until the key is written log and live again; the other kind is not touched; the model's age does the same for BT2
#[test]
fn dip57_budgets_back_to_log_per_kind() {
    let _acct = ACCT_TESTS.lock().unwrap_or_else(|e| e.into_inner());
    // MAX FILLS (1): the fill itself trips BT2; BT1 stays live; the position still exits by its timer
    let mut c = Ctx::new(&live_flags("budget1", &[]));
    c.key(br#"{"bt1": "live", "bt2": "live", "bt_max_fills": 1}"#);
    assert_eq!(c.d().mode, [M3::Live, M3::Live]);
    let (tk, id, _) = c.open(1, 1000, 14);
    assert_eq!((c.d().mode, c.d().latch, c.d().trips(1), c.d().trips(0)), ([M3::Live, M3::Log], [None, Some("max_fills")], 1, 0));
    let b = c.ev("presend_live_bt_budget");
    assert_eq!((b.len(), b[0]["kind"].as_str(), b[0]["budget"].as_str(), b[0]["fills"].as_u64()), (1, Some("bt2"), Some("max_fills"), Some(1)));
    let m = c.ev("presend_live_ledger_mode");
    assert!(m.iter().any(|r| r["ok"] == true && r["dip57"]["bt2"] == "log" && r["by"] == "budget" && r["budget"] == "max_fills"), "{m:?}");
    assert!(c.lines.iter().any(|l| l.contains("PRESEND LIVE BT2 BUDGET REACHED (max_fills: 1 fills >= 1): BT2 goes back to LOG by itself")));
    assert!(c.cmds.iter().any(|x| matches!(x, Cmd::Alert { title, .. } if title.contains("BT2 back to LOG"))), "the alert");
    assert!(!c.d().sh.live[1].load(Ordering::SeqCst) && c.d().sh.live[0].load(Ordering::SeqCst) && c.core().p.on == [true, true], "BT2 keeps logging");
    // the position finishes its exit
    for s in 1003..=1008 { c.clock(s); c.tick(s); }
    assert_eq!(c.ev("presend_live_exit").iter().filter(|r| r["w"] == id).count(), 1);
    let _ = tk;
    // "live" again without a "log" in between: held; raising the budget, log, live: on
    c.key(br#"{"bt1": "live", "bt2": "live", "bt_max_fills": 1}"#);
    assert_eq!(c.d().mode[1], M3::Log);
    assert!(c.lines.iter().any(|l| l.contains("\"bt2\": \"live\" is HELD: the max_fills budget tripped")));
    c.key(br#"{"bt1": "live", "bt2": "log", "bt_max_fills": 5}"#);
    c.key(br#"{"bt1": "live", "bt2": "live", "bt_max_fills": 5}"#);
    assert_eq!((c.d().mode, c.d().latch), ([M3::Live, M3::Live], [None, None]));
    // a budget still exhausted trips again at once
    c.key(br#"{"bt1": "live", "bt2": "log", "bt_max_fills": 1}"#);
    c.key(br#"{"bt1": "live", "bt2": "live", "bt_max_fills": 1}"#);
    assert_eq!((c.d().mode[1], c.d().trips(1)), (M3::Log, 2));

    // THE FEE BUDGET (failed tries): 0.00001 SOL = two failed tries
    let mut c = Ctx::new(&live_flags("budget2", &[]));
    c.key(br#"{"bt2": "live", "bt_fee_budget": 0.00001}"#);
    let mut tk = Tk::new(1);
    c.create(&tk, 1000);
    c.busy(&mut tk, 1001, 10, 6);
    c.clock(1002);
    let id = c.wid(&tk.mint);
    let (s1, s2) = (c.att(id, tk.mint, 1002, 1), c.att(id, tk.mint, 1002, 2));
    c.failed(1002, 4, s1, 5, 6042, 5_110);
    assert_eq!(c.d().mode[1], M3::Live);
    c.failed(1002, 6, s2, 5, 6042, 5_110);
    assert_eq!((c.d().mode[1], c.d().latch[1], c.d().fee_failed(1), c.p.fee_24h, c.p.st.fees), (M3::Log, Some("fee_budget"), 10_220, 0, 0), "BT's failed-try fees never enter the run's 24 h budget");
    assert_eq!(c.ev("presend_live_disarm").iter().find(|r| r["w"] == id).map(|r| r["why"].as_str().unwrap().to_string()), Some("bt_mode".to_string()), "leaving live ends its armed windows");
    assert!(c.p.sh.wins.lock().unwrap().is_empty());

    // THE LOSS CAP (0.01 SOL): the realized result trips it
    let mut c = Ctx::new(&live_flags("budget3", &[]));
    c.key(br#"{"bt2": "live", "bt_loss_cap": 0.01}"#);
    let (tk, id, tok) = c.open(1, 1000, 14);
    let pid = c.p.pos[&tk.mint].pid;
    for s in 1003..=1008 { c.clock(s); c.tick(s); }
    // our sell lands (0.34 SOL back: the fast estimate is -5.7 mSOL), the round's answer closes the position
    let sg = c.sig();
    c.tx_sig(1008, 5, USER, vec![TradeEvent { mint: tk.mint, sol: 340_000_000, tok, buy: false, user: USER, vsol: tk.v - 340_000_000, vtok: tk.t + tok, fbps: 95, cbps: 30 }], vec![], sg);
    c.p.on_msg(PsMsg::Sold(tk.mint, pid, 1, sold(Some(1008), &["S1"])), &|_| false); c.pump();
    assert_eq!(c.d().mode[1], M3::Live, "the estimate is under the cap");
    c.p.bt_rz(id).unwrap().send((id, -6_000_000)).unwrap();
    c.p.bt_tick(); c.pump();
    assert_eq!(c.d().mode[1], M3::Live);
    c.p.bt_rz(id).unwrap().send((id, -5_000_000)).unwrap();
    c.p.bt_tick(); c.pump();
    assert_eq!((c.d().mode[1], c.d().latch[1], c.d().realized(1).0), (M3::Log, Some("loss_cap"), -11_000_000));

    // THE TIME LIMIT (minutes since the switch to live) and THE MODEL'S AGE (BT2 only)
    let mut c = Ctx::new(&live_flags("budget4", &[]));
    c.key(br#"{"bt1": "live", "bt2": "live", "bt_minutes": 30}"#);
    c.p.bt_tick(); c.pump();
    assert_eq!(c.d().mode, [M3::Live, M3::Live]);
    c.d().test_live_min = 30;
    c.p.bt_tick(); c.pump();
    assert_eq!((c.d().mode, c.d().latch), ([M3::Log, M3::Log], [Some("time_limit"), Some("time_limit")]));
    assert_eq!(c.ev("presend_live_bt_budget").iter().map(|r| r["kind"].as_str().unwrap().to_string()).collect::<Vec<_>>(), vec!["bt1".to_string(), "bt2".to_string()]);
    let mut c = Ctx::new(&live_flags("budget5", &[]));
    c.key(br#"{"bt1": "live", "bt2": "live"}"#);
    c.d().built = (now_unix() - 73 * 3600) as f64;
    c.p.bt_tick(); c.pump();
    assert_eq!((c.d().mode, c.d().latch), ([M3::Live, M3::Log], [None, Some("model_age")]), "a model that grows older than 72 h during the run takes BT2 back to log");
}

/// ONE POSITION PER TOKEN ACROSS KINDS: a T2 trigger on a token with a live BT window takes the token (the BT window ends
/// "superseded", the T2 window arms as if it were not there); while the T2 window / its position stands, BT skips the token and
/// logs the overlap; a PD7 arm and a re-arm check never see a BT window as a block; a BT position never is another kind's
#[test]
fn dip57_one_position_per_token_across_kinds() {
    let _acct = ACCT_TESTS.lock().unwrap_or_else(|e| e.into_inner());
    let mut c = Ctx::new(&live_flags("kinds", &[]));
    c.key(br#"{"bt2": "live"}"#);
    let mut tk = Tk::new(1);
    c.create(&tk, 980);
    c.busy(&mut tk, 1001, 10, 6);
    c.clock(1002);
    let id = c.wid(&tk.mint);
    assert!(c.p.bt_w(id));
    // a whale buys 5 SOL (far above 6% of the supply) in the armed slot: a T2 trigger
    let whale = tk.wal();
    let e = tk.buy(whale, 5 * S); c.tx(1002, 20, e);
    let d = c.ev("presend_live_disarm");
    assert_eq!((d.len(), d[0]["w"].as_u64(), d[0]["why"].as_str(), d[0]["kind"].as_str()), (1, Some(id), Some("superseded"), Some("bt2")), "{:?}", c.ev("presend_live_skip"));
    let t2 = c.ev("presend_live_arm");
    assert_eq!(t2.len(), 1, "the T2 window arms as if the BT window were not there");
    let id_t2 = c.wid(&tk.mint);
    assert!(id_t2 != id && !c.p.bt_w(id_t2) && c.swin(id_t2).unwrap().bt.is_none() && c.p.st.triggers == 1);
    assert_eq!(c.d().ends(1).get("superseded"), Some(&1));
    // the token's next armed state while T2 holds it: BT skips and logs the overlap
    c.clock(1003);
    assert_eq!((c.skip(1, "blocked_armed"), c.wid(&tk.mint)), (1, id_t2));
    for s in 1004..=1007 { c.clock(s); c.tick(s); }
    let wr = c.ev("presend_live_bt_win").into_iter().find(|r| r["slot"] == 1002).expect("the state's record");
    assert_eq!((wr["live_skip"].as_str(), wr["armed_other"].as_str(), wr["w"].is_null()), (Some("blocked_armed"), Some("t2"), true));
    // bt_take_over on a token without a BT window / with another kind's window: nothing
    let n = c.ev("presend_live_disarm").len();
    c.p.bt_take_over(&tk.mint); c.p.bt_take_over(&[9u8; 32]); c.pump();
    assert_eq!(c.ev("presend_live_disarm").len(), n);
    // the blocks other kinds see: a BT window is never "blocked_armed" for a PD7 arm (its check skips BT windows) ...
    let mut c = Ctx::new(&live_flags("kinds2", &[]));
    c.key(br#"{"bt2": "live"}"#);
    let (tk, id, _) = c.open(1, 1000, 14);
    // ... and a BT POSITION: not in the T2 one-position pause, but the token itself is taken (blocks_reactive names the position)
    assert_eq!((c.p.blocks_reactive(&tk.mint), c.p.blocks_reactive(&[0x55; 32]), c.p.mh1_other_pos_open(), c.p.sh.pause_pos.load(Ordering::Relaxed)), (Some("presend_position"), None, false, false));
    assert_eq!(c.p.bt_other(&tk.mint), (None, false), "our own BT position is not 'another kind's'");
    // a T2 position on another token sets the one-position pause: BT's tries wait (the sender's gate), its window stays
    c.p.sh.pause_pos.store(true, Ordering::Relaxed);
    assert_eq!(send_gate(&c.p.sh, true, 350_000_000), Some("paused_presend_position"));
    c.p.sh.pause_pos.store(false, Ordering::Relaxed);
    let _ = id;
}

/// THE SENDER'S ORDER AND RESERVE: with a BT try due, T2 / re-arm / PD7 keep their order and go first, BT next (BT2-armed before
/// BT1-only, the higher score first, the fewer tries so far first), MH1 last; a BT try needs room above half of the lane's and the
/// global bucket; the lane search
#[test]
fn dip57_priority_and_rate_reserve() {
    let sh = Arc::new(BtSh::new(&BtCfg { on: [true, true], allow: true, ..BtCfg::off() }));
    let bw = |bt2: bool, score: f64| BtW { kind: bt2 as u8, s: 10, lo: 11, hi: 12, rf: (35 * S, 900_000_000_000_000), fr: 0.0125, size: 350_000_000, drop: b1::DROP_PRICE, prio: (bt2, (score * 1e12) as i64), sh: sh.clone() };
    // (name, kind 0 = T2-like / 1 = BT / 2 = MH1, tries so far, the BT window)
    let mut due: Vec<(&str, u8, u32, Option<BtW>)> = vec![("mh1-a", 2, 1, None), ("bt1-only", 1, 1, Some(bw(false, 0.5))), ("t2-a", 0, 9, None), ("bt2-low", 1, 1, Some(bw(true, 0.011))), ("pd7", 0, 1, None),
        ("bt2-high-3", 1, 3, Some(bw(true, 0.04))), ("mh1-b", 2, 0, None), ("bt2-high-1", 1, 1, Some(bw(true, 0.04))), ("rearm", 0, 4, None)];
    order_due(&mut due, |w| match (&w.3, w.1) { (Some(b), _) => due_key(b, w.2), (None, 2) => (2, w.2 as u64, 0), _ => (0, 0, 0) });
    assert_eq!(due.iter().map(|w| w.0).collect::<Vec<_>>(), vec!["t2-a", "pd7", "rearm", "bt2-high-1", "bt2-high-3", "bt2-low", "bt1-only", "mh1-b", "mh1-a"]);
    // the reserve: a bucket of burst 10 keeps 5 for the others; BT sends only with 6 or more left
    let mut global = send::TokenBucket::new(40.0, 10);
    let mut lane = send::TokenBucket::new(40.0, 10);
    assert_eq!(rate_ok(&global, &lane, 0), Ok(()));
    for _ in 0..5 { lane.try_take(0); }
    assert_eq!(rate_ok(&global, &lane, 0), Err("bt_reserve_lane"), "5 left in the lane = the reserve: BT does not take them");
    let lane2 = send::TokenBucket::new(40.0, 10);
    for _ in 0..5 { global.try_take(0); }
    assert_eq!(rate_ok(&global, &lane2, 0), Err("bt_reserve_global"));
    // the lane search: a lane BT may not use / without room is passed over; the global reserve ends it
    assert_eq!(pick(3, 1, |j| if j == 1 { Err("bt_lane") } else if j == 2 { Err("bt_reserve_lane") } else { Ok(()) }), Ok(0));
    assert_eq!(pick(3, 0, |j| if j == 0 { Err("bt_reserve_global") } else { Ok(()) }), Err("bt_reserve_global"));
    assert_eq!(pick(2, 0, |_| Err("bt_reserve_lane")), Err("bt_reserve_lane"));
    // BT's own tries-per-second cap in the decision
    let b = bw(true, 0.02);
    sh.live[1].store(true, Ordering::Relaxed);
    sh.exec_slot.store(11, Ordering::Relaxed);
    *sh.tps.lock().unwrap() = send::TokenBucket::new(4.0, 1);
    assert!(att_plan(&b, 11, 0).is_ok());
    sh.tps.lock().unwrap().try_take(0);
    assert_eq!(att_plan(&b, 11, 0), Err("bt_cap_tps"));
    assert!(att_plan(&b, 11, 300_000_000).is_ok(), "a token a quarter second later");
}

/// THE SENDER THREAD ITSELF, DRY (every try built, signed and logged, nothing sent): a live BT window armed through the real path
/// sends its first try at once, then at 5 per slot; each try is signed for its armed slot (the deadline), on the reference of the
/// complete previous slot, at BT's size, with the plain deadline guard; NOTHING is signed for a slot the executed feed has not
/// entered (the stale-reference guard: counted, not sent); the position cap and the mode stop the tries at once; the pause window
/// (respected by default) leaves nothing armed
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn dip57_sender_loop_dry() {
    let _g = crate::audit_tests::BH_GLOBALS.lock().unwrap_or_else(|e| e.into_inner());
    // slots far above any real one (the sender's clock is max(the feed's slot, a process-wide one other tests may move))
    const B: u64 = 10_000_000_000;
    let mut c = Ctx::new(&live_flags("sender", &["--presend-live-dry", "--presend-live-bt-max-per-sec", "20"]));
    assert!(c.p.cfg.dry);
    let key = SigningKey::from_bytes(&[9u8; 32]);
    let user = key.verifying_key().to_bytes();
    let pc: arbx::config::SendPath = toml::from_str("name = \"helius-ps\"\nkind = \"helius\"\nurl = \"http://127.0.0.1:1/fast?swqos_only=true\"\ntip_lamports = 100000\n").unwrap();
    let (paths, _) = send::Paths::new(&[pc], send::PathsOpts::default(), arbx::rec::Rec::off(), false).await.unwrap();
    let mut routes: FxHashMap<String, Vec<RouteP>> = FxHashMap::default();
    routes.insert("default".into(), vec![RouteP { path: paths.list[0].clone(), fast: None, bucket: send::TokenBucket::new(40.0, 10) }]);
    let sc = SCfg { cfg: c.p.cfg.clone(), user, key, guard: GuardEnc { disc: 15, op: 5, acct: false }, routes, handle: tokio::runtime::Handle::current(), fpg: None };
    *BLOCKHASH_CACHE.lock().unwrap() = Some(([3u8; 32], Instant::now(), 1_000));
    c.key(br#"{"bt2": "live"}"#);
    let (sh, out) = (c.p.sh.clone(), c.p.out.clone());
    let (atx, _arx) = crossbeam_channel::unbounded::<Att>();
    sh.exited.store(false, Ordering::SeqCst);
    let th = { let sh = sh.clone(); std::thread::spawn(move || sender(sh, sc, out, atx)) };
    let bsh = c.d().sh.clone();
    let wait = |c: &mut Ctx, what: &str, f: &dyn Fn(&Ctx) -> bool| { let t = Instant::now(); loop { c.pump(); if f(c) { return; } if t.elapsed() > Duration::from_secs(8) { panic!("timed out: {what}: skips {:?}", bsh.skips.lock().unwrap()); } std::thread::sleep(Duration::from_millis(5)); } };
    // THE PAUSE WINDOW first: a busy token's close arms nothing (and nothing is sent)
    c.p.ctl47_apply(&psctl47::ctl47_parse(br#"{"pause_now": "on"}"#).unwrap(), "test");
    let mut t0 = Tk::new(9);
    c.create(&t0, B);
    c.busy(&mut t0, B + 1, 10, 6);
    c.clock(B + 2);
    std::thread::sleep(Duration::from_millis(150));
    c.pump();
    assert!(c.p.armed.is_empty() && c.ev("presend_attempt").is_empty() && c.skip(1, "pause_window") == 1, "the pause window is respected");
    c.p.ctl47_apply(&psctl47::ctl47_parse(b"{}").unwrap(), "test");
    // the window: token 1 busy at B + 11, the executed feed enters B + 12: armed for B + 12 .. B + 13
    let mut tk = Tk::new(1);
    c.create(&tk, B + 10);
    c.busy(&mut tk, B + 11, 10, 6);
    let tries = |c: &Ctx, id: u64, slot: u64| -> Vec<serde_json::Value> { c.ev("presend_attempt").into_iter().filter(|r| r["w"] == id && r["slot"] == slot).collect() };
    let t_arm = Instant::now();
    c.clock(B + 12);
    let id = c.wid(&tk.mint);
    let rf = (35 * S, tk.t);
    // the first try at once; five in the slot's 400 ms at the pace of 5 per slot
    wait(&mut c, "the first try", &|c| !tries(c, id, B + 12).is_empty());
    assert!(t_arm.elapsed() < Duration::from_millis(300), "the first try goes when the window is armed: {:?}", t_arm.elapsed());
    wait(&mut c, "five tries", &|c| tries(c, id, B + 12).len() >= 5);
    let want = pl::limit_min_out(rf.0, rf.1, 350_000_000, 0.0125, b1::DROP_PRICE).unwrap();
    for r in tries(&c, id, B + 12).iter().take(5) {
        assert_eq!((r["kind"].as_str(), r["deadline"].as_u64(), r["spend"].as_u64(), r["min_out"].as_u64(), r["dry"].as_bool(), r["path"].as_str(), r["tip"].as_u64(), r["cu"].as_u64(), r["cu_price"].as_u64()),
            (Some("bt2"), Some(B + 12), Some(350_000_000), Some(want.0), Some(true), Some("helius-ps"), Some(100_000), Some(CU_DEFAULT), Some(1_000)), "{r}");
        assert_eq!((r["bt"]["state"].as_u64(), r["bt"]["armed_slot"].as_u64(), r["bt"]["ref_vsol"].as_u64(), r["bt"]["ref_vtok"].as_u64(), r["bt"]["exec_slot"].as_u64(), r["vsol"].as_u64()), (Some(B + 11), Some(B + 12), Some(rf.0), Some(rf.1), Some(B + 12), Some(rf.0)));
        assert!((r["lim"].as_f64().unwrap() / (rf.0 as f64 / rf.1 as f64) - 0.9216).abs() < 1e-9, "the limit price = 0.96^2 x the close");
        assert!(r.get("guard").is_none() && r.get("tier").is_none() && r["bytes"].as_u64().unwrap() <= 1232);
    }
    let ts: Vec<u64> = tries(&c, id, B + 12).iter().take(5).map(|r| r["t"].as_u64().unwrap()).collect();
    let span = (ts[4] - ts[0]) as f64 / 1e6;
    assert!((250.0..1200.0).contains(&span), "5 tries per slot: {span} ms from the first to the fifth (4 x 80 ms)");
    // the T2 counters never saw them
    assert_eq!((sh.sent.load(Ordering::Relaxed), sh.dry.load(Ordering::Relaxed), sh.skips.lock().unwrap().len()), (0, 0, 0));
    // THE STALE-REFERENCE GUARD: our slot clock enters B + 13 (a shred), the executed feed is still in B + 12: due tries are NOT sent
    c.shred(B + 13);
    wait(&mut c, "the guard's count", &|_| bsh.skips.lock().unwrap().get("bt_ref_wait").copied().unwrap_or(0) >= 2);
    c.pump();
    assert!(tries(&c, id, B + 13).is_empty(), "nothing signed for a slot whose previous slot is not complete");
    // the executed feed enters B + 13 (no trade of the token in B + 12): the tries resume, signed for B + 13 on the same reference
    c.clock(B + 13);
    wait(&mut c, "a try in the second armed slot", &|c| !tries(c, id, B + 13).is_empty());
    let r = &tries(&c, id, B + 13)[0];
    assert_eq!((r["deadline"].as_u64(), r["bt"]["ref_vsol"].as_u64(), r["min_out"].as_u64(), r["bt"]["exec_slot"].as_u64()), (Some(B + 13), Some(rf.0), Some(want.0), Some(B + 13)));
    // A TRADE OF THE TOKEN IN THE ARMED SLOT B + 13 (the window's curve copy moves on): the slot's later tries stay on the state's
    // reference (the same limit, to the token), still signed for B + 13
    let n13 = tries(&c, id, B + 13).len();
    let u = tk.wal(); let e = tk.buy(u, S / 10); c.tx(B + 13, 30, e);
    wait(&mut c, "a try after the trade", &|c| tries(c, id, B + 13).len() > n13 + 1);
    let r = tries(&c, id, B + 13).last().cloned().unwrap();
    assert_eq!((r["deadline"].as_u64(), r["bt"]["ref_vsol"].as_u64(), r["min_out"].as_u64(), r["vsol"].as_u64(), r["bt"]["armed"][1].as_u64()), (Some(B + 13), Some(rf.0), Some(want.0), Some(35 * S + S / 10), Some(B + 13)), "{r}");
    // our clock enters B + 14: the window is over with B + 13 (silent: no try, not one more guard count) until the token's next armed
    // state (the close of B + 13: 7 buys in 3 slots) moves it on when the executed feed enters B + 14: its new reference
    let g0 = bsh.skips.lock().unwrap().get("bt_ref_wait").copied().unwrap_or(0);
    c.shred(B + 14);
    std::thread::sleep(Duration::from_millis(250));
    c.pump();
    assert!(tries(&c, id, B + 14).is_empty() && bsh.skips.lock().unwrap().get("bt_ref_wait").copied().unwrap_or(0) == g0);
    c.clock(B + 14);
    assert_eq!(c.wid(&tk.mint), id);
    wait(&mut c, "a try on the next state", &|c| !tries(c, id, B + 14).is_empty());
    let r = &tries(&c, id, B + 14)[0];
    let want2 = pl::limit_min_out(35 * S + S / 10, tk.t, 350_000_000, 0.0125, b1::DROP_PRICE).unwrap();
    assert_eq!((r["deadline"].as_u64(), r["bt"]["state"].as_u64(), r["bt"]["ref_vsol"].as_u64(), r["min_out"].as_u64()), (Some(B + 14), Some(B + 13), Some(35 * S + S / 10), Some(want2.0)));
    // THE POSITION CAP and THE MODE stop the tries at once (each counted as its own not-sent reason)
    bsh.open_pos.store(1, Ordering::Relaxed);
    wait(&mut c, "the cap", &|_| bsh.skips.lock().unwrap().get("bt_cap_positions").copied().unwrap_or(0) >= 1);
    bsh.open_pos.store(0, Ordering::Relaxed);
    c.key(br#"{"bt2": "log"}"#);
    assert!(sh.wins.lock().unwrap().is_empty(), "leaving live took the window from the sender");
    let n = c.ev("presend_attempt").len();
    std::thread::sleep(Duration::from_millis(200));
    c.pump();
    assert_eq!(c.ev("presend_attempt").len(), n);
    assert!(bsh.dry[1].load(Ordering::Relaxed) as usize == n && bsh.sent[1].load(Ordering::Relaxed) == 0 && bsh.dry[0].load(Ordering::Relaxed) == 0, "dry: built, signed, logged, never sent");
    sh.stop.store(true, Ordering::SeqCst);
    th.join().unwrap();
    assert!(sh.exited.load(Ordering::SeqCst));
    *BLOCKHASH_CACHE.lock().unwrap() = None;
}

/// FNV-1a 64 over the lines (the cross-build fingerprint of a recorded pass)
fn fnv(lines: &[String]) -> u64 { let mut h = 0xcbf29ce484222325u64; for l in lines { for b in l.as_bytes() { h ^= *b as u64; h = h.wrapping_mul(0x100000001b3); } h ^= 0x0a; h = h.wrapping_mul(0x100000001b3); } h }

/// the fingerprints of the recorded passes with BT off (printed; `dip57_off_is_dip56` holds them against the dip56 build's)
pub fn golden_fingerprints() -> Option<Vec<(u8, usize, u64)>> {
    let mut v = Vec::new();
    for (tag, fe) in [(1u8, 7u64), (3, 0)] {
        let base = dip26_tests::golden_pass(tag, &[], arbx::presend::Params::default(), fe)?;
        v.push((tag, base.len(), fnv(&base)));
    }
    Some(v)
}

/// WITH THE FLAGS OFF THE ENGINE IS DIP56: (1) the recorded tapes (the golden passes: every record, line, try and filter-state hash
/// they produce) give the SAME bytes as the dip56 build (fingerprints measured on the dip56 tip fec721c3 with this same function);
/// (2) not one BT line or record without the flags; (3) with both kinds on in LOG every other record and line is still the same
/// (BT only adds its own); (4) the probe carries no BT state
#[test]
fn dip57_off_is_dip56() {
    let _acct = ACCT_TESTS.lock().unwrap_or_else(|e| e.into_inner());
    arbx::feeds::own_fail_watch(USER);
    let rt = tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap();
    let _g = rt.enter();
    let fp = golden_fingerprints().expect("testdata/presend_parity.json is missing");
    eprintln!("dip57 golden pass fingerprints (BT off): {fp:?}");
    assert_eq!(fp, DIP56_FINGERPRINTS.to_vec(), "the recorded passes differ from the dip56 build's");
    let f = toy("gold");
    let on = ["--presend-live-bt1", "on", "--presend-live-bt2", "on", "--presend-live-bt-preload", f.as_str()];
    // (a base58 address can hold "bt1" or "BT2": only what BT itself writes counts)
    let is_bt = |l: &str| l.starts_with("DIP57 BT") || l.starts_with("BT PRELOAD") || l.contains(" BT1 ") || l.contains(" BT2 ") || l.contains(" BT either") || l.contains("presend_live_bt_") || l.contains("\"bt\"") || l.contains("\"bt1\"")
        || l.contains("\"bt2\"") || l.contains(", bt1, bt2 (dip57");
    let strip = |l: &str| -> Option<String> {
        let (tag, body) = l.split_at(2.min(l.len()));
        if tag != "R " && tag != "F " { return (!is_bt(l)).then(|| l.to_string()); }
        let Ok(mut v) = serde_json::from_str::<serde_json::Value>(body) else { return Some(l.to_string()) };
        if v["ev"].as_str().is_some_and(|e| e.starts_with("presend_live_bt_")) { return None; }
        fn deep(v: &mut serde_json::Value) {
            match v { serde_json::Value::Object(o) => { o.remove("bt"); o.remove("fh"); for x in o.values_mut() { deep(x); } } serde_json::Value::Array(a) => a.iter_mut().for_each(deep), _ => {} }
        }
        deep(&mut v);
        Some(format!("{tag}{v}"))
    };
    let mut n = 0;
    for (tag, fe) in [(1u8, 7u64), (3, 0)] {
        let base = dip26_tests::golden_pass(tag, &[], arbx::presend::Params::default(), fe).unwrap();
        assert!(!base.iter().any(|l| is_bt(l)), "pass {tag}: a BT trace without the flags: {:?}", base.iter().find(|l| is_bt(l)));
        let with = dip26_tests::golden_pass(tag, &on, arbx::presend::Params::default(), fe).unwrap();
        assert!(with.iter().any(|l| l.contains("presend_live_bt_start")) && with.iter().any(|l| l.contains("BT PRELOAD OK")), "pass {tag}: BT ran");
        let (a, b): (Vec<String>, Vec<String>) = (base.iter().filter_map(|l| strip(l)).collect(), with.iter().filter_map(|l| strip(l)).collect());
        assert_eq!(a.len(), b.len(), "pass {tag}");
        for (x, y) in a.iter().zip(&b) { assert_eq!(x, y, "pass {tag}"); }
        n += a.len();
    }
    assert!(n > 100, "the tapes give records to compare: {n}");
    let mut c = Ctx::new(&[]);
    assert!(c.p.bt.is_none() && !c.p.fs_map().contains_key("bt") && !c.p.status().contains("BT") && c.p.bt_finish().is_none());
    assert!(!c.p.bt_w(1) && c.p.bt_kind(1).is_none() && c.p.bt_exit(1).is_none() && c.p.bt_wall(1).is_none() && c.p.bt_spend(1).is_none() && c.p.bt_hi(1).is_none());
}
/// (tag, lines, FNV-1a 64) of dip26_tests::golden_pass(tag, no extra flags) MEASURED ON THE dip56 BUILD (commit fec721c3)
const DIP56_FINGERPRINTS: [(u8, usize, u64); 2] = [(1, 33_656, 13_851_215_782_879_886_040), (3, 8_005, 13_468_301_345_749_381_121)];

/// THE MAIN LOOP'S COST: on_arrival + on_exec over the same stream with BT off and on (LOG, and with the interlock). The rule runs
/// on its thread in a run; here a thread drains the queue and drops the messages, so what is timed is exactly what the main loop
/// pays: the clock compare per arrival, the set lookup per trade, the try_send for a followed token's trade. Also the engine's own
/// decision-time figure (the status line's "loop us p50 / p99"). Printed; the bound is loose (a shared test host)
#[test]
fn dip57_main_loop_cost() {
    let f = toy("cost");
    let run = |on: u8| -> (f64, f32, f32) {
        let mut c = match on { 0 => Ctx::new(&[]), 1 => Ctx::new(&["--presend-live-bt1", "on", "--presend-live-bt2", "on", "--presend-live-bt-preload", &f]),
            _ => Ctx::new(&["--presend-live-bt1", "on", "--presend-live-bt2", "on", "--presend-live-bt-preload", &f, "--presend-live-bt-live-allow", "on"]) };
        if on > 0 { let rx = c.d().test_stuck_queue(131_072); std::thread::spawn(move || poll_loop(rx, |_| true)); }
        if on == 2 { c.key(br#"{"bt2": "live"}"#); }
        c.launch = false;
        // 12 tokens: 8 created in the run (followed), 4 never seen created; 60% of the trades on followed tokens
        for k in 0..8u8 { let s = c.sig(); c.tx_sig(999, k as u64, [0xC1; 32], vec![], vec![CreateEvent { mint: [0x40 + k; 32], bonding_curve: [0x99; 32], user: [0xC1; 32], creator: [0xC1; 32] }], s); }
        let x: Vec<(arbx::feeds::Arrival, arbx::feeds::ExecInfo)> = (0..40_000u64).map(|i| {
            let m = if i % 10 < 6 { [0x40 + (i % 8) as u8; 32] } else { [0x60 + (i % 4) as u8; 32] };
            let xi = arbx::feeds::ExecInfo { index: i % 900, fee: 5_000, ok: true, trades: vec![TradeEvent { mint: m, sol: S / 100, tok: 300_000_000_000, buy: i % 3 != 0, user: [0xB0 + (i % 7) as u8; 32], vsol: 31 * S, vtok: 1_038_387_096_774_193, fbps: 95, cbps: 30 }],
                creates: vec![], mayhem: false };
            let sg = c.sig();
            (c.arr(1000 + i / 300, i % 900, [0xB0; 32], Some(true), Some(&xi), sg), xi)
        }).collect();
        let t0 = Instant::now();
        for (a, xi) in &x { c.p.on_arrival(a, a.slot); c.p.on_exec(a, xi, a.slot, |_: &Pk| None, &|_| false, None); }
        let ns = t0.elapsed().as_nanos() as f64 / x.len() as f64;
        if on > 0 { let (fed, dropped) = (c.d().fed, c.d().dropped); assert!(fed >= 23_000 && dropped == 0, "fed {fed} dropped {dropped}"); }
        let (p50, p99) = c.p.st.us.pct();
        (ns, p50, p99)
    };
    let mut best = [(f64::MAX, 0f32, 0f32); 3];
    for _ in 0..5 { for on in 0..3u8 { let a = run(on); if a.0 < best[on as usize].0 { best[on as usize] = a; } } }
    eprintln!("dip57 BT main-loop cost: on_arrival + on_exec per tx {:.0} ns with BT off, {:.0} ns with BT1 + BT2 in LOG = {:+.0} ns, {:.0} ns with BT2 live allowed = {:+.0} ns | the engine's loop time (status line) p50 / p99: off {:.2} / {:.2} us, log {:.2} / {:.2} us, live {:.2} / {:.2} us",
        best[0].0, best[1].0, best[1].0 - best[0].0, best[2].0, best[2].0 - best[0].0, best[0].1, best[0].2, best[1].1, best[1].2, best[2].1, best[2].2);
    assert!(best[1].0 - best[0].0 < 2_000.0 && best[2].0 - best[0].0 < 2_000.0, "BT adds {:.0} / {:.0} ns per executed tx to the main loop", best[1].0 - best[0].0, best[2].0 - best[0].0);
}

// dip59 (the BT entry limit per kind): its own file, a child of this one (it uses these helpers)
#[path = "dip59_tests.rs"]
mod dip59;

// dip60 (the BT holder skip per kind): its own file, a child of this one (it uses these helpers)
#[path = "dip60_tests.rs"]
mod dip60;

// dip61 (the BT try timing / deadline, per-kind tries and CU price): its own file, a child of this one (it uses these helpers)
#[path = "dip61_tests.rs"]
mod dip61;

// dip62f (the BT size per kind): its own file, a child of this one (it uses these helpers)
#[path = "dip62f_bt_tests.rs"]
mod dip62f;

// dip62g (the "lanes_off" hot key): its own file, a child of this one (it uses these helpers)
#[path = "dip62g_tests.rs"]
mod dip62g;

// dip62h (the BT creator-exit annotation "bt_crexit"): its own file, a child of this one (it uses these helpers)
#[path = "dip62h_tests.rs"]
mod dip62h;
