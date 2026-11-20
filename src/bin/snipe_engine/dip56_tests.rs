// ===================================================================================================================
// dip56 tests: WF1 (src/wf1.rs = the rule, its own tests there against wf1lib.py and the 20 golden vectors; src/toktrack.rs
// = the token state; ps56_wf1.rs = the engine's LOG-ONLY arm kind "wf1"). Declared in pslive.rs.
//   the flags and the control key (off | log; live refused with a record and a line); the preload's refusal cases and the
//   acceptance line; what is fed (tokens seen created, while young); the records on the probe (a trigger on an armed token with
//   its paper, one on a token that is not armed, the hourly counters, run_end); other_kind and ata_ok; WF1 never touches the
//   T2 / RA / PD7 / MH1 state; the bounded queue's drop-and-count; off = dip55 on the recorded tapes; the main loop's cost
// ===================================================================================================================
use super::*;
use super::ps56_wf1::*;
use arbx::dip::{CreateEvent, TradeEvent};
use arbx::wf1 as w1;

const USER: Pk = [0x5Au8; 32];
const S: u64 = 1_000_000_000;
fn args(extra: &[&str]) -> Vec<String> {
    let mut a: Vec<String> = ["snipe_engine", "--dip", "--live", "--presend-shadow", "--presend-live", "--presend-live-routes", "default=helius-ps", "--presend-live-max-fills", "100",
        "--presend-live-fee-budget-sol", "0.1", "--presend-live-size-sol", "0.35"].iter().map(|s| s.to_string()).collect();
    a.extend(extra.iter().map(|s| s.to_string()));
    a
}
fn cfg(extra: &[&str]) -> Result<Option<Cfg>> { Cfg::from_argv(&args(extra), &arbx::presend::Params { whale_pct: 6.0, ..Default::default() }, true, S) }
fn w(i: u8) -> Pk { let mut k = [i; 32]; k[0] = 0xA0; k }
fn now_unix() -> u64 { std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_secs() }

/// a preload file as wf1_preload.py writes it: `list` in rank order, built `built_ago` s ago, its last slot `slot_ago` s ago
fn preload_file(name: &str, list: &[Pk], built_ago: u64, slot_ago: u64, hist_hours: f64) -> String {
    let now = now_unix();
    let on: Vec<serde_json::Value> = list.iter().enumerate().map(|(i, k)| serde_json::json!({"wallet": b58(k), "rank": i + 1, "t": 3.0, "mean": 0.05, "n": 9, "why": "on"})).collect();
    let hist: serde_json::Map<String, serde_json::Value> = list.iter().map(|k| (b58(k), serde_json::json!([[1, 2, 0.1, "abcdefgh", 3], [4, 5, 0.2, "abcdefgh", 6]]))).collect();
    let j = serde_json::json!({"wf1_list": 1, "rule": {"name": "WF1 list v1"}, "built_unix": now - built_ago, "built_pkt": "test", "slot": 471_726_540u64, "slot_unix": now - slot_ago, "hist_hours": hist_hours,
        "on": on, "off": [{"wallet": "x", "why": "t-stat below 1.0"}], "ata": "...", "hist": hist, "src": ["test"]});
    let p = std::env::temp_dir().join(format!("dip56_{}_{}.json", name, std::process::id()));
    std::fs::write(&p, j.to_string()).unwrap();
    p.to_string_lossy().to_string()
}
fn list80() -> Vec<Pk> { (1..=80u8).map(w).collect() }

