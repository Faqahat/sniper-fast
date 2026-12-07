// ===================================================================================================================
// dip66 tests, the MH3-O ARM on the engine side (mh3arm.rs / mh3ctl.rs inside the MH2-R arm; a child of mh2arm: its private state).
// The rule's own tests (decide_o on tape cases, the limit, the paper, the budgets): src/mh3_tests.rs (lib). MH2 unchanged with "mh3"
// absent / "off": dip66_golden_tests.rs.
//   "off" / absent = silent; every key, its default and refusals; HELD at the first read; log: the trigger on ANOTHER wallet's
//   executed dump (never the agent's, never ours), its record (seller, drop1, v_after, rtv, age, agn, lead_ms), the paper, the chain;
//   a fire BYTE BY BYTE (one copy: CU 100,000 x 1,000, the slot deadline dump + 2, the non-idempotent account create, the min out at
//   1.02 x the post-dump price, no tip, the loaded-data limit last); the landing (tx behind the dump, buys by others before us); the
//   position, its exits (the agent's buy at shred sight in a later slot, the 12-slot timer, the reserve guard), the 50,000 sell with
//   the close inside, MH3's own wallet ledger (MH2's untouched); 6042; the budgets back to log; the caps; MH2 and MH3 together.
// ===================================================================================================================
use super::*;
use super::super::mh3ctl;
use super::super::mh2run;
use arbx::dip::TradeEvent;
use arbx::mh3;

const USER: Pk = [0x5Au8; 32];
const SELLER: Pk = [0x77u8; 32];
const BUYER: Pk = [0x78u8; 32];
const BH: [u8; 32] = [0x6C; 32];
const S: u64 = 1_000_000_000;
const T0: u64 = 499_000_000;
fn key() -> Arc<SigningKey> { Arc::new(SigningKey::from_bytes(&[0x67; 32])) }
fn agent_user() -> Pk { m1::pk(m1::AGENT_USER).unwrap() }
fn agent_signer() -> Pk { m1::pk(m1::AGENT_SIGNER).unwrap() }
fn mint(k: u8) -> Pk { let mut m = [k; 32]; m[30] = 0x67; m[31] = 0x66; m }
fn one() -> Recipe { Recipe { name: "mh3_one".into(), file: 0x66, cu_limit: 100_000, cu_price: 1_000, deadline_slots: 2, lanes: vec![LaneT { name: "staked-rpc".into(), tip: None, path: None }], dropped: Vec::new() } }
fn tx_us(slot: u64, idx: u64) -> u64 { 1_700_000_000_000_000_000 + slot * 214_500_000 + idx * 300_000 }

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
        m.m3.test_recipe = recipe;
        m.apply("{}");
        if keys != "{}" { m.apply(keys); }
        H { m, n: 0 }
    }
    fn sig(&mut self) -> [u8; 64] { self.n += 1; let mut s = [0u8; 64]; s[..8].copy_from_slice(&self.n.to_be_bytes()); s[8] = 0x67; s[9] = 0x66; s }
    fn exec_sig(&mut self, slot: u64, idx: u64, payer: Pk, sig: [u8; 64], trades: Vec<TradeEvent>) {
        let x = Arc::new(arbx::feeds::ExecInfo { index: idx, fee: 5_100, ok: true, trades, creates: Vec::new(), mayhem: false });
        let a = arbx::feeds::Arrival { feed: 0, slot, t_rx: tx_us(slot, idx), t_decoded: 0, executed: Some(true), tx: arbx::tx::Tx { sig, keys: vec![payer], ..Default::default() }, poh: None, raw: arbx::feeds::RawTx::None, exec: Some(x) };
        self.m.on_arrival(&a, &|_| None);
    }
    fn exec(&mut self, slot: u64, idx: u64, payer: Pk, trades: Vec<TradeEvent>) -> [u8; 64] { let s = self.sig(); self.exec_sig(slot, idx, payer, s, trades); s }
    /// an unexecuted sighting of `sig` (shreds) `us` microseconds before its execution's arrival time
    fn sighting(&mut self, slot: u64, idx: u64, sig: [u8; 64], us: u64) {
        let a = arbx::feeds::Arrival { feed: 3, slot, t_rx: tx_us(slot, idx) - us * 1_000, t_decoded: 0, executed: None, tx: arbx::tx::Tx { sig, keys: vec![SELLER], ..Default::default() }, poh: None, raw: arbx::feeds::RawTx::None, exec: None };
        self.m.on_arrival(&a, &|_| None);
    }
    fn shred(&mut self, slot: u64, m: Pk, sell: bool, b: u16) -> [u8; 64] {
        let s = self.sig();
        self.m.on_arrival(&mh2run::agent_shred_arrival(slot, tx_us(slot, 0), s, m, sell, b), &|_| None);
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
        let a = arbx::feeds::Arrival { feed: 0, slot, t_rx: tx_us(slot, idx), t_decoded: 0, executed: Some(false), tx: arbx::tx::Tx { sig, keys: vec![USER], ..Default::default() }, poh: None, raw: arbx::feeds::RawTx::None, exec: None };
        self.m.on_arrival(&a, &|_| None);
    }
    /// a Mayhem token the rule accepts: a 1.2 SOL pool (90% real), seen 900 slots, 20 agent trades
    fn token(&mut self, k: u8, s0: u64) -> Tk {
        let mut t = Tk { mint: mint(k), res: m1::Res { v: 1.2e9, k: 9e14, r: 1.08e9 } };
        self.m.core.preload(t.mint, mh2::Book::new(t.res, true, s0 - 900, s0 - 1, 20, s0 - 3));
        let a = t.other([0x41; 32], true, 2e6);
        self.exec(s0, 1, [0x41; 32], vec![a]);
        t
    }
    /// another wallet sells `share` x the pool's virtual tokens at (slot, idx): drop1 = 1 - (K / (K + share K))^2 (0.30 -> 40.8%)
    fn dump(&mut self, t: &mut Tk, slot: u64, idx: u64, share: f64) -> [u8; 64] { let k = t.res.k; let e = t.other(SELLER, false, k * share); self.exec(slot, idx, SELLER, vec![e]) }
    fn ev(&self, k: &str) -> Vec<serde_json::Value> { self.m.test_ev(k) }
    fn lines_has(&self, s: &str) -> bool { self.m.lines.iter().any(|l| l.contains(s)) }
    fn sent_sigs(&self) -> Vec<[u8; 64]> { self.m.sent.iter().map(|x| { let mut s = [0u8; 64]; s.copy_from_slice(&x.1[1..65]); s }).collect() }
    /// a dump at (slot, 100) that fires; our copy fills `behind` tx behind it (another wallet's small buy lands first when `contest`)
    fn fill(&mut self, t: &mut Tk, slot: u64, behind: u64, contest: bool) -> u64 {
        let n0 = self.m.sent.len();
        self.dump(t, slot, 100, 0.30);
        let sigs = self.sent_sigs()[n0..].to_vec();
        assert_eq!(sigs.len(), 1, "one copy: {:?}", self.ev("mh3_trigger").last());
        if contest { let e = t.other(BUYER, true, 1e6); self.exec(slot, 101, BUYER, vec![e]); }
        let size = self.ev("mh3_fire").last().unwrap()["size"].as_u64().unwrap();
        let e = t.other(USER, true, size as f64 / 1.0125);
        let tok = e.tok;
        self.exec_sig(slot, 101 + behind, USER, sigs[0], vec![e]);
        tok
    }
}

