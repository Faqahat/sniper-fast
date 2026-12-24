// =====================================================================================================================
// dip92 engine tests: RECON "rec1" (ps92_rec1.rs; the pure core's own tests: src/recon.rs, the touched-token list: src/rectap.rs)
//  * the keys, the defaults, the first-read hold, refusals, change records; dip91's tap runs for it alone and stops with it
//  * THE GOLDEN: absent / off = dip90's digest; log and a held live = the same digest once its own records are cut
//  * LOG end to end: listed tries -> the ON slot -> its run -> rec1_window_end (what the common paper reads); what keeps a slot from
//    being used; no usable list = nothing (fail closed); the slot cap
//  * LIVE: the window, the approved slots, a try, the fill with its "behind" tag, the position on the re-arm path, realized, cooldown,
//    budgets; superseded by T2 / RA; the mode; the caps
//  * THE SENDER THREAD (dry): it sends only in approved slots
// =====================================================================================================================
use super::*;
use super::super::dip63_golden_tests as gold;
use super::super::dip65_tests::{cut_key, golden_ra_lines, ra_digest, CTL_R124ISH, DIP63_GOLDEN_RA};
use arbx::dip::{CreateEvent, TradeEvent};
use arbx::feeds::RecTx;
use arbx::rectap::{self as rt, Kind, List};
type POut = pslive::Out;

const USER: Pk = [0x5Au8; 32];
const CREATOR: Pk = [0xC1u8; 32];
const S: u64 = 1_000_000_000;
const G: Pk = [0xA1u8; 32];
const X: Pk = [0xE1u8; 32];
const BAD: Pk = [0xBDu8; 32];
/// listed rivals: 0.010 + 0.007 = 0.017 in one slot is ON two slots later
const R1: Pk = [0xB1u8; 32];
const R2: Pk = [0xB2u8; 32];
const RE_ON: [&str; 4] = ["--presend-live-rearm", "on", "--presend-live-rearm-size-sol", "0.3"];

fn pct(x: f64) -> u64 { (x / 100.0 * pl::SUPPLY) as u64 }
fn parse(j: &str) -> std::result::Result<Ctl, String> { ctl_parse(j.as_bytes(), 1_000_000_000) }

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

struct Ctx { p: PsLive, atx: crossbeam_channel::Sender<Att>, orx: crossbeam_channel::Receiver<POut>, rtx: crossbeam_channel::Sender<RecTx>, launches: HashMap<Pk, Launch>,
    recs: Vec<serde_json::Value>, lines: Vec<String>, cmds: Vec<Cmd>, seq: u64 }
