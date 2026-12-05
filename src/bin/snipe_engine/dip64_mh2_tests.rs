// ===================================================================================================================
// dip64 tests, the MH2-R ARM on the engine side (mh2arm.rs / mh2ctl.rs / mh2run.rs; a child of mh2arm: its private state). The rule's
// own tests (trigger, filters, paper, exit rules, caps, the wallet ledger, budgets): src/mh2.rs (lib).
//   no key = nothing at all; every key, its default (the study's values) and refusals; HELD at the first read; log: the trigger and
//   paper records, nothing sent; a fire's copies BYTE BY BYTE (one signed copy per lane, the slot deadline, the non-idempotent
//   token-account create, the limit's min-out, the lane's tip last, tips over the cap left out); landings (fill / failed / unseen)
//   with tx behind the agent sell; the position's exits (the agent buy seen before execution, the timer, the reserve guard, a
//   graduated curve) and the close inside the sell only after the copies' deadline; the wallet ledger and every budget back to log;
//   the caps; the lane probe (it can never fill; its fee cap; HELD); --mh2-only refusing / blocking every other arm.
// ===================================================================================================================
use super::*;
use super::super::mh2run;
use arbx::dip::TradeEvent;

const USER: Pk = [0x5Au8; 32];
const BH: [u8; 32] = [0x5B; 32];
const S: u64 = 1_000_000_000;
/// a slot far above LP_PAST
const T0: u64 = 477_000_000;
fn key() -> Arc<SigningKey> { Arc::new(SigningKey::from_bytes(&[0x64; 32])) }
fn agent_user() -> Pk { m1::pk(m1::AGENT_USER).unwrap() }
fn agent_signer() -> Pk { m1::pk(m1::AGENT_SIGNER).unwrap() }
fn mint(k: u8) -> Pk { let mut m = [k; 32]; m[31] = 0x64; m }
fn lane(n: &str, tip: Option<u64>) -> LaneT { LaneT { name: n.into(), tip: tip.map(|t| ([n.as_bytes()[0]; 32], t)), path: None } }
fn recipe3() -> Recipe {
    Recipe { name: "mh2_r3".into(), file: 0xABCD, cu_limit: 90_000, cu_price: 350_000, deadline_slots: 1, lanes: vec![lane("helius-swqos", Some(100_000)), lane("astralane", Some(10_000)), lane("staked-rpc", None)], dropped: Vec::new() }
}

/// a Mayhem token on its curve (the agent's reserve rule: m1::predict)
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

struct H { m: Mh2, n: u64 }
impl H {
    fn make(keys: &str, recipe: Option<Recipe>) -> H {
        let mut m = Mh2::test(S, USER, key());
        m.test_bh = Some(BH);
        m.test_recipe = recipe;
        // the first read (a sending mode here would be HELD), then the test's keys
        m.apply("{}");
        if keys != "{}" { m.apply(keys); }
        H { m, n: 0 }
    }
    fn new(keys: &str) -> H { H::make(keys, None) }
    /// with the three-lane recipe (the tests' stand-in for the profile file's "mh2_send")
    fn live(keys: &str) -> H { H::make(keys, Some(recipe3())) }
    fn sig(&mut self) -> [u8; 64] { self.n += 1; let mut s = [0u8; 64]; s[..8].copy_from_slice(&self.n.to_be_bytes()); s[8] = 0x64; s }
    fn exec_sig(&mut self, slot: u64, idx: u64, payer: Pk, sig: [u8; 64], trades: Vec<TradeEvent>) {
        let x = Arc::new(arbx::feeds::ExecInfo { index: idx, fee: 36_500, ok: true, trades, creates: Vec::new(), mayhem: false });
        let a = arbx::feeds::Arrival { feed: 0, slot, t_rx: 1_700_000_000_000_000_000 + slot * 214_500_000 + idx * 300_000, t_decoded: 0, executed: Some(true),
            tx: arbx::tx::Tx { sig, keys: vec![payer], ..Default::default() }, poh: None, raw: arbx::feeds::RawTx::None, exec: Some(x) };
        self.m.on_arrival(&a, &|_| None);
    }
    fn exec(&mut self, slot: u64, idx: u64, payer: Pk, trades: Vec<TradeEvent>) -> [u8; 64] { let s = self.sig(); self.exec_sig(slot, idx, payer, s, trades); s }
    /// an agent tx seen before execution (its instruction with `b`)
    fn shred(&mut self, slot: u64, m: Pk, sell: bool, b: u16) -> [u8; 64] {
        let s = self.sig();
        self.m.on_arrival(&mh2run::agent_shred_arrival(slot, 1_700_000_000_000_000_000 + slot * 214_500_000, s, m, sell, b), &|_| None);
        s
    }
    /// the agent's trade: seen before execution, then executed at block index `idx`
    fn agent(&mut self, t: &mut Tk, slot: u64, idx: u64, buy: bool, b: u16) -> [u8; 64] {
        let s = self.shred(slot, t.mint, !buy, b);
        let e = t.agent(buy, b);
        self.exec_sig(slot, idx, agent_signer(), s, vec![e]);
        s
    }
    /// one of our transactions failed on chain at instruction `ix` with custom error `code`
    fn fail(&mut self, slot: u64, idx: u64, sig: [u8; 64], ix: u8, code: u32, fee: u64) {
        let c = code.to_le_bytes();
        arbx::feeds::own_fail_note(&sig, Some(&USER[..]), slot, idx, fee, &[8, 0, 0, 0, ix, 25, 0, 0, 0, c[0], c[1], c[2], c[3]]);
        let a = arbx::feeds::Arrival { feed: 0, slot, t_rx: 1_700_000_000_000_000_000 + slot * 214_500_000 + idx * 300_000, t_decoded: 0, executed: Some(false),
            tx: arbx::tx::Tx { sig, keys: vec![USER], ..Default::default() }, poh: None, raw: arbx::feeds::RawTx::None, exec: None };
        self.m.on_arrival(&a, &|_| None);
    }
    /// a token the rule accepts at slot `s0 + 1`: a 1.2 SOL pool (90% real), known for 900 slots and 20 agent trades, two buys by others in s0
    fn token(&mut self, k: u8, s0: u64) -> Tk {
        let mut t = Tk { mint: mint(k), res: m1::Res { v: 1.2e9, k: 9e14, r: 1.08e9 } };
        self.m.core.preload(t.mint, mh2::Book::new(t.res, true, s0 - 900, s0 - 1, 20, s0 - 3));
        let (a, b) = (t.other([0x41; 32], true, 2e6), t.other([0x42; 32], true, 2e6));
        self.exec(s0, 1, [0x41; 32], vec![a]);
        self.exec(s0, 2, [0x42; 32], vec![b]);
        t
    }
    fn ev(&self, k: &str) -> Vec<serde_json::Value> { self.m.test_ev(k) }
    fn sent_sigs(&self) -> Vec<[u8; 64]> { self.m.sent.iter().map(|x| { let mut s = [0u8; 64]; s.copy_from_slice(&x.1[1..65]); s }).collect() }
    /// a fire on `t` at slot `slot` (the agent's 40% sell at block index 100) whose copy `c` fills `behind` tx behind it; the other two
    /// fail at the token-account create. -> the tokens bought
    fn fill(&mut self, t: &mut Tk, slot: u64, c: usize, behind: u64) -> u64 {
        let n0 = self.m.sent.len();
        self.agent(t, slot, 100, false, 6000);
        let sigs: Vec<[u8; 64]> = self.sent_sigs()[n0..].iter().copied().filter(|s| self.m.test_is_copy(s)).collect();
        assert_eq!(sigs.len(), 3, "three copies: {:?}", self.ev("mh2_trigger").last());
        let size = self.ev("mh2_fire").last().unwrap()["size"].as_u64().unwrap();
        let e = t.other(USER, true, size as f64 / 1.0125);
        let tok = e.tok;
        self.exec_sig(slot, 101 + behind, USER, sigs[c], vec![e]);
        let mut i = 0;
        for (j, s) in sigs.iter().enumerate() { if j != c { i += 1; self.fail(slot, 101 + behind + i, *s, 3, 0, 36_500); } }
        tok
    }
}
fn buy_fields(raw: &[u8]) -> (Vec<Pk>, Vec<Vec<u8>>, arbx::tx::Tx) {
    let (tx, _) = arbx::tx::parse_wire(raw).expect("a wire transaction");
    (tx.ixs.iter().map(|ix| tx.keys[ix.program as usize]).collect(), tx.ixs.iter().map(|ix| ix.data.clone()).collect(), tx)
}