struct Ctx { p: PsLive, orx: crossbeam_channel::Receiver<Out>, recs: Vec<serde_json::Value>, lines: Vec<String>, n: u64 }
impl Ctx {
    fn new(extra: &[&str]) -> Ctx { let (p, _atx, orx) = PsLive::for_test(cfg(extra).unwrap().unwrap(), USER); let mut c = Ctx { p, orx, recs: Vec::new(), lines: Vec::new(), n: 0 }; c.pump(); c }
    /// WF1 on with a fresh, accepted preload of 80 wallets w(1)..w(80)
    fn on() -> Ctx { let f = preload_file("on", &list80(), 60, 120, 287.5); Ctx::new(&["--presend-live-wf1", "on", "--presend-live-wf1-preload", &f]) }
    fn pump(&mut self) { for o in self.orx.try_iter() { match o { Out::Rec(v) => self.recs.push(v), Out::Line(l) => self.lines.push(l) } } }
    fn ev(&self, k: &str) -> Vec<serde_json::Value> { self.recs.iter().filter(|r| r["ev"] == k).cloned().collect() }
    fn arrival(&mut self, slot: u64, idx: u64, payer: Pk, x: &arbx::feeds::ExecInfo, keys: Vec<Pk>) -> arbx::feeds::Arrival {
        self.n += 1;
        let mut sig = [0u8; 64]; sig[..8].copy_from_slice(&self.n.to_be_bytes()); sig[8] = 0x56;
        let mut k = vec![payer]; k.extend(keys);
        arbx::feeds::Arrival { feed: 0, slot, t_rx: 1_700_000_000_000_000_000 + slot * 400_000_000 + idx * 1_000_000, t_decoded: 0, executed: Some(true),
            tx: arbx::tx::Tx { sig, keys: k, ..Default::default() }, poh: None, raw: arbx::feeds::RawTx::None, exec: Some(Arc::new(x.clone())) }
    }
    /// one executed tx (its account keys: the payer + `keys`)
    fn tx_keys(&mut self, slot: u64, idx: u64, payer: Pk, trades: Vec<TradeEvent>, creates: Vec<CreateEvent>, keys: Vec<Pk>) {
        let x = arbx::feeds::ExecInfo { index: idx, fee: 5_000, ok: true, trades, creates, mayhem: false };
        let a = self.arrival(slot, idx, payer, &x, keys);
        self.p.on_arrival(&a, slot);
        self.p.on_exec(&a, &x, slot, |_: &Pk| None, &|_| false, None);
        self.pump();
    }
    fn tx(&mut self, slot: u64, idx: u64, payer: Pk, trades: Vec<TradeEvent>, creates: Vec<CreateEvent>) { self.tx_keys(slot, idx, payer, trades, creates, Vec::new()) }
    fn clock(&mut self, slot: u64) { self.tx(slot, 900, [0x2F; 32], vec![ev([0x7F; 32], [0x2F; 32], true, 1_000_000, 30_000_000_000, 31 * S, 1_000_000_000_000_000)], vec![]) }
    fn d(&mut self) -> &mut Wf1 { self.p.wf1.as_mut().expect("wf1 on") }
    fn core(&mut self) -> &mut w1::Core { &mut self.d().inline.as_mut().expect("inline").core }
}
fn ev(mint: Pk, user: Pk, buy: bool, sol: u64, tok: u64, vsol: u64, vtok: u64) -> TradeEvent { TradeEvent { mint, sol, tok, buy, user, vsol, vtok, fbps: 95, cbps: 30 } }
fn cr(m: Pk, creator: Pk) -> CreateEvent { CreateEvent { mint: m, bonding_curve: [0x99; 32], user: creator, creator } }
/// a buy of `sol` on a pump curve at `v` -> the trade event (the curve after it)
fn buy(m: Pk, user: Pk, v: &mut u64, sol: u64) -> TradeEvent {
    let k = (w1::K0 / *v as f64) as u64; let nv = *v + sol; let nk = (w1::K0 / nv as f64) as u64; *v = nv;
    ev(m, user, true, sol, k - nk, nv, nk)
}

