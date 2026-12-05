// ===================================================================================================================
// dip55 tests: MH1 LIVE (ps55_mh1.rs) and the sell-tip A/B. Declared in pslive.rs.
//   the interlock and the flags; the hot keys (bad values refused); off / log without the interlock = dip54 (records, lines, no
//   try, the filter state); the try's limit and size; the sender's rules (armed slots only, stop-on-shred, the caps, the order,
//   the rate reserve); the live window on the probe (arm from the rule's plan, the references, the cross, the ends); the fill, the
//   exits (take-profit on the agent's buy, the slot timer past the run's own, a sell that does not sell), the run's end list; MH1's
//   own accounting (nothing of it in the T2 counts, the one-position pause, the 24 h fee budget); every budget back to log by itself;
//   the comparison record against the paper.
// The instruction builders against LANDED transactions: src/mh1_ix.rs (lib tests).
// ===================================================================================================================
use super::*;
use super::ps55_mh1::*;
use arbx::dip::{CreateEvent, TradeEvent};
use arbx::mh1 as m1;

const USER: Pk = [0x5Au8; 32];
const S: u64 = 1_000_000_000;
fn args(extra: &[&str]) -> Vec<String> {
    let mut a: Vec<String> = ["snipe_engine", "--dip", "--live", "--presend-shadow", "--presend-live", "--presend-live-routes", "default=helius-ps", "--presend-live-max-fills", "100",
        "--presend-live-fee-budget-sol", "0.1", "--presend-live-size-sol", "0.35"].iter().map(|s| s.to_string()).collect();
    a.extend(extra.iter().map(|s| s.to_string()));
    a
}
fn cfg(extra: &[&str]) -> Result<Option<Cfg>> { Cfg::from_argv(&args(extra), &arbx::presend::Params { whale_pct: 6.0, exit_slots: 3, ..Default::default() }, true, S) }
const ON: [&str; 2] = ["--presend-live-mh1", "on"];
const LIVE: [&str; 4] = ["--presend-live-mh1", "on", "--presend-live-mh1-live-allow", "on"];
fn with(extra: &[&str]) -> Vec<&'static str> { let mut v: Vec<&'static str> = LIVE.to_vec(); for e in extra { v.push(Box::leak(e.to_string().into_boxed_str())); } v }
fn agent_user() -> Pk { m1::pk(m1::AGENT_USER).unwrap() }
fn agent_signer() -> Pk { m1::pk(m1::AGENT_SIGNER).unwrap() }
fn mint(k: u8) -> Pk { let mut m = [k; 32]; m[31] = 0x55; m }
/// the pool the tests' tokens sit at: 2 SOL virtual, 1e15 tokens
const V0: u64 = 2 * S;
const K0: u64 = 1_000_000_000_000_000;
/// after an agent sell that halves the price (and a bit): 1.35 SOL / 1.25e15 (price x 0.54)
const V1: u64 = 1_350_000_000;
const K1: u64 = 1_250_000_000_000_000;

