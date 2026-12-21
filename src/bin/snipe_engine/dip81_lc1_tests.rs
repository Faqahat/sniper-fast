// ===================================================================================================================
// dip81 LC1 tests (ps81_lc1.rs, lc1ctl.rs): the Leader Copy 1 arm
//  * the keys (every key round trip, every range, an unknown lc1_* key, the window's order, the size against --max-sol), THE MODE
//    MACHINE (absent = off, a sending mode at the first read HELD, refused in a dry run, probe / live need a seen catch try, latch)
//  * the pure rules: the URI's host, the arm rule, the window, the lists (40 = the 0x57 limit; hot reload of both files), T / B /
//    the price cap, the watched accounts (a holding leader is left out), the tip, the send times of k = 1..6 at several leads (by
//    TARGET slot), the HARD rate cap, the
//    newest-first order, every auto-stop, the event's verdict, trades behind, the paper value
//  * THE TRY'S BYTES: v1, guard 0x57 first (last valid slot = the TARGET slot, T, B, n, flags, the accounts), CU limit 110,000 and
//    priority fee 0 in the header, the tip LAST behind the guard; CATCH: T = u64::MAX in the bytes AND min tokens out = u64::MAX
//  * LOG on the probe: lc1_arm for every create (each reason), the leader's buy -> lc1_event with the paper value, nothing sent
//  * CATCH end to end: held at the first read; the catch window (own id space, NOT armed, its own book: none of the run's counts);
//    landings before / after the leader -> lc1_try + lc1_event (caught, trades behind, tries before / after); unseen; a take-over;
//    the catch fee budget -> back to log; an impossible fill -> stop + orphan; the run's stop
//  * PROBE end to end: refused until a catch try was seen; the live window on the PF1 machinery (armed, LC1's own registry); a T2
//    take-over; a failed try's fee (LC1's own); the fill (kind lc1, lc1_fill, trades behind), one buy per mint, the exit timer,
//    leader-exit log / live, realized -> lc1_exit, the budgets
//  * THE REAL SENDER THREAD (dry): k tries per TARGET slot at their send times (the first lc1_lead_ms before the slot starts) on
//    rotating lanes, the last valid slot = the target in the signed bytes, never for a slot that is over, the rate
//    guard (newest arms first, drops counted), a T2 window's tries are NOT delayed or dropped by LC1's queue
// The GOLDEN (every lc1 key absent / off / log / held = the dip63 digest) is dip81_golden_tests.rs (a child of pslive)
// ===================================================================================================================
use super::*;
use super::super::dip63_golden_tests as gold;
use super::super::lc1ctl::{self as c1, ctl_parse, keys_after, EvIn, Keys, Lx, Mode, Modes, StopIn};
use super::super::ps55_mh1::Kv;
use super::super::{ACCT_TESTS, TAP_TESTS};
use arbx::dip::{CreateEvent, TradeEvent};

const USER: Pk = [0x5Au8; 32];
const CREATOR: Pk = [0xC1u8; 32];
const S: u64 = 1_000_000_000;
const CAP: u64 = 1_000_000_000;
const L1: Pk = [0xA1u8; 32];
const L2: Pk = [0xA2u8; 32];
const HOST: &str = "meta.test-host.xyz";

fn args(extra: &[&str]) -> Vec<String> {
    let mut a: Vec<String> = ["snipe_engine", "--dip", "--live", "--presend-shadow", "--presend-live", "--presend-live-routes", "default=helius-ps", "--presend-live-max-fills", "100",
        "--presend-live-fee-budget-sol", "0.1", "--presend-live-size-sol", "0.4"].iter().map(|s| s.to_string()).collect();
    a.extend(extra.iter().map(|s| s.to_string()));
    a
}
fn tmp(tag: &str, body: &str) -> String {
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("target").join("tmp-tests");
    std::fs::create_dir_all(&dir).unwrap();
    let p = dir.join(format!("dip81_{}_{tag}", std::process::id()));
    std::fs::write(&p, body).unwrap();
    p.display().to_string()
}
struct Tk { mint: Pk, v: u64, t: u64, launch: Launch }
impl Tk {
    fn new(mint: Pk) -> Tk { Tk { mint, v: 30 * S, t: 1_073_000_000_000_000, launch: snipe_build::launch_from_target(mint, CREATOR) } }
    fn buy(&mut self, user: Pk, sol: u64) -> TradeEvent {
        let q = (self.t as u128 * sol as u128 / (self.v + sol) as u128) as u64;
        self.v += sol; self.t -= q;
        TradeEvent { mint: self.mint, sol, tok: q, buy: true, user, vsol: self.v, vtok: self.t, fbps: 95, cbps: 30 }
    }
    fn sell(&mut self, user: Pk, sol: u64) -> TradeEvent {
        let q = (self.t as u128 * sol as u128).div_ceil((self.v - sol) as u128) as u64;
        self.v -= sol; self.t += q;
        TradeEvent { mint: self.mint, sol, tok: q, buy: false, user, vsol: self.v, vtok: self.t, fbps: 95, cbps: 30 }
    }
    fn create(&self) -> CreateEvent { CreateEvent { mint: self.mint, bonding_curve: self.launch.bonding_curve, user: CREATOR, creator: CREATOR } }
}
struct Ctx { p: PsLive, atx: crossbeam_channel::Sender<Att>, orx: crossbeam_channel::Receiver<Out>, launches: Vec<Launch>, recs: Vec<serde_json::Value>, lines: Vec<String>, n: u64 }
impl Ctx {
    fn new(extra: &[&str]) -> Ctx {
        let c = Cfg::from_argv(&args(extra), &arbx::presend::Params::default(), true, CAP).unwrap().unwrap();
        let (p, atx, orx) = PsLive::for_test(c, USER);
        let mut x = Ctx { p, atx, orx, launches: Vec::new(), recs: Vec::new(), lines: Vec::new(), n: 0 };
        x.drain();
        x
    }
    fn drain(&mut self) { for o in self.orx.try_iter() { match o { Out::Rec(v) => self.recs.push(v), Out::Line(l) => self.lines.push(l) } } }
    fn ev(&self, k: &str) -> Vec<serde_json::Value> { self.recs.iter().filter(|r| r["ev"] == k).cloned().collect() }
    /// the engine's lc1_state now (it is written once a minute: the test asks for one)
    fn state(&mut self, slot: u64) -> serde_json::Value { self.p.lc1.last_state = None; self.p.tick(slot, None); self.drain(); self.last("lc1_state") }
    fn last(&self, k: &str) -> serde_json::Value { self.ev(k).into_iter().last().unwrap_or_else(|| panic!("no {k} record")) }
    /// the control file's content (the lists are set by hand: lists()); a list key in `j` would be read from disk
    fn keys(&mut self, j: &str) { let cap = self.p.cfg.size_cap; self.p.lc1_apply(ctl_parse(j.as_bytes(), cap), "test"); self.drain(); }
    fn lists(&mut self) { self.p.lc1.test_lists(&[HOST], &[L1, L2]); }
    fn tx(&mut self, slot: u64, idx: u64, trades: Vec<TradeEvent>, creates: Vec<CreateEvent>) {
        self.n += 1;
        let mut sig = [0u8; 64]; sig[..8].copy_from_slice(&self.n.to_be_bytes()); sig[8] = 0xE8;
        self.tx_sig(slot, idx, trades, creates, sig, false);
    }
    fn tx_sig(&mut self, slot: u64, idx: u64, trades: Vec<TradeEvent>, creates: Vec<CreateEvent>, sig: [u8; 64], mayhem: bool) {
        let x = arbx::feeds::ExecInfo { index: idx, fee: 5_000, ok: true, trades, creates, mayhem };
        let a = arbx::feeds::Arrival { feed: 0, slot, t_rx: slot * 1_000_000 + idx, t_decoded: slot * 1_000_000 + idx, executed: Some(true),
            tx: arbx::tx::Tx { sig, keys: vec![[0x77; 32]], ..Default::default() }, poh: None, raw: arbx::feeds::RawTx::None, exec: Some(Arc::new(x.clone())) };
        let ls = self.launches.clone();
        self.p.sh.slot.store(slot, Ordering::Relaxed);
        self.p.on_arrival(&a, slot);
        self.p.on_exec(&a, &x, slot, move |m: &Pk| ls.iter().find(|l| l.mint == *m).cloned(), &|_| false, None);
        self.drain();
    }
    /// a token created at `s0` with a dev buy of `dev` lamports and the metadata URI `uri` (None: the tap kept none)
    fn token(&mut self, k: u8, s0: u64, dev: u64, uri: Option<&str>) -> Tk {
        let mut tk = Tk::new([k; 32]);
        self.launches.push(tk.launch.clone());
        if let Some(u) = uri { arbx::dip::uri_test_note(&tk.mint, u); }
        let tr = if dev > 0 { vec![tk.buy(CREATOR, dev)] } else { Vec::new() };
        self.tx(s0, 1, tr, vec![tk.create()]);
        tk
    }
    /// an armed token (2.5 SOL dev buy, the listed host)
    fn armed(&mut self, k: u8, s0: u64) -> Tk { self.token(k, s0, 5 * S / 2, Some(&format!("https://{HOST}/m/{k}.json"))) }
    /// our failed tx at (slot, idx): `code` = the custom error of instruction `ix`
    fn failed(&mut self, sig: [u8; 64], slot: u64, idx: u64, fee: u64, ix: u8, code: u32) {
        let mut e = vec![8, 0, 0, 0, ix, 25, 0, 0, 0];
        e.extend(code.to_le_bytes());
        arbx::feeds::own_fail_note(&sig, Some(&USER[..]), slot, idx, fee, &e);
        let a = arbx::feeds::Arrival { feed: 0, slot, t_rx: slot * 1_000_000 + idx, t_decoded: 0, executed: Some(false), tx: arbx::tx::Tx { sig, keys: vec![USER], ..Default::default() },
            poh: None, raw: arbx::feeds::RawTx::None, exec: None };
        self.p.on_arrival(&a, slot);
        self.drain();
    }
    /// the executed feed moves on to `slot` (an unrelated trade) and the engine ticks
    fn clock(&mut self, slot: u64) {
        let mut o = Tk::new([0xEE; 32]);
        let e = o.buy([0x2B; 32], S / 100);
        self.tx(slot, 1, vec![e], vec![]);
        self.p.tick(slot, None);
        self.drain();
    }
}
/// the guard's "no watched holder" as the chain shows it
fn g1() -> u32 { snipe_guard::client::wf1_code(1) }
/// a try as the sender registers it (the v1 try's roles: guard 0, creation 1, buy 3, tip 4)
fn att(w: u64, sig: [u8; 64], slot: u64, mint: Pk, min_out: u64, lane: &str) -> Att {
    Att { sp: None, w, n: 1, mint, sig, tag: pl::PS_TAG | (0x8100_0000 + sig[0] as u64 * 256 + sig[1] as u64), path: lane.into(), client: "JitoLabs".into(), slot, deadline: slot, lim: 1e-8, min_out, p_sign: 1e-8,
        sign_pos: (slot - 1, 0, 0), t_send: 0, roles: pl::Roles { guard: Some(0), ata: Some(1), buy: Some(3), tip: Some(4) }, tip: 100_000, wst: "written", ob6: 0.0, grd: Grd::default(), fa: None, bd: None,
        x46: psprobe46::X46 { probe: None, ab: 0, spend: 490_000_000, fr: 0.0125, sv: 32 * S, st: 1_000_000_000_000_000, min: min_out }, rf: None, rg: None, rv7: None }
}
fn sg(a: u8, b: u8) -> [u8; 64] { let mut s = [a; 64]; s[1] = b; s }
const ON: &str = r#""lc1_catch_fee_budget_sol": 0.85"#;