/// "mh3" ABSENT or "off" = NOTHING of MH3: no record, no line, no send, no status, no run_end part, no book (MH2 not used either)
#[test]
fn dip66_mh3_absent_and_off_are_silent() {
    for keys in ["{}", r#"{"mh3": "off"}"#, r#"{"mh3": "off", "mh3_size": 0.05, "mh3_send": "mh3_one"}"#] {
        let mut h = H::make(keys, Some(one()));
        assert!(!h.m.m3.ctl.used && !h.m.active(), "{keys}");
        let mut t = Tk { mint: mint(1), res: m1::Res { v: 1.2e9, k: 9e14, r: 1.08e9 } };
        h.agent(&mut t, T0, 5, false, 6000);
        h.dump(&mut t, T0 + 1, 9, 0.30);
        h.m.tick(T0 + 4);
        assert!(h.m.recs.is_empty() && h.m.lines.is_empty() && h.m.sent.is_empty() && h.m.test_take_cmds().is_empty() && h.m.core.books.is_empty(), "{keys}");
        assert_eq!(h.m.status(), "");
        assert!(h.m.finish().is_none() && h.m.finish3().is_none() && h.m.idle());
    }
}

/// EVERY KEY: absent = the study's MH3-O value; a value in range applies; a bad one is refused (record + line) and the old one stays
#[test]
fn dip66_mh3_keys_defaults_and_refusals() {
    let d = mh3ctl::Keys::defaults(u64::MAX);
    assert_eq!((d.p.drop, d.p.limit_post, d.p.size, d.p.v_lo, d.p.v_hi, d.p.reserve_min, d.p.min_age, d.p.min_agn, d.p.exit_slots, d.p.tp), (0.35, 1.02, 20_000_000, 0.25e9, 2.4e9, 0.30, 60, 10, 12, 1.0));
    assert_eq!((d.copies, d.tip_max, d.exit_shred, d.max_pos, d.fps, d.sell_fee, d.sell_tip, d.send.clone()), (1, 100_000, true, 12, 6, 50_000, None, None));
    assert_eq!(d.bud, mh3::Budgets { max_fills: 300, loss_cap: 100_000_000, fee_cap: 100_000_000, sell_fail_max: 3 });
    assert_eq!(mh3ctl::Keys::defaults(10_000_000).p.size, 10_000_000, "--max-sol caps the size");
    let c = mh3ctl::ctl_parse(br#"{"mh3": "live", "mh3_send": "mh3_one", "mh3_copies": 2, "mh3_tip_max": 0, "mh3_drop": 0.4, "mh3_limit_post": 1.05, "mh3_size": 0.05, "mh3_pool": [0.3, 2.0],
        "mh3_reserve_min": 0.35, "mh3_min_age": 90, "mh3_min_agn": 15, "mh3_exit_slots": 10, "mh3_tp": 1.1, "mh3_exit_shred": "off", "mh3_max_pos": 4, "mh3_fps": 2, "mh3_sell_fee": 40000,
        "mh3_sell_tip": 5000, "mh3_max_fills": 50, "mh3_loss_cap": 0.3, "mh3_fee_cap": 0.05, "mh3_sell_fail_max": 2}"#, S).unwrap();
    assert!(c.errs.is_empty(), "{:?}", c.errs);
    let mut st = mh3ctl::State::new(true, S, None);
    st.apply(Ok(mh3ctl::ctl_parse(b"{}", S).unwrap()), "t");
    assert!(!st.used);
    st.apply(Ok(mh3ctl::ctl_parse(br#"{"mh3": "log"}"#, S).unwrap()), "t");
    let outs = st.apply(Ok(c), "t");
    let k = &st.k;
    assert_eq!((st.mode, k.send.as_deref(), k.copies, k.tip_max, k.p.drop, k.p.limit_post, k.p.size, k.p.v_lo, k.p.v_hi, k.p.reserve_min, k.p.min_age, k.p.min_agn),
        (mh3ctl::Mode::Live, Some("mh3_one"), 2, 0, 0.4, 1.05, 50_000_000, 0.3e9, 2.0e9, 0.35, 90, 15));
    assert_eq!((k.p.exit_slots, k.p.tp, k.exit_shred, k.max_pos, k.fps, k.sell_fee, k.sell_tip), (10, 1.1, false, 4, 2, 40_000, Some(5_000)));
    assert_eq!(k.bud, mh3::Budgets { max_fills: 50, loss_cap: 300_000_000, fee_cap: 50_000_000, sell_fail_max: 2 });
    let ch = outs.iter().find(|o| o.rec["ok"] == true).expect("the change record");
    assert_eq!((ch.rec["dip66"]["mh3"].as_str(), ch.rec["was"]["dip66"]["mh3"].as_str(), ch.rec["dip66"]["mh3_drop"].as_f64()), (Some("live"), Some("log"), Some(0.4)));
    assert!(ch.line.starts_with("  PRESEND LIVE LEDGER MODES dip66: mh3 \"log\" -> \"live\"") && ch.line.contains("MH3 LIVE"), "{}", ch.line);
    // probe never buys more than 0.02 SOL
    st.apply(Ok(mh3ctl::ctl_parse(br#"{"mh3": "probe", "mh3_size": 0.05}"#, S).unwrap()), "t");
    assert_eq!((st.mode, st.size_over()), (mh3ctl::Mode::Probe, Some(20_000_000)));
    st.apply(Ok(mh3ctl::ctl_parse(br#"{"mh3": "log"}"#, S).unwrap()), "t");
    assert_eq!((st.mode, st.k.clone()), (mh3ctl::Mode::Log, mh3ctl::Keys::defaults(S)));
    for (bad, key) in [(r#"{"mh3": "on"}"#, "mh3"), (r#"{"mh3_drop": 0.99}"#, "mh3_drop"), (r#"{"mh3_limit_post": 2}"#, "mh3_limit_post"), (r#"{"mh3_size": 0.5}"#, "mh3_size"), (r#"{"mh3_pool": [2.4, 0.25]}"#, "mh3_pool"),
        (r#"{"mh3_pool": [0.25, 0.7, 2.4]}"#, "mh3_pool"), (r#"{"mh3_reserve_min": 1}"#, "mh3_reserve_min"), (r#"{"mh3_min_age": -1}"#, "mh3_min_age"), (r#"{"mh3_exit_slots": 0}"#, "mh3_exit_slots"),
        (r#"{"mh3_tp": 9}"#, "mh3_tp"), (r#"{"mh3_exit_shred": "yes"}"#, "mh3_exit_shred"), (r#"{"mh3_max_pos": 65}"#, "mh3_max_pos"), (r#"{"mh3_fps": 0}"#, "mh3_fps"), (r#"{"mh3_send": "Bad Name"}"#, "mh3_send"),
        (r#"{"mh3_copies": 9}"#, "mh3_copies"), (r#"{"mh3_tip_max": 0.02}"#, "mh3_tip_max"), (r#"{"mh3_sell_fee": 100}"#, "mh3_sell_fee"), (r#"{"mh3_sell_tip": 5}"#, "mh3_sell_tip"),
        (r#"{"mh3_max_fills": 0}"#, "mh3_max_fills"), (r#"{"mh3_loss_cap": 0}"#, "mh3_loss_cap"), (r#"{"mh3_fee_cap": "x"}"#, "mh3_fee_cap"), (r#"{"mh3_sell_fail_max": 0}"#, "mh3_sell_fail_max")] {
        let text = format!("{{\"mh3\": \"log\", {}", &bad[1..]);
        let text = if key == "mh3" { bad.to_string() } else { text };
        let c = mh3ctl::ctl_parse(text.as_bytes(), S).unwrap();
        assert_eq!(c.errs.iter().map(|e| e.0).collect::<Vec<_>>(), vec![key], "{bad}");
        let was = st.k.clone();
        let outs = st.apply(Ok(c), "t");
        assert!(outs.iter().any(|o| o.rec["ok"] == false && o.rec["key"] == key && o.rec["dip66"] == true && o.line.contains("REFUSED")), "{bad}");
        assert_eq!(st.k, was, "{bad}: the old value stays");
    }
    // a misspelled key is refused aloud (the others apply)
    let c = mh3ctl::ctl_parse(br#"{"mh3": "log", "mh3_max_fill": 5, "mh3_drop": 0.4}"#, S).unwrap();
    assert_eq!((c.errs.len(), c.errs[0].0, c.drop.clone()), (1, "mh3_unknown_key", super::super::pslive::ps55_mh1::Kv::Val(0.4)));
    assert!(c.errs[0].1.contains("\"mh3_max_fill\" is not an MH3 key"));
    assert_eq!(st.state().iter().map(|x| x.0).collect::<Vec<_>>(), mh3ctl::KEYS.to_vec(), "every key in the state, in order");
    // a size above --max-sol; probe / live in a run that does not send; a run without the slot guard cannot send
    assert_eq!(mh3ctl::ctl_parse(br#"{"mh3_size": 0.05}"#, 30_000_000).unwrap().errs.len(), 1);
    let mut ns = mh3ctl::State::new(false, u64::MAX, None);
    ns.apply(Ok(mh3ctl::ctl_parse(b"{}", S).unwrap()), "t");
    let outs = ns.apply(Ok(mh3ctl::ctl_parse(br#"{"mh3": "live"}"#, S).unwrap()), "t");
    assert!(ns.mode == mh3ctl::Mode::Log && outs.iter().any(|o| o.line.contains("REFUSED (the run does not send")));
    assert!(!Mh2::new(true, S, USER, key(), None, None, None, None, None, None).m3.ctl.can_send);
    // MH3's keys never touch MH2's, and MH2's never MH3's
    let mut h = H::make(r#"{"mh3": "log", "mh3_drop": 0.5}"#, None);
    assert!(!h.m.ctl.used && h.m.ctl.k == mh2ctl::Keys::defaults(S));
    h.m.apply(r#"{"mh2": "log", "mh2_drop": 0.3, "mh3": "log"}"#);
    assert_eq!((h.m.ctl.k.p.drop, h.m.m3.ctl.k.p.drop), (0.3, 0.35));
}

/// THE HELD RULE: probe / live in the file at the FIRST read stay at log until the key reads something else
#[test]
fn dip66_mh3_held_at_the_first_read() {
    for mode in ["live", "probe"] {
        let mut m = Mh2::test(S, USER, key());
        m.apply(&format!(r#"{{"mh3": "{mode}", "mh3_send": "mh3_one"}}"#));
        assert_eq!((m.m3.ctl.mode, m.m3.ctl.held, m.m3.ctl.used), (mh3ctl::Mode::Log, true, true));
        assert!(m.lines.iter().any(|l| l.contains(&format!("\"mh3\": \"{mode}\" is HELD at log (present at the first read)"))), "{:?}", m.lines);
        m.apply(&format!(r#"{{"mh3": "{mode}", "mh3_send": "mh3_one"}}"#));
        assert_eq!(m.m3.ctl.mode, mh3ctl::Mode::Log);
        m.apply(r#"{"mh3": "LIVE"}"#);
        m.apply(&format!(r#"{{"mh3": "{mode}"}}"#));
        assert_eq!(m.m3.ctl.mode, mh3ctl::Mode::Log, "a bad value does not release it");
        m.apply(r#"{"mh3": "log"}"#);
        m.apply(&format!(r#"{{"mh3": "{mode}"}}"#));
        assert_eq!((m.m3.ctl.mode.s(), m.m3.ctl.held), (mode, false));
        assert!(m.ctl.mode == mh2ctl::Mode::Off && !m.ctl.used, "MH2 untouched");
    }
}

/// LOG: another wallet's dump -> mh3_trigger (seller, drop1, v_after, rtv, age, agn, lead_ms) and the paper; the agent's own dump,
/// our own sell, a small sell: no trigger; a second dump while the paper chain holds the token: paper_open; NOTHING is sent
#[test]
fn dip66_mh3_log_trigger_and_paper() {
    let mut h = H::make(r#"{"mh3": "log"}"#, None);
    assert!(h.lines_has("DIP66 MH3-O") && h.ev("mh3_start").len() == 1 && h.m.m3.ctl.used);
    let mut t = h.token(1, T0);
    // a 10% sell by another wallet: no trigger
    let k = t.res.k;
    let e = t.other(SELLER, false, k * 0.05);
    h.exec(T0 + 1, 3, SELLER, vec![e]);
    assert!(h.ev("mh3_trigger").is_empty());
    // the agent's big sell: never an MH3 trigger (that is MH2's arm)
    h.agent(&mut t, T0 + 1, 5, false, 3000);
    assert!(h.ev("mh3_trigger").is_empty());
    // our own wallet's big sell: never
    let k = t.res.k;
    let e = t.other(USER, false, k * 0.5);
    h.exec(T0 + 1, 7, USER, vec![e]);
    assert!(h.ev("mh3_trigger").is_empty());
    // another wallet's 41% dump, seen in the shreds 1.2 ms before its execution arrived
    let mut t2 = h.token(2, T0 + 2);
    let pre = t2.res;
    let sg = h.sig();
    h.sighting(T0 + 3, 100, sg, 1_200);
    let kk = t2.res.k;
    let e = t2.other(SELLER, false, kk * 0.30);
    let post = t2.res;
    h.exec_sig(T0 + 3, 100, SELLER, sg, vec![e]);
    let tr = h.ev("mh3_trigger");
    assert_eq!(tr.len(), 1);
    let r = &tr[0];
    assert_eq!((r["kind"].as_str(), r["src"].as_str(), r["seller"].as_str(), r["slot"].as_u64(), r["idx"].as_u64(), r["pass"].as_bool(), r["would_fire"].as_bool(), r["paper"].as_bool(), r["mode"].as_str()),
        (Some("mh3"), Some("exec"), Some(b58(&SELLER).as_str()), Some(T0 + 3), Some(100), Some(true), Some(true), Some(true), Some("log")));
    let drop = 1.0 - post.price() / pre.price();
    assert!((r["drop1"].as_f64().unwrap() - drop).abs() < 1e-9 && drop > 0.40 && drop < 0.42, "{r}");
    assert!((r["v_after"].as_f64().unwrap() - post.v / 1e9).abs() < 1e-9 && (r["rtv"].as_f64().unwrap() - m1::reserve_ratio(post.k)).abs() < 1e-9);
    assert_eq!((r["age"].as_u64(), r["agn"].as_u64(), r["act20"].as_u64(), r["size"].as_u64(), r["seen_first"].as_bool()), (Some(901), Some(20), Some(1), Some(20_000_000), Some(true)));
    assert!((r["lead_ms"].as_f64().unwrap() - 1.2).abs() < 1e-9, "{r}");
    let (mo, _, _) = pl::limit_min_out(post.v as u64, post.k as u64, 20_000_000, arbx::presend::fee_rate(95, 30), -0.02).unwrap();
    assert_eq!(r["min_out"].as_u64(), Some(mo));
    // a second dump of the token while its paper position is open: a trigger that would NOT fire (one position per token)
    h.dump(&mut t2, T0 + 4, 20, 0.30);
    let tr = h.ev("mh3_trigger");
    assert_eq!((tr.len(), tr[1]["pass"].as_bool(), tr[1]["would_fire"].as_bool(), tr[1]["why"].as_str(), tr[1]["paper"].as_bool()), (2, Some(true), Some(false), Some("paper_open"), Some(false)));
    // the paper once every row's exit is over: rows 30 / 60 / 110 / next + the grid + the expectation
    for s in [T0 + 10, T0 + 20, T0 + 30] { h.m.tick(s); }
    let p = h.ev("mh3_paper");
    assert_eq!((p.len(), p[0]["id"].as_u64(), p[0]["x_idx"].as_u64(), p[0]["fired"].as_bool(), p[0]["chain"].as_bool()), (1, r["id"].as_u64(), Some(100), Some(false), Some(true)));
    assert_eq!(p[0]["rows"].as_array().unwrap().iter().map(|x| x["row"].as_str().unwrap().to_string()).collect::<Vec<_>>(), ["30", "60", "110", "next"]);
    assert_eq!(p[0]["grid"].as_array().unwrap().len(), 12);
    assert!(p[0]["exp"]["f"].as_f64().unwrap() > 0.0 && p[0]["act"].is_null(), "{}", p[0]);
    // nothing sent; the status line and record; the token free again after the chain row's exit
    assert!(h.m.sent.is_empty() && h.m.test_take_cmds().is_empty() && h.m.idle());
    assert!(!h.m.m3.paper.chain_open(&t2.mint, T0 + 30));
    let st = h.m.status();
    assert!(st.starts_with("  MH3 status: LOG | non-agent sells on books 3 triggers 2 pass 2 would-fire 1 | fires 0"), "{st}");
    assert!(st.contains("| paper n 1 rows 30:") && st.contains("lead_ms p50 1.20 (seen first 1/2)") && st.contains("not-fired {paper_open 1}"), "{st}");
    let sr = h.ev("mh3_status");
    assert_eq!((sr[0]["mode"].as_str(), sr[0]["triggers"].as_u64(), sr[0]["would_fire"].as_u64(), sr[0]["paper"]["n"].as_u64(), sr[0]["budgets"]["max_fills"].as_u64()), (Some("log"), Some(2), Some(1), Some(1), Some(300)));
    // MH2 was never used: none of its records, and run_end has MH3's part only
    assert!(h.m.recs.iter().all(|r| !r["ev"].as_str().unwrap_or("").starts_with("mh2_")));
    let end = h.m.finish3().expect("run_end.mh3");
    assert_eq!((end["mode"].as_str(), end["keys"]["mh3_drop"].as_f64()), (Some("log"), Some(0.35)));
    assert!(h.m.finish().is_none());
}

/// A FIRE, BYTE BY BYTE (probe, the profile mh3_one: staked-rpc, CU 100,000 x 1,000, no tip, deadline + 2) and its landing: tx behind
/// the dump, buys by others between it and us
#[test]
fn dip66_mh3_fire_bytes_and_landing() {
    let mut h = H::make(r#"{"mh3": "log"}"#, Some(one()));
    h.m.apply(r#"{"mh3": "probe", "mh3_size": 0.05}"#);
    assert_eq!(h.m.m3.ctl.mode, mh3ctl::Mode::Probe);
    assert!(h.lines_has("MH3 SEND RECIPE: profile mh3_one | 1 copy(ies) on staked-rpc | CU limit 100000 x price 1000 = 5100 lamports per failed copy"), "{:?}", h.m.lines);
    let mut t = h.token(1, T0);
    let kk = t.res.k;
    let e = t.other(SELLER, false, kk * 0.30);
    let post = t.res;
    let sg = h.exec(T0 + 1, 100, SELLER, vec![e]);
    let tr = &h.ev("mh3_trigger")[0];
    assert_eq!((tr["would_fire"].as_bool(), tr["fired"].as_u64(), tr["sig"].as_str().map(String::from)), (Some(true), Some(1), Some(bs58::encode(&sg).into_string())));
    let f = &h.ev("mh3_fire")[0];
    // probe: the size is capped at 0.02 SOL whatever mh3_size says
    assert_eq!((f["slot"].as_u64(), f["idx"].as_u64(), f["deadline"].as_u64(), f["size"].as_u64(), f["sp"].as_str(), f["cu_limit"].as_u64(), f["mode"].as_str()),
        (Some(T0 + 1), Some(100), Some(T0 + 3), Some(20_000_000), Some("mh3_one"), Some(100_000), Some("probe")));
    let (min_out, _, _) = pl::limit_min_out(post.v as u64, post.k as u64, 20_000_000, arbx::presend::fee_rate(95, 30), -0.02).unwrap();
    assert_eq!(f["min_out"].as_u64(), Some(min_out));
    assert_eq!(h.m.sent.len(), 1);
    let (lane_n, raw) = h.m.sent[0].clone();
    assert_eq!(lane_n, "staked-rpc");
    let (tx, _) = arbx::tx::parse_wire(&raw).unwrap();
    let progs: Vec<Pk> = tx.ixs.iter().map(|ix| tx.keys[ix.program as usize]).collect();
    let data: Vec<Vec<u8>> = tx.ixs.iter().map(|ix| ix.data.clone()).collect();
    let (cb, ata_prog) = (pk("ComputeBudget111111111111111111111111111111"), pk("ATokenGPvbdGVxr1b2hvZbsiqW5xWH25efTNsLJA8knL"));
    assert_eq!(progs.len(), 6, "no tip");
    assert_eq!(tx.keys[0], USER);
    assert_eq!((progs[0], data[0].clone()), (cb, [vec![2u8], 100_000u32.to_le_bytes().to_vec()].concat()));
    assert_eq!((progs[1], data[1].clone()), (cb, [vec![3u8], 1_000u64.to_le_bytes().to_vec()].concat()));
    assert_eq!(progs[2], *LIGHTHOUSE);
    assert_eq!(u64::from_le_bytes(data[2][3..11].try_into().unwrap()), T0 + 3, "the deadline: the dump's slot + 2");
    assert_eq!((progs[3], data[3].clone()), (ata_prog, vec![0u8]), "the NON-idempotent create");
    assert_eq!((progs[4], data[4].clone()), (ata_prog, vec![1u8]));
    assert_eq!(progs[5], *snipe::PUMP);
    assert_eq!((u64::from_le_bytes(data[5][8..16].try_into().unwrap()), u64::from_le_bytes(data[5][16..24].try_into().unwrap())), (20_000_000, min_out));
    assert_eq!(tx.keys[tx.ixs[5].accounts[1] as usize], t.mint);
    // MH3's own bytes are MH2's copy builder's: the same function with MH3's numbers
    let (ixs, _) = copy_ixs(USER, t.mint, 20_000_000, min_out, 100_000, 1_000, T0 + 3, GuardEnc { disc: 15, op: 5, acct: false }, None, None);
    assert_eq!(build::sign(&build::compile_v0(USER, &ixs, BH, &[], &[]).unwrap(), &key()), raw);
    // the landing: another wallet bought 1 tx behind the dump; our copy fills 12 tx behind it
    let e = t.other(BUYER, true, 1e6);
    h.exec(T0 + 1, 101, BUYER, vec![e]);
    let eb = t.other(USER, true, 20_000_000.0 / 1.0125);
    let tok = eb.tok;
    h.exec_sig(T0 + 1, 113, USER, h.sent_sigs()[0], vec![eb]);
    assert!(tok >= min_out);
    let fl = &h.ev("mh3_fill")[0];
    assert_eq!((fl["tokens"].as_u64(), fl["dump_slot"].as_u64(), fl["dump_idx"].as_u64(), fl["tx_behind"].as_i64(), fl["same_slot"].as_bool(), fl["buys_before"].as_u64(), fl["mode"].as_str()),
        (Some(tok), Some(T0 + 1), Some(100), Some(12), Some(true), Some(1), Some("probe")));
    let cp = &h.ev("mh3_copy")[0];
    assert_eq!((cp["res"].as_str(), cp["tx_behind"].as_i64(), cp["same_slot"].as_bool(), cp["dump_idx"].as_u64(), cp["buys_before"].as_u64(), cp["cu_price"].as_u64()), (Some("ok"), Some(12), Some(true), Some(100), Some(1), Some(1_000)));
    assert_eq!(h.ev("mh3_fire_end")[0]["filled"], true);
    assert!(h.m.test_pos(&t.mint).is_some() && h.m.m3.led.open_n() == 1 && h.m.led.open_n() == 0, "MH3's ledger, not MH2's");
    // with the run's loaded-data limit: the same bytes plus SetLoadedAccountsDataSizeLimit last
    let mut h2 = H::make(r#"{"mh3": "log"}"#, Some(one()));
    h2.m.ll = Some(16_777_216);
    h2.m.apply(r#"{"mh3": "probe"}"#);
    let mut t2 = h2.token(2, T0);
    h2.dump(&mut t2, T0 + 1, 100, 0.30);
    let (tx2, _) = arbx::tx::parse_wire(&h2.m.sent[0].1).unwrap();
    assert_eq!(tx2.ixs.len(), 7);
    assert_eq!(tx2.keys[tx2.ixs[6].program as usize], cb);
    assert_eq!(tx2.ixs[6].data, [vec![4u8], 16_777_216u32.to_le_bytes().to_vec()].concat());
}

/// THE POSITION: the agent's next buy (a later slot than the dump) seen in the shreds at >= entry -> sold at once (50,000 fee, the close
/// inside once the deadline is over); the wallet deltas -> mh3_position in MH3's ledger; the timer at 12 slots; the reserve guard
#[test]
fn dip66_mh3_exits_and_position() {
    // 1. tp at shred sight, two slots after the dump (the deadline dump + 2 is not over: the account stays open, closed after)
    let mut h = H::make(r#"{"mh3": "log"}"#, Some(one()));
    h.m.apply(r#"{"mh3": "probe"}"#);
    let mut t = h.token(1, T0);
    let tok = h.fill(&mut t, T0 + 1, 12, false);
    // an agent buy IN THE DUMP'S SLOT never sells (a later slot is required)
    h.shred(T0 + 1, t.mint, false, 2000);
    assert!(h.ev("mh3_exit").is_empty());
    h.m.test_take_cmds();
    let sg = h.shred(T0 + 3, t.mint, false, 2000);
    let ex = h.ev("mh3_exit");
    assert_eq!((ex.len(), ex[0]["why"].as_str(), ex[0]["src"].as_str(), ex[0]["slot"].as_u64(), ex[0]["slots_held"].as_i64(), ex[0]["keep_ata"].as_bool()), (1, Some("tp"), Some("shred"), Some(T0 + 3), Some(2), Some(true)));
    let cmds = h.m.test_take_cmds();
    let sell = cmds.iter().find_map(|c| match c { Cmd::Sell { mint, tokens, keep_ata, cu_price, .. } => Some((*mint, *tokens, *keep_ata, *cu_price)), _ => None }).expect("the sell");
    assert_eq!(sell, (t.mint, tok, true, 45_000 * 1_000_000 / 120_000));
    let e = t.agent(true, 2000);
    h.exec_sig(T0 + 3, 40, agent_signer(), sg, vec![e]);
    let es = t.other(USER, false, tok as f64);
    h.exec(T0 + 3, 95, USER, vec![es]);
    assert_eq!(h.ev("mh3_sell_land")[0]["tx_behind_agent_buy"].as_i64(), Some(54));
    let id = h.m.test_pos(&t.mint).unwrap().0;
    assert_eq!(arm_of(id), Arm::Mh3);
    h.m.on_msg(Up::Sold { mint: t.mint, id, out: SellOut { sold_at: Some(T0 + 4), sigs: vec![("SELL3".into(), true, 0)], last: None, attempts: 1, last_qty: (0, true), first_send_us: None } });
    assert!(h.m.test_take_cmds().iter().any(|c| matches!(c, Cmd::Deltas { close: true, .. })), "the kept-open account is closed with the settlement");
    h.m.on_msg(Up::Deltas { mint: t.mint, id, buy: Some((-22_400_000, 5_100, true)), sells: vec![("SELL3".into(), Some((23_900_000, 50_000, true)))], close: Some(("CL".into(), Some((2_069_080, 5_000, true)))) });
    let p = &h.ev("mh3_position")[0];
    assert_eq!((p["result"].as_str(), p["exit"].as_str(), p["buy_delta"].as_i64(), p["sell_delta"].as_i64(), p["close_delta"].as_i64(), p["net"].as_i64(), p["mode"].as_str(), p["sell_slots_after_exit"].as_i64()),
        (Some("sold"), Some("tp"), Some(-22_400_000), Some(23_900_000), Some(2_069_080), Some(3_569_080), Some("probe"), Some(0)));
    assert_eq!((h.m.m3.led.total.net(), h.m.led.total.net(), h.m.m3.fills, h.m.fills), (3_569_080, 0, 1, 0), "MH3's ledger only");
    assert!(h.lines_has("MH3 POSITION") && h.m.status().contains("wallet (MH3 run): net +0.003569 SOL (positions +0.003569 over 1, 1 wins"), "{}", h.m.status());
    // the paper's actual row: our real fill, sold by the sale model
    h.m.tick(T0 + 40);
    let pr = h.ev("mh3_paper");
    let a = &pr[0]["act"];
    assert_eq!((pr[0]["fired"].as_bool(), a["res"].as_str(), a["idx"].as_u64(), a["paper_fill"].as_bool(), a["r"]["fill"].as_bool(), a["r"]["exit"].as_str()), (Some(true), Some("ok"), Some(113), Some(true), Some(true), Some("tp")));

    // 2. THE TIMER: 12 slots after the fill (the close inside the sell: the deadline is over)
    let mut h = H::make(r#"{"mh3": "log"}"#, Some(one()));
    h.m.apply(r#"{"mh3": "probe"}"#);
    let mut t = h.token(2, T0);
    h.fill(&mut t, T0 + 1, 30, true);
    assert_eq!(h.ev("mh3_fill")[0]["buys_before"].as_u64(), Some(1));
    h.m.test_take_cmds();
    h.m.tick(T0 + 12);
    assert!(h.ev("mh3_exit").is_empty());
    h.m.tick(T0 + 13);
    let ex = h.ev("mh3_exit");
    assert_eq!((ex[0]["why"].as_str(), ex[0]["src"].as_str(), ex[0]["slots_held"].as_i64(), ex[0]["keep_ata"].as_bool()), (Some("timer"), Some("clock"), Some(12), Some(false)));
    assert!(h.m.test_take_cmds().iter().any(|c| matches!(c, Cmd::Sell { keep_ata: false, .. })));

    // 3. THE RESERVE GUARD while we hold; "mh3_exit_slots" moves the timer
    let mut h = H::make(r#"{"mh3": "log"}"#, Some(one()));
    h.m.apply(r#"{"mh3": "probe", "mh3_exit_slots": 5}"#);
    let mut t = h.token(3, T0);
    h.fill(&mut t, T0 + 1, 3, false);
    h.m.test_take_cmds();
    let want_k = m1::TOK_FLOOR / 0.75;
    let sol = t.res.v * (t.res.k - want_k) / want_k;
    h.exec(T0 + 2, 7, BUYER, vec![t.other(BUYER, true, sol)]);
    assert_eq!((h.ev("mh3_exit")[0]["why"].as_str(), h.ev("mh3_exit")[0]["src"].as_str()), (Some("reserve"), Some("exec")));
    let mut t4 = h.token(4, T0);
    h.fill(&mut t4, T0 + 1, 3, false);
    h.m.tick(T0 + 6);
    assert_eq!(h.ev("mh3_exit")[1]["why"].as_str(), Some("timer"));
    assert!(h.m.status().contains("reserve guard 0.30: skips 0 exits 1"));
}

/// A COPY REFUSED BY THE LIMIT (pump's 6042: someone bought first) costs its fee in MH3's ledger; the paper's actual row says no fill;
/// THE BUDGETS send MH3 back to LOG by itself (held), a Telegram alert; MH2 keeps its own (log) in the same run
#[test]
fn dip66_mh3_6042_and_budgets() {
    let mut h = H::make(r#"{"mh2": "log", "mh3": "log"}"#, Some(one()));
    h.m.apply(r#"{"mh2": "log", "mh3": "probe", "mh3_max_fills": 1}"#);
    let mut t = h.token(1, T0);
    let n0 = h.m.sent.len();
    h.dump(&mut t, T0 + 1, 100, 0.30);
    let sig = h.sent_sigs()[n0];
    let e = t.other(BUYER, true, 6e7);
    h.exec(T0 + 1, 101, BUYER, vec![e]);
    h.fail(T0 + 1, 130, sig, 5, 6042, 5_100);
    let cp = &h.ev("mh3_copy")[0];
    assert_eq!((cp["res"].as_str(), cp["tx_behind"].as_i64(), cp["buys_before"].as_u64(), cp["fee"].as_u64()), (Some("6042"), Some(29), Some(1), Some(5_100)));
    assert_eq!((h.m.m3.led.total.failed_tries, h.m.led.total.failed_tries, h.m.test_pos(&t.mint).is_none()), (-5_100, 0, true));
    h.m.tick(T0 + 40);
    let a = &h.ev("mh3_paper")[0]["act"];
    assert_eq!((a["res"].as_str(), a["paper_fill"].as_bool(), a["r"]["fill"].as_bool()), (Some("6042"), Some(false), Some(false)));
    // one fill trips mh3_max_fills = 1: back to log, held; MH2 untouched
    let mut t2 = h.token(2, T0 + 50);
    h.fill(&mut t2, T0 + 51, 5, false);
    assert_eq!((h.m.m3.ctl.mode, h.m.m3.ctl.latch, h.m.m3.ctl.held, h.m.ctl.mode), (mh3ctl::Mode::Log, Some("max_fills"), true, mh2ctl::Mode::Log));
    let b = h.ev("mh3_budget");
    assert_eq!((b.len(), b[0]["budget"].as_str(), b[0]["mode"].as_str(), b[0]["kind"].as_str()), (1, Some("max_fills"), Some("probe"), Some("mh3")));
    assert!(h.lines_has("MH3 BUDGET REACHED (max_fills") && h.lines_has("PRESEND LIVE LEDGER MODES dip66: mh3 \"probe\" -> \"log\" (budget max_fills)"));
    assert!(h.m.test_take_cmds().iter().any(|c| matches!(c, Cmd::Alert { kind: "dip_mh3_budget", .. })));
    let n = h.m.sent.len();
    let mut t3 = h.token(3, T0 + 60);
    h.dump(&mut t3, T0 + 61, 100, 0.30);
    assert_eq!(h.m.sent.len(), n, "nothing more is sent");
    h.m.apply(r#"{"mh2": "log", "mh3": "probe", "mh3_max_fills": 1}"#);
    assert_eq!(h.m.m3.ctl.mode, mh3ctl::Mode::Log, "held until the key reads log");
    // MH2 (log) runs beside it: its own status line and records
    let st = h.m.status();
    assert!(st.contains("  MH2 status: LOG") && st.contains("\n  MH3 status: LOG"), "{st}");
    // the loss cap from MH3's wallet deltas of the run
    let mut h = H::make(r#"{"mh3": "log"}"#, Some(one()));
    h.m.apply(r#"{"mh3": "probe", "mh3_loss_cap": 0.01}"#);
    let mut t = h.token(4, T0);
    h.fill(&mut t, T0 + 1, 5, false);
    let id = h.m.test_pos(&t.mint).unwrap().0;
    h.m.tick(T0 + 14);
    h.m.on_msg(Up::Sold { mint: t.mint, id, out: SellOut { sold_at: Some(T0 + 15), sigs: vec![("S".into(), true, 0)], last: None, attempts: 1, last_qty: (0, true), first_send_us: None } });
    h.m.on_msg(Up::Deltas { mint: t.mint, id, buy: Some((-22_400_000, 5_100, true)), sells: vec![("S".into(), Some((10_000_000, 50_000, true)))], close: None });
    assert_eq!((h.m.m3.ctl.mode, h.m.m3.ctl.latch), (mh3ctl::Mode::Log, Some("loss_cap")));
}

/// THE CAPS: one position per token (an MH2 position blocks MH3 too), MH3's own position cap, fires per second; another arm's block
#[test]
fn dip66_mh3_caps() {
    let mut h = H::make(r#"{"mh3": "log"}"#, Some(one()));
    h.m.apply(r#"{"mh3": "probe", "mh3_max_pos": 2, "mh3_fps": 3}"#);
    let mut ts: Vec<Tk> = (1..=4).map(|k| h.token(k, T0)).collect();
    h.fill(&mut ts[0], T0 + 1, 3, false);
    // a second dump of the held token: open_position
    h.dump(&mut ts[0], T0 + 2, 50, 0.30);
    assert_eq!(h.ev("mh3_trigger").last().unwrap()["why"].as_str(), Some("open_position"));
    h.fill(&mut ts[1], T0 + 2, 3, false);
    // two positions open: the third token is refused by the cap
    h.dump(&mut ts[2], T0 + 3, 50, 0.30);
    assert_eq!(h.ev("mh3_trigger").last().unwrap()["why"].as_str(), Some("cap_positions"));
    // another arm's block (the --dip run's reactive position / pre-send arm)
    let mut h = H::make(r#"{"mh3": "log"}"#, Some(one()));
    h.m.apply(r#"{"mh3": "probe"}"#);
    let mut t = h.token(5, T0);
    let k = t.res.k;
    let e = t.other(SELLER, false, k * 0.3);
    let s = h.sig();
    let x = Arc::new(arbx::feeds::ExecInfo { index: 100, fee: 5_000, ok: true, trades: vec![e], creates: Vec::new(), mayhem: false });
    let a = arbx::feeds::Arrival { feed: 0, slot: T0 + 1, t_rx: tx_us(T0 + 1, 100), t_decoded: 0, executed: Some(true), tx: arbx::tx::Tx { sig: s, keys: vec![SELLER], ..Default::default() }, poh: None, raw: arbx::feeds::RawTx::None, exec: Some(x) };
    h.m.on_arrival(&a, &|_| Some("reactive_position"));
    assert_eq!(h.ev("mh3_trigger")[0]["why"].as_str(), Some("reactive_position"));
    assert!(h.m.sent.is_empty());
}

/// --mh2-only-replay's records with {"mh3": "log"}: the same arm over executed trades only (the parity tool's path)
#[test]
fn dip66_mh3_replay_shape() {
    let mut h = H::make(r#"{"mh3": "log"}"#, None);
    let mut t = h.token(1, T0);
    h.dump(&mut t, T0 + 1, 100, 0.30);
    h.m.tick(T0 + 40);
    let end = h.m.finish3().unwrap();
    assert_eq!((end["triggers"].as_u64(), end["pass"].as_u64(), end["would_fire"].as_u64(), end["paper"]["n"].as_u64()), (Some(1), Some(1), Some(1), Some(1)));
    assert!(end["lead_ms_p50"].is_null() && end["lead_n"] == 1 && end["lead_seen"] == 0, "no sighting before execution: lead unknown");
}

/// the profile file of the handoff (fra/send_profiles_dip66.json = testdata/dip66/send_profiles_dip66.json) parses with the engine's
/// own parser and "mh3_one" resolves to the spec's recipe: one copy on staked-rpc, CU 100,000 x 1,000, no tip, deadline + 2
#[test]
fn dip66_profile_file_mh3_one() {
    use arbx::sendprof::{parse, LaneInfo};
    let lanes: Vec<LaneInfo> = [("staked-rpc", 0u64, "rpc"), ("tpu-direct", 0, "tpu")].iter().map(|(n, t, k)| LaneInfo::of_kind(n, true, *t, k)).collect();
    let text = std::fs::read(std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("testdata/dip66/send_profiles_dip66.json")).unwrap();
    let f = parse(&text, &lanes).expect("the profile file");
    let look = |n: &str| -> Option<LaneT> { Some(LaneT { name: n.into(), tip: None, path: None }) };
    let r = recipe_of(f.get("mh3_one").unwrap(), f.id, 1, 100_000, &look).unwrap();
    assert_eq!((r.cu_limit, r.cu_price, r.deadline_slots, r.lanes.len(), r.lanes[0].name.as_str(), r.lanes[0].tip), (100_000, 1_000, 2, 1, "staked-rpc", None));
    assert_eq!(r.costs(50_000), (55_100.0, 5_100.0), "the study's 1c_1k costs: fill 55,100 / no fill 5,100 lamports");
    let r2 = recipe_of(f.get("mh2_free2").unwrap(), f.id, 2, 100_000, &look).unwrap();
    assert_eq!((r2.cu_price, r2.lanes.len(), r2.deadline_slots), (400_000, 2, 1), "run 96's stage-1 profile unchanged");
}

/// the monitor's sample (dipmon-go-66: ops/tui-go/internal/core/d66_test.go reads it): DIP66_SAMPLE_OUT=<stem> writes <stem>.jsonl
/// and <stem>.log. A fill sold on the agent's buy, a 6042, a graduated bag, mh3_max_fills back to log, MH2 in log beside it
#[test]
fn dip66_monitor_sample() {
    let mut h = H::make(r#"{"mh2": "log", "mh3": "log"}"#, Some(one()));
    h.m.apply(r#"{"mh2": "log", "mh3": "probe", "mh3_send": "mh3_one", "mh3_max_fills": 3}"#);
    // 1. a fill 12 tx behind the dump; the agent's buy two slots later: sold, settled from the chain's deltas
    let mut a = h.token(1, T0);
    let tok = h.fill(&mut a, T0 + 1, 12, false);
    let ida = h.m.test_pos(&a.mint).unwrap().0;
    let sg = h.shred(T0 + 3, a.mint, false, 2000);
    let e = a.agent(true, 2000);
    h.exec_sig(T0 + 3, 40, agent_signer(), sg, vec![e]);
    let es = a.other(USER, false, tok as f64);
    h.exec(T0 + 3, 95, USER, vec![es]);
    h.m.on_msg(Up::Sold { mint: a.mint, id: ida, out: SellOut { sold_at: Some(T0 + 4), sigs: vec![("SELLA".into(), true, 0)], last: None, attempts: 1, last_qty: (0, true), first_send_us: None } });
    h.m.on_msg(Up::Deltas { mint: a.mint, id: ida, buy: Some((-22_400_000, 5_100, true)), sells: vec![("SELLA".into(), Some((23_900_000, 50_000, true)))], close: Some(("CL".into(), Some((2_069_080, 5_000, true)))) });
    // 2. someone bought first: the copy is refused by the limit (6042)
    let mut b = h.token(2, T0 + 4);
    let n0 = h.m.sent.len();
    h.dump(&mut b, T0 + 5, 100, 0.30);
    let sig = h.sent_sigs()[n0];
    let eb = b.other(BUYER, true, 6e7);
    h.exec(T0 + 5, 101, BUYER, vec![eb]);
    h.fail(T0 + 5, 130, sig, 5, 6042, 5_100);
    // 3. a fill whose curve graduates: the bag is left
    let mut c = h.token(3, T0 + 6);
    h.fill(&mut c, T0 + 7, 70, true);
    let idc = h.m.test_pos(&c.mint).unwrap().0;
    let mut g = c.other([0x45; 32], true, 1e9);
    g.vtok = m1::TOK_FLOOR as u64;
    h.exec(T0 + 8, 7, [0x45; 32], vec![g]);
    h.m.on_msg(Up::Deltas { mint: c.mint, id: idc, buy: Some((-22_420_000, 5_100, true)), sells: vec![], close: None });
    // 4. the third fill reaches mh3_max_fills: back to log by itself
    let mut d = h.token(4, T0 + 9);
    h.fill(&mut d, T0 + 10, 30, false);
    assert_eq!((h.m.m3.ctl.mode, h.m.m3.ctl.latch), (mh3ctl::Mode::Log, Some("max_fills")));
    h.m.tick(T0 + 40);
    let st = h.m.status();
    assert!(st.contains("MH2 status: LOG") && st.contains("MH3 status: LOG (probe/live HELD)") && st.contains("BUDGET REACHED: max_fills") && st.contains("graduated 1"), "{st}");
    for l in st.split('\n') { h.m.lines.push(l.to_string()); }
    let j = h.m.finish3().expect("run_end.mh3");
    assert!(j["fills"] == 3 && j["held_at_end"].as_array().is_some_and(|a| a.len() == 1) && j["paper"]["act"]["n"].as_u64().unwrap() >= 3, "{j}");
    h.m.recs.push(serde_json::json!({"ev": "run_end", "t": 1, "mh3": j}));
    assert!(!h.ev("mh3_position").is_empty() && !h.ev("mh3_unsold").is_empty() && !h.ev("mh3_budget").is_empty() && !h.ev("mh3_copy").is_empty() && !h.ev("mh3_paper").is_empty());
    if let Ok(stem) = std::env::var("DIP66_SAMPLE_OUT") {
        std::fs::write(format!("{stem}.jsonl"), h.m.recs.iter().map(|r| r.to_string()).collect::<Vec<_>>().join("\n") + "\n").unwrap();
        std::fs::write(format!("{stem}.log"), h.m.lines.join("\n") + "\n").unwrap();
    }
}
