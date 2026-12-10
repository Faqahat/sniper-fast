// ===================================================================================================================
// dip73 part 4 tests: the RA SKIP SHADOW (ps73_rss.rs) and its paper arm (paper_online.rs "rearm_skip").
// THE RULE: key absent / "off" = dip72's records, lines and commands exactly; "log" writes one presend_live_rearm_skip_shadow record AFTER
// the skip record (tagged with the skip reason), never a send, never a window, never a changed decision; the filter skips in full, the
// others sampled (a deterministic draw), a per-minute cap; the paper turns the record into its own arm's window with the reason.
// ===================================================================================================================
use super::*;
use super::ps73_rss::*;
use arbx::dip::{CreateEvent, TradeEvent};

const USER: Pk = [0x5Au8; 32];
const CREATOR: Pk = [0xC1u8; 32];
const S: u64 = 1_000_000_000;

fn args(extra: &[&str]) -> Vec<String> {
    let mut a: Vec<String> = ["snipe_engine", "--dip", "--live", "--presend-shadow", "--presend-live", "--presend-live-routes", "default=helius-ps", "--presend-live-max-fills", "100",
        "--presend-live-fee-budget-sol", "0.1", "--presend-live-size-sol", "0.4", "--presend-live-rearm", "on"].iter().map(|s| s.to_string()).collect();
    a.extend(extra.iter().map(|s| s.to_string()));
    a
}
fn pct(x: f64) -> u64 { (x / 100.0 * pl::SUPPLY) as u64 }
struct Tk { mint: Pk, v: u64, t: u64, launch: Launch }
impl Tk {
    fn new(k: u8) -> Tk { let mint = [k; 32]; Tk { mint, v: 30 * S, t: 1_073_000_000_000_000, launch: snipe_build::launch_from_target(mint, CREATOR) } }
    fn buy(&mut self, user: Pk, sol: u64) -> TradeEvent {
        let q = (self.t as u128 * sol as u128 / (self.v + sol) as u128) as u64;
        self.v += sol; self.t -= q;
        TradeEvent { mint: self.mint, sol, tok: q, buy: true, user, vsol: self.v, vtok: self.t, fbps: 95, cbps: 30 }
    }
    fn buy_tok(&mut self, user: Pk, q: u64) -> TradeEvent {
        let sol = ((self.v as u128 * q as u128).div_ceil((self.t - q) as u128)) as u64;
        self.v += sol; self.t -= q;
        TradeEvent { mint: self.mint, sol, tok: q, buy: true, user, vsol: self.v, vtok: self.t, fbps: 95, cbps: 30 }
    }
    fn sell_tok(&mut self, user: Pk, q: u64) -> TradeEvent {
        let sol = (self.v as u128 * q as u128 / (self.t + q) as u128) as u64;
        self.v -= sol; self.t += q;
        TradeEvent { mint: self.mint, sol, tok: q, buy: false, user, vsol: self.v, vtok: self.t, fbps: 95, cbps: 30 }
    }
    fn create(&self) -> CreateEvent { CreateEvent { mint: self.mint, bonding_curve: self.launch.bonding_curve, user: CREATOR, creator: CREATOR } }
}
struct Ctx { p: PsLive, _atx: crossbeam_channel::Sender<Att>, orx: crossbeam_channel::Receiver<Out>, launches: HashMap<Pk, Launch>, recs: Vec<serde_json::Value>, lines: Vec<String>, cmds: Vec<Cmd> }
impl Ctx {
    fn new() -> Ctx {
        let c = Cfg::from_argv(&args(&[]), &arbx::presend::Params::default(), true, 1_000_000_000).unwrap().unwrap();
        let (p, atx, orx) = PsLive::for_test(c, USER);
        Ctx { p, _atx: atx, orx, launches: HashMap::new(), recs: Vec::new(), lines: Vec::new(), cmds: Vec::new() }
    }
    fn tx(&mut self, slot: u64, idx: u64, trades: Vec<TradeEvent>, creates: Vec<CreateEvent>) {
        let mut sig = [0u8; 64]; sig[..8].copy_from_slice(&slot.to_be_bytes()); sig[8..16].copy_from_slice(&idx.to_be_bytes()); sig[16] = 0xD7;
        let x = arbx::feeds::ExecInfo { index: idx, fee: 5_000, ok: true, trades, creates, mayhem: false };
        let a = arbx::feeds::Arrival { feed: 0, slot, t_rx: slot * 1_000_000 + idx, t_decoded: slot * 1_000_000 + idx, executed: Some(true),
            tx: arbx::tx::Tx { sig, keys: vec![[0x77; 32]], ..Default::default() }, poh: None, raw: arbx::feeds::RawTx::None, exec: Some(Arc::new(x.clone())) };
        let ls = self.launches.clone();
        self.p.on_arrival(&a, slot);
        self.p.on_exec(&a, &x, slot, move |m: &Pk| ls.get(m).cloned(), &|_| false, None);
        self.drain();
    }
    fn drain(&mut self) {
        for o in self.orx.try_iter() { match o { Out::Rec(v) => self.recs.push(v), Out::Line(l) => self.lines.push(l) } }
        self.cmds.extend(self.p.take_cmds());
    }
    fn ev(&self, k: &str) -> Vec<serde_json::Value> { self.recs.iter().filter(|r| r["ev"] == k).cloned().collect() }
    fn token(&mut self, k: u8, s0: u64, whales: &[(Pk, f64)]) -> Tk {
        let mut tk = Tk::new(k);
        self.launches.insert(tk.mint, tk.launch.clone());
        let dev = tk.buy(CREATOR, S / 2);
        self.tx(s0, 1, vec![dev], vec![tk.create()]);
        for (n, (w, x)) in whales.iter().enumerate() { let e = tk.buy_tok(*w, pct(*x)); self.tx(s0, 2 + n as u64, vec![e], vec![]); }
        tk
    }
    fn key(&mut self, j: &str) { self.p.rss73_apply(ctl_parse(j.as_bytes()), "ctl.json"); self.drain(); }
}
fn clock(c: &mut Ctx, z: &mut Tk, from: u64, to: u64) { for s in from..=to { let e = z.buy([0x2F; 32], 1_000_000); c.tx(s, 900, vec![e], vec![]); } }