// ------------------------------------------------------------------------------------------------------------------- the keys
#[test]
fn dip81_lc1_ctl_parse_every_key_round_trip() {
    let p = |j: &str| ctl_parse(j.as_bytes(), CAP).unwrap();
    let c = p(r#"{"size_t2": 0.3, "mc2": "log"}"#);
    assert!(!c.any && c.mode == Kv::Absent && c.errs.is_empty() && c.vals.iter().all(|v| v.1 == Kv::Absent));
    for (j, m) in [("off", Mode::Off), ("log", Mode::Log), ("catch", Mode::Catch), ("probe", Mode::Probe), ("live", Mode::Live)] { assert_eq!(p(&format!(r#"{{"lc1": "{j}"}}"#)).mode, Kv::Val(m)); }
    // THE DEFAULTS (the spec's; k = 3 and even spacing: the lead's 18 Dec changes)
    let d = Keys::defaults(CAP);
    assert_eq!((d.min_dev, d.win_from, d.win_to, d.max_vsol, d.max_open, d.leader_min, d.k, d.cu_limit, d.cu_price, d.tip, d.tps), (2 * S, 3, 80, 70 * S, 1, 400_000_000, 3, 110_000, 0, 0, 20));
    assert_eq!((d.size, d.exit, d.leader_exit, d.floor, d.even, d.slot_ms, d.lead_ms), (490_000_000, 2, Lx::Log, true, true, 0, 80), "even spacing, 80 ms lead, the slot length = the engine's measured one");
    assert_eq!((d.catch_fee, d.catch_hours, d.max_fills, d.loss_cap, d.fail_fee, d.max_hours, d.stop_catch), (850_000_000, 6.0, 60, S, 2_600_000_000, 12.0, 0.60));
    assert_eq!((d.hosts.as_str(), d.leaders.as_str(), b58(&d.program)), (c1::HOSTS_DEF, c1::LEADERS_DEF, c1::PROGRAM_DEF.to_string()));
    assert_eq!((c1::STOP_EVENTS, c1::STOP_PNL_FILLS, c1::STOP_BEHIND_FILLS, c1::STOP_BEHIND_MED, c1::MAX_LEADERS), (50, 40, 20, 2.0, 40));
    // EVERY KEY: set -> the keys in force -> the same value back (the round trip the records and dipmon rely on)
    let all = serde_json::json!({"lc1": "log", "lc1_hosts": "/x/h.json", "lc1_leaders": "/x/l.json", "lc1_guard_program": b58(&[0x33u8; 32]), "lc1_min_dev_sol": 3.5,
        "lc1_win_from": 2, "lc1_win_to": 60, "lc1_max_vsol": 50.0, "lc1_max_open": 2, "lc1_leader_min_sol": 0.6, "lc1_k": 6, "lc1_cu_limit": 120000, "lc1_cu_price": 110, "lc1_tip_sol": 0.001,
        "lc1_max_tries_per_s": 12, "lc1_floor": "off", "lc1_stagger": "off", "lc1_slot_ms": 400, "lc1_lead_ms": 120, "lc1_size_sol": 0.25, "lc1_exit_slots": 3, "lc1_leader_exit": "live", "lc1_catch_fee_budget_sol": 0.4,
        "lc1_catch_max_hours": 2.5, "lc1_max_fills": 10, "lc1_loss_cap_sol": 0.3, "lc1_fail_fee_budget_sol": 1.5, "lc1_max_hours": 4.0, "lc1_stop_catch": 0.7});
    assert_eq!(all.as_object().unwrap().len(), c1::KEYS.len() + 1, "the test names every key");
    let c = p(&all.to_string());
    assert!(c.any && c.errs.is_empty() && c.mode == Kv::Val(Mode::Log), "{:?}", c.errs);
    let k = keys_after(&c, &d, CAP);
    for key in c1::KEYS.iter() { assert_eq!(k.get(key), all[*key], "{key}"); assert_ne!(k.get(key), d.get(key), "{key}: the test moves every key off its default"); }
    assert_eq!(k.json().as_object().unwrap().len(), c1::KEYS.len());
    assert_eq!(keys_after(&p(&k.json().to_string()), &d, CAP), k, "json() -> parse -> the same keys");
    assert_eq!(keys_after(&p("{}"), &k, CAP), d, "a key that left the file is back at its default");
    // EVERY RANGE: a bad value is refused, the old value stays
    let bad = serde_json::json!({"lc1": "on", "lc1_hosts": 7, "lc1_leaders": "", "lc1_guard_program": "6EF8rrecthR5Dkzon8Nwu78hRvfCKubJ14M5uBEwF6P", "lc1_min_dev_sol": -1, "lc1_win_from": 0, "lc1_win_to": 401,
        "lc1_max_vsol": 20, "lc1_max_open": 6, "lc1_leader_min_sol": 0.001, "lc1_k": 7, "lc1_cu_limit": 90000, "lc1_cu_price": 3000001, "lc1_tip_sol": 0.01, "lc1_max_tries_per_s": 0, "lc1_floor": true,
        "lc1_stagger": "random", "lc1_slot_ms": 50, "lc1_lead_ms": 401, "lc1_size_sol": 1.5, "lc1_exit_slots": 0, "lc1_leader_exit": "on", "lc1_catch_fee_budget_sol": 0, "lc1_catch_max_hours": 100, "lc1_max_fills": 0,
        "lc1_loss_cap_sol": 30, "lc1_fail_fee_budget_sol": "x", "lc1_max_hours": 0, "lc1_stop_catch": 1.5, "lc1_bogus": 1});
    let c = p(&bad.to_string());
    assert_eq!(c.mode, Kv::Bad);
    for key in c1::KEYS.iter() { assert!(c.errs.iter().any(|e| e.0 == *key), "{key} must be refused: {:?}", c.errs); }
    assert!(c.errs.iter().any(|e| e.0 == "lc1_?" && e.1.contains("unknown LC1 key")) && c.errs.iter().any(|e| e.0 == "lc1" && e.1.contains("catch")));
    assert!(c.errs.iter().any(|e| e.0 == "lc1_guard_program" && e.1.contains("not a guard program")), "pump itself is refused: {:?}", c.errs);
    assert_eq!(keys_after(&c, &k, CAP), k, "every bad value keeps the old one");
    assert_eq!(keys_after(&p(r#"{"lc1_slot_ms": 215}"#), &d, CAP).slot_ms, 215);
    assert_eq!(keys_after(&p(r#"{"lc1_slot_ms": 0, "lc1_lead_ms": 0}"#), &d, CAP).lead_ms, 0);
    // the k range 1..6
    for kk in 1..=6u64 { assert_eq!(keys_after(&p(&format!(r#"{{"lc1_k": {kk}}}"#)), &d, CAP).k, kk as u32); }
    // the window: to before from is refused (both keep the old values)
    let c = p(r#"{"lc1_win_from": 50, "lc1_win_to": 40}"#);
    assert!(c.errs.iter().any(|e| e.0 == "lc1_win_to" && e.1.contains("before")));
    assert_eq!((keys_after(&c, &d, CAP).win_from, keys_after(&c, &d, CAP).win_to), (3, 80));
    // the size never above --max-sol
    let c = ctl_parse(br#"{"lc1_size_sol": 0.49}"#, 300_000_000).unwrap();
    assert!(c.errs.iter().any(|e| e.0 == "lc1_size_sol" && e.1.contains("<= 0.3 = --max-sol")), "{:?}", c.errs);
    assert_eq!(Keys::defaults(300_000_000).size, 300_000_000, "the default size is capped by --max-sol too");
    // the tip: 0 = the lane's own; a non-zero dust tip is refused
    assert!(p(r#"{"lc1_tip_sol": 0.0000001}"#).errs.iter().any(|e| e.0 == "lc1_tip_sol"));
    assert!(ctl_parse(b"[1]", CAP).is_err() && ctl_parse(b"{", CAP).is_err());
}

#[test]
fn dip81_lc1_mode_machine() {
    let v = |m: Mode| Kv::Val(m);
    // absent = off; log at the first read is taken
    let mut m = Modes::default();
    assert_eq!(m.step(&Kv::Absent, false, false).mode, Mode::Off);
    assert_eq!(m.step(&v(Mode::Log), false, false).mode, Mode::Log);
    // a sending mode at the run's FIRST read is HELD at log until the key reads log / off once
    for want in [Mode::Catch, Mode::Probe, Mode::Live] {
        let mut m = Modes::default();
        let s = m.step(&v(want), false, true);
        assert_eq!((s.mode, s.held, s.refused), (Mode::Log, Some("start"), None), "{want:?}");
        assert_eq!(m.step(&v(want), false, true).held, Some("start"), "still held while the key asks for it");
        assert_eq!(m.step(&v(Mode::Catch), false, true).held, Some("start"), "another sending mode does not lift it");
        assert_eq!(m.step(&v(Mode::Log), false, true).mode, Mode::Log);
        assert_eq!(m.step(&v(want), false, true).mode, want, "log, then the mode: on");
    }
    // a run that does not send: refused (log), never held
    let mut m = Modes::default();
    m.step(&v(Mode::Log), true, true);
    let s = m.step(&v(Mode::Catch), true, true);
    assert_eq!((s.mode, s.refused, s.held), (Mode::Log, Some("dry_run"), None));
    // probe / live need a catch try of this run seen landing; a running catch goes on
    let mut m = Modes::default();
    m.step(&v(Mode::Log), false, false);
    let s = m.step(&v(Mode::Probe), false, false);
    assert_eq!((s.mode, s.refused), (Mode::Log, Some("no_catch_seen")));
    assert_eq!(m.step(&v(Mode::Catch), false, false).mode, Mode::Catch);
    let s = m.step(&v(Mode::Live), false, false);
    assert_eq!((s.mode, s.refused, m.cur()), (Mode::Catch, Some("no_catch_seen"), Mode::Catch));
    assert_eq!(m.step(&v(Mode::Probe), false, true).mode, Mode::Probe, "seen: probe");
    assert_eq!(m.step(&v(Mode::Live), false, true).mode, Mode::Live);
    // an auto-stop latches: log, held until log / off
    m.latch("max_fills");
    assert_eq!(m.cur(), Mode::Log);
    assert_eq!(m.step(&v(Mode::Live), false, true).held, Some("max_fills"));
    assert_eq!(m.step(&Kv::Absent, false, true).mode, Mode::Off);
    assert_eq!(m.step(&v(Mode::Live), false, true).mode, Mode::Live);
    // a bad value changes nothing
    assert_eq!(m.step(&Kv::Bad, false, true).mode, Mode::Live);
    assert!(Mode::Catch.sends() && !Mode::Catch.buys() && Mode::Probe.buys() && Mode::Live.buys() && !Mode::Log.sends());
}

// ------------------------------------------------------------------------------------------------------------------- the pure rules
#[test]
fn dip81_lc1_arm_rule_hosts_window_lists() {
    for (u, h) in [("https://Meta.Uxento.io/abc.json", Some("meta.uxento.io")), ("http://ipfs.filebase.io:443/ipfs/Qm", Some("ipfs.filebase.io")), ("https://user@gg.sc?x=1", Some("gg.sc")),
        ("gateway.pinata.cloud/ipfs/x", Some("gateway.pinata.cloud")), ("ipfs://QmHash", None), ("", None), ("https://", None), ("localhost/x", None), ("https://bad host.com/x", None), ("ar://x.y/z", None)] {
        assert_eq!(c1::uri_host(u).as_deref(), h, "{u}");
    }
    let k = Keys::defaults(CAP);
    let hosts: FxHashSet<String> = ["gg.sc".to_string(), "meta.uxento.io".to_string()].into_iter().collect();
    // ALL must hold: dev >= 2 SOL, not Mayhem, the host listed
    assert_eq!(c1::arm_why(2 * S, false, Some("gg.sc"), &hosts, &k), None);
    assert_eq!(c1::arm_why(2 * S - 1, false, Some("gg.sc"), &hosts, &k), Some("dev_sol"));
    assert_eq!(c1::arm_why(9 * S, true, Some("gg.sc"), &hosts, &k), Some("mayhem"));
    assert_eq!(c1::arm_why(9 * S, false, None, &hosts, &k), Some("no_host"));
    assert_eq!(c1::arm_why(9 * S, false, Some("ipfs.io"), &hosts, &k), Some("host"));
    assert_eq!(c1::window(1000, &k), (1003, 1080), "create + 3 .. create + 80");
    // the lists
    assert_eq!(c1::parse_hosts(br#"["GG.sc", "meta.uxento.io"]"#).unwrap(), hosts);
    assert_eq!(c1::parse_hosts(br#"{"hosts": ["gg.sc", "meta.uxento.io"]}"#).unwrap(), hosts);
    assert!(c1::parse_hosts(b"[]").is_err() && c1::parse_hosts(br#"["https://gg.sc/x"]"#).is_err() && c1::parse_hosts(b"{}").is_err() && c1::parse_hosts(br#"[7]"#).is_err());
    let w = |i: u8| b58(&[i; 32]);
    let l40: Vec<String> = (1..=40u8).map(w).collect();
    assert_eq!(c1::parse_leaders(serde_json::json!(l40).to_string().as_bytes()).unwrap(), (1..=40u8).map(|i| [i; 32]).collect::<Vec<Pk>>(), "40 wallets, in order");
    let l41: Vec<String> = (1..=41u8).map(w).collect();
    assert!(c1::parse_leaders(serde_json::json!(l41).to_string().as_bytes()).unwrap_err().contains("at most 40"), "41 wallets are REFUSED (never cut silently)");
    assert!(c1::parse_leaders(serde_json::json!([w(1), w(1)]).to_string().as_bytes()).unwrap_err().contains("twice"));
    assert!(c1::parse_leaders(br#"["notakey"]"#).is_err() && c1::parse_leaders(b"[]").is_err());
    assert_eq!(c1::parse_leaders(serde_json::json!({"leaders": [w(3)]}).to_string().as_bytes()).unwrap(), vec![[3u8; 32]]);
    // THE SHIPPED FILES parse: 35 hosts, 40 leaders, 40 seat leaders
    let h = "/home/it/sniper-handoff/dip81";
    if let Ok(b) = std::fs::read(format!("{h}/lc1_hosts.json")) { assert_eq!(c1::parse_hosts(&b).unwrap().len(), 35); }
    for f in ["lc1_leaders.json", "lc1_leaders_seat40.json"] { if let Ok(b) = std::fs::read(format!("{h}/{f}")) { assert_eq!(c1::parse_leaders(&b).unwrap().len(), 40, "{f}"); } }
}

#[test]
fn dip81_lc1_try_values_offsets_rate_stops_events() {
    let (v, t, fr) = (40 * S, 800_000_000_000_000u64, 0.0125);
    // T = what the leader's minimum buys NOW; B = the curve + that buy net of the fee; catch: T = u64::MAX
    let tt = c1::t_of(v, t, 400_000_000, fr, false);
    assert_eq!(tt, pl::buy_out(v, t, 400_000_000, fr));
    assert!(tt > 0 && tt < t / 50);
    assert_eq!(c1::t_of(v, t, 400_000_000, fr, true), u64::MAX);
    assert_eq!(c1::t_of(v, 0, 1, fr, false), 1, "never 0");
    assert_eq!(c1::floor_of(v, 400_000_000, fr, true), v + (400_000_000f64 / 1.0125) as u64);
    assert_eq!(c1::floor_of(v, 400_000_000, fr, false), 0);
    // THE PRICE CAP: min tokens out = the size's tokens with the curve AT lc1_max_vsol (on the pool's constant)
    let (q, lim, vl) = c1::cap_min_out(v, t, 490_000_000, fr, 70 * S).unwrap();
    assert_eq!(vl, 70 * S);
    let at = |vs: f64| pl::buy_out(vs as u64, (v as f64 * t as f64 / vs) as u64, 490_000_000, fr);
    assert!(at(40e9) > q && at(69.9e9) >= q && at(70.2e9) < q, "fills up to 70 vSOL, 6042 above: {} {} {} vs {q}", at(40e9), at(69.9e9), at(70.2e9));
    assert!((lim - 70e9 / (v as f64 * t as f64 / 70e9)).abs() / lim < 1e-9);
    assert!(c1::cap_min_out(71 * S, t, 490_000_000, fr, 70 * S).is_none() && c1::cap_min_out(0, t, 1, fr, 70 * S).is_none());
    // try_vals: the vSOL skip; catch = BOTH locks
    let k = SKeys::of(&Keys::defaults(CAP), Mode::Catch);
    let d = Dyn { vsol: v, vtok: t, fr, hold: 0, atas: None, own: [0; 32] };
    let (t1, b1, sig1, real1, _) = try_vals(&d, &k, false).unwrap();
    assert_eq!((t1, b1, sig1, real1), (tt, v + (400_000_000f64 / 1.0125) as u64, q, q));
    let (t2, _, sig2, real2, _) = try_vals(&d, &k, true).unwrap();
    assert_eq!((t2, sig2, real2), (u64::MAX, u64::MAX, q), "CATCH: T = u64::MAX and the signed min tokens out = u64::MAX");
    assert_eq!(try_vals(&Dyn { vsol: 70 * S + 1, ..d.clone() }, &k, false).unwrap_err(), "lc1_vsol");
    assert_eq!(try_vals(&Dyn { vsol: 0, ..d.clone() }, &k, false).unwrap_err(), "lc1_no_curve");
    // the watched accounts: every leader that holds 0; a holder is left out
    let atas: Vec<Pk> = (1..=40u8).map(|i| [i; 32]).collect();
    assert_eq!(c1::watch(&atas, 0).len(), 40);
    let w = c1::watch(&atas, 0b101);
    assert!(w.len() == 38 && !w.contains(&[1; 32]) && !w.contains(&[3; 32]) && w[0] == [2; 32]);
    assert!(c1::watch(&atas[..2], 0b11).is_empty());
    // the tip: 0 = the lane's own (the run's when given); else the key, never under the lane kind's minimum; no tip on an untipped lane
    let lane = Some(([7u8; 32], 100_000u64));
    assert_eq!(c1::tip_of(0, lane, None, 100_000), Some(([7; 32], 100_000)));
    assert_eq!(c1::tip_of(0, lane, Some(250_000), 100_000), Some(([7; 32], 250_000)));
    assert_eq!(c1::tip_of(1_000_000, lane, None, 100_000), Some(([7; 32], 1_000_000)));
    assert_eq!(c1::tip_of(50_000, lane, None, 100_000), Some(([7; 32], 100_000)), "never below the lane's minimum");
    assert_eq!(c1::tip_of(1_000_000, None, None, 0), None);
    // THE SEND TIMES of a TARGET slot's k tries (ms against its start): -lead + i x slot / k; k = 1..6 at several leads
    assert_eq!(c1::send_offsets_ms(1, 80, 215, true), vec![-80.0]);
    assert_eq!(c1::send_offsets_ms(2, 80, 215, true), vec![-80.0, 27.5]);
    assert_eq!(c1::send_offsets_ms(4, 80, 215, true), vec![-80.0, -26.25, 27.5, 81.25]);
    assert_eq!(c1::send_offsets_ms(5, 80, 215, true), vec![-80.0, -37.0, 6.0, 49.0, 92.0]);
    assert_eq!(c1::send_offsets_ms(4, 0, 400, true), vec![0.0, 100.0, 200.0, 300.0]);
    assert!((c1::send_offsets_ms(3, 120, 400, true)[1] - (-120.0 + 133.333333)).abs() < 1e-9);
    for lead in [0u64, 40, 80, 150, 400] {
        for k in 1..=6u32 {
            let o = c1::send_offsets_ms(k, lead, 215, true);
            assert_eq!(o.len(), k as usize);
            assert!(o[0] == -(lead as f64) && o.windows(2).all(|w| ((w[1] - w[0]) - 215.0 / k as f64).abs() < 1e-5), "lead {lead} k {k}: the first lc1_lead_ms before the slot, then evenly: {o:?}");
            assert!(*o.last().unwrap() < 215.0 - lead as f64 + 1e-9, "the last one leaves a lead before the slot's end: {o:?}");
            // "lc1_stagger": "off": all k at start - lead
            assert!(c1::send_offsets_ms(k, lead, 215, false).iter().all(|x| *x == -(lead as f64)));
        }
    }
    assert_eq!((c1::send_off_ns(1, 3, 80, 400_000_000, true), c1::send_off_ns(2, 3, 80, 400_000_000, false)), (-80_000_000 + 133_333_333, -80_000_000));
    // the slot length: the key, else the engine's measured slot time, else 400 ms
    assert_eq!((c1::slot_len_ns(215, 390_000_000), c1::slot_len_ns(0, 390_000_000), c1::slot_len_ns(0, 0)), (215_000_000, 390_000_000, 400_000_000));
    // on target / early / late; THE WARNING: under 60% of the last 500 landed tries on target
    assert_eq!((c1::landing(10, 10), c1::landing(10, 9), c1::landing(10, 11)), (0, 1, 2));
    let mut last: VecDeque<bool> = (0..499).map(|i| i % 2 == 0).collect();
    assert_eq!(c1::on_target_warn(&last), None, "only once 500 landed");
    last.push_back(false);
    assert_eq!(c1::on_target_warn(&last), Some(0.5));
    let good: VecDeque<bool> = (0..500).map(|i| i % 5 < 3).collect();
    assert_eq!(c1::on_target_warn(&good), None, "60% is not under 60%");
    // THE HARD RATE CAP: never more than `cap` in any rolling second (no burst)
    let mut r = c1::RateWin::new(3);
    let mut sent = Vec::new();
    for i in 0..3_000u64 { let now = i * 1_000_000; if r.ok(now) { r.take(now); sent.push(now); } }
    assert_eq!(sent.len(), 9, "3 per second over 3 s");
    for (i, t0) in sent.iter().enumerate() { assert!(sent[i..].iter().filter(|t| **t < t0 + 1_000_000_000).count() <= 3); }
    assert_eq!(r.used(), 3);
    // over the cap the NEWEST arms go first
    let mut due = vec![("a", 5u64), ("b", 9), ("c", 7)];
    let mut due = { due.push(("b2", 9)); due };
    c1::newest_first(&mut due, |x| x.1);
    assert_eq!(due.iter().map(|x| x.0).collect::<Vec<_>>(), vec!["b", "b2", "c", "a"], "the newest arm first; one arm's tries in their order");
    // EVERY AUTO-STOP
    let k = Keys::defaults(CAP);
    let z = StopIn::default();
    assert!(c1::stop_why(Mode::Catch, &z, &k).is_none() && c1::stop_why(Mode::Live, &z, &k).is_none() && c1::stop_why(Mode::Log, &StopIn { catch_fee: u64::MAX, ..z.clone() }, &k).is_none());
    let w = |m: Mode, s: StopIn| c1::stop_why(m, &s, &k).map(|x| x.0);
    assert_eq!(w(Mode::Catch, StopIn { catch_fee: 850_000_000, ..z.clone() }), Some("catch_fee_budget"));
    assert_eq!(w(Mode::Catch, StopIn { catch_fee: 849_999_999, ..z.clone() }), None);
    assert_eq!(w(Mode::Catch, StopIn { catch_secs: 6.0 * 3600.0, ..z.clone() }), Some("catch_max_hours"));
    assert_eq!(w(Mode::Catch, StopIn { fills: 999, fail_fee: u64::MAX / 2, ..z.clone() }), None, "catch has its own budget only");
    for m in [Mode::Probe, Mode::Live] {
        assert_eq!(w(m, StopIn { fills: 60, ..z.clone() }), Some("max_fills"));
        assert_eq!(w(m, StopIn { realized: -(S as i64), ..z.clone() }), Some("loss_cap"));
        assert_eq!(w(m, StopIn { realized: -(S as i64) + 1, ..z.clone() }), None);
        assert_eq!(w(m, StopIn { fail_fee: 2_600_000_000, ..z.clone() }), Some("fail_fee_budget"));
        assert_eq!(w(m, StopIn { buy_secs: 12.0 * 3600.0, ..z.clone() }), Some("max_hours"));
        // catch < 60% after 50 armed leader events
        assert_eq!(w(m, StopIn { ev_armed: 50, ev_caught: 29, ..z.clone() }), Some("catch_rate"));
        assert_eq!(w(m, StopIn { ev_armed: 50, ev_caught: 30, ..z.clone() }), None, "60% is not below 60%");
        assert_eq!(w(m, StopIn { ev_armed: 49, ev_caught: 0, ..z.clone() }), None, "only after 50 events");
        // realized P&L <= 0 after 40 fills
        assert_eq!(w(m, StopIn { fills: 40, realized_n: 40, realized: 0, ..z.clone() }), Some("pnl_after_40"));
        assert_eq!(w(m, StopIn { fills: 40, realized_n: 40, realized: 1, ..z.clone() }), None);
        assert_eq!(w(m, StopIn { fills: 39, realized_n: 39, realized: -5, ..z.clone() }), None);
        // the median trades behind > 2 after 20 fills
        let mut b = vec![3u64; 11]; b.extend(vec![0u64; 9]);
        assert_eq!(w(m, StopIn { behind: b.clone(), ..z.clone() }), Some("trades_behind"));
        assert_eq!(w(m, StopIn { behind: b[..19].to_vec(), ..z.clone() }), None, "only after 20 fills");
        let mut b2 = vec![2u64; 11]; b2.extend(vec![9u64; 9]);
        assert_eq!(w(m, StopIn { behind: b2, ..z.clone() }), None, "a median of 2 is not above 2");
    }
    assert_eq!((c1::median(&[]), c1::median(&[5]), c1::median(&[1, 9, 3]), c1::median(&[1, 2, 3, 10])), (None, Some(5.0), Some(3.0), Some(2.5)));
    // THE EVENT'S VERDICT
    let base = EvIn { armed: true, held: false, sending: true, why: None, sent: 3, catch: true, lands: vec![(5, "g1_no_holder".into()), (14, "g1_no_holder".into()), (30, "g1_no_holder".into())], leader_idx: 10 };
    assert_eq!(c1::judge(&base), (true, None, Some(1)), "the first landed try after the leader (index 14)");
    assert_eq!(c1::judge(&EvIn { armed: false, ..base.clone() }).1, Some("not_armed"));
    assert_eq!(c1::judge(&EvIn { held: true, ..base.clone() }).1, Some("held"));
    assert_eq!(c1::judge(&EvIn { lands: vec![(5, "g1_no_holder".into()), (9, "g1_no_holder".into())], ..base.clone() }), (false, Some("all_before"), None));
    assert_eq!(c1::judge(&EvIn { lands: vec![], ..base.clone() }).1, Some("unseen"));
    assert_eq!(c1::judge(&EvIn { lands: vec![], sent: 0, ..base.clone() }).1, Some("no_try"));
    assert_eq!(c1::judge(&EvIn { lands: vec![], sent: 0, sending: false, ..base.clone() }).1, Some("budget"));
    for (why, miss) in [("lc1_vsol", "vsol"), ("lc1_rate", "rate"), ("lc1_queue_full", "rate"), ("lc1_reserve_lane", "rate"), ("lc1_max_open", "budget"), ("lc1_mode", "budget"), ("stopped", "budget"),
        ("pause_window", "budget"), ("lc1_no_leaders", "held"), ("blockhash_old", "other"), ("lc1_no_atas", "other")] {
        assert_eq!(c1::judge(&EvIn { lands: vec![], sent: 0, why: Some(why), ..base.clone() }).1, Some(miss), "{why}");
    }
    // probe / live: a try BEHIND the leader is a catch (the seat is known) whatever its result; the miss reason says why it did not buy
    let live = EvIn { catch: false, ..base.clone() };
    assert_eq!(c1::judge(&EvIn { lands: vec![(12, "6042".into())], ..live.clone() }), (true, Some("price_cap"), Some(0)));
    assert_eq!(c1::judge(&EvIn { lands: vec![(12, "ata_exists".into())], ..live.clone() }), (true, Some("held"), Some(0)));
    assert_eq!(c1::judge(&EvIn { lands: vec![(12, "g6_floor".into())], ..live.clone() }), (true, Some("other"), Some(0)));
    assert_eq!(c1::judge(&EvIn { lands: vec![(12, "g1_no_holder".into())], ..live.clone() }), (true, Some("other"), Some(0)), "a buying try behind him that found no holder >= T");
    assert_eq!(c1::judge(&EvIn { lands: vec![(12, "ok".into())], ..live.clone() }), (true, None, Some(0)));
    assert_eq!(c1::judge(&EvIn { lands: vec![(5, "ok".into())], ..live.clone() }), (false, Some("all_before"), None));
    // trades behind = the mint's trades strictly between the leader and our try, in his slot
    let tape: VecDeque<(u64, u32)> = [(7, 3), (8, 10), (8, 11), (8, 12), (8, 14), (8, 20), (9, 11)].into_iter().collect();
    assert_eq!((c1::trades_behind(&tape, 8, 10, 14), c1::trades_behind(&tape, 8, 10, 11), c1::trades_behind(&tape, 8, 10, 99)), (2, 0, 4));
    assert_eq!((c1::hist_i(0), c1::hist_i(3), c1::hist_i(4), c1::hist_i(40)), (0, 3, 4, 4));
    // the paper value: a seat right behind the leader, sold whole at the exit slot's last curve (fee both ways)
    assert!(c1::paper((40 * S, t), (40 * S, t), 490_000_000, fr) < 0, "a flat curve loses the fees and the own price impact");
    let up = (44 * S, (v as f64 * t as f64 / 44e9) as u64);
    assert!(c1::paper((40 * S, t), up, 490_000_000, fr) > 60_000_000, "+10% of curve is about +20% of price");
}

// ------------------------------------------------------------------------------------------------------------------- the try's bytes
fn try_in<'a>(launch: &'a Launch, watch: &'a [Pk], user: Pk, t: u64, b: u64, min_out: u64, tip: Option<(Pk, u64)>) -> TryIn<'a> {
    TryIn { program: arbx::tx::pk(c1::PROGRAM_DEF), user, launch, own: arbx::pda::ata(&user, &launch.mint, &arbx::pda::TOKEN_2022), watch, slot: 381_000_123, t, b, spend: 490_000_000, min_out,
        cu_limit: 110_000, cu_price: 0, tip, bh: [0x11; 32], loaded: wl::V1_LOADED_DEFAULT }
}
#[test]
fn dip81_lc1_try_bytes_v1_guard_tip_and_the_catch_lock() {
    let key = SigningKey::from_bytes(&[0x81; 32]);
    let user = key.verifying_key().to_bytes();
    let launch = snipe_build::launch_from_target([0x42; 32], CREATOR);
    let leaders: Vec<Pk> = (1..=40u8).map(|i| [i; 32]).collect();
    let atas: Vec<Pk> = leaders.iter().map(|w| arbx::pda::ata(w, &launch.mint, &arbx::pda::TOKEN_2022)).collect();
    let k = SKeys::of(&Keys::defaults(CAP), Mode::Probe);
    let d = Dyn { vsol: 40 * S, vtok: 800_000_000_000_000, fr: 0.0125, hold: 0b1001, atas: Some(Arc::new(atas.clone())), own: arbx::pda::ata(&user, &launch.mint, &arbx::pda::TOKEN_2022) };
    let tipacct = [0x77u8; 32];
    let prog = arbx::tx::pk(c1::PROGRAM_DEF);
    let build = |catch: bool| {
        let (t, b, min_sig, real, _) = try_vals(&d, &k, catch).unwrap();
        let watch = c1::watch(&atas, d.hold);
        let (raw, roles, sig) = build_try(&try_in(&launch, &watch, user, t, b, min_sig, Some((tipacct, 1_000_000))), &key).unwrap();
        (raw, roles, sig, t, b, min_sig, real, watch)
    };
    let (raw, roles, sig, t, b, min_sig, real, watch) = build(false);
    // v1, signed by us, within the v1 limits; the signature the engine registers is the transaction's
    assert_eq!(raw[0], 0x81, "a v1 transaction");
    assert!(raw.len() <= build::V1_MAX_BYTES);
    let (tx, used) = arbx::tx::parse_wire(&raw).unwrap();
    assert!(used == raw.len() && tx.v1 && tx.keys[0] == user && tx.sig == sig);
    use ed25519_dalek::Verifier;
    key.verifying_key().verify(&raw[..raw.len() - 64], &ed25519_dalek::Signature::from_bytes(&sig)).expect("signed");
    // the header: CU limit 110,000, priority fee 0 (CU price 0)
    assert_eq!((tx.cu_limit, tx.cu_price_micro), (Some(110_000), Some(0)), "CU limit 110,000 at price 0");
    assert_eq!(wl::v1_loaded_limit(&raw), Some(wl::V1_LOADED_DEFAULT));
    // the instructions: guard 0, creation 1, WSOL 2, buy 3, tip 4 (LAST: paid only when everything before it passed)
    assert_eq!((roles.guard, roles.ata, roles.buy, roles.tip), (Some(0), Some(1), Some(3), Some(4)));
    assert_eq!(tx.ixs.len(), 5);
    let prog_of = |i: usize| tx.keys[tx.ixs[i].program as usize];
    assert_eq!((prog_of(0), prog_of(1), prog_of(3), prog_of(4)), (prog, *arbx::pda::ATA_PROGRAM, *arbx::snipe::PUMP, *arbx::pda::SYSTEM_PROGRAM));
    assert_eq!(arbx::send::tip_paid(&tx, &[tipacct]), 1_000_000, "the lane's tip check reads it");
    let tip_ix = &tx.ixs[4];
    assert!(tip_ix.data[..4] == [2, 0, 0, 0] && tip_ix.data[4..12] == 1_000_000u64.to_le_bytes() && tx.keys[tip_ix.accounts[1] as usize] == tipacct, "the tip transfer is the last instruction");
    // THE GUARD's 27 bytes: 0x57, last valid slot = the SEND slot, T, B, n, flags (own account + curve)
    let g = &tx.ixs[0];
    assert_eq!(g.data.len(), 27);
    assert_eq!(g.data[0], 0x57);
    assert_eq!(u64::from_le_bytes(g.data[1..9].try_into().unwrap()), 381_000_123, "last valid slot = the send slot");
    assert_eq!(u64::from_le_bytes(g.data[9..17].try_into().unwrap()), t);
    assert_eq!(u64::from_le_bytes(g.data[17..25].try_into().unwrap()), b);
    assert_eq!((g.data[25], g.data[26]), (38, 3), "38 leaders that hold 0 (2 of the 40 hold); own account + curve");
    assert_eq!(g.data, snipe_guard::client::wf1_data(381_000_123, t, b, 38, 3), "the program's own encoder");
    let accts: Vec<Pk> = g.accounts.iter().map(|a| tx.keys[*a as usize]).collect();
    assert_eq!(&accts[..38], &watch[..], "the watched accounts in list order");
    assert!(!accts.contains(&atas[0]) && !accts.contains(&atas[3]), "LEADER EXCLUSION: the two that hold are not carried");
    assert_eq!((accts[38], accts[39]), (d.own, launch.bonding_curve));
    for a in &g.accounts { assert!(!tx.is_writable(*a as usize) || tx.keys[*a as usize] == launch.bonding_curve || tx.keys[*a as usize] == d.own, "the guard only reads"); }
    // the program's own reference check agrees with what the engine means: fails "no holder" until a watched account holds >= T
    let tok22 = *arbx::pda::TOKEN_2022;
    let mut acct = vec![0u8; 165];
    let empty: Vec<u8> = Vec::new();
    let curve = { let mut c = vec![0u8; 64]; c[16..24].copy_from_slice(&(b + 1).to_le_bytes()); c };
    let mk = |held: &[u8]| -> std::result::Result<(), u8> {
        let mut v: Vec<snipe_guard::logic::WAcc> = (0..38).map(|i| snipe_guard::logic::WAcc { owner: &tok22, data: if i == 7 { held } else { &empty[..] } }).collect();
        v.push(snipe_guard::logic::WAcc { owner: &tok22, data: &empty[..] });
        v.push(snipe_guard::logic::WAcc { owner: &tok22, data: &curve[..] });
        snipe_guard::logic::wf1_check(&g.data, &v, 381_000_123)
    };
    assert_eq!(mk(&acct), Err(snipe_guard::logic::W_HOLD), "nobody holds: no_watched_holder");
    acct[64..72].copy_from_slice(&(t - 1).to_le_bytes());
    assert_eq!(mk(&acct), Err(snipe_guard::logic::W_HOLD), "a buy under the leader minimum does not pass");
    acct[64..72].copy_from_slice(&t.to_le_bytes());
    assert_eq!(mk(&acct), Ok(()), "a leader holds >= T, in the send slot, we hold nothing, the curve >= B: the buy runs");
    {
        let v: Vec<snipe_guard::logic::WAcc> = (0..38).map(|_| snipe_guard::logic::WAcc { owner: &tok22, data: &acct[..] }).chain([snipe_guard::logic::WAcc { owner: &tok22, data: &empty[..] }, snipe_guard::logic::WAcc { owner: &tok22, data: &curve[..] }]).collect();
        assert_eq!(snipe_guard::logic::wf1_check(&g.data, &v, 381_000_124), Err(snipe_guard::logic::W_SLOT), "one slot later: slot_late (valid only for its send slot)");
    }
    // the buy: the real min tokens out (the price cap)
    assert_eq!(min_sig, real);
    assert_eq!(tx.ixs[3].data, snipe_build::buy_ix(user, &launch, 490_000_000, real, true).data);
    // ---- CATCH: THE SAME TRY THAT CAN NEVER BUY: T = u64::MAX in the guard's bytes AND min tokens out = u64::MAX in the buy's
    let (craw, _, _, ct, _, cmin, creal, _) = build(true);
    assert_eq!((ct, cmin, creal), (u64::MAX, u64::MAX, real));
    let (ctx, _) = arbx::tx::parse_wire(&craw).unwrap();
    assert_eq!(ctx.ixs[0].data[9..17], [0xFF; 8], "T = u64::MAX in the bytes");
    assert_eq!(ctx.ixs[3].data, snipe_build::buy_ix(user, &launch, 490_000_000, u64::MAX, true).data, "min tokens out = u64::MAX in the bytes");
    assert_ne!(ctx.ixs[3].data, tx.ixs[3].data);
    assert_eq!(craw.len(), raw.len(), "the same size and accounts as the real try: the catch measures the real try's landing");
    // no token account can hold u64::MAX: the guard fails for ANY balance (the whole supply included)
    let mut full = vec![0u8; 165];
    for bal in [1u64, 1_000_000_000_000_000, u64::MAX - 1] {
        full[64..72].copy_from_slice(&bal.to_le_bytes());
        let v: Vec<snipe_guard::logic::WAcc> = (0..38).map(|_| snipe_guard::logic::WAcc { owner: &tok22, data: &full[..] }).chain([snipe_guard::logic::WAcc { owner: &tok22, data: &empty[..] }, snipe_guard::logic::WAcc { owner: &tok22, data: &curve[..] }]).collect();
        assert_eq!(snipe_guard::logic::wf1_check(&ctx.ixs[0].data, &v, 381_000_123), Err(snipe_guard::logic::W_HOLD), "balance {bal}");
    }
    // a try with no leader left to watch / more than 40 is not built
    assert!(build_try(&try_in(&launch, &[], user, 1, 1, 1, None), &key).is_err());
    let w41: Vec<Pk> = (1..=41u8).map(|i| [i; 32]).collect();
    assert!(build_try(&try_in(&launch, &w41, user, 1, 1, 1, None), &key).is_err());
    assert_eq!(fail_fee(110_000, 0), 5_000, "a failed try at CU price 0 costs the base fee");
}

// ------------------------------------------------------------------------------------------------------------------- the timing (pure)
/// the sender's clock walked by hand: slots of `len` ms each, a pass every 0.5 ms -> every due try as (target slot, the slot it was
/// sent in, its offset against the target's start as the sender knew it then, the pass's time)
#[allow(clippy::too_many_arguments)]
fn walk(s: &mut SendL1, id: u64, lo: u64, hi: u64, keys: &SKeys, slot0: u64, t_start: u64, lens: &[u64], slot_ns: u64) -> Vec<(u64, u64, i64, u64)> {
    let ms = 1_000_000u64;
    let mut out = Vec::new();
    let mut t = t_start;
    for (n, len) in lens.iter().enumerate() {
        let end = t + len * ms;
        while t < end { if let Some((tgt, off)) = s.due(id, lo, hi, keys, slot0 + n as u64, t, slot_ns) { out.push((tgt, slot0 + n as u64, off, t)); } t += ms / 2; }
    }
    out
}
#[test]
fn dip81_lc1_send_timing_by_target_slot() {
    let ms = 1_000_000i64;
    let half = ms / 2;
    // k = 1..6 at leads 0 / 40 / 80 / 150 ms, 215 ms slots: every target slot gets exactly k tries at start(T) - lead + i x 215 / k
    for lead in [0u64, 40, 80, 150] {
        for k in 1..=6u32 {
            let mut s = SendL1::default();
            let keys = SKeys { k, slot_ms: 215, lead_ms: lead, even: true, ..SKeys::default() };
            let t_start = 7_000_000_000u64;
            let got = walk(&mut s, 1, 1_002, 1_005, &keys, 1_000, t_start, &[215; 8], 215_000_000);
            for tgt in 1_002..=1_005u64 {
                let v: Vec<&(u64, u64, i64, u64)> = got.iter().filter(|x| x.0 == tgt).collect();
                assert_eq!(v.len(), k as usize, "lead {lead} k {k} target {tgt}: {v:?}");
                let start = t_start as i64 + (tgt - 1_000) as i64 * 215 * ms;
                for (i, x) in v.iter().enumerate() {
                    let want = c1::send_off_ns(i as u32, k, lead, 215_000_000, true);
                    // the pass's own time against the target's TRUE start, and the offset the sender journals
                    assert!(x.3 as i64 - start >= want && (x.3 as i64 - start) < want + half + 1, "lead {lead} k {k} target {tgt} try {i}: sent {} vs {want}", x.3 as i64 - start);
                    assert!(x.2 >= want && x.2 < want + half + 1, "the journaled offset: {} vs {want}", x.2);
                    // a try due before the slot starts leaves in the slot BEFORE its target; the others in the target slot
                    assert_eq!(x.1, if want < 0 { tgt - 1 } else { tgt }, "lead {lead} k {k} try {i}");
                }
            }
            assert!(got.iter().all(|x| (1_002..=1_005).contains(&x.0)), "no try for a slot outside the window: {got:?}");
        }
    }
    // "lc1_stagger": "off": all k at start(T) - lead (one per pass)
    let mut s = SendL1::default();
    let keys = SKeys { k: 4, slot_ms: 215, lead_ms: 80, even: false, ..SKeys::default() };
    let got = walk(&mut s, 1, 1_002, 1_003, &keys, 1_000, 7_000_000_000, &[215; 6], 215_000_000);
    for tgt in [1_002u64, 1_003] {
        let v: Vec<i64> = got.iter().filter(|x| x.0 == tgt).map(|x| x.2).collect();
        assert!(v.len() == 4 && v.iter().enumerate().all(|(i, o)| *o == -80 * ms + i as i64 * half), "{v:?}");
    }
    // A SLOT THAT ENDS EARLY (150 ms where 215 were predicted): the next target's tries follow its SEEN start; nothing of the target
    // that just ended is ever sent
    let mut s = SendL1::default();
    let keys = SKeys { k: 4, slot_ms: 215, lead_ms: 80, even: true, ..SKeys::default() };
    let got = walk(&mut s, 1, 1_000, 1_010, &keys, 1_000, 7_000_000_000, &[215, 150, 215, 215], 215_000_000);
    let of = |tgt: u64| -> Vec<(u64, i64)> { got.iter().filter(|x| x.0 == tgt).map(|x| (x.1, x.2 / ms)).collect() };
    // target 1001 (the short slot): -80 and -26 went in slot 1000, +27 and +81 in 1001 (81 < 150)
    assert_eq!(of(1_001), vec![(1_000, -80), (1_000, -26), (1_001, 27), (1_001, 81)]);
    // target 1002: predicted start = 1001's start + 215: -80 fell at +135 of slot 1001 (sent early); -26 (at +188.75) was not reached
    // when 1001 ended at 150: it goes at 1002's SEEN start, then +27, +81
    assert_eq!(of(1_002), vec![(1_001, -80), (1_002, 0), (1_002, 27), (1_002, 81)]);
    // (the walk began inside target 1000's slot: its -80 ms try was already behind its -26 ms one: dropped, the one stale try)
    assert_eq!((of(1_000), s.take_late()), (vec![(1_000, 0), (1_000, 27), (1_000, 81)], 1));
    // a slot that ends VERY early (60 ms): target 1002's tries 0 (-80) and 1 (-26) are both due at its seen start: the OLDER one is
    // DROPPED, not bunched; target 1001's +81 ms try is never sent (its slot was over at 60 ms)
    let mut s = SendL1::default();
    let got = walk(&mut s, 1, 1_000, 1_010, &keys, 1_000, 7_000_000_000, &[215, 60, 215, 215], 215_000_000);
    let of = |tgt: u64| -> Vec<(u64, i64)> { got.iter().filter(|x| x.0 == tgt).map(|x| (x.1, x.2 / ms)).collect() };
    assert_eq!(of(1_002), vec![(1_002, 0), (1_002, 27), (1_002, 81)], "the stale first try is dropped, the next one goes at the slot's seen start");
    assert_eq!(of(1_001), vec![(1_000, -80), (1_000, -26), (1_001, 27)], "target 1001's +81 ms try was never sent");
    assert_eq!(s.take_late(), 2, "target 1000's at the walk's start and target 1002's");
    assert!(got.iter().all(|x| x.0 >= x.1), "NEVER a try for a target slot the clock has passed: {got:?}");
    // the clock jumps over slots: the passed targets get nothing
    let mut s = SendL1::default();
    let mut got = walk(&mut s, 1, 1_000, 1_010, &keys, 1_000, 7_000_000_000, &[215], 215_000_000);
    got.extend(walk(&mut s, 1, 1_000, 1_010, &keys, 1_005, 7_000_000_000 + 215_000_000, &[215], 215_000_000));
    assert!(got.iter().all(|x| x.0 >= x.1) && !got.iter().any(|x| (1_002..=1_004).contains(&x.0)), "{got:?}");
    assert_eq!(s.start_of(1_006, 215_000_000), 7_000_000_000 + 215_000_000 + 215_000_000, "start(T) of the next slot: the seen start + the slot length");
    // THE MEASURED SLOT TIME: the median of the clock's one-slot steps as this thread saw them (from 8 steps on; a jump is no sample)
    let mut s = SendL1::default();
    let mut t = 1_000_000_000u64;
    s.clock(500, t);
    for (i, len) in [215u64, 214, 216, 215, 900, 215, 213].iter().enumerate() { t += len * 1_000_000; s.clock(501 + i as u64, t); }
    assert_eq!(s.measured_ns(), None, "7 steps: not yet");
    t += 217_000_000; s.clock(508, t);
    assert_eq!(s.measured_ns(), Some(215_000_000), "the median: one 900 ms slot does not move it");
    t += 5_000_000_000; s.clock(530, t);
    t += 215_000_000; s.clock(531, t);
    assert_eq!(s.measured_ns(), Some(215_000_000), "a jump over slots is no sample");
    assert_eq!(c1::slot_len_ns(0, s.measured_ns().unwrap()), 215_000_000);
    // NO TIMER: `due` only answers; it never waits
    let t = Instant::now();
    let keys = SKeys { k: 3, ..SKeys::default() };
    for i in 0..2_000_000u64 { let _ = s.due(2, 0, u64::MAX, &keys, 9_900, 200_000_000_000 + i, 400_000_000); }
    assert!(t.elapsed() < Duration::from_secs(3), "{:?}", t.elapsed());
}

// ------------------------------------------------------------------------------------------------------------------- log
#[test]
fn dip81_lc1_absent_off_is_silent_and_log_mode_records() {
    let _l = TAP_TESTS.lock().unwrap_or_else(|e| e.into_inner());
    let _acct = ACCT_TESTS.lock().unwrap_or_else(|e| e.into_inner());
    let mut c = Ctx::new(&[]);
    // NO lc1 KEY / "off" with every other key: nothing (no record, no line, no tap, no state)
    c.keys(r#"{"size_t2": 0.3}"#);
    c.keys(r#"{"lc1": "off", "lc1_k": 5, "lc1_bogus": 1, "lc1_size_sol": 9}"#);
    let _t = c.armed(1, 1000);
    c.clock(1010);
    assert!(!c.p.lc1.used && !c.p.lc1.on && !arbx::dip::uri_tap_on() && c.p.lc1.arms.is_empty());
    assert!(c.recs.iter().all(|r| !r["ev"].as_str().unwrap_or("").starts_with("lc1") && r.get("dip81").is_none()) && c.lines.iter().all(|l| !l.contains("LC1") && !l.contains("dip81")));
    assert_eq!(c.p.lc1_status(), "");
    assert!(c.p.lc1_finish().is_none());
    let _ = arbx::dip::uri_take(&[1; 32]);
    // LOG
    c.keys(r#"{"lc1": "log"}"#);
    c.lists();
    assert!(c.p.lc1.used && c.p.lc1.on && c.p.lc1.mode == Mode::Log && arbx::dip::uri_tap_on(), "the create-URI tap is on only while LC1 is on");
    let m = c.last("presend_live_ledger_mode");
    assert!(m["ok"] == true && m["dip81"]["lc1"]["lc1"] == "log" && m["was"]["dip81"]["lc1"]["lc1"] == "off" && m["state"]["lc1_k"] == 3, "{m}");
    assert!(c.lines.iter().any(|l| l.contains("LEDGER MODES dip81: lc1 off -> log") && l.contains("NOTHING is sent")));
    // the arm decisions: one lc1_arm per create, each reason
    let mut a = c.armed(2, 2000);
    let _b = c.token(3, 2000, S, Some(&format!("https://{HOST}/x")));
    let _d = c.token(4, 2000, 3 * S, Some("https://ipfs.io/ipfs/Qm"));
    let _e = c.token(5, 2000, 3 * S, None);
    {   // a Mayhem create
        let mut tk = Tk::new([6; 32]);
        arbx::dip::uri_test_note(&tk.mint, &format!("https://{HOST}/x"));
        let e = tk.buy(CREATOR, 3 * S);
        c.tx_sig(2000, 9, vec![e], vec![tk.create()], [0x66; 64], true);
    }
    let arms = c.ev("lc1_arm");
    let why = |k: u8| arms.iter().find(|r| r["mint"] == b58(&[k; 32])).map(|r| (r["armed"].as_bool().unwrap(), r["reason_if_not"].as_str().map(String::from))).unwrap();
    assert_eq!((why(2), why(3), why(4), why(5), why(6)), ((true, None), (false, Some("dev_sol".into())), (false, Some("host".into())), (false, Some("no_host".into())), (false, Some("mayhem".into()))));
    let r = arms.iter().find(|r| r["mint"] == b58(&[2; 32])).unwrap();
    assert!(r["create_slot"] == 2000 && r["dev_sol"] == 2.5 && r["host"] == HOST && r["mayhem"] == false && r["win"] == serde_json::json!([2003, 2080]) && r["mode"] == "log" && r.get("w").is_none(), "{r}");
    assert!(c.p.lc1.arms.len() == 1 && c.p.sh.wins.lock().unwrap().is_empty() && c.p.sh.lc1.n_wins() == 0, "log: no sender window");
    // a leader's buy before the window (create + 1): not armed; inside the window: the event with its paper value; his second buy: held
    let e = a.buy(L2, S / 2); c.tx(2001, 4, vec![e], vec![]);
    let e = a.buy([0x31; 32], S / 10); c.tx(2010, 2, vec![e], vec![]);
    let e = a.buy(L1, S / 2); c.tx(2010, 7, vec![e], vec![]);
    let v_after = a.v;
    let e = a.buy([0x32; 32], 2 * S); c.tx(2012, 3, vec![e], vec![]);
    let e = a.buy(L1, S / 2); c.tx(2012, 9, vec![e], vec![]);
    // a leader's small buy is no event; a leader's buy on a mint LC1 did not arm: not_armed
    let e = a.buy(L2, S / 10); c.tx(2013, 1, vec![e], vec![]);
    let mut o = Tk::new([0x3A; 32]);
    let e = o.buy(L1, S); c.tx(2013, 5, vec![e], vec![]);
    c.clock(2020);
    let evs = c.ev("lc1_event");
    assert_eq!(evs.len(), 4, "{evs:?}");
    let ev = |slot: u64, idx: u64| evs.iter().find(|r| r["slot"] == slot && r["index"] == idx).unwrap_or_else(|| panic!("{slot} {idx}")).clone();
    let e0 = ev(2001, 4);
    assert!(e0["armed"] == false && e0["miss_reason"] == "not_armed" && e0["leader"] == b58(&L2) && e0["caught"] == false, "{e0}");
    let e1 = ev(2010, 7);
    assert!(e1["armed"] == true && e1["mode"] == "log" && e1["miss_reason"].is_null() && e1["caught"] == false && e1["leader"] == b58(&L1) && e1["sol"] == 0.5 && e1["tries_in_slot"] == 0, "{e1}");
    assert_eq!((e1["vsol"].as_f64().unwrap() * 1e9).round() as u64, v_after);
    assert_eq!(e1["would_carry"], 1, "what a try would have carried: L1 (L2 bought at create + 1 and holds)");
    assert!(e1["paper"]["seat"] == 0 && e1["paper"]["exit_slots"] == 2 && e1["paper"]["value"].as_f64().unwrap() > 0.02, "a 2 SOL buy came behind the leader before the exit slot ended: {e1}");
    let e2 = ev(2012, 9);
    assert!(e2["held"] == true && e2["miss_reason"] == "held" && e2["paper"].is_null(), "{e2}");
    assert!(ev(2013, 5)["miss_reason"] == "not_armed" && ev(2013, 5)["armed"] == false);
    assert!(c.ev("lc1_try").is_empty() && c.ev("presend_attempt").is_empty() && c.p.lc1.n.ev_armed == 0, "log sends nothing and has no catch rate");
    // lc1_state (every 60 s) and the status part
    let st = c.state(2020);
    assert!(st["mode"] == "log" && st["arms"] == 1 && st["creates"] == 5 && st["events"] == 4 && st["not_armed"]["dev_sol"] == 1 && st["miss"]["not_armed"] == 2 && st["paper"]["n"] == 1 && st["keys"]["lc1"] == "log"
        && st["budgets_left"]["fills"] == 60 && st["hosts"] == 1 && st["leaders"] == 2, "{st}");
    assert!(c.p.lc1_status().starts_with(" | LC1 LOG: armed 1 of 5 creates"), "{}", c.p.lc1_status());
    // key changes are recorded; a refused key says so; off: everything stops, the tap goes off
    c.keys(r#"{"lc1": "log", "lc1_k": 9, "lc1_size_sol": 0.3}"#);
    assert!(c.ev("presend_live_ledger_mode").iter().any(|r| r["ok"] == false && r["key"] == "lc1_k" && r["dip81"] == true));
    assert!(c.ev("presend_live_ledger_mode").iter().any(|r| r["ok"] == true && r["dip81"]["lc1"]["lc1_size_sol"] == 0.3 && r["was"]["dip81"]["lc1"]["lc1_size_sol"] == 0.49));
    assert_eq!((c.p.lc1.k.k, c.p.lc1.k.size), (3, 300_000_000));
    let fin = c.p.finish(2030, None);
    assert!(fin["dip81_lc1"]["events"] == 4 && fin["dip81_lc1"]["mode"] == "log", "{}", fin["dip81_lc1"]);
    c.keys(r#"{}"#);
    assert!(!c.p.lc1.on && c.p.lc1.mode == Mode::Off && !arbx::dip::uri_tap_on() && c.p.lc1.arms.is_empty());
}

#[test]
fn dip81_lc1_lists_hot_reload() {
    let _l = TAP_TESTS.lock().unwrap_or_else(|e| e.into_inner());
    let _acct = ACCT_TESTS.lock().unwrap_or_else(|e| e.into_inner());
    let mut c = Ctx::new(&[]);
    let hp = tmp("hosts.json", r#"["a.example.com"]"#);
    let lp = tmp("leaders.json", &serde_json::json!([b58(&L1)]).to_string());
    let keys = format!(r#"{{"lc1": "log", "lc1_hosts": "{hp}", "lc1_leaders": "{lp}"}}"#);
    c.keys(&keys);
    assert!(c.p.lc1.hosts.contains("a.example.com") && *c.p.lc1.leaders == vec![L1]);
    assert!(c.ev("lc1_lists").iter().any(|r| r["what"] == "hosts" && r["ok"] == true && r["n"] == 1) && c.ev("lc1_lists").iter().any(|r| r["what"] == "leaders" && r["n"] == 1));
    // BOTH files change on disk: re-read on their mtime (the 30 s stat forced here)
    let bump = |p: &str, body: &str| { std::fs::write(p, body).unwrap(); let f = std::fs::File::options().write(true).open(p).unwrap(); f.set_modified(std::time::SystemTime::now() + Duration::from_secs(5)).unwrap(); };
    bump(&hp, r#"["a.example.com", "B.example.com"]"#);
    bump(&lp, &serde_json::json!([b58(&L1), b58(&L2)]).to_string());
    c.p.lc1_lists_check(true);
    c.drain();
    assert!(c.p.lc1.hosts.len() == 2 && c.p.lc1.hosts.contains("b.example.com") && *c.p.lc1.leaders == vec![L1, L2]);
    // a bad file keeps the old list, said once
    std::fs::write(&hp, "not json").unwrap();
    let f = std::fs::File::options().write(true).open(&hp).unwrap(); f.set_modified(std::time::SystemTime::now() + Duration::from_secs(10)).unwrap();
    let l41: Vec<String> = (1..=41u8).map(|i| b58(&[i; 32])).collect();
    bump(&lp, &serde_json::json!(l41).to_string());
    let f = std::fs::File::options().write(true).open(&lp).unwrap(); f.set_modified(std::time::SystemTime::now() + Duration::from_secs(10)).unwrap();
    c.p.lc1_lists_check(true);
    c.p.lc1_lists_check(true);
    c.drain();
    assert!(c.p.lc1.hosts.len() == 2 && c.p.lc1.leaders.len() == 2, "the old lists stay");
    let bad: Vec<serde_json::Value> = c.ev("lc1_lists").into_iter().filter(|r| r["ok"] == false).collect();
    assert_eq!(bad.len(), 2, "one refusal per file, said once: {bad:?}");
    assert!(bad.iter().any(|r| r["what"] == "leaders" && r["err"].as_str().unwrap().contains("at most 40") && r["kept"] == 2));
    // the key names another file: read at once
    let hp2 = tmp("hosts2.json", r#"["c.example.com"]"#);
    c.keys(&format!(r#"{{"lc1": "log", "lc1_hosts": "{hp2}", "lc1_leaders": "{lp}"}}"#));
    assert!(c.p.lc1.hosts.len() == 1 && c.p.lc1.hosts.contains("c.example.com"));
    c.keys("{}");
    for p in [hp, lp, hp2] { let _ = std::fs::remove_file(p); }
}

// ------------------------------------------------------------------------------------------------------------------- catch
#[test]
fn dip81_lc1_catch_end_to_end() {
    let _l = TAP_TESTS.lock().unwrap_or_else(|e| e.into_inner());
    let _acct = ACCT_TESTS.lock().unwrap_or_else(|e| e.into_inner());
    arbx::feeds::own_fail_watch(USER);
    let mut c = Ctx::new(&[]);
    c.keys(&format!(r#"{{"lc1": "catch", {ON}}}"#));
    c.lists();
    assert_eq!(c.p.lc1.mode, Mode::Log, "catch at the first read: HELD at log");
    assert!(c.ev("presend_live_ledger_mode").iter().any(|r| r["ok"] == false && r["err"] == "held (start)"));
    c.keys(&format!(r#"{{"lc1": "log", {ON}}}"#));
    c.keys(&format!(r#"{{"lc1": "catch", {ON}}}"#));
    assert_eq!(c.p.lc1.mode, Mode::Catch);
    assert!(c.lines.iter().any(|l| l.contains("lc1 log -> catch") && l.contains("can never buy")));
    assert!(c.p.sh.lc1.keys().sends);
    // the armed mint: a CATCH window in LC1's own id space: with the sender, NOT in `armed`, not a real window
    let mut t = c.armed(1, 1000);
    let id = c.p.lc1.arms[&t.mint].wid.expect("a catch window");
    assert!(is_catch_id(id) && !ps78_mc2::is_probe_id(id) && id == L1C0 + 1);
    assert!(c.p.sh.wins.lock().unwrap().iter().any(|w| w.id == id) && !c.p.armed.contains_key(&t.mint) && !c.p.wins.contains_key(&id) && !c.p.lc1_w(id) && !c.p.pf1_w(id));
    assert_eq!(c.p.sh.lc1.get(id), Some(L1W { catch: true, lo: 1003, hi: 1080, seq: 1 }));
    let d = c.p.sh.lc1.dyn_of(id).unwrap();
    assert_eq!((d.vsol, d.hold), (t.v, 0));
    assert_eq!(d.atas.as_deref(), Some(&vec![arbx::pda::ata(&L1, &t.mint, &arbx::pda::TOKEN_2022), arbx::pda::ata(&L2, &t.mint, &arbx::pda::TOKEN_2022)]), "the leaders' Token-2022 accounts of the mint");
    assert_eq!(d.own, arbx::pda::ata(&USER, &t.mint, &arbx::pda::TOKEN_2022));
    assert_eq!(c.last("lc1_arm")["w"], id);
    // the window's curve follows the feed; a leader that buys under the minimum still holds: left out of the next tries
    let e = t.buy([0x31; 32], S); c.tx(1004, 2, vec![e], vec![]);
    assert_eq!(c.p.sh.lc1.dyn_of(id).unwrap().vsol, t.v);
    let e = t.buy(L2, S / 100); c.tx(1004, 5, vec![e], vec![]);
    assert_eq!(c.p.sh.lc1.dyn_of(id).unwrap().hold, 0b10);
    let e = t.sell(L2, S / 100 - 1000); c.tx(1004, 8, vec![e], vec![]);
    // (he sold a hair less than he bought: still a holder)
    assert_eq!(c.p.sh.lc1.dyn_of(id).unwrap().hold, 0b10);
    // SLOT 1010: three catch tries (as the sender registers them), the leader buys at index 10, two others behind him
    for (i, lane) in ["flashblock-ps", "speedlanding-ps", "astralane-ps"].iter().enumerate() {
        let s = sg(0xC1, i as u8);
        c.p.sh.lc1.side_put(s, Side { n_leaders: 1, cu_price: 0, off_us: (i as i32) * 71_666 - 80_000 });
        c.atx.send(att(id, s, 1010, t.mint, u64::MAX, lane)).unwrap();
    }
    let fees0 = (c.p.st.fees, c.p.fee_24h, c.p.st.per_path.len());
    c.failed(sg(0xC1, 0), 1010, 5, 5_000, 0, g1());
    let e = t.buy(L1, S / 2); c.tx(1010, 10, vec![e], vec![]);
    let e = t.buy([0x32; 32], S / 5); c.tx(1010, 11, vec![e], vec![]);
    let e = t.buy([0x33; 32], S / 5); c.tx(1010, 12, vec![e], vec![]);
    c.failed(sg(0xC1, 1), 1010, 14, 5_000, 0, g1());
    c.failed(sg(0xC1, 2), 1010, 30, 5_000, 0, g1());
    // THE CATCH TRIES ARE LC1'S OWN BOOK: none of the run's fees / 24 h budget / attempt counts
    assert_eq!((c.p.st.fees, c.p.fee_24h, c.p.st.per_path.len()), fees0);
    assert!(c.p.atts.is_empty() && c.p.lc1.n.c_tries == 3 && c.p.lc1.n.c_landed == 3 && c.p.lc1.n.c_fee == 15_000);
    let tries = c.ev("lc1_try");
    assert_eq!(tries.len(), 3);
    let t1 = tries.iter().find(|r| r["index"] == 14).unwrap();
    assert!(t1["catch"] == true && t1["sig"] == bs58::encode(sg(0xC1, 1)).into_string() && t1["mint"] == b58(&t.mint) && t1["lane"] == "speedlanding-ps" && t1["leader_client"] == "JitoLabs"
        && t1["send_slot"] == 1010 && t1["land_slot"] == 1010 && t1["res"] == "g1_no_holder" && t1["fee"] == 5_000 && t1["cu_price"] == 0 && t1["n_leaders"] == 1 && t1["err"].as_str().unwrap().starts_with("ix0:custom"), "{t1}");
    assert!((t1["send_off_ms"].as_f64().unwrap() - (71.666 - 80.0)).abs() < 1e-6, "the send offset against the target slot's start: {t1}");
    assert!(t1["target_slot"] == 1010 && t1["on_target"] == true && t1["index"] == 14, "{t1}");
    // the lanes the engine SAW a catch try land on: probe / live may use these and only these
    assert_eq!(c.p.sh.lc1.seen_lanes(), vec!["astralane-ps", "flashblock-ps", "speedlanding-ps"]);
    // SLOT 1012: the other leader... holds already (left out): his buy is "held"; SLOT 1013: tries sent, none seen -> unseen
    c.atx.send(att(id, sg(0xC2, 0), 1013, t.mint, u64::MAX, "flashblock-ps")).unwrap();
    let e = t.buy(L2, S / 2); c.tx(1013, 6, vec![e], vec![]);
    c.clock(1020);
    c.p.tick(1020, None);
    c.drain();
    let evs = c.ev("lc1_event");
    let e1 = evs.iter().find(|r| r["slot"] == 1010).unwrap();
    assert!(e1["armed"] == true && e1["mode"] == "catch" && e1["caught"] == true && e1["miss_reason"].is_null() && e1["tries_in_slot"] == 3 && e1["tries_landed"] == 3 && e1["tries_before"] == 1 && e1["tries_after"] == 2, "{e1}");
    assert!(e1["first_try_after"]["index"] == 14 && e1["first_try_after"]["lane"] == "speedlanding-ps" && e1["first_try_after"]["sig"] == bs58::encode(sg(0xC1, 1)).into_string(), "{e1}");
    assert_eq!(e1["trades_behind"], 2, "THE SEAT: two trades sat between the leader and our first try behind him: {e1}");
    assert!(e1["filled"] == false && e1["catch"]["n"] == 1 && e1["catch"]["caught"] == 1);
    let e2 = evs.iter().find(|r| r["slot"] == 1013).unwrap();
    assert!(e2["held"] == true && e2["miss_reason"] == "held", "{e2}");
    assert!(c.ev("lc1_try").iter().any(|r| r["res"] == "unseen" && r["land_slot"].is_null() && r["index"].is_null() && r["send_slot"] == 1013 && r["on_target"].is_null()));
    assert_eq!((c.p.lc1.n.ev_armed, c.p.lc1.n.ev_caught, c.p.lc1.n.hist, c.p.lc1.n.c_unseen), (1, 1, [0, 0, 1, 0, 0], 1));
    let st = c.state(1020);
    assert!(st["mode"] == "catch" && st["catch_rate"] == 1.0 && st["behind_hist"] == serde_json::json!([0, 0, 1, 0, 0]) && st["lanes"]["speedlanding-ps"]["landed"] == 1 && st["lanes"]["flashblock-ps"]["sent"] == 2
        && st["lanes"]["flashblock-ps"]["unseen"] == 1 && st["lanes"]["flashblock-ps"]["on_target"] == 1 && st["on_target"]["share"] == 1.0 && st["on_target"]["warn"].is_null() && st["windows"]["catch"] == 1 && st["catch_tries"]["fees"] == 0.000015, "{st}");
    // a leader's buy with every landed try BEFORE him; with no try sent in his slot
    let mut u = c.armed(2, 1020);
    let id2 = c.p.lc1.arms[&u.mint].wid.unwrap();
    c.p.sh.lc1.side_put(sg(0xC3, 0), Side { n_leaders: 2, cu_price: 0, off_us: 0 });
    c.atx.send(att(id2, sg(0xC3, 0), 1030, u.mint, u64::MAX, "flashblock-ps")).unwrap();
    c.p.tick(1030, None);
    c.failed(sg(0xC3, 0), 1030, 3, 5_000, 0, g1());
    let e = u.buy(L1, S); c.tx(1030, 9, vec![e], vec![]);
    c.p.sh.lc1.skip(id2, 1031, "lc1_vsol");
    let e = u.buy(L2, S); c.tx(1031, 4, vec![e], vec![]);
    c.clock(1040);
    let evs = c.ev("lc1_event");
    let m = |s: u64| evs.iter().find(|r| r["slot"] == s && r["mint"] == b58(&u.mint)).unwrap().clone();
    assert!(m(1030)["miss_reason"] == "all_before" && m(1030)["caught"] == false && m(1030)["tries_before"] == 1 && m(1030)["tries_after"] == 0 && m(1030)["trades_behind"].is_null(), "{}", m(1030));
    assert!(m(1031)["miss_reason"] == "vsol" && m(1031)["tries_in_slot"] == 0, "{}", m(1031));
    assert_eq!((c.p.lc1.n.ev_armed, c.p.lc1.n.ev_caught), (3, 1));
    // A T2 / RA ARM TAKES THE TOKEN: the catch window ends "superseded" (they win; nothing of theirs waits)
    c.p.wf1l_take_over(&u.mint);
    c.drain();
    assert!(c.p.sh.lc1.get(id2).is_none() && !c.p.sh.wins.lock().unwrap().iter().any(|w| w.id == id2) && c.p.lc1.arms[&u.mint].wid.is_none());
    assert!(c.ev("lc1_window_end").iter().any(|r| r["w"] == id2 && r["why"] == "superseded" && r["catch"] == true));
    // an expired window leaves the sender
    c.clock(1085);
    assert!(c.p.sh.lc1.get(id).is_none() && c.p.sh.lc1.n_wins() == 0 && c.p.sh.wins.lock().unwrap().is_empty());
    // THE CATCH BUDGET (fees): back to LOG by itself, held; its windows end
    c.keys(r#"{"lc1": "catch", "lc1_catch_fee_budget_sol": 0.001}"#);
    assert_eq!(c.p.lc1.mode, Mode::Catch, "0.00002 SOL of fees so far: under 0.001");
    let w = c.armed(3, 1100);
    let id3 = c.p.lc1.arms[&w.mint].wid.unwrap();
    c.atx.send(att(id3, sg(0xC4, 0), 1104, w.mint, u64::MAX, "flashblock-ps")).unwrap();
    c.p.tick(1104, None);
    c.failed(sg(0xC4, 0), 1104, 3, 990_000, 0, g1());
    assert_eq!((c.p.lc1.mode, c.p.lc1.m.held), (Mode::Log, Some("catch_fee_budget")));
    assert!(c.p.sh.lc1.n_wins() == 0 && c.p.sh.wins.lock().unwrap().is_empty() && !c.p.sh.lc1.keys().sends, "the sender has nothing of LC1 left");
    let s = c.last("lc1_stop");
    assert!(s["why"] == "catch_fee_budget" && s["mode_was"] == "catch", "{s}");
    assert!(c.lines.iter().any(|l| l.contains("LC1 STOPPED ITSELF (catch_fee_budget")) && c.ev("presend_live_ledger_mode").iter().any(|r| r["by"] == "stop" && r["stop"] == "catch_fee_budget"));
    assert!(c.last("lc1_state")["mode"].is_string());
    // held until "log" is written; then catch again; the hours budget
    c.keys(r#"{"lc1": "catch", "lc1_catch_fee_budget_sol": 5}"#);
    assert_eq!(c.p.lc1.mode, Mode::Log, "held after the stop");
    c.keys(r#"{"lc1": "log", "lc1_catch_fee_budget_sol": 5}"#);
    c.keys(r#"{"lc1": "catch", "lc1_catch_fee_budget_sol": 5}"#);
    assert_eq!(c.p.lc1.mode, Mode::Catch);
    c.p.lc1.test_secs = 6.0 * 3600.0;
    c.p.tick(1105, None);
    assert_eq!((c.p.lc1.mode, c.p.lc1.m.held), (Mode::Log, Some("catch_max_hours")));
    // AN IMPOSSIBLE FILL of a catch try: never a position of the run's book; LC1 stops; the orphan path sells it
    c.keys(r#"{"lc1": "log", "lc1_catch_fee_budget_sol": 5, "lc1_catch_max_hours": 40}"#);
    c.keys(r#"{"lc1": "catch", "lc1_catch_fee_budget_sol": 5, "lc1_catch_max_hours": 40}"#);
    let mut z = c.armed(4, 1200);
    let id4 = c.p.lc1.arms[&z.mint].wid.unwrap();
    c.atx.send(att(id4, sg(0xC5, 0), 1205, z.mint, u64::MAX, "flashblock-ps")).unwrap();
    c.p.tick(1205, None);
    let e = z.buy(USER, 490_000_000);
    c.tx_sig(1205, 9, vec![e], vec![], sg(0xC5, 0), false);
    assert!(c.ev("lc1_catch_filled").len() == 1 && c.ev("presend_live_fill").is_empty() && c.p.lc1.n.impossible == 1 && c.p.lc1.n.fills == 0);
    assert_eq!((c.p.lc1.mode, c.p.lc1.m.held), (Mode::Log, Some("catch_filled")));
    assert!(c.lines.iter().any(|l| l.contains("LC1 CATCH TRY FILLED?!")));
    // (an orphan stops the run's pre-send stream: the engine's own rule for a balance it cannot explain)
    let why = c.p.stopped;
    let _n = c.armed(9, 1210);
    eprintln!("dip81 catch: after the impossible fill the run's stream is {why:?}; the next create: {}", c.last("lc1_arm"));
    c.keys("{}");
    // THE RUN'S STOP (kill switch / run end) on a fresh run: every LC1 window ends, no new one
    let mut c = Ctx::new(&[]);
    c.keys(r#"{"lc1": "log"}"#);
    c.lists();
    c.keys(r#"{"lc1": "catch"}"#);
    let _y = c.armed(5, 1300);
    assert_eq!(c.p.sh.lc1.n_wins(), 1, "{}", c.last("lc1_arm"));
    c.p.stop("test");
    assert!(c.p.sh.lc1.n_wins() == 0 && c.p.sh.wins.lock().unwrap().is_empty());
    let _x = c.armed(6, 1301);
    assert!(c.p.sh.lc1.n_wins() == 0 && c.last("lc1_arm")["no_window"] == "stopped");
    c.keys("{}");
}

// ------------------------------------------------------------------------------------------------------------------- probe / live
#[test]
fn dip81_lc1_probe_end_to_end() {
    let _l = TAP_TESTS.lock().unwrap_or_else(|e| e.into_inner());
    let _acct = ACCT_TESTS.lock().unwrap_or_else(|e| e.into_inner());
    arbx::feeds::own_fail_watch(USER);
    let mut c = Ctx::new(&[]);
    c.keys(r#"{"lc1": "log"}"#);
    c.lists();
    // probe / live are REFUSED until the engine saw a catch try of THIS run land
    c.keys(r#"{"lc1": "probe"}"#);
    assert_eq!(c.p.lc1.mode, Mode::Log);
    assert!(c.ev("presend_live_ledger_mode").iter().any(|r| r["ok"] == false && r["err"] == "refused (no_catch_seen)") && c.lines.iter().any(|l| l.contains("run \"lc1\": \"catch\" first")));
    c.keys(r#"{"lc1": "catch"}"#);
    let t0 = c.armed(1, 900);
    let cid = c.p.lc1.arms[&t0.mint].wid.unwrap();
    c.atx.send(att(cid, sg(0xD0, 0), 903, t0.mint, u64::MAX, "helius-ps")).unwrap();
    c.p.tick(903, None);
    c.failed(sg(0xD0, 0), 903, 3, 5_000, 0, g1());
    c.keys(r#"{"lc1": "probe"}"#);
    assert_eq!(c.p.lc1.mode, Mode::Probe);
    assert!(c.lines.iter().any(|l| l.contains("lc1 catch -> probe") && l.contains("REAL BUYS of 0.490 SOL")));
    assert!(c.p.sh.lc1.n_wins() == 0, "the catch windows ended with the mode");
    // the armed mint: a LIVE window on the PF1 machinery: armed, LC1's story and its own sender registry
    let mut t = c.armed(2, 1000);
    let id = c.p.lc1.arms[&t.mint].wid.expect("a live window");
    assert!(!is_catch_id(id) && c.p.armed.get(&t.mint) == Some(&id) && c.p.lc1_w(id) && c.p.pf1_l1(id) && c.p.pf1_w(id) && !c.p.pf1_m2(id) && c.p.sh.pf1.get(id).is_none() && c.p.sh.m2.get(id).is_none());
    assert_eq!(c.p.sh.lc1.get(id), Some(L1W { catch: false, lo: 1003, hi: 1080, seq: 2 }));
    assert_eq!((c.p.pf1_tag(id).map(|x| x.0), c.p.pf1_kname(id), c.p.pf1_exit(id)), (Some("lc1"), "lc1", Some((2, 0))), "the exit: lc1_exit_slots after the fill");
    assert!(c.p.pf1_rz(id).is_some() && c.p.sh.lc1.dyn_of(id).unwrap().atas.is_some());
    // slot 1010: two tries; one lands BEFORE the leader and fails at the guard (LC1's own fee budget, never the run's)
    c.p.sh.lc1.side_put(sg(0xD1, 0), Side { n_leaders: 2, cu_price: 0, off_us: 0 });
    c.p.sh.lc1.side_put(sg(0xD1, 1), Side { n_leaders: 2, cu_price: 0, off_us: 71_000 });
    c.atx.send(att(id, sg(0xD1, 0), 1010, t.mint, 1, "helius-ps")).unwrap();
    c.atx.send(att(id, sg(0xD1, 1), 1010, t.mint, 1, "helius-ps")).unwrap();
    c.p.tick(1009, None);
    assert_eq!(c.p.lc1.n.l_tries, 2);
    let fees0 = (c.p.st.fees, c.p.fee_24h);
    c.failed(sg(0xD1, 0), 1010, 4, 5_000, 0, g1());
    assert_eq!(((c.p.st.fees, c.p.fee_24h), c.p.lc1.n.l_fee), (fees0, 5_000));
    assert!(c.ev("lc1_try").iter().any(|r| r["catch"] == false && r["res"] == "g1_no_holder" && r["index"] == 4 && r["w"] == id));
    // the leader buys (index 10), one trade behind him, then OUR FILL (index 13)
    let e = t.buy(L1, S / 2); c.tx(1010, 10, vec![e], vec![]);
    let e = t.buy([0x32; 32], S / 5); c.tx(1010, 11, vec![e], vec![]);
    let e = t.buy(USER, 490_000_000);
    let tokens = e.tok;
    c.tx_sig(1010, 13, vec![e], vec![], sg(0xD1, 1), false);
    let fill = c.last("presend_live_fill");
    assert_eq!((fill["kind"].as_str(), fill["lc1"]["slot"].as_u64(), fill["lc1"]["trades_behind"].as_u64(), fill["lc1"]["leader"].as_str().map(String::from)), (Some("lc1"), Some(1010), Some(1), Some(b58(&L1))), "{fill}");
    assert!(c.lines.iter().any(|l| l.contains("PRESEND LIVE FILL") && l.ends_with("[lc1]")), "{:?}", c.lines.iter().filter(|l| l.contains("FILL")).collect::<Vec<_>>());
    let lf = c.last("lc1_fill");
    assert!(lf["mint"] == b58(&t.mint) && lf["sig"] == bs58::encode(sg(0xD1, 1)).into_string() && lf["slot"] == 1010 && lf["index"] == 13 && lf["size"] == 0.49 && lf["tokens"] == tokens && lf["trades_behind"] == 1, "{lf}");
    assert!(c.ev("lc1_try").iter().any(|r| r["res"] == "ok" && r["index"] == 13 && (r["send_off_ms"].as_f64().unwrap() - 71.0).abs() < 1e-9));
    assert!(c.ev("lc1_window_end").iter().any(|r| r["w"] == id && r["why"] == "fill"));
    // LC1's own position count; no one-position pause of the run; not the run's fills; ONE BUY PER MINT PER RUN
    c.p.tick(1010, None);
    assert_eq!((c.p.sh.lc1.open_pos.load(Ordering::Relaxed), c.p.sh.pause_pos.load(Ordering::Relaxed), c.p.st.fills, c.p.lc1.n.fills), (1, false, 0, 1));
    assert!(c.p.lc1.bought.contains(&t.mint) && c.p.sh.lc1.get(id).is_none() && !c.p.armed.contains_key(&t.mint));
    // LEADER EXIT "log": the copied leader sells before our timer: journaled, nothing sold; another leader's sell is not his
    let e = t.sell(L2, S / 100); c.tx(1011, 2, vec![e], vec![]);
    assert!(c.ev("lc1_leader_exit").is_empty(), "L2 is not the leader this fill followed");
    let e = t.sell(L1, S / 4); c.tx(1011, 5, vec![e], vec![]);
    let lx = c.last("lc1_leader_exit");
    assert!(lx["mode"] == "log" && lx["did"] == "would_sell" && lx["leader"] == b58(&L1) && lx["slot"] == 1011 && lx["value_now"].as_u64().unwrap() > 400_000_000, "{lx}");
    assert!(c.p.pos[&t.mint].exit.is_none() && c.p.lc1.n.lx_log == 1);
    // THE EXIT TIMER: lc1_exit_slots (2) after the fill slot, the run's sell path
    c.p.tick(1011, None);
    assert!(c.p.pos[&t.mint].exit.is_none());
    c.p.tick(1012, None);
    c.drain();
    let ex = c.last("presend_live_exit");
    assert_eq!((ex["kind"].as_str(), ex["slots_held"].as_i64()), (Some("lc1"), Some(2)), "{ex}");
    assert!(c.p.take_cmds().iter().any(|x| matches!(x, Cmd::Sell { .. })));
    // the leader's buy is the event: caught, filled, one trade behind
    c.clock(1016);
    let ev = c.ev("lc1_event").into_iter().find(|r| r["slot"] == 1010 && r["mint"] == b58(&t.mint)).unwrap();
    assert!(ev["mode"] == "probe" && ev["caught"] == true && ev["filled"] == true && ev["trades_behind"] == 1 && ev["tries_before"] == 1 && ev["tries_after"] == 1 && ev["first_try_after"]["res"] == "ok", "{ev}");
    assert!(c.ev("presend_attempt_land").iter().filter(|r| r["w"] == id).all(|r| r["kind"] == "lc1"));
    // realized -> lc1_exit (with the leader-exit note); counted
    c.p.lc1.rz_tx.send((id, 35_000_000)).unwrap();
    c.p.tick(1017, None);
    c.drain();
    let xr = c.last("lc1_exit");
    assert!(xr["mint"] == b58(&t.mint) && xr["sig"] == bs58::encode(sg(0xD1, 1)).into_string() && xr["slot"] == 1010 && xr["index"] == 13 && xr["size"] == 0.49 && xr["tokens"] == tokens && xr["trades_behind"] == 1
        && xr["realized"] == 0.035 && xr["leader_exit"] == "log", "{xr}");
    assert_eq!((c.p.lc1.n.realized, c.p.lc1.n.rz_n, c.p.lc1.n.wins), (35_000_000, 1, 1));
    // ONE BUY PER MINT: were the mint ever armed again, it gets no buying window
    c.p.lc1.arms.remove(&t.mint);
    let cr = t.create();
    arbx::dip::uri_test_note(&t.mint, &format!("https://{HOST}/again"));
    let e = t.buy(CREATOR, 3 * S);
    c.tx(1020, 1, vec![e], vec![cr]);
    assert!(c.last("lc1_arm")["no_window"].as_str().is_some_and(|w| w == "bought" || w.starts_with("blocked")), "{}", c.last("lc1_arm"));
    assert!(c.p.lc1.arms[&t.mint].wid.is_none());
    // A T2 TRIGGER / RA CHECK ON AN LC1-ARMED TOKEN: the live window ends "superseded" (T2 / RA win; LC1 never blocks them)
    let u = c.armed(3, 1100);
    let id3 = c.p.lc1.arms[&u.mint].wid.unwrap();
    assert_eq!(c.p.armed.get(&u.mint), Some(&id3));
    c.p.wf1l_take_over(&u.mint);
    c.drain();
    assert!(!c.p.armed.contains_key(&u.mint) && c.p.sh.lc1.get(id3).is_none() && c.ev("lc1_window_end").iter().any(|r| r["w"] == id3 && r["why"] == "superseded"));
    assert!(c.ev("presend_live_disarm").iter().any(|r| r["w"] == id3 && r["why"] == "superseded"));
    // LEADER EXIT "live": the copied leader's sell sells our position at once
    c.keys(r#"{"lc1": "probe", "lc1_leader_exit": "live"}"#);
    let mut v = c.armed(4, 1200);
    let id4 = c.p.lc1.arms[&v.mint].wid.unwrap();
    c.atx.send(att(id4, sg(0xD4, 0), 1205, v.mint, 1, "helius-ps")).unwrap();
    c.p.tick(1204, None);
    let e = v.buy(L2, S); c.tx(1205, 3, vec![e], vec![]);
    let e = v.buy(USER, 490_000_000); c.tx_sig(1205, 4, vec![e], vec![], sg(0xD4, 0), false);
    assert_eq!(c.last("lc1_fill")["trades_behind"], 0, "the first seat behind the leader");
    let e = v.sell(L2, S / 2); c.tx(1205, 9, vec![e], vec![]);
    let lx = c.last("lc1_leader_exit");
    assert!(lx["mode"] == "live" && lx["did"] == "sell" && lx["mint"] == b58(&v.mint), "{lx}");
    let ex = c.last("presend_live_exit");
    assert!(ex["why"] == "lc1_leader_exit" && ex["kind"] == "lc1" && c.p.pos[&v.mint].exit.is_some(), "{ex}");
    c.p.lc1.rz_tx.send((id4, -20_000_000)).unwrap();
    c.p.tick(1206, None);
    c.drain();
    assert!(c.last("lc1_exit")["leader_exit"] == "live" && c.last("lc1_exit")["realized"] == -0.02);
    // A FAILED TRY ABOVE THE PRICE CAP (6042 at the buy) behind the leader: the event's miss is price_cap, the seat still journaled
    let mut y = c.armed(5, 1300);
    let id5 = c.p.lc1.arms[&y.mint].wid.unwrap();
    c.atx.send(att(id5, sg(0xD5, 0), 1310, y.mint, 1, "helius-ps")).unwrap();
    c.p.tick(1309, None);
    let e = y.buy(L1, S); c.tx(1310, 2, vec![e], vec![]);
    c.failed(sg(0xD5, 0), 1310, 3, 5_000, 3, 6042);
    c.clock(1316);
    let ev = c.ev("lc1_event").into_iter().find(|r| r["mint"] == b58(&y.mint)).unwrap();
    assert!(ev["caught"] == true && ev["filled"] == false && ev["miss_reason"] == "price_cap" && ev["trades_behind"] == 0 && ev["first_try_after"]["res"] == "6042", "{ev}");
    // THE BUDGETS: max fills -> back to log, held; the failed-try fee budget; the loss cap
    c.keys(r#"{"lc1": "probe", "lc1_max_fills": 2}"#);
    assert_eq!((c.p.lc1.mode, c.p.lc1.m.held), (Mode::Log, Some("max_fills")), "2 fills >= 2");
    assert!(c.last("lc1_stop")["why"] == "max_fills" && c.lines.iter().any(|l| l.contains("LC1 STOPPED ITSELF (max_fills: 2 fills >= 2)")));
    c.keys(r#"{"lc1": "log", "lc1_max_fills": 50, "lc1_fail_fee_budget_sol": 0.001}"#);
    c.keys(r#"{"lc1": "probe", "lc1_max_fills": 50, "lc1_fail_fee_budget_sol": 0.001}"#);
    assert_eq!(c.p.lc1.mode, Mode::Probe);
    let w = c.armed(6, 1400);
    let id6 = c.p.lc1.arms[&w.mint].wid.unwrap();
    c.atx.send(att(id6, sg(0xD6, 0), 1405, w.mint, 1, "helius-ps")).unwrap();
    c.p.tick(1404, None);
    c.failed(sg(0xD6, 0), 1405, 3, 995_000, 0, g1());
    assert_eq!((c.p.lc1.mode, c.p.lc1.m.held), (Mode::Log, Some("fail_fee_budget")));
    assert!(!c.p.armed.contains_key(&w.mint) && c.p.sh.lc1.n_wins() == 0, "its live windows ended with the stop");
    c.keys(r#"{"lc1": "log", "lc1_max_fills": 50, "lc1_loss_cap_sol": 0.05}"#);
    c.keys(r#"{"lc1": "probe", "lc1_max_fills": 50, "lc1_loss_cap_sol": 0.05}"#);
    assert_eq!(c.p.lc1.mode, Mode::Probe);
    c.p.lc1.rz_tx.send((id4, -70_000_000)).unwrap();
    c.p.tick(1410, None);
    assert_eq!((c.p.lc1.mode, c.p.lc1.m.held), (Mode::Log, Some("loss_cap")), "realized +0.035 -0.02 -0.07 <= -0.05");
    // the stage stops through the engine: catch < 60% after 50 armed events
    c.keys(r#"{"lc1": "log"}"#);
    c.keys(r#"{"lc1": "probe", "lc1_loss_cap_sol": 5}"#);
    assert_eq!(c.p.lc1.mode, Mode::Probe);
    c.p.lc1.n.b_armed = 50; c.p.lc1.n.b_caught = 29;
    c.p.lc1_stop_check();
    assert_eq!(c.p.lc1.m.held, Some("catch_rate"));
    let fin = c.p.finish(1500, None);
    let j = &fin["dip81_lc1"];
    assert!(j["fills"] == 2 && j["realized_n"] == 3 && j["stop"]["why"] == "catch_rate" && j["trips"].as_u64().unwrap() >= 4, "{j}");
    c.keys("{}");
}

// ------------------------------------------------------------------------------------------------------------------- the sender
/// THE REAL SENDER THREAD (dry) with a T2 window, an LC1 catch window and LC1 live windows: k tries per TARGET slot at their send
/// times (the first lc1_lead_ms before the slot starts) on rotating lanes; the last valid slot in the SIGNED BYTES = the target slot;
/// never for a slot that is over; the hard rate cap (newest arms first, drops counted); THE T2 WINDOW'S TRIES ARE NEITHER DELAYED NOR
/// DROPPED BY LC1'S QUEUE
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn dip81_lc1_sender_target_slots_lanes_rate_guard_never_starves() {
    let _g = crate::audit_tests::BH_GLOBALS.lock().unwrap_or_else(|e| e.into_inner());
    const SLOT: u64 = 81_000_000_000;
    let toml_of = |s: &str| -> arbx::config::SendPath { toml::from_str(s).unwrap() };
    let pcs = vec![toml_of("name = \"flashblock-ps\"\nkind = \"helius\"\nurl = \"http://127.0.0.1:1/fast?swqos_only=true\"\ntip_lamports = 100000\n"),
                   toml_of("name = \"speedlanding-ps\"\nkind = \"nozomi\"\nurl = \"http://127.0.0.1:1/?c=t81\"\ntip_lamports = 1000000\n"),
                   toml_of("name = \"astralane-ps\"\nkind = \"helius\"\nurl = \"http://127.0.0.1:1/fast2?swqos_only=true\"\ntip_lamports = 200000\n")];
    let paths = send::Paths::new(&pcs, send::PathsOpts::default(), arbx::rec::Rec::off(), false).await.unwrap().0;
    let mut cfg = gold::gold_cfg();
    cfg.dry = true; cfg.max_per_sec = 400; cfg.path_max_per_sec = 200;
    let key = SigningKey::from_bytes(&[0x81; 32]);
    let user = key.verifying_key().to_bytes();
    let mut routes: FxHashMap<String, Vec<RouteP>> = FxHashMap::default();
    routes.insert("default".into(), paths.list.iter().map(|p| RouteP { path: p.clone(), fast: None, bucket: send::TokenBucket::new(200.0, 50) }).collect());
    let (p, _atx, orx) = PsLive::for_test(cfg.clone(), user);
    let sc = SCfg { cfg, user, key, guard: GuardEnc { disc: 15, op: 5, acct: false }, routes, handle: tokio::runtime::Handle::current(), fpg: None };
    *BLOCKHASH_CACHE.lock().unwrap() = Some(([0x5A; 32], Instant::now(), 1_000));
    lat::test_book(SLOT, Some(&["JitoLabs"; 20]));
    *test_raw::KEEP.lock().unwrap() = Some(Vec::new());
    let (sh, out) = (p.sh.clone(), p.out.clone());
    sh.slot.store(SLOT, Ordering::Relaxed);
    // the test's slots last 400 ms: lc1_slot_ms 400, the lead 80 ms, 3 tries per target slot: at -80, +53, +187 ms of its start
    let mut k = Keys::defaults(CAP);
    k.slot_ms = 400; k.tps = 200;
    assert_eq!((k.k, k.lead_ms, k.even), (3, 80, true));
    sh.lc1.set_keys(SKeys::of(&k, Mode::Probe));
    let (atx, arx) = crossbeam_channel::unbounded::<Att>();
    sh.exited.store(false, Ordering::SeqCst);
    let th = { let sh = sh.clone(); std::thread::spawn(move || sender(sh, sc, out, atx)) };
    let now = arbx::fast::mono_ns();
    let mk = |id: u64| { let mut w = gold::gold_win(id, false, None, 0); w.st_ns = now; w.en_slot = SLOT + 40; w.pace = pl::Pace::new(now, 8, 400_000_000); w };
    let launch = mk(1).launch.clone();
    let leaders: Arc<Vec<Pk>> = Arc::new((1..=40u8).map(|i| [i; 32]).collect());
    let lc1_win = |id: u64, catch: bool, seq: u64| {
        // the registry FIRST, then the window (as the main loop does)
        sh.lc1.put(id, L1W { catch, lo: SLOT, hi: SLOT + 40, seq }, Dyn { vsol: 40 * S, vtok: 800_000_000_000_000, fr: 0.0125, hold: 0b11, atas: None, own: [0; 32] });
        ata_job(&sh.lc1, &AtaJob { id, mint: launch.mint, leaders: leaders.clone(), user });
        sh.wins.lock().unwrap().push(mk(id));
    };
    let run_slots = |from: u64, n: u64| { let t = Instant::now(); for s in 0..n { sh.slot.store(SLOT + from + s, Ordering::Relaxed); while t.elapsed() < Duration::from_millis(400 * (s + 1)) { std::thread::sleep(Duration::from_millis(1)); } } };
    // PHASE A (slots 0..2): the T2 window alone (8 tries per 400 ms slot)
    sh.wins.lock().unwrap().push(mk(900));
    run_slots(0, 3);
    // PHASE B (slots 3..6): + an LC1 catch window and an LC1 live window
    let cid = L1C0 + 7;
    sh.lc1.seen_note("flashblock-ps"); sh.lc1.seen_note("speedlanding-ps"); sh.lc1.seen_note("astralane-ps");
    lc1_win(cid, true, 1);
    lc1_win(901, false, 2);
    run_slots(3, 4);
    // PHASE C (slots 7..9): "lc1_slot_ms" 1000 on 400 ms slots (the prediction is far off): a target's tries follow its SEEN start;
    // the one whose time lies behind the slot's end (+587 ms) is never sent
    let mut k2 = k.clone(); k2.slot_ms = 1_000;
    sh.lc1.set_keys(SKeys::of(&k2, Mode::Probe));
    run_slots(7, 3);
    // PHASE D (slots 10..14): THE HARD CAP 1 try / s with a third, newer window: the newest arm goes first, the rest are dropped
    let mut k3 = k.clone(); k3.tps = 1; k3.k = 6;
    sh.lc1.set_keys(SKeys::of(&k3, Mode::Probe));
    lc1_win(902, false, 3);
    let d0 = sh.lc1.drops_total();
    run_slots(10, 5);
    // PHASE E (slots 15..16): max open reached: no buying try (the catch window goes on)
    sh.lc1.set_keys(SKeys::of(&k, Mode::Probe));
    sh.lc1.open_pos.store(1, Ordering::Relaxed);
    run_slots(15, 2);
    // PHASE F (slots 17..18): the mode left the sending modes: nothing
    sh.lc1.set_keys(SKeys::of(&k, Mode::Log));
    run_slots(17, 2);
    sh.wins.lock().unwrap().clear();
    std::thread::sleep(Duration::from_millis(40));
    sh.stop.store(true, Ordering::SeqCst);
    th.join().unwrap();
    *BLOCKHASH_CACHE.lock().unwrap() = None;
    lat::test_book(0, None);
    let raws = test_raw::KEEP.lock().unwrap().take().unwrap();
    let recs: Vec<serde_json::Value> = orx.try_iter().filter_map(|o| o.rec()).collect();
    let t2: Vec<usize> = (0..19).map(|s| recs.iter().filter(|r| r["ev"] == "presend_attempt" && r["w"] == 900 && r["slot"] == SLOT + s).count()).collect();
    // LC1's tries of window `w` aimed at TARGET slot SLOT + s
    let lc: Vec<&serde_json::Value> = recs.iter().filter(|r| r["kind"] == "lc1" || r["ev"] == "lc1_try").collect();
    let of = |w: u64, s: u64| -> Vec<serde_json::Value> { lc.iter().filter(|r| r["w"] == w && r["lc1"]["target_slot"] == SLOT + s).map(|r| (*r).clone()).collect() };
    let per = |w: u64| -> Vec<usize> { (0..19).map(|s| of(w, s).len()).collect() };
    eprintln!("dip81 sender: T2 per send slot {t2:?} | LC1 per TARGET slot: live {:?} catch {:?} newer live {:?} | drops {:?} | not sent {:?}", per(901), per(cid), per(902), sh.lc1.drops.lock().unwrap(), sh.lc1.skips.lock().unwrap());
    // ---- THE T2 WINDOW: the same tries per slot with LC1's queue beside it as without; none refused for rate; its pace unbroken
    let (a, b): (usize, usize) = (t2[1..3].iter().sum(), t2[3..17].iter().sum());
    for s in 1..18 { assert!((7..=9).contains(&t2[s]), "T2 slot {s}: 8 tries per slot whatever LC1 does: {t2:?}"); }
    assert!((a as f64 / 2.0 - b as f64 / 14.0).abs() <= 0.6, "T2's tries per slot alone {:.2} vs beside LC1 {:.2}", a as f64 / 2.0, b as f64 / 14.0);
    let t2_skips: Vec<(String, u64)> = sh.skips.lock().unwrap().iter().filter(|(k, _)| k.starts_with("rate")).map(|(k, v)| (k.to_string(), *v)).collect();
    assert!(t2_skips.is_empty(), "no T2 try was refused a rate token: {t2_skips:?}");
    assert_eq!(sh.dry.load(Ordering::Relaxed) as usize, t2.iter().sum::<usize>(), "the T2 counts never see an LC1 try");
    let gaps = |lo: u64, hi: u64| -> u64 { let mut ts: Vec<u64> = recs.iter().filter(|r| r["ev"] == "presend_attempt" && r["w"] == 900 && (SLOT + lo..SLOT + hi).contains(&r["slot"].as_u64().unwrap())).map(|r| r["t"].as_u64().unwrap()).collect();
        ts.sort_unstable(); ts.windows(2).map(|w| w[1] - w[0]).max().unwrap_or(0) };
    let (g_alone, g_with) = (gaps(0, 3), gaps(3, 17));
    eprintln!("dip81 sender: T2's largest gap between two tries: alone {:.1} ms, beside LC1 {:.1} ms (its step is 50 ms)", g_alone as f64 / 1e6, g_with as f64 / 1e6);
    assert!(g_with < 90_000_000, "T2's largest gap between two tries beside LC1: {:.1} ms (its step is 50 ms)", g_with as f64 / 1e6);
    // in a pass that sends both, T2's try is written before any LC1 try (LC1's queue is behind every other arm)
    let build_us: Vec<f64> = recs.iter().filter(|r| r["ev"] == "presend_attempt" && r["w"] == 900).map(|r| r["build_us"].as_f64().unwrap()).collect();
    assert!(!build_us.is_empty());
    // ---- PHASE B: 3 tries per TARGET slot per LC1 window: at -80 / +53 / +187 ms of the target's start; the first leaves in the slot
    // BEFORE its target; three different lanes
    for s in 4..7 {
        for w in [901u64, cid] {
            let mut v = of(w, s);
            assert_eq!(v.len(), 3, "target {s} window {w}: lc1_k tries");
            v.sort_by(|a, b| a["lc1"]["send_off_ms"].as_f64().unwrap().partial_cmp(&b["lc1"]["send_off_ms"].as_f64().unwrap()).unwrap());
            let offs: Vec<f64> = v.iter().map(|r| r["lc1"]["send_off_ms"].as_f64().unwrap()).collect();
            for (o, want) in offs.iter().zip([-80.0, 53.3, 186.7]) { assert!(*o >= want - 0.1 && *o < want + 25.0, "target {s} window {w}: send times {offs:?}"); }
            assert_eq!(v.iter().map(|r| r["lc1"]["send_slot"].as_u64().unwrap() - SLOT).collect::<Vec<u64>>(), vec![s - 1, s, s], "the first try is SENT in the slot before its target");
            assert!(v.iter().all(|r| r["lc1"]["last_valid"] == SLOT + s && r["lc1"]["lead_ms"] == 80), "last valid slot = the TARGET slot: {v:?}");
            let lanes: FxHashSet<String> = v.iter().map(|r| r[if r["ev"] == "lc1_try" { "lane" } else { "path" }].as_str().unwrap().to_string()).collect();
            assert_eq!(lanes.len(), 3, "the three lanes in rotation: {lanes:?}");
        }
    }
    // THE SIGNED BYTES of every try the sender built: guard 0x57's last valid slot == its TARGET slot (also for a try sent a slot early)
    assert!(raws.len() > 40, "{}", raws.len());
    let mut early = 0;
    for (w, tgt, send_slot, raw) in &raws {
        let (tx, _) = arbx::tx::parse_wire(raw).unwrap();
        let g = &tx.ixs[0];
        assert_eq!(g.data[0], 0x57);
        assert_eq!(u64::from_le_bytes(g.data[1..9].try_into().unwrap()), *tgt, "window {w}: the last valid slot in the bytes is the target slot");
        assert!(*send_slot == *tgt || *send_slot + 1 == *tgt, "a try is sent in its target slot or the one before: sent {send_slot} target {tgt}");
        if *send_slot + 1 == *tgt { early += 1; }
        assert_eq!((tx.cu_limit, tx.cu_price_micro), (Some(110_000), Some(0)));
        // A CATCH TRY'S BYTES: T = u64::MAX and min tokens out = u64::MAX, every one of them
        let (t_bytes, buy) = (u64::from_le_bytes(g.data[9..17].try_into().unwrap()), &tx.ixs[3].data);
        if is_catch_id(*w) { assert!(t_bytes == u64::MAX && *buy == snipe_build::buy_ix(user, &launch, 490_000_000, u64::MAX, true).data, "a catch try that could buy"); }
        else { assert!(t_bytes != u64::MAX && *buy != snipe_build::buy_ix(user, &launch, 490_000_000, u64::MAX, true).data); }
    }
    assert!(early >= 6, "the lead: tries leave before their target slot starts: {early}");
    // the live try's record: kind lc1, deadline = the target, CU 110,000 at price 0, the real T and price cap, 38 leaders (2 hold)
    let l = of(901, 5).into_iter().next().unwrap();
    let d = Dyn { vsol: 40 * S, vtok: 800_000_000_000_000, fr: 0.0125, hold: 0b11, atas: None, own: [0; 32] };
    let (t, b, _, real, _) = try_vals(&d, &SKeys::of(&k, Mode::Probe), false).unwrap();
    assert_eq!((l["ev"].as_str(), l["kind"].as_str(), l["deadline"].as_u64(), l["cu"].as_u64(), l["cu_price"].as_u64(), l["min_out"].as_u64(), l["spend"].as_u64()), (Some("presend_attempt"), Some("lc1"), Some(SLOT + 5), Some(110_000), Some(0), Some(real), Some(490_000_000)), "{l}");
    assert!(l["lc1"]["T"] == t && l["lc1"]["B"] == b && l["lc1"]["n_leaders"] == 38 && l["lc1"]["catch"] == false && l["lc1"]["stagger"] == "even" && l["slot"] == l["lc1"]["send_slot"], "{l}");
    assert_eq!(l["tip"].as_u64(), Some(match l["path"].as_str().unwrap() { "flashblock-ps" => 100_000, "speedlanding-ps" => 1_000_000, _ => 200_000 }), "each lane's own configured tip, unchanged");
    // the catch try's record: both locks, the same size as the live try on its lane; never a presend_attempt
    let ct = of(cid, 5).into_iter().next().unwrap();
    assert!(ct["ev"] == "lc1_try" && ct["catch"] == true && ct["dry"] == true && ct["min_out"] == u64::MAX && ct["lc1"]["T"] == u64::MAX && ct["would_min_out"] == real && ct["n_leaders"] == 38 && ct["cu_price"] == 0
        && ct["target_slot"] == SLOT + 5 && ct["on_target"].is_null(), "{ct}");
    let same = recs.iter().find(|r| r["ev"] == "presend_attempt" && r["w"] == 901 && r["path"] == ct["lane"]).unwrap();
    assert_eq!(ct["bytes"], same["bytes"]);
    assert!(recs.iter().all(|r| !(r["ev"] == "presend_attempt" && r["w"] == cid)));
    assert!(recs.iter().filter(|r| r["ev"] == "lc1_try").all(|r| r["min_out"] == u64::MAX && r["lc1"]["T"] == u64::MAX), "EVERY catch try carries both locks");
    // ---- PHASE C: the start of a target is only known when its slot is SEEN (the 1000 ms prediction never comes true in a 400 ms
    // slot): its tries go at +0 and +253 ms of the seen start; the third (+587 ms) lies behind the slot's end: NEVER sent
    // (target 8: the phase's middle slot; the keys move again while slot 9 runs)
    for s in 8..9 {
        for w in [901u64, cid] {
            let v = of(w, s);
            assert_eq!(v.len(), 2, "target {s} window {w}: only the tries whose time lies inside the slot: {}", v.len());
            assert!(v.iter().all(|r| { let o = r["lc1"]["send_off_ms"].as_f64().unwrap(); (-0.1..400.0).contains(&o) } && r["lc1"]["send_slot"] == SLOT + s), "{v:?}");
        }
    }
    assert!(lc.iter().all(|r| r["lc1"]["send_off_ms"].as_f64().unwrap() < 430.0 && r["lc1"]["send_slot"].as_u64().unwrap() <= r["lc1"]["target_slot"].as_u64().unwrap()), "no try ever left after its target slot's end");
    // ---- PHASE D: at most 1 LC1 try in any rolling second; it is the NEWEST arm's (902) every time; the drops are counted
    let mut lt: Vec<(u64, u64)> = lc.iter().filter(|r| (SLOT + 11..SLOT + 15).contains(&r["lc1"]["target_slot"].as_u64().unwrap())).map(|r| (r["t"].as_u64().unwrap(), r["w"].as_u64().unwrap())).collect();
    lt.sort_unstable();
    for (i, x) in lt.iter().enumerate() { assert!(lt[i..].iter().filter(|y| y.0 < x.0 + 1_000_000_000).count() <= 1, "more than lc1_max_tries_per_s in a second: {lt:?}"); }
    assert!(!lt.is_empty() && lt.len() <= 3, "about 1 per second over 1.6 s: {lt:?}");
    assert!(lt.iter().all(|x| x.1 == 902), "newest first: every try the cap let through is the newest arm's: {lt:?}");
    assert!(sh.lc1.drops_total() > d0 + 20 && sh.lc1.drops.lock().unwrap().get("lc1_rate").copied().unwrap_or(0) > 20, "the dropped tries are counted");
    // ---- PHASE E / F
    assert!(of(901, 16).is_empty() && of(902, 16).is_empty() && !of(cid, 16).is_empty(), "max open: no buying try; the catch goes on");
    assert!(sh.lc1.skips.lock().unwrap().get("lc1_max_open").copied().unwrap_or(0) > 0);
    assert!(of(901, 18).is_empty() && of(cid, 18).is_empty() && sh.lc1.skips.lock().unwrap().get("lc1_mode").copied().unwrap_or(0) > 0, "the mode left: nothing is sent");
    assert!(arx.try_iter().next().is_none(), "a dry run registers nothing");
}

/// the token-account worker's job and the sender registry's rules
#[test]
fn dip81_lc1_registry_and_ata_job() {
    let sh = Sh1::default();
    assert!(sh.get(5).is_none() && sh.n_wins() == 0);
    sh.put(5, L1W { catch: true, lo: 10, hi: 20, seq: 1 }, Dyn::default());
    assert!(sh.dyn_of(5).unwrap().atas.is_none(), "no token accounts yet: the sender sends nothing for this window");
    let k = SKeys { sends: true, ..SKeys::default() };
    assert_eq!(try_vals(&sh.dyn_of(5).unwrap(), &k, true).unwrap_err(), "lc1_no_curve");
    ata_job(&sh, &AtaJob { id: 5, mint: [9; 32], leaders: Arc::new(vec![L1, L2]), user: USER });
    let d = sh.dyn_of(5).unwrap();
    assert_eq!((d.atas.unwrap().len(), d.own), (2, arbx::pda::ata(&USER, &[9; 32], &arbx::pda::TOKEN_2022)));
    sh.set_curve(5, 3, 4, 0.5); sh.set_hold(5, 2);
    let d = sh.dyn_of(5).unwrap();
    assert_eq!((d.vsol, d.vtok, d.fr, d.hold), (3, 4, 0.5, 2));
    // a probe / live try only on a lane the engine saw a catch try land on; a catch try on any
    assert!(sh.lane_ok("x", true) && !sh.lane_ok("x", false) && !sh.seen_any());
    sh.seen_note("x");
    assert!(sh.lane_ok("x", false) && !sh.lane_ok("y", false) && sh.seen_any());
    // why a slot got no try; the drops
    sh.skip(5, 12, "lc1_vsol");
    sh.drop_note(5, 13, "lc1_rate");
    assert_eq!((sh.why_of(5, 12), sh.why_of(5, 13), sh.drops_total()), (None, Some("lc1_rate"), 1));
    sh.set_keys(SKeys { tps: 1, ..k });
    assert!(sh.rate_ok(0)); sh.rate_take(0);
    assert!(!sh.rate_ok(999_999_999) && sh.rate_ok(1_000_000_000));
    sh.del(5);
    assert!(sh.get(5).is_none() && sh.why_of(5, 13).is_none());
    assert!(is_catch_id(L1C0) && is_catch_id(L1C0 + 99) && !is_catch_id(1) && !is_catch_id(ps78_mc2::M2P0 + 1) && !ps78_mc2::is_probe_id(L1C0 + 1));
    // the rate rule: an LC1 try needs room ABOVE half the burst in the lane's and the global bucket
    let mut lane = send::TokenBucket::new(100.0, 10);
    let global = send::TokenBucket::new(100.0, 10);
    assert!(rate_ok(&global, &lane, 0).is_ok());
    for _ in 0..5 { lane.try_take(0); }
    assert_eq!(rate_ok(&global, &lane, 0), Err("lc1_reserve_lane"), "half the lane's burst is the other arms'");
    assert!(lane.peek(0), "... which can still take it");
    assert_eq!(pick(3, 1, |j| if j == 1 { Err("lc1_reserve_lane") } else { Ok(()) }), Ok(2));
    assert_eq!(pick(3, 0, |_| Err("lc1_reserve_global")), Err("lc1_reserve_global"));
}

// dip87: the two new LC1 keys (lc1_catch_keep, lc1_last_valid_next): a child of this module (its Ctx / helpers)
#[path = "dip87_lc1_tests.rs"]
mod dip87_lc1_tests;
