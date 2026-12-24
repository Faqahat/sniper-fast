// =====================================================================================================================
// dip93 engine tests: BOTH (ps93_both.rs; the pure core's own tests: src/both.rs)
//  * the keys, the defaults, when the part runs, the first-read hold, refusals ("seer" / "rec" alone), change records; dip91's tap runs for
//    RECON or BOTH and stops with the last of them
//  * THE GOLDEN: absent / off + every key = dip92's digest; log with the part and a held live = the same digest once their own records are cut
//  * LOG end to end: SEER's decision + listed tries -> the slot -> its run -> sr1_both_window_end; the classes; fail closed; T2 / RA first
//  * LIVE: the window, the approved slots with their numbers, a try, the fill, the result, the totals by class, cooldown, budgets
//  * WHO GOES FIRST: T2 / RA end it, it ends RECON's, RECON waits; caps, lapse, mode, the stop
//  * THE MODEL: its date, too old / no date = held back, a new file on a changed key, refused files, the thresholds wait for their model
//  * THE SENDER THREAD (dry): approved slots only; a try of an ENDED window is never sent (SEER's and BOUNCER's)
// (SEER's scores: the tests' tokens are not the model's: `yes` puts a decision behind SEER's own at the next slot end)
// =====================================================================================================================
use super::*;
use super::super::dip63_golden_tests as gold;
use super::super::dip65_tests::{cut_key, golden_ra_lines, ra_digest, CTL_R124ISH, DIP63_GOLDEN_RA};
use super::super::ps90_x as x90;
use arbx::dip::{CreateEvent, TradeEvent};
use arbx::feeds::RecTx;
use arbx::rectap::{self as rt, Kind, List};
use arbx::seer_pre::Preload;
type POut = pslive::Out;

const USER: Pk = [0x5Au8; 32];
const CREATOR: Pk = [0xC1u8; 32];
const S: u64 = 1_000_000_000;
const G: Pk = [0xA1u8; 32];
const X: Pk = [0xE1u8; 32];
const BAD: Pk = [0xBDu8; 32];
/// listed rivals: 0.010 + 0.007 in one slot: two slots later REC5 = REC2 = 0.017, the strength 0.051
const R1: Pk = [0xB1u8; 32];
const R2: Pk = [0xB2u8; 32];
const RE_ON: [&str; 4] = ["--presend-live-rearm", "on", "--presend-live-rearm-size-sol", "0.3"];
/// PKT day 20802, 12:00
const T12: f64 = 20802.0 * 86400.0 - 18_000.0 + 12.0 * 3600.0;

pub fn pct(x: f64) -> u64 { (x / 100.0 * pl::SUPPLY) as u64 }
pub fn parse(j: &str) -> std::result::Result<ps90_sr1::Ctl, String> { ps90_sr1::ctl_parse(j.as_bytes(), 1_000_000_000) }
pub fn tmp(tag: &str, ext: &str) -> String { std::env::temp_dir().join(format!("dip93_both_{}_{tag}.{ext}", std::process::id())).display().to_string() }
pub fn pre_file(tag: &str) -> String {
    let p = tmp(tag, "bin");
    std::fs::write(&p, Preload { t_ns: 1, slot: 500, day: 20802, t_slot: T12 - 600.0, days: vec![(20801, 200), (20802, 400)], events: vec![], dip: vec![], dip_today: vec![], creators: vec![], untraded: vec![], r83: vec![] }.to_bytes()).unwrap();
    p
}
pub fn now_s() -> f64 { arbx::feeds::clock::now_ns() as f64 / 1e9 }
/// the embedded model's file under another sha256: `more` = JSON members put in front ("\"made\": 1.0, ")
pub fn model_file(tag: &str, more: &str) -> (String, String) {
    let i = sr::MODEL_JSON.find('{').unwrap();
    let s = format!("{{{more}{}", &sr::MODEL_JSON[i + 1..]);
    let p = tmp(tag, "json");
    std::fs::write(&p, &s).unwrap();
    (p, sr::sha256_hex(s.as_bytes()))
}

pub struct Tk { pub mint: Pk, pub v: u64, pub t: u64, pub launch: Launch }
impl Tk {
    pub fn new(k: u8) -> Tk { let mint = [k; 32]; Tk { mint, v: 30 * S, t: 1_073_000_000_000_000, launch: snipe_build::launch_from_target(mint, CREATOR) } }
    pub fn buy(&mut self, user: Pk, sol: u64) -> TradeEvent {
        let q = (self.t as u128 * sol as u128 / (self.v + sol) as u128) as u64;
        self.v += sol; self.t -= q;
        TradeEvent { mint: self.mint, sol, tok: q, buy: true, user, vsol: self.v, vtok: self.t, fbps: 95, cbps: 30 }
    }
    pub fn buy_tok(&mut self, user: Pk, q: u64) -> TradeEvent {
        let sol = ((self.v as u128 * q as u128).div_ceil((self.t - q) as u128)) as u64;
        self.v += sol; self.t -= q;
        TradeEvent { mint: self.mint, sol, tok: q, buy: true, user, vsol: self.v, vtok: self.t, fbps: 95, cbps: 30 }
    }
    pub fn sell_tok(&mut self, user: Pk, q: u64) -> TradeEvent {
        let sol = (self.v as u128 * q as u128 / (self.t + q) as u128) as u64;
        self.v -= sol; self.t += q;
        TradeEvent { mint: self.mint, sol, tok: q, buy: false, user, vsol: self.v, vtok: self.t, fbps: 95, cbps: 30 }
    }
    pub fn create(&self) -> CreateEvent { CreateEvent { mint: self.mint, bonding_curve: self.launch.bonding_curve, user: CREATOR, creator: CREATOR } }
}

pub struct Ctx { pub p: PsLive, pub atx: crossbeam_channel::Sender<Att>, pub orx: crossbeam_channel::Receiver<POut>, pub rtx: crossbeam_channel::Sender<RecTx>, pub launches: HashMap<Pk, Launch>,
    pub recs: Vec<serde_json::Value>, pub lines: Vec<String>, pub cmds: Vec<Cmd>, pub seq: u64, pub pre: String }
