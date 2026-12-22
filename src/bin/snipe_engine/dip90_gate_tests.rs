// =====================================================================================================================
// dip90 part 3 GATE TAP engine tests (ps90_gate.rs; the pure core's own tests: src/gatetap.rs; the feed side: src/feeds/mod.rs
// dip90_gate_tap_feed_side)
//  * the keys: ranges, refusals ("ra_gate": "live" runs as log; "ra_gate_mult" > 1; "sh1" / sh1_*; a misspelled key), the change
//    record {"dip90": {changed keys}}
//  * no key / every key at its off value: nothing at all; THE GOLDEN: absent and off = dip89's digest; "gate_tap": "on" and
//    "ra_gate": "log" = the same digest once this part's own records / lines / fields are cut (no decision moved)
//  * the pure verdict; THE SENDER's record function on its own copy (T2 / RA / another arm's / a probe's record; a busy copy; stale)
//  * the tap -> the book -> the records: the channel's messages drained at the end of on_exec; ours / no token / two tokens / the
//    same tx twice are not counted; a T2 and an RA arm record, the tries' records, the fill and the realized record carry the right
//    counts; the RA fill carries its try's verdict (the sender's, or "at": "fill"); the status; run_end; off again
// =====================================================================================================================
use super::*;
use super::super::dip65_tests::{cut_key, golden_ra_lines, ra_digest, CTL_R124ISH, DIP63_GOLDEN_RA};
use arbx::dip::{CreateEvent, TradeEvent};
use arbx::gatetap::Kind;
type POut = pslive::Out;

const USER: Pk = [0x5Au8; 32];
const CREATOR: Pk = [0xC1u8; 32];
const S: u64 = 1_000_000_000;
const G: Pk = [0xA1u8; 32];
const BAD: Pk = [0xBDu8; 32];
const X: Pk = [0xE1u8; 32];
/// two gate bots (their own programs are not in a GateTx: the feed side classified it)
const B1: Pk = [0xB1u8; 32];
const B2: Pk = [0xB2u8; 32];
const RE_ON: [&str; 4] = ["--presend-live-rearm", "on", "--presend-live-rearm-size-sol", "0.3"];

fn pct(x: f64) -> u64 { (x / 100.0 * pl::SUPPLY) as u64 }
fn parse(j: &str) -> std::result::Result<Ctl, String> { ctl_parse(j.as_bytes()) }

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

struct Ctx { p: PsLive, atx: crossbeam_channel::Sender<Att>, orx: crossbeam_channel::Receiver<POut>, gtx: crossbeam_channel::Sender<GateTx>, launches: HashMap<Pk, Launch>,
    recs: Vec<serde_json::Value>, lines: Vec<String>, seq: u64, gseq: u64 }
