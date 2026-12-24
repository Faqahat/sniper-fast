// =====================================================================================================================
// dip91 engine tests: the RECORD rules (ps91_rec.rs; the pure core's own tests: src/rectap.rs; the feed side: src/feeds/mod.rs
// dip91_rec_tap_feed_side)
//  * the keys: ranges, refusals, a misspelled key; the first-read hold; the change records; what a run cannot do live
//  * no key / every key at its off value: nothing at all; THE GOLDEN: absent and off = dip90's digest; every rule at log, and every rule
//    at a held live, = the same digest once this part's own records / lines / fields are cut (no decision moved)
//  * the list: missing, bad, too old, usable again; a silent tap; both fail open
//  * the tap -> the book -> the arm / slot / try / fill / realized records of a T2 and an RA window; the accounting by verdict
//  * "t2_min_wh_n" live: a new whale is skipped, its PAPER result teaches the ledger, and it reaches N (then it trades)
//  * the release: create_slot (T2) and fresh holders (RA) windows held, judged per slot, logged; live: armed at the slot that passes, on the
//    curve now, inside their own last slot; their stops; a refusal by another live gate; the budgets
//  * THE SENDER THREAD (dry): a slot with no listed rival / no bounce sends nothing; bot depth held, then released; a released window
//    sends only in slots that pass; the bigger size and its cap; log mode withholds nothing
// =====================================================================================================================
use super::*;
use super::super::dip63_golden_tests as gold;
use super::super::dip65_tests::{cut_key, golden_ra_lines, ra_digest, CTL_R124ISH, DIP63_GOLDEN_RA};
use arbx::dip::{CreateEvent, TradeEvent};
use arbx::rectap::Kind;
type POut = pslive::Out;

const USER: Pk = [0x5Au8; 32];
const CREATOR: Pk = [0xC1u8; 32];
const S: u64 = 1_000_000_000;
const G: Pk = [0xA1u8; 32];
const BAD: Pk = [0xBDu8; 32];
const X: Pk = [0xE1u8; 32];
/// two listed rivals (records 0.006 and 0.003), one that is not listed
const R1: Pk = [0xB1u8; 32];
const R2: Pk = [0xB2u8; 32];
const R9: Pk = [0xB9u8; 32];
const RE_ON: [&str; 4] = ["--presend-live-rearm", "on", "--presend-live-rearm-size-sol", "0.3"];
const WH: [&str; 4] = ["--presend-live-wh-loss", "2:0.207", "--presend-live-wh-learn", "paper"];
const ALL_LOG: &str = r#""t2_min_wh_n": 2, "t2_min_wh_n_mode": "log", "ra_rec_gate": "log", "ra_nobounce": "log", "rec_release": "log", "rec_preload": "/nonexistent/rec_list.json""#;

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

struct Ctx { p: PsLive, atx: crossbeam_channel::Sender<Att>, orx: crossbeam_channel::Receiver<POut>, rtx: crossbeam_channel::Sender<RecTx>, launches: HashMap<Pk, Launch>,
    recs: Vec<serde_json::Value>, lines: Vec<String>, seq: u64 }
impl Ctx {
    fn new(extra: &[&str]) -> Ctx {
        let mut a: Vec<String> = ["snipe_engine", "--dip", "--live", "--presend-shadow", "--presend-live", "--presend-live-routes", "default=helius-ps", "--presend-live-max-fills", "100",
            "--presend-live-fee-budget-sol", "0.1", "--presend-live-size-sol", "0.4"].iter().map(|s| s.to_string()).collect();
        a.extend(extra.iter().map(|s| s.to_string()));
        let cfg = Cfg::from_argv(&a, &arbx::presend::Params::default(), true, 1_000_000_000).unwrap().unwrap();
        let (p, atx, orx) = PsLive::for_test(cfg, USER);
        let (rtx, _) = crossbeam_channel::bounded(1);
        let mut c = Ctx { p, atx, orx, rtx, launches: HashMap::new(), recs: Vec::new(), lines: Vec::new(), seq: 0 };
        c.drain();
        c
    }
    /// the keys of this part (a JSON object); the tap's channel becomes the test's own (the feed's is one per process); no loader thread
    fn keys(&mut self, j: &str) {
        let was = self.p.bh90.rec.on;
        self.p.bh90.rec.loading = true;
        self.p.rec91_apply(parse(j), "t");
        self.p.bh90.rec.loading = false;
        if self.p.bh90.rec.on && !was { let (tx, rx) = crossbeam_channel::bounded(4096); self.rtx = tx; self.p.bh90.rec.rx = Some(rx); }
        self.drain();
    }
    fn list_of(&self, ws: &[(Pk, f64)], old_h: f64) -> List {
        let made = arbx::feeds::clock::now_ns() / 1_000_000_000 - (old_h * 3600.0) as u64;
        List { m: ws.iter().map(|(w, q)| (rt::head(w), *q)).collect(), made, to_slot: self.p.sh.cur_slot() }
    }
    /// the rivals' list in force, made now; a first (unlisted token's) try so that the tap is not silent
    fn list(&mut self) { let l = self.list_of(&[(R1, 0.006), (R2, 0.003)], 0.0); self.p.rec91_list_set(Ok(l)); self.tries(&[0xEE; 32], 1, R1, Kind::Noop); self.p.rec91_drain(); self.drain(); }
    fn tx(&mut self, slot: u64, idx: u64, trades: Vec<TradeEvent>, creates: Vec<CreateEvent>) {
        let mut sig = [0u8; 64]; sig[..8].copy_from_slice(&slot.to_be_bytes()); sig[8..16].copy_from_slice(&idx.to_be_bytes()); sig[16] = 0x93;
        if let Some(m) = trades.first().map(|t| t.mint).or_else(|| creates.first().map(|c| c.mint)) { sig[17..49].copy_from_slice(&m); }
        self.tx_sig(slot, idx, sig, [0x77; 32], trades, creates, true);
    }
    #[allow(clippy::too_many_arguments)]
    fn tx_sig(&mut self, slot: u64, idx: u64, sig: [u8; 64], payer: Pk, trades: Vec<TradeEvent>, creates: Vec<CreateEvent>, ok: bool) {
        let x = arbx::feeds::ExecInfo { index: idx, fee: 5_000, ok, trades, creates, mayhem: false };
        let a = arbx::feeds::Arrival { feed: 0, slot, t_rx: slot * 1_000_000 + idx, t_decoded: slot * 1_000_000 + idx, executed: Some(ok),
            tx: arbx::tx::Tx { sig, keys: vec![payer], ..Default::default() }, poh: None, raw: arbx::feeds::RawTx::None, exec: ok.then(|| Arc::new(x.clone())) };
        let ls = self.launches.clone();
        self.p.on_arrival(&a, slot);
        if ok { self.p.on_exec(&a, &x, slot, move |m: &Pk| ls.get(m).cloned(), &|_| false, None); }
        self.drain();
    }
    /// ONE DUE TRY of window `w` at `slot`, as the sender works it without a thread: its verdict, its slot gate, its registration and its
    /// record. -> (its signature, its number, why nothing was sent, the presend_attempt record)
    fn due(&mut self, w: u64, slot: u64) -> ([u8; 64], u32, Option<&'static str>, serde_json::Value) {
        self.seq += 1;
        let n = self.seq as u32;
        let sh = self.p.sh.clone();
        let sw = sh.wins.lock().unwrap().iter().find(|s| s.id == w).cloned().expect("the sender's window");
        let now = arbx::fast::mono_ns();
        let j = judge(&sh, &sw, slot, now).expect("a window of the part");
        let why = slot_gate(&sh.f47.rec, &j, &self.p.out, n, now);
        let mut sg = [0u8; 64]; sg[..8].copy_from_slice(&self.seq.to_be_bytes()); sg[8] = 0x93; sg[9] = 0xA9;
        let mut rec = serde_json::json!({"ev": "presend_attempt", "w": w, "n": n, "slot": slot});
        if why.is_none() {
            let x46 = psprobe46::X46 { spend: j.spend, ..Default::default() };
            self.atx.send(Att { sp: None, w, n, mint: sw.mint, sig: sg, tag: pl::PS_TAG | (0xD93A << 32) | self.seq, path: "helius-ps".into(), client: "JitoLabs".into(), slot, deadline: slot + 1,
                lim: 1.0, min_out: 1, p_sign: 1.0, sign_pos: (slot, 0, 0), t_send: slot * 1_000_000, roles: pl::Roles { guard: Some(2), ata: Some(3), buy: Some(5), tip: Some(6) },
                tip: 200_000, wst: "written", ob6: 0.0, grd: pslive::Grd::default(), fa: None, bd: None, x46, rf: None, rg: None, rv7: None }).unwrap();
            self.p.drain_atts();
            att_rec(&sh.f47.rec, &mut rec, w, n);
        }
        self.drain();
        (sg, n, why, rec)
    }
    fn fill(&mut self, tk: &mut Tk, sig: [u8; 64], slot: u64, idx: u64, sol: u64) {
        let e = tk.buy(USER, sol);
        self.tx_sig(slot, idx, sig, USER, vec![e], vec![], true);
    }
    fn drain(&mut self) { for o in self.orx.try_iter() { match o { POut::Rec(v) => self.recs.push(v), POut::Line(l) => self.lines.push(l) } } let _ = self.p.take_cmds(); }
    fn ev(&self, k: &str) -> Vec<serde_json::Value> { self.recs.iter().filter(|r| r["ev"] == k).cloned().collect() }
    fn token(&mut self, k: u8, s0: u64, ins: &[(Pk, f64)]) -> Tk { self.token_by(k, s0, CREATOR, ins) }
    /// `signer`: who signed the create (a buy of the create slot is a trigger only when it is the signer's and the creator is another wallet)
    fn token_by(&mut self, k: u8, s0: u64, signer: Pk, ins: &[(Pk, f64)]) -> Tk {
        let mut tk = Tk::new(k);
        self.launches.insert(tk.mint, tk.launch.clone());
        let dev = tk.buy(CREATOR, S / 2);
        self.tx(s0, 1, vec![dev], vec![CreateEvent { user: signer, ..tk.create() }]);
        for (n, (w, x)) in ins.iter().enumerate() { let e = tk.buy_tok(*w, pct(*x)); self.tx(s0, 2 + n as u64, vec![e], vec![]); }
        tk
    }
    /// the slot clock moves on any executed pump tx: a filler token's small buys, one per slot in [from, to]
    fn clock(&mut self, z: &mut Tk, from: u64, to: u64) { for s in from..=to { let e = z.buy([0x2F; 32], 1_000_000); self.tx(s, 900, vec![e], vec![]); } }
    /// a rival's try on `mint` in `slot`, as the feed thread hands it over
    fn tries(&mut self, mint: &Pk, slot: u64, payer: Pk, kind: Kind) { self.rtx.send(RecTx { slot, idx: 1, t_rx: arbx::feeds::clock::now_ns(), kind, payer: rt::head(&payer), keys: vec![payer, *mint, [0x0C; 32]] }).unwrap(); }
    fn r(&self) -> &Rec91 { &self.p.bh90.rec }
    fn sh(&self) -> &RecSh { &self.p.sh.f47.rec }
    fn tot(&self, ra: bool, cls: &str) -> Tot { self.sh().tot.lock().unwrap()[ra as usize][CLS.iter().position(|c| *c == cls).unwrap()] }
    fn own(&self) -> usize {
        self.recs.iter().filter(|r| r["ev"].as_str().is_some_and(|e| e.starts_with("rec_")) || r.get("dip91").is_some() || r.get("rec").is_some() || r.get("rec_wh").is_some()).count()
            + self.lines.iter().filter(|l| l.contains("dip91") || l.contains("REC ")).count()
    }
    fn w(&self, m: &Pk) -> u64 { self.p.armed[m] }
}