/// dip26's skips (no holder at the check, a dump too old): the records of a run
fn scenario(keys: Option<&str>) -> Ctx {
    let mut c = Ctx::new();
    if let Some(k) = keys { c.key("{}"); c.key(k); }
    let (a, b) = ([0xA1u8; 32], [0xB1u8; 32]);
    let mut z = c.token(90, 1000, &[]);
    let mut t1 = c.token(1, 1000, &[(a, 7.0), (b, 5.9)]);
    let d = t1.sell_tok(a, pct(7.0)); c.tx(1002, 5, vec![d], vec![]);
    let mut t3 = c.token(3, 1000, &[(a, 7.0), (b, 8.0)]);
    clock(&mut c, &mut z, 1003, 1141);
    let d = t3.sell_tok(a, pct(7.0)); c.tx(1142, 5, vec![d], vec![]);
    clock(&mut c, &mut z, 1143, 1146);
    c
}
/// the records but dip73's, each without its top-level wall-clock "t" (a skip record keeps its dump's feed time)
fn without73(r: &[serde_json::Value]) -> Vec<serde_json::Value> {
    r.iter().filter(|x| x["ev"] != "presend_live_rearm_skip_shadow" && x.get("dip73").is_none())
        .map(|x| { let mut y = x.clone(); if let Some(o) = y.as_object_mut() { o.remove("t"); } y }).collect()
}

