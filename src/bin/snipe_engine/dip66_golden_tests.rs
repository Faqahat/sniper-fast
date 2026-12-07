// =====================================================================================================================
// dip66 GOLDEN FIXTURE (7 Dec 2026; written BEFORE any MH3 code, on the dip64d engine ee01a936): what the MH2-R arm sends, records,
// prints and asks of the chain over two scripted runs (log: triggers + paper; live: fires, landings, fills, the three exits, a sweep,
// the wallet ledger, a budget trip), so dip66 (the MH3-O arm in the same struct) can prove that with "mh3" ABSENT or "off" every
// transaction (signed bytes), every record, every line and every chain command of MH2 is byte-identical to dip64d.
// testdata/dip66/golden_mh2.json holds them. Clock fields (now_ns / Instant based) are taken out before the compare (GOLD_CLOCK).
//
// Regenerate ONLY on the dip64d commit (never to make a later part pass): DIP66_GOLDEN_WRITE=1 cargo test ... dip66_golden
// =====================================================================================================================
use super::*;
use super::super::mh2run;
use arbx::dip::TradeEvent;

const GOLD_WRITE: &str = "DIP66_GOLDEN_WRITE";
const USER: Pk = [0x5Au8; 32];
const BH: [u8; 32] = [0x6B; 32];
const S: u64 = 1_000_000_000;
const T0: u64 = 488_000_000;
/// the record fields that read the wall clock (now_ns, Instant): not part of the compare
const GOLD_CLOCK: [&str; 15] = ["t", "t_send", "decision_us", "write_us", "bh_age_ms", "ms", "ms_send_to_seen", "held_s", "exit_t", "hour_utc", "day", "ctl_hist", "s", "leader", "client"];

fn key() -> Arc<SigningKey> { Arc::new(SigningKey::from_bytes(&[0x66; 32])) }
fn agent_user() -> Pk { m1::pk(m1::AGENT_USER).unwrap() }
fn agent_signer() -> Pk { m1::pk(m1::AGENT_SIGNER).unwrap() }
fn mint(k: u8) -> Pk { let mut m = [k; 32]; m[30] = 0x66; m[31] = 0x66; m }
fn lane(n: &str, tip: Option<u64>) -> LaneT { LaneT { name: n.into(), tip: tip.map(|t| ([n.as_bytes()[0]; 32], t)), path: None } }
fn recipe3() -> Recipe {
    Recipe { name: "mh2_r3".into(), file: 0xABCD, cu_limit: 100_000, cu_price: 400_000, deadline_slots: 1, lanes: vec![lane("helius-swqos", Some(100_000)), lane("astralane", Some(10_000)), lane("staked-rpc", None)], dropped: Vec::new() }
}
fn hex(b: &[u8]) -> String { b.iter().map(|x| format!("{x:02x}")).collect() }

struct Tk { mint: Pk, res: m1::Res }
impl Tk {
    fn agent(&mut self, buy: bool, b: u16) -> TradeEvent {
        let (post, sol, tok, _) = m1::predict(&self.res, buy, b).unwrap();
        self.res = post;
        TradeEvent { mint: self.mint, sol: sol as u64, tok: tok as u64, buy, user: agent_user(), vsol: post.v as u64, vtok: post.k as u64, fbps: 95, cbps: 30 }
    }
    fn other(&mut self, user: Pk, buy: bool, amt: f64) -> TradeEvent {
        let (post, x) = if buy { self.res.after_buy(amt) } else { self.res.after_sell(amt) };
        let (sol, tok) = if buy { (amt, x) } else { (x, amt) };
        self.res = post;
        TradeEvent { mint: self.mint, sol: sol as u64, tok: tok as u64, buy, user, vsol: post.v as u64, vtok: post.k as u64, fbps: 95, cbps: 30 }
    }
}