impl Ctx {
    pub fn new(tag: &str, extra: &[&str]) -> Ctx {
        let mut a: Vec<String> = ["snipe_engine", "--dip", "--live", "--presend-shadow", "--presend-live", "--presend-live-routes", "default=helius-ps", "--presend-live-max-fills", "100",
            "--presend-live-fee-budget-sol", "0.1", "--presend-live-size-sol", "0.4"].iter().map(|s| s.to_string()).collect();
        a.extend(extra.iter().map(|s| s.to_string()));
        let cfg = Cfg::from_argv(&a, &arbx::presend::Params::default(), true, 1_000_000_000).unwrap().unwrap();
        let (p, atx, orx) = PsLive::for_test(cfg, USER);
        let (rtx, _) = crossbeam_channel::bounded(1);
        let mut c = Ctx { p, atx, orx, rtx, launches: HashMap::new(), recs: Vec::new(), lines: Vec::new(), cmds: Vec::new(), seq: 0, pre: pre_file(tag) };
        c.p.sr1.t_fix = Some(T12);
        c.drain();
        c
    }
    /// SEER's control keys (JSON members); the tap's channel becomes the test's own (the feed's is one per process); no list loader thread
    pub fn keys(&mut self, j: &str) { let j = format!(r#"{{{j}, "sr1_preload": "{}"}}"#, self.pre); self.tap(|p| p.sr1_apply(parse(&j), "t")); }
    pub fn rkeys(&mut self, j: &str) { let j = format!("{{{j}}}"); self.tap(|p| p.rec1_apply(super::super::ps92_rec1::ctl_parse(j.as_bytes(), 1_000_000_000), "t")); }
    pub fn tap(&mut self, f: impl Fn(&mut PsLive)) {
        let was = self.p.bh90.rec.tap;
        self.p.bh90.rec.loading = true;
        f(&mut self.p);
        self.p.bh90.rec.loading = false;
        if self.p.bh90.rec.tap && !was { let (tx, rx) = crossbeam_channel::bounded(4096); self.rtx = tx; self.p.bh90.rec.rx = Some(rx); }
        self.drain();
    }
    pub fn ticks(&mut self, done: impl Fn(&PsLive) -> bool, what: &str) {
        for _ in 0..900 { self.p.bn1_tick(0); self.p.sr1_tick(0); if done(&self.p) { self.drain(); return; } std::thread::sleep(Duration::from_millis(10)); }
        panic!("{what}");
    }
    /// the part on in log, SEER's core up, a list
    pub fn on(&mut self, more: &str) {
        self.keys(&format!(r#""sr1": "log", "sr1_need": "both"{}{more}"#, if more.is_empty() { "" } else { ", " }));
        self.ticks(|p| p.sr1.core.is_some(), "SEER's core did not come up");
        self.list();
    }
    /// ... then live, on a model that is dated now
    pub fn live(&mut self, more: &str) {
        let m = if more.is_empty() { String::new() } else { format!(", {more}") };
        self.on(more);
        self.fresh();
        self.keys(&format!(r#""sr1": "live"{m}"#));
        assert_eq!((self.p.sr1_mode(), self.p.sr1.b.hold), (M3::Live, None));
    }
    pub fn fresh(&mut self) { self.p.sr1.b.date = Some((now_s(), "made")); self.p.b93_hold(true); self.drain(); }
    pub fn list(&mut self) {
        let made = arbx::feeds::clock::now_ns() / 1_000_000_000;
        self.p.rec91_list_set(Ok(List { m: [(rt::head(&R1), 0.010), (rt::head(&R2), 0.007)].into_iter().collect(), made, to_slot: self.p.sh.cur_slot() }));
        self.tries(&[0xEE; 32], 1, R1, Kind::Noop); self.p.rec91_drain(); self.drain();
    }
    pub fn tx(&mut self, slot: u64, idx: u64, trades: Vec<TradeEvent>, creates: Vec<CreateEvent>) {
        let mut sig = [0u8; 64]; sig[..8].copy_from_slice(&slot.to_be_bytes()); sig[8..16].copy_from_slice(&idx.to_be_bytes()); sig[16] = 0x93;
        if let Some(m) = trades.first().map(|t| t.mint).or_else(|| creates.first().map(|c| c.mint)) { sig[17..49].copy_from_slice(&m); }
        self.tx_sig(slot, idx, sig, [0x77; 32], trades, creates);
    }
    pub fn tx_sig(&mut self, slot: u64, idx: u64, sig: [u8; 64], payer: Pk, trades: Vec<TradeEvent>, creates: Vec<CreateEvent>) {
        let x = arbx::feeds::ExecInfo { index: idx, fee: 5_000, ok: true, trades, creates, mayhem: false };
        let a = arbx::feeds::Arrival { feed: 0, slot, t_rx: slot * 1_000_000 + idx, t_decoded: slot * 1_000_000 + idx, executed: Some(true),
            tx: arbx::tx::Tx { sig, keys: vec![payer], ..Default::default() }, poh: None, raw: arbx::feeds::RawTx::None, exec: Some(Arc::new(x.clone())) };
        let ls = self.launches.clone();
        self.p.on_arrival(&a, slot);
        self.p.on_exec(&a, &x, slot, move |m: &Pk| ls.get(m).cloned(), &|_| false, None);
        self.drain();
    }
    pub fn attempt(&mut self, w: u64, mint: Pk, slot: u64) -> [u8; 64] {
        self.seq += 1;
        let mut sg = [0u8; 64]; sg[..8].copy_from_slice(&self.seq.to_be_bytes()); sg[8] = 0x93; sg[9] = 0xA7;
        self.atx.send(Att { sp: None, w, n: self.seq as u32, mint, sig: sg, tag: pl::PS_TAG | (0xD93A << 32) | self.seq, path: "helius-ps".into(), client: "JitoLabs".into(), slot, deadline: slot + 1,
            lim: 1.0, min_out: 1, p_sign: 1.0, sign_pos: (slot, 0, 0), t_send: slot * 1_000_000, roles: pl::Roles { guard: Some(2), ata: Some(3), buy: Some(5), tip: Some(6) },
            tip: 200_000, wst: "written", ob6: 0.0, grd: pslive::Grd::default(), fa: None, bd: None, x46: Default::default(), rf: None, rg: None, rv7: None }).unwrap();
        self.p.drain_atts();
        sg
    }
    pub fn fill(&mut self, tk: &mut Tk, sig: [u8; 64], slot: u64, idx: u64, sol: u64) -> TradeEvent { let e = tk.buy(USER, sol); self.tx_sig(slot, idx, sig, USER, vec![e.clone()], vec![]); e }
    pub fn drain(&mut self) {
        for o in self.orx.try_iter() { match o { POut::Rec(v) => self.recs.push(v), POut::Line(l) => self.lines.push(l) } }
        self.cmds.extend(self.p.take_cmds());
    }
    pub fn ev(&self, k: &str) -> Vec<serde_json::Value> { self.recs.iter().filter(|r| r["ev"] == k).cloned().collect() }
    pub fn evm(&self, k: &str, m: &Pk) -> Vec<serde_json::Value> { self.recs.iter().filter(|r| r["ev"] == k && r["mint"] == b58(m).as_str()).cloned().collect() }
    pub fn last(&self, k: &str, m: &Pk) -> serde_json::Value { self.evm(k, m).pop().unwrap_or_default() }
    pub fn token(&mut self, k: u8, s0: u64, ins: &[(Pk, f64)]) -> Tk {
        let mut tk = Tk::new(k);
        self.launches.insert(tk.mint, tk.launch.clone());
        let dev = tk.buy(CREATOR, S / 2);
        self.tx(s0, 1, vec![dev], vec![tk.create()]);
        for (n, (w, x)) in ins.iter().enumerate() { let e = tk.buy_tok(*w, pct(*x)); self.tx(s0, 2 + n as u64, vec![e], vec![]); }
        tk
    }
    pub fn clock(&mut self, z: &mut Tk, from: u64, to: u64) { for s in from..=to { let e = z.buy([0x2F; 32], 1_000_000); self.tx(s, 900, vec![e], vec![]); } }
    pub fn tries(&mut self, mint: &Pk, slot: u64, payer: Pk, kind: Kind) { self.rtx.send(RecTx { slot, idx: 1, t_rx: arbx::feeds::clock::now_ns(), kind, payer: rt::head(&payer), keys: vec![payer, *mint, [0x0C; 32]] }).unwrap(); }
    /// both listed rivals try `mint` in `slot`: slot + 2 is record-on
    pub fn both(&mut self, mint: &Pk, slot: u64) { self.tries(mint, slot, R1, Kind::Early); self.tries(mint, slot, R2, Kind::Buy); }
    /// SEER says `score` of the token's state at the end of (traded) slot `s`
    pub fn say(&mut self, mint: &Pk, s: u64, score: f64) { assert!(self.p.sr1.core.as_ref().unwrap().decs.is_some(), "the part takes SEER's decisions"); self.p.sr1.b.t_say.push(sr::Dec { mint: *mint, slot: s, score }); }
    pub fn yes(&mut self, mint: &Pk, s: u64) { self.say(mint, s, 0.01); }
    pub fn core(&self) -> &Core { self.p.sr1.b.core.as_ref().expect("the part runs") }
    pub fn x(&self) -> &x90::XArm { &self.p.x90.arms[SR1] }
    /// may a try of window `w` go out in slot `s`
    pub fn may(&self, w: u64, s: u64) -> bool { send_no(&self.p.sh.f47.both, w, s, x90::get(w)).is_none() }
}
impl Drop for Ctx { fn drop(&mut self) { let _ = std::fs::remove_file(&self.pre); } }
pub fn sold(c: Option<u64>, sigs: &[&str], qty: u64) -> SellOut {
    SellOut { sold_at: c, sigs: sigs.iter().map(|s| (s.to_string(), true, 1_200_000)).collect(), last: None, attempts: sigs.len() as u32, last_qty: (qty, true), first_send_us: None }
}

#[test]
fn dip93_ctl_parse_and_defaults() {
    let c = parse(r#"{"sr1": "live", "sr1_need": "both", "sr1_allow_single": false, "sr1_rec_w2": 1.5, "sr1_rec_min": 0.02758, "sr1_rec_max_slots": 100, "sr1_rec_idle_slots": 90, "sr1_rec_max_vsol": 100,
        "sr1_land_slots": 2, "sr1_model_max_age_h": 30, "sr1_kill_fills": 40, "sr1_kill_avg": -0.002, "sr1_kill_prev": [12.5, 0.2, 0.3, 0.05, 400], "sr1_thr": 0.0003206, "sr1_log_thr": 0.0003206}"#).unwrap();
    assert!(c.any && c.errs.is_empty() && c.mode == Kv::Val(M3::Live), "{:?}", c.errs);
    assert!(any_key(&c.vals) && !any_key(&parse(r#"{"sr1": "log", "sr1_thr": 0.001, "sr1_size": 0.3}"#).unwrap().vals));
    for (j, k) in [(r#"{"sr1_need": "model"}"#, K_NEED), (r#"{"sr1_allow_single": "yes"}"#, K_SINGLE), (r#"{"sr1_rec_w2": -1}"#, K_W2), (r#"{"sr1_rec_min": "x"}"#, K_RMIN), (r#"{"sr1_rec_max_slots": 0}"#, K_RMAX),
        (r#"{"sr1_rec_idle_slots": 0}"#, K_IDLE), (r#"{"sr1_rec_max_vsol": 200}"#, K_RVS), (r#"{"sr1_land_slots": 0}"#, K_LAND), (r#"{"sr1_model_max_age_h": 0}"#, K_AGE), (r#"{"sr1_kill_fills": 0}"#, K_KN), (r#"{"sr1_kill_avg": "x"}"#, K_KM),
        (r#"{"sr1_kill_prev": [1, 2, 3]}"#, K_KP), (r#"{"sr1_kill_prev": [-1, 0, 0, 0, 0]}"#, K_KP), (r#"{"sr1_ned": "both"}"#, "sr1_ned")] {
        let c = parse(j).unwrap();
        assert!(c.any && c.errs.len() == 1 && c.errs[0].0 == k, "{j}: {:?}", c.errs);
    }
    let k = xkeys();
    assert_eq!((k.cap, k.limit, k.size, k.k, k.max_windows, k.cooldown, k.exit_slots, k.exit_ms, k.max_vsol, k.max_age), (3, 0.12, 490_000_000, None, 4, 2, None, None, None, None));
    assert_eq!((k.bd_run, k.rg_run, k.max_fills, k.fee_cap, k.loss_cap, MAX_AGE_H), (false, false, 80, 300_000_000, 500_000_000, 36.0));
}

/// the sender's view: every other window passes; SEER's only in approved slots, with their numbers; the ended ones by name, for every arm
#[test]
fn dip93_send_no() {
    let g = BothSh::default();
    let (sx, bx) = (x90::XW { arm: SR1 as u8, drop: 0.12, bd_run: false, rg_run: false }, x90::XW { arm: x90::BN1 as u8, drop: 0.12, bd_run: false, rg_run: false });
    assert_eq!((send_no(&g, 5, 100, None), send_no(&g, 5, 100, Some(bx)), send_no(&g, 5, 100, Some(sx))), (None, None, Some(SK_OFF)), "a re-arm window, BOUNCER's, SEER's without an approval");
    g.put(5);
    let a = g.get(5).unwrap();
    let n = |s: u64| No { slot: s, st: s - 2, score: 0.0012, r2: 0.01, r5: f64::NAN, str_: 0.04, cls: Cls::Rec, dec: s - 1 };
    a.approve(&n(100)); a.approve(&n(101));
    assert_eq!([99, 100, 101, 102].map(|s| send_no(&g, 5, s, Some(sx)).is_none()), [false, true, true, false]);
    let x = a.get(100).unwrap();
    assert!((x.slot, x.st, x.score, x.r2, x.str_, x.cls, x.dec) == (100, 98, 0.0012, 0.01, 0.04, Cls::Rec, 99) && x.r5.is_nan() && a.get(99).is_none());
    let mut r = serde_json::json!({});
    att_rec(&g, &mut r, 5, 101); assert_eq!((r["sr1"]["cls"].as_str(), r["sr1"]["score"].as_f64(), r["sr1"]["str"].as_f64(), r["sr1"]["r5"].is_null()), (Some("rec"), Some(0.0012), Some(0.04), true));
    let mut r = serde_json::json!({}); att_rec(&g, &mut r, 6, 101); assert!(r.get("sr1").is_none(), "another arm's window");
    a.approve(&n(108)); assert!(!a.ok(100) && a.ok(108), "the ring's cell went to slot 108");
    // the end: the ring first, then the registry forgets it (None), the approvals close
    g.ended_put(5); g.close(5);
    assert_eq!((send_no(&g, 5, 108, Some(sx)), send_no(&g, 5, 108, None), send_no(&g, 6, 108, None)), (Some(SK_OFF), Some(SK_OFF), None), "SEER's ended one is closed here, whatever the registry says");
    g.ended_put(3);
    assert_eq!((send_no(&g, 3, 108, Some(bx)), send_no(&g, 3, 108, None)), (None, Some(SK_ENDED)), "BOUNCER's: by the list of the ended, once the registry forgot it");
    assert_eq!((g.off.load(Ordering::Relaxed), g.late.load(Ordering::Relaxed)), (5, 1));
    // the ring keeps the last 64; a live window's approvals outlive the pruning of the closed ones
    g.put(6);
    for id in 7..200 { g.put(id); g.ended_put(id); g.close(id); }
    assert!(!g.has_ended(5) && !g.has_ended(3) && g.has_ended(199) && g.has_ended(136) && !g.has_ended(135));
    let w = g.wins.read().unwrap();
    assert!(w.len() == ENDED && w.contains_key(&6) && !w.contains_key(&7));
}

/// a model file's date: "trained_to"; else the oldest of "made" / the mtime and the end of the newest training tape
#[test]
fn dip93_model_date() {
    let j = |s: &str| serde_json::from_str::<serde_json::Value>(s).unwrap();
    // 24 Dec 2026 00:00 UTC
    let d24 = 1_798_070_400.0;
    assert_eq!((when(&j("\"run_20261224_0345\"")), when(&j("\"2026-12-24T03:45:10Z\"")), when(&j("\"2026-12-24 03:45\"")), when(&j("1798070400"))), (Some(d24 + 13_500.0), Some(d24 + 13_510.0), Some(d24 + 13_500.0), Some(d24)));
    for bad in ["\"yesterday\"", "\"run_2026\"", "\"2026-13-24T03:45Z\"", "409000000", "true", "\"2026-12-24T03\"", "\"2026/12/24 03:45\""] { assert_eq!(when(&j(bad)), None, "{bad}"); }
    // the daily job's file today: no date of its own: the end of its newest tape (23 Dec 03:50 + 24 h), not the copy's mtime
    let t = "\"training\": \"run_20261129_2350 .. run_20261223_0350\"";
    assert_eq!(model_date(&j(&format!("{{{t}}}")), Some(d24 + 40_000.0)), Some((d24 + 13_800.0, "training")));
    assert_eq!(model_date(&j(&format!("{{{t}}}")), Some(d24)), Some((d24, "mtime")), "the file is older than its tape's end");
    assert_eq!(model_date(&j(&format!("{{{t}, \"made\": 1798100000}}")), Some(1.9e9)), Some((d24 + 13_800.0, "training")));
    assert_eq!(model_date(&j(&format!("{{{t}, \"made\": 1798070401}}")), Some(1.9e9)), Some((d24 + 1.0, "made")));
    assert_eq!(model_date(&j(&format!("{{{t}, \"trained_to\": \"run_20261224_0345\"}}")), None), Some((d24 + 13_500.0, "trained_to")));
    assert_eq!((model_date(&j("{}"), Some(5.0)), model_date(&j("{}"), None)), (Some((5.0, "mtime")), None));
    assert_eq!((model_date(&j("{\"trained_to\": \"soon\"}"), Some(1.8e9)), model_date(&j("{\"made\": 12}"), Some(1.8e9))), (None, None), "a date that is no time: no date (live is held)");
}

/// absent / plain log: dip92's SEER (no tap, no key, its size); the part comes on with one of its keys or with live; the first-read hold; the
/// refusals; dip91's tap runs for BOTH or RECON; off
#[test]
fn dip93_when_it_runs_hold_refusals_and_the_tap() {
    let _acct = ACCT_TESTS.lock().unwrap_or_else(|e| e.into_inner());
    let mut c = Ctx::new("a", &RE_ON);
    c.keys(r#""sr1": "off", "sr1_need": "seer", "sr1_allow_single": true"#);
    assert!(!c.p.sr1.used && !c.p.sr1.b.on && c.lines.is_empty() && c.recs.iter().all(|r| r["ev"] == "presend_live_filter_state"), "{:?} {:?}", c.recs, c.lines);
    assert!( c.p.sr1.b.core.is_none() && !c.p.bh90.rec.tap && !c.p.bh90.force);
    c.keys(r#""sr1": "log""#);
    assert!(!c.p.sr1.b.on && c.p.sr1.b.core.is_none() && !c.p.bh90.rec.tap && c.x().k == XKeys::defaults(3) && c.p.sr1_state().get(K_NEED).is_none(), "plain log is dip92's");
    c.keys(r#""sr1": "log", "sr1_need": "both""#);
    assert!(c.p.sr1.b.on && c.p.sr1.b.core.is_some() && c.p.bh90.rec.tap && c.p.bh90.force && !c.p.bh90.rec.on && c.x().k == xkeys());
    let ch = c.ev("presend_live_ledger_mode").pop().unwrap();
    assert_eq!((ch["dip90"][K_NEED].as_str(), ch["dip90"]["sr1_size"].as_f64(), ch["was"]["dip90"]["sr1_size"].as_f64(), ch["dip90"][K_RMIN].as_f64()), (Some("both"), Some(0.49), Some(0.25), Some(0.026)));
    // the part stays while SEER runs, also when its key goes; a refused value keeps the old one
    c.keys(r#""sr1": "log", "sr1_rec_min": 0.03"#); assert_eq!((c.p.sr1.b.p.rec_min, c.core().p.rec_min), (0.03, 0.03));
    c.keys(r#""sr1": "log", "sr1_rec_min": -3, "sr1_max_age": 5"#); assert_eq!((c.p.sr1.b.p.rec_min, c.x().k.max_age, c.p.sr1.ctl_errors), (0.03, None, 2));
    c.keys(r#""sr1": "log""#); assert!(c.p.sr1.b.on && c.p.sr1.b.p.rec_min == 0.026 && c.x().k.size == 490_000_000);
    // RECON beside it: the tap stays until the last of them goes
    c.rkeys(r#""rec1": "log""#); c.keys(r#""sr1": "off""#);
    assert!(c.p.bh90.rec.tap && c.p.bh90.force && c.p.sr1.b.core.is_none() && !c.p.sr1.b.on);
    c.keys(r#""sr1": "log", "sr1_need": "both""#); c.rkeys(r#""rec1": "off""#);
    assert!(c.p.bh90.rec.tap && c.p.bh90.force, "BOTH still needs it");
    c.keys(r#""sr1": "off""#);
    assert!(!c.p.bh90.rec.tap && !c.p.bh90.force && c.p.bh90.rec.book.is_none());
    // LIVE at the run's first read: HELD at log until the key reads something else
    let mut c = Ctx::new("b", &RE_ON);
    c.keys(r#""sr1": "live""#);
    assert_eq!((c.p.sr1_mode(), c.x().held, c.p.sr1.b.on), (M3::Log, true, true));
    assert!(c.ev("presend_live_ledger_mode").iter().any(|r| r["err"] == "held" && r["key"] == "sr1") && c.lines.iter().any(|l| l.contains("dip93: \"sr1\" is HELD")));
    c.keys(r#""sr1": "live""#); assert_eq!(c.p.sr1_mode(), M3::Log);
    c.keys(r#""sr1": "log""#); c.keys(r#""sr1": "live""#); assert_eq!((c.p.sr1_mode(), c.x().held), (M3::Live, false));
    // ONE RULE ALONE: refused in live without the second key; allowed in log
    for need in ["seer", "rec"] {
        c.keys(&format!(r#""sr1": "live", "sr1_need": "{need}""#));
        assert_eq!((c.p.sr1_mode(), c.p.sr1.b.p.need.s()), (M3::Log, need));
        assert!(c.ev("presend_live_ledger_mode").iter().any(|r| r["ok"] == false && r["err"].as_str().is_some_and(|e| e.contains(need) && e.contains(K_SINGLE))));
        c.keys(&format!(r#""sr1": "live", "sr1_need": "{need}", "sr1_allow_single": true"#)); assert_eq!(c.p.sr1_mode(), M3::Live);
    }
    // no re-arm path: refused
    let mut c = Ctx::new("c", &[]);
    c.keys(r#""sr1": "log""#); c.keys(r#""sr1": "live""#);
    assert!(c.p.sr1_mode() == M3::Log && c.p.sr1.live_refused == 1 && c.ev("presend_live_ledger_mode").iter().any(|r| r["err"].as_str().is_some_and(|e| e.contains("--presend-live-rearm on"))));
}

/// THE GOLDEN: absent, off + every key = dip92's digest; log with the part, a held live, both with RECON in log beside them = the same digest
/// once their own records / lines / state parts are cut
#[test]
fn dip93_golden_absent_off_log_and_held() {
    let _acct = ACCT_TESTS.lock().unwrap_or_else(|e| e.into_inner());
    arbx::feeds::own_fail_watch([0x5Au8; 32]);
    let rt = tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap();
    let _g2 = rt.enter();
    let pre = pre_file("gold");
    let with = |x: &str| format!("{}, {x}}}", CTL_R124ISH.trim_end().trim_end_matches('}'));
    let (d0, n0, arms0, fills0) = ra_digest(&golden_ra_lines(CTL_R124ISH).expect("testdata/presend_parity.json"));
    assert_eq!(d0, DIP63_GOLDEN_RA, "no key: dip92 byte for byte");
    let all = r#""sr1_need": "both", "sr1_allow_single": true, "sr1_rec_w2": 2.0, "sr1_rec_min": 0.026, "sr1_rec_max_slots": 120, "sr1_rec_idle_slots": 150, "sr1_rec_max_vsol": 114.5, "sr1_land_slots": 3, "sr1_model_max_age_h": 36,
        "sr1_kill_fills": 45, "sr1_kill_avg": -0.004, "sr1_kill_prev": [12.5, 0.21, 0.34, 0.052, 480]"#;
    assert_eq!(all.matches("\"sr1_").count(), KEYS.len(), "the golden names every key of the part");
    let named = parse(&format!("{{{all}}}")).unwrap();
    assert!(named.errs.is_empty() && KEYS.iter().all(|k| named.vals.iter().any(|(n, v)| n == k && matches!(v, Kv::Val(_)))), "... each with a valid value: {:?}", named.errs);
    let (d, n, ..) = ra_digest(&golden_ra_lines(&with(&format!(r#""sr1": "off", {all}"#))).unwrap());
    assert_eq!((d.as_str(), n), (DIP63_GOLDEN_RA, n0), "off with every key: nothing written");
    let base = format!(r#""sr1_preload": "{pre}", "rec_preload": "/nonexistent/rec_list.json""#);
    for keys in [format!(r#""sr1": "log", {all}, {base}"#), format!(r#""sr1": "live", {base}"#), format!(r#""sr1": "live", {all}, {base}, "rec1": "log""#)] {
        let mut own = 0usize;
        let ps: Vec<(u8, Vec<String>)> = golden_ra_lines(&with(&keys)).unwrap().iter().map(|(t, lines)| (*t, lines.iter().filter_map(|l| {
            if let Some(j) = l.strip_prefix("R ") {
                let v: serde_json::Value = serde_json::from_str(j).unwrap();
                assert!(v["kind"] != "sr1" && v["kind"] != "rec1", "nothing on the machinery: {j}");
                if v["ev"].as_str().is_some_and(|e| e.starts_with("sr1_") || e.starts_with("rec1_") || e.starts_with("rec_")) || ["dip90", "dip91", "dip92"].iter().any(|k| v.get(k).is_some()) { own += 1; return None; }
                Some(l.clone())
            } else if let Some(j) = l.strip_prefix("F ") {
                let mut x = j.to_string();
                for k in ["dip91_rec", "dip92_recon", "dip90_seer"] { x = cut_key(&x, k).unwrap_or(x); }
                Some(format!("F {x}"))
            } else if l.starts_with("L ") {
                if ["LEDGER MODES dip90", "LEDGER MODES dip91", "LEDGER MODES dip92", "LEDGER MODES dip93"].iter().any(|k| l.contains(k))
                    || ["L SR1 status", "L BOTH status", "L REC1 status", "L REC status", "L   REC ", "L   SEER", "L   BOTH"].iter().any(|k| l.starts_with(k)) { own += 1; return None; }
                let mut x = l.clone();
                if let Some(i) = x.find(" | SR1 ") { let rest = x[i + 3..].find(" | ").map(|k| x[i + 3 + k..].to_string()).unwrap_or_default(); x = format!("{}{rest}", &x[..i]); }
                Some(x)
            } else { Some(l.clone()) }
        }).collect())).collect();
        let (d, n, arms, fills) = ra_digest(&ps);
        eprintln!("dip93 golden, {}: {n} lines after the cut ({own} own records / lines out; {arms} re-arm arms, {fills} re-arm fills), sha256 {d}", &keys[..60.min(keys.len())]);
        assert!(own >= 2 && (arms, fills) == (arms0, fills0));
        assert_eq!(d, DIP63_GOLDEN_RA, "{keys} must not change any other record");
    }
    let _ = std::fs::remove_file(&pre);
}

/// LOG: SEER's decision and the listed tries -> the slots, the run and its record; the classes; what keeps a slot from being used; fail closed
#[test]
fn dip93_log_end_to_end() {
    let _acct = ACCT_TESTS.lock().unwrap_or_else(|e| e.into_inner());
    let mut c = Ctx::new("log", &RE_ON);
    c.on(r#""sr1_rec_max_slots": 6"#);
    let mut z = c.token(90, 1000, &[]);
    let t1 = c.token(1, 1000, &[(G, 3.0)]);
    // SEER ON at the end of slot 1010 rules slots 1012..1014; rivals in slot 1010 (strength 0.051) and 1011: record-on in 1012 and 1013
    c.clock(&mut z, 1010, 1010);
    c.both(&t1.mint, 1010); c.yes(&t1.mint, 1010);
    c.clock(&mut z, 1011, 1011);
    let a = c.last("sr1_both_arm", &t1.mint);
    assert_eq!((a["lo"].as_u64(), a["mode"].as_str(), a["cls"].as_str(), a["st"].as_u64(), a["score"].as_f64(), a["r2"].as_f64(), a["r5"].as_f64(), a["str"].as_f64()), (Some(1012), Some("log"), Some("both"), Some(1010), Some(0.01), Some(0.017), Some(0.017), Some(0.051)));
    assert_eq!((a["w"].is_null(), a["age"].as_u64(), a["size"].as_u64(), a["limit"].as_f64(), a["need"].as_str(), a["rec_slots"].as_u64()), (true, Some(12), Some(490_000_000), Some(0.12), Some("both"), Some(1)));
    c.both(&t1.mint, 1011);
    c.clock(&mut z, 1012, 1013);
    assert!(c.evm("sr1_both_window_end", &t1.mint).is_empty(), "slot 1013 is still running");
    // slot 1012 had no rival: 1014 is SEER's alone
    c.clock(&mut z, 1014, 1014);
    let e = c.last("sr1_both_window_end", &t1.mint);
    assert_eq!((e["lo"].as_u64(), e["hi"].as_u64(), e["why"].as_str(), e["w"].is_null(), e["k"].as_u64(), e["size"].as_u64(), e["drop"].as_f64(), e["cls"]["both"].as_u64()), (Some(1012), Some(1013), Some("off"), true, Some(c.p.cfg.k), Some(490_000_000), Some(0.12), Some(2)));
    assert_eq!(e["slots"], serde_json::json!([[1012, 0.01, 0.017, 0.017, "both", 1011], [1013, 0.01, 0.017, 0.034, "both", 1012]]), "each slot: SEER's score, REC2, REC5, the class, the clock it was decided at");
    assert_eq!(e["kill"], serde_json::json!({"n": 60, "mark": 0.01, "prev": [0.0, 0.0, 0.0, 0.0, 0.0]}), "the paper takes the kill mark from here");
    assert!(ps70_paper::wanted("sr1_both_window_end") && !ps70_paper::wanted("sr1_both_arm"), "the common paper reads the run's end");
    assert_eq!((c.core().n.slots, c.p.armed.contains_key(&t1.mint), c.x().n.live_arms), ([2, 1, 0], false, 0), "log: nothing armed");
    // the token's next traded slot says no: its landing slots end there, whatever the rivals do (a record-only slot)
    c.yes(&t1.mint, 1020); c.clock(&mut z, 1021, 1021);
    c.both(&t1.mint, 1021); c.say(&t1.mint, 1021, f64::NAN); c.clock(&mut z, 1022, 1023);
    assert_eq!((c.evm("sr1_both_arm", &t1.mint).len(), c.core().n.slots), (1, [2, 2, 1]), "1022 is SEER's alone, 1023 the rivals' alone");
    // a LATE try (slot 1031's, in only after slot 1032 began) still counts at the second look
    c.yes(&t1.mint, 1031); c.clock(&mut z, 1032, 1032); c.both(&t1.mint, 1031); c.clock(&mut z, 1033, 1033);
    assert_eq!((c.last("sr1_both_arm", &t1.mint)["lo"].as_u64(), c.last("sr1_both_arm", &t1.mint)["dec_slot"].as_u64(), c.p.sr1.b.n.lead), (Some(1033), Some(1033), [2, 1]), "decided in the slot itself");
    // FAIL CLOSED: the tap goes silent: SEER's word alone opens nothing, and it is said once
    c.p.sh.f47.rec.last_ns.store(1, Ordering::Relaxed);
    let arms = c.p.sr1.b.n.arms;
    c.yes(&t1.mint, 1040); c.clock(&mut z, 1041, 1043);
    let sk = c.last("sr1_both_skip", &t1.mint);
    assert_eq!((c.p.sr1.b.n.arms, sk["why"].as_str(), sk["r2"].is_null(), sk["score"].as_f64(), c.p.sr1.b.n.skips.get("rec_closed")), (arms, Some("rec_closed"), true, Some(0.01), Some(&1)));
    c.list();
    // a token a T2 window holds is left alone, said once; a T2 window ARMING ends the would-run
    let mut t2 = c.token(2, 1050, &[(G, 3.0)]);
    let e = t2.buy_tok(X, pct(6.0)); c.tx(1052, 5, vec![e], vec![]);
    let wt = c.p.armed[&t2.mint];
    c.yes(&t2.mint, 1053); c.both(&t2.mint, 1053); c.clock(&mut z, 1054, 1055);
    let sk = c.evm("sr1_both_skip", &t2.mint);
    assert_eq!((sk.len(), sk[0]["why"].as_str(), sk[0]["detail"].as_str(), c.core().used(&t2.mint), c.p.armed[&t2.mint]), (1, Some("overlap_armed"), Some("t2"), 0, wt));
    let mut t3 = c.token(3, 1060, &[(G, 3.0)]);
    c.yes(&t3.mint, 1061); c.both(&t3.mint, 1061); c.clock(&mut z, 1062, 1063);
    assert!(c.core().run(&t3.mint).is_some());
    let e = t3.buy_tok(X, pct(6.0)); c.tx(1063, 905, vec![e], vec![]);
    let e = c.last("sr1_both_window_end", &t3.mint);
    assert_eq!((e["why"].as_str(), e["lo"].as_u64(), e["hi"].as_u64()), (Some("superseded"), Some(1063), Some(1063)));
    // the token's count of record-on slots (6 here)
    let t4 = c.token(4, 1070, &[]);
    for s in 1071..=1080 { c.both(&t4.mint, s); c.yes(&t4.mint, s); c.clock(&mut z, s + 1, s + 1); }
    assert_eq!((c.core().used(&t4.mint), c.last("sr1_both_skip", &t4.mint)["why"].as_str()), (6, Some("rec_max_slots")));
    // the status, the run's end: the totals by class
    c.p.sr1.b.last_status = None; c.p.sr1_tick(0); c.drain();
    let st = c.ev("sr1_both_status").pop().unwrap();
    assert!(st["by"]["both"]["used"].as_u64() == Some(c.core().n.used) && st["by"]["seer"]["slots"].as_u64().unwrap() > 0 && st["by"]["rec"]["slots"].as_u64().unwrap() > 0 && st["hold"] == "model_no_date", "{st}");
    assert!(c.lines.iter().any(|l| l.starts_with("BOTH status: LOG") && l.contains("held back: model_no_date")));
    let fin = c.p.finish(1100, None);
    assert_eq!((fin["dip90_seer"]["both"]["need"].as_str(), fin["dip90_seer"]["both"]["windows"].as_u64(), fin["dip90_seer"]["both"]["open"].as_u64()), (Some("both"), Some(c.p.sr1.b.n.arms), Some(0)));
}

/// LIVE: the window and its approved slots with their numbers; a try, the fill, the position on the re-arm path, the result; every record says
/// the slot's numbers; the totals by class; the cooldown; the loss budget
#[test]
fn dip93_live_window_fill_realized_and_budget() {
    let _acct = ACCT_TESTS.lock().unwrap_or_else(|e| e.into_inner());
    arbx::feeds::own_fail_watch(USER);
    let inflight0 = ACCT.inflight.load(Ordering::SeqCst);
    let mut c = Ctx::new("live", &RE_ON);
    c.live(r#""sr1_loss_cap": 0.05"#);
    let mut z = c.token(90, 1000, &[]);
    let mut tk = c.token(1, 1004, &[(G, 3.0), (X, 5.5)]);
    c.clock(&mut z, 1010, 1010);
    c.both(&tk.mint, 1010); c.yes(&tk.mint, 1010);
    c.clock(&mut z, 1011, 1011);
    let w = *c.p.armed.get(&tk.mint).unwrap_or_else(|| panic!("armed before slot 1012 begins: {:?} {:?}", c.recs, c.core().n));
    assert!(c.p.rearm_w(w) && c.p.x90_arm_of(w) == Some(SR1));
    {
        let g = c.p.sh.wins.lock().unwrap();
        let sw = g.iter().find(|s| s.id == w).unwrap();
        assert_eq!((sw.spend, sw.rearm, sw.en_slot, sw.vsol, sw.vtok), (490_000_000, true, 1015, tk.v, tk.t));
        assert_eq!((x90::get(w), att_drop(sw, &c.p.cfg)), (Some(x90::XW { arm: SR1 as u8, drop: 0.12, bd_run: false, rg_run: false }), 0.12));
    }
    assert_eq!([1011, 1012, 1013].map(|s| c.may(w, s)), [false, true, false], "only the approved slot");
    let arm = c.ev("presend_live_arm").pop().unwrap();
    assert_eq!((arm["kind"].as_str(), arm["spend"].as_u64(), arm["slot"].as_u64(), arm["score"].as_f64(), arm["str"].as_f64(), arm["cls"].as_str()), (Some("sr1"), Some(490_000_000), Some(1012), Some(0.01), Some(0.051), Some("both")));
    assert_eq!(c.last("sr1_both_arm", &tk.mint)["w"].as_u64(), Some(w));
    // SEER speaks again (another score) and the rivals stay: slot 1013 and 1014 join the SAME window, its last slot moves
    c.both(&tk.mint, 1011); c.clock(&mut z, 1012, 1012);
    c.both(&tk.mint, 1012); c.say(&tk.mint, 1012, 0.02); c.clock(&mut z, 1013, 1013);
    assert_eq!((c.p.armed[&tk.mint], c.may(w, 1013), c.may(w, 1014), c.p.wins[&w].en_slot, c.p.sr1.b.n.arms, c.x().n.live_arms), (w, true, true, 1017, 1, 1));
    // the attempt record of the sender: the numbers of its slot
    let mut r = serde_json::json!({}); att_rec(&c.p.sh.f47.both, &mut r, w, 1014);
    assert_eq!((r["sr1"]["score"].as_f64(), r["sr1"]["st"].as_u64(), r["sr1"]["r5"].as_f64()), (Some(0.02), Some(1012), Some(0.051)));
    // a failed try and a filling one of slot 1014
    c.attempt(w, tk.mint, 1012);
    c.p.b93_failed(w, 1012, 90_000, (1013, Some(44)));
    let sig = c.attempt(w, tk.mint, 1014);
    let d = tk.sell_tok(X, pct(5.5)); c.tx(1014, 7, vec![d], vec![]);
    let f = c.fill(&mut tk, sig, 1014, 9, 480_000_000);
    let pos = &c.p.pos[&tk.mint];
    assert_eq!((pos.spend, pos.rearm, pos.tokens, pos.w), (490_000_000, true, f.tok, w));
    let fill = c.ev("presend_live_fill").pop().unwrap();
    assert_eq!((fill["kind"].as_str(), fill["sr1"]["slot"].as_u64(), fill["sr1"]["score"].as_f64(), fill["sr1"]["r5"].as_f64(), fill["sr1"]["cls"].as_str(), fill["sr1"]["dec_slot"].as_u64()), (Some("sr1"), Some(1014), Some(0.02), Some(0.051), Some("both"), Some(1013)));
    assert_eq!((fill["sr1"]["late"].as_u64(), c.p.sr1.b.n.late, c.p.sr1.b.n.land_on), (Some(0), [[0, 1, 0, 0], [1, 0, 0, 0]], 2), "the failed one landed a slot late, in a slot that was ON too");
    assert!(fill["behind"].is_object(), "the behind tag is always on for this arm: {fill}");
    let we = c.last("sr1_both_window_end", &tk.mint);
    assert_eq!((we["why"].as_str(), we["lo"].as_u64(), we["hi"].as_u64(), we["w"].as_u64(), we["slots"].as_array().unwrap().len()), (Some("filled"), Some(1012), Some(1014), Some(w), 3));
    assert!(!c.may(w, 1014) && x90::get(w).is_none() && send_no(&c.p.sh.f47.both, w, 1014, None) == Some(SK_OFF) && c.p.sh.f47.both.has_ended(w), "a try taken before the end, asked after it");
    let k = &c.p.sr1.b.n.c[0];
    assert_eq!((k.used, k.tries, k.failed, k.fee_failed, k.fills), (3, 2, 1, 90_000, 1));
    assert_eq!((c.x().n.fills, c.p.st.fills, c.p.rm.as_ref().unwrap().st.fills), (1, 1, 0));
    c.p.sr1_tick(0); c.drain(); assert!(c.ev("sr1_both_land").is_empty(), "its other tries may still land");
    // the cooldown (2 slots behind the fill), then our open position keeps the token out
    c.both(&tk.mint, 1014); c.yes(&tk.mint, 1014); c.clock(&mut z, 1015, 1015);
    assert_eq!(c.last("sr1_both_skip", &tk.mint)["why"], "cooldown");
    c.both(&tk.mint, 1015); c.clock(&mut z, 1016, 1016);
    assert!(["blocked_position", "blocked_ata_open"].contains(&c.last("sr1_both_skip", &tk.mint)["why"].as_str().unwrap()) && !c.p.armed.contains_key(&tk.mint));
    // the RA position's exit; sold, closed, realized with the filling try's numbers
    let ex = c.ev("presend_live_exit").pop().expect("the run's slot timer");
    assert_eq!((ex["kind"].as_str(), ex["w"].as_u64()), (Some("sr1"), Some(w)));
    let Some(Cmd::Sell { pid, .. }) = c.cmds.iter().find(|x| matches!(x, Cmd::Sell { .. })).cloned() else { panic!("{:?}", c.cmds) };
    c.p.on_msg(PsMsg::Sold(tk.mint, pid, 1, sold(Some(1016), &["S1"], f.tok)), &|_| false);
    c.drain();
    let Some(Cmd::Realized { rearm: false, wd: Some((kind, field, tag)), .. }) = c.cmds.iter().find(|x| matches!(x, Cmd::Realized { .. })).cloned() else { panic!("{:?}", c.cmds) };
    assert_eq!((kind, field, tag["score"].as_f64(), tag["str"].as_f64(), tag["slot"].as_u64()), ("sr1", "sr1", Some(0.02), Some(0.085), Some(1014)));
    c.p.x90_rz(w).unwrap().send((w, -60_000_000)).unwrap();
    c.p.sr1_tick(0); c.drain();
    assert_eq!((c.x().n.realized, c.p.sr1.b.n.c[0].realized, c.p.sr1_mode(), c.x().budget), (-60_000_000, -60_000_000, M3::Log, Some("sr1_loss_cap")));
    assert!(c.ev("sr1_budget").len() == 1);
    c.keys(r#""sr1": "live", "sr1_loss_cap": 0.05"#); assert_eq!(c.p.sr1_mode(), M3::Log, "held after a budget");
    c.keys(r#""sr1": "log""#); c.keys(r#""sr1": "live", "sr1_loss_cap": 1.0"#); assert_eq!(c.p.sr1_mode(), M3::Live);
    // the landing record, once nothing more can land
    c.clock(&mut z, 1053, 1053); c.p.sr1_tick(0); c.drain(); assert!(c.ev("sr1_both_land").is_empty());
    c.clock(&mut z, 1054, 1054); c.p.sr1_tick(0); c.drain();
    let l = c.ev("sr1_both_land"); assert_eq!(l.len(), 1); let l = &l[0];
    assert_eq!((l["w"].as_u64(), l["want"].clone(), l["want_n"].as_u64(), l["tries"].as_u64(), l["first_try"].as_u64(), l["first_land"].as_u64(), l["first_late"].as_u64(), l["landed"].as_u64()),
        (Some(w), serde_json::json!([1012, 1014]), Some(3), Some(2), Some(1012), Some(1013), Some(1), Some(2)), "{l}");
    assert_eq!((l["late"].clone(), l["fill"].clone(), l["lands"].clone()), (serde_json::json!([1, 1, 0, 0]), serde_json::json!({"want": 1014, "slot": 1014, "idx": 9, "late": 0}), serde_json::json!([[1012, 1013, 44, "fail"], [1014, 1014, 9, "fill"]])));
    let fin = c.p.finish(1100, None);
    let b = &fin["dip90_seer"]["both"];
    assert_eq!((b["late"].clone(), b["slots_decided"].clone()), (serde_json::json!({"failed": [0, 1, 0, 0], "fills": [1, 0, 0, 0], "first": [0, 1, 0, 0], "on": 2}), serde_json::json!({"ahead": 3, "in_slot": 0})));
    // (the monitor's test takes these records)
    if let Ok(p) = std::env::var("DIP93_RECS_OUT") {
        let mut v = c.recs.clone(); v.push(serde_json::json!({"ev": "run_end", "presend_live": fin}));
        std::fs::write(p, v.iter().map(|r| r.to_string() + "\n").collect::<String>()).unwrap();
    }
    assert_eq!((b["live"]["fills"].as_u64(), b["by"]["both"]["realized"].as_i64(), b["by"]["seer"]["fills"].as_u64(), fin["rearm"]["fills"].as_u64()), (Some(1), Some(-60_000_000), Some(0), Some(0)));
    drop(c);
    assert_eq!(ACCT.inflight.load(Ordering::SeqCst), inflight0);
}

/// LIVE, WHO GOES FIRST: T2 and RA take the token over; then max_windows, the lapse, the fee and fill budgets, the mode, the stop
#[test]
fn dip93_live_priority_caps_lapse_mode() {
    let _acct = ACCT_TESTS.lock().unwrap_or_else(|e| e.into_inner());
    let mut c = Ctx::new("prio", &RE_ON);
    let mut z = c.token(90, 1000, &[]);
    c.live(r#""sr1_max_windows": 2, "sr1_fee_cap": 0.001"#);
    let arm = |c: &mut Ctx, z: &mut Tk, tk: &Tk, s: u64| -> Option<u64> { c.both(&tk.mint, s); c.yes(&tk.mint, s); c.clock(z, s + 1, s + 1); c.p.armed.get(&tk.mint).copied() };
    let why = |c: &Ctx, w: u64| c.ev("presend_live_disarm").into_iter().find(|r| r["w"] == w).map(|r| r["why"].as_str().unwrap_or("").to_string()).unwrap_or_default();
    // a T2 trigger takes it over
    let mut t1 = c.token(1, 1000, &[(G, 3.0)]);
    let w1 = arm(&mut c, &mut z, &t1, 1002).unwrap_or_else(|| panic!("{:?}\n{:?}\n{:?} hold {:?} {:?}", c.recs, c.lines, c.core().n, c.p.sr1.b.hold, c.p.sr1.b.clock));
    let e = t1.buy_tok(X, pct(6.0)); c.tx(1004, 5, vec![e], vec![]);
    let wt = c.p.armed[&t1.mint];
    assert!(wt != w1 && !c.p.rearm_w(wt) && c.p.x90_arm_of(wt).is_none());
    assert_eq!((why(&c, w1).as_str(), c.last("sr1_both_window_end", &t1.mint)["why"].as_str(), c.may(w1, 1004)), ("superseded", Some("superseded"), false));
    assert!(arm(&mut c, &mut z, &t1, 1005) == Some(wt) && c.last("sr1_both_skip", &t1.mint)["detail"] == "t2", "it never takes a T2 window's token");
    // a re-arm window takes it over at dump + 3
    let mut t2 = c.token(2, 1010, &[(G, 8.0), (BAD, 7.0)]);
    let d = t2.sell_tok(BAD, pct(7.0)); c.tx(1012, 5, vec![d], vec![]);
    let w2 = arm(&mut c, &mut z, &t2, 1012).unwrap();
    assert_eq!(c.p.x90_arm_of(w2), Some(SR1));
    c.clock(&mut z, 1014, 1015);
    let wr = c.p.armed[&t2.mint];
    assert!(wr != w2 && c.p.rearm_w(wr) && c.p.x90_arm_of(wr).is_none(), "the re-arm window holds the token");
    // max_windows 2; then "lapsed" 3 slots behind the last approved slot
    let (t4, t5, t6) = (c.token(4, 1030, &[]), c.token(5, 1030, &[]), c.token(6, 1030, &[]));
    for t in [&t4, &t5, &t6] { c.both(&t.mint, 1031); c.yes(&t.mint, 1031); }
    c.clock(&mut z, 1032, 1032);
    assert_eq!([&t4, &t5, &t6].iter().filter(|t| c.p.armed.contains_key(&t.mint)).count(), 2);
    assert_eq!(c.x().n.not_armed.get("max_windows"), Some(&1));
    let w = [&t4, &t5, &t6].iter().find_map(|t| c.p.armed.get(&t.mint)).copied().unwrap();
    c.clock(&mut z, 1033, 1036);
    assert!(c.p.armed.values().any(|x| *x == w) && !c.may(w, 1034), "until slot 1033 + 3, silent behind its last ON slot");
    c.clock(&mut z, 1037, 1037);
    assert_eq!((why(&c, w).as_str(), c.x().by_mint.len()), ("lapsed", 0));
    // the fee budget
    let t7 = c.token(7, 1040, &[]);
    let w7 = arm(&mut c, &mut z, &t7, 1041).unwrap();
    assert!(c.p.x90_failed(w7, 1_100_000));
    c.drain();
    assert_eq!((c.p.sr1_mode(), c.x().budget, c.p.armed.contains_key(&t7.mint)), (M3::Log, Some("sr1_fee_cap"), false));
    // the mode leaving live
    c.keys(r#""sr1": "log""#); c.keys(r#""sr1": "live""#);
    let t8 = c.token(8, 1050, &[]);
    let w8 = arm(&mut c, &mut z, &t8, 1051).unwrap();
    c.keys(r#""sr1": "log""#);
    assert!(!c.p.armed.contains_key(&t8.mint) && why(&c, w8) == "sr1_mode");
    // the fills cap; the stop
    c.keys(r#""sr1": "live", "sr1_max_fills": 1"#);
    c.p.x90.arms[SR1].n.fills = 1; c.p.x90_budget(SR1); c.drain();
    assert_eq!((c.p.sr1_mode(), c.x().budget), (M3::Log, Some("sr1_max_fills")));
    c.keys(r#""sr1": "log""#); c.keys(r#""sr1": "live""#);
    c.p.stop("test_stop"); c.drain();
    let t9 = c.token(9, 1060, &[]);
    assert!(arm(&mut c, &mut z, &t9, 1061).is_none());
    assert_eq!(c.last("sr1_both_skip", &t9.mint)["why"], "stopped");
}

/// NEVER LIVE TOGETHER WITH RECON: BOTH is the one, whichever came first and however the keys are applied; RECON is held at log, said aloud,
/// and never starts by itself; its running live window ends; a late fill of it is still a position that keeps BOTH out
#[test]
fn dip93_recon_and_both_are_never_both_live() {
    let _acct = ACCT_TESTS.lock().unwrap_or_else(|e| e.into_inner());
    arbx::feeds::own_fail_watch(USER);
    let mut c = Ctx::new("one", &RE_ON);
    let mut z = c.token(90, 1000, &[]);
    let (m1, m2) = (|c: &Ctx| c.p.rec1_mode(), |c: &Ctx| c.p.sr1_mode());
    let said = |c: &Ctx| c.recs.iter().filter(|r| r["ev"] == "presend_live_ledger_mode" && r["ok"] == false && r["key"] == "rec1" && r["err"] == ONE).count();
    // RECON live first, with a window and a try in flight
    c.on(""); c.fresh();
    c.rkeys(r#""rec1": "log""#); c.rkeys(r#""rec1": "live""#); c.list();
    assert_eq!((m1(&c), m2(&c)), (M3::Live, M3::Log));
    let mut t1 = c.token(1, 1010, &[(G, 3.0)]);
    c.both(&t1.mint, 1011); c.clock(&mut z, 1012, 1012);
    let r1 = c.p.armed[&t1.mint];
    assert_eq!(c.p.x90_arm_of(r1), Some(REC1));
    let sig = c.attempt(r1, t1.mint, 1013);
    // BOTH is asked live: RECON's live run ends there and then, loud, once
    c.keys(r#""sr1": "live""#);
    assert_eq!((m2(&c), m1(&c), c.p.x90.arms[REC1].held, c.p.x90.arms[REC1].by_mint.len(), c.p.armed.contains_key(&t1.mint), said(&c)), (M3::Live, M3::Log, true, 0, false, 1));
    assert!(c.ev("presend_live_disarm").iter().any(|r| r["w"] == r1 && r["why"] == ONE) && send_no(&c.p.sh.f47.both, r1, 1013, x90::get(r1)) == Some(SK_ENDED), "its window ended, a due try of it is not sent");
    assert!(c.lines.iter().any(|l| l.contains("RECON WAS LIVE AND GOES TO LOG")) && c.lines.iter().any(|l| l.contains("NEVER LIVE TOGETHER")));
    assert_eq!(c.cmds.iter().filter(|x| matches!(x, Cmd::Alert { title, .. } if title.contains("RECON stays log"))).count(), 1);
    // its try is still in flight: BOTH waits; it fills: a position, BOTH stays out
    c.yes(&t1.mint, 1012); c.both(&t1.mint, 1012); c.clock(&mut z, 1013, 1013);
    assert_eq!((c.p.armed.contains_key(&t1.mint), c.last("sr1_both_skip", &t1.mint)["why"].as_str()), (false, Some("blocked_inflight")));
    c.fill(&mut t1, sig, 1013, 950, 100_000_000);
    c.yes(&t1.mint, 1013); c.both(&t1.mint, 1013); c.clock(&mut z, 1014, 1015);
    assert!(c.p.pos.contains_key(&t1.mint) && !c.p.armed.contains_key(&t1.mint), "we hold the token");
    // the key file goes on asking for both: refused again; BOTH back at log alone does not start RECON (held); log, then live does
    c.rkeys(r#""rec1": "live", "sr1": "live""#); assert_eq!((m1(&c), said(&c)), (M3::Log, 2));
    c.keys(r#""sr1": "log""#); c.rkeys(r#""rec1": "live", "sr1": "log""#); assert_eq!((m1(&c), c.p.x90.arms[REC1].held), (M3::Log, true));
    c.rkeys(r#""rec1": "log""#); c.rkeys(r#""rec1": "live""#); assert_eq!(m1(&c), M3::Live);
    // one edit asks for both at once, RECON's keys read first: it never gets live
    c.rkeys(r#""rec1": "log""#); c.rkeys(r#""rec1": "live", "sr1": "live""#); assert_eq!((m1(&c), m2(&c)), (M3::Log, M3::Log));
    c.keys(r#""sr1": "live""#); assert_eq!((m1(&c), m2(&c)), (M3::Log, M3::Live));
    // RECON's keys do not name "sr1" but BOTH is live: refused all the same
    c.rkeys(r#""rec1": "log""#); c.rkeys(r#""rec1": "live""#); assert_eq!((m1(&c), m2(&c)), (M3::Log, M3::Live));
    // the asking counts: a "sr1": "live" that is itself refused keeps RECON at log too
    c.keys(r#""sr1": "log""#); c.rkeys(r#""rec1": "log""#); c.rkeys(r#""rec1": "live""#); assert_eq!(m1(&c), M3::Live);
    c.keys(r#""sr1": "live", "sr1_need": "rec""#); assert_eq!((m1(&c), m2(&c)), (M3::Log, M3::Log));
    // both in log: each writes its own would-windows on the same slots
    c.keys(r#""sr1": "log", "sr1_need": "both""#); c.rkeys(r#""rec1": "log""#); c.list();
    let t2 = c.token(2, 1030, &[(G, 3.0)]);
    c.both(&t2.mint, 1031); c.yes(&t2.mint, 1031); c.clock(&mut z, 1032, 1032);
    assert_eq!((c.evm("rec1_arm", &t2.mint).len(), c.evm("sr1_both_arm", &t2.mint).len(), c.p.armed.contains_key(&t2.mint)), (1, 1, false));
}

/// THE MODEL'S AGE: live only on a dated, young model: else it is held back aloud, its windows end, would-windows go on; a fresh one ends it
#[test]
fn dip93_live_is_held_back_on_an_old_model() {
    let _acct = ACCT_TESTS.lock().unwrap_or_else(|e| e.into_inner());
    let mut c = Ctx::new("age", &RE_ON);
    c.on(r#""sr1_model_max_age_h": 30"#);
    assert_eq!(c.p.sr1.b.hold, Some("model_no_date"), "the embedded model has no date");
    c.keys(r#""sr1": "live", "sr1_model_max_age_h": 30"#);
    assert_eq!(c.p.sr1_mode(), M3::Live);
    assert!(c.lines.iter().any(|l| l.contains("BOTH LIVE IS HELD BACK (model_no_date")));
    let mut z = c.token(90, 1000, &[]);
    let t1 = c.token(1, 1000, &[(G, 3.0)]);
    let go = |c: &mut Ctx, z: &mut Tk, t: &Tk, s: u64| { c.both(&t.mint, s); c.yes(&t.mint, s); c.clock(z, s + 1, s + 1); };
    go(&mut c, &mut z, &t1, 1002);
    let a = c.last("sr1_both_arm", &t1.mint);
    assert_eq!((a["mode"].as_str(), a["hold"].as_str(), a["w"].is_null(), c.p.armed.len()), (Some("live"), Some("model_no_date"), true, 0), "it acts as log");
    // a dated model: live; 30 h later: held back, the window ends
    c.p.sr1.b.date = Some((1_000_000.0, "trained_to")); c.p.sr1.b.t_fix = Some(1_000_000.0 + 29.9 * 3600.0); c.p.b93_hold(true); c.drain();
    assert_eq!((c.p.sr1.b.hold, c.ev("sr1_model_state").last().unwrap()["hold"].is_null()), (None, true));
    let t2 = c.token(2, 1010, &[(G, 3.0)]);
    go(&mut c, &mut z, &t2, 1012);
    let w = c.p.armed[&t2.mint];
    c.p.sr1.b.t_fix = Some(1_000_000.0 + 30.1 * 3600.0); c.p.sr1.b.hold_at = None; c.p.sr1_tick(0); c.drain();
    assert!(!c.p.armed.contains_key(&t2.mint) && c.ev("presend_live_disarm").iter().any(|r| r["w"] == w && r["why"] == "sr1_model_old"));
    let s = c.ev("sr1_model_state").pop().unwrap();
    assert_eq!((s["hold"].as_str(), s["trained"]["age_h"].as_f64(), s["trained"]["by"].as_str(), s["max_age_h"].as_f64()), (Some("model_old"), Some(30.1), Some("trained_to"), Some(30.0)));
    // a date in the future is no date; empty tables: held back too
    c.p.sr1.b.t_fix = Some(1_000_000.0 - 7200.0); c.p.b93_hold(true); assert_eq!(c.p.sr1.b.hold, Some("model_no_date"));
    c.fresh(); c.p.sr1.b.t_fix = None; c.p.b93_hold(true); assert_eq!(c.p.sr1.b.hold, None);
    c.p.sr1.core.as_mut().unwrap().tables.loaded = false; c.p.b93_hold(true); assert_eq!(c.p.sr1.b.hold, Some("no_tables"));
}

/// THE MODEL FILE IN A RUN: changed keys load it on a thread; the thresholds written with it wait for it; a wrong sha256 / input list is
/// refused and the old model (and thresholds) stay; one key alone is refused; a file that comes later is taken when it is there
#[test]
fn dip93_model_swap() {
    let _acct = ACCT_TESTS.lock().unwrap_or_else(|e| e.into_inner());
    let mut c = Ctx::new("swap", &RE_ON);
    c.on(r#""sr1_thr": 0.0009"#);
    let core_sha = |c: &Ctx| c.p.sr1.core.as_ref().unwrap().model.sha256.clone();
    assert_eq!(core_sha(&c), sr::MODEL_SHA256);
    let (f1, s1) = model_file("m1", &format!("\"trained_to\": {:.0}, ", now_s() - 3600.0));
    let k = |f: &str, s: &str, thr: f64| format!(r#""sr1": "log", "sr1_need": "both", "sr1_thr": {thr}, "sr1_log_thr": 0.0003, "sr1_model": "{f}", "sr1_model_sha256": "{s}""#);
    // a wrong sha256: refused aloud; the model AND the threshold stay; not tried again until something changes
    c.keys(&k(&f1, &"0".repeat(64), 0.0004));
    assert_eq!((c.p.sr1.k.thr, c.p.sr1.b.want.is_some()), (0.0009, true), "the new threshold waits for its model");
    c.ticks(|p| p.sr1.b.swap_errs == 1, "the refusal");
    let r = c.ev("presend_live_ledger_mode").into_iter().rfind(|r| r["ok"] == false).unwrap();
    assert!(r["key"] == "sr1_model_sha256" && r["err"].as_str().unwrap().contains("sha256 is") && c.lines.iter().any(|l| l.contains("THE NEW SEER MODEL IS REFUSED")), "{r}");
    for _ in 0..5 { c.p.b93_swap_check(); }
    assert_eq!((core_sha(&c).as_str(), c.p.sr1.k.thr, c.p.sr1.b.swap_errs, c.p.sr1.b.busy), (sr::MODEL_SHA256, 0.0009, 1, false));
    // the right one: swapped in with its thresholds; the records say it; the run's age is the file's
    c.recs.clear();
    c.keys(&k(&f1, &s1, 0.0004));
    c.ticks(|p| p.sr1.b.swaps == 1, "the swap");
    assert_eq!((core_sha(&c), c.p.sr1.model.as_ref().unwrap().sha256.clone(), c.p.sr1.k.thr, c.p.sr1.core.as_ref().unwrap().p.thr), (s1.clone(), s1.clone(), 0.0004, [0.0003, 0.0004]));
    let m = c.ev("sr1_model").pop().unwrap();
    assert!(m["swap"] == true && m["sha256"] == s1.as_str() && m["was_sha256"] == sr::MODEL_SHA256 && m["trained"]["by"] == "trained_to" && m["trained"]["age_h"] == 1.0, "{m}");
    let ch = c.ev("presend_live_ledger_mode").pop().unwrap();
    assert_eq!((ch["dip90"]["sr1_model_sha256"].as_str(), ch["dip90"]["sr1_thr"].as_f64(), ch["was"]["dip90"]["sr1_thr"].as_f64()), (Some(s1.as_str()), Some(0.0004), Some(0.0009)));
    assert_eq!(c.p.sr1.b.hold, None, "a model dated an hour ago");
    // another input list: refused
    let bad = std::fs::read_to_string(&f1).unwrap().replacen("\"cr_nprev\"", "\"cr_nprew\"", 1);
    let f2 = tmp("m2", "json"); std::fs::write(&f2, &bad).unwrap();
    c.recs.clear();
    c.keys(&k(&f2, &sr::sha256_hex(bad.as_bytes()), 0.0005));
    c.ticks(|p| p.sr1.b.swap_errs == 2, "the refusal of another input list");
    assert!(core_sha(&c) == s1 && c.p.sr1.k.thr == 0.0004 && c.ev("presend_live_ledger_mode").iter().any(|r| r["err"].as_str().is_some_and(|e| e.contains("feature"))));
    // the keys go back to the running model: nothing is asked any more, its threshold is the file's again
    c.keys(&k(&f1, &s1, 0.0006)); assert_eq!((c.p.sr1.b.want.is_none(), c.p.sr1.k.thr), (true, 0.0006));
    // one key alone, no key: refused, the model stays
    c.recs.clear();
    c.keys(&format!(r#""sr1": "log", "sr1_model": "{f1}""#));
    assert!(c.ev("presend_live_ledger_mode").iter().any(|r| r["ok"] == false && r["key"] == "sr1_model_sha256") && core_sha(&c) == s1);
    // a file that is not there yet: refused, then taken once it is
    let (f3, s3) = model_file("m3", "\"made\": 1798070400, "); let text = std::fs::read(&f3).unwrap(); std::fs::remove_file(&f3).unwrap();
    c.keys(&k(&f3, &s3, 0.0007));
    c.ticks(|p| p.sr1.b.swap_errs == 3, "no file");
    std::fs::write(&f3, text).unwrap();
    c.ticks(|p| p.sr1.b.swaps == 2, "the file came");
    assert_eq!((core_sha(&c), c.p.sr1.k.thr), (s3, 0.0007));
    for f in [f1, f2, f3] { let _ = std::fs::remove_file(f); }
}

/// THE SENDER THREAD (dry): SEER's window sends in approved slots only and its records carry the slot's numbers; a due try of an ENDED state-arm
/// window (BOUNCER's, SEER's) is refused although the registry no longer knows the window; a plain re-arm window beside them goes on
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[allow(clippy::await_holding_lock)]
async fn dip93_sender_thread() {
    let _g = crate::audit_tests::BH_GLOBALS.lock().unwrap_or_else(|e| e.into_inner());
    let mut cfg = gold::gold_cfg();
    cfg.dry = true; cfg.max_per_sec = 1_000; cfg.path_max_per_sec = 1_000;
    let key = SigningKey::from_bytes(&[0x63; 32]);
    let user = key.verifying_key().to_bytes();
    let pc: arbx::config::SendPath = toml::from_str("name = \"helius-ps\"\nkind = \"helius\"\nurl = \"http://127.0.0.1:1/fast?swqos_only=true\"\ntip_lamports = 100000\n").unwrap();
    let (paths, _) = send::Paths::new(&[pc], send::PathsOpts::default(), arbx::rec::Rec::off(), false).await.unwrap();
    let mut routes: FxHashMap<String, Vec<RouteP>> = FxHashMap::default();
    routes.insert("default".into(), vec![RouteP { path: paths.list[0].clone(), fast: None, bucket: send::TokenBucket::new(1_000.0, 250) }]);
    let (p, _atx, orx) = PsLive::for_test(cfg.clone(), user);
    let sc = SCfg { cfg, user, key, guard: GuardEnc { disc: 15, op: 5, acct: false }, routes, handle: tokio::runtime::Handle::current(), fpg: None };
    *BLOCKHASH_CACHE.lock().unwrap() = Some(([3u8; 32], Instant::now(), 1_000));
    let (sh, out) = (p.sh.clone(), p.out.clone());
    const Z: u64 = 600_000;
    let now = arbx::fast::mono_ns();
    // ids far from every other test's (the registry of ps90_x is one per process): SEER's, BOUNCER's, a plain re-arm window
    let (a, b, r) = (9_300_001u64, 9_300_002u64, 9_300_003u64);
    for id in [a, b, r] {
        let mut w = gold::gold_win(id, true, None, 0);
        w.mint = [id as u8; 32]; w.st_ns = now; w.en_slot = Z + 50; w.pace = pl::Pace::new(now, 12, 60_000_000); w.spend = 490_000_000;
        sh.wins.lock().unwrap().push(w);
    }
    for id in [a, b] { x90::put(id, x90::XW { arm: (if id == a { SR1 } else { x90::BN1 }) as u8, drop: 0.12, bd_run: false, rg_run: false }); }
    sh.f47.both.put(a);
    let ap = sh.f47.both.get(a).unwrap();
    let no = |s: u64| No { slot: s, st: s - 2, score: 0.0042, r2: 0.01, r5: 0.02, str_: 0.04, cls: Cls::Both, dec: s - 1 };
    ap.approve(&no(Z + 1));
    sh.slot.store(Z, Ordering::Relaxed);
    let (atx, arx) = crossbeam_channel::unbounded::<Att>();
    sh.exited.store(false, Ordering::SeqCst);
    let th = { let sh = sh.clone(); std::thread::spawn(move || sender(sh, sc, out, atx)) };
    let mut recs: Vec<serde_json::Value> = Vec::new();
    // (another test's engine starting meanwhile empties the process's registry: it is written again all along)
    let reg = || for id in [a, b] { x90::put(id, x90::XW { arm: (if id == a { SR1 } else { x90::BN1 }) as u8, drop: 0.12, bd_run: false, rg_run: false }); };
    let n = |recs: &[serde_json::Value], w: u64, s: u64| recs.iter().filter(|r| r["ev"] == "presend_attempt" && r["w"] == w && r["slot"] == s).count();
    for s in Z..=Z + 5 {
        if s == Z + 3 { ap.approve(&no(Z + 3)); }
        // Z + 4: both windows END on the main loop while the sender still holds their tries: its list keeps them here, the registry does not
        if s == Z + 4 { for id in [a, b] { sh.f47.both.ended_put(id); x90::del(id); } sh.f47.both.close(a); ap.approve(&no(Z + 4)); }
        sh.slot.store(s, Ordering::Relaxed);
        let t = Instant::now();
        while t.elapsed() < Duration::from_millis(200) { if s < Z + 4 { reg(); } for o in orx.try_iter() { if let POut::Rec(v) = o { recs.push(v); } } std::thread::sleep(Duration::from_millis(2)); }
    }
    let got: Vec<(usize, usize, usize)> = (0..6).map(|i| (n(&recs, a, Z + i), n(&recs, b, Z + i), n(&recs, r, Z + i))).collect();
    assert!(got.iter().all(|g| g.2 > 0), "the re-arm window sends in every slot: {got:?}");
    assert!((0..4).all(|i| got[i].1 > 0) && got[4].1 == 0 && got[5].1 == 0, "BOUNCER's until its end, nothing after: {got:?}");
    assert!(got[0].0 == 0 && got[1].0 > 0 && got[2].0 == 0 && got[3].0 > 0 && got[4].0 == 0 && got[5].0 == 0, "SEER's only in Z+1 and Z+3: {got:?}");
    let x = recs.iter().find(|r| r["ev"] == "presend_attempt" && r["w"] == a && r["kind"] == "sr1").expect("its kind and its slot's numbers");
    assert!(x["spend"] == 490_000_000 && x["dry"] == true && x["kind"] == "sr1" && x["sr1"]["score"] == 0.0042 && x["sr1"]["str"] == 0.04 && x["sr1"]["cls"] == "both" && x["sr1"]["slot"] == x["slot"], "{x}");
    assert!(recs.iter().filter(|v| v["w"] == b || v["w"] == r).all(|v| v.get("sr1").is_none()));
    let sk = sh.skips.lock().unwrap();
    assert!(sk.get(SK_OFF).copied().unwrap_or(0) > 0 && sk.get(SK_ENDED).copied().unwrap_or(0) > 0 && sh.f47.both.late.load(Ordering::Relaxed) > 0);
    drop(sk);
    sh.wins.lock().unwrap().clear();
    sh.stop.store(true, Ordering::SeqCst);
    th.join().unwrap();
    *BLOCKHASH_CACHE.lock().unwrap() = None;
    assert!(arx.try_iter().next().is_none(), "dry: nothing sent");
}

/// END TO END ON REAL DATA (offline, by hand): BOTH at log through on_arrival / on_exec over a real run's slots: the collector tape's executed
/// pump txs and the listed rivals' tries by their block positions, SEER's tables = the run's own kit file, the frozen model. Its used slots and
/// SEER's scores are compared with the research's own picks (cmp_both.py).
/// DIP93_E2E = a directory with meta.txt: line 1 "<tables file> <model file> <sha256> <thr>", then one line per tape "<tape run> <lo> <hi> <list>".
/// T2 is kept out by its age filter, RA is off: what the arm itself does
/// DIP93_E2E_PAPER = a paper model file: the common paper on the arm's own would-windows with the tape's trades (its rows: papers.jsonl, the kill
/// mark: printed); DIP93_E2E_OURS = our wallets on that tape, comma separated
#[test]
#[ignore]
fn dip93_both_e2e_replay() {
    let Ok(dir) = std::env::var("DIP93_E2E") else { eprintln!("DIP93_E2E not set"); return };
    let _acct = ACCT_TESTS.lock().unwrap_or_else(|e| e.into_inner());
    let meta: Vec<Vec<String>> = std::fs::read_to_string(format!("{dir}/meta.txt")).unwrap().lines().map(|l| l.split_whitespace().map(String::from).collect()).collect();
    let mut c = Ctx::new("e2e", &["--presend-live-min-age-slots", "1000000"]);
    c.p.sr1.t_fix = None;
    // (the harness deletes its table file: a copy)
    let _ = std::fs::remove_file(&c.pre);
    std::fs::copy(&meta[0][0], &c.pre).unwrap();
    let more = std::env::var("DIP93_E2E_KEYS").unwrap_or_default();
    c.keys(&format!(r#""sr1": "log", "sr1_need": "both", "sr1_thr": {t}, "sr1_log_thr": {t}, "sr1_model": "{}", "sr1_model_sha256": "{}"{more}"#, meta[0][1], meta[0][2], t = meta[0][3]));
    c.ticks(|p| p.sr1.core.is_some(), "SEER's core did not come up");
    assert_eq!((c.p.sr1.model.as_ref().unwrap().sha256.as_str(), c.p.sr1.core.as_ref().unwrap().tables.loaded), (meta[0][2].as_str(), true));
    let (big, rx) = crossbeam_channel::unbounded(); c.rtx = big; c.p.bh90.rec.rx = Some(rx);
    c.p.sr1.b.t_decs = Some(Vec::new());
    use std::io::Write as _;
    let mut out = std::io::BufWriter::new(std::fs::File::create(format!("{dir}/out93.jsonl")).unwrap());
    let mut dec = std::io::BufWriter::new(std::fs::File::create(format!("{dir}/decs.txt")).unwrap());
    let mut us = Ring::default();
    let mut la: FxHashMap<Pk, Launch> = FxHashMap::default();
    let mut pap = std::env::var("DIP93_E2E_PAPER").ok().map(|f| {
        let ours = std::env::var("DIP93_E2E_OURS").unwrap_or_default().split(',').filter(|x| !x.is_empty()).map(String::from).collect();
        (arbx::paper_online::Online::new(arbx::paper_online::OnlineCfg { ours, synth_clock: true, ..Default::default() }), arbx::paper_model::Model::load(&f).unwrap(), std::io::BufWriter::new(std::fs::File::create(format!("{dir}/papers.jsonl")).unwrap()), 0u64)
    });
    let (t0, mut last, mut ntx, mut ntr) = (Instant::now(), 0u64, 0usize, 0usize);
    let (mut n_t2, mut us_dec) = (0u64, Vec::<f32>::new());
    for part in &meta[1..] {
        let (run, lo, hi) = (part[0].clone(), part[1].parse::<u64>().unwrap(), part[2].parse::<u64>().unwrap());
        let mut list = List::default();
        for x in std::fs::read_to_string(&part[3]).unwrap().lines() { let mut f = x.split_whitespace(); list.m.insert(f.next().unwrap().parse().unwrap(), f.next().unwrap().parse().unwrap()); }
        let q = Mutex::new(arbx::tape90::files(arbx::tape90::TAPE, &run));
        let agg: Mutex<(Vec<arbx::tape90::CTx>, Vec<arbx::tape91::Row>)> = Mutex::new((Vec::new(), Vec::new()));
        std::thread::scope(|s| for _ in 0..4 { s.spawn(|| loop {
            let Some(f) = q.lock().unwrap().pop() else { break };
            let mut st1 = arbx::tape91::St { lo: u64::MAX, ..Default::default() };
            let r = arbx::tape91::scan(&f, &list, &mut st1);
            if st1.hi < lo || st1.lo > hi { continue; }
            let (t, _, _) = arbx::tape90::decode_file(&f).unwrap();
            let mut g = agg.lock().unwrap();
            g.0.extend(t.into_iter().filter(|t| t.slot >= lo && t.slot <= hi)); g.1.extend(r.into_iter().filter(|t| t.slot >= lo && t.slot <= hi));
        }); });
        let (mut txs, mut tr) = agg.into_inner().unwrap();
        txs.sort_by_key(|t| (t.slot, t.idx)); txs.dedup_by_key(|t| (t.slot, t.idx));
        tr.sort_by_key(|t| (t.slot, t.idx)); tr.dedup_by_key(|t| (t.slot, t.idx));
        list.made = arbx::feeds::clock::now_ns() / 1_000_000_000; list.to_slot = hi;
        c.p.rec91_list_set(Ok(list));
        let mut k = 0usize;
        for t in &txs {
            while k < tr.len() && (tr[k].slot, tr[k].idx) < (t.slot, t.idx) {
                let r = &tr[k]; k += 1;
                let _ = c.rtx.send(RecTx { slot: r.slot, idx: r.idx as u64, t_rx: arbx::feeds::clock::now_ns(), kind: r.kind, payer: r.payer, keys: r.mints.clone() });
                if k % 256 == 0 { c.p.rec91_drain(); }
            }
            for cr in &t.creates { la.insert(cr.mint, snipe_build::launch_from_target(cr.mint, cr.creator)); }
            let x = arbx::feeds::ExecInfo { index: t.idx as u64, fee: t.fee as u64, ok: true, mayhem: t.mayhem,
                creates: t.creates.iter().map(|c| CreateEvent { mint: c.mint, bonding_curve: la[&c.mint].bonding_curve, user: c.user, creator: c.creator }).collect(),
                trades: t.rows.iter().map(|r| TradeEvent { mint: r.mint, sol: r.sol, tok: r.tok, buy: r.buy, user: r.user, vsol: r.vsol, vtok: r.vtok, fbps: 95, cbps: 30 }).collect() };
            let mut sig = [0u8; 64]; sig[..8].copy_from_slice(&t.slot.to_be_bytes()); sig[8..16].copy_from_slice(&(t.idx as u64).to_be_bytes()); sig[16] = 0x93;
            // (SEER's clock is the arrival's time: here the block's)
            let a = arbx::feeds::Arrival { feed: 0, slot: t.slot, t_rx: t.bt as u64 * 1_000_000_000, t_decoded: 0, executed: Some(true), tx: arbx::tx::Tx { sig, keys: vec![t.payer], ..Default::default() }, poh: None, raw: arbx::feeds::RawTx::None, exec: Some(Arc::new(x.clone())) };
            let t1 = Instant::now();
            c.p.on_arrival(&a, t.slot);
            c.p.on_exec(&a, &x, t.slot, |m: &Pk| la.get(m).cloned(), &|_| false, None);
            us.add(t1.elapsed().as_nanos() as f32 / 1e3);
            last = last.max(t.slot);
            c.drain();
            if let Some((o, m, f, at)) = pap.as_mut() {
                let v: Vec<arbx::paper_online::FeedTrade> = x.trades.iter().map(|t| arbx::paper_online::FeedTrade { mint: b58(&t.mint), user: b58(&t.user), buy: t.buy, sol: t.sol, tok: t.tok, vs: t.vsol, vt: t.vtok }).collect();
                o.on_trades(a.slot, x.index, 0, &v);
                for r in &c.recs { if r["ev"] == "sr1_both_window_end" { o.on_rec(r); } }
                if a.slot >= *at + 64 { *at = a.slot; o.on_slot(a.slot); for s in o.poll(m, false) { writeln!(f, "{}", s.rec).unwrap(); } }
            }
            for r in c.recs.drain(..) { let e = r["ev"].as_str().unwrap_or(""); if e == "sr1_both_window_end" || e == "sr1_both_skip" { writeln!(out, "{r}").unwrap(); } else if e == "presend_live_arm" { n_t2 += 1; } }
            c.lines.clear(); c.cmds.clear();
            if let Some(v) = c.p.sr1.b.t_decs.as_mut() { for d in v.drain(..) { writeln!(dec, "{} {} {}", b58(&d.mint), d.slot, d.score).unwrap(); } }
        }
        ntx += txs.len(); ntr += tr.len();
        us_dec.push(t0.elapsed().as_secs_f32());
    }
    let fin = c.p.finish(last + 100, None);
    c.drain();
    for r in c.recs.drain(..) { if r["ev"] == "sr1_both_window_end" { writeln!(out, "{r}").unwrap(); if let Some(x) = pap.as_mut() { x.0.on_rec(&r); } } }
    if let Some((mut o, m, mut f, _)) = pap {
        for s in o.poll(&m, true) { writeln!(f, "{}", s.rec).unwrap(); }
        let (arms, parts, _) = o.status(&m);
        eprintln!("dip93 e2e paper ({}): {} | {}", m.version, arms.iter().find(|a| a["kind"] == "both").cloned().unwrap_or_default(), parts.join(" | "));
    }
    let (p50, p99) = us.pct(); let (a50, a99) = c.p.sr1.us_tx.pct(); let (s50, s99) = c.p.sr1.us_slot.pct(); let (b50, b99) = c.p.sr1.b.us_slot.pct();
    eprintln!("dip93 e2e: {ntx} executed pump txs, {ntr} listed tries, last slot {last}, {us_dec:?} s; T2 / RA windows {n_t2}; the newest calls: on_arrival + on_exec p50 {p50:.1} p99 {p99:.1} us; SEER's own work per tx p50 {a50:.2} p99 {a99:.2} us, per slot end p50 {s50:.1} p99 {s99:.1} us, of it BOTH's looks p50 {b50:.1} p99 {b99:.1} us");
    eprintln!("dip93 e2e run_end: {}", fin["dip90_seer"]["both"]);
}