#[test]
fn dip73_rss_keys_and_sampling() {
    let c = ctl_parse(b"{}").unwrap();
    assert!(!c.any && c.mode.is_none());
    let c = ctl_parse(br#"{"rearm_skip_shadow": "log", "rearm_skip_shadow_rate": 0.25, "rearm_skip_shadow_per_min": 60}"#).unwrap();
    assert_eq!((c.mode, c.rate, c.cap, c.any), (Some(Ok(true)), Some(Ok(0.25)), Some(Ok(60)), true));
    assert_eq!(ctl_parse(br#"{"rearm_skip_shadow": "off"}"#).unwrap().mode, Some(Ok(false)));
    for j in [r#"{"rearm_skip_shadow": "live"}"#, r#"{"rearm_skip_shadow_rate": 2}"#, r#"{"rearm_skip_shadow_per_min": 0}"#] {
        let c = ctl_parse(j.as_bytes()).unwrap();
        assert!([c.mode.map(|x| x.is_err()), c.rate.map(|x| x.is_err()), c.cap.map(|x| x.is_err())].contains(&Some(true)), "{j}");
    }
    // the filter skips in full, the rest at the rate
    for w in FULL { assert_eq!(rate_of(w, 0.1), 1.0, "{w}"); }
    for w in ["rearm_wh_loss", "rearm_m2_unseen", "rearm_cap", "rearm_cr_loss", "rearm_toolmark"] { assert_eq!(rate_of(w, 0.1), 1.0, "{w}: a filter, full"); }
    assert_eq!((rate_of("rearm_age", 0.1), rate_of("rearm_no_holder", 0.3), rate_of("rearm_blocked_live_armed", 0.1)), (0.1, 0.3, 0.1));
    // the draw: deterministic per dump signature, ~the rate over many
    let sig = |i: u64| { let mut s = [0u8; 64]; s[..8].copy_from_slice(&i.to_le_bytes()); s[9] = 0x73; s };
    let n = (0..20_000u64).filter(|i| drawn(&sig(*i), 0.1)).count();
    assert!((1_700..2_300).contains(&n), "{n}");
    assert!((0..100u64).all(|i| drawn(&sig(i), 0.1) == drawn(&sig(i), 0.1)));
    assert!((0..100u64).all(|i| drawn(&sig(i), 1.0) && !drawn(&sig(i), 0.0)));
}

/// THE RULE: absent / "off" = dip72 (no record, no line); "log" = the same records, lines and commands + the shadow records only
#[test]
fn dip73_rss_absent_off_and_log() {
    let base = scenario(None);
    assert!(base.p.rss73.ctl.is_none() && !base.p.rss73.used && base.p.rss73_status().is_empty() && base.p.rss73_finish().is_none());
    let sk = base.ev("presend_live_skip");
    assert_eq!(sk.iter().map(|x| x["why"].as_str().unwrap()).collect::<Vec<_>>(), vec!["rearm_no_holder", "rearm_age"]);
    let off = scenario(Some(r#"{"rearm_skip_shadow": "off"}"#));
    assert_eq!(without73(&off.recs), without73(&base.recs));
    assert!(off.ev("presend_live_rearm_skip_shadow").is_empty());
    // log at rate 1: one shadow per skip, after it, tagged; nothing else changes (records, commands, armed windows)
    let log = scenario(Some(r#"{"rearm_skip_shadow": "log", "rearm_skip_shadow_rate": 1.0}"#));
    assert_eq!(without73(&log.recs), without73(&base.recs), "the same records but the shadows");
    assert_eq!(format!("{:?}", log.cmds), format!("{:?}", base.cmds), "the same chain work (none from the shadow)");
    assert_eq!(log.p.armed, base.p.armed);
    let sh = log.ev("presend_live_rearm_skip_shadow");
    assert_eq!(sh.len(), 2);
    let (s0, s1) = (&sh[0], &sh[1]);
    assert_eq!((s0["why"].as_str(), s0["dump"]["slot"].as_u64(), s0["lo"].as_u64(), s0["hi"].as_u64()), (Some("rearm_no_holder"), Some(1002), Some(1005), Some(1025)));
    assert_eq!((s1["why"].as_str(), s1["lo"].as_u64(), s1["hi"].as_u64()), (Some("rearm_age"), Some(1145), Some(1165)));
    assert_eq!((s0["drop"].as_f64(), s0["sample"].as_f64(), s0["size"].as_u64().is_some(), s0["k"].as_u64().is_some()), (Some(log.p.cfg.drop), Some(1.0), true, true));
    let ix = |r: &[serde_json::Value], ev: &str, why: &str| r.iter().position(|x| x["ev"] == ev && x["why"] == why).unwrap();
    assert!(ix(&log.recs, "presend_live_skip", "rearm_no_holder") < ix(&log.recs, "presend_live_rearm_skip_shadow", "rearm_no_holder"), "after its skip record");
    assert!(log.lines.iter().any(|l| l.contains("RA SKIP SHADOW LOG")), "{:?}", log.lines);
    assert!(log.p.rss73_status().contains("written 2"));
    // the default rate 0.1 on these two high-volume reasons: the deterministic draw decides; the per-minute cap stops the rest
    let d = scenario(Some(r#"{"rearm_skip_shadow": "log"}"#));
    let n = d.ev("presend_live_rearm_skip_shadow").len() as u64;
    assert_eq!(n + d.p.rss73.n.out_rate, 2);
    let capped = scenario(Some(r#"{"rearm_skip_shadow": "log", "rearm_skip_shadow_rate": 1.0, "rearm_skip_shadow_per_min": 1}"#));
    assert_eq!((capped.ev("presend_live_rearm_skip_shadow").len(), capped.p.rss73.n.out_cap), (1, 1));
}