/// the scripted run's harness (the same calls as dip64_mh2_tests' H; its own signature marker 0x66 and mints)
pub(super) struct G { pub m: Mh2, n: u64, extra: serde_json::Value, pub cmds: Vec<String> }
impl G {
    /// `extra`: keys merged into every control-file write (dip66: {"mh3": "off"} must change nothing)
    fn make(keys: &str, extra: &serde_json::Value, recipe: Option<Recipe>) -> G {
        let mut m = Mh2::test(S, USER, key());
        m.test_bh = Some(BH);
        m.test_recipe = recipe;
        let mut g = G { m, n: 0, extra: extra.clone(), cmds: Vec::new() };
        g.apply("{}");
        g.apply(keys);
        g
    }
    fn apply(&mut self, keys: &str) {
        let mut v: serde_json::Value = serde_json::from_str(keys).unwrap();
        if let (Some(o), Some(x)) = (v.as_object_mut(), self.extra.as_object()) { for (k, val) in x { o.insert(k.clone(), val.clone()); } }
        self.m.apply(&v.to_string());
    }
    fn sig(&mut self) -> [u8; 64] { self.n += 1; let mut s = [0u8; 64]; s[..8].copy_from_slice(&self.n.to_be_bytes()); s[8] = 0x66; s[9] = 0x66; s }
    fn exec_sig(&mut self, slot: u64, idx: u64, payer: Pk, sig: [u8; 64], trades: Vec<TradeEvent>) {
        let x = Arc::new(arbx::feeds::ExecInfo { index: idx, fee: 5_100, ok: true, trades, creates: Vec::new(), mayhem: false });
        let a = arbx::feeds::Arrival { feed: 0, slot, t_rx: 1_700_000_000_000_000_000 + slot * 214_500_000 + idx * 300_000, t_decoded: 0, executed: Some(true),
            tx: arbx::tx::Tx { sig, keys: vec![payer], ..Default::default() }, poh: None, raw: arbx::feeds::RawTx::None, exec: Some(x) };
        self.m.on_arrival(&a, &|_| None);
    }
    fn exec(&mut self, slot: u64, idx: u64, payer: Pk, trades: Vec<TradeEvent>) -> [u8; 64] { let s = self.sig(); self.exec_sig(slot, idx, payer, s, trades); s }
    fn shred(&mut self, slot: u64, m: Pk, sell: bool, b: u16) -> [u8; 64] {
        let s = self.sig();
        self.m.on_arrival(&mh2run::agent_shred_arrival(slot, 1_700_000_000_000_000_000 + slot * 214_500_000, s, m, sell, b), &|_| None);
        s
    }
    fn agent(&mut self, t: &mut Tk, slot: u64, idx: u64, buy: bool, b: u16) -> [u8; 64] {
        let s = self.shred(slot, t.mint, !buy, b);
        let e = t.agent(buy, b);
        self.exec_sig(slot, idx, agent_signer(), s, vec![e]);
        s
    }
    fn fail(&mut self, slot: u64, idx: u64, sig: [u8; 64], ix: u8, code: u32, fee: u64) {
        let c = code.to_le_bytes();
        arbx::feeds::own_fail_note(&sig, Some(&USER[..]), slot, idx, fee, &[8, 0, 0, 0, ix, 25, 0, 0, 0, c[0], c[1], c[2], c[3]]);
        let a = arbx::feeds::Arrival { feed: 0, slot, t_rx: 1_700_000_000_000_000_000 + slot * 214_500_000 + idx * 300_000, t_decoded: 0, executed: Some(false),
            tx: arbx::tx::Tx { sig, keys: vec![USER], ..Default::default() }, poh: None, raw: arbx::feeds::RawTx::None, exec: None };
        self.m.on_arrival(&a, &|_| None);
    }
    fn token(&mut self, k: u8, s0: u64) -> Tk {
        let mut t = Tk { mint: mint(k), res: m1::Res { v: 1.2e9, k: 9e14, r: 1.08e9 } };
        self.m.core.preload(t.mint, mh2::Book::new(t.res, true, s0 - 900, s0 - 1, 20, s0 - 3));
        let (a, b) = (t.other([0x41; 32], true, 2e6), t.other([0x42; 32], true, 2e6));
        self.exec(s0, 1, [0x41; 32], vec![a]);
        self.exec(s0, 2, [0x42; 32], vec![b]);
        t
    }
    fn sent_sigs(&self) -> Vec<[u8; 64]> { self.m.sent.iter().map(|x| { let mut s = [0u8; 64]; s.copy_from_slice(&x.1[1..65]); s }).collect() }
    /// the chain work queued so far (Debug text) is kept for the compare, then dropped from the arm's queue
    fn cmds(&mut self) -> Vec<Cmd> { let c = self.m.test_take_cmds(); for x in &c { self.cmds.push(format!("{x:?}")); } c }
    fn fill(&mut self, t: &mut Tk, slot: u64, c: usize, behind: u64) -> u64 {
        let n0 = self.m.sent.len();
        self.agent(t, slot, 100, false, 6000);
        let sigs: Vec<[u8; 64]> = self.sent_sigs()[n0..].to_vec();
        assert_eq!(sigs.len(), 3);
        let size = self.m.test_ev("mh2_fire").last().unwrap()["size"].as_u64().unwrap();
        let e = t.other(USER, true, size as f64 / 1.0125);
        let tok = e.tok;
        self.exec_sig(slot, 101 + behind, USER, sigs[c], vec![e]);
        let mut i = 0;
        for (j, s) in sigs.iter().enumerate() { if j != c { i += 1; self.fail(slot, 101 + behind + i, *s, 3, 0, 45_000); } }
        tok
    }
    fn id_of(&self, m: &Pk) -> u64 { self.m.test_pos(m).unwrap().0 }
    /// everything the arm produced: records (clock fields out), lines, sent transactions, chain commands
    fn out(&mut self) -> serde_json::Value {
        self.cmds();
        fn strip(v: &mut serde_json::Value) {
            match v {
                serde_json::Value::Object(o) => { for k in GOLD_CLOCK { o.remove(k); } for x in o.values_mut() { strip(x); } }
                serde_json::Value::Array(a) => { for x in a { strip(x); } }
                _ => {}
            }
        }
        let mut recs = self.m.recs.clone();
        for r in recs.iter_mut() { strip(r); }
        serde_json::json!({"recs": recs, "lines": self.m.lines, "sent": self.m.sent.iter().map(|(l, raw)| serde_json::json!([l, hex(raw)])).collect::<Vec<_>>(), "cmds": self.cmds})
    }
}