impl Ctx {
    fn new(extra: &[&str]) -> Ctx {
        let mut a: Vec<String> = ["snipe_engine", "--dip", "--live", "--presend-shadow", "--presend-live", "--presend-live-routes", "default=helius-ps", "--presend-live-max-fills", "100",
            "--presend-live-fee-budget-sol", "0.1", "--presend-live-size-sol", "0.4"].iter().map(|s| s.to_string()).collect();
        a.extend(extra.iter().map(|s| s.to_string()));
        let cfg = Cfg::from_argv(&a, &arbx::presend::Params::default(), true, 1_000_000_000).unwrap().unwrap();
        let (p, atx, orx) = PsLive::for_test(cfg, USER);
        let (gtx, _) = crossbeam_channel::bounded(1);
        let mut c = Ctx { p, atx, orx, gtx, launches: HashMap::new(), recs: Vec::new(), lines: Vec::new(), seq: 0, gseq: 0 };
        c.drain();
        c
    }
    /// the keys of this part (a JSON object); the tap's channel becomes the test's own (the feed's is one per process)
    fn apply(&mut self, j: &str) {
        self.p.gate90_apply(parse(j), "t");
        if self.p.bh90.gate.on { let (gtx, grx) = crossbeam_channel::bounded(4096); self.gtx = gtx; self.p.bh90.gate.rx = Some(grx); }
        self.drain();
    }
    fn tx(&mut self, slot: u64, idx: u64, trades: Vec<TradeEvent>, creates: Vec<CreateEvent>) {
        let mut sig = [0u8; 64]; sig[..8].copy_from_slice(&slot.to_be_bytes()); sig[8..16].copy_from_slice(&idx.to_be_bytes()); sig[16] = 0x93;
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
    /// a try of window `w` as the sender registers it -> (its signature, its number)
    fn attempt(&mut self, w: u64, mint: Pk, slot: u64) -> ([u8; 64], u32) {
        self.seq += 1;
        let mut sg = [0u8; 64]; sg[..8].copy_from_slice(&self.seq.to_be_bytes()); sg[8] = 0x93; sg[9] = 0xA7;
        self.atx.send(Att { sp: None, w, n: self.seq as u32, mint, sig: sg, tag: pl::PS_TAG | (0xD93A << 32) | self.seq, path: "helius-ps".into(), client: "JitoLabs".into(), slot, deadline: slot + 1,
            lim: 1.0, min_out: 1, p_sign: 1.0, sign_pos: (slot, 0, 0), t_send: slot * 1_000_000, roles: pl::Roles { guard: Some(2), ata: Some(3), buy: Some(5), tip: Some(6) },
            tip: 200_000, wst: "written", ob6: 0.0, grd: pslive::Grd::default(), fa: None, bd: None, x46: Default::default(), rf: None, rg: None, rv7: None }).unwrap();
        self.p.drain_atts();
        (sg, self.seq as u32)
    }
    fn fill(&mut self, tk: &mut Tk, sig: [u8; 64], slot: u64, idx: u64, sol: u64) -> TradeEvent {
        let e = tk.buy(USER, sol);
        self.tx_sig(slot, idx, sig, USER, vec![e.clone()], vec![]);
        e
    }
    fn drain(&mut self) { for o in self.orx.try_iter() { match o { POut::Rec(v) => self.recs.push(v), POut::Line(l) => self.lines.push(l) } } let _ = self.p.take_cmds(); }
    fn ev(&self, k: &str) -> Vec<serde_json::Value> { self.recs.iter().filter(|r| r["ev"] == k).cloned().collect() }
    fn token(&mut self, k: u8, s0: u64, ins: &[(Pk, f64)]) -> Tk {
        let mut tk = Tk::new(k);
        self.launches.insert(tk.mint, tk.launch.clone());
        let dev = tk.buy(CREATOR, S / 2);
        self.tx(s0, 1, vec![dev], vec![tk.create()]);
        for (n, (w, x)) in ins.iter().enumerate() { let e = tk.buy_tok(*w, pct(*x)); self.tx(s0, 2 + n as u64, vec![e], vec![]); }
        tk
    }
    /// the slot clock moves on any executed pump tx: a filler token's small buys, one per slot in [from, to]
    fn clock(&mut self, z: &mut Tk, from: u64, to: u64) { for s in from..=to { let e = z.buy([0x2F; 32], 1_000_000); self.tx(s, 900, vec![e], vec![]); } }
    /// `n` gate tries of `payer` on `mint` in `slot` into the tap's channel (as the feed thread sends them)
    fn tries(&mut self, mint: &Pk, slot: u64, kind: Kind, payer: Pk, n: usize) {
        for _ in 0..n { self.gseq += 1; self.gtx.send(GateTx { slot, idx: self.gseq, sig8: 0x9A7E_0000_0000_0000 | self.gseq, kind, payer, keys: vec![payer, *mint, [0x0C; 32]] }).unwrap(); }
    }
    fn g(&self) -> &GateMain { &self.p.bh90.gate }
    fn sh(&self) -> &GateSh { &self.p.sh.f47.gate }
    fn own(&self) -> usize {
        self.recs.iter().filter(|r| r["ev"].as_str().is_some_and(|e| e.starts_with("gate_tap")) || r.get("dip90").is_some() || r.get("gate").is_some() || r.get("ra_gate").is_some()).count()
            + self.lines.iter().filter(|l| l.contains("dip90") || l.contains("GATE status") || l.contains("GATE TAP") || l.contains(" | GATE tap")).count()
    }
}

#[test]
fn dip90_gate_ctl_parse() {
    let c = parse(r#"{"toolmark": "log", "mc3": "live", "bn1": "log", "rival_gate": "live"}"#).unwrap();
    assert!(!c.any && c.errs.is_empty() && c.tap == Kv::Absent && c.ra == Kv::Absent);
    let c = parse(r#"{"gate_tap": "on", "ra_gate": "log", "ra_gate_min": 2, "ra_gate_slots": 32, "ra_gate_big": 12, "ra_gate_mult": 1.0, "sh1": "off"}"#).unwrap();
    assert!(c.any && c.errs.is_empty(), "{:?}", c.errs);
    assert_eq!((c.tap, c.ra, c.min, c.slots, c.big), (Kv::Val(true), Kv::Val(true), Kv::Val(2), Kv::Val(32), Kv::Val(12)));
    let c = parse(r#"{"gate_tap": "off", "ra_gate": "off"}"#).unwrap();
    assert_eq!((c.tap, c.ra, c.any, c.errs.len()), (Kv::Val(false), Kv::Val(false), true, 0));
    // "ra_gate": "live" is REFUSED with the reason and runs as log
    let c = parse(r#"{"ra_gate": "live"}"#).unwrap();
    assert_eq!((c.ra, c.errs.len()), (Kv::Val(true), 1));
    assert!(c.errs[0].0 == K_RA && c.errs[0].1.contains("not live-capable in this build") && c.errs[0].1.contains("60.8%") && c.errs[0].2.contains("runs as log"), "{:?}", c.errs);
    // the size rule and SHADOW are not in this build
    for (j, k, why) in [(r#"{"ra_gate_mult": 2.0}"#, K_MULT, "the size rule is not in this build"), (r#"{"ra_gate_mult": 3.5}"#, K_MULT, "a number 1..3"), (r#"{"ra_gate_mult": "x"}"#, K_MULT, "a number 1..3"),
        (r#"{"sh1": "log"}"#, K_SH, "SHADOW's engine glue is not in this build"), (r#"{"sh1": "live"}"#, K_SH, "not in this build"), (r#"{"sh1_min": 3, "sh1_hold": 3}"#, "sh1_?", "2 sh1_* key(s)"),
        (r#"{"gate_tap": "log"}"#, K_TAP, "off | on"), (r#"{"gate_tap": true}"#, K_TAP, "off | on"), (r#"{"ra_gate": "on"}"#, K_RA, "off | log | live"),
        (r#"{"ra_gate_min": 0}"#, K_MIN, "1..50"), (r#"{"ra_gate_min": 51}"#, K_MIN, "1..50"), (r#"{"ra_gate_slots": 4}"#, K_SLOTS, "5..32"), (r#"{"ra_gate_slots": 33}"#, K_SLOTS, "5..32"),
        (r#"{"ra_gate_big": 0}"#, K_BIG, "1..200"), (r#"{"ra_gate_big": 201}"#, K_BIG, "1..200"), (r#"{"ra_gate_minimum": 2}"#, "ra_gate_minimum", "unknown GATE key"), (r#"{"gate_tap_rule": "broad"}"#, "gate_tap_rule", "unknown GATE key")] {
        let c = parse(j).unwrap();
        assert!(c.any && c.errs.len() == 1 && c.errs[0].0 == k && c.errs[0].1.contains(why), "{j}: {:?}", c.errs);
    }
    assert!(parse("[1]").is_err() && parse("{").is_err());
    let k = Keys::defaults();
    assert_eq!((k.tap, k.ra, k.min, k.slots, k.big, k.on()), (false, false, 1, 20, 10, false), "the design's defaults");
    assert_eq!(Keys { ra: true, ..Keys::defaults() }.json(), serde_json::json!({"gate_tap": "on", "ra_gate": "log", "ra_gate_min": 1, "ra_gate_slots": 20, "ra_gate_big": 10}), "the tap is forced on by ra_gate log");
}

/// the pure verdict; the sender's record function on its own copy
#[test]
fn dip90_gate_verdict_and_the_senders_record() {
    assert_eq!(ra_verdict(0, 1, 10, false), RaV { n: 0, min: 1, would: true, big: false, stale: false, at_fill: false });
    assert_eq!(ra_verdict(1, 1, 10, false).would, false);
    assert_eq!((ra_verdict(9, 1, 10, false).big, ra_verdict(10, 1, 10, false).big, ra_verdict(3, 4, 10, false).would), (false, true, true));
    assert_eq!(ra_verdict(0, 1, 10, true), RaV { n: 0, min: 1, would: false, big: false, stale: true, at_fill: false }, "a stale tap fails open");
    assert_eq!(ra_verdict(0, 1, 10, false).json(), serde_json::json!({"n": 0, "min": 1, "would_withhold": true, "big": false}));
    assert_eq!(RaV { at_fill: true, ..ra_verdict(0, 1, 10, true) }.json(), serde_json::json!({"n": 0, "min": 1, "would_withhold": false, "big": false, "open": "stale", "at": "fill"}));
    assert!(is_stale(0, 5) && !is_stale(1, STALE_NS) && is_stale(1, STALE_NS + 2));
    // the ring of the tries' verdicts: fixed size, the oldest go
    let mut r = TryRing::default(); r.reset();
    for i in 0..(TRIES_CAP as u32 + 10) { r.put(7, i, ra_verdict(i, 1, 10, false)); }
    assert_eq!((r.len(), r.get(7, 5), r.get(7, 10).map(|v| v.n), r.get(7, TRIES_CAP as u32 + 9).map(|v| v.n), r.get(8, 10)), (TRIES_CAP, None, Some(10), Some(TRIES_CAP as u32 + 9), None));
    // the sender's copy: token M has 3 tries in slot 990, 8 in 999 (2 signers), 4 in slot 1000 itself
    let g = GateSh::default();
    let m: Pk = [0x11; 32];
    let mut s = arbx::gatetap::Snap { on: true, ..Default::default() };
    for _ in 0..3 { s.add(990, Kind::Noop, 1); }
    for i in 0..8 { s.add(999, Kind::Fail, 1 + (i % 2)); }
    for _ in 0..4 { s.add(1000, Kind::Noop, 3); }
    g.snaps.write().unwrap().insert(m, s);
    g.tries.lock().unwrap().reset();
    g.min.store(1, Ordering::Relaxed); g.slots.store(20, Ordering::Relaxed); g.big.store(10, Ordering::Relaxed);
    g.last_ns.store(1_000, Ordering::Relaxed);
    let att = |kind: Option<&str>, ev: &str| { let mut r = serde_json::json!({"ev": ev, "w": 5, "n": 2}); if let Some(k) = kind { r["kind"] = k.into(); } r };
    // a T2 try at slot 1000: the 20 / 5 slots BEFORE slot 1000 (never slot 1000's own 4 tries); no RA verdict
    let mut r = att(None, "presend_attempt");
    att_rec(&g, &mut r, 5, 2, &m, 1000, 2_000);
    assert_eq!((r["gate"].clone(), r.get("ra_gate").is_none()), (serde_json::json!({"n20": 11, "n5": 8, "w": 2}), true));
    // an RA try with "ra_gate" off: "gate" only; with it log: the verdict (11 >= big 10), kept for the fill
    let mut r = att(Some("rearm"), "presend_attempt");
    att_rec(&g, &mut r, 5, 2, &m, 1000, 2_000);
    assert!(r["gate"]["n20"] == 11 && r.get("ra_gate").is_none() && g.tries.lock().unwrap().get(5, 2).is_none());
    g.ra.store(true, Ordering::Relaxed);
    let mut r = att(Some("rearm"), "presend_attempt");
    att_rec(&g, &mut r, 5, 2, &m, 1000, 2_000);
    assert_eq!(r["ra_gate"], serde_json::json!({"n": 11, "min": 1, "would_withhold": false, "big": true}));
    assert_eq!(g.tries.lock().unwrap().get(5, 2), Some(ra_verdict(11, 1, 10, false)));
    // 21 slots later: nothing in the last 20 slots: would withhold; a narrower span / a higher minimum are read per try
    let mut r = att(Some("rearm"), "presend_attempt");
    att_rec(&g, &mut r, 5, 3, &m, 1021, 2_000);
    assert_eq!((r["gate"].clone(), r["ra_gate"].clone()), (serde_json::json!({"n20": 0, "n5": 0, "w": 0}), serde_json::json!({"n": 0, "min": 1, "would_withhold": true, "big": false})));
    g.slots.store(5, Ordering::Relaxed); g.min.store(13, Ordering::Relaxed);
    let mut r = att(Some("rearm"), "presend_attempt");
    att_rec(&g, &mut r, 5, 4, &m, 1001, 2_000);
    assert_eq!((r["gate"]["n20"].as_u64(), r["ra_gate"].clone()), (Some(15), serde_json::json!({"n": 12, "min": 13, "would_withhold": true, "big": true})), "slots 996..1000: 8 + 4");
    g.slots.store(20, Ordering::Relaxed); g.min.store(1, Ordering::Relaxed);
    // a token with no try on record: zeros; T2 is never judged
    let mut r = att(Some("rearm"), "presend_attempt");
    att_rec(&g, &mut r, 6, 1, &[0x12; 32], 1000, 2_000);
    assert_eq!(r["ra_gate"]["would_withhold"], true);
    // stale (no try counted for 60 s / none yet): fail open
    let mut r = att(Some("rearm"), "presend_attempt");
    att_rec(&g, &mut r, 6, 2, &[0x12; 32], 1000, 1_000 + STALE_NS + 1);
    assert_eq!(r["ra_gate"], serde_json::json!({"n": 0, "min": 1, "would_withhold": false, "big": false, "open": "stale"}));
    // another arm's try and a probe's record are left alone
    for mut r in [att(Some("bn1"), "presend_attempt"), att(Some("mc3"), "presend_attempt"), att(Some("predl7"), "presend_attempt"), att(None, "presend_live_probe"), att(Some("rearm"), "presend_live_probe")] {
        let r0 = r.clone();
        att_rec(&g, &mut r, 5, 9, &m, 1000, 2_000);
        assert_eq!(r, r0);
    }
    let ld = |a: &AtomicU64| a.load(Ordering::Relaxed);
    assert_eq!((ld(&g.n_att[0]), ld(&g.n_att[1]), ld(&g.n_judged), ld(&g.n_would), ld(&g.n_big), ld(&g.n_stale), ld(&g.n_busy)), (1, 6, 5, 3, 2, 1, 0));
    // the main loop is writing the copy right now: the sender never waits: "gate": null, counted
    {
        let _w = g.snaps.write().unwrap();
        let mut r = att(Some("rearm"), "presend_attempt");
        att_rec(&g, &mut r, 5, 10, &m, 1000, 2_000);
        assert!(r["gate"].is_null() && r.get("ra_gate").is_none());
    }
    assert_eq!((ld(&g.n_busy), ld(&g.n_att[1])), (1, 6));
    // the cost of one call (MEASURED here, printed with --nocapture): the tap's read + the record's two fields
    let mut r = att(Some("rearm"), "presend_attempt");
    let t0 = Instant::now();
    for i in 0..20_000u32 { r.as_object_mut().unwrap().remove("gate"); r.as_object_mut().unwrap().remove("ra_gate"); att_rec(&g, &mut r, 5, i, &m, 1000, 2_000); }
    let ra_ns = t0.elapsed().as_nanos() as f64 / 20_000.0;
    let mut r = att(None, "presend_attempt");
    let t0 = Instant::now();
    for i in 0..20_000u32 { r.as_object_mut().unwrap().remove("gate"); att_rec(&g, &mut r, 5, i, &m, 1000, 2_000); }
    let t2_ns = t0.elapsed().as_nanos() as f64 / 20_000.0;
    let t0 = Instant::now();
    let mut k = 0u64;
    for _ in 0..1_000_000 { if std::hint::black_box(&g).on.load(Ordering::Relaxed) { k += 1; } }
    let off_ns = t0.elapsed().as_nanos() as f64 / 1e6;
    eprintln!("dip90 gate, the sender's record hook: tap off {off_ns:.2} ns (one relaxed load; {k}); tap on: a T2 try's record {t2_ns:.0} ns, an RA try's with ra_gate log {ra_ns:.0} ns (incl. removing the fields again)");
}

/// no key / every key at its off value: nothing at all; the refusals; the change records; off again
#[test]
fn dip90_gate_absent_off_refusals_and_changes() {
    let _acct = ACCT_TESTS.lock().unwrap_or_else(|e| e.into_inner());
    let mut c = Ctx::new(&RE_ON);
    assert!(!c.g().used && !c.g().on && c.g().book.is_none() && c.own() == 0 && c.p.gate90_fs().is_none() && c.p.gate90_finish().is_none() && c.p.gate90_status().is_empty());
    assert!(!c.sh().on.load(Ordering::Relaxed));
    // other parts' keys, and every key of this part at its off value: nothing
    c.apply(r#"{"mc3": "off", "bn1": "off"}"#);
    c.apply(r#"{"gate_tap": "off", "ra_gate": "off", "ra_gate_min": 3, "ra_gate_slots": 10, "ra_gate_big": 20, "ra_gate_mult": 1.0, "sh1": "off"}"#);
    assert!(!c.g().used && !c.g().on && c.own() == 0 && c.p.gate90_fs().is_none(), "{:?} {:?}", c.recs, c.lines);
    let mut z = c.token(90, 1000, &[]);
    let mut t1 = c.token(1, 1000, &[(BAD, 3.0)]);
    let e = t1.buy_tok(X, pct(6.0)); c.tx(1002, 5, vec![e], vec![]);
    c.clock(&mut z, 1003, 1004);
    assert!(c.ev("presend_live_arm").len() == 1 && c.own() == 0, "a T2 arm without the tap: no field");
    // "ra_gate": "live": REFUSED with the reason, runs as log (the tap forced on); ra_gate_mult and sh1: refused, nothing changes
    c.apply(r#"{"ra_gate": "live", "ra_gate_mult": 2.0, "sh1": "log", "sh1_min": 3}"#);
    let bad: Vec<_> = c.ev("presend_live_ledger_mode").into_iter().filter(|r| r["ok"] == false).collect();
    assert_eq!(bad.iter().map(|r| r["key"].as_str().unwrap().to_string()).collect::<Vec<_>>(), vec!["ra_gate", "ra_gate_mult", "sh1", "sh1_?"]);
    assert!(bad.iter().all(|r| r["dip90"] == true && r["path"] == "t") && bad[0]["err"].as_str().unwrap().contains("not live-capable in this build"));
    assert!(c.lines.iter().any(|l| l.contains("PRESEND LIVE LEDGER MODES dip90: \"ra_gate\" REFUSED") && l.ends_with("it runs as log, nothing is withheld")), "{:?}", c.lines);
    assert!(c.lines.iter().any(|l| l.contains("\"ra_gate_mult\" REFUSED") && l.ends_with("it stays off, no size changes")) && c.lines.iter().any(|l| l.contains("\"sh1\" REFUSED") && l.ends_with("nothing runs")));
    assert!(c.g().used && c.g().on && c.g().k.ra && !c.g().k.tap && c.g().book.is_some() && c.sh().on.load(Ordering::Relaxed) && c.sh().ra.load(Ordering::Relaxed));
    let ch = c.ev("presend_live_ledger_mode").into_iter().find(|r| r["ok"] == true).expect("the change record");
    assert_eq!((ch["dip90"].clone(), ch["was"]["dip90"].clone()), (serde_json::json!({"gate_tap": "on", "ra_gate": "log"}), serde_json::json!({"gate_tap": "off", "ra_gate": "off"})));
    assert!(c.lines.iter().any(|l| l.contains("dip90: gate_tap \"off\" -> \"on\", ra_gate \"off\" -> \"log\" (t) | GATE TAP ON") && l.contains("RA FILTER LOG") && l.contains("fewer than 1 gate tries in the last 20 slots")), "{:?}", c.lines);
    assert_eq!(c.p.gate90_fs(), Some(serde_json::json!({"gate_tap": "on", "ra_gate": "log", "ra_gate_min": 1, "ra_gate_slots": 20, "ra_gate_big": 10})));
    assert_eq!(c.g().ctl_errors, 4);
    // a bad number: refused, the old value stays; a good one moves (the sender reads it)
    c.apply(r#"{"ra_gate": "log", "ra_gate_min": 2, "ra_gate_slots": 8}"#);
    c.apply(r#"{"ra_gate": "log", "ra_gate_min": 99, "ra_gate_slots": 8, "ra_gate_big": 15}"#);
    assert_eq!((c.g().k.min, c.g().k.slots, c.g().k.big), (2, 8, 15));
    assert_eq!((c.sh().min.load(Ordering::Relaxed), c.sh().slots.load(Ordering::Relaxed), c.sh().big.load(Ordering::Relaxed)), (2, 8, 15));
    assert!(c.ev("presend_live_ledger_mode").iter().any(|r| r["key"] == "ra_gate_min" && r["ok"] == false) && c.lines.iter().any(|l| l.contains("\"ra_gate_min\" REFUSED") && l.ends_with("the old value stays")));
    // "ra_gate" gone, "gate_tap" on: the tap stays, no RA verdict; both gone: off, the book and the sender's copy dropped
    c.apply(r#"{"gate_tap": "on"}"#);
    assert!(c.g().on && !c.g().k.ra && c.g().k.tap && !c.sh().ra.load(Ordering::Relaxed) && (c.g().k.min, c.g().k.slots, c.g().k.big) == (1, 20, 10));
    c.apply(r#"{}"#);
    assert!(!c.g().on && c.g().book.is_none() && !c.sh().on.load(Ordering::Relaxed) && c.sh().snaps.read().unwrap().is_empty() && c.g().used);
    assert!(c.lines.iter().any(|l| l.contains("gate_tap \"on\" -> \"off\"") && l.ends_with("GATE TAP OFF: nothing")));
    assert_eq!(c.p.gate90_fs(), Some(serde_json::json!({"gate_tap": "off", "ra_gate": "off", "ra_gate_min": 1, "ra_gate_slots": 20, "ra_gate_big": 10})), "once used the state part stays");
    let n = c.own();
    let mut t2 = c.token(2, 1010, &[(BAD, 3.0)]);
    let e = t2.buy_tok(X, pct(6.0)); c.tx(1012, 5, vec![e], vec![]);
    assert!(c.own() == n && c.ev("presend_live_arm").len() == 2, "off again: no field on the next arm");
}

/// THE GOLDEN: no key of this part = dip89's digest (the earlier dip90's: the BOUNCER golden proves that one); every key at its off
/// value = the same digest; "gate_tap": "on" and "ra_gate": "log" (and a refused "live") = the same digest once this part's own
/// records / lines / status part / run_end key and the "gate" / "ra_gate" fields are cut: no decision moved
#[test]
fn dip90_golden_gate_absent_off_on_and_log() {
    let _acct = ACCT_TESTS.lock().unwrap_or_else(|e| e.into_inner());
    arbx::feeds::own_fail_watch([0x5Au8; 32]);
    let rt = tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap();
    let _g2 = rt.enter();
    let with = |x: &str| format!("{}, {x}}}", CTL_R124ISH.trim_end().trim_end_matches('}'));
    let p = golden_ra_lines(CTL_R124ISH).expect("testdata/presend_parity.json");
    let (d0, n0, arms0, fills0) = ra_digest(&p);
    assert_eq!(d0, DIP63_GOLDEN_RA, "no key of this part: dip89 byte for byte");
    let p = golden_ra_lines(&with(r#""gate_tap": "off", "ra_gate": "off", "ra_gate_min": 1, "ra_gate_slots": 20, "ra_gate_big": 10, "ra_gate_mult": 1.0, "sh1": "off""#)).unwrap();
    let (d, n, ..) = ra_digest(&p);
    eprintln!("dip90 golden, gate_tap off + every key at its off value: {n} lines, sha256 {d}");
    assert_eq!((d.as_str(), n), (DIP63_GOLDEN_RA, n0), "every key at its off value: nothing written");
    for keys in [r#""gate_tap": "on""#, r#""ra_gate": "log", "ra_gate_min": 2, "ra_gate_slots": 16, "ra_gate_big": 8"#, r#""gate_tap": "on", "ra_gate": "live", "ra_gate_mult": 2.0, "sh1": "live""#] {
        let p = golden_ra_lines(&with(keys)).unwrap();
        let (mut own, mut cut, mut cut_ra) = (0usize, 0usize, 0usize);
        let ps: Vec<(u8, Vec<String>)> = p.iter().map(|(t, lines)| (*t, lines.iter().filter_map(|l| {
            if let Some(j) = l.strip_prefix("R ") {
                let v: serde_json::Value = serde_json::from_str(j).unwrap();
                if v["ev"].as_str().is_some_and(|e| e.starts_with("gate_tap")) || v.get("dip90").is_some() { own += 1; return None; }
                // the fields are cut out of the TEXT (a parse + print of the record would move float digits)
                let mut x = j.to_string();
                if let Some(y) = cut_key(&x, "gate") { cut += 1; x = y; }
                if let Some(y) = cut_key(&x, "ra_gate") { cut_ra += 1; x = y; }
                Some(format!("R {x}"))
            } else if let Some(j) = l.strip_prefix("F ") {
                Some(format!("F {}", cut_key(j, "dip90_gate").unwrap_or_else(|| j.to_string())))
            } else if l.starts_with("L ") {
                if l.contains("PRESEND LIVE LEDGER MODES dip90") || l.starts_with("L GATE status") { own += 1; return None; }
                let mut x = l.clone();
                if let Some(i) = x.find(" | GATE tap on") { let rest = x[i + 3..].find(" | ").map(|k| x[i + 3 + k..].to_string()).unwrap_or_default(); x = format!("{}{rest}", &x[..i]); }
                Some(x)
            } else { Some(l.clone()) }
        }).collect())).collect();
        let (d, n, arms, fills) = ra_digest(&ps);
        eprintln!("dip90 golden, {keys}: {n} lines after the cut ({own} GATE records / lines out, \"gate\" cut from {cut} records, \"ra_gate\" from {cut_ra}; {arms} re-arm arms, {fills} re-arm fills), sha256 {d}");
        assert!(own >= 2 && cut >= arms0 + fills0 && cut >= 1, "{keys}: its change record and line at least; \"gate\" on every re-arm arm and fill record ({own}, {cut} of {arms0} + {fills0})");
        if keys.contains("ra_gate") { assert!(cut_ra >= fills0 && (fills0 == 0 || cut_ra >= 1), "{keys}: the RA fills carry the filling try's verdict ({cut_ra} of {fills0})"); } else { assert_eq!(cut_ra, 0); }
        assert_eq!((arms, fills), (arms0, fills0));
        assert_eq!(d, DIP63_GOLDEN_RA, "{keys} must not change any other record");
    }
}

/// THE TAP -> THE BOOK -> THE RECORDS, a T2 window: the channel's tries are counted on followed tokens only (never ours, never a tx
/// naming no / two followed tokens, the same tx once); the arm record reads the slots before the trigger's slot; the try's and the
/// fill's records; the realized record; the status; run_end
#[test]
fn dip90_gate_tap_book_and_a_t2_window() {
    let _acct = ACCT_TESTS.lock().unwrap_or_else(|e| e.into_inner());
    arbx::feeds::own_fail_watch(USER);
    let mut c = Ctx::new(&RE_ON);
    c.apply(r#"{"gate_tap": "on", "ra_gate": "log"}"#);
    assert!(c.g().on && c.sh().last_ns.load(Ordering::Relaxed) == 0);
    let mut z = c.token(90, 1000, &[]);
    let mut t1 = c.token(1, 1000, &[(BAD, 3.0)]);
    let t9 = c.token(9, 1000, &[]);
    // slot 1001: 3 no-ops of B1 and 2 failed tries of B2 on token 1; not counted: one of ours, one naming no followed token, one naming
    // two, and one tx a second feed delivered again
    c.tries(&t1.mint, 1001, Kind::Noop, B1, 3);
    c.tries(&t1.mint, 1001, Kind::Fail, B2, 2);
    c.tries(&t1.mint, 1001, Kind::Noop, USER, 1);
    c.tries(&[0xEE; 32], 1001, Kind::Noop, B1, 1);
    c.gseq += 1; c.gtx.send(GateTx { slot: 1001, idx: 77, sig8: 0x9A7E_0000_0000_0000 | c.gseq, kind: Kind::Fail, payer: B2, keys: vec![B2, t1.mint, t9.mint] }).unwrap();
    c.gtx.send(GateTx { slot: 1001, idx: 78, sig8: 0x9A7E_0000_0000_0001, kind: Kind::Noop, payer: B1, keys: vec![B1, t1.mint] }).unwrap();
    assert!(c.g().book.as_ref().unwrap().tokens() == 0, "nothing is read until an executed tx ends / the tick");
    // X's 6% buy at slot 1002 triggers T2: the arm record reads the tries of the slots BEFORE slot 1002 (the queue is drained for it)
    let e = t1.buy_tok(X, pct(6.0)); c.tx(1002, 5, vec![e], vec![]);
    let w1 = c.p.armed[&t1.mint];
    let arm = c.ev("presend_live_arm").into_iter().find(|r| r["w"] == w1).unwrap();
    assert!(arm.get("kind").is_none(), "a T2 arm");
    assert_eq!(arm["gate"], serde_json::json!({"n20": 5, "n5": 5, "w": 2}), "{arm}");
    let b = c.g().book.as_ref().unwrap();
    assert_eq!((b.n.noop, b.n.fail, b.n.own, b.n.no_tok, b.n.multi, c.g().n.dup, c.g().n.taps, b.tokens(), b.wallets()), (3, 2, 1, 1, 1, 1, 9, 1, 2));
    assert!(c.sh().last_ns.load(Ordering::Relaxed) > 0 && c.sh().snaps.read().unwrap().get(&t1.mint).map(|s| s.n(1002, 20)) == Some(5), "the sender's copy has the token's ring");
    // more tries in the trigger's own slot and the next: a try's record reads the slots before ITS slot
    c.tries(&t1.mint, 1002, Kind::Noop, B1, 4);
    c.tries(&t1.mint, 1003, Kind::Fail, B2, 6);
    c.clock(&mut z, 1003, 1003);
    let (sig, n) = c.attempt(w1, t1.mint, 1003);
    let mut ar = serde_json::json!({"ev": "presend_attempt", "w": w1, "n": n, "slot": 1003});
    att_rec(c.sh(), &mut ar, w1, n, &t1.mint, 1003, arbx::fast::mono_ns());
    assert_eq!((ar["gate"].clone(), ar.get("ra_gate").is_none()), (serde_json::json!({"n20": 9, "n5": 9, "w": 2}), true), "a T2 try is never judged by the RA filter");
    // the whale dumps, our try fills at slot 1004: the fill record reads the slots before the LANDING slot; no RA verdict on a T2 fill
    let d = t1.sell_tok(X, pct(6.0)); c.tx(1004, 7, vec![d], vec![]);
    c.fill(&mut t1, sig, 1004, 8, 395_000_000);
    let fill = c.ev("presend_live_fill").pop().expect("the T2 fill");
    assert!(fill.get("kind").is_none() && fill["w"] == w1);
    assert_eq!((fill["gate"].clone(), fill.get("ra_gate").is_none()), (serde_json::json!({"n20": 15, "n5": 15, "w": 2}), true), "{fill}");
    // its realized record (the realized task's side): the fill's values again; a T2 result is in no RA band
    let d = c.p.gate90_done(w1).expect("the fill's values are kept");
    assert_eq!((d.gate.n20, d.ra, d.band), (15, None, None));
    let (mut rz, _) = realized_out(w1, 1, &t1.mint, 12_000_000, &[("B".into(), 1)], &[(Some((-400_280_000i64, 5_000u64, true)), 1)], 1, 1, 1, false);
    d.put(&mut rz, c.sh(), 12_000_000);
    assert_eq!((rz["gate"].clone(), rz.get("ra_gate").is_none(), c.sh().real_n.iter().map(|a| a.load(Ordering::Relaxed)).sum::<u64>()), (serde_json::json!({"n20": 15, "n5": 15, "w": 2}), true, 0));
    assert!(c.p.gate90_done(w1 + 1000).is_none());
    // the status record + line (each minute), the 60 s status line's part, run_end
    c.p.bh90.gate.status_at = None;
    c.p.gate90_tick(1005);
    c.drain();
    let st = c.ev("gate_tap_status").pop().expect("the status record");
    assert_eq!((st["gate_tap"].as_str(), st["ra_gate"].as_str(), st["book"]["noop"].as_u64(), st["book"]["fail"].as_u64(), st["book"]["tokens"].as_u64(), st["book"]["wallets"].as_u64()), (Some("on"), Some("log"), Some(7), Some(8), Some(1), Some(2)));
    assert_eq!((st["book"]["own"].as_u64(), st["book"]["no_tok"].as_u64(), st["book"]["multi"].as_u64(), st["feed"]["dup"].as_u64(), st["feed"]["taken"].as_u64(), st["stale"].as_bool()), (Some(1), Some(1), Some(1), Some(1), Some(19), Some(false)));
    assert_eq!((st["arms"]["t2"].as_u64(), st["fills"]["t2"].as_u64(), st["fills"]["ra"].as_u64(), st["att"]["t2"].as_u64(), st["newest"].as_u64(), st["tok_slots_ge3"].as_u64()), (Some(1), Some(1), Some(0), Some(1), Some(1003), Some(3)), "{st}");
    assert!(st["speed_us"]["drain_p99"].as_f64().is_some() && st["idle_s"].as_f64().is_some());
    assert!(c.lines.iter().any(|l| l.starts_with("GATE status: tap on, ra_gate log (min 1 in 20 slots, big 10) | tries 15 (noop 7 / fail 8) on 1 token(s) now, 2 signer(s)")), "{:?}", c.lines.last());
    assert!(c.p.gate90_status().starts_with(" | GATE tap on: tries 15 (noop 7, fail 8), RA would-withhold 0 of 0"));
    assert!(c.p.status().contains(" | GATE tap on: tries 15"));
    let fin = c.p.finish(1100, None);
    assert_eq!((fin["dip90_gate"]["gate_tap"].as_str(), fin["dip90_gate"]["book"]["noop"].as_u64(), fin["dip90_gate"]["fills"]["t2"].as_u64()), (Some("on"), Some(7), Some(1)));
}

/// AN RA WINDOW: the arm record reads the slots before the arm slot; an RA try's would-verdict (the sender's) is on its fill and its
/// realized record; the result lands in its band (>= big); a second run: no tries on the token = would withhold, and a fill whose try
/// verdict is not on record is judged from the book ("at": "fill"); a tap that never counted a try fails open ("stale")
#[test]
fn dip90_gate_an_ra_window_its_tries_fill_and_bands() {
    let _acct = ACCT_TESTS.lock().unwrap_or_else(|e| e.into_inner());
    arbx::feeds::own_fail_watch(USER);
    let mut c = Ctx::new(&RE_ON);
    c.apply(r#"{"ra_gate": "log"}"#);
    let mut z = c.token(90, 1000, &[]);
    // token 3: BAD holds 7%, G 8% from the create slot; the gate bots try 6x in slot 1011 and 5x in slot 1012; BAD dumps its 7% in 1012
    let mut t3 = c.token(3, 1010, &[(BAD, 7.0), (G, 8.0)]);
    c.tries(&t3.mint, 1011, Kind::Fail, B1, 6);
    c.tries(&t3.mint, 1012, Kind::Noop, B2, 5);
    let d = t3.sell_tok(BAD, pct(7.0)); c.tx(1012, 5, vec![d], vec![]);
    c.clock(&mut z, 1013, 1015);
    let w3 = c.p.armed[&t3.mint];
    assert!(c.p.rearm_w(w3));
    let arm = c.ev("presend_live_arm").into_iter().find(|r| r["w"] == w3).unwrap();
    let arm_slot = arm["arm_slot"].as_u64().unwrap();
    assert!(arm["kind"] == "rearm" && arm_slot > 1012 && arm_slot <= 1016);
    assert_eq!(arm["gate"], serde_json::json!({"n20": 11, "n5": 11, "w": 2}), "{arm}");
    assert!(arm.get("ra_gate").is_none(), "the filter is per try");
    // the sender's record of an RA try at the arm slot: 11 tries in the last 20 slots: not withheld, big
    let (sig, n) = c.attempt(w3, t3.mint, arm_slot);
    let mut ar = serde_json::json!({"ev": "presend_attempt", "kind": "rearm", "w": w3, "n": n, "slot": arm_slot});
    att_rec(c.sh(), &mut ar, w3, n, &t3.mint, arm_slot, arbx::fast::mono_ns());
    assert_eq!((ar["gate"]["n20"].as_u64(), ar["ra_gate"].clone()), (Some(11), serde_json::json!({"n": 11, "min": 1, "would_withhold": false, "big": true})));
    // a later try of the window, 3 more tries on the token since: its own verdict (kept under its own number)
    c.tries(&t3.mint, arm_slot, Kind::Fail, B1, 3);
    c.clock(&mut z, arm_slot + 1, arm_slot + 1);
    let (sig2, n2) = c.attempt(w3, t3.mint, arm_slot + 1);
    let mut ar2 = serde_json::json!({"ev": "presend_attempt", "kind": "rearm", "w": w3, "n": n2});
    att_rec(c.sh(), &mut ar2, w3, n2, &t3.mint, arm_slot + 1, arbx::fast::mono_ns());
    assert_eq!(ar2["ra_gate"]["n"], 14);
    let _ = sig;
    // the SECOND try fills at arm_slot + 2: the fill record carries the landing slot's counts and the FILLING try's verdict
    c.fill(&mut t3, sig2, arm_slot + 2, 8, 296_000_000);
    let fill = c.ev("presend_live_fill").pop().expect("the RA fill");
    assert_eq!((fill["kind"].as_str(), fill["n"].as_u64(), fill["gate"].clone(), fill["ra_gate"].clone()),
        (Some("rearm"), Some(n2 as u64), serde_json::json!({"n20": 14, "n5": if arm_slot == 1015 { 8 } else { 3 }, "w": 2}), serde_json::json!({"n": 14, "min": 1, "would_withhold": false, "big": true})), "{fill}");
    // its realized record: the same; the result in the ">= big" band
    let d = c.p.gate90_done(w3).unwrap();
    assert_eq!(d.band, Some(2));
    let (mut rz, _) = realized_out(w3, 1, &t3.mint, 31_000_000, &[("B".into(), 1)], &[(Some((-300_280_000i64, 5_000u64, true)), 1)], 1, 1, 1, true);
    d.put(&mut rz, c.sh(), 31_000_000);
    assert_eq!((rz["kind"].as_str(), rz["gate"]["n20"].as_u64(), rz["ra_gate"]["big"].as_bool()), (Some("rearm"), Some(14), Some(true)));
    c.p.bh90.gate.status_at = None;
    c.p.gate90_tick(arm_slot + 3);
    c.drain();
    let st = c.ev("gate_tap_status").pop().unwrap();
    assert_eq!((st["ra"]["judged"].as_u64(), st["ra"]["would_withhold"].as_u64(), st["ra"]["big"].as_u64(), st["arms"]["ra"].as_u64(), st["fills"]["ra"].as_u64(), st["fills"]["ra_big"].as_u64(), st["fills"]["ra_would_withhold"].as_u64()),
        (Some(2), Some(0), Some(2), Some(1), Some(1), Some(1), Some(0)), "{st}");
    assert_eq!(st["ra_realized"], serde_json::json!({"none": [0, 0.0], "some": [0, 0.0], "big": [1, 0.031]}));
    assert!(c.lines.iter().any(|l| l.starts_with("GATE status:") && l.contains("RA tries judged 2: would withhold 0, big 2, stale 0") && l.contains(">= 10 1 (+0.0310) SOL")), "{:?}", c.lines.last());

    // a second engine: the tap counted tries on ANOTHER token only: this RA token shows none
    let mut c = Ctx::new(&RE_ON);
    c.apply(r#"{"ra_gate": "log", "ra_gate_min": 2}"#);
    let mut z = c.token(90, 1000, &[]);
    let t8 = c.token(8, 1000, &[]);
    let mut t4 = c.token(4, 1010, &[(BAD, 7.0), (G, 8.0)]);
    c.tries(&t8.mint, 1011, Kind::Noop, B1, 4);
    c.tries(&t4.mint, 1012, Kind::Noop, B1, 1);
    let d = t4.sell_tok(BAD, pct(7.0)); c.tx(1012, 5, vec![d], vec![]);
    c.clock(&mut z, 1013, 1015);
    let w4 = c.p.armed[&t4.mint];
    let arm = c.ev("presend_live_arm").into_iter().find(|r| r["w"] == w4).unwrap();
    let arm_slot = arm["arm_slot"].as_u64().unwrap();
    assert_eq!(arm["gate"], serde_json::json!({"n20": 1, "n5": 1, "w": 1}));
    // the sender's verdict: 1 try < ra_gate_min 2: WOULD withhold (annotated; the try was sent: nothing is withheld in this build)
    let (sig, n) = c.attempt(w4, t4.mint, arm_slot);
    let mut ar = serde_json::json!({"ev": "presend_attempt", "kind": "rearm", "w": w4, "n": n});
    att_rec(c.sh(), &mut ar, w4, n, &t4.mint, arm_slot, arbx::fast::mono_ns());
    assert_eq!(ar["ra_gate"], serde_json::json!({"n": 1, "min": 2, "would_withhold": true, "big": false}));
    assert!(c.p.wins[&w4].sent == 1 && c.p.armed.contains_key(&t4.mint), "the try is registered, the window stays armed");
    // the ring lost this try's verdict (here: reset by hand): the fill is judged from the book for the try's send slot, marked
    c.sh().tries.lock().unwrap().reset();
    c.fill(&mut t4, sig, arm_slot + 1, 8, 296_000_000);
    let fill = c.ev("presend_live_fill").pop().unwrap();
    assert_eq!((fill["gate"].clone(), fill["ra_gate"].clone()), (serde_json::json!({"n20": 1, "n5": 1, "w": 1}), serde_json::json!({"n": 1, "min": 2, "would_withhold": true, "big": false, "at": "fill"})), "{fill}");
    let d = c.p.gate90_done(w4).unwrap();
    assert_eq!((d.band, c.g().n.fills_would), (Some(1), 1), "1..big-1 tries before the landing slot");
    let mut rz = serde_json::json!({"ev": "presend_live_realized", "w": w4, "kind": "rearm", "pnl": -20_000_000});
    d.put(&mut rz, c.sh(), -20_000_000);
    assert_eq!((rz["ra_gate"]["would_withhold"].as_bool(), c.sh().real_n[1].load(Ordering::Relaxed), c.sh().real_pnl[1].load(Ordering::Relaxed)), (Some(true), 1, -20_000_000));

    // a third engine: the tap never counted a try (its tries are missing): fail open, the arm reads zeros
    let mut c = Ctx::new(&RE_ON);
    c.apply(r#"{"ra_gate": "log"}"#);
    let mut z = c.token(90, 1000, &[]);
    let mut t5 = c.token(5, 1010, &[(BAD, 7.0), (G, 8.0)]);
    let d = t5.sell_tok(BAD, pct(7.0)); c.tx(1012, 5, vec![d], vec![]);
    c.clock(&mut z, 1013, 1015);
    let w5 = c.p.armed[&t5.mint];
    let arm = c.ev("presend_live_arm").into_iter().find(|r| r["w"] == w5).unwrap();
    assert_eq!(arm["gate"], serde_json::json!({"n20": 0, "n5": 0, "w": 0}));
    let (_, n) = c.attempt(w5, t5.mint, 1015);
    let mut ar = serde_json::json!({"ev": "presend_attempt", "kind": "rearm", "w": w5, "n": n});
    att_rec(c.sh(), &mut ar, w5, n, &t5.mint, 1015, arbx::fast::mono_ns());
    assert_eq!(ar["ra_gate"], serde_json::json!({"n": 0, "min": 1, "would_withhold": false, "big": false, "open": "stale"}));
    c.p.bh90.gate.status_at = None;
    c.p.gate90_tick(1016);
    c.drain();
    let st = c.ev("gate_tap_status").pop().unwrap();
    assert_eq!((st["stale"].as_bool(), st["idle_s"].is_null(), st["ra"]["stale"].as_u64()), (Some(true), true, Some(1)));
    assert!(c.lines.iter().any(|l| l.starts_with("GATE status:") && l.contains("newest try slot 0 (none yet)")));
}

/// the drain's bounds: the slot clock closes slots (the cut SHADOW rule's ON count for the status) and prunes the book and the
/// sender's copy; the same-tx memory and the fills' memory are bounded; a tick drains without executed txs
#[test]
fn dip90_gate_drain_clock_prune_and_bounds() {
    let _acct = ACCT_TESTS.lock().unwrap_or_else(|e| e.into_inner());
    let mut c = Ctx::new(&RE_ON);
    c.apply(r#"{"gate_tap": "on"}"#);
    let t1 = c.token(1, 1000, &[]);
    let t2 = c.token(2, 1000, &[]);
    c.tries(&t1.mint, 1001, Kind::Noop, B1, 3);
    c.tries(&t1.mint, 1002, Kind::Noop, B1, 2);
    c.tries(&t2.mint, 1002, Kind::Fail, B2, 1);
    // the tick drains (no executed tx since)
    c.p.bh90.gate.last_drain = None;
    c.p.gate90_tick(1003);
    let b = c.g().book.as_ref().unwrap();
    assert_eq!((b.n.noop, b.n.fail, b.tokens(), c.g().n.tok_slots, c.g().n.tok_slots_ge3, c.g().clock), (5, 1, 2, 3, 1, 1003));
    assert_eq!(c.sh().snaps.read().unwrap().len(), 2);
    // 200 slots later with no try: the prune drops both tokens from the book and from the sender's copy
    c.p.gate90_drain(1203);
    assert_eq!((c.g().book.as_ref().unwrap().tokens(), c.sh().snaps.read().unwrap().len()), (0, 0));
    // a try older than the ring is not counted (late)
    c.tries(&t1.mint, 1210, Kind::Noop, B1, 1);
    c.tries(&t1.mint, 1100, Kind::Noop, B1, 1);
    c.p.gate90_drain(1211);
    let b = c.g().book.as_ref().unwrap();
    assert_eq!((b.n.noop, b.n.late), (6, 1));
    // the cost of the drain (MEASURED here, printed with --nocapture): an empty queue (nearly every executed tx with the tap on); one gate try
    let t0 = Instant::now();
    for _ in 0..200_000 { c.p.gate90_drain(std::hint::black_box(1211)); }
    let empty_ns = t0.elapsed().as_nanos() as f64 / 200_000.0;
    let mut one_ns = 0.0;
    for i in 0..5_000u64 { c.tries(&t1.mint, 1211 + i % 3, Kind::Noop, B1, 1); let t0 = Instant::now(); c.p.gate90_drain(1211); one_ns += t0.elapsed().as_nanos() as f64; }
    let (p50, p99) = c.g().us.pct();
    eprintln!("dip90 gate, the main loop's drain at the end of an executed tx: empty queue {empty_ns:.0} ns; with one gate try {:.0} ns (the book + the sender's copy); its own ring p50 {p50:.2} us p99 {p99:.2} us", one_ns / 5_000.0);
    assert_eq!(c.g().book.as_ref().unwrap().n.noop, 6 + 5_000);
    // a burst: one drain takes at most 256 messages, the rest at the next executed tx / tick (the main loop is never held long)
    c.tries(&t1.mint, 1212, Kind::Fail, B2, 300);
    c.p.gate90_drain(1211);
    assert_eq!((c.g().book.as_ref().unwrap().n.fail, c.g().n.drain_cut, c.p.bh90.gate.rx.as_ref().unwrap().len()), (1 + 256, 1, 44), "1 = token 2's failed try above");
    c.p.gate90_drain(1211);
    assert_eq!((c.g().book.as_ref().unwrap().n.fail, c.g().n.drain_cut), (1 + 300, 1));
    // turned off and on again: a fresh book; what the channel still held is not counted
    c.tries(&t1.mint, 1211, Kind::Noop, B1, 2);
    let rx = c.p.bh90.gate.rx.clone().unwrap();
    c.p.gate90_apply(parse(r#"{"gate_tap": "off"}"#), "t");
    c.p.gate90_apply(parse(r#"{"gate_tap": "on"}"#), "t");
    assert!(rx.is_empty() && c.g().book.as_ref().unwrap().n.noop == 0 && c.sh().last_ns.load(Ordering::Relaxed) == 0);
}