impl Ctx {
    fn new(extra: &[&str]) -> Ctx {
        let mut a: Vec<String> = ["snipe_engine", "--dip", "--live", "--presend-shadow", "--presend-live", "--presend-live-routes", "default=helius-ps", "--presend-live-max-fills", "100",
            "--presend-live-fee-budget-sol", "0.1", "--presend-live-size-sol", "0.4"].iter().map(|s| s.to_string()).collect();
        a.extend(extra.iter().map(|s| s.to_string()));
        let cfg = Cfg::from_argv(&a, &arbx::presend::Params::default(), true, 1_000_000_000).unwrap().unwrap();
        let (p, atx, orx) = PsLive::for_test(cfg, USER);
        let (rtx, _) = crossbeam_channel::bounded(1);
        let mut c = Ctx { p, atx, orx, rtx, launches: HashMap::new(), recs: Vec::new(), lines: Vec::new(), cmds: Vec::new(), seq: 0 };
        c.drain();
        c
    }
    /// the control keys (JSON members); the tap's channel becomes the test's own (the feed's is one per process); no loader thread
    fn keys(&mut self, j: &str) {
        let was = self.p.bh90.rec.tap;
        self.p.bh90.rec.loading = true;
        self.p.rec1_apply(parse(&format!("{{{j}}}")), "t");
        self.p.bh90.rec.loading = false;
        if self.p.bh90.rec.tap && !was { let (tx, rx) = crossbeam_channel::bounded(4096); self.rtx = tx; self.p.bh90.rec.rx = Some(rx); }
        self.drain();
    }
    /// log at the first read, then live (not held), then the list
    fn live(&mut self, more: &str) {
        let m = if more.is_empty() { String::new() } else { format!(", {more}") };
        self.keys(&format!(r#""rec1": "log"{m}"#)); self.keys(&format!(r#""rec1": "live"{m}"#));
        assert_eq!(self.p.rec1_mode(), M3::Live);
        self.list();
    }
    fn list(&mut self) {
        let made = arbx::feeds::clock::now_ns() / 1_000_000_000;
        let l = List { m: [(rt::head(&R1), 0.010), (rt::head(&R2), 0.007)].into_iter().collect(), made, to_slot: self.p.sh.cur_slot() };
        self.p.rec91_list_set(Ok(l));
        self.tries(&[0xEE; 32], 1, R1, Kind::Noop); self.p.rec91_drain(); self.drain();
    }
    fn tx(&mut self, slot: u64, idx: u64, trades: Vec<TradeEvent>, creates: Vec<CreateEvent>) {
        let mut sig = [0u8; 64]; sig[..8].copy_from_slice(&slot.to_be_bytes()); sig[8..16].copy_from_slice(&idx.to_be_bytes()); sig[16] = 0x92;
        if let Some(m) = trades.first().map(|t| t.mint).or_else(|| creates.first().map(|c| c.mint)) { sig[17..49].copy_from_slice(&m); }
        self.tx_sig(slot, idx, sig, [0x77; 32], trades, creates);
    }
    fn tx_sig(&mut self, slot: u64, idx: u64, sig: [u8; 64], payer: Pk, trades: Vec<TradeEvent>, creates: Vec<CreateEvent>) {
        let x = arbx::feeds::ExecInfo { index: idx, fee: 5_000, ok: true, trades, creates, mayhem: false };
        let a = arbx::feeds::Arrival { feed: 0, slot, t_rx: slot * 1_000_000 + idx, t_decoded: slot * 1_000_000 + idx, executed: Some(true),
            tx: arbx::tx::Tx { sig, keys: vec![payer], ..Default::default() }, poh: None, raw: arbx::feeds::RawTx::None, exec: Some(Arc::new(x.clone())) };
        let ls = self.launches.clone();
        self.p.on_arrival(&a, slot);
        self.p.on_exec(&a, &x, slot, move |m: &Pk| ls.get(m).cloned(), &|_| false, None);
        self.drain();
    }
    fn attempt(&mut self, w: u64, mint: Pk, slot: u64) -> [u8; 64] {
        self.seq += 1;
        let mut sg = [0u8; 64]; sg[..8].copy_from_slice(&self.seq.to_be_bytes()); sg[8] = 0x92; sg[9] = 0xA7;
        self.atx.send(Att { sp: None, w, n: self.seq as u32, mint, sig: sg, tag: pl::PS_TAG | (0xD92A << 32) | self.seq, path: "helius-ps".into(), client: "JitoLabs".into(), slot, deadline: slot + 1,
            lim: 1.0, min_out: 1, p_sign: 1.0, sign_pos: (slot, 0, 0), t_send: slot * 1_000_000, roles: pl::Roles { guard: Some(2), ata: Some(3), buy: Some(5), tip: Some(6) },
            tip: 200_000, wst: "written", ob6: 0.0, grd: pslive::Grd::default(), fa: None, bd: None, x46: Default::default(), rf: None, rg: None, rv7: None }).unwrap();
        self.p.drain_atts();
        sg
    }
    fn fill(&mut self, tk: &mut Tk, sig: [u8; 64], slot: u64, idx: u64, sol: u64) -> TradeEvent {
        let e = tk.buy(USER, sol);
        self.tx_sig(slot, idx, sig, USER, vec![e.clone()], vec![]);
        e
    }
    fn drain(&mut self) {
        for o in self.orx.try_iter() { match o { POut::Rec(v) => self.recs.push(v), POut::Line(l) => self.lines.push(l) } }
        self.cmds.extend(self.p.take_cmds());
    }
    fn ev(&self, k: &str) -> Vec<serde_json::Value> { self.recs.iter().filter(|r| r["ev"] == k).cloned().collect() }
    fn evm(&self, k: &str, m: &Pk) -> Vec<serde_json::Value> { self.recs.iter().filter(|r| r["ev"] == k && r["mint"] == b58(m).as_str()).cloned().collect() }
    fn token(&mut self, k: u8, s0: u64, ins: &[(Pk, f64)]) -> Tk {
        let mut tk = Tk::new(k);
        self.launches.insert(tk.mint, tk.launch.clone());
        let dev = tk.buy(CREATOR, S / 2);
        self.tx(s0, 1, vec![dev], vec![tk.create()]);
        for (n, (w, x)) in ins.iter().enumerate() { let e = tk.buy_tok(*w, pct(*x)); self.tx(s0, 2 + n as u64, vec![e], vec![]); }
        tk
    }
    fn clock(&mut self, z: &mut Tk, from: u64, to: u64) { for s in from..=to { let e = z.buy([0x2F; 32], 1_000_000); self.tx(s, 900, vec![e], vec![]); } }
    fn tries(&mut self, mint: &Pk, slot: u64, payer: Pk, kind: Kind) { self.rtx.send(RecTx { slot, idx: 1, t_rx: arbx::feeds::clock::now_ns(), kind, payer: rt::head(&payer), keys: vec![payer, *mint, [0x0C; 32]] }).unwrap(); }
    /// both listed rivals try `mint` in `slot`: slot + 2 is ON
    fn both(&mut self, mint: &Pk, slot: u64) { self.tries(mint, slot, R1, Kind::Early); self.tries(mint, slot, R2, Kind::Buy); }
    fn core(&self) -> &Core { self.p.rec1.core.as_ref().expect("the core runs") }
    fn x(&self) -> &x90::XArm { &self.p.x90.arms[REC1] }
    fn off_slot(&self, w: u64, s: u64) -> bool { send_ok(&self.p.sh.f47.rec1, w, s, true) }
}
fn sold(c: Option<u64>, sigs: &[&str], qty: u64) -> SellOut {
    SellOut { sold_at: c, sigs: sigs.iter().map(|s| (s.to_string(), true, 1_200_000)).collect(), last: None, attempts: sigs.len() as u32, last_qty: (qty, true), first_send_us: None }
}

#[test]
fn dip92_rec1_ctl_parse_and_defaults() {
    let c = parse(r#"{"bn1": "live", "bn1_cap": 5, "ra_rec_gate": "log", "rec_release": "log", "rec_size_mult": 1.5}"#).unwrap();
    assert!(!c.any && c.errs.is_empty() && c.mode == Kv::Absent && c.vals.iter().all(|v| v.1 == Kv::Absent), "the other parts' keys");
    let c = parse(r#"{"rec1": "live", "rec1_min5": 0.02, "rec1_min2": 0.004, "rec1_max_slots": 50, "rec1_size": 0.25, "rec1_max_windows": 2, "rec1_loss_cap": 0.1, "rec1_botdepth": "run"}"#).unwrap();
    assert!(c.any && c.errs.is_empty() && c.mode == Kv::Val(M3::Live), "{:?}", c.errs);
    for (j, k) in [(r#"{"rec1": "on"}"#, "rec1"), (r#"{"rec1_min5": -1}"#, K_MIN5), (r#"{"rec1_min2": "x"}"#, K_MIN2), (r#"{"rec1_max_slots": 0}"#, K_MAX), (r#"{"rec1_size": 1.5}"#, "rec1_size"), (r#"{"rec1_slots": 5}"#, "rec1_slots")] {
        let c = parse(j).unwrap();
        assert!(c.any && c.errs.len() == 1 && c.errs[0].0 == k, "{j}: {:?}", c.errs);
    }
    assert!(parse("[]").is_err());
    let k = x90::XKeys::rec1();
    assert_eq!((k.cap, k.limit, k.size, k.k, k.max_windows, k.cooldown, k.exit_slots, k.exit_ms), (3, 0.12, 490_000_000, None, 4, 2, None, None));
    assert_eq!((k.bd_run, k.rg_run, k.max_fills, k.fee_cap, k.loss_cap), (false, false, 80, 600_000_000, 500_000_000));
}

/// the sender's view: unknown windows pass unless the registry says RECON; approved slots only; an ended window stays closed; the closed are pruned
#[test]
fn dip92_rec1_send_ok() {
    let g = Rec1Sh::default();
    assert!(send_ok(&g, 5, 100, false) && !send_ok(&g, 5, 100, true), "no RECON window yet");
    g.put(5);
    let a = g.wins.read().unwrap()[&5].clone();
    a.approve(100); a.approve(101);
    assert_eq!([99, 100, 101, 102].map(|s| send_ok(&g, 5, s, true)), [false, true, true, false]);
    assert!(send_ok(&g, 5, 100, false) && !send_ok(&g, 5, 102, false) && send_ok(&g, 6, 102, false), "the registry's word is not needed for a known window");
    a.approve(108);
    assert!(!send_ok(&g, 5, 100, true) && send_ok(&g, 5, 108, true), "the ring's cell went to slot 108");
    g.close(5); a.approve(109);
    assert!([100, 101, 108, 109].iter().all(|s| !send_ok(&g, 5, *s, false) && !send_ok(&g, 5, *s, true)), "ended: nothing, whatever is approved");
    // a live window outlives the pruning of the closed ones
    g.put(6);
    for id in 7..200 { g.put(id); g.close(id); }
    let w = g.wins.read().unwrap();
    assert!(w.len() == KEEP_CLOSED && w.contains_key(&6) && w.contains_key(&199) && !w.contains_key(&5) && g.n.load(Ordering::Relaxed) == KEEP_CLOSED);
}

/// absent / off: nothing; a live at the first read is HELD; refusals; changes; the tap, the list and the book run for it alone
#[test]
fn dip92_rec1_absent_off_hold_and_the_tap() {
    let _acct = ACCT_TESTS.lock().unwrap_or_else(|e| e.into_inner());
    let mut c = Ctx::new(&RE_ON);
    let (tap0, n0) = (arbx::feeds::rec_tap_on(), c.recs.len()); // one flag per process: another test may have left it on
    c.keys(r#""bn1": "off", "rec_preload": "/x""#);
    c.keys(r#""rec1": "off", "rec1_size": 0.3"#);
    assert!(!c.p.rec1.used && c.p.rec1.core.is_none() && c.recs.len() == n0 && c.p.rec1_fs().is_none() && c.p.rec1_finish().is_none() && !c.p.bh90.rec.tap && !c.p.bh90.force && arbx::feeds::rec_tap_on() == tap0);
    c.p.rec1.first_done = false;
    c.keys(r#""rec1": "live""#);
    assert_eq!((c.p.rec1_mode(), c.x().held), (M3::Log, true));
    assert!(c.ev("presend_live_ledger_mode").iter().any(|r| r["err"] == "held" && r["dip92"] == true) && c.lines.iter().any(|l| l.contains("dip92: \"rec1\" is HELD")));
    assert!(c.p.rec1.core.is_some() && c.p.bh90.rec.tap && !c.p.bh90.rec.on && c.p.bh90.rec.used && c.p.bh90.force && !c.p.bh90.on, "dip91's tap without any dip91 rule");
    assert!(!c.p.sh.f47.rec.on.load(Ordering::Relaxed), "the T2 / RA sender path stays dip90's: no record rule is on");
    c.keys(r#""rec1": "live""#);
    assert_eq!(c.p.rec1_mode(), M3::Log);
    c.keys(r#""rec1": "log""#);
    c.keys(r#""rec1": "live", "rec1_size": 0.25, "rec1_min5": 0.02"#);
    assert_eq!((c.p.rec1_mode(), c.x().k.size, c.p.rec1.p.min5, c.core().p.min5), (M3::Live, 250_000_000, 0.02, 0.02));
    let ch = c.ev("presend_live_ledger_mode").pop().unwrap();
    assert_eq!((ch["ok"].as_bool(), ch["dip92"]["rec1"].as_str(), ch["dip92"]["rec1_size"].as_f64(), ch["was"]["dip92"]["rec1"].as_str()), (Some(true), Some("live"), Some(0.25), Some("log")));
    // a bad value: refused, the old value stays
    c.keys(r#""rec1": "live", "rec1_size": 9, "rec1_min5": 0.02"#);
    assert_eq!((c.x().k.size, c.p.rec1.ctl_errors, c.p.rec1_mode()), (250_000_000, 1, M3::Live));
    // a dip91 rule beside it: the tap stays when the rule goes, and goes with the last user
    c.p.rec91_apply(super::super::ps91_rec::ctl_parse(br#"{"ra_rec_gate": "log"}"#), "t");
    assert!(c.p.bh90.rec.on && c.p.bh90.rec.tap);
    c.p.rec91_apply(super::super::ps91_rec::ctl_parse(b"{}"), "t");
    assert!(!c.p.bh90.rec.on && c.p.bh90.rec.tap && c.p.bh90.rec.book.is_some());
    c.keys("");
    assert!(c.p.rec1.core.is_none() && !c.p.bh90.rec.tap && c.p.bh90.rec.book.is_none() && !c.p.bh90.force && c.p.rec1_mode() == M3::Off);
    // no re-arm path: live refused
    let mut c = Ctx::new(&[]);
    c.keys(r#""rec1": "log""#); c.keys(r#""rec1": "live""#);
    assert!(c.p.rec1_mode() == M3::Log && c.ev("presend_live_ledger_mode").iter().any(|r| r["err"].as_str().is_some_and(|e| e.contains("--presend-live-rearm on"))));
}

/// THE GOLDEN: absent and off = dip90's digest; log and a held live = the same digest once its own records / lines / state parts are cut
#[test]
fn dip92_golden_rec1_absent_off_log_and_held() {
    let _acct = ACCT_TESTS.lock().unwrap_or_else(|e| e.into_inner());
    arbx::feeds::own_fail_watch([0x5Au8; 32]);
    let rt = tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap();
    let _g2 = rt.enter();
    let with = |x: &str| format!("{}, {x}}}", CTL_R124ISH.trim_end().trim_end_matches('}'));
    let p = golden_ra_lines(CTL_R124ISH).expect("testdata/presend_parity.json");
    let (d0, n0, arms0, fills0) = ra_digest(&p);
    assert_eq!(d0, DIP63_GOLDEN_RA, "no rec1 key: dip90 byte for byte");
    let (d, n, ..) = ra_digest(&golden_ra_lines(&with(r#""rec1": "off", "rec1_size": 0.25, "rec1_max_slots": 50"#)).unwrap());
    assert_eq!((d.as_str(), n), (DIP63_GOLDEN_RA, n0), "off: nothing written");
    for keys in [r#""rec1": "log", "rec_preload": "/nonexistent/rec_list.json""#, r#""rec1": "live", "rec_preload": "/nonexistent/rec_list.json""#] {
        let p = golden_ra_lines(&with(keys)).unwrap();
        let mut own = 0usize;
        let ps: Vec<(u8, Vec<String>)> = p.iter().map(|(t, lines)| (*t, lines.iter().filter_map(|l| {
            if let Some(j) = l.strip_prefix("R ") {
                let v: serde_json::Value = serde_json::from_str(j).unwrap();
                if v["ev"].as_str().is_some_and(|e| e.starts_with("rec1_") || e.starts_with("rec_")) || v.get("dip92").is_some() || v.get("dip91").is_some() { own += 1; return None; }
                Some(l.clone())
            } else if let Some(j) = l.strip_prefix("F ") {
                let x = cut_key(j, "dip91_rec").unwrap_or_else(|| j.to_string());
                Some(format!("F {}", cut_key(&x, "dip92_recon").unwrap_or(x)))
            } else if l.starts_with("L ") {
                if l.contains("LEDGER MODES dip92") || l.contains("LEDGER MODES dip91") || l.starts_with("L REC1 status") || l.starts_with("L REC status") || l.starts_with("L   REC ") { own += 1; return None; }
                Some(l.clone())
            } else { Some(l.clone()) }
        }).collect())).collect();
        let (d, n, arms, fills) = ra_digest(&ps);
        eprintln!("dip92 golden, {keys}: {n} lines after the cut ({own} own records / lines out; {arms} re-arm arms, {fills} re-arm fills), sha256 {d}");
        assert!(own >= 2 && (arms, fills) == (arms0, fills0));
        assert_eq!(d, DIP63_GOLDEN_RA, "{keys} must not change any other record");
    }
}

/// LOG: listed tries -> the ON slot -> the run and its record; a gap; what keeps a slot from being used; fail closed without a list
#[test]
fn dip92_rec1_log_end_to_end() {
    let _acct = ACCT_TESTS.lock().unwrap_or_else(|e| e.into_inner());
    let mut c = Ctx::new(&RE_ON);
    c.keys(r#""rec1": "log", "rec1_max_slots": 6"#);
    let mut z = c.token(90, 1000, &[]);
    let t1 = c.token(1, 1000, &[(G, 3.0)]);
    // no list yet: nothing is ON whatever comes in (fail closed)
    c.both(&t1.mint, 1001);
    c.clock(&mut z, 1002, 1004);
    assert!(c.core().n.looks == 0 && c.p.rec1.n.open_loop >= 3 && c.ev("rec1_arm").is_empty());
    c.list();
    // tries in slot 1010 (0.017) and 1011: slots 1012 and 1013 are ON, each looked at before it begins
    c.clock(&mut z, 1010, 1010);
    c.both(&t1.mint, 1010);
    c.clock(&mut z, 1011, 1011);
    let a = c.evm("rec1_arm", &t1.mint).pop().expect("the run opens one slot ahead");
    assert_eq!((a["lo"].as_u64(), a["mode"].as_str(), a["r2"].as_f64(), a["r5"].as_f64(), a["used"].as_u64(), a["age"].as_u64(), a["w"].is_null(), a["size"].as_u64(), a["limit"].as_f64()),
        (Some(1012), Some("log"), Some(0.017), Some(0.017), Some(0), Some(12), true, Some(490_000_000), Some(0.12)));
    c.tries(&t1.mint, 1011, R1, Kind::Noop);
    c.clock(&mut z, 1012, 1013);
    assert!(c.evm("rec1_window_end", &t1.mint).is_empty(), "slot 1013 is still running (REC5 0.027, REC2 0.010)");
    // slot 1012's tries: only 0.010 in REC5's newest slot is fine, but nothing in 1012: slot 1014 is OFF
    c.clock(&mut z, 1014, 1014);
    let e = c.evm("rec1_window_end", &t1.mint).pop().unwrap();
    assert_eq!((e["lo"].as_u64(), e["hi"].as_u64(), e["why"].as_str(), e["w"].is_null(), e["k"].as_u64(), e["size"].as_u64(), e["drop"].as_f64(), e["r5_max"].as_f64()),
        (Some(1012), Some(1013), Some("off"), true, Some(c.p.cfg.k), Some(490_000_000), Some(0.12), Some(0.027)));
    assert!(ps70_paper::wanted("rec1_window_end") && !ps70_paper::wanted("rec1_arm"), "the common paper reads the run's end");
    assert!(!c.p.armed.contains_key(&t1.mint) && c.x().n.live_arms == 0, "log: nothing armed");
    // a LATE try (slot 1015's, in only after slot 1016 began) still counts at the second look
    c.clock(&mut z, 1016, 1016);
    c.both(&t1.mint, 1015);
    c.clock(&mut z, 1017, 1017);
    assert_eq!(c.evm("rec1_arm", &t1.mint).last().unwrap()["lo"], 1017);
    // (b) a token a T2 window holds is left alone, said once; its slot is not counted
    let mut t2 = c.token(2, 1020, &[(G, 3.0)]);
    let e = t2.buy_tok(X, pct(6.0)); c.tx(1022, 5, vec![e], vec![]);
    let wt = c.p.armed[&t2.mint];
    c.both(&t2.mint, 1022); c.clock(&mut z, 1023, 1023); c.both(&t2.mint, 1023); c.clock(&mut z, 1024, 1024);
    let sk = c.evm("rec1_skip", &t2.mint);
    assert_eq!((sk.len(), sk[0]["why"].as_str(), sk[0]["detail"].as_str(), sk[0]["slot"].as_u64(), c.core().used(&t2.mint)), (1, Some("overlap_armed"), Some("t2"), Some(1024), 0));
    assert_eq!(c.p.armed[&t2.mint], wt);
    // (c) a T2 window ARMING ends the would-run ("superseded")
    let mut t3 = c.token(3, 1030, &[(G, 3.0)]);
    c.both(&t3.mint, 1031); c.clock(&mut z, 1032, 1033);
    assert!(c.core().run(&t3.mint).is_some());
    let e = t3.buy_tok(X, pct(6.0)); c.tx(1033, 905, vec![e], vec![]);
    let e = c.evm("rec1_window_end", &t3.mint).pop().unwrap();
    assert_eq!((e["why"].as_str(), e["lo"].as_u64(), e["hi"].as_u64()), (Some("superseded"), Some(1033), Some(1033)));
    // (d) the slot cap: 6 used slots a token
    let t4 = c.token(4, 1040, &[]);
    for s in 1041..=1050 { c.both(&t4.mint, s); c.clock(&mut z, s + 1, s + 1); }
    assert_eq!((c.core().used(&t4.mint), c.evm("rec1_skip", &t4.mint).pop().unwrap()["why"].as_str()), (6, Some("max_slots")));
    // (e) a token whose curve is not the standard one
    let mut t5 = c.token(5, 1060, &[]);
    t5.v += 7 * S;
    let e = t5.buy(G, S / 10); c.tx(1061, 3, vec![e], vec![]);
    c.both(&t5.mint, 1061); c.clock(&mut z, 1062, 1063);
    assert_eq!((c.evm("rec1_skip", &t5.mint)[0]["why"].as_str(), c.core().used(&t5.mint)), (Some("non_standard"), 0));
    // the tap goes silent: nothing is ON any more
    let on = c.core().n.on;
    c.p.sh.f47.rec.last_ns.store(1, Ordering::Relaxed);
    c.p.rec1.clock = 1063;
    c.clock(&mut z, 1064, 1064);
    assert!(c.core().n.on == on);
    let fin = c.p.finish(1100, None);
    assert_eq!((fin["dip92_recon"]["mode"].as_str(), fin["dip92_recon"]["core"]["used"].as_u64(), fin["dip92_recon"]["open"].as_u64()), (Some("log"), Some(10), Some(0)));
    assert!(fin["dip91_rec"].is_object(), "the list and the tap say their state");
}

/// LIVE: the window and its approved slots; a try, the fill (tagged "behind"), the position on the re-arm path, the realized result, the
/// cooldown, the loss budget
#[test]
fn dip92_rec1_live_window_fill_realized_and_budget() {
    let _acct = ACCT_TESTS.lock().unwrap_or_else(|e| e.into_inner());
    arbx::feeds::own_fail_watch(USER);
    let inflight0 = ACCT.inflight.load(Ordering::SeqCst);
    let mut c = Ctx::new(&RE_ON);
    let mut z = c.token(90, 1000, &[]);
    // a token whose last trade is older than the switch-on: no curve known yet, not used (counted)
    let old = c.token(9, 1000, &[(G, 3.0)]);
    c.live(r#""rec1_loss_cap": 0.05"#);
    c.both(&old.mint, 1002); c.clock(&mut z, 1003, 1003);
    assert_eq!((c.p.rec1.n.no_curve, c.core().n.on, c.p.armed.len()), (1, 1, 0));
    let mut tk = c.token(1, 1004, &[(G, 3.0), (X, 5.5)]);
    c.clock(&mut z, 1010, 1010);
    c.both(&tk.mint, 1010);
    c.clock(&mut z, 1011, 1011);
    let w = *c.p.armed.get(&tk.mint).unwrap_or_else(|| panic!("armed before slot 1012 begins: {:?} {:?}", c.recs, c.core().n));
    assert!(c.p.rearm_w(w) && c.p.x90_arm_of(w) == Some(REC1));
    {
        let g = c.p.sh.wins.lock().unwrap();
        let sw = g.iter().find(|s| s.id == w).unwrap();
        assert_eq!((sw.spend, sw.rearm, sw.en_slot, sw.vsol, sw.vtok), (490_000_000, true, 1015, tk.v, tk.t));
        assert_eq!(x90::get(w), Some(x90::XW { arm: REC1 as u8, drop: 0.12, bd_run: false, rg_run: false }));
        assert_eq!((att_drop(sw, &c.p.cfg), x90::kind_of(w)), (0.12, Some("rec1")));
    }
    assert_eq!((c.off_slot(w, 1011), c.off_slot(w, 1012), c.off_slot(w, 1013), c.off_slot(w + 1, 1012)), (false, true, false, false), "only the approved slot");
    let arm = c.ev("presend_live_arm").pop().unwrap();
    assert_eq!((arm["kind"].as_str(), arm["w"].as_u64(), arm["spend"].as_u64(), arm["slot"].as_u64(), arm["r5"].as_f64(), arm["gates"].clone()), (Some("rec1"), Some(w), Some(490_000_000), Some(1012), Some(0.017), serde_json::json!({"botdepth": "off", "rivalgate": "off"})));
    assert_eq!(c.evm("rec1_arm", &tk.mint).pop().unwrap()["w"].as_u64(), Some(w));
    // slot 1013 is off, slot 1014 is on again: the SAME window, its last slot moved; a new run on it
    c.clock(&mut z, 1012, 1012);
    c.both(&tk.mint, 1012);
    c.clock(&mut z, 1013, 1013);
    assert_eq!((c.p.armed[&tk.mint], c.off_slot(w, 1013), c.off_slot(w, 1014), c.p.wins[&w].en_slot, c.p.rec1.n.arms, c.x().n.live_arms), (w, false, true, 1017, 2, 1));
    let we = c.evm("rec1_window_end", &tk.mint).pop().unwrap();
    assert_eq!((we["lo"].as_u64(), we["hi"].as_u64(), we["w"].as_u64()), (Some(1012), Some(1012), Some(w)), "a run with a live window says it: no dry window in the paper");
    // our try; a dump, a rival's buy, our fill behind them
    let sig = c.attempt(w, tk.mint, 1014);
    assert_eq!((c.x().n.tries, c.p.rm.as_ref().unwrap().st.sent), (1, 0));
    let d = tk.sell_tok(X, pct(5.5)); c.tx(1014, 7, vec![d], vec![]);
    let e = tk.buy(BAD, S / 10); c.tx(1014, 8, vec![e], vec![]);
    let f = c.fill(&mut tk, sig, 1014, 9, 480_000_000);
    let pos = &c.p.pos[&tk.mint];
    assert_eq!((pos.spend, pos.rearm, pos.tokens, pos.w), (490_000_000, true, f.tok, w));
    let fill = c.ev("presend_live_fill").pop().unwrap();
    assert_eq!((fill["kind"].as_str(), fill["rec1"]["slot"].as_u64(), fill["rec1"]["r5"].as_f64(), fill["rec1"]["name"].as_str()), (Some("rec1"), Some(1012), Some(0.017), Some("RECON")));
    assert!(!c.p.bh90.on && fill["behind"].is_object(), "the behind tag is always on for this arm: {fill}");
    let dis = c.ev("presend_live_disarm").pop().unwrap();
    assert_eq!((dis["kind"].as_str(), dis["why"].as_str(), dis["rec1"]["sent"].as_u64()), (Some("rec1"), Some("filled"), Some(1)));
    let we = c.evm("rec1_window_end", &tk.mint).pop().unwrap();
    assert_eq!((we["why"].as_str(), we["lo"].as_u64(), we["w"].as_u64()), (Some("filled"), Some(1014), Some(w)));
    assert!(c.lines.iter().any(|l| l.starts_with(&format!("  PRESEND LIVE FILL w{w} ")) && l.ends_with(" [rec1]")));
    assert!(!c.off_slot(w, 1014) && x90::get(w).is_none(), "the sender's approvals are closed with the window");
    assert!(!send_ok(&c.p.sh.f47.rec1, w, 1014, false) && send_ok(&c.p.sh.f47.rec1, w + 100, 1014, false), "a try taken before the end, asked after it: the registry no longer knows the window, its closed entry does");
    assert_eq!((c.x().n.fills, c.p.st.fills, c.p.rm.as_ref().unwrap().st.fills), (1, 1, 0));
    // the cooldown (2 slots behind the fill), then our open position keeps the token out
    c.both(&tk.mint, 1014); c.clock(&mut z, 1015, 1015);
    assert_eq!(c.evm("rec1_skip", &tk.mint).pop().unwrap()["why"], "cooldown");
    c.both(&tk.mint, 1015); c.clock(&mut z, 1016, 1016);
    assert!(["blocked_position", "blocked_ata_open"].contains(&c.evm("rec1_skip", &tk.mint).pop().unwrap()["why"].as_str().unwrap()) && !c.p.armed.contains_key(&tk.mint), "{:?}", c.evm("rec1_skip", &tk.mint));
    // the RA position's exit; sold, closed, realized under "rec1"
    let ex = c.ev("presend_live_exit").pop().expect("the run's slot timer");
    assert_eq!((ex["kind"].as_str(), ex["w"].as_u64()), (Some("rec1"), Some(w)));
    let Some(Cmd::Sell { pid, .. }) = c.cmds.iter().find(|x| matches!(x, Cmd::Sell { .. })).cloned() else { panic!("{:?}", c.cmds) };
    c.p.on_msg(PsMsg::Sold(tk.mint, pid, 1, sold(Some(1016), &["S1"], f.tok)), &|_| false);
    c.drain();
    let cl = c.ev("presend_live_close").pop().unwrap();
    assert_eq!((cl["kind"].as_str(), cl["result"].as_str()), (Some("rec1"), Some("sold")));
    let Some(Cmd::Realized { rearm: false, wd: Some((kind, field, tag)), .. }) = c.cmds.iter().find(|x| matches!(x, Cmd::Realized { .. })).cloned() else { panic!("{:?}", c.cmds) };
    assert_eq!((kind, field, tag["name"].as_str(), tag["r5"].as_f64()), ("rec1", "rec1", Some("RECON"), Some(0.017)));
    c.p.x90_rz(w).unwrap().send((w, -60_000_000)).unwrap();
    c.p.rec1_tick();
    c.drain();
    assert_eq!((c.x().n.realized, c.p.rec1_mode(), c.x().budget), (-60_000_000, M3::Log, Some("rec1_loss_cap")));
    assert!(c.ev("rec1_budget").len() == 1 && c.lines.iter().any(|l| l.contains("RECON BUDGET REACHED (rec1_loss_cap")));
    c.keys(r#""rec1": "live", "rec1_loss_cap": 0.05"#);
    assert_eq!(c.p.rec1_mode(), M3::Log, "held after a budget");
    c.keys(r#""rec1": "log""#); c.keys(r#""rec1": "live", "rec1_loss_cap": 1.0"#);
    assert_eq!(c.p.rec1_mode(), M3::Live);
    let fin = c.p.finish(1100, None);
    assert_eq!((fin["dip92_recon"]["live"]["fills"].as_u64(), fin["dip92_recon"]["live"]["arms"].as_u64(), fin["rearm"]["fills"].as_u64()), (Some(1), Some(1), Some(0)));
    drop(c);
    assert_eq!(ACCT.inflight.load(Ordering::SeqCst), inflight0);
}

/// LIVE: T2 and RA windows arming take the token over; max_windows; the lapse; the fee budget; the mode leaving live; the stop
#[test]
fn dip92_rec1_live_superseded_caps_lapse_mode() {
    let _acct = ACCT_TESTS.lock().unwrap_or_else(|e| e.into_inner());
    let mut c = Ctx::new(&RE_ON);
    let mut z = c.token(90, 1000, &[]);
    c.live(r#""rec1_max_windows": 2, "rec1_fee_cap": 0.001"#);
    let mut arm = |c: &mut Ctx, z: &mut Tk, tk: &Tk, s: u64| -> Option<u64> { c.both(&tk.mint, s); c.clock(z, s + 1, s + 1); c.p.armed.get(&tk.mint).copied() };
    // a T2 trigger takes it over
    let mut t1 = c.token(1, 1000, &[(G, 3.0)]);
    let w1 = arm(&mut c, &mut z, &t1, 1002).unwrap();
    let e = t1.buy_tok(X, pct(6.0)); c.tx(1004, 5, vec![e], vec![]);
    let wt = c.p.armed[&t1.mint];
    assert!(wt != w1 && !c.p.rearm_w(wt));
    let dis = c.ev("presend_live_disarm").into_iter().find(|r| r["w"] == w1).unwrap();
    assert_eq!((dis["why"].as_str(), dis["kind"].as_str(), c.evm("rec1_window_end", &t1.mint).pop().unwrap()["why"].as_str()), (Some("superseded"), Some("rec1"), Some("superseded")));
    // a re-arm window takes it over at dump + 3
    let mut t2 = c.token(2, 1010, &[(G, 8.0), (BAD, 7.0)]);
    let d = t2.sell_tok(BAD, pct(7.0)); c.tx(1012, 5, vec![d], vec![]);
    let w2 = arm(&mut c, &mut z, &t2, 1012).unwrap();
    assert_eq!(c.p.x90_arm_of(w2), Some(REC1));
    c.clock(&mut z, 1014, 1015);
    let wr = c.p.armed[&t2.mint];
    assert!(wr != w2 && c.p.rearm_w(wr) && c.p.x90_arm_of(wr).is_none(), "the re-arm window holds the token");
    // max_windows 2; then "lapsed" 3 slots behind the last ON slot
    let (t3, t4, t5) = (c.token(3, 1030, &[]), c.token(4, 1030, &[]), c.token(5, 1030, &[]));
    for t in [&t3, &t4, &t5] { c.both(&t.mint, 1031); }
    c.clock(&mut z, 1032, 1032);
    assert_eq!([&t3, &t4, &t5].iter().filter(|t| c.p.armed.contains_key(&t.mint)).count(), 2);
    assert_eq!(c.x().n.not_armed.get("max_windows"), Some(&1));
    let w = [&t3, &t4, &t5].iter().find_map(|t| c.p.armed.get(&t.mint)).copied().unwrap();
    c.clock(&mut z, 1033, 1036);
    assert!(c.p.armed.values().any(|x| *x == w), "until slot 1033 + 3");
    c.clock(&mut z, 1037, 1037);
    assert_eq!(c.ev("presend_live_disarm").into_iter().find(|r| r["w"] == w).map(|r| r["why"].as_str().map(String::from)), Some(Some("lapsed".into())));
    assert!(c.x().by_mint.is_empty() && c.p.sh.f47.rec1.wins.read().unwrap().values().all(|a| a.closed.load(Ordering::Relaxed)));
    // the fee budget
    let t6 = c.token(6, 1040, &[]);
    let w6 = arm(&mut c, &mut z, &t6, 1041).unwrap();
    assert!(c.p.x90_failed(w6, 1_100_000));
    c.drain();
    assert_eq!((c.p.rec1_mode(), c.x().budget, c.p.armed.contains_key(&t6.mint)), (M3::Log, Some("rec1_fee_cap"), false));
    // the mode leaving live
    c.keys(r#""rec1": "log""#); c.keys(r#""rec1": "live""#);
    let t7 = c.token(7, 1050, &[]);
    let w7 = arm(&mut c, &mut z, &t7, 1051).unwrap();
    c.keys(r#""rec1": "log""#);
    assert!(!c.p.armed.contains_key(&t7.mint) && c.ev("presend_live_disarm").iter().any(|r| r["w"] == w7 && r["why"] == "rec1_mode"));
    // the stop
    c.keys(r#""rec1": "live""#);
    c.p.stop("test_stop"); c.drain();
    let t8 = c.token(8, 1060, &[]);
    assert!(arm(&mut c, &mut z, &t8, 1061).is_none());
    assert_eq!(c.evm("rec1_skip", &t8.mint).pop().unwrap()["why"], "stopped");
}

/// THE SENDER THREAD (dry): a RECON window's due tries go out in approved slots only, at its own limit and size; BOUNCER's window beside it
/// is not touched by the approvals
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[allow(clippy::await_holding_lock)]
async fn dip92_rec1_sender_thread() {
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
    // ids far from every other test's (the registry of ps90_x is one per process)
    let (a, b) = (9_200_001u64, 9_200_002u64);
    for (id, arm) in [(a, REC1), (b, x90::BN1)] {
        x90::put(id, x90::XW { arm: arm as u8, drop: 0.12, bd_run: false, rg_run: false });
        let mut w = gold::gold_win(id, true, None, 0);
        w.mint = [id as u8; 32]; w.st_ns = now; w.en_slot = Z + 50; w.pace = pl::Pace::new(now, 12, 60_000_000); w.spend = 490_000_000;
        sh.wins.lock().unwrap().push(w);
    }
    let ap = Arc::new(Appr::default());
    sh.f47.rec1.wins.write().unwrap().insert(a, ap.clone());
    sh.f47.rec1.n.store(1, Ordering::Release);
    ap.approve(Z + 1);
    sh.slot.store(Z, Ordering::Relaxed);
    let (atx, arx) = crossbeam_channel::unbounded::<Att>();
    sh.exited.store(false, Ordering::SeqCst);
    let th = { let sh = sh.clone(); std::thread::spawn(move || sender(sh, sc, out, atx)) };
    let mut recs: Vec<serde_json::Value> = Vec::new();
    let n = |recs: &[serde_json::Value], w: u64, s: u64| recs.iter().filter(|r| r["ev"] == "presend_attempt" && r["w"] == w && r["slot"] == s).count();
    for s in Z..=Z + 5 {
        // Z + 2: the state arms' registry forgets the window (what a window's end does, before the sender's pass is over): still not sent
        if s == Z + 2 { x90::del(a); }
        if s == Z + 3 { ap.approve(Z + 3); }
        // Z + 4, Z + 5: the window has ended (closed): approved or not, nothing goes out
        if s == Z + 4 { ap.close(); ap.approve(Z + 4); ap.approve(Z + 5); }
        sh.slot.store(s, Ordering::Relaxed);
        let t = Instant::now();
        while t.elapsed() < Duration::from_millis(200) { for o in orx.try_iter() { if let POut::Rec(v) = o { recs.push(v); } } std::thread::sleep(Duration::from_millis(2)); }
    }
    let got: Vec<(usize, usize)> = (0..6).map(|i| (n(&recs, a, Z + i), n(&recs, b, Z + i))).collect();
    assert!(got.iter().all(|g| g.1 > 0), "BOUNCER's window sends in every slot: {got:?}");
    assert!(got[0].0 == 0 && got[1].0 > 0 && got[2].0 == 0 && got[3].0 > 0 && got[4].0 == 0 && got[5].0 == 0, "RECON's only in Z+1 and Z+3: {got:?}");
    let r = recs.iter().find(|r| r["ev"] == "presend_attempt" && r["w"] == a).unwrap();
    assert!(r["spend"] == 490_000_000 && r["dry"] == true, "{r}");
    assert!(sh.skips.lock().unwrap().get(SK_OFF).copied().unwrap_or(0) > 0 && sh.f47.rec1.off.load(Ordering::Relaxed) > 0);
    sh.wins.lock().unwrap().clear();
    sh.stop.store(true, Ordering::SeqCst);
    th.join().unwrap();
    x90::del(a); x90::del(b);
    *BLOCKHASH_CACHE.lock().unwrap() = None;
    assert!(arx.try_iter().next().is_none(), "dry: nothing sent");
}

/// END TO END ON REAL DATA (offline, by hand): RECON at log through on_arrival / on_exec over one run's collector tape (the executed pump txs
/// and the listed rivals' tries, by their block positions); its used slots are compared with rec_replay recon's (cmp_e2e92.py).
/// DIP92_E2E = a directory with meta.txt "<tape run> <lo> <hi> <list file>" (e2e_prep.py's). T2 is kept out by its age filter, RA is off:
/// what the arm itself does
#[test]
#[ignore]
fn dip92_rec1_e2e_replay() {
    let Ok(dir) = std::env::var("DIP92_E2E") else { eprintln!("DIP92_E2E not set"); return };
    let _acct = ACCT_TESTS.lock().unwrap_or_else(|e| e.into_inner());
    let meta: Vec<String> = std::fs::read_to_string(format!("{dir}/meta.txt")).unwrap().split_whitespace().map(String::from).collect();
    let (run, lo, hi) = (meta[0].clone(), meta[1].parse::<u64>().unwrap(), meta[2].parse::<u64>().unwrap());
    let mut list = List::default();
    for x in std::fs::read_to_string(&meta[3]).unwrap().lines() { let mut f = x.split_whitespace(); list.m.insert(f.next().unwrap().parse().unwrap(), f.next().unwrap().parse().unwrap()); }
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
    let mut c = Ctx::new(&["--presend-live-min-age-slots", "1000000"]);
    c.keys(r#""rec1": "log""#);
    list.made = arbx::feeds::clock::now_ns() / 1_000_000_000; list.to_slot = hi;
    c.p.rec91_list_set(Ok(list));
    let (big, rx) = crossbeam_channel::unbounded(); c.rtx = big; c.p.bh90.rec.rx = Some(rx);
    use std::io::Write as _;
    let mut out = std::io::BufWriter::new(std::fs::File::create(format!("{dir}/out92.jsonl")).unwrap());
    let mut us = Ring::default();
    let mut la: FxHashMap<Pk, Launch> = FxHashMap::default();
    let (mut k, t0) = (0usize, Instant::now());
    let (mut n_t2, mut n_skip) = (0u64, 0u64);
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
        let mut sig = [0u8; 64]; sig[..8].copy_from_slice(&t.slot.to_be_bytes()); sig[8..16].copy_from_slice(&(t.idx as u64).to_be_bytes()); sig[16] = 0x92;
        let a = arbx::feeds::Arrival { feed: 0, slot: t.slot, t_rx: arbx::feeds::clock::now_ns(), t_decoded: 0, executed: Some(true), tx: arbx::tx::Tx { sig, keys: vec![t.payer], ..Default::default() }, poh: None, raw: arbx::feeds::RawTx::None, exec: Some(Arc::new(x.clone())) };
        let t1 = Instant::now();
        c.p.on_arrival(&a, t.slot);
        c.p.on_exec(&a, &x, t.slot, |m: &Pk| la.get(m).cloned(), &|_| false, None);
        us.add(t1.elapsed().as_nanos() as f32 / 1e3);
        c.drain();
        for r in c.recs.drain(..) { let e = r["ev"].as_str().unwrap_or(""); if e == "rec1_window_end" || e == "rec1_skip" { if e == "rec1_skip" { n_skip += 1; } writeln!(out, "{r}").unwrap(); } else if e == "presend_live_arm" { n_t2 += 1; } }
        c.lines.clear(); c.cmds.clear();
    }
    let fin = c.p.finish(hi + 100, None);
    c.drain();
    for r in c.recs.drain(..) { if r["ev"] == "rec1_window_end" { writeln!(out, "{r}").unwrap(); } }
    let (p50, p99) = us.pct(); let (a50, a99) = c.p.rec1.us_tx.pct(); let (s50, s99) = c.p.rec1.us_slot.pct();
    eprintln!("dip92 e2e: {run} slots {lo}..{hi}: {} executed pump txs, {} tries; {:.0} s; other arms' windows {n_t2}; skip records {n_skip}; on_arrival + on_exec p50 {p50:.1} p99 {p99:.1} us; RECON's own work per tx p50 {a50:.2} p99 {a99:.2} us, per slot end p50 {s50:.1} p99 {s99:.1} us",
        txs.len(), tr.len(), t0.elapsed().as_secs_f64());
    eprintln!("dip92 e2e run_end: {}", fin["dip92_recon"]);
}