/// THE LOG RUN: triggers (shred sight, exec only, paper_open), executions, the paper rows, another wallet's dumps, the status, run_end
pub(super) fn scenario_log(extra: &serde_json::Value) -> serde_json::Value {
    let mut g = G::make(r#"{"mh2": "log"}"#, extra, None);
    let mut t = g.token(1, T0);
    let mut t2 = g.token(2, T0);
    g.agent(&mut t2, T0 + 1, 50, false, 8000);
    let sg = g.shred(T0 + 1, t.mint, true, 6000);
    let e = t.agent(false, 6000);
    g.exec_sig(T0 + 1, 100, agent_signer(), sg, vec![e]);
    g.exec(T0 + 1, 104, [0x47; 32], vec![t.other([0x47; 32], true, 2e7)]);
    g.exec(T0 + 1, 140, [0x48; 32], vec![t.other([0x48; 32], true, 6e8)]);
    // another wallet's big single sell (a >= 35% dump) on token 2 and token 1: a plain trade for MH2
    let k2 = t2.res.k;
    g.exec(T0 + 2, 7, [0x49; 32], vec![t2.other([0x49; 32], false, k2 * 0.5)]);
    g.exec(T0 + 2, 9, [0x41; 32], vec![t.other([0x41; 32], true, 2e6)]);
    g.shred(T0 + 3, t.mint, true, 5000);
    g.agent(&mut t, T0 + 4, 20, true, 5000);
    let k1 = t.res.k;
    g.exec(T0 + 5, 30, [0x4A; 32], vec![t.other([0x4A; 32], false, k1 * 0.6)]);
    let mut t3 = g.token(3, T0 + 4);
    let e3 = t3.agent(false, 6000);
    g.exec(T0 + 5, 60, agent_signer(), vec![e3]);
    for s in [T0 + 10, T0 + 20, T0 + 30, T0 + 40] { g.m.tick(s); }
    let st = g.m.status();
    g.m.lines.push(st);
    let end = g.m.finish();
    let mut o = g.out();
    o["run_end_mh2"] = end.map(|mut j| { if let Some(x) = j.as_object_mut() { for k in GOLD_CLOCK { x.remove(k); } } j }).unwrap_or(serde_json::Value::Null);
    o
}

/// THE LIVE RUN: fills (two lanes), the tp exit at shred sight, the timer exit, the reserve exit, a 6042 / deadline / unseen fire and its
/// sweep, the sells and the wallet deltas, a dump by another wallet while held, max_fills back to log, the status, run_end
pub(super) fn scenario_live(extra: &serde_json::Value) -> serde_json::Value {
    let mut g = G::make(r#"{"mh2": "live", "mh2_max_fills": 4}"#, extra, Some(recipe3()));
    // 1. a fill 5 tx behind; the agent's buy two slots later at shred sight: tp; sold; the wallet deltas
    let mut t = g.token(1, T0);
    let tok = g.fill(&mut t, T0 + 1, 0, 5);
    // another wallet sells 40% of the pool while we hold (MH3 would see a dump; MH2: a trade)
    let kk = t.res.k;
    g.exec(T0 + 2, 3, [0x4B; 32], vec![t.other([0x4B; 32], false, kk * 0.4)]);
    let sg = g.shred(T0 + 3, t.mint, false, 2000);
    let id = g.id_of(&t.mint);
    g.cmds();
    let e = t.agent(true, 2000);
    g.exec_sig(T0 + 3, 40, agent_signer(), sg, vec![e]);
    let es = t.other(USER, false, tok as f64);
    g.exec(T0 + 3, 95, USER, vec![es]);
    g.m.on_msg(Up::Sold { mint: t.mint, id, out: SellOut { sold_at: Some(T0 + 4), sigs: vec![("SELLA".into(), true, 0)], last: None, attempts: 1, last_qty: (0, true), first_send_us: None } });
    g.cmds();
    g.m.on_msg(Up::Deltas { mint: t.mint, id, buy: Some((-59_210_580, 45_000, true)), sells: vec![("SELLA".into(), Some((65_500_000, 50_000, true)))], close: None });
    // 2. a fill 40 tx behind on copy 1; the timer; two sells (one failed)
    let mut t2 = g.token(2, T0 + 30);
    g.fill(&mut t2, T0 + 31, 1, 40);
    let id2 = g.id_of(&t2.mint);
    g.m.tick(T0 + 31 + 23);
    g.cmds();
    g.m.on_msg(Up::Sold { mint: t2.mint, id: id2, out: SellOut { sold_at: Some(T0 + 60), sigs: vec![("F1".into(), true, 0), ("S2".into(), true, 0)], last: None, attempts: 2, last_qty: (0, true), first_send_us: None } });
    g.cmds();
    g.m.on_msg(Up::Deltas { mint: t2.mint, id: id2, buy: None, sells: vec![("F1".into(), Some((-50_000, 50_000, false))), ("S2".into(), Some((40_000_000, 50_000, true)))], close: None });
    // 3. a fire whose copies fail: 6042, the slot deadline, one never seen (the sweep: dropped)
    let mut t3 = g.token(3, T0 + 70);
    let n0 = g.m.sent.len();
    g.agent(&mut t3, T0 + 71, 100, false, 6000);
    let sigs = g.sent_sigs()[n0..].to_vec();
    g.fail(T0 + 71, 130, sigs[0], 5, 6042, 45_000);
    g.fail(T0 + 73, 4, sigs[1], 2, 0x1900, 45_001);
    g.m.tick(T0 + 76);
    let sw = g.cmds().into_iter().find_map(|c| match c { Cmd::Sweep { fire, .. } => Some(fire), _ => None }).expect("the sweep");
    g.m.on_msg(Up::Sweep { fire: sw, st: vec![(2, None)], tokens: Some(0) });
    // 4. the reserve guard on a held position; the next slot's agent buy keeps the account open
    let mut t4 = g.token(4, T0 + 100);
    g.fill(&mut t4, T0 + 101, 2, 12);
    let want_k = m1::TOK_FLOOR / 0.75;
    let sol = t4.res.v * (t4.res.k - want_k) / want_k;
    g.exec(T0 + 102, 7, [0x4C; 32], vec![t4.other([0x4C; 32], true, sol)]);
    let id4 = g.id_of(&t4.mint);
    g.cmds();
    g.m.on_msg(Up::Sold { mint: t4.mint, id: id4, out: SellOut { sold_at: Some(T0 + 103), sigs: vec![("SELLR".into(), true, 0)], last: None, attempts: 1, last_qty: (0, true), first_send_us: None } });
    g.cmds();
    g.m.on_msg(Up::Deltas { mint: t4.mint, id: id4, buy: Some((-59_300_000, 45_000, true)), sells: vec![("SELLR".into(), Some((50_000_000, 50_000, true)))], close: Some(("CL".into(), Some((2_074_080, 5_000, true)))) });
    // 5. the fourth fill trips max_fills: back to log, held; a would-fire after it is not sent
    let mut t5 = g.token(5, T0 + 130);
    g.fill(&mut t5, T0 + 131, 0, 3);
    let mut t6 = g.token(6, T0 + 132);
    g.agent(&mut t6, T0 + 133, 50, false, 6000);
    g.shred(T0 + 134, t5.mint, false, 2000);
    for s in [T0 + 140, T0 + 160, T0 + 200] { g.m.tick(s); }
    let st = g.m.status();
    g.m.lines.push(st);
    let end = g.m.finish();
    let mut o = g.out();
    o["run_end_mh2"] = end.map(|mut j| { if let Some(x) = j.as_object_mut() { for k in GOLD_CLOCK { x.remove(k); } } j }).unwrap_or(serde_json::Value::Null);
    o
}

fn gold_file() -> std::path::PathBuf { std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("testdata/dip66/golden_mh2.json") }

/// THE COMPARE: with "mh3" absent and with "mh3": "off" in every control-file write, MH2's output is the dip64d fixture, field by field
#[test]
fn dip66_golden_mh2_unchanged_with_mh3_absent_or_off() {
    let cases = [("log", serde_json::json!({})), ("live", serde_json::json!({})), ("log_mh3_off", serde_json::json!({"mh3": "off"})), ("live_mh3_off", serde_json::json!({"mh3": "off"}))];
    let got: Vec<(String, serde_json::Value)> = cases.iter().map(|(n, x)| (n.to_string(), if n.starts_with("log") { scenario_log(x) } else { scenario_live(x) })).collect();
    let p = gold_file();
    if std::env::var(GOLD_WRITE).as_deref() == Ok("1") {
        std::fs::create_dir_all(p.parent().unwrap()).unwrap();
        let j = serde_json::json!({"golden": "golden_mh2.json", "engine": "dip64d ee01a936", "note": "dip66 golden fixture: MH2's exact sends / records / lines / chain commands on dip64d; never regenerate on a later commit",
            "log": got[0].1, "live": got[1].1});
        std::fs::write(&p, serde_json::to_string_pretty(&j).unwrap() + "\n").unwrap();
        eprintln!("dip66 golden: WROTE {}", p.display());
        return;
    }
    let want: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(&p).unwrap_or_else(|e| panic!("{}: {e}", p.display()))).unwrap();
    for (name, g) in &got {
        // the same text round trip as the stored fixture's (serde_json's float parser is not exact to the last bit)
        let g: serde_json::Value = serde_json::from_str(&g.to_string()).unwrap();
        let w = &want[if name.starts_with("log") { "log" } else { "live" }];
        for part in ["recs", "lines", "sent", "cmds"] {
            let (ga, wa) = (g[part].as_array().unwrap(), w[part].as_array().unwrap());
            for i in 0..ga.len().max(wa.len()) { assert_eq!(ga.get(i), wa.get(i), "case {name}: {part}[{i}] differs from the dip64d golden"); }
        }
        assert_eq!(g["run_end_mh2"], w["run_end_mh2"], "case {name}: run_end.mh2");
    }
    // the fixture is not empty: the live run sent copies and recorded positions
    assert!(want["live"]["sent"].as_array().unwrap().len() >= 12 && want["live"]["recs"].as_array().unwrap().iter().filter(|r| r["ev"] == "mh2_position").count() == 3);
    assert!(want["log"]["recs"].as_array().unwrap().iter().any(|r| r["ev"] == "mh2_paper"));
}