/// the flags and the control key: off by default; log only; "live" refused with a record and a line; known to the start-up flag check;
/// the filter state and the key line only with the flag
#[test]
fn dip56_flags_key_and_modes() {
    assert_eq!(cfg(&[]).unwrap().unwrap().wf1, Wf1Cfg::off());
    assert!(cfg(&[]).unwrap().unwrap().json().get("wf1").is_none());
    assert_eq!(cfg(&["--presend-live-wf1", "on"]).unwrap().unwrap().wf1, Wf1Cfg { on: true, preload: None });
    assert_eq!(cfg(&["--presend-live-wf1", "on", "--presend-live-wf1-preload", "/root/dip/wf1_preload_r102.json"]).unwrap().unwrap().wf1.preload.as_deref(), Some("/root/dip/wf1_preload_r102.json"));
    for bad in [vec!["--presend-live-wf1", "live"], vec!["--presend-live-wf1"], vec!["--presend-live-wf1-preload", "/x"], vec!["--presend-live-wf1", "off", "--presend-live-wf1-preload", "/x"]] { assert!(cfg(&bad).is_err(), "{bad:?}"); }
    assert!(cfg(&["--presend-live-wf1", "live"]).unwrap_err().to_string().contains("WF1 live is not built"));
    let known = src_flags("\"");
    for f in D56FLAGS { assert!(known.contains(f), "{f} unknown to check_flags"); }
    assert!(check_flags(&args(&["--presend-live-wf1", "on", "--presend-live-wf1-preload", "/root/dip/x.json", "--presend-live-mh1", "on", "--presend-live-predl7", "on"])).is_ok());
    // the key (the other kinds' keys in the same file are not WF1's business)
    assert_eq!((ctl_parse(br#"{"mh1": "live", "predl7": "live"}"#), ctl_parse(br#"{"wf1": "off"}"#), ctl_parse(br#"{"wf1": "log"}"#), ctl_parse(br#"{"wf1": null}"#)), (Ok(None), Ok(Some(Mode::Off)), Ok(Some(Mode::Log)), Ok(None)));
    assert_eq!(ctl_parse(br#"{"wf1": "live"}"#).unwrap_err(), "WF1 live is not built (log only in this build)");
    assert!(ctl_parse(br#"{"wf1": 1}"#).is_err() && ctl_parse(br#"{"wf1": "on"}"#).is_err() && ctl_parse(b"[").is_err());
    // the other readers of the same control file take the key without an error
    assert!(psctl47::ctl47_parse(br#"{"wf1": "log", "rearm_fleet": "log"}"#).is_ok() && ps53_mh1::ctl_parse(br#"{"wf1": "log"}"#) == Ok(None) && ps55_mh1::ctl_parse(br#"{"wf1": "off"}"#, S, 20).unwrap().errs.is_empty());
    // on the probe: nothing without the flag
    let c = Ctx::new(&[]);
    assert!(c.p.wf1.is_none() && !c.p.fs_map().contains_key("wf1") && c.ev("presend_live_wf1_start").is_empty() && !c.lines.iter().any(|l| l.contains("WF1")));
    // with it: log at the start; live refused with a record and a line, the mode stays; off and back
    let mut c = Ctx::on();
    assert_eq!((c.d().mode, c.d().runs, c.p.fs_map()["wf1"].as_str().map(String::from)), (Mode::Log, true, Some("log".into())));
    let st = c.ev("presend_live_wf1_start");
    assert_eq!((st.len(), st[0]["kind"].as_str(), st[0]["mode"].as_str(), st[0]["runs"].as_bool(), st[0]["listed"].as_u64(), st[0]["loaded"]["ok"].as_bool()), (1, Some("wf1"), Some("log"), Some(true), Some(80), Some(true)));
    assert!(c.lines.iter().any(|l| l.starts_with("DIP56 WF1") && l.contains("LOG ONLY")) && c.lines.iter().any(|l| l.contains("wf1 (dip56: off | log; absent = log; live refused)")) == c.p.cfg.ledger_ctl.is_some());
    c.p.wf1_ctl_apply(ctl_parse(br#"{"wf1": "live"}"#), "test"); c.pump();
    let m = c.ev("presend_live_ledger_mode");
    assert_eq!((c.d().mode, m.len(), m[0]["ok"].as_bool(), m[0]["key"].as_str(), m[0]["kept"].as_str(), m[0]["err"].as_str()), (Mode::Log, 1, Some(false), Some("wf1"), Some("log"), Some("WF1 live is not built (log only in this build)")));
    assert!(c.lines.iter().any(|l| l.contains("\"wf1\" REFUSED (WF1 live is not built") && l.ends_with("stays log")));
    c.p.wf1_ctl_apply(ctl_parse(br#"{"wf1": "off"}"#), "test"); c.pump();
    assert_eq!((c.d().mode, c.p.fs_map()["wf1"].as_str().map(String::from)), (Mode::Off, Some("off".into())));
    c.p.wf1_ctl_apply(ctl_parse(br#"{"wf1": "live"}"#), "test"); c.pump();
    assert_eq!(c.d().mode, Mode::Off, "refused from off too: it stays off");
    c.p.wf1_ctl_apply(ctl_parse(b"{}"), "test"); c.pump();
    assert_eq!(c.d().mode, Mode::Log, "absent = log");
    let m = c.ev("presend_live_ledger_mode");
    assert_eq!((m.len(), m[1]["dip56"]["wf1"].as_str(), m[1]["was"]["dip56"]["wf1"].as_str(), m[3]["dip56"]["wf1"].as_str()), (4, Some("off"), Some("log"), Some("log")));
}

/// THE PRELOAD at the start: what stops WF1 for the run (no path, no file, not a WF1 preload, an empty list, built more than 30 h ago),
/// what only marks the run as not accepted (fewer than 60 wallets, under 120 h of history, a last slot older than 30 min), the line
#[test]
fn dip56_preload_cases() {
    let now = now_unix();
    // accepted
    let f = preload_file("ok", &list80(), 60, 120, 287.5);
    let l = load_preload(Some(&f), now);
    assert_eq!((l.list.as_ref().map(|v| v.len()), l.json["ok"].as_bool(), l.json["arm"].as_bool(), l.json["wallets"].as_u64(), l.json["dropped"].as_u64(), l.json["scored"].as_u64()), (Some(80), Some(true), Some(true), Some(80), Some(1), Some(160)));
    assert!(l.line.starts_with("WF1 PRELOAD OK | wallets on 80 | dropped 1 | last slot 471726540 (") && l.line.contains(" PKT) | history 288 h | scored buys 160 from 80 wallets"), "{}", l.line);
    // refused: WF1 does not run
    let empty = preload_file("empty", &[], 60, 120, 287.5);
    let old = preload_file("old", &list80(), 31 * 3600, 31 * 3600, 287.5);
    let foreign = std::env::temp_dir().join(format!("dip56_foreign_{}.json", std::process::id())).to_string_lossy().to_string();
    std::fs::write(&foreign, r#"{"slot": 5, "wallets": []}"#).unwrap();
    let garbage = std::env::temp_dir().join(format!("dip56_garbage_{}.json", std::process::id())).to_string_lossy().to_string();
    std::fs::write(&garbage, "not json at all").unwrap();
    for (p, why) in [(None, "no --presend-live-wf1-preload"), (Some("/nonexistent/wf1.json"), "/nonexistent/wf1.json"), (Some(foreign.as_str()), "wf1_list"), (Some(garbage.as_str()), "bad JSON"), (Some(empty.as_str()), "the list is empty"),
        (Some(old.as_str()), "limit 30 h")] {
        let l = load_preload(p, now);
        assert!(l.list.is_none() && l.line.starts_with("WF1 PRELOAD REFUSED (") && l.line.contains(why) && l.line.contains("does NOT run"), "{why}: {}", l.line);
        assert!(l.json["arm"] == false && l.json["ok"] == false);
    }
    // loaded, not accepted: WF1 logs with it, the start record says ok false
    for (f, why) in [(preload_file("few", &list80()[..40], 60, 120, 287.5), "40 wallets on (accept >= 60)"), (preload_file("young", &list80(), 60, 120, 96.0), "history 96 h (accept >= 120)"),
        (preload_file("stale", &list80(), 60, 45 * 60, 287.5), "last slot 45 min before the start (accept <= 30)")] {
        let l = load_preload(Some(&f), now);
        assert!(l.list.is_some() && l.line.starts_with(&format!("WF1 PRELOAD LOADED, NOT ACCEPTED ({why})")), "{}", l.line);
        assert_eq!((l.json["arm"].as_bool(), l.json["ok"].as_bool()), (Some(true), Some(false)));
    }
    // a list longer than 80: the first 80 are used
    let l = load_preload(Some(&preload_file("long", &(1..=100u8).map(w).collect::<Vec<_>>(), 60, 120, 287.5)), now);
    assert!(l.line.contains("wallets on 100") && l.line.contains("the first 80 are used") && l.json["used"] == 80);
    // on the probe: a refused preload = WF1 on but not running: nothing fed, no record, the engine runs
    let mut c = Ctx::new(&["--presend-live-wf1", "on", "--presend-live-wf1-preload", &old]);
    assert_eq!((c.d().runs, c.ev("presend_live_wf1_start")[0]["runs"].as_bool()), (false, Some(false)));
    assert!(c.lines.iter().any(|l| l.starts_with("WF1 PRELOAD REFUSED (")));
    let m = [0x21u8; 32];
    c.tx(1000, 1, w(200), vec![], vec![cr(m, w(200))]);
    let mut v = 30 * S;
    let e = buy(m, w(1), &mut v, 6 * S); c.tx(1001, 1, w(1), vec![e], vec![]);
    assert_eq!((c.d().fed, c.d().tokens()), (0, 0));
    assert!(c.p.status().contains("WF1 NOT RUNNING (preload refused)"));
    let fin = c.p.finish(1010, None);
    assert_eq!((fin["wf1"]["runs"].as_bool(), fin["wf1"]["totals"].is_null()), (Some(false), true));
    // the line of an accepted preload on the probe
    let c = Ctx::on();
    assert!(c.lines.iter().any(|l| l.starts_with("WF1 PRELOAD OK | wallets on 80")));
}

/// WHAT IS FED AND THE RECORDS: only tokens seen created, while young; a listed wallet's trigger on an armed token gets its record
/// with the paper rows when the exit is on the tape, one on a token that is not armed at once; other_kind and ata_ok; the hourly
/// record and run_end; nothing of WF1 in the T2 / RA / PD7 / MH1 state; mode off feeds nothing; the queue drops and counts
#[test]
fn dip56_feed_records_and_totals() {
    let mut c = Ctx::on();
    let (m, cold, plain) = ([0x31u8; 32], [0x32u8; 32], [0x33u8; 32]);
    // `cold` was created before the run: never followed
    let mut vc = 40 * S;
    let e = buy(cold, w(1), &mut vc, 2 * S); c.tx(999, 1, w(1), vec![e], vec![]);
    assert_eq!((c.d().fed, c.d().tokens()), (0, 0), "a token never seen created is not fed");
    c.tx(1000, 1, w(200), vec![], vec![cr(m, w(200)), cr(plain, w(201))]);
    assert_eq!(c.d().tokens(), 2);
    // slot 1001: m goes to 42 SOL (a 6 SOL and a 6 SOL buy); slot 1002 nothing; a zero-token event is not a trade
    let mut v = 30 * S;
    let (a, b) = (buy(m, w(150), &mut v, 6 * S), buy(m, w(151), &mut v, 6 * S));
    c.tx(1001, 1, w(150), vec![a, b, ev(m, w(152), true, 5, 0, v, 1)], vec![]);
    assert_eq!(c.d().fed, 2);
    // slot 1003 (age 3): A1 holds (42 SOL, 12 SOL bought, last trade 2 slots ago). Rank 7 buys 1 SOL at idx 10: THE trigger.
    // The tx carries the buyer's associated Token-2022 account; our T2 window is (as if) armed on the token
    c.clock(1003);
    assert!(c.core().is_armed(&m, 1003));
    c.p.armed.insert(m, 4242);
    let ata = arbx::pda::ata(&w(7), &m, &arbx::pda::TOKEN_2022);
    let e = buy(m, w(7), &mut v, S);
    let tok7 = e.tok;
    c.tx_keys(1003, 10, w(7), vec![e], vec![], vec![[9; 32], ata, m]);
    c.p.armed.remove(&m);
    assert_eq!((c.d().hot, c.core().papers_open()), (1, 1));
    // a follower inside +15, the exit two slots later
    let e2 = buy(m, w(153), &mut v, S / 2); c.tx(1003, 20, w(153), vec![e2], vec![]);
    let e3 = buy(m, w(154), &mut v, 2 * S); c.tx(1004, 5, w(154), vec![e3], vec![]);
    assert!(c.ev("presend_live_wf1_trig").is_empty(), "the paper waits for its exit");
    // a listed wallet (rank 9) on `plain` (30 SOL: under the 33 SOL floor, not even a candidate), then on m while not armed there
    let mut vp = 30 * S;
    let e = buy(plain, w(9), &mut vp, S); c.tx(1004, 6, w(9), vec![e], vec![]);
    c.clock(1005); c.clock(1006);
    c.clock(1007);
    let t = c.ev("presend_live_wf1_trig");
    assert_eq!(t.len(), 1, "{t:?}");
    let r = &t[0];
    assert_eq!((r["kind"].as_str(), r["slot"].as_u64(), r["idx"].as_u64(), r["mint"].as_str(), r["wallet"].as_str(), r["rank"].as_u64(), r["sol"].as_u64()), (Some("wf1"), Some(1003), Some(10), Some(b58(&m).as_str()), Some(b58(&w(7)).as_str()), Some(7), Some(S)));
    assert_eq!((r["armed"].as_u64(), r["capped"].as_u64(), r["armed_since"].as_u64(), r["age"].as_u64(), r["curve_slot_start"].as_u64(), r["B"].as_u64(), r["bought100"].as_u64(), r["dt"].as_u64(), r["sb15"].as_u64()),
        (Some(1), Some(0), Some(1003), Some(3), Some(42 * S), Some(43 * S), Some(12 * S), Some(2), Some(2)));
    assert_eq!((r["held_before"].as_i64(), r["held_after"].as_u64(), r["T"].as_u64(), r["other_kind"].as_str(), r["ata_ok"].as_u64(), r["open_pos"].as_u64(), r["wallet_n"].as_u64(), r["band15"].as_str()),
        (Some(0), Some(tok7), Some((0.989e9 / ((43e9f64).powi(2) / w1::K0)) as u64), Some("t2"), Some(1), Some(0), Some(1), Some("in")));
    // nobody was active before: the wallet's place is its rank (7): in the first 10, not the first 5; the engine is not warm yet
    assert_eq!((r["pos_active15"].as_u64(), r["cov3"].as_u64(), r["cov5"].as_u64(), r["cov10"].as_u64(), r["active_warm"].as_u64()), (Some(7), Some(0), Some(0), Some(1), Some(0)));
    let rows = r["rows"].as_array().unwrap();
    assert_eq!(rows.iter().map(|x| x["row"].as_i64().unwrap()).collect::<Vec<_>>(), vec![5, 15, 30, 60, -1]);
    assert_eq!(rows.iter().map(|x| (x["curve_at_row"].as_u64().unwrap(), x["fillable"].as_u64().unwrap())).collect::<Vec<_>>(), vec![(43 * S, 1), (43 * S + S / 2, 1), (43 * S + S / 2, 1), (43 * S + S / 2, 1), (45 * S + S / 2, 1)]);
    assert!(rows[1]["paper_035"].as_i64().unwrap() > 0 && rows[1]["paper_05"].as_i64().unwrap() > rows[1]["paper_035"].as_i64().unwrap(), "2 SOL bought behind us at +15: {:?}", rows[1]);
    assert!(rows[1].get("f08").is_none());
    // a trigger on a token that is NOT armed (m at slot 1020: last trade 13 slots ago): written at once, armed 0, no rows; no ATA in the tx
    c.clock(1020);
    let e = buy(m, w(3), &mut v, S); c.tx(1020, 4, w(3), vec![e], vec![]);
    let t = c.ev("presend_live_wf1_trig");
    assert_eq!((t.len(), t[1]["armed"].as_u64(), t[1]["rows"].is_null(), t[1]["rank"].as_u64(), t[1]["ata_ok"].as_u64(), t[1]["other_kind"].is_null(), t[1]["dt"].as_u64(), t[1]["pos_active15"].as_u64()),
        (2, Some(0), true, Some(3), Some(0), true, Some(16), Some(4)), "rank 7 was active (its buy at 1003): rank 3 stands behind it: {:?}", t[1]);
    // the status line's part; nothing of WF1 anywhere else
    let st = c.p.status();
    assert!(st.contains("WF1 LOG (paper only): list 80 | tokens followed 2") && st.contains("triggers armed 1 capped 0 not armed 1") && st.contains("paper +15: 0.35 SOL 1 fills"), "{st}");
    assert_eq!((c.p.st.armed, c.p.st.fills, c.p.sh.sent.load(Ordering::Relaxed), c.p.wins.len(), c.p.armed.len(), c.p.pos.len()), (0, 0, 0, 0, 0, 0));
    assert!(c.ev("presend_attempt").is_empty() && c.ev("presend_live_arm").is_empty() && c.p.sh.wins.lock().unwrap().is_empty(), "WF1 never arms a window, never sends");
    // mode off: nothing is fed; back to log: fed again
    let fed = c.d().fed;
    c.p.wf1_ctl_apply(Ok(Some(Mode::Off)), "test");
    let e = buy(m, w(155), &mut v, S / 10); c.tx(1021, 1, w(155), vec![e], vec![]);
    assert_eq!(c.d().fed, fed);
    c.p.wf1_ctl_apply(Ok(None), "test");
    let e = buy(m, w(155), &mut v, S / 10); c.tx(1022, 1, w(155), vec![e], vec![]);
    assert_eq!(c.d().fed, fed + 1);
    // the token ages out of the followed set (412 slots after its create): its trades are not fed any more
    c.clock(1413);
    assert_eq!(c.d().tokens(), 0);
    let e = buy(m, w(155), &mut v, S / 10); c.tx(1413, 1, w(155), vec![e], vec![]);
    assert_eq!(c.d().fed, fed + 1);
    // run_end: the totals (SPEC 8.2) and the last hour's record
    let fin = c.p.finish(1420, None); c.pump();
    let f = &fin["wf1"];
    let tot = &f["totals"];
    assert_eq!((f["kind"].as_str(), f["mode"].as_str(), f["runs"].as_bool(), f["listed"].as_u64(), f["dropped"].as_u64(), f["listed_buys_seen"].as_u64()), (Some("wf1"), Some("log"), Some(true), Some(80), Some(0), Some(3)));
    assert_eq!((tot["trig_armed"].as_u64(), tot["trig_unarmed"].as_u64(), tot["trig_capped"].as_u64(), tot["candidates_listed"].as_u64(), tot["band15"]["in"].as_u64(), tot["records"].as_u64()), (Some(1), Some(1), Some(0), Some(2), Some(1), Some(2)));
    // m was armed in slots 1003..1007 and, after the trades of 1020 and 1022, in 1021..1025 (last trade <= 3 slots ago): 10 token-slots,
    // 30 would-send tries, 153,300 lamports
    assert_eq!((tot["armed_slots"].as_u64(), tot["tries"].as_u64(), tot["bill"].as_u64(), tot["at_once"]["max"].as_u64(), tot["at_once"]["cap_cut_slots"].as_u64(), tot["tries_per_slot"].as_u64()), (Some(10), Some(30), Some(153_300), Some(1), Some(0), Some(3)));
    let r15 = &tot["rows"][1];
    assert_eq!((r15["row"].as_u64(), r15["fills_035"].as_u64(), r15["sum_035"].as_i64(), r15["fills_05"].as_u64()), (Some(15), Some(1), rows[1]["paper_035"].as_i64(), Some(1)));
    assert_eq!(r15["net_035"].as_i64().unwrap(), rows[1]["paper_035"].as_i64().unwrap() - 2_100_000 - 153_300, "net = sum - 0.0021 SOL per fill - the tries' bill");
    assert_eq!((tot["cov"]["n10"].as_u64(), tot["cov"]["n5"].as_u64(), tot["cov"]["cov10"].as_f64()), (Some(1), Some(0), Some(1.0)));
    let h = c.ev("presend_live_wf1_hour");
    assert_eq!((h.len(), h[0]["kind"].as_str(), h[0]["trig_armed"].as_u64(), h[0]["armed_slots"].as_u64()), (1, Some("wf1"), Some(1), Some(10)));
    // every WF1 record says its kind; none went through the filters' input
    assert!(c.recs.iter().filter(|r| r["ev"].as_str().is_some_and(|e| e.contains("wf1"))).all(|r| r["kind"] == "wf1"));
    // the dipmon sample (ops/tui-go/internal/core/testdata/dip56): DIP56_DUMP=path writes this run's records and its run_end
    if let Ok(p) = std::env::var("DIP56_DUMP") {
        let mut out = String::new();
        for r in &c.recs { out.push_str(&r.to_string()); out.push('\n'); }
        out.push_str(&serde_json::json!({"ev": "run_end", "presend_live": fin}).to_string()); out.push('\n');
        std::fs::write(p, out).unwrap();
    }
    // THE QUEUE: full -> dropped and counted, never a wait
    let mut c = Ctx::on();
    let _rx = c.d().test_stuck_queue(2);
    let t0 = Instant::now();
    c.tx(2000, 1, w(200), vec![], vec![cr(m, w(200))]);
    let mut v = 30 * S;
    for i in 0..10u64 { let e = buy(m, w(150), &mut v, S / 10); c.tx(2001, i, w(150), vec![e], vec![]); }
    assert!(c.d().dropped >= 10 && t0.elapsed() < Duration::from_secs(2), "dropped {} (a clock, a create, a clock and 10 trades into a queue of 2)", c.d().dropped);
}

/// OFF = dip55, and WF1 ON leaves the other kinds alone, on the recorded tapes: the goldens' passes with WF1 on (a list of wallets
/// that are not on the tape) give the no-flag run's records and lines once WF1's own are taken out; with the flag off there is no
/// WF1 record, line, key or state at all
#[test]
fn dip56_off_is_dip55() {
    let _acct = ACCT_TESTS.lock().unwrap_or_else(|e| e.into_inner());
    arbx::feeds::own_fail_watch(USER);
    let rt = tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap();
    let _g = rt.enter();
    let f = preload_file("gold", &list80(), 60, 120, 287.5);
    let on = ["--presend-live-wf1", "on", "--presend-live-wf1-preload", f.as_str()];
    // (a base58 address can hold "wf1" or "WF1": only what WF1 itself writes counts)
    let is_wf1 = |l: &str| l.starts_with("DIP56 WF1") || l.starts_with("WF1 PRELOAD") || l.contains(" WF1 ") || l.contains("presend_live_wf1") || l.contains("\"wf1\"") || l.contains(", wf1 (dip56");
    let strip = |l: &str| -> Option<String> {
        let (tag, body) = l.split_at(2.min(l.len()));
        if tag != "R " && tag != "F " { return (!is_wf1(l)).then(|| l.to_string()); }
        let Ok(mut v) = serde_json::from_str::<serde_json::Value>(body) else { return Some(l.to_string()) };
        if v["ev"].as_str().is_some_and(|e| e.starts_with("presend_live_wf1")) { return None; }
        fn deep(v: &mut serde_json::Value) {
            match v { serde_json::Value::Object(o) => { o.remove("wf1"); o.remove("fh"); for x in o.values_mut() { deep(x); } } serde_json::Value::Array(a) => a.iter_mut().for_each(deep), _ => {} }
        }
        deep(&mut v);
        Some(format!("{tag}{v}"))
    };
    let mut n = 0;
    for (tag, fe) in [(1u8, 7u64), (3, 0)] {
        let Some(base) = dip26_tests::golden_pass(tag, &[], arbx::presend::Params::default(), fe) else { panic!("testdata/presend_parity.json is missing") };
        // the flag off: not one WF1 line or record (the base IS dip55's run: the same code path, `wf1` None)
        assert!(!base.iter().any(|l| is_wf1(l)), "pass {tag}: a WF1 trace without the flag");
        let with = dip26_tests::golden_pass(tag, &on, arbx::presend::Params::default(), fe).unwrap();
        assert!(with.iter().any(|l| l.contains("presend_live_wf1_start")) && with.iter().any(|l| l.contains("WF1 PRELOAD OK")), "pass {tag}: WF1 ran");
        let (a, b): (Vec<String>, Vec<String>) = (base.iter().filter_map(|l| strip(l)).collect(), with.iter().filter_map(|l| strip(l)).collect());
        assert_eq!(a.len(), b.len(), "pass {tag}");
        for (x, y) in a.iter().zip(&b) { assert_eq!(x, y, "pass {tag}"); }
        n += a.len();
    }
    assert!(n > 100, "the tapes give records to compare: {n}");
    let mut c = Ctx::new(&[]);
    assert!(c.p.wf1.is_none() && !c.p.fs_map().contains_key("wf1") && !c.p.status().contains("WF1"));
}

/// THE MAIN LOOP'S COST: on_arrival + on_exec over the same stream with WF1 off and on. The rule runs on its thread in a run; here a
/// thread drains the queue and drops the messages, so what is timed is exactly what the main loop pays: the set lookup per trade and
/// the try_send for a followed token's trade. Also the engine's own decision-time figure (the status line's "loop us p50 / p99").
/// Printed; the bound is loose (a shared test host)
#[test]
fn dip56_main_loop_cost() {
    let f = preload_file("cost", &list80(), 60, 120, 287.5);
    let run = |on: bool| -> (f64, f32, f32) {
        let mut c = if on { Ctx::new(&["--presend-live-wf1", "on", "--presend-live-wf1-preload", &f]) } else { Ctx::new(&[]) };
        // the wf1 thread's side of the queue: the real thread's polling loop, the messages thrown away
        if on { let rx = c.d().test_stuck_queue(65_536); std::thread::spawn(move || poll_loop(rx, |_| true)); }
        // 12 tokens: 8 created in the run (followed), 4 never seen created; 60% of the trades on followed tokens
        for k in 0..8u8 { c.tx(999, k as u64, [0xC1; 32], vec![], vec![cr([0x40 + k; 32], [0xC1; 32])]); }
        let x: Vec<(arbx::feeds::Arrival, arbx::feeds::ExecInfo)> = (0..40_000u64).map(|i| {
            let m = if i % 10 < 6 { [0x40 + (i % 8) as u8; 32] } else { [0x60 + (i % 4) as u8; 32] };
            let xi = arbx::feeds::ExecInfo { index: i % 900, fee: 5_000, ok: true, trades: vec![ev(m, [0xB0 + (i % 7) as u8; 32], i % 3 != 0, S / 100, 300_000_000_000, 31 * S, 1_040_000_000_000_000)], creates: vec![], mayhem: false };
            (c.arrival(1000 + i / 300, i % 900, [0xB0; 32], &xi, Vec::new()), xi)
        }).collect();
        let t0 = Instant::now();
        for (a, xi) in &x { c.p.on_arrival(a, a.slot); c.p.on_exec(a, xi, a.slot, |_: &Pk| None, &|_| false, None); }
        let ns = t0.elapsed().as_nanos() as f64 / x.len() as f64;
        if on { let (fed, dropped) = (c.d().fed, c.d().dropped); assert!(fed >= 23_000 && dropped == 0, "fed {fed} dropped {dropped}"); }
        let (p50, p99) = c.p.st.us.pct();
        (ns, p50, p99)
    };
    let (mut off, mut on) = ((f64::MAX, 0f32, 0f32), (f64::MAX, 0f32, 0f32));
    for _ in 0..5 { let a = run(false); if a.0 < off.0 { off = a; } let b = run(true); if b.0 < on.0 { on = b; } }
    eprintln!("dip56 WF1 main-loop cost: on_arrival + on_exec per tx {:.0} ns with WF1 off, {:.0} ns with WF1 on = {:+.0} ns per tx | the engine's loop time (status line) p50 / p99: off {:.2} / {:.2} us, on {:.2} / {:.2} us",
        off.0, on.0, on.0 - off.0, off.1, off.2, on.1, on.2);
    assert!(on.0 - off.0 < 2_000.0, "WF1 adds {:.0} ns per executed tx to the main loop", on.0 - off.0);
}