#[test]
fn dip91_rec_ctl_parse() {
    let c = parse(r#"{"toolmark": "log", "mc3": "live", "bn1": "log", "ra_gate": "log", "rival_gate": "live", "rec1": "log", "rec1_min5": 0.016}"#).unwrap();
    assert!(!c.any && c.errs.is_empty() && c.vals.iter().all(|v| v.1 == Kv::Absent), "other parts' keys (stage 2's rec1* too): {:?}", c.errs);
    let c = parse(r#"{"rec_preload": "/x/l.json", "rec_max_age_h": 30, "t2_min_wh_n": 2, "t2_min_wh_n_mode": "live", "ra_rec_gate": "live", "ra_rec_slots": 3, "ra_nobounce": "log", "ra_nobounce_x": 1.01,
        "rec_release": "log", "rec_release_min": 0.01, "rec_release_fee_cap": 0.2, "rec_release_loss_cap": 0.1, "rec_size_mult": 1.5, "rec_size_min": 0.016}"#).unwrap();
    assert!(c.any && c.errs.is_empty() && c.vals.iter().all(|v| matches!(v.1, Kv::Val(_))), "{:?}", c.errs);
    for (j, k, why) in [(r#"{"rec_preload": 3}"#, K_PRE, "a path"), (r#"{"rec_max_age_h": 0}"#, K_AGE, "1..240"), (r#"{"t2_min_wh_n": 11}"#, K_WH, "0..10"), (r#"{"t2_min_wh_n": 1.5}"#, K_WH, "an integer"),
        (r#"{"t2_min_wh_n_mode": "off"}"#, K_WHM, "log | live"), (r#"{"ra_rec_gate": "on"}"#, K_GATE, "off | log | live"), (r#"{"ra_rec_slots": 6}"#, K_SLOTS, "1..5"), (r#"{"ra_nobounce": true}"#, K_NOB, "off | log | live"),
        (r#"{"ra_nobounce_x": 0.99}"#, K_NOBX, "1..1.2"), (r#"{"rec_release": "yes"}"#, K_REL, "off | log | live"), (r#"{"rec_release_min": -1}"#, K_RMIN, "0..1"), (r#"{"rec_release_fee_cap": 0}"#, K_RFEE, "0.001..100"),
        (r#"{"rec_release_loss_cap": "x"}"#, K_RLOSS, "0.001..100"), (r#"{"rec_size_mult": 2.1}"#, K_MULT, "1..2"), (r#"{"rec_size_mult": 0.5}"#, K_MULT, "1..2"), (r#"{"rec_size_min": 2}"#, K_MMIN, "0..1"),
        (r#"{"rec_sizemult": 2}"#, "rec_sizemult", "unknown REC key"), (r#"{"ra_rec_gates": "log"}"#, "ra_rec_gates", "unknown REC key"), (r#"{"ra_nobounce_min": 1}"#, "ra_nobounce_min", "unknown REC key"), (r#"{"t2_min_wh": 2}"#, "t2_min_wh", "unknown REC key")] {
        let c = parse(j).unwrap();
        assert!(c.any && c.errs.len() == 1 && c.errs[0].0 == k && c.errs[0].1.contains(why), "{j}: {:?}", c.errs);
    }
    assert!(parse("[1]").is_err() && parse("{").is_err());
    let k = Keys::default();
    assert_eq!((k.on(), k.max_age_h, k.wh_n, k.wh_mode, k.gate, k.slots, k.nob, k.nob_x, k.rel, k.rel_min), (false, 36.0, 0, M3::Log, M3::Off, 2, M3::Off, 1.005, M3::Off, 0.008), "the design's defaults");
    assert_eq!((k.rel_fee, k.rel_loss, k.mult, k.mult_min, k.wh_need(), k.preload.as_str()), (300_000_000, 300_000_000, 1.0, 0.008, 2, "/root/dip/rec_list.json"));
}

/// no key / every key at its off value: nothing; the first-read hold; refusals; the change records; off again
#[test]
fn dip91_rec_absent_off_hold_and_changes() {
    let _acct = ACCT_TESTS.lock().unwrap_or_else(|e| e.into_inner());
    let off = r#"{"t2_min_wh_n": 0, "ra_rec_gate": "off", "ra_nobounce": "off", "rec_release": "off", "rec_size_mult": 1.0, "rec_release_min": 0.01, "rec_max_age_h": 20}"#;
    let mut c = Ctx::new(&RE_ON);
    assert!(!c.r().used && !c.r().on && c.r().book.is_none() && c.own() == 0 && c.p.rec91_fs().is_none() && c.p.rec91_finish().is_none() && !c.sh().on.load(Ordering::Relaxed));
    c.keys(r#"{"mc3": "off", "bn1": "off"}"#);
    c.keys(off);
    assert!(!c.r().used && !c.r().on && c.own() == 0, "{:?} {:?}", c.recs, c.lines);
    let mut z = c.token(90, 1000, &[]);
    let mut t1 = c.token(1, 1000, &[(BAD, 3.0)]);
    let e = t1.buy_tok(X, pct(6.0)); c.tx(1002, 5, vec![e], vec![]);
    c.clock(&mut z, 1003, 1004);
    assert!(c.ev("presend_live_arm").len() == 1 && c.own() == 0 && c.sh().wins.read().unwrap().is_empty() && c.r().wins.is_empty(), "a T2 arm without the part: no field, no state");
    // THE FIRST-READ HOLD: every rule live and a bigger size at the first read: all held at log / 1.0, said aloud
    let live = r#"{"t2_min_wh_n": 2, "t2_min_wh_n_mode": "live", "ra_rec_gate": "live", "ra_nobounce": "live", "rec_release": "live", "rec_size_mult": 1.6}"#;
    let mut c = Ctx::new(&[&RE_ON[..], &WH[..]].concat());
    c.p.bh90.rec.first_done = false;
    c.keys(live);
    let e = c.r().eff.clone();
    assert_eq!((e.wh_mode, e.gate, e.nob, e.rel, e.mult, c.r().on), (M3::Log, M3::Log, M3::Log, M3::Log, 1.0, true));
    assert_eq!(c.r().held_keys, vec![K_WHM, K_GATE, K_NOB, K_REL, K_MULT]);
    assert_eq!(c.ev("presend_live_ledger_mode").iter().filter(|r| r["err"] == "held" && r["dip91"] == true).count(), 5);
    assert!(c.lines.iter().any(|l| l.contains("\"rec_size_mult\" is HELD") && l.contains("stays at 1.0")));
    // the same file read again changes nothing; "log" lifts a rule's hold, then live is live
    c.keys(live);
    assert_eq!(c.r().eff.gate, M3::Log);
    c.keys(&live.replace(r#""ra_rec_gate": "live""#, r#""ra_rec_gate": "log""#));
    c.keys(live);
    assert_eq!((c.r().eff.gate, c.r().eff.nob, c.r().eff.mult), (M3::Live, M3::Log, 1.0));
    c.keys(&live.replace("live", "log").replace("1.6", "1.0"));
    c.keys(live);
    let e = c.r().eff.clone();
    assert_eq!((e.wh_mode, e.gate, e.nob, e.rel, e.mult), (M3::Live, M3::Live, M3::Live, M3::Live, 1.6));
    assert!(c.lines.iter().any(|l| l.contains("*** REC SIZE:") && l.contains("now spend 1.60 x") && l.contains("cap 1.000 SOL")), "{:?}", c.lines.last());
    let ch = c.ev("presend_live_ledger_mode").into_iter().rev().find(|r| r["ok"] == true).unwrap();
    assert_eq!((ch["dip91"]["rec_size_mult"].as_f64(), ch["was"]["dip91"]["rec_size_mult"].as_f64(), ch["dip91"]["ra_nobounce"].as_str()), (Some(1.6), Some(1.0), Some("live")));
    // a bad value: refused, the old value stays
    c.keys(&live.replace("1.6", "3.0"));
    assert_eq!((c.r().eff.mult, c.r().ctl_errors >= 1), (1.6, true));
    assert_eq!(c.p.rec91_fs().unwrap()["ra_rec_gate"], "live");
    // gone from the file: everything off
    c.keys("{}");
    assert!(!c.r().on && c.r().book.is_none() && !c.sh().on.load(Ordering::Relaxed) && c.r().used);
    // "t2_min_wh_n" live without the paper learning: a new whale could never reach N: REFUSED, runs as log
    for extra in [&RE_ON[..], &[&RE_ON[..], &WH[..2]].concat()[..]] {
        let mut c = Ctx::new(extra);
        c.keys(r#"{"t2_min_wh_n": 2}"#);
        c.keys(r#"{"t2_min_wh_n": 2, "t2_min_wh_n_mode": "live"}"#);
        assert_eq!(c.r().eff.wh_mode, M3::Log);
        assert!(c.ev("presend_live_ledger_mode").iter().any(|r| r["key"] == K_WHM && r["err"].as_str().unwrap_or("").contains("without the paper learning")), "{:?}", c.lines);
    }
}

/// THE GOLDEN: no key of this part = dip90's (dip63's golden) digest; every key at its off value = the same; every rule at log, and every
/// rule at live (held at the first read) = the same digest once this part's own records / lines / fields / state parts are cut
#[test]
fn dip91_golden_rec_absent_off_and_log() {
    let _acct = ACCT_TESTS.lock().unwrap_or_else(|e| e.into_inner());
    arbx::feeds::own_fail_watch([0x5Au8; 32]);
    let rt = tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap();
    let _g2 = rt.enter();
    let with = |x: &str| format!("{}, {x}}}", CTL_R124ISH.trim_end().trim_end_matches('}'));
    let p = golden_ra_lines(CTL_R124ISH).expect("testdata/presend_parity.json");
    let (d0, n0, arms0, fills0) = ra_digest(&p);
    assert_eq!(d0, DIP63_GOLDEN_RA, "no key of this part: dip90 byte for byte");
    let p = golden_ra_lines(&with(r#""t2_min_wh_n": 0, "t2_min_wh_n_mode": "log", "ra_rec_gate": "off", "ra_rec_slots": 2, "ra_nobounce": "off", "ra_nobounce_x": 1.005, "rec_release": "off", "rec_release_min": 0.008, "rec_release_fee_cap": 0.3, "rec_release_loss_cap": 0.3, "rec_size_mult": 1.0, "rec_size_min": 0.008, "rec_max_age_h": 36, "rec_preload": "/nonexistent/x.json""#)).unwrap();
    let (d, n, ..) = ra_digest(&p);
    eprintln!("dip91 golden, every rec key at its off value: {n} lines, sha256 {d}");
    assert_eq!((d.as_str(), n), (DIP63_GOLDEN_RA, n0), "every key at its off value: nothing written");
    for keys in [ALL_LOG.to_string(), format!("{}, \"rec_size_mult\": 1.5", ALL_LOG.replace("\"log\"", "\"live\""))] {
        let p = golden_ra_lines(&with(&keys)).unwrap();
        let (mut own, mut cut) = (0usize, 0usize);
        let ps: Vec<(u8, Vec<String>)> = p.iter().map(|(t, lines)| (*t, lines.iter().filter_map(|l| {
            if let Some(j) = l.strip_prefix("R ") {
                let v: serde_json::Value = serde_json::from_str(j).unwrap();
                if v["ev"].as_str().is_some_and(|e| e.starts_with("rec_")) || v.get("dip91").is_some() { own += 1; return None; }
                // the fields are cut out of the TEXT (a parse + print of the record would move float digits)
                let mut x = j.to_string();
                for k in ["rec", "rec_wh"] { if let Some(y) = cut_key(&x, k) { cut += 1; x = y; } }
                Some(format!("R {x}"))
            } else if let Some(j) = l.strip_prefix("F ") {
                Some(format!("F {}", cut_key(j, "dip91_rec").unwrap_or_else(|| j.to_string())))
            } else if l.starts_with("L ") {
                if l.contains("PRESEND LIVE LEDGER MODES dip91") || l.starts_with("L REC status") || l.starts_with("L   REC ") { own += 1; return None; }
                Some(l.clone())
            } else { Some(l.clone()) }
        }).collect())).collect();
        let (d, n, arms, fills) = ra_digest(&ps);
        eprintln!("dip91 golden, {keys}: {n} lines after the cut ({own} REC records / lines out, {cut} fields cut; {arms} re-arm arms, {fills} re-arm fills), sha256 {d}");
        assert!(own >= 2 && cut >= arms0, "its records and its fields are there ({own}, {cut} of {arms0} arms)");
        assert_eq!((arms, fills), (arms0, fills0));
        assert_eq!(d, DIP63_GOLDEN_RA, "{keys} must not change any other record");
    }
}

/// the list: missing / bad / too old / usable again; a silent tap: the record rules fail open, loudly
#[test]
fn dip91_rec_list_and_silence_fail_open() {
    let _acct = ACCT_TESTS.lock().unwrap_or_else(|e| e.into_inner());
    let mut c = Ctx::new(&RE_ON);
    c.keys(r#"{"ra_rec_gate": "log", "rec_release": "log"}"#);
    c.keys(r#"{"ra_rec_gate": "live", "rec_release": "live", "rec_max_age_h": 36}"#);
    let now = arbx::fast::mono_ns();
    assert!(c.sh().open(now) && !c.sh().list_ok.load(Ordering::Relaxed));
    c.p.rec91_list_set(Err("/x: not there".into()));
    c.drain();
    assert_eq!((c.ev("rec_list").pop().unwrap()["ok"].as_bool(), c.r().fallback.as_deref()), (Some(false), Some("no list")));
    assert!(c.lines.iter().any(|l| l.contains("REC LIST NOT USABLE (no list): ra_rec_gate, rec_release fall back to log only")), "{:?}", c.lines);
    // a good list, but 40 h old
    let l = c.list_of(&[(R1, 0.006)], 40.0);
    c.p.rec91_list_set(Ok(l)); c.drain();
    assert!(c.r().fallback.as_deref().is_some_and(|w| w.contains("40.0 h old (max 36 h)")) && c.sh().open(now), "{:?}", c.r().fallback);
    // a fresh one: usable again; the tap has not brought a try yet: still open; one try: not
    c.p.rec91_list_set(Ok(c.list_of(&[(R1, 0.006), (R2, 0.003)], 0.0))); c.drain();
    assert!(c.r().fallback.is_none() && c.sh().list_ok.load(Ordering::Relaxed) && c.sh().open(arbx::fast::mono_ns()) && c.lines.iter().any(|l| l.contains("REC LIST usable again: ra_rec_gate, rec_release live")));
    c.tries(&[0xEE; 32], 5, R1, Kind::Noop); c.p.rec91_drain();
    let last = c.sh().last_ns.load(Ordering::Relaxed);
    assert!(!c.sh().open(last + STALE_NS) && c.sh().open(last + STALE_NS + 1));
    // a bad file later: the last good list stays
    c.p.rec91_list_set(Err("bad".into())); c.drain();
    assert!(c.r().fallback.is_none() && c.r().list.as_ref().unwrap().m.len() == 2 && c.lines.last().unwrap().contains("the last good list stays"));
    // a list that gets too old while it is in force: back to log; a wider age brings it back
    c.p.rec91_list_set(Ok(c.list_of(&[(R1, 0.006)], 30.0))); c.drain();
    c.keys(r#"{"ra_rec_gate": "live", "rec_release": "live", "rec_max_age_h": 24}"#);
    assert!(c.r().fallback.is_some());
    c.keys(r#"{"ra_rec_gate": "live", "rec_release": "live", "rec_max_age_h": 48}"#);
    assert!(c.r().fallback.is_none());
    // the loader thread reads the file named by the key
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("target").join(format!("dip91_list_{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let f = dir.join("l.json");
    std::fs::write(&f, format!(r#"{{"made": {}, "to_slot": 0, "wallets": [{{"w": "{}", "q": 0.5, "n": 3}}]}}"#, arbx::feeds::clock::now_ns() / 1_000_000_000, b58(&R9))).unwrap();
    c.p.rec91_apply(parse(&format!(r#"{{"ra_rec_gate": "log", "rec_preload": "{}"}}"#, f.display())), "t");
    let t = Instant::now();
    while c.r().loading && t.elapsed() < Duration::from_secs(5) { std::thread::sleep(Duration::from_millis(5)); c.p.rec91_list_take(); }
    assert_eq!(c.r().list.as_ref().unwrap().m.get(&rt::head(&R9)), Some(&0.5));
    assert!(arbx::feeds::rec_tap_on());
    let _ = std::fs::remove_dir_all(&dir);
}

/// THE TAP -> THE BOOK -> THE RECORDS, an RA window at log: the arm's REC, the slot records, the tries, a failed try's fee, the fill, the
/// realized result, each under its verdict; nothing is withheld
#[test]
fn dip91_rec_log_an_ra_window_and_its_accounting() {
    let _acct = ACCT_TESTS.lock().unwrap_or_else(|e| e.into_inner());
    arbx::feeds::own_fail_watch(USER);
    let mut c = Ctx::new(&RE_ON);
    c.keys(&format!("{{{ALL_LOG}}}"));
    c.list();
    let mut z = c.token(90, 1000, &[]);
    let mut t3 = c.token(3, 1010, &[(BAD, 7.0), (G, 8.0)]);
    c.tries(&t3.mint, 1011, R1, Kind::Early);
    c.tries(&t3.mint, 1011, R1, Kind::Early);
    c.tries(&t3.mint, 1012, R1, Kind::Buy);
    c.tries(&t3.mint, 1012, R9, Kind::Buy);
    let d = t3.sell_tok(BAD, pct(7.0)); let v_dump = d.vsol; c.tx(1012, 5, vec![d], vec![]);
    // a 1% bounce behind the dump IN ITS OWN SLOT: it counts from the next slot on
    let e = t3.buy([0x21; 32], v_dump / 100); c.tx(1012, 6, vec![e], vec![]);
    c.clock(&mut z, 1015, 1015);
    let w = c.w(&t3.mint);
    let arm = c.ev("presend_live_arm").into_iter().find(|r| r["w"] == w).unwrap();
    let s = arm["arm_slot"].as_u64().unwrap();
    assert_eq!((arm["kind"].as_str(), s, arm["rec"]["r1"].as_f64(), arm["rec"]["r5"].as_f64(), arm["rec"]["hist_ok"].as_bool()), (Some("rearm"), 1015, Some(0.0), Some(0.012), Some(true)), "R1 in two slots counts twice, once per slot: {arm}");
    let b = c.r().book.as_ref().unwrap();
    assert_eq!((b.n.early, b.n.buy, b.n.new, b.n.unlisted), (2, 1, 2, 1));
    // slot 1015: nobody listed in 1013 / 1014: "no_rival" (would withhold); at log the try goes out
    let (sig, _, why, a) = c.due(w, 1015);
    assert_eq!((why, a["rec"]["cls"].as_str(), a["rec"]["r5"].as_f64()), (None, Some("no_rival"), Some(0.012)));
    let sl = c.ev("rec_slot").pop().unwrap();
    assert_eq!((sl["w"].as_u64(), sl["slot"].as_u64(), sl["kind"].as_str(), sl["cls"].as_str(), sl["would"].clone(), sl["vr"].as_f64()),
        (Some(w), Some(1015), Some("rearm"), Some("no_rival"), serde_json::json!({"gate": true, "nob": false, "rel": false, "wh": false}), Some(1.01)), "{sl}");
    assert!(sl.get("held").is_none());
    // a second try in the slot: no second slot record
    let _ = c.due(w, 1015);
    assert_eq!((c.ev("rec_slot").len(), c.tot(true, "no_rival").slots, c.tot(true, "no_rival").tries), (1, 1, 2));
    // R2 tries in slot 1016: slot 1017 passes; the first try lands failed: its fee under ITS verdict; the slot-1017 try fills
    c.tries(&t3.mint, 1016, R2, Kind::Noop);
    c.tx_sig(1016, 3, sig, USER, vec![], vec![], false);
    c.clock(&mut z, 1017, 1017);
    let (sig2, n2, _, a) = c.due(w, 1017);
    assert_eq!((a["rec"]["cls"].as_str(), a["rec"]["r1"].as_f64()), (Some("pass"), Some(0.003)));
    let x = c.tot(true, "no_rival");
    assert!(x.failed == 1 && x.fee > 0 && c.tot(true, "pass") == Tot { slots: 1, tries: 1, ..Default::default() });
    c.fill(&mut t3, sig2, 1018, 8, 296_000_000);
    let f = c.ev("presend_live_fill").pop().unwrap();
    assert_eq!((f["n"].as_u64(), f["rec"]["cls"].as_str(), f["rec"]["r1"].as_f64()), (Some(n2 as u64), Some("pass"), Some(0.003)));
    let done = c.p.rec91_done(w).unwrap();
    let mut rz = serde_json::json!({"ev": "presend_live_realized", "w": w, "pnl": 31_000_000});
    realized(&done, &mut rz, c.sh(), 31_000_000);
    assert_eq!((rz["rec"]["cls"].as_str(), c.tot(true, "pass").fills, c.tot(true, "pass").rz_n, c.tot(true, "pass").rz), (Some("pass"), 1, 1, 31_000_000));
    // the filled window leaves the sender a second later (a pass that took its try just before must still judge it); kept here for its landings
    assert!(c.sh().wins.read().unwrap().contains_key(&w));
    std::thread::sleep(Duration::from_millis(1_050)); c.p.rec91_tick(); c.drain();
    assert!(c.sh().wins.read().unwrap().is_empty() && c.r().wins.contains_key(&w));
    // the status record + line, run_end, the filter state
    c.p.bh90.rec.status_at = None; c.p.rec91_tick(); c.drain();
    let st = c.ev("rec_status").pop().unwrap();
    assert_eq!((st["by"]["ra"]["pass"]["realized"].as_f64(), st["by"]["ra"]["no_rival"]["tries"].as_u64(), st["ra_rec_gate"].as_str(), st["open"].as_bool(), st["list"]["wallets"].as_u64()), (Some(0.031), Some(2), Some("log"), Some(false), Some(2)), "{st}");
    assert!(c.lines.iter().any(|l| l.starts_with("REC status: new whale log (< 2) | RA rival gate log") && l.contains("pass 1/1/1 +0.031")), "{:?}", c.lines.last());
    assert_eq!(c.p.finish(1100, None)["dip91_rec"]["by"]["ra"]["pass"]["fills"], 1);
}

/// THE RULES LIVE on an RA window (the sender's functions, no thread): no rival / no bounce / both hold the slot; a slot that passes sends;
/// a listed try that arrives while the slot runs opens it at the next try; no list: the bounce rule only
#[test]
fn dip91_rec_live_ra_gates() {
    let _acct = ACCT_TESTS.lock().unwrap_or_else(|e| e.into_inner());
    let mut c = Ctx::new(&RE_ON);
    c.keys(r#"{"ra_rec_gate": "log", "ra_nobounce": "log"}"#);
    c.keys(r#"{"ra_rec_gate": "live", "ra_nobounce": "live"}"#);
    c.list();
    let mut z = c.token(90, 1000, &[]);
    let mut t3 = c.token(3, 1010, &[(BAD, 7.0), (G, 8.0)]);
    let d = t3.sell_tok(BAD, pct(7.0)); let v = d.vsol; c.tx(1012, 5, vec![d], vec![]);
    c.clock(&mut z, 1013, 1015);
    let w = c.w(&t3.mint);
    assert_eq!(c.due(w, 1015).2, Some(SK_GATE), "both would hold: the first rule names it");
    let sl = c.ev("rec_slot").pop().unwrap();
    assert_eq!((sl["cls"].as_str(), sl["held"].as_str(), c.tot(true, "no_rival+no_bounce").withheld), (Some("no_rival+no_bounce"), Some(SK_GATE), 1));
    assert_eq!(c.p.wins[&w].sent, 0);
    // a listed try of slot 1015 arrives: slot 1016 is held by the bounce rule only
    c.tries(&t3.mint, 1015, R2, Kind::Early);
    c.clock(&mut z, 1016, 1016);
    assert_eq!(c.due(w, 1016).2, Some(SK_NOB));
    // a 0.6% bounce INSIDE slot 1017 does not count for slot 1017, it does for 1018
    let e = t3.buy([0x21; 32], v * 6 / 1000); c.tx(1017, 5, vec![e], vec![]);
    assert_eq!(c.due(w, 1017).2, Some(SK_NOB));
    c.clock(&mut z, 1018, 1018);
    assert_eq!(c.due(w, 1018).2, Some(SK_GATE), "1016 and 1017: nobody listed");
    // the slot is judged again at each try: a late try of slot 1017 opens it
    c.tries(&t3.mint, 1017, R2, Kind::Early); c.p.rec91_drain();
    let (_, _, why, a) = c.due(w, 1018);
    assert_eq!((why, a["rec"]["cls"].as_str(), c.p.wins[&w].sent), (None, Some("pass"), 1));
    // the list gone: the record rule fails open, the bounce rule holds on
    c.sh().list_ok.store(false, Ordering::Relaxed);
    c.clock(&mut z, 1020, 1020);
    let (_, _, why, a) = c.due(w, 1020);
    assert_eq!((why, a["rec"]["cls"].as_str(), a["rec"]["open"].as_bool()), (None, Some("unknown"), Some(true)));
    // "ra_rec_slots": 5 looks further back
    c.sh().list_ok.store(true, Ordering::Relaxed);
    assert_eq!(c.due(w, 1020).2, Some(SK_GATE));
    c.keys(r#"{"ra_rec_gate": "live", "ra_nobounce": "live", "ra_rec_slots": 5}"#);
    assert_eq!(c.due(w, 1020).2, None);
}

/// "t2_min_wh_n": log = the window arms and says so; live = skipped LAST, and THE NEW WHALE LEARNS from its paper results until it trades
#[test]
fn dip91_rec_new_whale_skips_and_learns() {
    let _acct = ACCT_TESTS.lock().unwrap_or_else(|e| e.into_inner());
    let mut c = Ctx::new(&[&RE_ON[..], &WH[..]].concat());
    c.keys(r#"{"t2_min_wh_n": 2}"#);
    let trig = |c: &mut Ctx, k: u8, s: u64| -> (Pk, String) {
        let mut t = c.token(k, s, &[(BAD, 3.0)]);
        let e = t.buy_tok(X, pct(6.0)); c.tx(s + 2, 5, vec![e], vec![]);
        let r = c.recs.iter().rev().find(|r| (r["ev"] == "presend_live_arm" || r["ev"] == "presend_live_skip") && r["trig"]["mint"] == b58(&t.mint)).unwrap();
        (t.mint, r["trig"]["sig"].as_str().unwrap().to_string())
    };
    // the shadow's records of a trigger: armed, row c filled at `sol_in`, closed at `net`
    let shadow = |c: &mut Ctx, w: u64, sig: &str, fill: bool, net: f64| {
        c.p.on_shadow_rec(&serde_json::json!({"ev": "presend_arm", "w": w, "sig": sig}));
        if fill { c.p.on_shadow_rec(&serde_json::json!({"ev": "presend_fill", "w": w, "row": "c", "entry": {"sol_in": 500_000_000u64}})); c.p.on_shadow_rec(&serde_json::json!({"ev": "presend_exit", "w": w, "row": "c", "net_cheap": net})); }
        else { c.p.on_shadow_rec(&serde_json::json!({"ev": "presend_disarm", "w": w})); }
        c.drain();
    };
    let led = |c: &Ctx| { let h = c.p.sh.wh.lock().unwrap().get(false, false, &X); (h.n, h.pn) };
    // LOG: the window arms, "rec_wh" on its record; an armed window's paper teaches nothing (as today)
    let (m, sig) = trig(&mut c, 1, 1000);
    let arm = c.ev("presend_live_arm").pop().unwrap();
    assert!(c.p.armed.contains_key(&m) && arm["rec_wh"] == serde_json::json!({"n": 0, "min": 2, "would_skip": true}) && arm["rec"]["wh_ok"] == false, "{arm}");
    shadow(&mut c, 1, &sig, true, 0.05);
    assert_eq!((led(&c), c.r().n.wh_would), ((0, 0), 1));
    // LIVE: skipped "wh_new"; its paper result (at our size) goes into the ledger as a paper position; a paper window without a fill: nothing
    c.keys(r#"{"t2_min_wh_n": 2, "t2_min_wh_n_mode": "live"}"#);
    let (m2, sig2) = trig(&mut c, 2, 1100);
    let sk = c.ev("presend_live_skip").pop().unwrap();
    assert_eq!((c.p.armed.contains_key(&m2), sk["why"].as_str(), sk["rec_wh"].clone(), sk["wh_n"].as_u64()), (false, Some("wh_new"), serde_json::json!({"n": 0, "min": 2}), Some(0)));
    assert!(c.lines.iter().any(|l| l.contains("NEW-WHALE SKIP") && l.contains("0 position(s) in the whale ledger (needs 2)")));
    shadow(&mut c, 2, &sig2, true, 0.05);
    let pr = c.ev("presend_live_wh_paper").pop().expect("the paper result is a position of the whale");
    assert_eq!((led(&c), pr["credit"].as_f64(), pr["whale"].as_str().unwrap().to_string()), ((1, 1), Some(0.04), b58(&X)), "0.05 at 0.5 SOL in = 0.04 at our 0.4");
    let (_, sig3) = trig(&mut c, 3, 1200);
    shadow(&mut c, 3, &sig3, false, 0.0);
    assert_eq!(led(&c), (1, 1), "its limit was never hit: not a position");
    let (_, sig4) = trig(&mut c, 4, 1300);
    shadow(&mut c, 4, &sig4, true, -0.01);
    assert_eq!((led(&c), c.r().n.wh_skip), ((2, 2), 3));
    // the whale reached N: its next trigger ARMS
    let (m5, _) = trig(&mut c, 5, 1400);
    let arm = c.ev("presend_live_arm").pop().unwrap();
    assert!(c.p.armed.contains_key(&m5) && arm["trig"]["mint"] == b58(&m5) && arm.get("rec_wh").is_none() && arm["rec"]["wh_ok"] == true, "{arm}");
    // decided LAST: a trigger another filter refuses keeps that filter's name (here: the create slot)
    let mut t = c.token_by(6, 1500, G, &[(BAD, 3.0)]);
    let e = t.buy_tok(G, pct(6.0)); c.tx(1500, 9, vec![e], vec![]);
    assert_eq!(c.ev("presend_live_skip").pop().unwrap()["why"], "create_slot");
}

/// THE RELEASE of a create-slot T2 window: log = its passing slots on the rec_held record, nothing armed; live = armed at the first slot that
/// passes, on the curve of now, its own last slot, and then only slots that pass send; its whale's sale, a new whale, a listed blocker
#[test]
fn dip91_rec_release_create_slot() {
    let _acct = ACCT_TESTS.lock().unwrap_or_else(|e| e.into_inner());
    let run = |live: bool, wh_n: u32| -> (Ctx, Tk, Tk) {
        let mut c = Ctx::new(&[&RE_ON[..], &WH[..]].concat());
        c.keys(r#"{"rec_release": "log"}"#);
        if live { c.keys(r#"{"rec_release": "live"}"#); }
        c.list();
        for _ in 0..wh_n { c.p.sh.wh.lock().unwrap().add(false, false, X, 1_000_000, false); }
        let z = c.token(90, 990, &[]);
        let mut t = c.token_by(1, 1000, X, &[]);
        let e = t.buy_tok(X, pct(6.0)); c.tx(1000, 9, vec![e], vec![]);
        let sk = c.ev("presend_live_skip").pop().unwrap();
        assert_eq!((sk["why"].as_str(), c.p.armed.contains_key(&t.mint)), (Some("create_slot"), false), "the refusal is dip90's");
        (c, z, t)
    };
    // LOG
    let (mut c, mut z, t) = run(false, 2);
    assert_eq!(c.r().held.len(), 1);
    let en = c.r().held[0].en;
    c.tries(&t.mint, 1001, R1, Kind::Early); c.tries(&t.mint, 1002, R2, Kind::Early);
    c.clock(&mut z, 1001, en + 1);
    let h = c.ev("rec_held").pop().expect("its record at its end");
    // REC5 at 1003 = slot 1001 (0.006); at 1004..1007 = 0.009 > 0.008; at 1008 = slot 1002 only (0.003)
    let slots: Vec<u64> = h["pass"].as_array().unwrap().iter().map(|x| x[0].as_u64().unwrap()).collect();
    assert_eq!((h["held"].as_str(), h["end"].as_str(), slots, h.get("w").is_none(), h["mode"].as_str()), (Some("create_slot"), Some("expired"), vec![1004, 1005, 1006, 1007], true, Some("log")), "{h}");
    assert!(c.ev("presend_live_arm").is_empty() && c.r().held.is_empty() && (c.r().n.held_slots, c.r().n.held_armed) == (4, 0));
    // LIVE: armed in slot 1004 through the normal arm code
    let (mut c, mut z, mut t) = run(true, 2);
    let trig0 = c.p.st.triggers;
    c.tries(&t.mint, 1001, R1, Kind::Early); c.tries(&t.mint, 1002, R2, Kind::Early);
    let e = t.buy([0x21; 32], S); let v_now = e.vsol; c.tx(1002, 4, vec![e], vec![]);
    c.clock(&mut z, 1003, 1003);
    assert!(c.p.armed.is_empty());
    let t0 = arbx::fast::mono_ns();
    c.clock(&mut z, 1004, 1004);
    let w = c.w(&t.mint);
    let arm = c.ev("presend_live_arm").pop().unwrap();
    assert_eq!((arm["w"].as_u64(), arm["en_slot"].as_u64(), arm["rec_release"]["held"].as_str(), arm["rec_release"]["slot"].as_u64(), arm["trig"]["slot"].as_u64()), (Some(w), Some(en), Some("create_slot"), Some(1004), Some(1000)), "{arm}");
    assert_eq!((c.p.st.triggers, c.ev("rec_held").pop().unwrap()["end"].as_str().map(String::from)), (trig0, Some("armed".into())), "one trigger, counted once");
    { let g = c.p.sh.wins.lock().unwrap(); let s = g.iter().find(|s| s.id == w).unwrap(); assert!(s.vsol == v_now && s.pos.0 == 1002 && s.st_ns < t0 + 40_000_000 && !s.rearm, "its first limit is on the curve now; no 50 ms start delay"); }
    // its slots: 1004 passes, 1008 (REC5 0.003) does not: nothing is sent, no slot record; the window stays armed
    assert_eq!(c.due(w, 1004).2, None);
    let n = c.ev("rec_slot").len();
    c.clock(&mut z, 1005, 1008);
    assert_eq!((c.due(w, 1008).2, c.ev("rec_slot").len(), c.p.armed.contains_key(&t.mint)), (Some(SK_HELD), n, true));
    assert_eq!((c.tot(false, "rel_create_slot").slots, c.tot(false, "rel_create_slot").tries), (1, 1));
    // the release goes back to log: the window only it armed ends
    c.keys(r#"{"rec_release": "log"}"#);
    assert!(!c.p.armed.contains_key(&t.mint) && c.ev("presend_live_disarm").pop().unwrap()["why"] == "rec_release_mode");
    // a NEW whale's window is never kept; the whale's sale ends a kept one; an armed window on the token makes it wait
    let (c, _, _) = run(true, 1);
    assert!(c.r().held.is_empty());
    let (mut c, mut z, mut t) = run(true, 2);
    c.tries(&t.mint, 1001, R1, Kind::Early); c.tries(&t.mint, 1002, R2, Kind::Early);
    let e = t.sell_tok(X, pct(1.0)); c.tx(1002, 4, vec![e], vec![]);
    c.clock(&mut z, 1003, 1004);
    assert!(c.r().held.is_empty() && c.p.armed.is_empty() && c.r().n.held_ended == 1);
    // the kill switch / a stop: a kept window ends, nothing arms
    let (mut c, mut z, t) = run(true, 2);
    c.tries(&t.mint, 1001, R1, Kind::Early); c.tries(&t.mint, 1002, R2, Kind::Early);
    c.p.stop("test");
    c.clock(&mut z, 1003, 1004);
    assert!(c.r().held.is_empty() && c.p.armed.is_empty());
}

/// THE RELEASE of an RA window the fresh-holders skip refused; its QUIET clock goes on; the release's budgets end it
#[test]
fn dip91_rec_release_fresh_holders_and_budgets() {
    let _acct = ACCT_TESTS.lock().unwrap_or_else(|e| e.into_inner());
    arbx::feeds::own_fail_watch(USER);
    let mut c = Ctx::new(&[&RE_ON[..], &["--presend-live-ann", "on", "--presend-live-f3-log", "--presend-live-fresh-skip", "0:5", "--presend-live-fresh-skip-mode", "live"]].concat());
    c.keys(r#"{"rec_release": "log"}"#);
    c.keys(r#"{"rec_release": "live", "rec_release_fee_cap": 0.001}"#);
    c.list();
    let mut z = c.token(90, 1000, &[]);
    // G's 8% was bought in the create slot: a fresh holder
    let mut t = c.token(3, 1010, &[(BAD, 7.0), (G, 8.0)]);
    let d = t.sell_tok(BAD, pct(7.0)); let v = d.vsol; c.tx(1012, 5, vec![d], vec![]);
    let e = t.buy([0x21; 32], v / 50); c.tx(1013, 5, vec![e], vec![]);
    for (s, r) in [(1013u64, R1), (1014, R2)] { c.tries(&t.mint, s, r, Kind::Early); }
    c.clock(&mut z, 1014, 1015);
    let sk = c.ev("presend_live_skip").into_iter().rev().find(|r| r["mint"] == b58(&t.mint)).unwrap();
    assert_eq!((sk["why"].as_str(), c.r().held.len()), (Some("fresh_holders"), 1), "{sk}");
    let lo = c.r().held[0].lo;
    // REC5 at 1015 = slots 1009..1013 = 0.006; at 1016 = 1010..1014 = 0.009, a listed try in s-2, a 2% bounce: armed in slot 1016
    c.clock(&mut z, 1016, 1016);
    let w = c.w(&t.mint);
    let arm = c.ev("presend_live_arm").pop().unwrap();
    assert_eq!((arm["w"].as_u64(), arm["kind"].as_str(), arm["rec_release"]["held"].as_str(), arm["en_slot"].as_u64(), lo), (Some(w), Some("rearm"), Some("fresh_holders"), Some(1012 + 3 + 20), 1015), "{arm}");
    assert_eq!(c.p.rm.as_ref().unwrap().wins[&w].arm_slot, lo, "QUIET counts from the refused window's arm slot");
    let (sig, _, why, a) = c.due(w, 1016);
    assert_eq!((why, a["rec"]["cls"].as_str()), (None, Some("rel_fresh_holders")));
    // its failed try: the release's own fee budget (0.001 SOL): not yet; a second big fee: back to log, held, the window ends
    c.tx_sig(1017, 3, sig, USER, vec![], vec![], false);
    let fee = c.sh().rel_fee.load(Ordering::Relaxed);
    assert!(fee > 0 && fee == c.tot(true, "rel_fresh_holders").fee && c.r().budget.is_none());
    c.sh().rel_fee.store(1_000_000, Ordering::Relaxed);
    c.p.rec91_tick(); c.drain();
    assert_eq!((c.r().budget, c.r().eff.rel, c.r().k.rel, c.p.armed.contains_key(&t.mint)), (Some(K_RFEE), M3::Log, M3::Live, false));
    assert_eq!((c.ev("presend_live_disarm").pop().unwrap()["why"].as_str(), c.ev("rec_budget").len()), (Some("rec_release_budget"), 1));
    // the same file again: still held; "log", then "live": on again (the budget counts on: the caps are the run's)
    c.keys(r#"{"rec_release": "live", "rec_release_fee_cap": 0.001}"#);
    assert_eq!(c.r().eff.rel, M3::Log);
    c.keys(r#"{"rec_release": "log"}"#);
    c.keys(r#"{"rec_release": "live", "rec_release_fee_cap": 0.3, "rec_release_loss_cap": 0.05}"#);
    assert_eq!(c.r().eff.rel, M3::Live);
    // a released position's loss counts to the loss cap
    let t91 = T91 { n: 1, slot: 1016, v: V::default(), cls: 6, sized: false };
    realized(&(t91, false), &mut serde_json::json!({}), c.sh(), -60_000_000);
    c.p.rec91_tick(); c.drain();
    assert_eq!((c.r().budget, c.r().eff.rel), (Some(K_RLOSS), M3::Log));
}

/// "rec_size_mult": the spend of a try signed at a high REC5, its cap, the fill's cost
#[test]
fn dip91_rec_size() {
    let _acct = ACCT_TESTS.lock().unwrap_or_else(|e| e.into_inner());
    arbx::feeds::own_fail_watch(USER);
    let mut c = Ctx::new(&RE_ON);
    c.keys(r#"{"ra_rec_gate": "log"}"#);
    c.keys(r#"{"ra_rec_gate": "log", "rec_size_mult": 1.5}"#);
    c.list();
    let mut z = c.token(90, 1000, &[]);
    let mut t = c.token(1, 1000, &[(BAD, 3.0)]);
    let e = t.buy_tok(X, pct(6.0)); c.tx(1002, 5, vec![e], vec![]);
    let w = c.w(&t.mint);
    c.tries(&t.mint, 1002, R1, Kind::Early); c.tries(&t.mint, 1002, R2, Kind::Early);
    c.clock(&mut z, 1003, 1003);
    let sw = c.p.sh.wins.lock().unwrap()[0].clone();
    let j = |c: &Ctx, s: u64| { let j = judge(&c.p.sh, &sw, s, arbx::fast::mono_ns()).unwrap(); (j.spend, j.sized) };
    assert_eq!((j(&c, 1003), j(&c, 1004)), ((400_000_000, false), (600_000_000, true)), "REC5 reads slots s-6..s-2");
    // never above the per-buy cap (1 SOL here), never below the window's own size
    c.keys(r#"{"ra_rec_gate": "log", "rec_size_mult": 2.0}"#);
    c.sh().cap.store(700_000_000, Ordering::Relaxed);
    assert_eq!(j(&c, 1004).0, 700_000_000);
    c.sh().cap.store(300_000_000, Ordering::Relaxed);
    assert_eq!(j(&c, 1004), (400_000_000, false));
    c.sh().cap.store(1_000_000_000, Ordering::Relaxed);
    c.clock(&mut z, 1004, 1004);
    let (sig, _, _, a) = c.due(w, 1004);
    assert_eq!((a["rec"]["sized"].as_bool(), c.p.w_spend(w)), (Some(true), 800_000_000));
    c.fill(&mut t, sig, 1005, 8, 790_000_000);
    let f = c.ev("presend_live_fill").pop().unwrap();
    assert_eq!((f["spend"].as_u64(), c.p.pos[&t.mint].spend), (Some(800_000_000), 800_000_000));
    // no list: the window's own size
    c.sh().list_ok.store(false, Ordering::Relaxed);
}

/// THE SENDER THREAD, dry: the real loop with the rules live
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn dip91_rec_sender_thread() {
    let _g = crate::audit_tests::BH_GLOBALS.lock().unwrap_or_else(|e| e.into_inner());
    let mut cfg = gold::gold_cfg();
    cfg.dry = true; cfg.max_per_sec = 1_000; cfg.path_max_per_sec = 1_000;
    cfg.bd = Some(psbd::Gate::List { min: 3, slots: 100 });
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
    sh.bd.live.store(true, Ordering::SeqCst);
    const Z: u64 = 500_000;
    // the book: token 1's rivals in Z+1 (0.01) and Z+3; token 2 nothing
    let mk = |b: u8| -> Pk { [b; 32] };
    let mut book = Book::new(Arc::new(List { m: [(rt::head(&R1), 0.01)].into_iter().collect(), made: 1, to_slot: 1 }), &[]);
    let g = &sh.f47.rec;
    let reg = |book: &mut Book, id: u64, m: Pk, ra: bool, held: u8, vr: f64| {
        let v0 = 40_000_000_000u64;
        let w = Arc::new(W91 { id, mint: m, wi: WinIn { ra, wh_ok: true, hist_ok: true }, v0, held, cells: book.ensure(&m, Z), vh: Mutex::new(VHist::new(Z - 5, (v0 as f64 * vr) as u64)), last: AtomicU64::new(0), bd_last: AtomicU64::new(0), tries: Mutex::new(Vec::new()) });
        g.wins.write().unwrap().insert(id, w);
    };
    let now = arbx::fast::mono_ns();
    let win = |id: u64, m: Pk, rearm: bool, bots: usize| {
        let mut w = gold::gold_win(id, rearm, None, 0);
        w.mint = m; w.st_ns = now; w.en_slot = Z + 50; w.pace = pl::Pace::new(now, 12, 60_000_000); w.spend = 300_000_000;
        w.bd = Some(psbd::Snap { a: psbd::Slots::from_iter((0..bots as u64).map(|i| Z + i)), b: Default::default(), warm: true });
        w
    };
    // 1: RA, listed rivals, bounced. 2: RA, nobody listed. 3: RA, listed, no bounce. 4: T2, bot depth 0, listed. 5: T2, bot depth 0, nobody
    // listed. 6: T2 armed by the release (create slot), listed; 7: the same, nobody listed. 8: T2, nobody listed, enough bots
    let l = mk(1); let n = mk(2);
    for (id, m, ra, held, vr) in [(1, l, true, 0, 1.02), (2, n, true, 0, 1.02), (3, l, true, 0, 1.004), (4, l, false, 0, 1.0), (5, n, false, 0, 1.0), (6, l, false, 1, 1.0), (7, n, false, 1, 1.0), (8, n, false, 0, 1.0)] { reg(&mut book, id, m, ra, held, vr); }
    let mut k = Keys { gate: M3::Live, nob: M3::Live, rel: M3::Live, mult: 1.5, ..Keys::default() };
    g.set(&k, 400_000_000);
    g.list_ok.store(true, Ordering::Relaxed);
    let feed = |book: &mut Book, s: u64| { book.add(s, rt::head(&R1), &[l], 1, Kind::Early); g.last_ns.store(arbx::fast::mono_ns(), Ordering::Relaxed); };
    feed(&mut book, Z + 1); feed(&mut book, Z + 2);
    sh.slot.store(Z + 3, Ordering::Relaxed);
    { let mut w = sh.wins.lock().unwrap(); for (id, m, ra, bots) in [(1, l, true, 5), (2, n, true, 5), (3, l, true, 5), (4, l, false, 0), (5, n, false, 0), (6, l, false, 5), (7, n, false, 5), (8, n, false, 5)] { w.push(win(id, m, ra, bots)); } }
    let (atx, arx) = crossbeam_channel::unbounded::<Att>();
    sh.exited.store(false, Ordering::SeqCst);
    let th = { let sh = sh.clone(); std::thread::spawn(move || sender(sh, sc, out, atx)) };
    let mut recs: Vec<serde_json::Value> = Vec::new();
    let mut run = |ms: u64, recs: &mut Vec<serde_json::Value>| { let t = Instant::now(); while t.elapsed() < Duration::from_millis(ms) { for o in orx.try_iter() { if let POut::Rec(v) = o { recs.push(v); } } std::thread::sleep(Duration::from_millis(2)); } };
    // slot Z+3: REC5 = 0.01 (Z+1), s-1 / s-2 both listed
    run(250, &mut recs);
    let tries = |recs: &[serde_json::Value], w: u64, s: u64| -> Vec<serde_json::Value> { recs.iter().filter(|r| r["ev"] == "presend_attempt" && r["w"] == w && r["slot"] == s).cloned().collect() };
    let c = |recs: &[serde_json::Value], s: u64| -> Vec<bool> { (1..=8).map(|w| !tries(recs, w, s).is_empty()).collect() };
    assert_eq!(c(&recs, Z + 3), vec![true, false, false, true, false, true, false, true], "only the slots that pass, a released one and the T2 window the rules do not touch: {:?}", sh.skips.lock().unwrap());
    let t1 = tries(&recs, 1, Z + 3);
    assert!(t1.iter().all(|r| r["spend"] == 400_000_000 && r["rec"]["cls"] == "pass" && r["rec"]["sized"] == true && r["dry"] == true), "x 1.5 = 0.45, capped at 0.4: {}", t1[0]);
    assert!(tries(&recs, 4, Z + 3).iter().all(|r| r["rec"]["cls"] == "rel_bot_depth" && r["botdepth"]["block"] == true) && tries(&recs, 6, Z + 3)[0]["rec"]["cls"] == "rel_create_slot");
    assert!(tries(&recs, 8, Z + 3).iter().all(|r| r["spend"] == 300_000_000 && r["rec"]["cls"] == "pass"));
    let sk = sh.skips.lock().unwrap().clone();
    assert!(sk.get(SK_GATE).copied().unwrap_or(0) > 0 && sk.get(SK_NOB).copied().unwrap_or(0) > 0 && sk.get(SK_HELD).copied().unwrap_or(0) > 0 && sk.get("botdepth_withheld").copied().unwrap_or(0) > 0, "{sk:?}");
    let bdw: Vec<_> = recs.iter().filter(|r| r["ev"] == "presend_live_botdepth_withheld").collect();
    assert!(!bdw.is_empty() && bdw.iter().all(|r| r["w"] == 5 && r["rec"]["rel"] == false), "bot depth holds window 5 only: {bdw:?}");
    let ld = |a: &AtomicU64| a.load(Ordering::Relaxed);
    assert_eq!((ld(&g.bd_held[0]), ld(&g.bd_rel[0]), ld(&g.bd_would[0])), (2, 1, 0));
    assert_eq!(ld(&sh.bd.withheld[0]) as usize, sk["botdepth_withheld"] as usize, "a released try is not in the gate's withheld count");
    // slot Z+9: the rivals are gone (REC5 0): nothing of 1, 4, 6 any more; ONE slot record per window and slot
    sh.slot.store(Z + 9, Ordering::Relaxed);
    g.last_ns.store(arbx::fast::mono_ns(), Ordering::Relaxed);
    run(200, &mut recs);
    assert_eq!(c(&recs, Z + 9), vec![false, false, false, false, false, false, false, true]);
    for w in [1, 2, 3, 8] { assert_eq!(recs.iter().filter(|r| r["ev"] == "rec_slot" && r["w"] == w && r["slot"] == Z + 9).count(), 1); }
    // LOG: nothing is withheld by this part, nothing released, no bigger size; bot depth is itself again
    k = Keys { gate: M3::Log, nob: M3::Log, rel: M3::Log, ..Keys::default() };
    g.set(&k, 400_000_000);
    feed(&mut book, Z + 10); feed(&mut book, Z + 11);
    sh.slot.store(Z + 12, Ordering::Relaxed);
    run(250, &mut recs);
    assert_eq!(c(&recs, Z + 12), vec![true, true, true, false, false, false, false, true], "(6 and 7 exist only while the release is live)");
    assert!(tries(&recs, 1, Z + 12)[0]["spend"] == 300_000_000);
    assert!(ld(&g.bd_would[0]) >= 1 && ld(&g.bd_rel[0]) == 1);
    // THE LIST UNUSABLE while live: the record rules fail open: 2 sends, bot depth holds 4, the bounce rule still holds 3
    k = Keys { gate: M3::Live, nob: M3::Live, rel: M3::Live, mult: 2.0, ..Keys::default() };
    g.set(&k, 400_000_000);
    g.list_ok.store(false, Ordering::Relaxed);
    sh.slot.store(Z + 13, Ordering::Relaxed);
    run(250, &mut recs);
    assert_eq!(c(&recs, Z + 13), vec![true, true, false, false, false, false, false, true]);
    assert!(tries(&recs, 2, Z + 13)[0]["rec"]["open"] == true && tries(&recs, 1, Z + 13)[0]["spend"] == 300_000_000);
    // the kill switch stops every one of them, whatever the rules say
    g.list_ok.store(true, Ordering::Relaxed);
    sh.pause_pos.store(true, Ordering::Relaxed);
    feed(&mut book, Z + 13); feed(&mut book, Z + 14);
    sh.slot.store(Z + 15, Ordering::Relaxed);
    run(120, &mut recs);
    assert_eq!(c(&recs, Z + 15), vec![false; 8], "a position is open: nothing is sent, released or not");
    sh.wins.lock().unwrap().clear();
    sh.stop.store(true, Ordering::SeqCst);
    th.join().unwrap();
    *BLOCKHASH_CACHE.lock().unwrap() = None;
    let (p50, p99) = g.ns.lock().unwrap().pct();
    eprintln!("dip91 rec, the sender's added work per judged try: p50 {:.2} us p99 {:.2} us", p50 / 1e3, p99 / 1e3);
    assert!(arx.try_iter().next().is_none(), "dry: nothing registered, nothing sent");
}

/// the added work (MEASURED here, printed with --nocapture): the drain per listed try, an executed tx with nothing queued, the slot end with
/// 256 held windows
#[test]
fn dip91_rec_speed() {
    let _acct = ACCT_TESTS.lock().unwrap_or_else(|e| e.into_inner());
    let mut c = Ctx::new(&[&RE_ON[..], &WH[..]].concat());
    c.keys(r#"{"rec_release": "log"}"#);
    c.list();
    c.p.sh.wh.lock().unwrap().add(false, false, X, 1, false); c.p.sh.wh.lock().unwrap().add(false, false, X, 1, false);
    let mut z = c.token(90, 990, &[]);
    let t1 = c.token(1, 1000, &[]);
    let t0 = Instant::now();
    for _ in 0..200_000 { c.p.rec91_drain(); }
    let empty = t0.elapsed().as_nanos() as f64 / 200_000.0;
    let mut one = 0.0;
    // a listed try naming 30 accounts, one of them our token
    for i in 0..5_000u64 {
        let mut keys: Vec<Pk> = (0..30u8).map(|b| { let mut k = [b; 32]; k[0] = i as u8; k[1] = 0xF0; k }).collect(); keys[7] = t1.mint;
        c.rtx.send(RecTx { slot: 1000 + i / 500, idx: 1, t_rx: 0, kind: Kind::Early, payer: rt::head(&R1), keys }).unwrap();
        let t0 = Instant::now(); c.p.rec91_drain(); one += t0.elapsed().as_nanos() as f64;
    }
    // 60 windows held: one slot end
    for k in 100..160u8 { let mut t = c.token_by(k, 1020, X, &[]); let e = t.buy_tok(X, pct(6.0)); c.tx(1020, 9, vec![e], vec![]); }
    let held = c.r().held.len();
    c.p.bh90.rec.us_slot = Ring::default();
    c.clock(&mut z, 1021, 1026);
    let (p50, p99) = c.r().us_slot.pct();
    eprintln!("dip91 rec, the main loop: an executed tx with nothing queued {empty:.0} ns; one listed try of 30 accounts {:.0} ns; a slot end with {held} held window(s) p50 {p50:.1} us p99 {p99:.1} us", one / 5_000.0);
    assert!(empty < 5_000.0 && held >= 40);
}

/// END TO END on a real run (ignored: needs the tape and the prepared inputs; DIP91_E2E = the folder e2e_prep.py wrote): the run's tape (every
/// executed pump tx + every listed rival's try) through on_arrival / on_exec with every rule at LOG; at the journal's own (window, slot)
/// pairs the replay's window is judged as the sender would (same functions). Written out for e2e_cmp.py: the verdicts and the rec_held
/// records. DIP91_E2E_FRESH=1: with the fresh-holders skip live at 5% (the RA release's held windows)
#[test]
#[ignore]
fn dip91_rec_e2e_replay() {
    let Ok(dir) = std::env::var("DIP91_E2E") else { eprintln!("DIP91_E2E not set"); return };
    let fresh = std::env::var("DIP91_E2E_FRESH").is_ok();
    let _acct = ACCT_TESTS.lock().unwrap_or_else(|e| e.into_inner());
    let rd = |f: &str| std::fs::read_to_string(format!("{dir}/{f}")).unwrap();
    let meta: Vec<String> = rd("meta.txt").split_whitespace().map(String::from).collect();
    let (run, lo, hi) = (meta[0].clone(), meta[1].parse::<u64>().unwrap(), meta[2].parse::<u64>().unwrap());
    let mut list = List::default();
    for x in std::fs::read_to_string(&meta[3]).unwrap().lines() { let mut f = x.split_whitespace(); list.m.insert(f.next().unwrap().parse().unwrap(), f.next().unwrap().parse().unwrap()); }
    let pk = |s: &str| -> Pk { bs58::decode(s).into_vec().unwrap().try_into().unwrap() };
    // the journal: its windows by (mint, slot of the arming trade), the slots to judge, the whale ledger's count at every T2 trigger
    let mut jw: FxHashMap<(Pk, u64, u64), u64> = FxHashMap::default();
    let mut jm: FxHashMap<u64, (Pk, u64, u64, bool)> = FxHashMap::default();
    for l in rd("windows.txt").lines() { let f: Vec<&str> = l.split(' ').collect(); let (w, ra, m, s, i) = (f[0].parse().unwrap(), f[1] == "RA", pk(f[2]), f[3].parse().unwrap(), f[4].parse().unwrap()); jw.insert((m, s, i), w); jm.insert(w, (m, s, i, ra)); }
    let mut at: std::collections::BTreeMap<u64, Vec<u64>> = Default::default();
    for l in rd("slots.txt").lines() { let mut f = l.split(' '); let (w, s): (u64, u64) = (f.next().unwrap().parse().unwrap(), f.next().unwrap().parse().unwrap()); at.entry(s).or_default().push(w); }
    let mut led: FxHashMap<(u64, u64, Pk), (Pk, u32, i64)> = FxHashMap::default();
    for l in rd("triggers.txt").lines() { let f: Vec<&str> = l.split(' ').collect(); led.insert((f[0].parse().unwrap(), f[1].parse().unwrap(), pk(f[2])), (pk(f[3]), f[4].parse().unwrap(), f[5].parse().unwrap())); }
    // only what the live engine armed (or refused at the create slot / as fresh holders) may arm here: the replay has not its other filters
    let mut allow: rustc_hash::FxHashSet<(u64, u64)> = Default::default();
    for l in rd("allow.txt").lines() { let mut f = l.split(' '); allow.insert((f.next().unwrap().parse().unwrap(), f.next().unwrap().parse().unwrap())); }
    let mut due: std::collections::BTreeSet<u64> = Default::default();
    // the tape
    let mut txs: Vec<arbx::tape90::CTx> = Vec::new();
    let mut tr: Vec<arbx::tape91::Row> = Vec::new();
    let mut st = arbx::tape91::St { lo: u64::MAX, ..Default::default() };
    let files = arbx::tape90::files(arbx::tape90::TAPE, &run);
    let q = Mutex::new(files);
    let agg = Mutex::new((&mut txs, &mut tr, &mut st));
    std::thread::scope(|s| for _ in 0..4 { s.spawn(|| loop {
        let Some(f) = q.lock().unwrap().pop() else { break };
        let mut st1 = arbx::tape91::St { lo: u64::MAX, ..Default::default() };
        let r = arbx::tape91::scan(&f, &list, &mut st1);
        if st1.hi < lo || st1.lo > hi { continue; }
        let (t, _, _) = arbx::tape90::decode_file(&f).unwrap();
        let mut g = agg.lock().unwrap();
        g.0.extend(t.into_iter().filter(|t| t.slot >= lo && t.slot <= hi)); g.1.extend(r.into_iter().filter(|t| t.slot >= lo && t.slot <= hi));
        g.2.lines += st1.lines; g.2.files += 1;
    }); });
    txs.sort_by_key(|t| (t.slot, t.idx)); txs.dedup_by_key(|t| (t.slot, t.idx));
    tr.sort_by_key(|t| (t.slot, t.idx)); tr.dedup_by_key(|t| (t.slot, t.idx));
    eprintln!("dip91 e2e: {run} slots {lo}..{hi}: {} executed pump txs, {} tries of listed rivals, {} journal windows, {} slots to judge", txs.len(), tr.len(), jw.len(), at.values().map(|v| v.len()).sum::<usize>());
    let mut flags: Vec<&str> = [&RE_ON[..], &["--presend-live-rearm-gap-slots", "20", "--presend-live-rearm-quiet-stop", "6:2", "--presend-live-min-age-slots", "2"], &WH[..]].concat();
    if fresh { flags.extend(["--presend-live-ann", "on", "--presend-live-f3-log", "--presend-live-fresh-skip", "0:5", "--presend-live-fresh-skip-mode", "live"]); }
    let mut c = Ctx::new(&flags);
    c.keys(&format!("{{{ALL_LOG}}}"));
    c.p.hls.live = [false, false];
    let now_s = arbx::feeds::clock::now_ns() / 1_000_000_000;
    list.made = now_s; list.to_slot = hi;
    c.p.rec91_list_set(Ok(list));
    let (big, rx) = crossbeam_channel::unbounded(); c.rtx = big; c.p.bh90.rec.rx = Some(rx);
    let mut out = std::io::BufWriter::new(std::fs::File::create(format!("{dir}/out{}.jsonl", if fresh { "_fresh" } else { "" })).unwrap());
    use std::io::Write as _;
    let (mut k, mut slot, mut miss, mut done, mut kept) = (0usize, 0u64, 0u64, 0u64, 0u64);
    let mut us = Ring::default();
    let mut mints_creator: FxHashMap<Pk, Launch> = FxHashMap::default();
    // the replay's windows by their arming trade; why a journal window is not there
    let mut rw: FxHashMap<(Pk, u64, u64), u64> = FxHashMap::default();
    let mut ended: FxHashMap<u64, String> = FxHashMap::default();
    let mut skipped: FxHashMap<(Pk, u64, u64), String> = FxHashMap::default();
    let mut why_miss: std::collections::BTreeMap<String, u64> = Default::default();
    let mut late: Vec<(u64, u64)> = Vec::new();
    let t0 = Instant::now();
    for t in &txs {
        let new_slot = t.slot > slot;
        while k < tr.len() && (tr[k].slot, tr[k].idx) < (t.slot, t.idx) {
            let r = &tr[k]; k += 1;
            let _ = c.rtx.send(RecTx { slot: r.slot, idx: r.idx as u64, t_rx: arbx::feeds::clock::now_ns(), kind: r.kind, payer: r.payer, keys: r.mints.clone() });
            if k % 256 == 0 { c.p.rec91_drain(); }
        }
        for cr in &t.creates { mints_creator.insert(cr.mint, snipe_build::launch_from_target(cr.mint, cr.creator)); }
        for r in &t.rows { if let Some((wal, n, sum)) = led.get(&(t.slot, t.idx as u64, r.mint)) { let h = pswh::WhHist { n: *n, sum: *sum, pn: 0, ps: 0 }; let mut g = c.p.sh.wh.lock().unwrap(); g.all.insert(*wal, h); g.t2.insert(*wal, h); } }
        let x = arbx::feeds::ExecInfo { index: t.idx as u64, fee: t.fee as u64, ok: true, mayhem: t.mayhem,
            creates: t.creates.iter().map(|c| CreateEvent { mint: c.mint, bonding_curve: mints_creator[&c.mint].bonding_curve, user: c.user, creator: c.creator }).collect(),
            trades: t.rows.iter().map(|r| TradeEvent { mint: r.mint, sol: r.sol, tok: r.tok, buy: r.buy, user: r.user, vsol: r.vsol, vtok: r.vtok, fbps: 95, cbps: 30 }).collect() };
        let mut sig = [0u8; 64]; sig[..8].copy_from_slice(&t.slot.to_be_bytes()); sig[8..16].copy_from_slice(&(t.idx as u64).to_be_bytes()); sig[16] = 0x91;
        let a = arbx::feeds::Arrival { feed: 0, slot: t.slot, t_rx: arbx::feeds::clock::now_ns(), t_decoded: 0, executed: Some(true), tx: arbx::tx::Tx { sig, keys: vec![t.payer], ..Default::default() }, poh: None, raw: arbx::feeds::RawTx::None, exec: Some(Arc::new(x.clone())) };
        let here = allow.contains(&(t.slot, t.idx as u64));
        if here { due.insert(t.slot + 3); }
        let is_due = new_slot && due.first().is_some_and(|d| *d <= t.slot);
        if is_due { due.retain(|d| *d > t.slot); }
        DIP_NO_FIRE.store(!(here || is_due || (new_slot && !c.p.bh90.rec.held.is_empty())), Ordering::Relaxed);
        let t1 = Instant::now();
        c.p.on_arrival(&a, t.slot);
        c.p.on_exec(&a, &x, t.slot, |m: &Pk| mints_creator.get(m).cloned(), &|_| false, None);
        us.add(t1.elapsed().as_nanos() as f32 / 1e3);
        // (the replay runs faster than the wall clock: the 30 ms stops of a sold window are due at the next tx)
        let past = Instant::now() - Duration::from_secs(1);
        let ids: Vec<u64> = c.p.armed.values().copied().collect();
        for id in ids { if let Some(w) = c.p.wins.get_mut(&id) { if w.stop_at.is_some() { w.stop_at = Some(past); } } }
        // the journal's slots of this slot, on the state now (every tape line before this slot is in); a window armed later IN the slot (a T2
        // trigger's first try goes out in its own slot) is judged right after its arming trade
        let last_try = new_slot && !late.is_empty();
        if last_try { for (_, w) in late.drain(..) { at.entry(t.slot - 1).or_default().push(w); } }
        if here { for (s, w) in late.drain(..) { at.entry(s).or_default().push(w); } }
        if new_slot || here {
            slot = t.slot;
            while let Some((&s, _)) = at.first_key_value() {
                if s > slot { break; }
                let ws = at.remove(&s).unwrap();
                if s < slot { miss += ws.len() as u64; *why_miss.entry("no pump tx in the slot".into()).or_default() += ws.len() as u64; continue; }
                for w in ws {
                    let (m, s0, i0, ra) = jm[&w];
                    c.drain();
                    for r in &c.recs {
                        let k = |x: &serde_json::Value| Some((pk(x["mint"].as_str().or(r["mint"].as_str())?), x["slot"].as_u64()?, x["idx"].as_u64()?));
                        match r["ev"].as_str().unwrap_or("") {
                            "presend_live_arm" => { if let Some(k) = k(if r["trig"].is_object() { &r["trig"] } else { &r["dump"] }) { rw.insert(k, r["w"].as_u64().unwrap()); } }
                            "presend_live_disarm" => { ended.insert(r["w"].as_u64().unwrap(), r["why"].as_str().unwrap_or("?").into()); }
                            "presend_live_skip" => { if let Some(k) = k(if r["trig"].is_object() { &r["trig"] } else { &r["dump"] }) { skipped.insert(k, r["why"].as_str().unwrap_or("?").into()); } }
                            _ => {}
                        }
                    }
                    let id = rw.get(&(m, s0, i0)).copied().filter(|id| c.p.armed.get(&m) == Some(id));
                    if id.is_none() && rw.get(&(m, s0, i0)).is_none() && skipped.get(&(m, s0, i0)).is_none() && s0 == s { late.push((s, w)); continue; }
                    let Some(id) = id else {
                        miss += 1;
                        let k = match (rw.get(&(m, s0, i0)), skipped.get(&(m, s0, i0))) { (Some(x), _) => format!("window ended: {}", ended.get(x).cloned().unwrap_or("?".into())), (None, Some(y)) => format!("refused: {y}"), _ => "no such trigger in the replay".into() };
                        *why_miss.entry(k).or_default() += 1;
                        continue
                    };
                    let sw = c.p.sh.wins.lock().unwrap().iter().find(|x| x.id == id).cloned();
                    let Some(sw) = sw else { miss += 1; continue };
                    let now = arbx::fast::mono_ns();
                    let j = judge(&c.p.sh, &sw, s, now).expect("registered");
                    c.seq += 1;
                    let why = slot_gate(&c.p.sh.f47.rec, &j, &c.p.out, c.seq as u32, now);
                    assert!(why.is_none(), "log: nothing is withheld");
                    done += 1;
                    writeln!(out, "{}", serde_json::json!({"ev": "judged", "w": w, "slot": s, "ra": ra, "r1": j.v.r.r1, "r2": j.v.r.r2, "r5": j.v.r.r5, "vr": j.v.vr, "gate": j.v.gate, "nob": j.v.nob, "rel": j.v.rel, "wh_ok": j.w.wi.wh_ok, "open": j.v.open})).unwrap();
                }
            }
        }
        c.drain();
        for r in c.recs.drain(..) {
            if r["ev"] == "rec_held" { kept += 1; writeln!(out, "{r}").unwrap(); }
            let k = |x: &serde_json::Value| Some((pk(x["mint"].as_str().or(r["mint"].as_str())?), x["slot"].as_u64()?, x["idx"].as_u64()?));
            match r["ev"].as_str().unwrap_or("") {
                "presend_live_arm" => { if let Some(k) = k(if r["trig"].is_object() { &r["trig"] } else { &r["dump"] }) { rw.insert(k, r["w"].as_u64().unwrap()); } }
                "presend_live_disarm" => { ended.insert(r["w"].as_u64().unwrap(), r["why"].as_str().unwrap_or("?").into()); }
                "presend_live_skip" => { if let Some(k) = k(if r["trig"].is_object() { &r["trig"] } else { &r["dump"] }) { skipped.insert(k, r["why"].as_str().unwrap_or("?").into()); } }
                _ => {}
            }
        }
        c.lines.clear();
    }
    DIP_NO_FIRE.store(false, Ordering::Relaxed);
    let fin = c.p.finish(hi + 100, None);
    c.drain();
    for r in c.recs.drain(..) { if r["ev"] == "rec_held" { writeln!(out, "{r}").unwrap(); } }
    writeln!(out, "{}", serde_json::json!({"ev": "end", "rec": fin["dip91_rec"]})).unwrap();
    let (p50, p99) = us.pct();
    let (d50, d99) = c.p.bh90.rec.us.pct(); let (s50, s99) = c.p.bh90.rec.us_slot.pct();
    let (n50, n99) = c.p.sh.f47.rec.ns.lock().unwrap().pct();
    eprintln!("dip91 e2e: {:.0} s; slots judged {done}, not armed in the replay / no tx in the slot {miss}, rec_held records {kept}; on_arrival + on_exec p50 {p50:.1} p99 {p99:.1} us; this part: drain p50 {d50:.1} p99 {d99:.1} us, slot end with held windows p50 {s50:.1} p99 {s99:.1} us, a judged try p50 {:.2} p99 {:.2} us",
        t0.elapsed().as_secs_f64(), n50 / 1e3, n99 / 1e3);
    eprintln!("dip91 e2e: not judged because: {why_miss:?}");
    eprintln!("dip91 e2e run_end: {}", fin["dip91_rec"]);
}