struct Ctx { p: PsLive, atx: crossbeam_channel::Sender<Att>, orx: crossbeam_channel::Receiver<Out>, recs: Vec<serde_json::Value>, lines: Vec<String>, cmds: Vec<Cmd>, n: u64 }
impl Ctx {
    fn new(extra: &[&str]) -> Ctx { let (p, atx, orx) = PsLive::for_test(cfg(extra).unwrap().unwrap(), USER); let mut c = Ctx { p, atx, orx, recs: Vec::new(), lines: Vec::new(), cmds: Vec::new(), n: 0 }; c.pump(); c }
    fn pump(&mut self) { for o in self.orx.try_iter() { match o { Out::Rec(v) => self.recs.push(v), Out::Line(l) => self.lines.push(l) } } self.cmds.extend(self.p.take_cmds()); }
    fn ev(&self, k: &str) -> Vec<serde_json::Value> { self.recs.iter().filter(|r| r["ev"] == k).cloned().collect() }
    fn sig(&mut self) -> [u8; 64] { self.n += 1; let mut s = [0u8; 64]; s[..8].copy_from_slice(&self.n.to_be_bytes()); s[8] = 0x55; s }
    fn arr(&mut self, slot: u64, idx: u64, payer: Pk, executed: Option<bool>, x: Option<&arbx::feeds::ExecInfo>, sig: [u8; 64], ixs: Vec<arbx::tx::Ix>, keys: Vec<Pk>) -> arbx::feeds::Arrival {
        let mut k = vec![payer]; k.extend(keys);
        arbx::feeds::Arrival { feed: if executed == Some(true) { 0 } else { 7 }, slot, t_rx: 1_700_000_000_000_000_000 + slot * 400_000_000 + idx * 1_000_000, t_decoded: 0, executed,
            tx: arbx::tx::Tx { sig, keys: k, ixs, ..Default::default() }, poh: None, raw: arbx::feeds::RawTx::None, exec: x.map(|x| Arc::new(x.clone())) }
    }
    /// one executed tx
    fn tx_sig(&mut self, slot: u64, idx: u64, payer: Pk, trades: Vec<TradeEvent>, sig: [u8; 64]) {
        let x = arbx::feeds::ExecInfo { index: idx, fee: 5_000, ok: true, trades, creates: Vec::<CreateEvent>::new(), mayhem: false };
        let a = self.arr(slot, idx, payer, Some(true), Some(&x), sig, Vec::new(), Vec::new());
        self.p.on_arrival(&a, slot);
        self.p.on_exec(&a, &x, slot, |_: &Pk| None, &|_| false, None);
        self.pump();
    }
    fn tx(&mut self, slot: u64, idx: u64, payer: Pk, trades: Vec<TradeEvent>) { let s = self.sig(); self.tx_sig(slot, idx, payer, trades, s) }
    /// an agent trade that leaves the pool at (v, k)
    fn agent(&mut self, m: Pk, slot: u64, idx: u64, buy: bool, v: u64, k: u64) { self.tx(slot, idx, agent_signer(), vec![ev(m, agent_user(), buy, 10_000_000, 5_000_000_000_000, v, k)]) }
    /// the feed's clock at `slot` (another token's trade)
    fn clock(&mut self, slot: u64) { self.tx(slot, 900, [0x2F; 32], vec![ev([0x7F; 32], [0x2F; 32], true, 1_000_000, 30_000_000_000, 31 * S, K0)]) }
    /// token `k` with 9 agent trades from slot 1000 on (every 7 slots, the pool at V0 / K0): the next agent trade (the 10th, >= 60 slots in) opens a window
    fn warm(&mut self, k: u8) -> Pk { let m = mint(k); for i in 0..9u64 { self.agent(m, 1000 + 7 * i, 3, i % 2 == 0, V0, K0); } m }
    /// the same from slot `s0` on (a second token later in a run)
    fn warm2(&mut self, k: u8, s0: u64) -> Pk { let m = mint(k); for i in 0..9u64 { self.agent(m, s0 + 7 * i, 3, i % 2 == 0, V0, K0); } m }
    fn live(&mut self) { self.key(br#"{"mh1": "live"}"#); assert!(self.l().live, "live"); }
    fn key(&mut self, b: &[u8]) { let (cap, g) = (self.l().cfg.cap, self.l().cfg.gcap); self.p.mh1_ctl55(ctl_parse(b, cap, g), "test", false); self.pump(); }
    fn l(&mut self) -> &mut Live { self.p.mh1.as_mut().expect("mh1 on").lv.as_mut().expect("the interlock") }
    fn swin(&self, id: u64) -> Option<SWin> { self.p.sh.wins.lock().unwrap().iter().find(|s| s.id == id).cloned() }
    /// the window armed on `m` now
    fn wid(&self, m: &Pk) -> u64 { *self.p.armed.get(m).unwrap_or_else(|| panic!("no window armed: {}", self.p.mh1_live_status())) }
    /// a try of window `id` registered as the sender does (signed in slot `slot` for that slot)
    fn att(&mut self, id: u64, m: Pk, slot: u64, n: u32) -> [u8; 64] {
        let mut sg = self.sig(); sg[9] = 0xA7;
        self.atx.send(Att { sp: None, w: id, n, mint: m, sig: sg, tag: pl::PS_TAG | 0x55, path: "helius-ps".into(), client: "JitoLabs".into(), slot, deadline: slot, lim: 0.7 * V0 as f64 / K0 as f64, min_out: 1,
            p_sign: V0 as f64 / K0 as f64, sign_pos: (slot, 0, 0), t_send: 1_700_000_000_000_000_000 + slot * 400_000_000, roles: pl::Roles { guard: Some(2), ata: Some(3), buy: Some(5), tip: None }, tip: 0, wst: "written",
            ob6: 0.0, grd: Grd::default(), fa: None, bd: None, x46: psprobe46::X46 { spend: 57_000_000, ..Default::default() }, rf: None, rg: None, rv7: None }).unwrap();
        self.p.drain_atts();
        self.pump();
        sg
    }
    /// one of our tries failed on chain at instruction `ix` with custom error `code`
    fn failed(&mut self, slot: u64, idx: u64, sig: [u8; 64], ix: u8, code: u32, fee: u64) {
        arbx::feeds::own_fail_watch(USER);
        let c = code.to_le_bytes();
        arbx::feeds::own_fail_note(&sig, Some(&USER[..]), slot, idx, fee, &[8, 0, 0, 0, ix, 25, 0, 0, 0, c[0], c[1], c[2], c[3]]);
        let a = self.arr(slot, idx, USER, Some(false), None, sig, Vec::new(), Vec::new());
        self.p.on_arrival(&a, slot);
        self.pump();
    }
    /// the whole way to an open MH1 position on token `k`: warm, live, the 10th agent trade at 1063 (window 1065..1066), the agent's
    /// crossing sell at 1065 idx 10, our try signed for 1065 filling at idx `at`. -> (mint, window, tokens bought)
    fn open(&mut self, k: u8, at: u64) -> (Pk, u64, u64) {
        let m = self.warm(k);
        if !self.l().live { self.live(); }
        self.agent(m, 1063, 3, true, V0, K0);
        let id = self.wid(&m);
        self.clock(1065);
        let sg = self.att(id, m, 1065, 1);
        self.agent(m, 1065, 10, false, V1, K1);
        let x = 57_000_000f64 / 1.0125;
        let tok = (K1 as f64 * x / (V1 as f64 + x)) as u64;
        self.tx_sig(1065, at, USER, vec![ev(m, USER, true, x as u64, tok, V1 + x as u64, K1 - tok)], sg);
        (m, id, tok)
    }
}
fn ev(mint: Pk, user: Pk, buy: bool, sol: u64, tok: u64, vsol: u64, vtok: u64) -> TradeEvent { TradeEvent { mint, sol, tok, buy, user, vsol, vtok, fbps: 95, cbps: 30 } }
fn sold(c: Option<u64>, sigs: &[&str]) -> SellOut { SellOut { sold_at: c, sigs: sigs.iter().map(|s| (s.to_string(), true, 0)).collect(), last: None, attempts: sigs.len() as u32, last_qty: (0, true), first_send_us: None } }

/// THE INTERLOCK AND THE FLAGS: off by default; the live flags need the interlock, the interlock needs MH1 on; ranges; known to the
/// start-up flag check
#[test]
fn dip55_flags_and_interlock() {
    assert_eq!(cfg(&[]).unwrap().unwrap().mh1x, LiveCfg::off());
    assert_eq!(cfg(&ON).unwrap().unwrap().mh1x, LiveCfg::off());
    assert!(cfg(&ON).unwrap().unwrap().json().get("mh1_live").is_none(), "no interlock: the start record is dip54's");
    let c = cfg(&LIVE).unwrap().unwrap().mh1x;
    // the defaults = the first controlled run: 0.057 SOL, 3 tries per slot, 100 fills, 0.3 SOL failed-try fees, 0.5 SOL loss, no time limit
    assert_eq!((c.allow, c.v), (true, Vals { size: 57_000_000, k: 3, max_windows: 2, max_positions: 1, tps: 8, max_fills: 100, fee_budget: 300_000_000, loss_cap: 500_000_000, minutes: 0 }));
    assert_eq!((c.cu_limit, c.cu_price, c.tip, c.lanes.clone(), c.sell_cu_price, c.alt, c.params()), (None, None, None, None, None, false, m1::Params::V1), "the fees default to the run's recipe");
    let c = cfg(&with(&["--presend-live-mh1-size-sol", "0.1", "--presend-live-mh1-k", "5", "--presend-live-mh1-max-windows", "4", "--presend-live-mh1-max-positions", "2", "--presend-live-mh1-max-per-sec", "12",
        "--presend-live-mh1-max-fills", "20", "--presend-live-mh1-fee-budget-sol", "0.05", "--presend-live-mh1-loss-cap-sol", "0.1", "--presend-live-mh1-minutes", "30", "--presend-live-mh1-cu-limit", "130000",
        "--presend-live-mh1-cu-price-micro", "5000", "--presend-live-mh1-tip-lamports", "10000", "--presend-live-mh1-lanes", "helius-ps,astralane-ps", "--presend-live-mh1-params", "alt",
        "--presend-live-mh1-sell-cu-price-micro", "400000"])).unwrap().unwrap().mh1x;
    assert_eq!(c.sell_cu_price, Some(400_000));
    // the start's check against the run's routes: an unknown lane, a tip under a lane's minimum (only the lanes MH1 may use count)
    let lanes = vec![("helius-ps".to_string(), Some(5_000u64)), ("astralane-ps".to_string(), Some(10_000)), ("bolt-ps".to_string(), Some(1_000_000)), ("staked".to_string(), None)];
    assert!(c.check_routes(&lanes).is_ok());
    assert!(LiveCfg { lanes: Some(vec!["nozomi-ps".into()]), ..c.clone() }.check_routes(&lanes).unwrap_err().to_string().contains("not a lane"));
    assert!(LiveCfg { lanes: None, ..c.clone() }.check_routes(&lanes).unwrap_err().to_string().contains("below lane bolt-ps's minimum tip"));
    assert!(LiveCfg { lanes: None, tip: None, ..c.clone() }.check_routes(&lanes).is_ok() && LiveCfg::off().check_routes(&[]).is_ok());
    assert_eq!(c.v, Vals { size: 100_000_000, k: 5, max_windows: 4, max_positions: 2, tps: 12, max_fills: 20, fee_budget: 50_000_000, loss_cap: 100_000_000, minutes: 30 });
    assert_eq!((c.cu_limit, c.cu_price, c.tip, c.lanes.clone().unwrap().len(), c.params().tp, c.params().timer), (Some(130_000), Some(5_000), Some(10_000), 2, 1.5, 40));
    for bad in [vec!["--presend-live-mh1-live-allow", "on"], vec!["--presend-live-mh1", "on", "--presend-live-mh1-live-allow", "yes"], vec!["--presend-live-mh1", "on", "--presend-live-mh1-size-sol", "0.05"],
        vec!["--presend-live-mh1", "on", "--presend-live-mh1-live-allow", "off", "--presend-live-mh1-k", "3"]] { assert!(cfg(&bad).is_err(), "{bad:?}"); }
    for (f, x) in [("--presend-live-mh1-size-sol", "0.001"), ("--presend-live-mh1-size-sol", "1.5"), ("--presend-live-mh1-size-sol", "x"), ("--presend-live-mh1-k", "0"), ("--presend-live-mh1-k", "11"),
        ("--presend-live-mh1-max-windows", "0"), ("--presend-live-mh1-max-positions", "17"), ("--presend-live-mh1-max-per-sec", "21"), ("--presend-live-mh1-max-fills", "0"), ("--presend-live-mh1-fee-budget-sol", "0"),
        ("--presend-live-mh1-loss-cap-sol", "6"), ("--presend-live-mh1-minutes", "-1"), ("--presend-live-mh1-cu-limit", "50000"), ("--presend-live-mh1-cu-price-micro", "9000000"), ("--presend-live-mh1-tip-lamports", "10"),
        ("--presend-live-mh1-sell-cu-price-micro", "99000000"),
        ("--presend-live-mh1-lanes", ","), ("--presend-live-mh1-params", "v2")] { assert!(cfg(&with(&[f, x])).is_err(), "{f} {x}"); }
    let known = src_flags("\"");
    for f in D55FLAGS { assert!(known.contains(f), "{f} unknown to check_flags"); }
    assert!(check_flags(&args(&with(&["--presend-live-mh1-size-sol", "0.057", "--presend-live-mh1-params", "alt"]))).is_ok());
}

/// THE HOT KEYS: parsed per key; a bad value is refused and named, the others are taken; absent = the start value
#[test]
fn dip55_hot_key_parse() {
    let c = ctl_parse(br#"{"mh1": "live", "mh1_size": 0.1, "mh1_k": 5, "mh1_max_windows": 3, "mh1_max_positions": 2, "mh1_tps": 15, "mh1_max_fills": 300, "mh1_fee_budget": 0.6, "mh1_loss_cap": 1, "mh1_minutes": 45, "predl7": "live"}"#, S, 20).unwrap();
    assert_eq!((c.mode, c.errs.len()), (Kv::Val(M3::Live), 0));
    assert_eq!(c.kv, [Kv::Val(100_000_000), Kv::Val(5), Kv::Val(3), Kv::Val(2), Kv::Val(15), Kv::Val(300), Kv::Val(600_000_000), Kv::Val(1_000_000_000), Kv::Val(45)]);
    let c = ctl_parse(b"{}", S, 20).unwrap();
    assert_eq!((c.mode, c.kv, c.errs.len()), (Kv::Absent, [Kv::Absent; 9], 0));
    // every bad value: its key Bad + named; nothing else touched
    for (bad, key) in [(r#"{"mh1": "on"}"#, "mh1"), (r#"{"mh1": 1}"#, "mh1"), (r#"{"mh1_size": 0.001}"#, "mh1_size"), (r#"{"mh1_size": 2}"#, "mh1_size"), (r#"{"mh1_size": "0.057"}"#, "mh1_size"),
        (r#"{"mh1_k": 0}"#, "mh1_k"), (r#"{"mh1_k": 11}"#, "mh1_k"), (r#"{"mh1_k": 2.5}"#, "mh1_k"), (r#"{"mh1_max_windows": 0}"#, "mh1_max_windows"), (r#"{"mh1_max_positions": 99}"#, "mh1_max_positions"),
        (r#"{"mh1_tps": 21}"#, "mh1_tps"), (r#"{"mh1_tps": 0}"#, "mh1_tps"), (r#"{"mh1_max_fills": 0}"#, "mh1_max_fills"), (r#"{"mh1_max_fills": -5}"#, "mh1_max_fills"), (r#"{"mh1_fee_budget": 0}"#, "mh1_fee_budget"),
        (r#"{"mh1_fee_budget": 9}"#, "mh1_fee_budget"), (r#"{"mh1_loss_cap": "big"}"#, "mh1_loss_cap"), (r#"{"mh1_minutes": 99999}"#, "mh1_minutes")] {
        let c = ctl_parse(bad.as_bytes(), S, 20).unwrap();
        assert_eq!((c.errs.len(), c.errs[0].0), (1, key), "{bad}");
        assert!(c.mode == Kv::Bad || c.kv.contains(&Kv::Bad), "{bad}");
    }
    // the size is held to --max-sol; a key beside a bad one is still taken
    assert_eq!(ctl_parse(br#"{"mh1_size": 0.3}"#, 200_000_000, 20).unwrap().kv[0], Kv::Bad);
    let c = ctl_parse(br#"{"mh1_k": 99, "mh1_tps": 5}"#, S, 20).unwrap();
    assert_eq!((c.kv[1], c.kv[4]), (Kv::Bad, Kv::Val(5)));
    assert!(ctl_parse(b"[1]", S, 20).is_err() && ctl_parse(b"{", S, 20).is_err());
}

/// THE MODE on the probe. Without the interlock: dip54 (live refused by ps53's reader, no dip55 record, no filter-state key). With
/// it: the run starts at LOG even when the file says live (held), log -> live goes live, a bad value keeps everything, leaving
/// live ends the armed windows, every change is a record and a line
#[test]
fn dip55_mode_and_interlock_on_the_probe() {
    // no interlock: exactly dip53's refusal
    let mut c = Ctx::new(&ON);
    assert!(c.p.mh1.as_ref().unwrap().lv.is_none() && !c.p.mh1_lv());
    c.p.mh1_ctl_apply(ps53_mh1::ctl_parse(br#"{"mh1": "live"}"#), "test"); c.pump();
    let m = c.ev("presend_live_ledger_mode");
    assert_eq!((m.len(), m[0]["ok"].as_bool(), m[0]["dip53"].as_bool(), c.p.mh1.as_ref().unwrap().mode), (1, Some(false), Some(true), ps53_mh1::Mode::Log));
    assert!(m[0]["err"].as_str().unwrap().contains("log-only"));
    assert!(c.ev("presend_live_mh1_live_start").is_empty() && !c.p.fs_map().contains_key("mh1_live") && c.p.fs_map()["mh1"] == "log");
    assert!(!c.lines.iter().any(|l| l.contains("DIP55")));
    // the interlock: starts at log; the start record and line
    let mut c = Ctx::new(&LIVE);
    assert_eq!((c.l().live, c.l().latch, c.p.fs_map()["mh1"].as_str().map(String::from)), (false, None, Some("log".into())));
    assert_eq!(c.p.fs_map()["mh1_live"]["mh1_size"], 0.057);
    let st = c.ev("presend_live_mh1_live_start");
    assert_eq!((st.len(), st[0]["mode"].as_str(), st[0]["cfg"]["allow"].as_bool(), st[0]["fail_fee"].as_u64()), (1, Some("log"), Some(true), Some(5_120)));
    assert!(c.lines.iter().any(|l| l.starts_with("DIP55 MH1 LIVE is ALLOWED") && l.contains("STARTS AT LOG")));
    // "live" in the file at the START is held at log (first = true)
    c.p.mh1_ctl55(ctl_parse(br#"{"mh1": "live"}"#, S, 20), "test", true); c.pump();
    assert_eq!((c.l().live, c.l().latch), (false, Some("start")));
    let m = c.ev("presend_live_ledger_mode");
    assert_eq!((m.len(), m[0]["ok"].as_bool(), m[0]["kept"].as_str()), (1, Some(false), Some("log")));
    assert!(m[0]["err"].as_str().unwrap().contains("held (start)"));
    // still "live" in the file: still held; written "log", then "live": live
    c.key(br#"{"mh1": "live"}"#);
    assert!(!c.l().live);
    c.key(br#"{"mh1": "log"}"#);
    assert_eq!((c.l().live, c.l().latch), (false, None));
    c.key(br#"{"mh1": "live"}"#);
    assert!(c.l().live && c.l().sh.live.load(Ordering::SeqCst));
    assert_eq!(c.p.fs_map()["mh1"], "live");
    let m = c.ev("presend_live_ledger_mode");
    assert_eq!((m.last().unwrap()["ok"].as_bool(), m.last().unwrap()["dip55"]["mh1"].as_str(), m.last().unwrap()["was"]["dip55"]["mh1"].as_str()), (Some(true), Some("live"), Some("log")));
    assert!(c.lines.iter().any(|l| l.contains("mh1 log -> live") && l.contains("real MH1 tries are sent now")));
    // a bad mode keeps live; bad values keep the old values and are named; good values are taken with a record each
    let n0 = c.ev("presend_live_ledger_mode").len();
    c.key(br#"{"mh1": "LIVE!", "mh1_size": 5, "mh1_k": 4, "mh1_tps": 6, "mh1_max_positions": 2}"#);
    assert!(c.l().live, "a bad mode value: the mode stays");
    assert_eq!((c.l().v.size, c.l().v.k, c.l().v.tps, c.l().v.max_positions, c.l().sh.max_pos.load(Ordering::Relaxed)), (57_000_000, 4, 6, 2, 2));
    let m = c.ev("presend_live_ledger_mode");
    assert_eq!(m.len() - n0, 5, "2 refusals + 3 changes: {:?}", &m[n0..]);
    assert_eq!(m[n0..].iter().filter(|r| r["ok"] == false).map(|r| r["key"].as_str().unwrap().to_string()).collect::<Vec<_>>(), vec!["mh1", "mh1_size"]);
    assert!(m[n0..].iter().any(|r| r["dip55"]["mh1_k"] == 4 && r["was"]["dip55"]["mh1_k"] == 3));
    assert_eq!(c.p.fs_map()["mh1_live"]["mh1_k"], 4);
    // a key that goes away is back at its start value
    c.key(br#"{"mh1": "live", "mh1_tps": 6}"#);
    assert_eq!((c.l().v.k, c.l().v.tps, c.l().v.max_positions), (3, 6, 1));
    // off: nothing is fed any more; back to log
    c.key(br#"{"mh1": "off"}"#);
    assert_eq!((c.l().live, c.p.mh1.as_ref().unwrap().mode, c.p.fs_map()["mh1"].as_str().map(String::from)), (false, ps53_mh1::Mode::Off, Some("off".into())));
    c.key(b"{}");
    assert_eq!((c.l().live, c.p.mh1.as_ref().unwrap().mode), (false, ps53_mh1::Mode::Log));
}

/// OFF / LOG = dip54: the same feed through a run without the interlock and through one with it left at log gives the same records
/// (but the dip55 start record) and no try, no arm, no window; MH1's keys are in the filter state only with the interlock
#[test]
fn dip55_off_is_dip54() {
    fn run(extra: &[&str]) -> Ctx {
        let mut c = Ctx::new(extra);
        let m = c.warm(1);
        c.agent(m, 1063, 3, true, V0, K0);
        c.clock(1065);
        c.agent(m, 1065, 10, false, V1, K1);
        c.tx(1065, 14, [0x33; 32], vec![ev(m, [0x33; 32], true, 50_000_000, 40_000_000_000_000, V1 + 50_000_000, K1 - 40_000_000_000_000)]);
        c.agent(m, 1070, 2, true, V0, K0);
        for s in [1071, 1090, 1095] { c.clock(s); }
        let _ = c.p.finish(1100, None); c.pump();
        c
    }
    let norm = |c: &Ctx| -> Vec<String> { c.recs.iter().filter(|r| r["ev"] != "presend_live_mh1_live_start").map(|r| { let mut r = r.clone(); for k in ["t", "fv", "fh", "t_exec"] { if let Some(o) = r.as_object_mut() { o.remove(k); } }
        if let Some(o) = r.as_object_mut() { o.remove("budget"); o.remove("seen"); o.remove("ag_seen"); } r.to_string() }).collect() };
    let (a, b, off) = (run(&ON), run(&LIVE), run(&[]));
    assert!(a.ev("presend_live_mh1").len() == 1 && a.ev("presend_live_mh1")[0]["end"] == "cross", "the paper window crossed: {:?}", a.ev("presend_live_mh1"));
    for c in [&a, &b] {
        assert!(c.ev("presend_attempt").is_empty() && c.ev("presend_live_mh1_arm").is_empty() && c.ev("presend_live_disarm").is_empty() && c.ev("presend_live_mh1_cmp").is_empty());
        assert!(c.p.sh.wins.lock().unwrap().is_empty() && c.p.armed.is_empty() && c.p.wins.is_empty() && c.cmds.is_empty());
    }
    // the interlock given, the mode never live: the same records but the start record and the run_end's own "live" object
    let (na, nb) = (norm(&a), norm(&b));
    assert_eq!(na.len(), nb.len());
    for (x, y) in na.iter().zip(&nb) { if x.contains("\"mh1_live\"") || y.contains("\"mh1_live\"") { continue; } assert_eq!(x, y); }
    assert_eq!(b.ev("presend_live_mh1_live_start").len(), 1);
    assert!(a.ev("presend_live_mh1_live_start").is_empty() && off.ev("presend_live_mh1_live_start").is_empty());
    // the filter state: no MH1 key without MH1; "mh1" alone without the interlock (dip54's state); the live values only with it
    let (fo, fa, fb) = (off.p.fs_map(), a.p.fs_map(), b.p.fs_map());
    assert!(!fo.contains_key("mh1") && !fo.contains_key("mh1_live"));
    assert!(fa["mh1"] == "log" && !fa.contains_key("mh1_live") && fb.contains_key("mh1_live"));
    let mut fb2 = fb.clone(); fb2.remove("mh1_live");
    assert_eq!(fa, fb2, "apart from the live values the state is the same");
    assert!(off.p.mh1.is_none() && off.ev("presend_live_mh1").is_empty());
    // the lines: nothing of dip55 without the interlock
    assert!(!a.lines.iter().any(|l| l.contains("DIP55") || l.contains("dip55")) && !off.lines.iter().any(|l| l.contains("DIP55") || l.contains("dip55") || l.contains("MH1")));
}

/// THE TRY'S LIMIT AND SIZE (the sender's decision, pure): only in an armed slot, on that slot's start reserves; min tokens out for
/// 0.70 x that price; the size capped at 0.6 x the limit pool with the 0.01 floor; the band; the caps
#[test]
fn dip55_limit_and_size_maths() {
    let c = LiveCfg { allow: true, ..LiveCfg::off() };
    let sh = Arc::new(Mh1Sh::new(&c));
    sh.live.store(true, Ordering::SeqCst);
    let p = m1::Params::V1;
    let mut m = Mh1W { lo: 1065, hi: 1066, refs: [(V0, K0), (3 * S, K0), (0, 0), (0, 0)], stop_slot: 0, size: 57_000_000, limit: p.limit, v_lo: p.v_lo as u64, v_hi: p.v_hi as u64, sh: sh.clone() };
    let fr = 0.0125;
    // before / after the armed slots: nothing
    assert_eq!((att_plan(&m, 1064, fr, 0), att_plan(&m, 1067, fr, 0)), (Err("window_over"), Err("window_over")));
    // slot 1065: its own reference; the limit = 0.7 x its price; min-out = pl::limit_min_out there
    let (spend, min_out, lim, vl) = att_plan(&m, 1065, fr, 0).unwrap();
    assert_eq!(spend, 57_000_000);
    assert_eq!((min_out, vl), pl::limit_min_out(V0, K0, 57_000_000, fr, 0.3).map(|x| (x.0, x.2)).unwrap());
    assert!((lim / (V0 as f64 / K0 as f64) - 0.7).abs() < 1e-9, "{lim}");
    // slot 1066: the pool as it stood at ITS start (3 SOL): a higher limit, fewer tokens asked
    let (_, min2, lim2, _) = att_plan(&m, 1066, fr, 0).unwrap();
    assert!((lim2 / (3e9 / K0 as f64) - 0.7).abs() < 1e-9 && min2 < min_out);
    // a buy at the reference price does not fill; one at 0.69 x does; one at 0.71 x does not (the pool on its constant product)
    let out_at = |x: f64| { let v = V0 as f64 * x.sqrt(); let k = V0 as f64 * K0 as f64 / v; pl::buy_out(v as u64, k as u64, 57_000_000, fr) };
    assert!(out_at(1.0) < min_out && out_at(0.71) < min_out && out_at(0.69) >= min_out);
    // BEHIND AN AGENT SELL the pool is shallower than the constant product says (the agent's rule moves the offset): the try fills only a
    // little UNDER 0.70 (the safe side). b = 7400 leaves the price at 0.692 x: at a 2 SOL pool that fills; b = 7500 (0.70x-0.71x) does not
    let pre = m1::Res { v: V0 as f64, k: K0 as f64, r: 1e9 };
    for (b, fills) in [(7300u16, true), (7400, true), (7600, false)] {
        let (post, _, _, mv) = m1::predict(&pre, false, b).unwrap();
        let got = pl::buy_out(post.v as u64, post.k as u64, 57_000_000, fr);
        assert_eq!(got >= min_out, fills, "b {b}: price x{:.4}, out {got} vs min {min_out}", 1.0 + mv);
    }
    // THE SIZE: the smallest pool of the band (0.15 SOL) still takes 0.057 (0.6 x 0.1255 = 0.0753); a big size is capped at 0.6 x the limit pool
    m.refs[0] = (150_000_000, K0);
    assert_eq!(att_plan(&m, 1065, fr, 0).unwrap().0, 57_000_000);
    m.size = 500_000_000; m.refs[0] = (S / 2, K0);
    let cap = (0.6 * 0.5e9 * 0.7f64.sqrt()) as u64;
    let (spend, min_c, _, _) = att_plan(&m, 1065, fr, 0).unwrap();
    assert_eq!(spend, cap);
    assert_eq!(min_c, pl::limit_min_out(S / 2, K0, cap, fr, 0.3).unwrap().0, "the min-out is the capped size's");
    assert_eq!(arbx::mh1_ix::size_capped(57_000_000, 0.01e9, 0.7, CAP_FRAC, FLOOR), FLOOR, "the floor");
    // the band at the slot start (0.15 .. 7 SOL): outside it the rule does not arm the slot
    m.size = 57_000_000;
    for (v, ok) in [(149_000_000u64, false), (150_000_000, true), (7 * S, true), (7 * S + 1, false)] { m.refs[0] = (v, K0); assert_eq!(att_plan(&m, 1065, fr, 0).is_ok(), ok, "{v}"); }
    m.refs[0] = (V0, 0);
    assert_eq!(att_plan(&m, 1065, fr, 0), Err("mh1_band"));
    m.refs[0] = (V0, K0);
    // stop-on-shred, the position cap, the mode, the tries-per-second cap (each before any rate token)
    m.stop_slot = 1065;
    assert_eq!((att_plan(&m, 1065, fr, 0), att_plan(&m, 1066, fr, 0).is_ok()), (Err("mh1_shred_stop"), true));
    m.stop_slot = 0;
    sh.open_pos.store(1, Ordering::Relaxed);
    assert_eq!(att_plan(&m, 1065, fr, 0), Err("mh1_cap_positions"));
    sh.max_pos.store(2, Ordering::Relaxed);
    assert!(att_plan(&m, 1065, fr, 0).is_ok());
    sh.open_pos.store(0, Ordering::Relaxed);
    sh.live.store(false, Ordering::SeqCst);
    assert_eq!(att_plan(&m, 1065, fr, 0), Err("mh1_not_live"));
    sh.live.store(true, Ordering::SeqCst);
    // 8 tries / s, a burst of 2: the third try at the same instant is over the cap; 125 ms later one more
    let now = 1_000_000_000u64;
    for i in 0..3 { let r = att_plan(&m, 1065, fr, now); if i < 2 { assert!(r.is_ok()); sh.tps.lock().unwrap().try_take(now); } else { assert_eq!(r, Err("mh1_cap_tps")); } }
    assert!(att_plan(&m, 1065, fr, now + 126_000_000).is_ok());
    // MH1's own fee values over the run's recipe (the lane's tip account always)
    assert_eq!(sh.fee(120_000, 1_000, None, Some(([7; 32], 100_000))), (120_000, 1_000, Some(([7; 32], 100_000))), "nothing set: the run's recipe");
    assert_eq!(sh.fee(120_000, 1_000, Some(200_000), Some(([7; 32], 100_000))).2, Some(([7; 32], 200_000)), "the run's --presend-live-tip-lamports");
    let c2 = LiveCfg { allow: true, cu_limit: Some(130_000), cu_price: Some(5_000), tip: Some(10_000), lanes: Some(vec!["astralane-ps".into()]), ..LiveCfg::off() };
    let sh2 = Mh1Sh::new(&c2);
    assert_eq!(sh2.fee(120_000, 1_000, Some(200_000), Some(([7; 32], 100_000))), (130_000, 5_000, Some(([7; 32], 10_000))));
    assert_eq!(sh2.fee(120_000, 1_000, None, None).2, None, "a tipless lane stays tipless");
    assert!(sh2.lane_ok("astralane-ps") && !sh2.lane_ok("helius-ps") && sh.lane_ok("helius-ps"));
}

/// PRIORITY AND CAPS in the sender (pure parts): MH1's due tries go last (fewest tries first, then the deeper pool), every other
/// kind's order untouched; an MH1 try needs room above half of the lane's and the global burst; it never takes a lane it may not use
#[test]
fn dip55_priority_and_rate_reserve() {
    // (id, mh1 key): T2 windows keep their order and come first
    let mut due: Vec<(u32, Option<(u32, u64)>)> = vec![(1, Some((3, 2 * S))), (2, None), (3, Some((1, S))), (4, None), (5, Some((1, 5 * S))), (6, None)];
    order_due(&mut due, |w| w.1);
    assert_eq!(due.iter().map(|w| w.0).collect::<Vec<_>>(), vec![2, 4, 6, 5, 3, 1]);
    let mut t2: Vec<(u32, Option<(u32, u64)>)> = vec![(9, None), (3, None), (7, None)];
    order_due(&mut t2, |w| w.1);
    assert_eq!(t2.iter().map(|w| w.0).collect::<Vec<_>>(), vec![9, 3, 7], "no MH1 window due: nothing moves");
    // the reserve: half the burst stays for the others
    assert_eq!((reserve(1), reserve(2), reserve(5), reserve(20)), (0, 1, 2, 10));
    let now = 1_000_000_000u64;
    let mut global = send::TokenBucket::new(80.0, 20);
    let mut lane = send::TokenBucket::new(40.0, 10);
    assert_eq!((global.burst(), lane.burst()), (20, 10));
    assert!(rate_ok(&global, &lane, now).is_ok());
    // the lane down to 5 tokens: MH1 stops there (5 are the others'); a T2 try (take_rate) still goes
    for _ in 0..5 { assert!(rate_ok(&global, &lane, now).is_ok()); take_rate(&mut global, &mut lane, now, || true).unwrap(); }
    assert_eq!(rate_ok(&global, &lane, now), Err("mh1_reserve_lane"));
    for _ in 0..5 { take_rate(&mut global, &mut lane, now, || true).unwrap(); }
    assert_eq!(take_rate(&mut global, &mut lane, now, || true), Err("rate_path"), "the others used the lane's whole burst");
    // the global bucket at its reserve (10 of 20 left): MH1 is refused on a fresh lane too
    let mut lane2 = send::TokenBucket::new(40.0, 10);
    assert_eq!(rate_ok(&global, &lane2, now), Err("mh1_reserve_global"));
    assert!(take_rate(&mut global, &mut lane2, now, || true).is_ok(), "a T2 try still has the global tokens");
    // 250 ms later the buckets are full again: MH1 sends
    assert!(rate_ok(&global, &lane2, now + 250_000_000).is_ok());
    // the lane search: a lane MH1 may not use / without room is passed over; the global refusal ends it
    assert_eq!(pick(3, 1, |j| if j == 1 { Err("mh1_lane") } else { Ok(()) }), Ok(2));
    assert_eq!(pick(3, 2, |j| if j == 0 { Ok(()) } else { Err("mh1_reserve_lane") }), Ok(0));
    assert_eq!(pick(3, 0, |_| Err("mh1_lane")), Err("mh1_lane"));
    let mut n = 0;
    assert_eq!(pick(3, 0, |_| { n += 1; Err("mh1_reserve_global") }), Err("mh1_reserve_global"));
    assert_eq!(n, 1);
}

/// THE LIVE WINDOW on the probe: armed from the rule's plan (the 10th agent trade), the sender's window silent until its first
/// armed slot, the references per slot, the cross, the ends, the caps, the other kinds' priority, log = nothing armed
#[test]
fn dip55_live_window_arm_refs_and_ends() {
    let mut c = Ctx::new(&with(&["--presend-live-mh1-max-windows", "2"]));
    let m = c.warm(1);
    // log: the 10th agent trade opens a PAPER window only
    c.agent(m, 1063, 3, true, V0, K0);
    assert!(c.p.armed.is_empty() && c.ev("presend_live_mh1_arm").is_empty() && c.l().armed_now() == 0, "log: nothing armed");
    for s in [1064, 1065, 1066, 1067] { c.clock(s); }
    // live: the next agent trade (slot 1070) arms 1072..1073 at once, from the mint alone
    c.live();
    c.agent(m, 1070, 3, false, V0, K0);
    let id = c.wid(&m);
    let a = c.ev("presend_live_mh1_arm");
    assert_eq!((a.len(), a[0]["kind"].as_str(), a[0]["w"].as_u64(), a[0]["ag_slot"].as_u64(), a[0]["armed"][0].as_u64(), a[0]["armed"][1].as_u64(), a[0]["size"].as_u64(), a[0]["k"].as_u64()),
        (1, Some("mh1"), Some(id), Some(1070), Some(1072), Some(1073), Some(57_000_000), Some(3)));
    assert!(c.ev("presend_live_arm").is_empty(), "not a T2 arm record");
    let sw = c.swin(id).unwrap();
    let w = sw.mh1.clone().expect("the sender's MH1 window");
    assert_eq!((sw.spend, sw.en_slot, sw.rearm, sw.fpg.is_none(), sw.fab, sw.blk, sw.bd.is_none(), sw.pd7.is_none(), sw.pace.iv), (57_000_000, 1073, false, true, None, None, true, true, arbx::feeds::entries::SLOT_US.load(Ordering::Relaxed) * 1_000 / 3));
    assert_eq!((w.lo, w.hi, w.refs[0], w.refs[1], w.stop_slot, w.limit), (1072, 1073, (V0, K0), (V0, K0), 0, 0.7));
    // the launch: from the mint alone, Mayhem, the default pool account; kept for the sell
    assert_eq!(sw.launch, arbx::mh1_ix::launch_of(m));
    assert!(sw.launch.is_mayhem && c.p.launches[&m] == sw.launch);
    assert_eq!((c.p.w_spend(id), c.p.mh1_exit(id), c.p.mh1_wall(id), c.p.mh1_w(id), c.p.rearm_w(id), c.p.pd7_w(id)), (57_000_000, Some((23, 0)), Some(23 * 400 + 3_000), true, false, false));
    // a trade by another wallet in slot 1071 (before the first armed slot): BOTH slots' references move; one in 1072: only 1073's
    c.tx(1071, 5, [0x31; 32], vec![ev(m, [0x31; 32], true, 100_000_000, 45_000_000_000_000, 2_100_000_000, 955_000_000_000_000)]);
    let w = c.swin(id).unwrap().mh1.unwrap();
    assert_eq!((w.refs[0], w.refs[1]), ((2_100_000_000, 955_000_000_000_000), (2_100_000_000, 955_000_000_000_000)));
    c.tx(1072, 5, [0x31; 32], vec![ev(m, [0x31; 32], false, 50_000_000, 22_000_000_000_000, 2_050_000_000, 977_000_000_000_000)]);
    let w = c.swin(id).unwrap().mh1.unwrap();
    assert_eq!((w.refs[0], w.refs[1]), ((2_100_000_000, 955_000_000_000_000), (2_050_000_000, 977_000_000_000_000)));
    assert!(c.p.armed.contains_key(&m), "a small sell does not cross: still armed");
    // a second token cannot arm past the windows cap... (cap 2: token 2 arms, token 3 does not)
    let (m2, m3) = (c.warm(2), c.warm(3));
    c.agent(m2, 1072, 20, true, V0, K0);
    c.agent(m3, 1072, 21, true, V0, K0);
    assert!(c.p.armed.contains_key(&m2) && !c.p.armed.contains_key(&m3));
    assert_eq!(c.l().skips()["mh1_cap_windows"], 1);
    // THE CROSS in slot 1073 (the agent's sell leaves the price at 0.54 x): the window ends with that slot, its story has the cross
    c.clock(1073);
    c.agent(m, 1073, 8, false, 1_390_000_000, 1_230_000_000_000_000);
    assert_eq!((c.swin(id).unwrap().en_slot, c.p.wins[&id].en_slot), (1073, 1073));
    c.clock(1074);
    let d = c.ev("presend_live_disarm");
    let dm = d.iter().find(|r| r["w"] == id).expect("the window ended");
    assert_eq!((dm["why"].as_str(), dm["kind"].as_str(), dm["mh1"]["end"].as_str(), dm["mh1"]["cross"]["slot"].as_u64(), dm["mh1"]["cross"]["idx"].as_u64(), dm["mh1"]["cross"]["agent"].as_bool()),
        (Some("expired"), Some("mh1"), Some("crossed_nofill"), Some(1073), Some(8), Some(true)));
    assert!(c.p.st.disarms.is_empty(), "never in the T2 disarm counts");
    // an agent trade that does NOT cross ends the window at once (token 2: armed 1074..1075, the agent buys in 1074)
    let id2 = c.wid(&m2);
    c.agent(m2, 1074, 4, true, 2_200_000_000, 950_000_000_000_000);
    let d = c.ev("presend_live_disarm");
    assert_eq!(d.iter().find(|r| r["w"] == id2).unwrap()["why"], "mh1_agent_traded");
    assert!(!c.p.sh.wins.lock().unwrap().iter().any(|s| s.id == id2));
    // ... and that same agent trade opened the next window on token 2 (1076..1077)
    let id2b = c.wid(&m2);
    assert!(id2b != id2 && c.swin(id2b).unwrap().mh1.unwrap().lo == 1076);
    // leaving live ends the armed windows; nothing arms in log
    c.key(br#"{"mh1": "log"}"#);
    assert!(c.p.armed.is_empty() && c.p.sh.wins.lock().unwrap().is_empty());
    assert_eq!(c.ev("presend_live_disarm").iter().find(|r| r["w"] == id2b).unwrap()["why"], "mh1_mode");
    c.agent(m3, 1080, 3, true, V0, K0);
    assert!(c.p.armed.is_empty());
    // the global rules at the arm: a stop of the stream, a T2-armed token, an open token account
    c.live();
    c.p.armed.insert(m3, 4242);
    c.agent(m3, 1090, 3, true, V0, K0);
    assert_eq!(c.l().skips()["blocked_armed"], 1);
    c.p.armed.remove(&m3);
    for s in 1091..1096 { c.clock(s); }
    c.p.atas.insert(m3, Ata { st: AtaSt::Idle, not_before: None, min_slot: 0, reads: 0, closes: 0 });
    c.agent(m3, 1096, 3, true, V0, K0);
    assert_eq!(c.l().skips()["blocked_ata_open"], 1);
    c.p.atas.remove(&m3);
    for s in 1097..1102 { c.clock(s); }
    // the pause window (the hot key pause_now): no MH1 arm, and NOT one count in the T2 skips / the pause period's skipped arms
    c.p.ctl47_apply(&psctl47::ctl47_parse(br#"{"pause_now": "on"}"#).unwrap(), "test");
    c.agent(m3, 1102, 3, true, V0, K0);
    assert_eq!((c.l().skips()["pause_window"], c.p.st.skips.get("pause_window"), c.p.f47.pause_skips, c.p.armed.len()), (1, None, 0, 0));
    c.p.ctl47_apply(&psctl47::ctl47_parse(b"{}").unwrap(), "test");
    for s in 1103..1108 { c.clock(s); }
    c.p.stop("test");
    c.agent(m3, 1108, 3, true, V0, K0);
    assert_eq!(c.l().skips()["stopped"], 1);
    assert!(c.p.status().contains("MH1 LIVE LIVE") && c.p.status().contains("not-armed {blocked_armed 1, blocked_ata_open 1, mh1_cap_windows 1, pause_window 1, stopped 1}"), "{}", c.p.status());
}

/// STOP ON THE SHRED: an agent Buy, or a Sell with b > 7000, seen before execution for an armed token ends that slot's tries; a Sell
/// that will cross (b <= 7000) does not
#[test]
fn dip55_stop_on_shred() {
    let mut c = Ctx::new(&LIVE);
    let m = c.warm(1);
    c.live();
    c.agent(m, 1063, 3, true, V0, K0);
    let id = c.wid(&m);
    let prog = m1::pk(m1::MAYHEM_PROGRAM).unwrap();
    // the agent's instruction as its tx carries it: discriminator, x, 0, a = 2400, b; accounts by position (sell: 4 = mint, buy: 3 = mint)
    let mut shred = |c: &mut Ctx, slot: u64, sell: bool, b: u16, mint: Pk| {
        let mut data = if sell { m1::IX_SELL.to_vec() } else { m1::IX_BUY.to_vec() };
        data.extend(1u64.to_le_bytes()); data.extend(0u64.to_le_bytes()); data.extend(2400u16.to_le_bytes()); data.extend(b.to_le_bytes());
        let mut keys: Vec<Pk> = (1..=12u8).map(|i| [i; 32]).collect();
        keys[if sell { m1::SELL_ACC_MINT } else { m1::BUY_ACC_MINT } - 1] = mint;
        keys.push(prog);
        let ix = arbx::tx::Ix { program: 13, accounts: (0..12u8).collect(), data };
        let sg = c.sig();
        let a = c.arr(slot, 0, agent_signer(), None, None, sg, vec![ix], keys);
        c.p.on_arrival(&a, slot);
        c.pump();
    };
    // a Sell with b = 6000 (a 40% drop: it will cross): the tries go on
    shred(&mut c, 1065, true, 6000, m);
    assert_eq!(c.swin(id).unwrap().mh1.unwrap().stop_slot, 0);
    // a Sell with b = 8000 (a 20% drop: no cross): this slot's tries are over, the next slot's are not
    shred(&mut c, 1065, true, 8000, m);
    let w = c.swin(id).unwrap().mh1.unwrap();
    assert_eq!(w.stop_slot, 1065);
    w.sh.live.store(true, Ordering::SeqCst);
    assert_eq!((att_plan(&w, 1065, 0.0125, 0), att_plan(&w, 1066, 0.0125, 0).is_ok()), (Err("mh1_shred_stop"), true));
    // a Buy seen in slot 1066: that slot's tries are over too
    shred(&mut c, 1066, false, 5000, m);
    assert_eq!(c.swin(id).unwrap().mh1.unwrap().stop_slot, 1066);
    // another token's agent tx changes nothing here; the counts
    let w0 = c.swin(id).unwrap().mh1.unwrap().stop_slot;
    shred(&mut c, 1067, false, 5000, mint(9));
    assert_eq!(c.swin(id).unwrap().mh1.unwrap().stop_slot, w0);
    assert!(c.p.status().contains("shred stops 2/3"), "{}", c.p.status());
    // the window's end record carries the first sighting
    c.agent(m, 1066, 4, true, 2_100_000_000, 990_000_000_000_000);
    let d = c.ev("presend_live_disarm");
    assert_eq!((d[0]["why"].as_str(), d[0]["mh1"]["shred"]["b"].as_u64(), d[0]["mh1"]["shred"]["stopped"].as_bool()), (Some("mh1_agent_traded"), Some(6000), Some(false)));
}

/// THE FILL AND THE TAKE-PROFIT: a try fills behind the agent's crossing sell; the records say where (positions behind the cross, who
/// bought in between); MH1's own accounting (nothing in the T2 counts, no one-position pause); an agent BUY in a later slot at
/// >= 1.3 x our entry sells at once, with no RPC before the sell
#[test]
fn dip55_fill_take_profit_and_accounting() {
    let _acct = ACCT_TESTS.lock().unwrap_or_else(|e| e.into_inner());
    let mut c = Ctx::new(&LIVE);
    let m = c.warm(1);
    c.live();
    c.agent(m, 1063, 3, true, V0, K0);
    let id = c.wid(&m);
    c.clock(1065);
    let (s1, s2, s3) = (c.att(id, m, 1065, 1), c.att(id, m, 1065, 2), c.att(id, m, 1065, 3));
    // try 1 lands BEFORE the agent's sell: the price limit fails (6042 at the buy): MH1's fee, MH1's result
    c.failed(1065, 4, s1, 5, 6042, 5_120);
    c.agent(m, 1065, 10, false, V1, K1);
    // FMN and another wallet buy right behind the agent's sell, then try 2 fills at idx 14
    let fmn = m1::pk(m1::BOT_FMN).unwrap();
    c.tx(1065, 11, fmn, vec![ev(m, fmn, true, 100_000_000, 85_000_000_000_000, 1_450_000_000, 1_165_000_000_000_000)]);
    c.tx(1065, 12, [0x44; 32], vec![ev(m, [0x44; 32], true, 20_000_000, 16_000_000_000_000, 1_470_000_000, 1_149_000_000_000_000)]);
    let x = 56_296_296u64;
    let tok = 42_300_000_000_000u64;
    c.tx_sig(1065, 14, USER, vec![ev(m, USER, true, x, tok, 1_470_000_000 + x, 1_149_000_000_000_000 - tok)], s2);
    let f = c.ev("presend_live_fill");
    assert_eq!((f.len(), f[0]["kind"].as_str(), f[0]["spend"].as_u64(), f[0]["w"].as_u64(), f[0]["n"].as_u64()), (1, Some("mh1"), Some(57_000_000), Some(id), Some(2)), "{:?}", f);
    let j = &f[0]["mh1"];
    assert_eq!((j["armed_slot"].as_u64(), j["cross"]["slot"].as_u64(), j["cross"]["idx"].as_u64(), j["slots_after_cross"].as_i64(), j["pos_after_cross"].as_i64()), (Some(1065), Some(1065), Some(10), Some(0), Some(4)));
    assert_eq!((j["behind"]["n"].as_u64(), j["behind"]["fmn_idx"].as_u64(), j["behind"]["q8_idx"].as_u64(), j["behind"]["first"][1]["user"].as_str()), (Some(2), Some(11), None, Some(&b58(&[0x44; 32])[..8])));
    assert!(j["p_vs_limit"].as_f64().unwrap() < 1.0, "bought under the limit");
    let d = c.ev("presend_live_disarm");
    assert_eq!((d[0]["why"].as_str(), d[0]["kind"].as_str()), (Some("filled"), Some("mh1")));
    assert!(c.lines.iter().any(|l| l.contains("PRESEND LIVE FILL") && l.ends_with("fills 1/100 [mh1]")));
    // the position: MH1's size, the Mayhem launch (no "derived" accounts: no RPC before its sell)
    let p = &c.p.pos[&m];
    assert_eq!((p.w, p.spend, p.tokens, p.derived, p.launch.is_mayhem), (id, 57_000_000, tok, false, true));
    // SEPARATE ACCOUNTING: nothing of it in the T2 counts, the 24 h fee budget, the one-position pause; MH1's own cap is up
    assert_eq!((c.p.st.fills, c.p.st.fees, c.p.st.fee_fills, c.p.fee_24h, c.p.st.landed.len(), c.p.st.per_path.len()), (0, 0, 0, 0, 0, 0));
    assert!(!c.p.sh.pause_pos.load(Ordering::Relaxed), "an MH1 position never pauses T2 / re-arm / PD7");
    assert_eq!((c.l().fills(), c.l().fee_failed(), c.l().sh.open_pos.load(Ordering::Relaxed)), (1, 5_120, 1));
    // try 3 (signed before the fill) lands at the ATA guard: no second buy, its own-account-empty guard held
    c.failed(1065, 20, s3, 3, 0, 5_120);
    assert_eq!(c.l().fee_failed(), 10_240);
    // the cap: no new window while the position is open (max positions 1)
    let m2 = c.warm(2);
    c.agent(m2, 1066, 9, true, V0, K0);
    assert!(!c.p.armed.contains_key(&m2) && c.l().skips()["mh1_cap_positions"] == 1);
    // the run's own price exits do not touch it: the price doubles on another wallet's buy in the hold, then falls to a third: nothing
    c.tx(1066, 30, [0x45; 32], vec![ev(m, [0x45; 32], true, S, 300_000_000_000_000, 3 * S, 800_000_000_000_000)]);
    c.tx(1066, 31, [0x45; 32], vec![ev(m, [0x45; 32], false, S, 900_000_000_000_000, 900_000_000, 1_700_000_000_000_000)]);
    // an agent BUY in the FILL's slot never exits (the rule: a later slot); one in a later slot under 1.3 x does not either
    let entry = x as f64 / tok as f64;
    c.agent(m, 1065, 40, true, 2 * S, K0);
    c.agent(m, 1068, 3, true, (1.29 * entry * K0 as f64) as u64, K0);
    assert!(c.ev("presend_live_exit").is_empty() && c.cmds.iter().all(|x| !matches!(x, Cmd::Sell { .. })), "no exit yet: {:?}", c.ev("presend_live_exit"));
    // the agent buys at 1.31 x our entry in slot 1070: the sell starts in the same call (the engine's sell round, exact tokens, no read first)
    c.agent(m, 1070, 3, true, (1.31 * entry * K0 as f64) as u64, K0);
    let e = c.ev("presend_live_exit");
    assert_eq!((e.len(), e[0]["why"].as_str(), e[0]["kind"].as_str(), e[0]["slots_held"].as_i64(), e[0]["tokens"].as_u64()), (1, Some("mh1-tp"), Some("mh1"), Some(5), Some(tok)));
    assert!((e[0]["value"].as_f64().unwrap() - 1.31).abs() < 0.001);
    let sell = c.cmds.iter().find_map(|x| match x { Cmd::Sell { mint, launch, derived, known, read_first, keep_ata, x43, .. } => Some((*mint, launch.is_mayhem, *derived, *known, *read_first, *keep_ata, *x43)), _ => None }).expect("the sell");
    assert_eq!(sell, (m, true, false, Some(tok), false, true, None), "exact tokens, the Mayhem accounts from the mint, no RPC before the first send, the plain sell");
    assert!(c.cmds.iter().all(|x| !matches!(x, Cmd::Sell { tip55: Some(_), .. })), "no sell flag: the lanes' own tips");
    // our sell lands; the round's answer closes the position: kind mh1 on every record, MH1's totals, the cap released
    let pid = c.p.pos[&m].pid;
    c.tx(1071, 5, USER, vec![ev(m, USER, false, 70_000_000, tok, 2_500_000_000, K0)]);
    assert_eq!(c.ev("presend_live_sell_land")[0]["kind"], "mh1");
    c.p.on_msg(PsMsg::Sold(m, pid, 1, sold(Some(1071), &["SELL1"])), &|_| false); c.pump();
    let cl = c.ev("presend_live_close");
    assert_eq!((cl.len(), cl[0]["kind"].as_str(), cl[0]["result"].as_str(), cl[0]["exit_why"].as_str()), (1, Some("mh1"), Some("sold"), Some("mh1-tp")));
    assert!(c.p.pos.is_empty() && c.l().sh.open_pos.load(Ordering::Relaxed) == 0 && c.p.st.closed == 0);
    let rz = c.cmds.iter().find_map(|x| match x { Cmd::Realized { wd, w, .. } => Some((*w, wd.as_ref().map(|k| k.0))), _ => None }).expect("the realized lookup");
    assert_eq!(rz, (id, Some("mh1")), "its realized record is tagged kind mh1");
    // THE RUN'S END covers the token: its mint is on the end list with its Mayhem accounts
    let el = c.p.end_list();
    assert!(el.iter().any(|x| x.0 == m && x.2.as_ref().is_some_and(|l| l.is_mayhem)), "the run's end reads (and sells) a Mayhem token like any other");
    // the realized result (as the realized task sends it): MH1's own total
    c.l().rz().send((id, 12_345_678)).unwrap();
    c.p.mh1_tick(); c.pump();
    assert_eq!(c.l().realized(), (12_345_678, 70_000_000 - x as i64 - 5_000, 1));
    let st = c.p.status();
    assert!(st.contains("fills 1/100 positions now 0/1 exits {mh1-tp 1} closed 1 unsold 0") && st.contains("realized +0.012346 SOL over 1 (1 wins"), "{st}");
    // the landing records: kind mh1; the failed try before the cross / the fill behind it
    for s in 1072..1076 { c.clock(s); }
    let lands = c.ev("presend_attempt_land");
    assert_eq!(lands.len(), 3);
    assert!(lands.iter().all(|r| r["kind"] == "mh1" && r["mh1"]["armed_slot"] == 1065));
    let l1 = lands.iter().find(|r| r["res"] == "6042").unwrap();
    assert_eq!((l1["mh1"]["pos_after_cross"].as_i64(), l1["mh1"].get("behind").is_none()), (Some(-6), true), "it landed 6 positions BEFORE the cross");
    let l3 = lands.iter().find(|r| r["res"] == "ata_exists").unwrap();
    assert_eq!((l3["mh1"]["pos_after_cross"].as_i64(), l3["mh1"]["behind"]["n"].as_u64()), (Some(10), Some(2)));
    // THE COMPARISON RECORD: the live story next to the paper record of the same window
    for s in [1090, 1095, 1100] { c.clock(s); }
    c.p.mh1_tick(); c.pump();
    let cmp = c.ev("presend_live_mh1_cmp");
    assert_eq!(cmp.len(), 1, "{:?}", c.ev("presend_live_mh1"));
    let r = &cmp[0];
    assert_eq!((r["w"].as_u64(), r["end"].as_str(), r["tries"]["sent"].as_u64(), r["tries"]["results"]["6042"].as_u64(), r["tries"]["results"]["ok"].as_u64(), r["fill"]["pos_after_cross"].as_i64()),
        (Some(id), Some("filled"), Some(3), Some(1), Some(1), Some(4)));
    assert_eq!((r["exit"]["why"].as_str(), r["close"]["result"].as_str(), r["realized"].as_i64(), r["cross"]["agent"].as_bool()), (Some("mh1-tp"), Some("sold"), Some(12_345_678), Some(true)));
    assert_eq!((r["paper"]["end"].as_str(), r["paper"]["x_slot"].as_u64(), r["paper"]["x_idx"].as_u64(), r["paper"]["fmn_idx"].as_u64(), r["paper"]["rows"].as_array().map(|a| a.len())), (Some("cross"), Some(1065), Some(10), Some(11), Some(6)));
    assert_eq!(r["paper_near"]["row"], 5, "we stood 4 positions behind: the paper's 5-behind row is the nearest");
    assert!(r["paper_near"]["pnl"].is_number());
    let fin = c.p.finish(1101, None);
    assert!(fin.get("sell_stats").is_none() && c.ev("presend_live_sell_stat").is_empty() && c.ev("presend_live_exit")[0].get("sell_tip").is_none(), "nothing of the sell stats without their flags");
    assert_eq!((fin["mh1"]["live"]["fills"].as_u64(), fin["mh1"]["live"]["realized"].as_i64(), fin["mh1"]["live"]["kind"].as_str(), fin["mh1"]["live"]["tries"]["results"]["6042"].as_u64()), (Some(1), Some(12_345_678), Some("mh1"), Some(1)));
}

/// THE TIMER AND A SELL THAT DOES NOT SELL: no agent buy -> the slot timer (23 slots) sells, NOT the run's own timer (3 slots) nor its
/// wall clock; an UNSOLD answer hands the position to the engine's background retry; ALT = 1.5 x / 40 slots
#[test]
fn dip55_timer_exit_and_unsold() {
    let _acct = ACCT_TESTS.lock().unwrap_or_else(|e| e.into_inner());
    let mut c = Ctx::new(&with(&["--presend-live-exit-ms", "2000", "--presend-live-exact-exit", "on"]));
    let (m, id, tok) = c.open(1, 14);
    assert_eq!(c.p.pos[&m].land.0, 1065);
    // the run's ms timer (2 s here) is not MH1's: the engine loop's feed wait is never shortened by an MH1 position
    assert!(c.p.cfg.exact_exit && c.p.cfg.exit_ms == 2000 && c.p.next_exit_in().is_none());
    // the run's timer is 3 slots: an MH1 position is still open 22 slots in
    for s in [1066, 1068, 1069, 1075, 1087] { c.clock(s); }
    assert!(c.ev("presend_live_exit").is_empty(), "{:?}", c.ev("presend_live_exit"));
    // an agent SELL / a non-agent buy far above 1.3 x never takes profit
    c.agent(m, 1080, 3, false, 4 * S, K0);
    c.tx(1081, 3, [0x46; 32], vec![ev(m, [0x46; 32], true, S, 100_000_000_000_000, 5 * S, K0)]);
    assert!(c.ev("presend_live_exit").is_empty());
    // slot 1088 = fill + 23: the timer
    c.clock(1088);
    let e = c.ev("presend_live_exit");
    assert_eq!((e.len(), e[0]["why"].as_str(), e[0]["slots_held"].as_i64(), e[0]["kind"].as_str()), (1, Some("time-limit"), Some(23), Some("mh1")));
    assert!(c.cmds.iter().any(|x| matches!(x, Cmd::Sell { known: Some(t), read_first: false, .. } if *t == tok)));
    // the sell round comes back UNSOLD: the engine's background retry takes it (with the Mayhem accounts), MH1 counts it at its cost
    let pid = c.p.pos[&m].pid;
    c.p.on_msg(PsMsg::Sold(m, pid, 1, sold(None, &["S1", "S2"])), &|_| false); c.pump();
    assert_eq!(c.ev("presend_live_close")[0]["result"], "UNSOLD");
    assert!(c.cmds.iter().any(|x| matches!(x, Cmd::Unsold { mint, launch, .. } if *mint == m && launch.is_mayhem)), "the background retry");
    assert_eq!(c.p.atas[&m].st, AtaSt::Held, "the token account stays held: no new MH1 window on it");
    let (_, est, _) = c.l().realized();
    assert!(est < -55_000_000, "an unsold position counts at its whole cost until its realized result: {est}");
    assert!(c.p.end_list().iter().any(|x| x.0 == m), "the run's end checks it");
    assert!(c.p.status().contains("exits {time-limit 1} closed 1 unsold 1"));
    let _ = id;
    // ALT: 1.5 x / 40 slots from the rule's Params
    let mut c = Ctx::new(&with(&["--presend-live-mh1-params", "alt", "--presend-live-mh1-sell-cu-price-micro", "400000"]));
    let (m, id, tok) = c.open(1, 12);
    assert_eq!((c.p.mh1_exit(id), c.p.mh1_wall(id)), (Some((40, 0)), Some(19_000)));
    let entry = (57_000_000f64 / 1.0125).floor() / tok as f64;
    c.agent(m, 1070, 3, true, (1.4 * entry * K0 as f64) as u64, K0);
    for s in [1088, 1104] { c.clock(s); }
    assert!(c.ev("presend_live_exit").is_empty(), "1.4 x and 39 slots: neither exit of ALT");
    c.agent(m, 1104, 950, true, (1.52 * entry * K0 as f64) as u64, K0);
    assert_eq!(c.ev("presend_live_exit")[0]["why"], "mh1-tp");
    assert!(c.cmds.iter().any(|x| matches!(x, Cmd::Sell { x43: Some(SellX { keep: 0, cu_price: Some(400_000), lot: 0 }), tip55: None, .. })), "MH1's own sell CU price (the flag); the rest of the sell is the engine's");
}

/// EVERY BUDGET SWITCHES MH1 BACK TO LOG BY ITSELF (a record, a line, an alert; open positions keep their exit) and holds it there
/// until the key is written log and live again; an exhausted budget trips again at once, a raised one lets it go on
#[test]
fn dip55_budgets_back_to_log() {
    let _acct = ACCT_TESTS.lock().unwrap_or_else(|e| e.into_inner());
    // 1. MAX FILLS (1): the fill itself trips it; the open position still exits by its timer
    let mut c = Ctx::new(&with(&["--presend-live-mh1-max-fills", "1"]));
    let (m, _, _) = c.open(1, 14);
    assert_eq!((c.l().live, c.l().latch, c.l().trips()), (false, Some("max_fills"), 1));
    let b = c.ev("presend_live_mh1_budget");
    assert_eq!((b.len(), b[0]["budget"].as_str(), b[0]["fills"].as_u64(), b[0]["kind"].as_str()), (1, Some("max_fills"), Some(1), Some("mh1")));
    let lm = c.ev("presend_live_ledger_mode");
    let last = lm.last().unwrap();
    assert_eq!((last["dip55"]["mh1"].as_str(), last["was"]["dip55"]["mh1"].as_str(), last["by"].as_str(), last["budget"].as_str()), (Some("log"), Some("live"), Some("budget"), Some("max_fills")));
    assert!(c.lines.iter().any(|l| l.contains("MH1 BUDGET REACHED (max_fills") && l.contains("goes back to LOG by itself")));
    assert!(c.cmds.iter().any(|x| matches!(x, Cmd::Alert { title, .. } if title.contains("MH1 back to LOG"))));
    assert!(c.p.pos.contains_key(&m), "the open position is still ours");
    c.clock(1088);
    assert_eq!(c.ev("presend_live_exit")[0]["why"], "time-limit", "it finishes its exit in log mode");
    // "live" again in the file: held (the budget is latched); log, then live with the budget still exhausted: trips again at once
    c.key(br#"{"mh1": "live"}"#);
    assert!(!c.l().live);
    c.key(br#"{"mh1": "log"}"#);
    c.key(br#"{"mh1": "live"}"#);
    assert_eq!((c.l().live, c.l().trips(), c.ev("presend_live_mh1_budget").len()), (false, 2, 2));
    // the budget raised by its hot key, log, live: it goes on
    c.key(br#"{"mh1": "log", "mh1_max_fills": 5}"#);
    c.key(br#"{"mh1": "live", "mh1_max_fills": 5}"#);
    assert_eq!((c.l().live, c.l().latch, c.l().v.max_fills), (true, None, 5));

    // 2. THE FAILED-TRY FEE BUDGET (0.00001 SOL = 2 failed tries of 5,120)
    let mut c = Ctx::new(&with(&["--presend-live-mh1-fee-budget-sol", "0.00001"]));
    let m = c.warm(1);
    c.live();
    c.agent(m, 1063, 3, true, V0, K0);
    let id = c.wid(&m);
    c.clock(1065);
    let (s1, s2) = (c.att(id, m, 1065, 1), c.att(id, m, 1065, 2));
    c.failed(1065, 4, s1, 5, 6042, 5_120);
    assert!(c.l().live && c.p.armed.contains_key(&m));
    c.failed(1065, 5, s2, 2, 0x1771, 5_120);
    assert_eq!((c.l().live, c.l().latch, c.l().fee_failed()), (false, Some("fee_budget"), 10_240));
    assert_eq!(c.ev("presend_live_mh1_budget")[0]["budget"], "fee_budget");
    assert!(c.p.armed.is_empty(), "the armed window ended with the mode");
    assert_eq!(c.ev("presend_live_disarm")[0]["why"], "mh1_mode");
    assert_eq!((c.p.fee_24h, c.p.st.fees), (0, 0), "MH1's failed tries are never in the run's 24 h fee budget");
    let lands = { for s in 1066..1070 { c.clock(s); } c.ev("presend_attempt_land") };
    assert_eq!(lands.iter().map(|r| r["res"].as_str().unwrap().to_string()).collect::<Vec<_>>(), vec!["6042", "deadline"], "the Lighthouse slot deadline is read as a deadline");

    // 3. THE REALIZED-LOSS CAP (0.02 SOL): the fast estimate at the close trips it (the realized result confirms it later)
    let mut c = Ctx::new(&with(&["--presend-live-mh1-loss-cap-sol", "0.02", "--presend-live-mh1-max-positions", "2"]));
    let (m, id, tok) = c.open(1, 14);
    c.clock(1088);
    let pid = c.p.pos[&m].pid;
    // our sell lands for 0.030 SOL of the 0.0563 put in: -0.026 SOL
    c.tx(1089, 5, USER, vec![ev(m, USER, false, 30_000_000, tok, V1, K1)]);
    assert!(c.l().live, "not before the position is closed");
    c.p.on_msg(PsMsg::Sold(m, pid, 1, sold(Some(1089), &["S1"])), &|_| false); c.pump();
    assert_eq!((c.l().live, c.l().latch), (false, Some("loss_cap")));
    assert_eq!(c.ev("presend_live_mh1_budget")[0]["budget"], "loss_cap");
    // ... and by the realized results alone (a run whose closes looked fine on the feed)
    let mut c = Ctx::new(&with(&["--presend-live-mh1-loss-cap-sol", "0.02"]));
    c.live();
    c.l().rz().send((id, -15_000_000)).unwrap();
    c.p.mh1_tick(); c.pump();
    assert!(c.l().live);
    c.l().rz().send((id, -6_000_000)).unwrap();
    c.p.mh1_tick(); c.pump();
    assert_eq!((c.l().live, c.l().latch, c.l().realized().0), (false, Some("loss_cap"), -21_000_000));

    // 4. THE TIME LIMIT (minutes since the switch to live)
    let mut c = Ctx::new(&with(&["--presend-live-mh1-minutes", "30"]));
    c.live();
    c.p.mh1_tick(); c.pump();
    assert!(c.l().live);
    c.l().test_live_min = 30;
    c.p.mh1_tick(); c.pump();
    assert_eq!((c.l().live, c.l().latch), (false, Some("time_limit")));
    assert_eq!(c.ev("presend_live_mh1_budget")[0]["budget"], "time_limit");
    // no time limit by default: never
    let mut c = Ctx::new(&LIVE);
    c.live();
    c.l().test_live_min = 100_000;
    c.p.mh1_tick(); c.pump();
    assert!(c.l().live);
    // the run's own stop (kill switch / profit lock / run end) ends MH1's windows as every other's
    let m = c.warm(1);
    c.agent(m, 1063, 3, true, V0, K0);
    assert!(c.p.armed.contains_key(&m));
    c.p.stop("kill_switch"); c.pump();
    assert!(c.p.armed.is_empty());
    assert_eq!(c.ev("presend_live_disarm")[0]["why"], "stopped");
}

/// SELL TIP A/B and the sell landing stats on the probe: off by default (no arm, no record); "ab" = positions with bit 2 of their id
/// set carry the low tip on their round's first send; "on" = all; the hot key; the decision -> landing figures per arm
#[test]
fn dip55_sell_tip_arms_and_landing_stats() {
    let _acct = ACCT_TESTS.lock().unwrap_or_else(|e| e.into_inner());
    use super::ps55_sell::*;
    // the arm: bit 2 of the position id; it crosses the cheap timer-sell A/B (bit 1) and the lots / exit-timer A/Bs (bit 0) evenly
    assert_eq!((0..8u64).map(|p| tip_arm(TipMode::Ab, p)).collect::<Vec<_>>(), vec![Some(false), Some(false), Some(false), Some(false), Some(true), Some(true), Some(true), Some(true)]);
    assert!((0..16u64).all(|p| tip_arm(TipMode::Off, p).is_none() && tip_arm(TipMode::On, p) == Some(true)));
    let mut cells = std::collections::BTreeMap::new();
    for p in 0..64u64 { *cells.entry((tip_arm(TipMode::Ab, p).unwrap(), (p >> 1) & 1 == 0, p % 2 == 0)).or_insert(0) += 1; }
    assert!(cells.len() == 8 && cells.values().all(|n| *n == 8), "{cells:?}");
    // the flags and the key
    assert_eq!(cfg(&[]).unwrap().unwrap().sell55, SellCfg::off());
    assert!(cfg(&[]).unwrap().unwrap().json().get("sell55").is_none());
    assert_eq!(cfg(&["--sell-tip-lamports", "10000"]).unwrap().unwrap().sell55, SellCfg { tip: Some(10_000), mode: TipMode::Off, stats: true }, "the flag alone changes no sell: the mode starts off");
    assert_eq!(cfg(&["--sell-tip-lamports", "10000", "--sell-tip-mode", "ab"]).unwrap().unwrap().sell55.mode, TipMode::Ab);
    assert_eq!(cfg(&["--sell-land-stats", "on"]).unwrap().unwrap().sell55, SellCfg { tip: None, mode: TipMode::Off, stats: true });
    for bad in [vec!["--sell-tip-lamports", "100"], vec!["--sell-tip-lamports", "5000000"], vec!["--sell-tip-mode", "ab"], vec!["--sell-tip-lamports", "10000", "--sell-tip-mode", "yes"], vec!["--sell-land-stats", "1"]] { assert!(cfg(&bad).is_err(), "{bad:?}"); }
    let known = src_flags("\"");
    for f in D55SFLAGS { assert!(known.contains(f), "{f} unknown to check_flags"); }
    assert_eq!((ctl_parse(br#"{"sell_tip": "ab"}"#), ctl_parse(br#"{"sell_tip": "on"}"#), ctl_parse(b"{}"), ctl_parse(br#"{"mh1": "live"}"#)), (Ok(Some(TipMode::Ab)), Ok(Some(TipMode::On)), Ok(None), Ok(None)));
    assert!(ctl_parse(br#"{"sell_tip": "low"}"#).is_err() && ctl_parse(br#"{"sell_tip": 1}"#).is_err());
    // on the probe (MH1 positions as the vehicle: every pre-send position's sell round goes through the same place)
    let mut c = Ctx::new(&with(&["--sell-tip-lamports", "10000", "--presend-live-mh1-max-positions", "4", "--presend-live-mh1-max-windows", "4"]));
    assert_eq!(c.ev("presend_live_sell_tip_start").len(), 1);
    assert!(c.lines.iter().any(|l| l.starts_with("DIP55 SELL TIP: low tip 10000 lamports") && l.contains("mode off")));
    assert_eq!(c.p.fs_map()["sell_tip"]["mode"], "off");
    // a bad key value: refused, the mode stays; ab by the hot key
    c.p.ss55_ctl_apply(ctl_parse(br#"{"sell_tip": "cheap"}"#), "test");
    c.p.ss55_ctl_apply(ctl_parse(br#"{"sell_tip": "ab"}"#), "test"); c.pump();
    let lm: Vec<_> = c.ev("presend_live_ledger_mode").into_iter().filter(|r| r["key"] == "sell_tip" || r["dip55"].get("sell_tip").is_some()).collect();
    assert_eq!((lm.len(), lm[0]["ok"].as_bool(), lm[1]["dip55"]["sell_tip"].as_str(), lm[1]["was"]["dip55"]["sell_tip"].as_str()), (2, Some(false), Some("ab"), Some("off")));
    assert_eq!(c.p.fs_map()["sell_tip"]["mode"], "ab");
    // position 1 (bit 2 clear): the base arm, the lanes' own tips; its sell lands in the decision slot
    let (m, id1, tok) = c.open(1, 14);
    let pid = c.p.pos[&m].pid;
    assert_eq!(pid, 1);
    c.clock(1088);
    let e = c.ev("presend_live_exit");
    assert_eq!((e[0]["sell_tip"]["arm"].as_str(), e[0]["sell_tip"]["mode"].as_str(), e[0]["sell_tip"]["tip"].as_u64()), (Some("base"), Some("ab"), None));
    assert!(c.cmds.iter().any(|x| matches!(x, Cmd::Sell { pid: 1, tip55: None, .. })));
    c.tx(1088, 950, USER, vec![ev(m, USER, false, 60_000_000, tok, V1, K1)]);
    let sl = c.ev("presend_live_sell_land");
    assert_eq!((sl[0]["dec"]["slot"].as_u64(), sl[0]["dec"]["slots"].as_i64()), (Some(1088), Some(0)));
    assert!(sl[0]["dec"]["ms"].as_f64().is_some());
    c.p.on_msg(PsMsg::Sold(m, pid, 1, sold(Some(1088), &["S1"])), &|_| false); c.pump();
    let st = c.ev("presend_live_sell_stat");
    assert_eq!((st.len(), st[0]["pid"].as_u64(), st[0]["kind"].as_str(), st[0]["why"].as_str(), st[0]["sell_tip"].as_str(), st[0]["slots"].as_i64(), st[0]["retry"].as_bool(), st[0]["sells_sent"].as_u64(), st[0]["tip_planned"].as_u64()),
        (1, Some(1), Some("mh1"), Some("time-limit"), Some("base"), Some(0), Some(false), Some(1), None));
    // position 4 (bit 2 set): the low arm: its round carries the 10,000-lamport tip; it lands a slot later and needed a second sell
    c.p.pid = 3;
    for s in 1089..1095 { c.clock(s); }
    c.p.atas.remove(&m);
    let m2 = c.warm2(2, 1100);
    c.agent(m2, 1163, 3, true, V0, K0);
    let id2 = c.wid(&m2);
    c.clock(1165);
    let sg = c.att(id2, m2, 1165, 1);
    c.agent(m2, 1165, 10, false, V1, K1);
    c.tx_sig(1165, 14, USER, vec![ev(m2, USER, true, 56_296_296, 42_000_000_000_000, V1 + 56_296_296, K1 - 42_000_000_000_000)], sg);
    assert_eq!(c.p.pos[&m2].pid, 4);
    c.clock(1188);
    let e = c.ev("presend_live_exit");
    assert_eq!((e[1]["sell_tip"]["arm"].as_str(), e[1]["sell_tip"]["tip"].as_u64()), (Some("low"), Some(10_000)));
    assert!(c.cmds.iter().any(|x| matches!(x, Cmd::Sell { pid: 4, tip55: Some(10_000), .. })), "the round's command carries the low tip");
    c.tx(1189, 4, USER, vec![ev(m2, USER, false, 50_000_000, 42_000_000_000_000, V1, K1)]);
    c.p.on_msg(PsMsg::Sold(m2, 4, 1, sold(Some(1189), &["S1", "S2"])), &|_| false); c.pump();
    let st = c.ev("presend_live_sell_stat");
    assert_eq!((st[1]["sell_tip"].as_str(), st[1]["tip_planned"].as_u64(), st[1]["slots"].as_i64(), st[1]["retry"].as_bool(), st[1]["sells_sent"].as_u64()), (Some("low"), Some(10_000), Some(1), Some(true), Some(2)));
    // (only for the monitor's sample: a budget reached before the run's end)
    let dump = std::env::var("DIP55_DUMP").ok();
    if dump.is_some() { c.key(br#"{"mh1": "live", "mh1_max_fills": 2}"#); c.p.mh1_tick(); c.pump(); assert_eq!(c.ev("presend_live_mh1_budget").len(), 1); }
    // the realized results join their arms; the summary
    let z = c.p.ss55_rz().unwrap();
    z.send((1, 2_000_000)).unwrap(); z.send((4, -3_000_000)).unwrap();
    // (the same results to MH1's own totals, as the realized task sends both)
    c.l().rz().send((id1, 2_000_000)).unwrap(); c.l().rz().send((id2, -3_000_000)).unwrap();
    c.p.tick(1190, None); c.pump();
    let fin = c.p.finish(1191, None);
    let a = &fin["sell_stats"]["arms"];
    assert_eq!((a["sell_tip:base"]["n"].as_u64(), a["sell_tip:base"]["same_slot"].as_u64(), a["sell_tip:base"]["realized"].as_i64(), a["sell_tip:base"]["retry"].as_u64()), (Some(1), Some(1), Some(2_000_000), Some(0)));
    assert_eq!((a["sell_tip:low"]["n"].as_u64(), a["sell_tip:low"]["plus1"].as_u64(), a["sell_tip:low"]["realized"].as_i64(), a["sell_tip:low"]["retry"].as_u64(), fin["sell_stats"]["low_tip_rounds"].as_u64()), (Some(1), Some(1), Some(-3_000_000), Some(1), Some(1)));
    assert!(a["sell_tip:low"]["ms_p50"].is_number() && a["sell_tip:low"]["ms_p90"].is_number());
    let s = c.p.status();
    assert!(s.contains("SELL TIP AB (10000 lamports, 1 low-tip rounds)") && s.contains("sell_tip:base 1 sells: same slot 100%") && s.contains("sell_tip:low 1 sells: same slot 0% / +1 100%"), "{s}");
    // "on": every position; "off": none
    c.p.ss55_ctl_apply(ctl_parse(br#"{"sell_tip": "on"}"#), "test");
    assert_eq!((c.p.ss55_tip(1), c.p.ss55_tip(2), c.p.ss55_tip(4)), (Some(10_000), Some(10_000), Some(10_000)));
    c.p.ss55_ctl_apply(ctl_parse(b"{}"), "test");
    assert_eq!((c.p.ss55_tip(1), c.p.ss55_tip(4)), (None, None), "the key gone: back to the start mode (off)");
    // the dipmon sample (ops/tui-go/internal/core/testdata/dip55): DIP55_DUMP=path writes this run's records, with what only a real run
    // writes added by hand: the sender's presend_attempt records and the realized task's records
    if let Some(p) = dump {
        c.pump();
        let mut out = String::new();
        let fills = c.ev("presend_live_fill");
        for (f, (pid, pnl)) in fills.iter().zip([(1u64, 2_000_000i64), (4, -3_000_000)]) {
            out.push_str(&serde_json::json!({"ev": "presend_attempt", "w": f["w"], "n": 1, "mint": f["mint"], "sig": f["sig"], "path": "helius-ps", "client": "JitoLabs", "slot": f["slot"], "deadline": f["slot"], "spend": 57_000_000, "tip": 0,
                "kind": "mh1", "dry": false, "t": f["t"]}).to_string()); out.push('\n');
            let _ = (pid, pnl);
        }
        for r in &c.recs { out.push_str(&r.to_string()); out.push('\n'); }
        for (f, (pid, pnl)) in fills.iter().zip([(1u64, 2_000_000i64), (4, -3_000_000)]) {
            out.push_str(&serde_json::json!({"ev": "presend_live_realized", "w": f["w"], "pid": pid, "mint": f["mint"], "pnl": pnl, "src": "tx", "buys_found": 1, "sells_found": 1, "sells": 1, "kind": "mh1",
                "mh1": {"ag_slot": f["mh1"]["ag_slot"]}, "t": f["t"]}).to_string()); out.push('\n');
        }
        out.push_str(&serde_json::json!({"ev": "run_end", "presend_live": fin}).to_string()); out.push('\n');
        std::fs::write(p, out).unwrap();
    }
}

/// THE SENDER THREAD ITSELF, DRY (every try built, signed and logged, nothing sent): a live MH1 window armed through the real path
/// sends NOTHING before its first armed slot, its first try the moment the slot clock reaches it, then at its own pace; each try is
/// signed for its armed slot (the deadline), on that slot's reference, at MH1's size, on the lane with the lane's tip; the shred stop,
/// the position cap and the mode stop its tries at once; the next armed slot resumes on its own reference
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn dip55_sender_loop_dry() {
    let _g = crate::audit_tests::BH_GLOBALS.lock().unwrap_or_else(|e| e.into_inner());
    // slots far above any real one (the sender's clock is max(the feed's slot, a process-wide one other tests may move))
    const B: u64 = 10_000_000_000;
    let mut c = Ctx::new(&with(&["--presend-live-dry", "--presend-live-mh1-max-per-sec", "20"]));
    assert!(c.p.cfg.dry);
    let key = SigningKey::from_bytes(&[9u8; 32]);
    let user = key.verifying_key().to_bytes();
    let pc: arbx::config::SendPath = toml::from_str("name = \"helius-ps\"\nkind = \"helius\"\nurl = \"http://127.0.0.1:1/fast?swqos_only=true\"\ntip_lamports = 100000\n").unwrap();
    let (paths, _) = send::Paths::new(&[pc], send::PathsOpts::default(), arbx::rec::Rec::off(), false).await.unwrap();
    let mut routes: FxHashMap<String, Vec<RouteP>> = FxHashMap::default();
    routes.insert("default".into(), vec![RouteP { path: paths.list[0].clone(), fast: None, bucket: send::TokenBucket::new(40.0, 10) }]);
    let sc = SCfg { cfg: c.p.cfg.clone(), user, key, guard: GuardEnc { disc: 15, op: 5, acct: false }, routes, handle: tokio::runtime::Handle::current(), fpg: None };
    *BLOCKHASH_CACHE.lock().unwrap() = Some(([3u8; 32], Instant::now(), 1_000));
    // the window: the 10th agent trade at B + 63 arms B + 65 .. B + 66
    let m = c.warm2(1, B);
    c.live();
    c.agent(m, B + 63, 3, true, V0, K0);
    let id = c.wid(&m);
    let (sh, out) = (c.p.sh.clone(), c.p.out.clone());
    let (atx, _arx) = crossbeam_channel::unbounded::<Att>();
    sh.exited.store(false, Ordering::SeqCst);
    let th = { let sh = sh.clone(); std::thread::spawn(move || sender(sh, sc, out, atx)) };
    let msh = c.l().sh.clone();
    let wait = |c: &mut Ctx, what: &str, f: &dyn Fn(&Ctx) -> bool| { let t = Instant::now(); loop { c.pump(); if f(c) { return; } if t.elapsed() > Duration::from_secs(8) { panic!("timed out: {what}: skips {:?}", msh.skips.lock().unwrap()); } std::thread::sleep(Duration::from_millis(5)); } };
    let tries = |c: &Ctx, slot: u64| -> Vec<serde_json::Value> { c.ev("presend_attempt").into_iter().filter(|r| r["w"] == id && r["slot"] == slot).collect() };
    // slot B + 64 (before the first armed slot): 300 ms of sender passes, not one try, not one refusal counted
    c.clock(B + 64);
    std::thread::sleep(Duration::from_millis(300));
    c.pump();
    assert!(c.ev("presend_attempt").is_empty() && msh.skips.lock().unwrap().is_empty() && msh.dry.load(Ordering::Relaxed) == 0, "silent before its first armed slot");
    // slot B + 65: the first try at once, three in the slot's 400 ms at the pace of 3 per slot
    let t0 = Instant::now();
    c.clock(B + 65);
    wait(&mut c, "the first try", &|c| !tries(c, B + 65).is_empty());
    assert!(t0.elapsed() < Duration::from_millis(400), "the first try goes when the slot clock reaches the armed slot: {:?}", t0.elapsed());
    wait(&mut c, "three tries", &|c| tries(c, B + 65).len() >= 3);
    let fr = arbx::presend::fee_rate(95, 30);
    let want = pl::limit_min_out(V0, K0, 57_000_000, fr, 0.3).unwrap();
    for r in tries(&c, B + 65).iter().take(3) {
        assert_eq!((r["kind"].as_str(), r["deadline"].as_u64(), r["spend"].as_u64(), r["min_out"].as_u64(), r["dry"].as_bool(), r["path"].as_str(), r["tip"].as_u64(), r["cu"].as_u64(), r["cu_price"].as_u64()),
            (Some("mh1"), Some(B + 65), Some(57_000_000), Some(want.0), Some(true), Some("helius-ps"), Some(100_000), Some(CU_DEFAULT), Some(1_000)), "{r}");
        assert_eq!((r["mh1"]["armed_slot"].as_u64(), r["mh1"]["ref_vsol"].as_u64(), r["mh1"]["ref_vtok"].as_u64(), r["mh1"]["armed"][0].as_u64()), (Some(B + 65), Some(V0), Some(K0), Some(B + 65)));
        assert!((r["lim"].as_f64().unwrap() / (V0 as f64 / K0 as f64) - 0.7).abs() < 1e-9);
        assert!(r.get("guard").is_none() && r["bytes"].as_u64().unwrap() <= 1232);
    }
    // the pace: tries 1 -> 3 span about two thirds of a slot (2 x 133 ms)
    let ts: Vec<u64> = tries(&c, B + 65).iter().take(3).map(|r| r["t"].as_u64().unwrap()).collect();
    let span = (ts[2] - ts[0]) as f64 / 1e6;
    assert!((150.0..900.0).contains(&span), "3 tries per slot: {span} ms from the first to the third");
    // the T2 counters never saw them
    assert_eq!((sh.sent.load(Ordering::Relaxed), sh.dry.load(Ordering::Relaxed), sh.skips.lock().unwrap().len()), (0, 0, 0));
    // STOP ON THE SHRED (an agent Buy seen for this token in slot B + 65): no more tries for this slot
    c.p.mh1_shred(B + 65, &m1::AgentIx { sell: false, b: 5000, a: 2400, x: 1, mint: Some(m), curve: None });
    std::thread::sleep(Duration::from_millis(30));
    c.pump();
    let n65 = tries(&c, B + 65).len();
    std::thread::sleep(Duration::from_millis(300));
    c.pump();
    assert_eq!(tries(&c, B + 65).len(), n65, "nothing after the stop");
    assert!(msh.skips.lock().unwrap().get("mh1_shred_stop").copied().unwrap_or(0) >= 1);
    // a trade in slot B + 65 moves the NEXT slot's reference; slot B + 66: the tries resume on it, signed for B + 66
    c.tx(B + 65, 7, [0x31; 32], vec![ev(m, [0x31; 32], true, 100_000_000, 45_000_000_000_000, 2_100_000_000, 955_000_000_000_000)]);
    c.clock(B + 66);
    wait(&mut c, "a try in the second armed slot", &|c| !tries(c, B + 66).is_empty());
    let r = &tries(&c, B + 66)[0];
    assert_eq!((r["deadline"].as_u64(), r["mh1"]["ref_vsol"].as_u64(), r["min_out"].as_u64()), (Some(B + 66), Some(2_100_000_000), Some(pl::limit_min_out(2_100_000_000, 955_000_000_000_000, 57_000_000, fr, 0.3).unwrap().0)));
    // THE POSITION CAP and THE MODE stop the tries at once (each counted as its own not-sent reason)
    msh.open_pos.store(1, Ordering::Relaxed);
    wait(&mut c, "the cap", &|_| msh.skips.lock().unwrap().get("mh1_cap_positions").copied().unwrap_or(0) >= 1);
    msh.open_pos.store(0, Ordering::Relaxed);
    c.key(br#"{"mh1": "log"}"#);
    assert!(sh.wins.lock().unwrap().is_empty(), "leaving live took the window from the sender");
    let n = c.ev("presend_attempt").len();
    std::thread::sleep(Duration::from_millis(200));
    c.pump();
    assert_eq!(c.ev("presend_attempt").len(), n);
    assert!(msh.dry.load(Ordering::Relaxed) as usize == n && msh.sent.load(Ordering::Relaxed) == 0, "dry: built, signed, logged, never sent");
    // the sender leaves its loop on the stop
    sh.stop.store(true, Ordering::SeqCst);
    th.join().unwrap();
    assert!(sh.exited.load(Ordering::SeqCst));
    *BLOCKHASH_CACHE.lock().unwrap() = None;
}

// dip64: the MH1 safety fixes' tests (this file's harness)
#[path = "dip64_mh1_tests.rs"]
mod dip64_mh1_tests;