/// NO MH2 KEY = NOTHING: no record, no line, no send, no status, no run_end part (dip63)
#[test]
fn dip64_mh2_absent_is_off() {
    let mut h = H::new("{}");
    assert!(!h.m.ctl.used && !h.m.active());
    // the shared reserve key alone is MH1's business
    h.m.apply(r#"{"mh_reserve_min": 0.4, "mh1": "log", "send_t2": "base"}"#);
    assert!(!h.m.ctl.used);
    let mut t = Tk { mint: mint(1), res: m1::Res { v: 1.2e9, k: 9e14, r: 1.08e9 } };
    h.agent(&mut t, T0, 5, false, 6000);
    h.agent(&mut t, T0 + 3, 5, true, 6000);
    h.m.tick(T0 + 4);
    assert!(h.m.recs.is_empty() && h.m.lines.is_empty() && h.m.sent.is_empty() && h.m.test_take_cmds().is_empty() && h.m.core.books.is_empty());
    assert_eq!(h.m.status(), "");
    assert!(h.m.finish().is_none() && h.m.idle());
}

/// EVERY KEY: absent = the study's value; a value in range applies; a bad one is refused and the old one stays
#[test]
fn dip64_mh2_keys_defaults_and_refusals() {
    let d = mh2ctl::Keys::defaults(u64::MAX);
    assert_eq!((d.p.drop, d.p.b_max, d.p.limit, d.p.v_lo, d.p.b1, d.p.b2, d.p.v_hi, d.p.size), (0.40, 10_000, 0.60, 0.25e9, 0.7e9, 1.6e9, 2.4e9, [20_000_000, 57_000_000, 100_000_000]));
    assert_eq!((d.p.act_min, d.p.act_slots, d.p.reserve_min, d.p.min_age, d.p.min_agn, d.p.exit_slots, d.p.tp), (2, 20, 0.30, 60, 10, 23, 1.0));
    assert_eq!((d.max_pos, d.fps, d.copies, d.tip_max, d.probe_size, d.sell_fee, d.exit_shred, d.send.clone(), d.sell_tip), (12, 6, 3, 100_000, 5_000_000, 50_000, true, None, None));
    assert_eq!(d.bud, mh2::Budgets { max_fills: 300, loss_cap_day: 500_000_000, fee_cap_day: 300_000_000, probe_fee_cap: 300_000_000, sell_fail_max: 3 });
    // --max-sol caps the sizes
    assert_eq!(mh2ctl::Keys::defaults(50_000_000).p.size, [20_000_000, 50_000_000, 50_000_000]);
    let c = mh2ctl::ctl_parse(br#"{"mh2": "probe", "mh2_send": "mh2_r3", "mh2_copies": 2, "mh2_tip_max": 0.0002, "mh2_drop": 0.35, "mh2_b_max": 6500, "mh2_limit": 0.65, "mh2_pool": [0.3, 0.8, 1.5, 3],
        "mh2_size": [0.01, 0.03, 0.05], "mh2_act_min": 4, "mh2_act_slots": 10, "mh_reserve_min": 0.35, "mh2_min_age": 100, "mh2_min_agn": 20, "mh2_exit_slots": 10, "mh2_tp": 1.15, "mh2_exit_shred": "off",
        "mh2_max_pos": 5, "mh2_fps": 3, "mh2_probe_size": 0.01, "mh2_sell_fee": 30000, "mh2_sell_tip": 5000, "mh2_max_fills": 50, "mh2_loss_cap_day": 0.2, "mh2_fee_cap_day": 0.1, "mh2_probe_fee_cap": 0.05,
        "mh2_sell_fail_max": 2, "mh2_preload": "/x/books.json", "mh2_lane_probe": {"n": 300, "lanes": ["a", "b"], "cu_prices": [1000, 400000], "fee_cap": 0.5}}"#, S).unwrap();
    assert!(c.errs.is_empty() && c.any, "{:?}", c.errs);
    let mut st = mh2ctl::State::new(true, S, None);
    st.apply(Ok(mh2ctl::ctl_parse(b"{}", S).unwrap()), "t");
    assert!(!st.used);
    let outs = st.apply(Ok(c), "t");
    let k = &st.k;
    assert_eq!((st.mode, k.send.as_deref(), k.copies, k.tip_max, k.p.drop, k.p.b_max, k.p.limit, k.p.v_lo, k.p.b1, k.p.b2, k.p.v_hi), (mh2ctl::Mode::Probe, Some("mh2_r3"), 2, 200_000, 0.35, 6500, 0.65, 0.3e9, 0.8e9, 1.5e9, 3e9));
    assert_eq!((k.p.size, k.p.act_min, k.p.act_slots, k.p.reserve_min, k.p.min_age, k.p.min_agn, k.p.exit_slots, k.p.tp, k.exit_shred), ([10_000_000, 30_000_000, 50_000_000], 4, 10, 0.35, 100, 20, 10, 1.15, false));
    assert_eq!((k.max_pos, k.fps, k.probe_size, k.sell_fee, k.sell_tip, k.preload.as_deref()), (5, 3, 10_000_000, 30_000, Some(5_000), Some("/x/books.json")));
    assert_eq!(k.bud, mh2::Budgets { max_fills: 50, loss_cap_day: 200_000_000, fee_cap_day: 100_000_000, probe_fee_cap: 50_000_000, sell_fail_max: 2 });
    let lp = k.lane_probe.clone().unwrap();
    assert_eq!((lp.n, lp.lanes.len(), lp.cu_prices.clone(), lp.cu_limit, lp.gap_ms, lp.fee_cap), (300, 2, vec![1_000, 400_000], 90_000, 250, 500_000_000));
    assert_eq!(lp.bill(), (5_090 + 41_000) * 300 * 2);
    let ch = outs.iter().find(|o| o.rec["ok"] == true).expect("the change record");
    assert_eq!((ch.rec["ev"].as_str(), ch.rec["dip64"]["mh2"].as_str(), ch.rec["was"]["dip64"]["mh2"].as_str(), ch.rec["dip64"]["mh2_drop"].as_f64()), (Some("presend_live_ledger_mode"), Some("probe"), Some("off"), Some(0.35)));
    assert!(ch.line.starts_with("  PRESEND LIVE LEDGER MODES dip64: mh2 \"off\" -> \"probe\"") && ch.line.contains("MH2 PROBE"), "{}", ch.line);
    // the keys removed: every default again, the arm off
    st.apply(Ok(mh2ctl::ctl_parse(b"{}", S).unwrap()), "t");
    assert_eq!((st.mode, st.k.clone()), (mh2ctl::Mode::Off, mh2ctl::Keys::defaults(S)));
    // refusals: the old value stays, a record + a line each
    for (bad, key) in [(r#"{"mh2": "on"}"#, "mh2"), (r#"{"mh2_drop": 0.99}"#, "mh2_drop"), (r#"{"mh2_b_max": 500}"#, "mh2_b_max"), (r#"{"mh2_limit": 1.5}"#, "mh2_limit"), (r#"{"mh2_pool": [0.7, 0.25, 1.6, 2.4]}"#, "mh2_pool"),
        (r#"{"mh2_pool": [0.25, 0.7, 1.6]}"#, "mh2_pool"), (r#"{"mh2_size": [0.02, 0.057, 2.0]}"#, "mh2_size"), (r#"{"mh2_size": [0.02, 0.057]}"#, "mh2_size"), (r#"{"mh2_act_min": -1}"#, "mh2_act_min"),
        (r#"{"mh2_act_slots": 0}"#, "mh2_act_slots"), (r#"{"mh_reserve_min": 1}"#, "mh_reserve_min"), (r#"{"mh2_exit_slots": 0}"#, "mh2_exit_slots"), (r#"{"mh2_tp": 9}"#, "mh2_tp"), (r#"{"mh2_exit_shred": "yes"}"#, "mh2_exit_shred"),
        (r#"{"mh2_max_pos": 0}"#, "mh2_max_pos"), (r#"{"mh2_max_pos": 65}"#, "mh2_max_pos"), (r#"{"mh2_fps": 0}"#, "mh2_fps"), (r#"{"mh2_probe_size": 0.5}"#, "mh2_probe_size"), (r#"{"mh2_send": "Bad Name"}"#, "mh2_send"),
        (r#"{"mh2_copies": 9}"#, "mh2_copies"), (r#"{"mh2_tip_max": 0.02}"#, "mh2_tip_max"), (r#"{"mh2_sell_fee": 100}"#, "mh2_sell_fee"), (r#"{"mh2_sell_tip": 5}"#, "mh2_sell_tip"), (r#"{"mh2_max_fills": 0}"#, "mh2_max_fills"),
        (r#"{"mh2_loss_cap_day": 0}"#, "mh2_loss_cap_day"), (r#"{"mh2_fee_cap_day": "x"}"#, "mh2_fee_cap_day"), (r#"{"mh2_probe_fee_cap": 99}"#, "mh2_probe_fee_cap"), (r#"{"mh2_sell_fail_max": 0}"#, "mh2_sell_fail_max"),
        (r#"{"mh2_preload": ""}"#, "mh2_preload"), (r#"{"mh2_lane_probe": {"n": 300, "lanes": ["a", "a"], "cu_prices": [1000], "fee_cap": 0.5}}"#, "mh2_lane_probe"),
        (r#"{"mh2_lane_probe": {"n": 300, "lanes": ["a"], "cu_prices": [1000]}}"#, "mh2_lane_probe"), (r#"{"mh2_lane_probe": {"n": 300, "lanes": ["a"], "cu_prices": [1000], "fee_cap": 0.5, "size": 1}}"#, "mh2_lane_probe")] {
        let c = mh2ctl::ctl_parse(bad.as_bytes(), S).unwrap();
        assert_eq!(c.errs.iter().map(|e| e.0).collect::<Vec<_>>(), vec![key], "{bad}");
        let was = st.k.clone();
        let outs = st.apply(Ok(c), "t");
        assert!(outs.iter().any(|o| o.rec["ok"] == false && o.rec["key"] == key && o.rec["dip64"] == true && o.line.contains("REFUSED")), "{bad}");
        assert_eq!(st.k, was, "{bad}: the old value stays");
    }
    // a size above --max-sol is refused; probe / live are refused in a run that does not send
    assert_eq!(mh2ctl::ctl_parse(br#"{"mh2_size": [0.02, 0.057, 0.1]}"#, 50_000_000).unwrap().errs.len(), 1);
    let mut ns = mh2ctl::State::new(false, u64::MAX, None);
    ns.apply(Ok(mh2ctl::ctl_parse(b"{}", S).unwrap()), "t");
    let outs = ns.apply(Ok(mh2ctl::ctl_parse(br#"{"mh2": "live"}"#, S).unwrap()), "t");
    assert_eq!(ns.mode, mh2ctl::Mode::Log);
    assert!(outs.iter().any(|o| o.line.contains("REFUSED (the run does not send")));
    // a run without the verified on-chain slot guard cannot send either
    let m = Mh2::new(true, S, USER, key(), None, None, None, None, None, None);
    assert!(!m.ctl.can_send);
}

/// THE HELD RULE: probe / live in the file at the FIRST read stay at log until the key reads something else; the lane probe likewise
#[test]
fn dip64_mh2_held_at_the_first_read() {
    for mode in ["live", "probe"] {
        let mut m = Mh2::test(S, USER, key());
        m.apply(&format!(r#"{{"mh2": "{mode}", "mh2_lane_probe": {{"n": 5, "lanes": ["x"], "cu_prices": [1000], "fee_cap": 0.01}}}}"#));
        assert_eq!((m.ctl.mode, m.ctl.held, m.ctl.lp_held), (mh2ctl::Mode::Log, true, true));
        assert!(m.lines.iter().any(|l| l.contains(&format!("\"mh2\": \"{mode}\" is HELD at log (present at the first read)"))), "{:?}", m.lines);
        assert!(m.lines.iter().any(|l| l.contains("\"mh2_lane_probe\" is HELD (present at the first read)")));
        assert!(m.ctl.k.lane_probe.is_none() && m.test_ev("mh2_lane_probe_start").is_empty());
        let held: Vec<_> = m.test_ev("presend_live_ledger_mode").into_iter().filter(|r| r["err"] == "held").collect();
        assert_eq!(held.len(), 2);
        // written again unchanged: still held
        m.apply(&format!(r#"{{"mh2": "{mode}", "mh2_lane_probe": {{"n": 5, "lanes": ["x"], "cu_prices": [1000], "fee_cap": 0.01}}}}"#));
        assert_eq!((m.ctl.mode, m.ctl.k.lane_probe.is_none()), (mh2ctl::Mode::Log, true));
        // a bad value does not release it
        m.apply(r#"{"mh2": "LIVE"}"#);
        m.apply(&format!(r#"{{"mh2": "{mode}"}}"#));
        assert_eq!(m.ctl.mode, mh2ctl::Mode::Log);
        // "log" releases; then the mode applies; the lane probe after its key was removed
        m.apply(r#"{"mh2": "log"}"#);
        m.apply(&format!(r#"{{"mh2": "{mode}", "mh2_lane_probe": {{"n": 5, "lanes": ["x"], "cu_prices": [1000], "fee_cap": 0.01}}}}"#));
        assert_eq!((m.ctl.mode.s(), m.ctl.held, m.ctl.k.lane_probe.is_some()), (mode, false, true));
    }
}

/// LOG: every trigger recorded with its facts and would-fire, its execution, the paper per landing row; NOTHING is sent
#[test]
fn dip64_mh2_log_records_trigger_and_paper() {
    let mut h = H::new(r#"{"mh2": "log"}"#);
    assert!(h.lines_has("DIP64 MH2-R") && h.ev("mh2_start").len() == 1);
    let mut t = h.token(1, T0);
    let p0 = t.res.price();
    // an agent sell of 20% of the real SOL: under the drop: no trigger record
    let mut t2 = h.token(2, T0);
    h.agent(&mut t2, T0 + 1, 50, false, 8000);
    assert!(h.ev("mh2_trigger").is_empty());
    // b = 6000 on the 1.2 SOL pool: a predicted drop of ~59%: the trigger; it would fire
    let sg = h.shred(T0 + 1, t.mint, true, 6000);
    let tr = h.ev("mh2_trigger");
    assert_eq!(tr.len(), 1);
    let r = &tr[0];
    assert_eq!((r["kind"].as_str(), r["src"].as_str(), r["mint"].as_str(), r["slot"].as_u64(), r["b"].as_u64(), r["pass"].as_bool(), r["would_fire"].as_bool(), r["why"].is_null(), r["mode"].as_str()),
        (Some("mh2"), Some("shred"), Some(b58(&t.mint).as_str()), Some(T0 + 1), Some(6000), Some(true), Some(true), true, Some("log")));
    assert!(r["drop"].as_f64().unwrap() > 0.58 && r["v_after"].as_f64().unwrap() > 0.74 && r["v_after"].as_f64().unwrap() < 0.78 && r["rtv"].as_f64().unwrap() > 0.7, "{r}");
    assert_eq!((r["act"].as_u64(), r["agn"].as_u64(), r["age"].as_u64(), r["band"].as_u64(), r["size"].as_u64(), r["fired"].is_null(), r["sig"].as_str().map(|s| s.to_string())),
        (Some(2), Some(20), Some(901), Some(2), Some(57_000_000), true, Some(bs58::encode(&sg).into_string())));
    assert!((r["p0"].as_f64().unwrap() / 1e9 / p0 - 1.0).abs() < 1e-9 && (r["limit_p"].as_f64().unwrap() / 1e9 / (0.6 * p0) - 1.0).abs() < 1e-6);
    // the same tx seen again on another feed: one trigger
    h.m.on_arrival(&mh2run::agent_shred_arrival(T0 + 1, 1, sg, t.mint, true, 6000), &|_| None);
    assert_eq!(h.ev("mh2_trigger").len(), 1);
    // its execution at block index 100: the index, the lead, predicted vs real
    let e = t.agent(false, 6000);
    h.exec_sig(T0 + 1, 100, agent_signer(), sg, vec![e]);
    let x = h.ev("mh2_trigger_exec");
    assert_eq!((x.len(), x[0]["id"].as_u64(), x[0]["idx"].as_u64(), x[0]["slot"].as_u64()), (1, r["id"].as_u64(), Some(100), Some(T0 + 1)));
    assert!((x[0]["drop_pred"].as_f64().unwrap() - x[0]["drop_real"].as_f64().unwrap()).abs() < 1e-6 && x[0]["lead_ms"].as_f64().unwrap() > 0.0);
    // a second sell of the token while its paper position is open: a trigger that would NOT fire (one position per token)
    let b = h.exec(T0 + 2, 1, [0x41; 32], vec![t.other([0x41; 32], true, 2e6)]); let _ = b;
    h.shred(T0 + 3, t.mint, true, 5000);
    let tr = h.ev("mh2_trigger");
    assert_eq!((tr.len(), tr[1]["pass"].as_bool(), tr[1]["would_fire"].as_bool(), tr[1]["why"].as_str()), (2, Some(true), Some(false), Some("paper_open")));
    // an agent sell that executes WITHOUT having been seen first: recorded as a trigger that could not fire
    let mut t3 = h.token(3, T0 + 4);
    let e3 = t3.agent(false, 6000);
    h.exec(T0 + 5, 60, agent_signer(), vec![e3]);
    let tr = h.ev("mh2_trigger");
    assert_eq!((tr[2]["src"].as_str(), tr[2]["would_fire"].as_bool(), tr[2]["why"].as_str(), tr[2]["pass"].as_bool()), (Some("exec"), Some(false), Some("not_seen_before_execution"), Some(true)));
    // the paper record once every row's exit slot is over (the timer: 23 slots after the fill)
    h.m.tick(T0 + 1 + 26);
    let p = h.ev("mh2_paper");
    assert_eq!((p.len(), p[0]["id"].as_u64(), p[0]["x_idx"].as_u64(), p[0]["rows"].as_array().map(|a| a.len())), (1, r["id"].as_u64(), Some(100), Some(6)));
    assert_eq!(p[0]["rows"].as_array().unwrap().iter().map(|x| x["row"].as_i64().unwrap()).collect::<Vec<_>>(), vec![5, 10, 30, 60, 110, -1]);
    assert!(p[0]["rows"].as_array().unwrap().iter().all(|x| x["fill"] == true && x["pnl"].is_number()), "{}", p[0]);
    // nothing was sent, nothing asked of the chain; the status line and its record
    assert!(h.m.sent.is_empty() && h.m.test_take_cmds().is_empty() && h.m.idle());
    let st = h.m.status();
    assert!(st.starts_with("  MH2 status: LOG | books 3 | agent txs seen before execution 3 sells 3 triggers 2 pass 2 would-fire 1 (not seen before execution 1) | fires 0 copies 0 landed 0 fills 0"), "{st}");
    assert!(st.contains("| paper n 1 rows 5:") && st.contains("| positions now 0/12 in flight 0 | reserve guard 0.30: skips 0 exits 0 | graduated 0 unsold 0") && st.contains("not-fired {paper_open 1}"), "{st}");
    let sr = h.ev("mh2_status");
    assert_eq!((sr.len(), sr[0]["mode"].as_str(), sr[0]["triggers"].as_u64(), sr[0]["would_fire"].as_u64(), sr[0]["paper"]["n"].as_u64(), sr[0]["budgets"]["max_fills"].as_u64()), (1, Some("log"), Some(2), Some(1), Some(1), Some(300)));
    let end = h.m.finish().expect("run_end.mh2");
    assert_eq!((end["mode"].as_str(), end["keys"]["mh2_drop"].as_f64(), end["exec_only"].as_u64()), (Some("log"), Some(0.4), Some(1)));
}
impl H { fn lines_has(&self, s: &str) -> bool { self.m.lines.iter().any(|l| l.contains(s)) } }

/// THE RECIPE from a reactive profile: its lanes in order, a lane whose tip is above mh2_tip_max or that is not built left out, the
/// first mh2_copies of the rest; a pre-send profile is refused; the paper's costs
#[test]
fn dip64_mh2_recipe_from_the_profile() {
    use arbx::sendprof::{parse, LaneInfo};
    let lanes: Vec<LaneInfo> = [("helius-swqos", 5_000u64, "helius"), ("nozomi", 1_000_000, "nozomi"), ("astralane", 10_000, "iris"), ("staked-rpc", 0, "rpc"), ("tpu-direct", 0, "tpu"), ("helius-ps", 5_000, "helius")]
        .iter().map(|(n, t, k)| LaneInfo::of_kind(n, true, *t, k)).collect();
    let f = parse(br#"{"send_profiles": 1, "profiles": {
        "mh2_r3": {"use": "reactive", "cu_limit": 90000, "cu_price": {"fixed": 350000}, "intents": 1, "copies": 1, "lanes": [{"lane": "helius-swqos", "tip": 100000}, {"lane": "nozomi"}, {"lane": "astralane"}, {"lane": "staked-rpc"}, {"lane": "tpu-direct"}], "deadline_slots": 1, "max_per_sec": 50},
        "pre": {"cu_limit": 60000, "cu_price": {"fixed": 90000}, "k": 12, "intents": 12, "copies": 1, "lanes": [{"lane": "helius-ps"}], "deadline_slots": 1, "max_per_sec": 40}}}"#, &lanes).expect("the profile file");
    // the run's lanes: their own tips (nozomi 1 mSOL, astralane 10,000); tpu-direct did not build
    let look = |n: &str| -> Option<LaneT> { match n { "helius-swqos" => Some(lane(n, Some(5_000))), "nozomi" => Some(lane(n, Some(1_000_000))), "astralane" => Some(lane(n, Some(10_000))), "staked-rpc" => Some(lane(n, None)), _ => None } };
    let r = recipe_of(f.get("mh2_r3").unwrap(), f.id, 3, 100_000, &look).unwrap();
    assert_eq!(r.lanes.iter().map(|l| (l.name.as_str(), l.tip.map(|t| t.1))).collect::<Vec<_>>(), vec![("helius-swqos", Some(100_000)), ("astralane", Some(10_000)), ("staked-rpc", None)]);
    assert_eq!(r.dropped, vec![("nozomi".to_string(), "tip_over_max"), ("tpu-direct".to_string(), "not_built")]);
    assert_eq!((r.cu_limit, r.cu_price, r.deadline_slots, r.name.as_str()), (90_000, 350_000, 1, "mh2_r3"));
    // the paper's fixed costs: a failed copy = 5,000 + 90,000 x 350,000 / 1e6 = 36,500 (+ the copy's index in micro-lamports: nothing)
    assert_eq!(fail_fee(90_000, 350_000), 36_500);
    assert_eq!(r.costs(50_000), ((3 * 36_500 + 100_000 + 50_000) as f64, (3 * 36_500) as f64));
    // two copies; a tip cap of 0 keeps only tipless lanes; none left = no recipe
    assert_eq!(recipe_of(f.get("mh2_r3").unwrap(), f.id, 2, 100_000, &look).unwrap().lanes.len(), 2);
    assert_eq!(recipe_of(f.get("mh2_r3").unwrap(), f.id, 3, 0, &look).unwrap().lanes.iter().map(|l| l.name.clone()).collect::<Vec<_>>(), vec!["staked-rpc"]);
    assert_eq!(recipe_of(f.get("mh2_r3").unwrap(), f.id, 3, 0, &|_| None).err(), Some("no_lane"));
    assert_eq!(recipe_of(f.get("pre").unwrap(), f.id, 3, 100_000, &look).err(), Some("profile_not_reactive"));
    // probe / live without "mh2_send": a would-fire is NOT SENT (no_profile), said aloud
    let mut h = H::new(r#"{"mh2": "live"}"#);
    assert_eq!(h.m.ctl.mode, mh2ctl::Mode::Live);
    assert!(h.lines_has("MH2 SEND RECIPE: NONE (no_profile") && h.lines_has("NOTHING CAN FIRE"));
    let mut t = h.token(1, T0);
    h.agent(&mut t, T0 + 1, 100, false, 6000);
    let tr = h.ev("mh2_trigger");
    assert_eq!((tr[0]["would_fire"].as_bool(), tr[0]["fired"].is_null(), tr[0]["not_sent"].as_str()), (Some(true), true, Some("no_profile")));
    assert!(h.m.sent.is_empty() && h.m.test_fires() == 0);
}

/// A FIRE, BYTE BY BYTE: one separately signed copy per lane; CU limit, CU price + the copy's index, the Lighthouse slot deadline
/// (the sell's slot + 1), the NON-idempotent token-account create, the WSOL account, the buy (the size, the limit's min-out), the lane's
/// tip last; then the landings: one fills, the others fail at the account create; tx behind the agent sell on every copy
#[test]
fn dip64_mh2_fire_copies_and_landings() {
    let mut h = H::live(r#"{"mh2": "live"}"#);
    let mut t = h.token(1, T0);
    let ss = t.res;                                         // the slot-start pool
    let sg = h.shred(T0 + 1, t.mint, true, 6000);
    let tr = &h.ev("mh2_trigger")[0];
    assert_eq!((tr["would_fire"].as_bool(), tr["fired"].as_u64(), tr["not_sent"].is_null()), (Some(true), Some(3), true), "{tr}");
    let f = &h.ev("mh2_fire")[0];
    assert_eq!((f["id"].as_u64(), f["slot"].as_u64(), f["deadline"].as_u64(), f["size"].as_u64(), f["sp"].as_str(), f["cu_limit"].as_u64(), f["mode"].as_str(), f["copies"].as_array().map(|a| a.len())),
        (tr["id"].as_u64(), Some(T0 + 1), Some(T0 + 2), Some(57_000_000), Some("mh2_r3"), Some(90_000), Some("live"), Some(3)));
    let (min_out, _, _) = pl::limit_min_out(ss.v as u64, ss.k as u64, 57_000_000, arbx::presend::fee_rate(95, 30), 0.40).unwrap();
    assert_eq!(f["min_out"].as_u64(), Some(min_out), "min tokens out for 0.60 x the slot-start price on the slot-start pool");
    assert_eq!(h.m.sent.len(), 3);
    let (cb, ata_prog, sys) = (pk("ComputeBudget111111111111111111111111111111"), pk("ATokenGPvbdGVxr1b2hvZbsiqW5xWH25efTNsLJA8knL"), pk("11111111111111111111111111111111"));
    let mut sigs = Vec::new();
    for (i, (lane_n, raw)) in h.m.sent.clone().iter().enumerate() {
        let want = &recipe3().lanes[i];
        assert_eq!(lane_n, &want.name);
        assert!(raw.len() <= 1232);
        let (progs, data, tx) = buy_fields(raw);
        assert_eq!(tx.keys[0], USER);
        // 0 CU limit, 1 CU price (+ the copy's index), 2 the slot deadline, 3 the NON-idempotent ATA create, 4 the WSOL ATA (idempotent), 5 the buy, 6 the tip
        assert_eq!(progs.len(), if want.tip.is_some() { 7 } else { 6 }, "copy {i}");
        assert_eq!((progs[0], data[0].clone()), (cb, [vec![2u8], 90_000u32.to_le_bytes().to_vec()].concat()));
        assert_eq!((progs[1], data[1].clone()), (cb, [vec![3u8], (350_000u64 + i as u64).to_le_bytes().to_vec()].concat()));
        assert_eq!(progs[2], *LIGHTHOUSE);
        assert_eq!(u64::from_le_bytes(data[2][3..11].try_into().unwrap()), T0 + 2, "the deadline: the sell's slot + 1");
        assert_eq!((progs[3], data[3].clone()), (ata_prog, vec![0u8]), "the NON-idempotent create: the double-fill guard");
        assert_eq!((progs[4], data[4].clone()), (ata_prog, vec![1u8]));
        assert_eq!(progs[5], *snipe::PUMP);
        assert_eq!((u64::from_le_bytes(data[5][8..16].try_into().unwrap()), u64::from_le_bytes(data[5][16..24].try_into().unwrap())), (57_000_000, min_out));
        // the buy's accounts: the Mayhem curve from the mint alone
        let buy = &tx.ixs[5];
        assert_eq!(tx.keys[buy.accounts[1] as usize], t.mint);
        if let Some((acct, lam)) = want.tip {
            assert_eq!(progs[6], sys);
            assert_eq!((u64::from_le_bytes(data[6][4..12].try_into().unwrap()), tx.keys[tx.ixs[6].accounts[1] as usize]), (lam, acct));
            assert!(lam <= 100_000, "never a tip above mh2_tip_max");
        }
        let c = &f["copies"][i];
        assert_eq!((c["lane"].as_str(), c["cu_price"].as_u64(), c["tip"].as_u64(), c["sig"].as_str().map(String::from)), (Some(want.name.as_str()), Some(350_000 + i as u64), Some(want.tip.map_or(0, |t| t.1)), Some(bs58::encode(&raw[1..65]).into_string())));
        sigs.push(tx.sig);
    }
    assert!(sigs[0] != sigs[1] && sigs[1] != sigs[2] && sigs[0] != sigs[2], "every copy a distinct transaction");
    assert!(h.m.holds(&t.mint) && h.m.test_fires() == 1);
    // the agent's sell executes at index 100; copy 1 fills 12 tx behind it; copies 0 and 2 fail at the token-account create
    let e = t.agent(false, 6000);
    h.exec_sig(T0 + 1, 100, agent_signer(), sg, vec![e]);
    let eb = t.other(USER, true, 57_000_000.0 / 1.0125);
    let tok = eb.tok;
    h.exec_sig(T0 + 1, 113, USER, sigs[1], vec![eb]);
    let fl = h.ev("mh2_fill");
    assert_eq!((fl.len(), fl[0]["copy"].as_u64(), fl[0]["lane"].as_str(), fl[0]["tokens"].as_u64(), fl[0]["slot"].as_u64(), fl[0]["idx"].as_u64(), fl[0]["agent_idx"].as_u64(), fl[0]["same_slot"].as_bool(), fl[0]["tx_behind"].as_i64(), fl[0]["via"].as_str()),
        (1, Some(1), Some("astralane"), Some(tok), Some(T0 + 1), Some(113), Some(100), Some(true), Some(12), Some("feed")));
    assert!(tok >= min_out);
    h.fail(T0 + 1, 150, sigs[0], 3, 0, 36_500);
    h.fail(T0 + 2, 9, sigs[2], 3, 0, 36_500);
    let cp = h.ev("mh2_copy");
    assert_eq!(cp.len(), 3);
    let by = |i: u64| cp.iter().find(|c| c["copy"] == i).unwrap().clone();
    assert_eq!((by(1)["res"].as_str(), by(1)["tx_behind"].as_i64(), by(1)["same_slot"].as_bool(), by(1)["agent_idx"].as_u64(), by(1)["lane"].as_str()), (Some("ok"), Some(12), Some(true), Some(100), Some("astralane")));
    assert_eq!((by(0)["res"].as_str(), by(0)["tx_behind"].as_i64(), by(0)["same_slot"].as_bool(), by(0)["fee"].as_u64(), by(0)["idx"].as_u64()), (Some("ata_exists"), Some(49), Some(true), Some(36_500), Some(150)));
    assert_eq!((by(2)["res"].as_str(), by(2)["tx_behind"].is_null(), by(2)["same_slot"].as_bool(), by(2)["slots_after"].as_i64()), (Some("ata_exists"), true, Some(false), Some(1)), "the next slot");
    assert!(by(0)["ms_send_to_seen"].is_number() && by(0)["cu_price"] == 350_000);
    // the fire is over: its end record; the token is held by the position; the failed copies' fees are in the wallet ledger at once
    let fe = h.ev("mh2_fire_end");
    assert_eq!((fe.len(), fe[0]["filled"].as_bool(), fe[0]["agent_idx"].as_u64()), (1, Some(true), Some(100)));
    assert_eq!((h.m.test_fires(), h.m.open_positions(), h.m.led.cur.failed_tries, h.m.led.open_n(), h.m.led.cur.fills, h.m.led.cur.fires), (0, 1, -73_000, 1, 1, 1));
    let st = h.m.status();
    assert!(st.contains("fires 1 copies 3 landed 3 fills 1 | same slot 67% tx behind p50 49 (<=30 33% <=60 67% <=110 67%)") && st.contains("positions now 1/12"), "{st}");
    // other outcomes: the price above the limit (pump's 6042 at the buy), the slot deadline
    let mut h = H::live(r#"{"mh2": "live"}"#);
    let mut t = h.token(2, T0);
    h.agent(&mut t, T0 + 1, 100, false, 6000);
    let sigs = h.sent_sigs();
    h.fail(T0 + 1, 130, sigs[0], 5, 6042, 36_500);
    h.fail(T0 + 3, 4, sigs[1], 2, 0x1900, 36_501);
    // the third copy is never seen: after its deadline + 3 slots its status is asked once over RPC; "not found" = dropped (no fee)
    h.m.tick(T0 + 6);
    let cmds = h.m.test_take_cmds();
    let sw = cmds.iter().find_map(|c| match c { Cmd::Sweep { fire, sigs, .. } => Some((*fire, sigs.clone())), _ => None }).expect("the sweep");
    assert_eq!((sw.1.len(), sw.1[0].0, sw.1[0].1), (1, 2, sigs[2]));
    h.m.on_msg(Up::Sweep { fire: sw.0, st: vec![(2, None)], tokens: Some(0) });
    let res: Vec<String> = { let mut v: Vec<(u64, String)> = h.ev("mh2_copy").iter().map(|c| (c["copy"].as_u64().unwrap(), c["res"].as_str().unwrap().to_string())).collect(); v.sort(); v.into_iter().map(|x| x.1).collect() };
    assert_eq!(res, vec!["6042", "deadline", "dropped"]);
    assert_eq!((h.m.test_fires(), h.m.open_positions(), h.m.holds(&t.mint), h.m.led.cur.failed_tries), (0, 0, false, -73_001), "the token is free again; the two landed failures were paid");
    assert_eq!(h.ev("mh2_fire_end")[0]["filled"], false);
    // a fill the feed never showed: the sweep finds the landed copy and the tokens -> the position opens ("via": "rpc")
    let mut h = H::live(r#"{"mh2": "live"}"#);
    let mut t = h.token(3, T0);
    h.agent(&mut t, T0 + 1, 100, false, 6000);
    h.m.tick(T0 + 6);
    let sw = h.m.test_take_cmds().into_iter().find_map(|c| match c { Cmd::Sweep { fire, .. } => Some(fire), _ => None }).unwrap();
    h.m.on_msg(Up::Sweep { fire: sw, st: vec![(0, Some((T0 + 1, true))), (1, Some((T0 + 1, false))), (2, None)], tokens: Some(4_000_000_000_000) });
    assert_eq!((h.ev("mh2_fill")[0]["via"].as_str(), h.ev("mh2_fill")[0]["tokens"].as_u64(), h.m.open_positions()), (Some("rpc"), Some(4_000_000_000_000), 1));
}

/// THE EXITS: the agent's next BUY seen before execution that leaves us at or above cost -> sell at once; the 50k-lamport sell;
/// the token account's close inside the sell only once no buy copy can land any more; the slot timer; the reserve guard; a
/// graduated curve is LEFT (no sell), alerted
#[test]
fn dip64_mh2_exit_rules() {
    // 1. the agent buys two slots later (the copies' deadline T0 + 2 is over at T0 + 3): tp at shred sight, the close inside the sell
    let mut h = H::live(r#"{"mh2": "live"}"#);
    let mut t = h.token(1, T0);
    let tok = h.fill(&mut t, T0 + 1, 0, 5);
    assert!(h.m.test_take_cmds().iter().all(|c| !matches!(c, Cmd::Sell { .. })), "no exit yet");
    // an agent SELL, another wallet's buy: nothing
    h.agent(&mut t, T0 + 2, 9, false, 9000);
    assert!(h.ev("mh2_exit").is_empty());
    // the agent's BUY (b = 5000: +50% of the real SOL) seen in the shreds of slot T0 + 3: predicted pool >= our entry
    let sg = h.shred(T0 + 3, t.mint, false, 5000);
    let ex = h.ev("mh2_exit");
    assert_eq!((ex.len(), ex[0]["why"].as_str(), ex[0]["src"].as_str(), ex[0]["slot"].as_u64(), ex[0]["slots_held"].as_i64(), ex[0]["keep_ata"].as_bool()), (1, Some("tp"), Some("shred"), Some(T0 + 3), Some(2), Some(false)));
    let cmds = h.m.test_take_cmds();
    let sell = cmds.iter().find_map(|c| match c { Cmd::Sell { mint, tokens, land_slot, keep_ata, cu_price, low_tip, .. } => Some((*mint, *tokens, *land_slot, *keep_ata, *cu_price, *low_tip)), _ => None }).expect("the sell");
    // the sell's CU price: (50,000 - 5,000) lamports over the sell's CU limit (--sell-cu-limit, 120,000 by default)
    assert_eq!(sell, (t.mint, tok, T0 + 1, false, 45_000 * 1_000_000 / 120_000, None));
    // its execution: where our sell landed against it
    let e = t.agent(true, 5000);
    h.exec_sig(T0 + 3, 40, agent_signer(), sg, vec![e]);
    let es = t.other(USER, false, tok as f64);
    h.exec(T0 + 3, 95, USER, vec![es]);
    let sl = h.ev("mh2_sell_land");
    assert_eq!((sl.len(), sl[0]["agent_buy_idx"].as_u64(), sl[0]["tx_behind_agent_buy"].as_i64(), sl[0]["same_slot_as_agent_buy"].as_bool(), sl[0]["exit"].as_str()), (1, Some(40), Some(54), Some(true), Some("tp")));
    assert_eq!(h.ev("mh2_exit").len(), 1, "one exit per position");

    // 2. the agent buys in the very NEXT slot (the copies' deadline slot): the sell keeps the token account open (a late copy could
    //    otherwise create it again and buy a second time); it is closed right after (Cmd::Deltas' close)
    let mut h = H::live(r#"{"mh2": "live"}"#);
    let mut t = h.token(2, T0);
    h.fill(&mut t, T0 + 1, 0, 5);
    h.m.test_take_cmds();
    h.shred(T0 + 2, t.mint, false, 5000);
    assert_eq!(h.ev("mh2_exit")[0]["keep_ata"], true);
    assert!(h.m.test_take_cmds().iter().any(|c| matches!(c, Cmd::Sell { keep_ata: true, .. })));
    h.m.on_msg(Up::Sold { mint: t.mint, id: h.m.test_pos(&t.mint).unwrap().0, out: SellOut { sold_at: Some(T0 + 3), sigs: vec![("SELL".into(), true, 0)], last: None, attempts: 1, last_qty: (0, true), first_send_us: None } });
    assert!(h.m.test_take_cmds().iter().any(|c| matches!(c, Cmd::Deltas { close: true, .. })), "the kept-open account is closed with the settlement");

    // 3. an agent buy that leaves us UNDER cost does not sell; "mh2_exit_shred": "off" waits for the execution
    let mut h = H::live(r#"{"mh2": "live", "mh2_exit_shred": "off"}"#);
    let mut t = h.token(3, T0);
    h.fill(&mut t, T0 + 1, 0, 5);
    h.m.test_take_cmds();
    // others sell the price down, then a small agent buy (b = 9800: +2%): under our entry
    h.exec(T0 + 2, 5, [0x43; 32], vec![t.other([0x43; 32], false, 6e14)]);
    h.agent(&mut t, T0 + 3, 9, true, 9800);
    assert!(h.ev("mh2_exit").is_empty());
    // a big agent buy: with the shred exit off nothing at shred sight, the exit at its execution
    let sg = h.shred(T0 + 5, t.mint, false, 2000);
    assert!(h.ev("mh2_exit").is_empty());
    let e = t.agent(true, 2000);
    h.exec_sig(T0 + 5, 33, agent_signer(), sg, vec![e]);
    assert_eq!((h.ev("mh2_exit")[0]["why"].as_str(), h.ev("mh2_exit")[0]["src"].as_str()), (Some("tp"), Some("exec")));

    // 4. THE TIMER: 23 slots after the fill (the slot clock; no agent buy at or above cost came)
    let mut h = H::live(r#"{"mh2": "live"}"#);
    let mut t = h.token(4, T0);
    h.fill(&mut t, T0 + 1, 0, 5);
    h.m.test_take_cmds();
    h.m.tick(T0 + 23);
    assert!(h.ev("mh2_exit").is_empty());
    h.m.tick(T0 + 24);
    let ex = h.ev("mh2_exit");
    assert_eq!((ex[0]["why"].as_str(), ex[0]["src"].as_str(), ex[0]["slots_held"].as_i64(), ex[0]["keep_ata"].as_bool()), (Some("timer"), Some("clock"), Some(23), Some(false)));
    assert!(h.m.test_take_cmds().iter().any(|c| matches!(c, Cmd::Sell { keep_ata: false, .. })));

    // 5. THE RESERVE GUARD while we hold: a trade that leaves real / virtual token reserve under 0.30 sells at once
    let mut h = H::live(r#"{"mh2": "live"}"#);
    let mut t = h.token(5, T0);
    h.fill(&mut t, T0 + 1, 0, 5);
    h.m.test_take_cmds();
    let want_k = m1::TOK_FLOOR / 0.75;
    let sol = t.res.v * (t.res.k - want_k) / want_k;
    h.exec(T0 + 2, 7, [0x44; 32], vec![t.other([0x44; 32], true, sol)]);
    let ex = h.ev("mh2_exit");
    assert_eq!((ex[0]["why"].as_str(), ex[0]["src"].as_str()), (Some("reserve"), Some("exec")));
    assert!(h.m.test_take_cmds().iter().any(|c| matches!(c, Cmd::Sell { .. })));
    assert!(h.m.status().contains("reserve guard 0.30: skips 0 exits 1"));

    // 6. A GRADUATED CURVE (a trade left the virtual token reserve at pump's floor): no sell at all; the bag is left, marked, alerted;
    //    the token is never fired on again
    let mut h = H::live(r#"{"mh2": "live"}"#);
    let mut t = h.token(6, T0);
    h.fill(&mut t, T0 + 1, 0, 5);
    h.m.test_take_cmds();
    let mut g = t.other([0x45; 32], true, 1e9);
    g.vtok = m1::TOK_FLOOR as u64;
    h.exec(T0 + 2, 7, [0x45; 32], vec![g]);
    assert_eq!(h.ev("mh2_exit")[0]["why"], "graduated");
    let cmds = h.m.test_take_cmds();
    assert!(cmds.iter().all(|c| !matches!(c, Cmd::Sell { .. } | Cmd::Unsold { .. })), "no curve sell on a completed curve");
    assert!(cmds.iter().any(|c| matches!(c, Cmd::Alert { kind: "dip_mh2_unsold", .. })) && cmds.iter().any(|c| matches!(c, Cmd::Deltas { close: false, .. })));
    let u = h.ev("mh2_unsold");
    assert_eq!((u.len(), u[0]["why"].as_str(), u[0]["mint"].as_str()), (1, Some("graduated"), Some(b58(&t.mint).as_str())));
    assert!(h.lines_has("MH2 GRADUATED/UNSOLD"));
    assert!(h.m.status().contains("graduated 1 unsold 0"));
}

/// A SALE WORTH MORE THAN THE POOL'S REAL SOL (simulated on mainnet, SIM.md: pump reverts the FULL sale with 6024 Overflow, the part
/// under the real SOL sells): the exit sells the part that fits and leaves the rest; that is not a failed sell and trips nothing
#[test]
fn dip64_mh2_sells_the_part_the_real_sol_pays() {
    let sold = |h: &mut H, m: Pk| { let id = h.m.test_pos(&m).unwrap().0;
        h.m.on_msg(Up::Sold { mint: m, id, out: SellOut { sold_at: Some(T0 + 30), sigs: vec![("SELLPART".into(), true, 0)], last: None, attempts: 1, last_qty: (0, true), first_send_us: None } }); };
    // 1. the pool's real SOL has fallen to 0.02 SOL (the book follows the events' own reserve); our tokens are worth more
    let mut h = H::live(r#"{"mh2": "live"}"#);
    let mut t = h.token(1, T0);
    let tok = h.fill(&mut t, T0 + 1, 0, 5);
    h.m.test_take_cmds();
    let (v, k) = { let b = h.m.core.books.get_mut(&t.mint).unwrap(); b.res.r = 20_000_000.0; (b.res.v, b.res.k) };
    assert!(tok as f64 * v / (k + tok as f64) > 30_000_000.0, "the whole position is worth more than the pool's real SOL");
    h.m.tick(T0 + 24);
    let ex = h.ev("mh2_exit");
    let left = ex[0]["left"].as_u64().expect("a part sale says what it leaves");
    assert_eq!((ex[0]["why"].as_str(), ex[0]["sell"].as_u64(), ex[0]["pool_real_sol"].as_f64()), (Some("timer"), Some(tok - left), Some(20_000_000.0)));
    let cmds = h.m.test_take_cmds();
    let (tokens, keep) = cmds.iter().find_map(|c| match c { Cmd::Sell { tokens, keep, .. } => Some((*tokens, *keep)), _ => None }).expect("the part's sell");
    assert_eq!((tokens, keep), (tok, left), "the sell loop is given the balance and what to leave");
    let part = (tok - left) as f64;
    let out = part * v / (k + part);
    assert!(out <= 20_000_000.0 && out >= 0.96 * 20_000_000.0, "the part is worth just under the real SOL: {out}");
    assert!(h.lines_has("the pool's real SOL pays only"));
    // the part is sold: the rest is LEFT and said (a warning, not the bag alarm); no background retry (it would sell the whole balance)
    sold(&mut h, t.mint);
    let cmds = h.m.test_take_cmds();
    assert!(cmds.iter().all(|c| !matches!(c, Cmd::Unsold { .. } | Cmd::Sell { .. })));
    assert!(cmds.iter().any(|c| matches!(c, Cmd::Alert { kind: "dip_mh2_unsold", level: arbx::alerts::Level::Warning, .. })) && cmds.iter().any(|c| matches!(c, Cmd::Deltas { close: false, .. })));
    let u = h.ev("mh2_unsold");
    assert_eq!((u.len(), u[0]["why"].as_str(), u[0]["tokens"].as_u64(), u[0]["failed_sells"].as_u64()), (1, Some("real_sol_cap"), Some(left), Some(0)));
    assert!(h.lines_has("MH2 REST LEFT"));
    assert_eq!(h.m.ctl.mode, mh2ctl::Mode::Live, "not a failed sell: no budget is touched");
    assert!(h.ev("mh2_budget").is_empty());

    // 2. what fits is dust (under 3 sell fees): nothing is sold, the position is left
    let mut h = H::live(r#"{"mh2": "live"}"#);
    let mut t = h.token(2, T0);
    let tok = h.fill(&mut t, T0 + 1, 0, 5);
    h.m.test_take_cmds();
    h.m.core.books.get_mut(&t.mint).unwrap().res.r = 100_000.0;
    h.m.tick(T0 + 24);
    assert_eq!(h.ev("mh2_exit")[0]["left"].as_u64(), Some(tok));
    assert!(h.m.test_take_cmds().iter().all(|c| !matches!(c, Cmd::Sell { .. })));
    let u = h.ev("mh2_unsold");
    assert_eq!((u[0]["why"].as_str(), u[0]["tokens"].as_u64()), (Some("real_sol_cap"), Some(tok)));

    // 3. the usual exit (the sale fits; or the pool's real SOL is not known): everything, as before
    for known in [true, false] {
        let mut h = H::live(r#"{"mh2": "live"}"#);
        let mut t = h.token(3, T0);
        let tok = h.fill(&mut t, T0 + 1, 0, 5);
        h.m.test_take_cmds();
        if !known { let b = h.m.core.books.get_mut(&t.mint).unwrap(); b.r_known = false; b.res.r = 0.0; }
        h.m.tick(T0 + 24);
        assert!(h.ev("mh2_exit")[0].get("left").is_none());
        assert!(h.m.test_take_cmds().iter().any(|c| matches!(c, Cmd::Sell { tokens, keep: 0, .. } if *tokens == tok)));
    }
}

/// THE SIMULATED TRANSACTIONS ARE THE ARM'S: src/bin/mh2_sim.rs (the offline half of the mainnet simulations, SIM.md) builds its
/// messages from the lib's builders; this pins the arm's own functions to the same bytes (the same fixed inputs, the same hashes:
/// mh2_sim.rs GOLDEN)
#[test]
fn dip64_sim_bytes_are_the_arm_bytes() {
    use sha2::{Digest, Sha256};
    let h = |b: &[u8]| -> String { Sha256::digest(b).iter().map(|x| format!("{x:02x}")).collect() };
    let (user, mint, tip): (Pk, Pk, Pk) = ([0x11; 32], [0x22; 32], [0x33; 32]);
    let guard = GuardEnc { disc: 15, op: 5, acct: false };
    let msg = |ixs: &[build::Ix]| build::compile_v0(user, ixs, [0u8; 32], &[], &[]).unwrap().bytes;
    let ln = |t: Option<u64>| LaneT { name: "x".into(), tip: t.map(|l| (tip, l)), path: None };
    // a fire's copy (the signed transaction without its signature = the message), with and without a tip
    let c = build_copies(user, &key(), mint, 57_000_000, 123_456_789, 100_000, 350_001, 400_000_001, guard, [0u8; 32], &[ln(Some(100_000))], None).unwrap();
    let c2 = build_copies(user, &key(), mint, 20_000_000, 987_654, 90_000, 350_002, 400_000_001, guard, [0u8; 32], &[ln(None)], None).unwrap();
    // the lane probe's try
    let p = build_lane_probe(user, &key(), mint, 90_000, 400_000, 400_000_000, guard, [0u8; 32], &ln(Some(5_000)), None).unwrap();
    // the sell (the close inside / the account kept), the separate close
    let l = mx::launch_of(mint);
    let got = [h(&c[0].raw[65..]), h(&c2[0].raw[65..]), h(&p.raw[65..]), h(&msg(&crate::sell_exact_ixs(user, &l, 5_000_000_000, 120_000, 375_000, false, false))),
        h(&msg(&crate::sell_exact_ixs(user, &l, 5_000_000_000, 120_000, 375_000, false, true))), h(&msg(&close_ixs(user, mint, 3_000_000)))];
    assert_eq!(got.iter().map(|s| s.as_str()).collect::<Vec<_>>(), SIM_GOLDEN.to_vec());
    // dip64d: the same copies and the probe's try WITH the run's --loaded-data-limit (16 MiB): SetLoadedAccountsDataSizeLimit last
    let ll = Some(16u32 << 20);
    let c = build_copies(user, &key(), mint, 57_000_000, 123_456_789, 100_000, 350_001, 400_000_001, guard, [0u8; 32], &[ln(Some(100_000))], ll).unwrap();
    let c2 = build_copies(user, &key(), mint, 20_000_000, 987_654, 90_000, 350_002, 400_000_001, guard, [0u8; 32], &[ln(None)], ll).unwrap();
    let p = build_lane_probe(user, &key(), mint, 100_000, 400_000, 400_000_000, guard, [0u8; 32], &ln(Some(5_000)), ll).unwrap();
    assert_eq!([h(&c[0].raw[65..]), h(&c2[0].raw[65..]), h(&p.raw[65..])].iter().map(|s| s.as_str()).collect::<Vec<_>>(), SIM_GOLDEN_LL.to_vec());
    assert_eq!(crate::sell_cu_limit(), 120_000, "the sell CU limit the simulations ran at (--sell-cu-limit's default)");
}
/// = src/bin/mh2_sim.rs tests::GOLDEN (copy with a tip, copy without, lane probe, sell with the close inside, sell keeping the account, close)
const SIM_GOLDEN: [&str; 6] = [
    "f84bf2dded96799182c6048a790f21be326283e19c612a3858c616ff48772d83",
    "0eadf501999e1e5f8076452afd824d805fd7ded781b914a0d7013599feebe5b5",
    "5f15fcf6a0cd2d052d3aed68951bd0910814b727cb53e655113244209a269745",
    "7f62bf15e7202baebbc88c66fe4c7faf5b75a68b389498aa3cab67897b239cb1",
    "7a894553f40b560138fcef7004fb9527ca46dc0865035e2eccfce1916003d3b8",
    "d1812a69713f888d360b3254976c39ec54642b7af39b5ac13066ea8ff970c4b3",
];

/// = src/bin/mh2_sim.rs tests::GOLDEN_LL (with --ll 16777216: copy with a tip, copy without, lane probe at CU limit 100,000)
const SIM_GOLDEN_LL: [&str; 3] = [
    "02404d8652de8af20365138c36607aeab4701a02a56b4bb74baf2a29f69eca31",
    "e2adb979f4e7a4e33b89c3a6674da199aca59cf4f9c0649eed2279692bab8f4e",
    "1629a6617099dbdc2e3ce28932db1ab3702b88923b1fa2d7a9f832d2217bb1cb",
];

/// dip64d THE LOADED-DATA LIMIT (--loaded-data-limit, dip16 C1) ON EVERY COPY AND LANE-PROBE TRY: SetLoadedAccountsDataSizeLimit as
/// the LAST instruction (after the tip), as the other arms' buys carry it; no other instruction moves; without the flag the bytes of
/// dip64c; the recipe, the status and the start records say which limit
#[test]
fn dip64_mh2_copies_carry_the_loaded_data_limit() {
    let cb = pk("ComputeBudget111111111111111111111111111111");
    let sys = pk("11111111111111111111111111111111");
    let fire = |ll: Option<u32>| -> (H, Vec<(String, Vec<u8>)>) {
        let mut h = H::live(r#"{"mh2": "live"}"#);
        h.m.ll = ll;
        let t = h.token(1, T0);
        h.shred(T0 + 1, t.mint, true, 6000);
        let sent = h.m.sent.clone();
        (h, sent)
    };
    let (mut h0, plain) = fire(None);
    let (mut h1, with) = fire(Some(16 << 20));
    assert_eq!((plain.len(), with.len()), (3, 3));
    for (i, ((_, a), (_, b))) in plain.iter().zip(&with).enumerate() {
        let (pa, da, _) = buy_fields(a);
        let (pb, db, txb) = buy_fields(b);
        // one more instruction, the LAST: ComputeBudget SetLoadedAccountsDataSizeLimit(16,777,216)
        assert_eq!(pb.len(), pa.len() + 1, "copy {i}");
        assert_eq!((pb[pb.len() - 1], db[db.len() - 1].clone()), (cb, [vec![4u8], (16u32 << 20).to_le_bytes().to_vec()].concat()));
        // everything before it is the copy without the limit, instruction by instruction (guard 2, account create 3, buy 5, tip 6)
        assert_eq!((&pb[..pa.len()], &db[..da.len()]), (&pa[..], &da[..]), "copy {i}: no instruction moved");
        let tip = recipe3().lanes[i].tip;
        assert_eq!(pa.len(), if tip.is_some() { 7 } else { 6 });
        if tip.is_some() { assert_eq!(pb[6], sys, "the tip stays at 6, the limit after it"); }
        assert!(b.len() <= 1232 && b.len() == a.len() + 8, "8 more bytes: {} -> {}", a.len(), b.len());
        assert!(txb.ixs[pb.len() - 1].accounts.is_empty());
    }
    // the roles the landing reader uses are the same with and without it
    let g = GuardEnc { disc: 15, op: 5, acct: false };
    let (ia, ra) = copy_ixs(USER, mint(1), 1, 1, 100_000, 1, 1, g, Some(([3; 32], 1)), None);
    let (ib, rb) = copy_ixs(USER, mint(1), 1, 1, 100_000, 1, 1, g, Some(([3; 32], 1)), Some(16 << 20));
    assert_eq!((ra.guard, ra.ata, ra.buy, ra.tip), (rb.guard, rb.ata, rb.buy, rb.tip));
    assert_eq!((ia.len(), ib.len()), (7, 8));
    // the lane probe's try: the same rule
    let pa = build_lane_probe(USER, &key(), mint(1), 100_000, 400_000, T0, g, BH, &lane("nozomi", Some(1_000_000)), None).unwrap();
    let pb = build_lane_probe(USER, &key(), mint(1), 100_000, 400_000, T0, g, BH, &lane("nozomi", Some(1_000_000)), Some(16 << 20)).unwrap();
    let ((qa, ea, _), (qb, eb, _)) = (buy_fields(&pa.raw), buy_fields(&pb.raw));
    assert_eq!((qb.len(), &qb[..qa.len()], &eb[..ea.len()]), (qa.len() + 1, &qa[..], &ea[..]));
    assert_eq!((qb[qb.len() - 1], eb[eb.len() - 1].clone()), (cb, [vec![4u8], (16u32 << 20).to_le_bytes().to_vec()].concat()));
    assert_eq!(u64::from_le_bytes(eb[2][3..11].try_into().unwrap()), T0 - LP_PAST, "still a deadline in the past: it can only fail");
    // said: the recipe's record and line, the status record, the arm's start record
    h1.m.recipe_note();
    h0.m.recipe_note();
    assert_eq!((h1.ev("mh2_recipe").last().unwrap()["loaded_limit"].as_u64(), h0.ev("mh2_recipe").last().unwrap()["loaded_limit"].is_null()), (Some(16 << 20), true));
    assert!(h1.lines_has("loaded-data limit 16777216 B (4096 cost units") && h0.lines_has("loaded-data limit NONE (the 64 MiB default: 16,384 cost units"));
    h1.m.status(); h0.m.status();
    assert_eq!((h1.ev("mh2_status").last().unwrap()["loaded_limit"].as_u64(), h0.ev("mh2_status").last().unwrap()["loaded_limit"].is_null()), (Some(16 << 20), true));
    assert_eq!(h1.m.loaded_limit(), Some(16 << 20));
    // the flag is the run's own, not another arm's: an --mh2-only run takes it
    let argv: Vec<String> = ["snipe_engine", "--mh2-only", "--mh2-control", "x.json", "--live", "--loaded-data-limit", "16777216"].iter().map(|s| s.to_string()).collect();
    assert!(mh2run::only_flags(&argv).is_ok());
}

/// THE SIMULATED ERRORS as the engine reads them (mainnet, 5 Dec, SIM.md; the err JSON is the RPC's): the sell loop's stop rule
/// (build::custom_code -> sell_fail_verdict) and the arm's reading of a copy's failure (pl::classify on the executed feed's text)
#[test]
fn dip64_simulated_errors_as_the_engine_reads_them() {
    // 5. a sell on a completed Mayhem curve (4FiojQRD..., 67pfZaui...): pump's 6005 -> the FIRST such sell ends the position's sells
    let e: serde_json::Value = serde_json::from_str(r#"{"InstructionError":[2,{"Custom":6005}]}"#).unwrap();
    let code = build::custom_code(&e);
    assert_eq!(code, Some(crate::PUMP_CURVE_COMPLETE));
    assert_eq!(crate::sell_fail_verdict(code, 1, 50_000, crate::SELL_FAIL_MAX, crate::SELL_FAIL_FEE), Some("graduated"));
    let m = [0xD7u8; 32];
    let st = crate::sell_fail_note(&m, 50_000, code).expect("stopped at the first");
    assert_eq!((st.why, st.failed, st.code), ("graduated", 1, Some(6005)));
    assert_eq!(sell_stop_of(&m).map(|s| s.why), Some("graduated"));
    // the other sell errors seen (6024 Overflow: the sale is worth more than the pool's real SOL; 6023: the tokens are gone; 6004: a
    // USDC-quoted curve): not a stop by themselves; the third failed sell is
    for c in [6024u32, 6023, 6004] {
        let e = serde_json::json!({"InstructionError": [2, {"Custom": c}]});
        assert_eq!(crate::sell_fail_verdict(build::custom_code(&e), 1, 50_000, crate::SELL_FAIL_MAX, crate::SELL_FAIL_FEE), None);
        assert_eq!(crate::sell_fail_verdict(build::custom_code(&e), 3, 150_000, crate::SELL_FAIL_MAX, crate::SELL_FAIL_FEE), Some("failed_cap"));
    }
    // 2 / 3. a copy's failures by the instruction that failed: 3 = the token-account create (IllegalOwner: the account exists),
    // 2 = the slot guard (Lighthouse 6001: the lane probe's try, a copy after its deadline), 5 = the buy (6042: the price did not fall)
    let (_, r) = copy_ixs([1; 32], [2; 32], 1, 1, 90_000, 1, 1, GuardEnc { disc: 15, op: 5, acct: false }, Some(([3; 32], 1)), None);
    assert_eq!((r.guard, r.ata, r.buy, r.tip), (Some(2), Some(3), Some(5), Some(6)));
    assert_eq!((pl::classify("ix3:ie:IllegalOwner", &r), pl::classify("ix2:custom:0x1771", &r), pl::classify("ix5:custom:0x179a", &r), pl::classify("", &r)),
        ("ata_exists".to_string(), "deadline".to_string(), "6042".to_string(), "ok".to_string()));
}

/// THE POSITION'S RECORD AND THE WALLET LEDGER: both legs' wallet deltas read from the chain, the exit reason, slots held; the net
#[test]
fn dip64_mh2_position_record_and_wallet_ledger() {
    let mut h = H::live(r#"{"mh2": "live"}"#);
    let mut t = h.token(1, T0);
    let tok = h.fill(&mut t, T0 + 1, 0, 5);
    let id = h.m.test_pos(&t.mint).unwrap().0;
    // open: the buy waits in the ledger's open book (an estimate until its transaction is read); nothing lost yet but the failed copies
    assert_eq!((h.m.led.open_n(), h.m.led.cur.net(), h.m.led.cur.failed_tries), (1, -73_000, -73_000));
    assert!(h.m.led.open_cost() > 57_000_000 && h.m.led.open_cost() < 60_500_000, "{}", h.m.led.open_cost());
    h.shred(T0 + 3, t.mint, false, 5000);
    h.m.test_take_cmds();
    h.m.on_msg(Up::Sold { mint: t.mint, id, out: SellOut { sold_at: Some(T0 + 4), sigs: vec![("SELLA".into(), true, 0)], last: None, attempts: 1, last_qty: (0, true), first_send_us: None } });
    let d = h.m.test_take_cmds().into_iter().find_map(|c| match c { Cmd::Deltas { id, buy_sig, sells, close, .. } => Some((id, buy_sig, sells, close)), _ => None }).expect("the wallet deltas' read");
    assert_eq!((d.0, d.2.clone(), d.3), (id, vec![("SELLA".to_string(), true)], false));
    assert_eq!(d.1, bs58::encode(&h.sent_sigs()[0]).into_string(), "the filled copy's signature");
    // the chain's answers: the buy cost 0.059111 SOL (size, fee, tip, rent), the sell brought 0.0655 (the rent back inside it)
    h.m.on_msg(Up::Deltas { mint: t.mint, id, buy: Some((-59_210_580, 36_500, true)), sells: vec![("SELLA".into(), Some((65_500_000, 50_000, true)))], close: None });
    let p = h.ev("mh2_position");
    assert_eq!(p.len(), 1);
    let r = &p[0];
    assert_eq!((r["result"].as_str(), r["exit"].as_str(), r["exit_src"].as_str(), r["slots_held"].as_i64(), r["buy_delta"].as_i64(), r["buy_src"].as_str(), r["sell_delta"].as_i64(), r["net"].as_i64(), r["tokens"].as_u64(), r["lane"].as_str()),
        (Some("sold"), Some("tp"), Some("shred"), Some(2), Some(-59_210_580), Some("rpc"), Some(65_500_000), Some(6_289_420), Some(tok), Some("helius-swqos")));
    assert_eq!((h.m.open_positions(), h.m.holds(&t.mint), h.m.led.open_n(), h.m.led.cur.net(), h.m.led.cur.buys, h.m.led.cur.sells), (0, false, 0, 6_289_420 - 73_000, -59_210_580, 65_500_000));
    assert!(h.lines_has("MH2 POSITION") && h.m.status().contains("wallet net: day +0.006216 SOL (open cost 0.000000), run +0.006216; positions +0.006289 over 1 (1 wins)"), "{}", h.m.status());
    // a failed sell inside the loop is a wallet loss of its own; a transaction that could not be read keeps the estimate, said so
    let mut t2 = h.token(2, T0 + 30);
    h.fill(&mut t2, T0 + 31, 1, 40);
    let id2 = h.m.test_pos(&t2.mint).unwrap().0;
    h.m.tick(T0 + 31 + 23);
    h.m.on_msg(Up::Sold { mint: t2.mint, id: id2, out: SellOut { sold_at: Some(T0 + 60), sigs: vec![("F1".into(), true, 0), ("S2".into(), true, 0)], last: None, attempts: 2, last_qty: (0, true), first_send_us: None } });
    h.m.test_take_cmds();
    h.m.on_msg(Up::Deltas { mint: t2.mint, id: id2, buy: None, sells: vec![("F1".into(), Some((-50_000, 50_000, false))), ("S2".into(), Some((40_000_000, 50_000, true)))], close: None });
    let r = &h.ev("mh2_position")[1];
    assert_eq!((r["exit"].as_str(), r["buy_src"].as_str(), r["failed_sells"].as_u64(), r["failed_sell_fee"].as_u64(), r["sell_delta"].as_i64()), (Some("timer"), Some("est"), Some(1), Some(50_000), Some(40_000_000)));
    assert_eq!(h.m.led.cur.failed_sells, -50_000);
    // the hourly summary: fires, fills, the landing histogram, the same-slot share, the net from wallet deltas
    h.m.finish();
    let hr = h.ev("mh2_hour");
    assert_eq!(hr.len(), 1);
    assert_eq!((hr[0]["fires"].as_u64(), hr[0]["fills"].as_u64(), hr[0]["copies"].as_u64(), hr[0]["landed"].as_u64(), hr[0]["positions"].as_u64(), hr[0]["hist"]["<=5"].as_u64(), hr[0]["hist"]["<=10"].as_u64(), hr[0]["fill_hist"]["<=60"].as_u64()),
        (Some(2), Some(2), Some(6), Some(6), Some(2), Some(1), Some(2), Some(1)));
    assert!(hr[0]["same_slot_share"].as_f64().unwrap() == 1.0 && hr[0]["net"].as_i64().unwrap() < 6_289_420 && hr[0]["wallet_day"]["failed_tries"] == -146_000);
}

/// THE BUDGETS, each back to LOG by itself (a line, a record, a Telegram alert), HELD until the key is written log and live again
#[test]
fn dip64_mh2_budgets_trip_back_to_log() {
    // 1. max fills
    let mut h = H::live(r#"{"mh2": "live", "mh2_max_fills": 1}"#);
    let mut t = h.token(1, T0);
    h.fill(&mut t, T0 + 1, 0, 5);
    assert_eq!((h.m.ctl.mode, h.m.ctl.latch, h.m.ctl.held), (mh2ctl::Mode::Log, Some("max_fills"), true));
    let b = h.ev("mh2_budget");
    assert_eq!((b.len(), b[0]["budget"].as_str(), b[0]["mode"].as_str(), b[0]["facts"]["fills"].as_u64()), (1, Some("max_fills"), Some("live"), Some(1)));
    assert!(h.lines_has("MH2 BUDGET REACHED (max_fills") && h.lines_has("PRESEND LIVE LEDGER MODES dip64: mh2 \"live\" -> \"log\" (budget max_fills)"));
    assert!(h.m.test_take_cmds().iter().any(|c| matches!(c, Cmd::Alert { kind: "dip_mh2_budget", .. })), "the Telegram alert");
    // the open position still finishes its exit; no new fire in log
    let mut t2 = h.token(2, T0 + 2);
    h.agent(&mut t2, T0 + 3, 50, false, 6000);
    assert_eq!(h.m.sent.len(), 3, "nothing more was sent");
    h.shred(T0 + 3, t.mint, false, 5000);
    assert_eq!(h.ev("mh2_exit").len(), 1);
    // "live" again in the file: held; log, then live with the budget still exhausted: trips again at once; raised: it goes on
    h.m.apply(r#"{"mh2": "live", "mh2_max_fills": 1}"#);
    assert_eq!(h.m.ctl.mode, mh2ctl::Mode::Log);
    h.m.apply(r#"{"mh2": "log", "mh2_max_fills": 1}"#);
    h.m.apply(r#"{"mh2": "live", "mh2_max_fills": 1}"#);
    assert_eq!((h.m.ctl.mode, h.m.ctl.trips, h.ev("mh2_budget").len()), (mh2ctl::Mode::Log, 2, 2));
    h.m.apply(r#"{"mh2": "log", "mh2_max_fills": 5}"#);
    h.m.apply(r#"{"mh2": "live", "mh2_max_fills": 5}"#);
    assert_eq!((h.m.ctl.mode, h.m.ctl.latch), (mh2ctl::Mode::Live, None));

    // 2. THE LOSS CAP FROM WALLET DELTAS of the UTC day (0.02 SOL): the position's settled wallet deltas trip it, not an estimate
    let mut h = H::live(r#"{"mh2": "live", "mh2_loss_cap_day": 0.02}"#);
    let mut t = h.token(1, T0);
    h.fill(&mut t, T0 + 1, 0, 5);
    let id = h.m.test_pos(&t.mint).unwrap().0;
    h.m.tick(T0 + 30);
    assert_eq!(h.m.ctl.mode, mh2ctl::Mode::Live, "an OPEN position's cost is not a loss");
    h.m.on_msg(Up::Sold { mint: t.mint, id, out: SellOut { sold_at: Some(T0 + 31), sigs: vec![("S".into(), true, 0)], last: None, attempts: 1, last_qty: (0, true), first_send_us: None } });
    assert_eq!(h.m.ctl.mode, mh2ctl::Mode::Live, "not before the wallet deltas are read");
    h.m.on_msg(Up::Deltas { mint: t.mint, id, buy: Some((-59_210_580, 36_500, true)), sells: vec![("S".into(), Some((39_000_000, 50_000, true)))], close: None });
    assert_eq!((h.m.ctl.mode, h.m.ctl.latch), (mh2ctl::Mode::Log, Some("loss_cap_day")));
    let b = h.ev("mh2_budget");
    assert!(b[0]["what"].as_str().unwrap().starts_with("wallet deltas of the UTC day -0.020284 SOL"), "{}", b[0]["what"]);
    assert_eq!(b[0]["facts"]["wallet_day_net"].as_i64(), Some(-59_210_580 + 39_000_000 - 73_000));

    // 3. the failed-fee budget of the day (0.001 SOL): a fire that does not fill: its three copies' fees
    let mut h = H::live(r#"{"mh2": "live", "mh2_fee_cap_day": 0.001}"#);
    let mut t = h.token(1, T0);
    h.agent(&mut t, T0 + 1, 100, false, 6000);
    let sigs = h.sent_sigs();
    assert_eq!(sigs.len(), 3);
    for (i, s) in sigs.iter().enumerate() {
        assert_eq!(h.m.ctl.mode, mh2ctl::Mode::Live);
        h.fail(T0 + 1, 120 + i as u64, *s, 5, 6042, 400_000);
    }
    assert_eq!((h.m.ctl.mode, h.m.ctl.latch, h.m.led.cur.failed_fees()), (mh2ctl::Mode::Log, Some("fee_cap_day"), 1_200_000));

    // 4. PROBE: real fires at mh2_probe_size with their own fee cap
    let mut h = H::live(r#"{"mh2": "probe", "mh2_probe_fee_cap": 0.001}"#);
    assert_eq!(h.m.ctl.mode, mh2ctl::Mode::Probe);
    let mut t = h.token(1, T0);
    h.agent(&mut t, T0 + 1, 100, false, 6000);
    let f = &h.ev("mh2_fire")[0];
    assert_eq!((f["size"].as_u64(), f["mode"].as_str()), (Some(5_000_000), Some("probe")));
    let (_, data, _) = buy_fields(&h.m.sent[0].1);
    assert_eq!(u64::from_le_bytes(data[5][8..16].try_into().unwrap()), 5_000_000, "the probe size is what the copy spends");
    let sigs = h.sent_sigs();
    for (i, s) in sigs.iter().enumerate() { h.fail(T0 + 1, 120 + i as u64, *s, 5, 6042, 400_000); }
    assert_eq!((h.m.ctl.mode, h.m.ctl.latch), (mh2ctl::Mode::Log, Some("probe_fee_cap")));
    // (in live the probe's own cap does not apply: the same fees stay under the day's 0.3 SOL)
    let mut h = H::live(r#"{"mh2": "live", "mh2_probe_fee_cap": 0.001}"#);
    let mut t = h.token(1, T0);
    h.agent(&mut t, T0 + 1, 100, false, 6000);
    let sigs = h.sent_sigs();
    for (i, s) in sigs.iter().enumerate() { h.fail(T0 + 1, 120 + i as u64, *s, 5, 6042, 400_000); }
    assert_eq!(h.m.ctl.mode, mh2ctl::Mode::Live);

    // 5. THREE FAILED SELLS ON ONE POSITION (the sell loop's stop): the bag is left, marked and alerted, and the arm goes back to log
    let mut h = H::live(r#"{"mh2": "live"}"#);
    let mut t = h.token(0xB7, T0);
    h.fill(&mut t, T0 + 1, 0, 5);
    let id = h.m.test_pos(&t.mint).unwrap().0;
    h.m.tick(T0 + 24);
    h.m.test_take_cmds();
    // the engine's sell loop counted three landed-failed sells of this mint (none of them 6005) and stopped
    for _ in 0..3 { let _ = sell_fail_note(&t.mint, 50_000, Some(6003)); }
    assert_eq!(sell_stop_of(&t.mint).map(|s| (s.why, s.failed)), Some(("failed_cap", 3)));
    h.m.on_msg(Up::Sold { mint: t.mint, id, out: SellOut { sold_at: None, sigs: vec![("F1".into(), true, 0), ("F2".into(), true, 0), ("F3".into(), true, 0)], last: None, attempts: 3, last_qty: (1, true), first_send_us: None } });
    let cmds = h.m.test_take_cmds();
    assert!(cmds.iter().all(|c| !matches!(c, Cmd::Unsold { .. } | Cmd::Sell { .. })), "no background retry, no more sells");
    assert!(cmds.iter().any(|c| matches!(c, Cmd::Alert { kind: "dip_mh2_unsold", .. })));
    let u = h.ev("mh2_unsold");
    assert_eq!((u[0]["why"].as_str(), u[0]["failed_sells"].as_u64()), (Some("failed_cap"), Some(3)));
    assert_eq!((h.m.ctl.mode, h.m.ctl.latch), (mh2ctl::Mode::Log, Some("sell_failed")));
    // its wallet deltas: the whole buy is the loss, each failed sell its fee
    h.m.on_msg(Up::Deltas { mint: t.mint, id, buy: Some((-59_210_580, 36_500, true)), sells: vec![("F1".into(), Some((-50_000, 50_000, false))), ("F2".into(), Some((-50_000, 50_000, false))), ("F3".into(), Some((-50_000, 50_000, false)))], close: None });
    let r = &h.ev("mh2_position")[0];
    assert_eq!((r["result"].as_str(), r["net"].as_i64(), r["failed_sells"].as_u64()), (Some("failed_cap"), Some(-59_210_580 - 150_000), Some(3)));
    assert_eq!((h.m.led.cur.abandoned, h.m.led.cur.buys, h.m.led.cur.failed_sells), (1, -59_210_580, -150_000));
    sell_fail_clear(&t.mint);
    // 6. a sell not confirmed within the loop's deadline and NOT stopped: the engine's background retry takes it (it stops itself)
    let mut h = H::live(r#"{"mh2": "live"}"#);
    let mut t = h.token(0xB8, T0);
    h.fill(&mut t, T0 + 1, 0, 5);
    let id = h.m.test_pos(&t.mint).unwrap().0;
    h.m.tick(T0 + 24);
    h.m.test_take_cmds();
    h.m.on_msg(Up::Sold { mint: t.mint, id, out: SellOut { sold_at: None, sigs: vec![], last: None, attempts: 4, last_qty: (7, true), first_send_us: None } });
    assert!(h.m.test_take_cmds().iter().any(|c| matches!(c, Cmd::Unsold { last_qty: (7, true), .. })));
    assert!(h.m.holds(&t.mint) && h.m.ctl.mode == mh2ctl::Mode::Live);
    h.m.on_msg(Up::UnsoldDone { mint: t.mint, id, sold: true });
    assert!(h.m.test_take_cmds().iter().any(|c| matches!(c, Cmd::Deltas { .. })));
}

/// THE CAPS: one position per token, 12 positions (here 2), 6 fires per second; a token another arm holds is never fired on
#[test]
fn dip64_mh2_caps() {
    let mut h = H::live(r#"{"mh2": "live", "mh2_max_pos": 2, "mh2_fps": 50}"#);
    let mut a = h.token(1, T0);
    h.fill(&mut a, T0 + 1, 0, 5);
    // a second sell on the token we hold: a trigger, not a fire
    h.exec(T0 + 2, 1, [0x41; 32], vec![a.other([0x41; 32], true, 2e6)]);
    h.exec(T0 + 2, 2, [0x41; 32], vec![a.other([0x42; 32], true, 2e6)]);
    let n = h.m.sent.len();
    h.shred(T0 + 3, a.mint, true, 4000);
    let tr = h.ev("mh2_trigger");
    assert_eq!((tr.last().unwrap()["pass"].as_bool(), tr.last().unwrap()["would_fire"].as_bool(), tr.last().unwrap()["why"].as_str(), h.m.sent.len()), (Some(true), Some(false), Some("open_position"), n));
    // a fire in flight holds its token too
    let mut b = h.token(2, T0 + 3);
    h.shred(T0 + 4, b.mint, true, 6000);
    assert_eq!(h.m.sent.len(), n + 3);
    h.shred(T0 + 4, b.mint, true, 5000);
    assert_eq!((h.ev("mh2_trigger").last().unwrap()["why"].as_str(), h.m.sent.len()), (Some("open_position"), n + 3));
    // the position cap (2: one position + one fire in flight)
    let mut c = h.token(3, T0 + 4);
    h.shred(T0 + 5, c.mint, true, 6000);
    assert_eq!((h.ev("mh2_trigger").last().unwrap()["why"].as_str(), h.m.sent.len()), (Some("cap_positions"), n + 3));
    let _ = (&mut b, &mut c);
    // 6 FIRES PER SECOND: seven triggers at once on seven tokens: six fire, the seventh does not (cap_fps)
    let mut h = H::live(r#"{"mh2": "live", "mh2_max_pos": 64}"#);
    let mut fired = 0;
    for k in 1..=7u8 {
        let t = h.token(k, T0);
        h.shred(T0 + 1, t.mint, true, 6000);
        if h.ev("mh2_trigger").last().unwrap()["fired"].as_u64() == Some(3) { fired += 1; }
    }
    assert_eq!((fired, h.ev("mh2_trigger").last().unwrap()["why"].as_str(), h.m.sent.len()), (6, Some("cap_fps"), 18));
    // a token another arm holds / has armed (the event loop's rule): never fired on
    let mut h = H::live(r#"{"mh2": "live"}"#);
    let t = h.token(1, T0);
    let s = h.sig();
    h.m.on_arrival(&mh2run::agent_shred_arrival(T0 + 1, 1, s, t.mint, true, 6000), &|_| Some("blocked_ata_open"));
    assert_eq!((h.ev("mh2_trigger")[0]["why"].as_str(), h.m.sent.len()), (Some("blocked_ata_open"), 0));
    // THE RESERVE GUARD on the buy side: counted as its own skip
    let mut h = H::live(r#"{"mh2": "live"}"#);
    let mut t = Tk { mint: mint(9), res: m1::Res { v: 1.2e9, k: m1::TOK_FLOOR / 0.8, r: 0.12e9 } };
    h.m.core.preload(t.mint, mh2::Book::new(t.res, true, T0 - 900, T0 - 1, 20, T0 - 3));
    h.exec(T0, 1, [0x41; 32], vec![t.other([0x41; 32], true, 2e6)]);
    h.exec(T0, 2, [0x42; 32], vec![t.other([0x42; 32], true, 2e6)]);
    h.shred(T0 + 1, t.mint, true, 5000);
    assert_eq!((h.ev("mh2_trigger")[0]["why"].as_str(), h.m.sent.len()), (Some("reserve"), 0));
    assert!(h.m.status().contains("reserve guard 0.30: skips 1 exits 0"));
}

/// THE LANE PROBE: a try that CAN ONLY FAIL (its slot deadline 1,000 slots in the past: the on-chain guard fails first; its min-out
/// u64::MAX: pump's 6042 even without the guard), one per agent sell seen, cells in turn, its own fee cap; records send-to-seen and
/// the block position per lane; HELD at the first read
#[test]
fn dip64_lane_probe_can_never_fill() {
    // the builder
    let g = GuardEnc { disc: 15, op: 5, acct: false };
    let c = build_lane_probe(USER, &key(), mint(1), 90_000, 400_000, T0, g, BH, &lane("nozomi", Some(1_000_000)), None).unwrap();
    let (progs, data, _) = buy_fields(&c.raw);
    assert_eq!(progs[2], *LIGHTHOUSE);
    let dl = u64::from_le_bytes(data[2][3..11].try_into().unwrap());
    assert_eq!(dl, T0 - LP_PAST);
    assert!(dl < T0, "the guard's deadline is in the past: the transaction fails at instruction 2, before the account create and the buy");
    assert_eq!(progs[5], *snipe::PUMP);
    assert_eq!((u64::from_le_bytes(data[5][8..16].try_into().unwrap()), u64::from_le_bytes(data[5][16..24].try_into().unwrap())), (LP_SPEND, u64::MAX), "and its buy asks for u64::MAX tokens for 1,000 lamports");
    assert_eq!((data[1].clone(), c.cu_price, c.tip), ([vec![3u8], 400_000u64.to_le_bytes().to_vec()].concat(), 400_000, 1_000_000));
    assert!(build_lane_probe(USER, &key(), mint(1), 90_000, 1_000, LP_PAST, g, BH, &lane("x", None), None).is_ok() && build_lane_probe(USER, &key(), mint(1), 90_000, 1_000, 0, g, BH, &lane("x", None), None).is_err(), "never a deadline at or above the slot");
    // the run: 2 lanes x 2 CU prices x 2 tries, one per agent sell (gap 20 ms: the tests' sells come faster, so one probe per 20 ms)
    let mut h = H::new(r#"{"mh2": "log"}"#);
    h.m.apply(r#"{"mh2": "log", "mh2_lane_probe": {"n": 2, "lanes": ["helius", "tpu-direct"], "cu_prices": [1000, 10000000], "cu_limit": 90000, "gap_ms": 20, "fee_cap": 0.001}}"#);
    let st = h.ev("mh2_lane_probe_start");
    assert_eq!((st.len(), st[0]["ok"].as_bool(), st[0]["cells"].as_u64(), st[0]["tries"].as_u64(), st[0]["bill_if_all_land"].as_u64()), (1, Some(true), Some(4), Some(8), Some((5_090 + 905_000) * 2 * 2)));
    let mut t = Tk { mint: mint(1), res: m1::Res { v: 30e9, k: 9e14, r: 2e9 } };
    let mut probes = Vec::new();
    for i in 0..6u64 {
        let n0 = h.m.sent.len();
        let sg = h.shred(T0 + i, t.mint, true, 9000);
        if h.m.sent.len() > n0 { probes.push((h.m.sent[n0].clone(), sg, T0 + i)); }
        let e = t.agent(false, 9000);
        h.exec_sig(T0 + i, 50, agent_signer(), sg, vec![e]);
        std::thread::sleep(Duration::from_millis(25));
    }
    assert_eq!(probes.len(), 6);
    // the cells in turn: (helius, 1000), (helius, 10000000), (tpu-direct, 1000), (tpu-direct, 10000000), then again
    let lp = h.ev("mh2_lane_probe");
    assert_eq!(lp.iter().map(|r| (r["lane"].as_str().unwrap().to_string(), r["cu_price"].as_u64().unwrap())).collect::<Vec<_>>(),
        vec![("helius".into(), 1_000), ("helius".into(), 10_000_000), ("tpu-direct".into(), 1_000), ("tpu-direct".into(), 10_000_000), ("helius".into(), 1_000), ("helius".into(), 10_000_000)]);
    for ((ln, raw), _, slot) in &probes {
        let (_, data, _) = buy_fields(raw);
        assert!(u64::from_le_bytes(data[2][3..11].try_into().unwrap()) == slot - LP_PAST && u64::from_le_bytes(data[5][16..24].try_into().unwrap()) == u64::MAX, "{ln}: every probe sent can only fail");
    }
    // no trigger / fire / position came of them; the landings: failed at the guard, the block position behind the agent sell
    assert!(h.ev("mh2_fire").is_empty() && h.m.open_positions() == 0);
    let sig_of = |raw: &Vec<u8>| { let mut s = [0u8; 64]; s.copy_from_slice(&raw[1..65]); s };
    h.fail(T0, 80, sig_of(&probes[0].0 .1), 2, 0x1900, 5_090);
    h.fail(T0 + 2, 4, sig_of(&probes[1].0 .1), 2, 0x1900, 905_000);
    let ld = h.ev("mh2_lane_probe_land");
    assert_eq!((ld.len(), ld[0]["lane"].as_str(), ld[0]["cu_price"].as_u64(), ld[0]["res"].as_str(), ld[0]["fee"].as_u64(), ld[0]["same_slot"].as_bool(), ld[0]["tx_behind"].as_i64(), ld[0]["agent_idx"].as_u64()),
        (2, Some("helius"), Some(1_000), Some("guard"), Some(5_090), Some(true), Some(29), Some(50)));
    assert_eq!((ld[1]["same_slot"].as_bool(), ld[1]["tx_behind"].is_null(), ld[1]["slots_after"].as_i64(), ld[1]["fees_total"].as_u64()), (Some(false), true, Some(1), Some(910_090)));
    assert!(ld[0]["ms_send_to_seen"].is_number());
    assert_eq!(h.m.led.cur.lane_probes, -910_090, "the probes' fees are in the wallet ledger");
    // THE FEE CAP (0.001 SOL): reached -> the probe ends by itself
    for p in &probes[2..] { h.fail(T0 + 3, 9, sig_of(&p.0 .1), 2, 0x1900, 905_000); }
    h.m.tick(T0 + 7);
    let end = h.ev("mh2_lane_probe_end");
    assert_eq!((end.len(), end[0]["why"].as_str(), end[0]["landed"].as_u64(), end[0]["cells"].as_array().map(|a| a.len())), (1, Some("fee_cap"), Some(6), Some(4)));
    assert_eq!((end[0]["cells"][0]["lane"].as_str(), end[0]["cells"][0]["cu_price"].as_u64(), end[0]["cells"][0]["sent"].as_u64(), end[0]["cells"][0]["landed"].as_u64(), end[0]["cells"][0]["same_slot"].as_u64()), (Some("helius"), Some(1_000), Some(2), Some(2), Some(1)));
    let n = h.m.sent.len();
    h.shred(T0 + 9, t.mint, true, 9000);
    assert_eq!(h.m.sent.len(), n, "ended: no more probes");
    // refused without the on-chain guard (a probe must fail AT it)
    let mut m = Mh2::test(S, USER, key());
    m.guard = None;
    m.ctl.can_send = true;
    m.apply("{}");
    m.apply(r#"{"mh2": "log", "mh2_lane_probe": {"n": 2, "lanes": ["a"], "cu_prices": [1000], "fee_cap": 0.01}}"#);
    assert!(m.test_ev("mh2_lane_probe_start")[0]["ok"] == false && m.lines.iter().any(|l| l.contains("MH2 LANE PROBE REFUSED")));
}

/// --mh2-only: the other arms' flags are refused at the start, and their send gates read the switch (their sends are off in code)
#[test]
fn dip64_mh2_only_disables_every_other_arm() {
    let a = |v: &[&str]| -> Vec<String> { std::iter::once("snipe_engine").chain(v.iter().copied()).map(String::from).collect() };
    // what an --mh2-only run takes
    assert!(mh2run::only_flags(&a(&["--mh2-only", "--mh2-control", "/root/dip/mh2.json", "--config", "x.toml", "--live", "--max-sol", "0.1", "--max-loss-sol", "0.5", "--buy-max-slot-delta", "2", "--fast-send", "--dip-log", "x.jsonl",
        "--dip-busy-poll", "--pin-core", "3", "--send-path", "staked-rpc", "--sell-path", "staked-rpc", "--sell-fallback-path", "tpu-direct", "--minutes", "0", "--profit-lock-min-sol", "1.0", "--profit-lock-frac", "0.30",
        "--sell-cu-limit", "120000", "--sell-retry-s", "1"])).is_ok());
    // every other arm's flags: T2 / re-arm / PD7 / SPLIT / DX1 / HM1 / MH1 / BT / WF1 / PF1 (the pre-send probe), LR1 and the regular
    // buys (the dip engine's models and modes), the shred fire, the landing probes, the observatory, the nonce fan-out, the buy fan-outs
    for f in ["--presend-live", "--presend-shadow", "--presend-live-routes", "--presend-live-rearm", "--presend-live-pd7v-list", "--presend-live-split", "--presend-live-devx-list", "--presend-live-hm1-preload",
        "--presend-live-mh1", "--presend-live-mh1-live-allow", "--presend-live-bt", "--presend-live-wf1", "--presend-live-ledger-control", "--presend-fpnb-log", "--dip-regular", "--dip-model", "--dip-m2",
        "--dip-shred-fire", "--dip-probe", "--dip-probe-paths", "--dip-dev-list", "--dip-defer", "--observatory", "--obs-rearm", "--nonce-fanout", "--nonce-accounts", "--react-watch", "--multi-send", "--also-send",
        "--route-by-client", "--probe-paths", "--junk-fanout", "--snipe-once", "--devage-selftest"] {
        let e = mh2run::only_flags(&a(&["--mh2-only", f, "x"])).expect_err(f).to_string();
        assert!(e.contains(f) && e.contains("belongs to another arm"), "{e}");
    }
    // the switch (this thread's: the tests run in parallel): the pre-send sender's gate refuses every try and setup of every pre-send
    // arm; the reactive fire writes nothing
    assert!(!mh2_only());
    MH2_ONLY_TEST.with(|c| c.set(Some(true)));
    assert!(mh2_only() && fast_fire_blocked(), "the reactive fire (regular / LR1 / shred fire / landing probes) writes nothing");
    MH2_ONLY_TEST.with(|c| c.set(None));
    assert!(!mh2_only() && !fast_fire_blocked());
    // (the pre-send sender's gate on a real probe: dip64_mh1_tests.rs dip64_mh2_only_blocks_the_presend_sender)
    // the resident memory reader (the Frankfurt box has 3.9 GB)
    let (rss, peak) = mh2run::rss_kb();
    assert!(rss > 1_000 && peak >= rss);
}

/// --mh2-only-replay's stand-in for the shreds: the unexecuted arrival carries the agent's instruction as the engine parses it
#[test]
fn dip64_agent_shred_arrival_parses() {
    for (sell, b) in [(true, 6123u16), (false, 9050)] {
        let a = mh2run::agent_shred_arrival(T0, 5, [7u8; 64], mint(3), sell, b);
        assert_eq!((a.executed, a.tx.keys[0]), (None, agent_signer()));
        let ix = &a.tx.ixs[0];
        assert_eq!(a.tx.keys[ix.program as usize], m1::pk(m1::MAYHEM_PROGRAM).unwrap());
        let accs: Vec<Pk> = ix.accounts.iter().map(|i| a.tx.keys[*i as usize]).collect();
        let p = m1::parse_agent_ix(&ix.data, &accs).unwrap();
        assert_eq!((p.sell, p.b, p.a, p.mint), (sell, b, 2400, Some(mint(3))));
    }
}

/// THE MONITOR'S SAMPLE (dipmon-go-64's MH2 block is tested on these records and lines): one scripted live run: a fire that fills and
/// takes profit on the agent's buy, a fire that does not fill, a graduated bag, a budget back to log, a lane probe. Written only with
/// DIP64_SAMPLE_OUT=<file stem> (<stem>.jsonl, <stem>.log); the scenario itself always runs
#[test]
fn dip64_monitor_sample() {
    let mut h = H::live(r#"{"mh2": "live", "mh2_send": "mh2_r3", "mh2_max_fills": 3}"#);
    h.m.apply(r#"{"mh2": "live", "mh2_send": "mh2_r3", "mh2_max_fills": 3, "mh2_lane_probe": {"n": 1, "lanes": ["helius", "tpu-direct"], "cu_prices": [1000, 400000], "gap_ms": 20, "fee_cap": 0.5}}"#);
    // 1. a fill 5 tx behind the sell; the agent's buy two slots later: sold, settled from the chain's deltas
    let mut a = h.token(1, T0);
    h.fill(&mut a, T0 + 1, 0, 5);
    let ida = h.m.test_pos(&a.mint).unwrap().0;
    let sg = h.shred(T0 + 3, a.mint, false, 5000);
    let e = a.agent(true, 5000);
    h.exec_sig(T0 + 3, 40, agent_signer(), sg, vec![e]);
    let tok = h.ev("mh2_fill")[0]["tokens"].as_u64().unwrap();
    h.exec(T0 + 3, 95, USER, vec![a.other(USER, false, tok as f64)]);
    h.m.on_msg(Up::Sold { mint: a.mint, id: ida, out: SellOut { sold_at: Some(T0 + 4), sigs: vec![("SELLA".into(), true, 0)], last: None, attempts: 1, last_qty: (0, true), first_send_us: None } });
    h.m.on_msg(Up::Deltas { mint: a.mint, id: ida, buy: Some((-59_210_580, 36_500, true)), sells: vec![("SELLA".into(), Some((65_500_000, 50_000, true)))], close: None });
    // 2. a fire whose three copies fail (the price was above the limit where they landed; one in the next slot)
    std::thread::sleep(Duration::from_millis(25));
    let mut b = h.token(2, T0 + 4);
    let n0 = h.m.sent.len();
    h.agent(&mut b, T0 + 5, 100, false, 6000);
    let sigs: Vec<[u8; 64]> = h.sent_sigs()[n0..].iter().copied().filter(|s| h.m.test_is_copy(s)).collect();
    assert_eq!(sigs.len(), 3);
    h.fail(T0 + 5, 140, sigs[0], 5, 6042, 36_500);
    h.fail(T0 + 5, 260, sigs[1], 5, 6042, 36_500);
    h.fail(T0 + 6, 12, sigs[2], 2, 0x1900, 36_500);
    // 3. a fill whose curve graduates: the bag is left
    std::thread::sleep(Duration::from_millis(25));
    let mut c = h.token(3, T0 + 6);
    h.fill(&mut c, T0 + 7, 1, 70);
    let idc = h.m.test_pos(&c.mint).unwrap().0;
    let mut g = c.other([0x45; 32], true, 1e9);
    g.vtok = m1::TOK_FLOOR as u64;
    h.exec(T0 + 8, 7, [0x45; 32], vec![g]);
    h.m.on_msg(Up::Deltas { mint: c.mint, id: idc, buy: Some((-59_120_580, 36_500, true)), sells: vec![], close: None });
    // 4. the third fill reaches mh2_max_fills: back to log by itself
    std::thread::sleep(Duration::from_millis(25));
    let mut d = h.token(4, T0 + 9);
    h.fill(&mut d, T0 + 10, 2, 130);
    assert_eq!(h.m.ctl.mode, mh2ctl::Mode::Log);
    // the lane probes that went out behind the agent sells: two land (failed at their guard)
    let lp: Vec<[u8; 64]> = h.sent_sigs().into_iter().filter(|s| !h.m.test_is_copy(s)).collect();
    for (i, s) in lp.iter().take(2).enumerate() { h.fail(T0 + 11, 30 + i as u64, *s, 2, 0x1900, if i == 0 { 5_090 } else { 41_000 }); }
    h.m.tick(T0 + 12);
    let st = h.m.status();
    assert!(st.contains("MH2 status: LOG (probe/live HELD)") && st.contains("BUDGET REACHED: max_fills") && st.contains("graduated 1"), "{st}");
    h.m.lines.push(st);
    let j = h.m.finish().expect("run_end.mh2");
    assert!(j["hist"].is_object() && j["hist"]["<=5"] == 1 && j["ctl_hist"].is_array() && j["fills"] == 3 && j["held_at_end"].as_array().is_some_and(|a| a.len() == 1), "{j}");
    h.m.recs.push(serde_json::json!({"ev": "run_end", "t": 1, "mh2": j}));
    assert!(!h.ev("mh2_position").is_empty() && !h.ev("mh2_unsold").is_empty() && !h.ev("mh2_budget").is_empty() && !h.ev("mh2_lane_probe_land").is_empty() && !h.ev("mh2_hour").is_empty());
    if let Ok(stem) = std::env::var("DIP64_SAMPLE_OUT") {
        std::fs::write(format!("{stem}.jsonl"), h.m.recs.iter().map(|r| r.to_string()).collect::<Vec<_>>().join("\n") + "\n").unwrap();
        std::fs::write(format!("{stem}.log"), h.m.lines.join("\n") + "\n").unwrap();
    }
}

/// dip64c, 5 Dec (found live on Frankfurt, run 94): the agent's transactions name most of their accounts through a lookup table (12
/// of the sell's 21, MEASURED on chain): the instruction's account indexes are into the FULL list, so the mint is found only with
/// the feed-resolved addresses. With the static keys alone the arm read another account as the mint and never triggered.
#[test]
fn dip64_agent_ix_accounts_through_a_lookup_table() {
    let mut h = H::new(r#"{"mh2": "log"}"#);
    let t = h.token(1, T0);
    // the sell of agent_shred_arrival, but only the signer, one filler and the program are static keys: the mint is LOADED
    let mut a = mh2run::agent_shred_arrival(T0 + 1, 5, [9u8; 64], t.mint, true, 6000);
    let keys = a.tx.keys.clone();                                   // 0 signer, 1..3 fillers, 4 the mint, 5 the program
    a.tx.keys = vec![keys[0], keys[1], keys[5]];                    // static: signer, filler 1, program
    a.tx.ixs[0].program = 2;
    // the full list = static (0, 1, 2) + loaded writable (3, 4: fillers 2 and 3) + loaded readonly (5: the mint)
    a.tx.lookups = vec![arbx::tx::Lookup { table: [0x77; 32], writable: vec![0, 1], readonly: vec![2] }];
    a.tx.loaded = Some((vec![keys[2], keys[3]], vec![t.mint]));
    a.tx.ixs[0].accounts = vec![0, 1, 3, 4, 5, 1, 3, 4, 1, 3];      // a Sell names the mint at account 4
    h.m.on_arrival(&a, &|_| None);
    let tr = h.ev("mh2_trigger");
    assert_eq!(tr.len(), 1, "the trigger is found through the loaded addresses");
    assert_eq!((tr[0]["mint"].as_str(), tr[0]["src"].as_str(), tr[0]["b"].as_u64(), tr[0]["pass"].as_bool()), (Some(b58(&t.mint).as_str()), Some("shred"), Some(6000), Some(true)));
    // the same tx from a feed that did NOT resolve its table: no guess at the accounts, no trigger, counted
    let mut u = mh2run::agent_shred_arrival(T0 + 1, 6, [10u8; 64], t.mint, true, 6000);
    u.tx.keys = a.tx.keys.clone(); u.tx.ixs[0].program = 2; u.tx.lookups = a.tx.lookups.clone(); u.tx.loaded = None; u.tx.ixs[0].accounts = a.tx.ixs[0].accounts.clone();
    h.m.on_arrival(&u, &|_| None);
    assert_eq!(h.ev("mh2_trigger").len(), 1);
    let _ = h.m.status();
    assert_eq!(h.ev("mh2_status").last().unwrap()["unresolved"].as_u64(), Some(1));
}
