// dip90 SEER: the unit tests of the pure core (src/seer.rs), the preload file (src/seer_pre.rs) and the offline driver (src/seer_run.rs)
use super::*;
use crate::dumpled::{Ev, F3, GLUED, O0, O3, ONE};
use crate::seer_pre::Preload;

fn pk(b: u8) -> Pk { [b; 32] }
const M: u8 = 200;
const CRE: u8 = 9;

/// a standard curve: buys / sells that keep vsol x vtok = K (integers, as the chain)
struct Sim { v: u64, t: u64 }
impl Sim {
    fn new() -> Sim { Sim { v: 30_000_000_000, t: 1_073_000_000_000_000 } }
    fn buy(&mut self, user: u8, tok: u64) -> Row {
        let t1 = self.t - tok;
        let v1 = (K / t1 as f64).round() as u64;
        self.v = v1; self.t = t1;
        Row { user: pk(user), buy: true, tok, vsol: v1, vtok: t1, fbps: 95, cbps: 30 }
    }
    fn sell(&mut self, user: u8, tok: u64) -> Row {
        let t1 = self.t + tok;
        let v1 = (K / t1 as f64).round() as u64;
        self.v = v1; self.t = t1;
        Row { user: pk(user), buy: false, tok, vsol: v1, vtok: t1, fbps: 95, cbps: 30 }
    }
}
fn pct(p: f64) -> u64 { (p / 100.0 * SUP) as u64 }
/// 12:00 PKT on PKT day 20802 (15 Dec 2026), and one slot later
const T12: f64 = 20802.0 * 86400.0 - TZ + 12.0 * 3600.0;

/// a test model: score by the reserve after the slot (input 1, SOL): <= 33 -> 0 | <= 36 -> 0.0005 (ON at wide only) | else 0.001 (both)
fn tiny_model() -> Model {
    let j = serde_json::json!({"base": 0.0, "trees": [{"f": [1, -1, 1, -1, -1], "t": [33.0, 0.0, 36.0, 0.0, 0.0], "ml": [0, 0, 0, 0, 0], "l": [1, 0, 3, 0, 0], "r": [2, 0, 4, 0, 0],
        "v": [0.0, 0.0, 0.0, 0.0005, 0.001], "leaf": [0, 1, 0, 1, 1]}]});
    Model { ens: Ensemble::from_json(&j, NF).unwrap(), sha256: "test".into(), name: "tiny".into(), embedded: false }
}
fn core() -> Core {
    let mut c = Core::new(pk(0xEE), Params::default(), tiny_model(), Tables::default());
    c.trace = Some(Vec::new());
    c
}
/// the clock to `slot` (the time of slot s = T12 + 0.4 s x (s - 1000)); -> what came out
fn tick(c: &mut Core, led: &Ledger, slot: u64) -> Vec<Out> { let mut o = Vec::new(); c.clock(slot, T12 + 0.4 * (slot as f64 - 1000.0), led, &mut o); o }
fn tx(c: &mut Core, led: &Ledger, slot: u64, idx: u32, rows: &[Row]) -> Vec<Out> { let mut o = Vec::new(); c.tx(&pk(M), slot, idx, rows, led, &mut o); o }
fn last_x(c: &mut Core) -> Sample { c.trace.as_mut().unwrap().pop().expect("a candidate state") }
fn xi(name: &str) -> usize { FEATURES.iter().position(|f| *f == name).unwrap() }

// ---- the model ----
#[test]
fn sr1_model_sha_names_and_tree_parity() {
    assert_eq!(sha256_hex(MODEL_JSON.as_bytes()), MODEL_SHA256, "the embedded model is the frozen file");
    let m = Model::embedded().unwrap();
    assert!(m.embedded && m.trees() == 400 && m.name == "m2r_EVQ");
    assert_eq!((xi("cr_nprev"), xi("hour"), xi("np12"), xi("t3_mhold")), (X_CR_NPREV, 107, 71, 136));
    // the 2,000 parity vectors: the file's "raw" read by Rust's exact decimal parser
    let text = include_str!("../testdata/dip90/m2r_EVQ_parity_2000.json");
    assert_eq!(sha256_hex(text.as_bytes()), "06133b07f98e9627e9deb932f5959c30939467fd4b2d441d0167f3c48ab97628");
    let j: serde_json::Value = serde_json::from_str(text).unwrap();
    assert_eq!(j["model_sha256"].as_str(), Some(MODEL_SHA256));
    assert_eq!(j["features"].as_array().unwrap().iter().map(|x| x.as_str().unwrap()).collect::<Vec<_>>(), FEATURES.to_vec());
    let rows = j["rows"].as_array().unwrap();
    let mut raws: Vec<f64> = Vec::new();
    let mut o = 0usize;
    while let Some(i) = text[o..].find("\"raw\":") {
        let s = text[o + i + 6..].trim_start();
        let e = s.find(|c: char| !(c.is_ascii_digit() || "-+.eE".contains(c))).unwrap();
        raws.push(s[..e].parse().unwrap());
        o += i + 6;
    }
    assert_eq!((rows.len(), raws.len()), (2000, 2000));
    let (mut worst, mut exact, mut on_w, mut on_c) = (0f64, 0usize, 0usize, 0usize);
    for (r, want) in rows.iter().zip(raws.iter()) {
        let mut x = [0f32; NF];
        for (k, v) in r["x"].as_array().unwrap().iter().enumerate() { x[k] = v.as_f64().unwrap() as f32; }
        let got = m.score(&x);
        if got.to_bits() == want.to_bits() { exact += 1; }
        worst = worst.max((got - want).abs());
        if is_on(got, THR_WIDE) { on_w += 1; }
        if is_on(got, THR_CORE) { on_c += 1; }
    }
    println!("SEER TREE PARITY: 2000 vectors, max |diff| {worst:e}, bit-identical {exact}, ON wide {on_w} core {on_c}");
    assert_eq!((exact, worst), (2000, 0.0), "every vector bit for bit");
    assert_eq!((on_w, on_c), (762, 235), "the spec's counts at the two thresholds");
}

#[test]
fn sr1_model_file_refusals() {
    let good = MODEL_JSON.as_bytes();
    assert!(Model::from_bytes(good, MODEL_SHA256).is_ok());
    assert!(Model::from_bytes(good, &MODEL_SHA256.to_uppercase()).is_ok(), "the sha in any case");
    let e = Model::from_bytes(good, "00").unwrap_err();
    assert!(e.contains("sha256"), "{e}");
    // another feature order: refused by the list, whatever sha is given
    let swapped = MODEL_JSON.replacen("\"age\",\"vsol\"", "\"vsol\",\"age\"", 1);
    assert_ne!(swapped, MODEL_JSON);
    let e = Model::from_bytes(swapped.as_bytes(), &sha256_hex(swapped.as_bytes())).unwrap_err();
    assert!(e.contains("feature 0"), "{e}");
    // a changed leaf: the file's own self test fails
    let j: serde_json::Value = serde_json::from_str(MODEL_JSON).unwrap();
    let mut k = j.clone();
    k["base_bits"] = serde_json::json!(f64::to_bits(1.0));
    let s = k.to_string();
    let e = Model::from_bytes(s.as_bytes(), &sha256_hex(s.as_bytes())).unwrap_err();
    assert!(e.contains("self test"), "{e}");
    let mut k = j.clone();
    k["n_features"] = serde_json::json!(136);
    let s = k.to_string();
    assert!(Model::from_bytes(s.as_bytes(), &sha256_hex(s.as_bytes())).is_err());
    assert!(Model::from_bytes(b"{", &sha256_hex(b"{")).is_err());
}

#[test]
fn sr1_threshold_as_f32_and_clock() {
    // ON = the score as f32 >= the threshold as f32
    assert!(is_on(THR_WIDE, THR_WIDE) && is_on(THR_CORE, THR_CORE));
    assert!(is_on(THR_WIDE * (1.0 - 1e-9), THR_WIDE), "inside the f32 step of the threshold");
    assert!(!is_on(THR_WIDE * (1.0 - 1e-6), THR_WIDE));
    assert!(is_on(0.0005, THR_WIDE) && !is_on(0.0005, THR_CORE));
    // PKT days and hours: 15 Dec 2026 00:00 PKT = day 20802
    let d0 = 20802.0 * 86400.0 - TZ;
    assert_eq!((pkt_day(d0), pkt_hour(d0)), (20802, 0));
    assert_eq!((pkt_day(d0 - 0.001), pkt_hour(d0 - 0.001)), (20801, 23));
    assert_eq!((pkt_day(d0 + 3599.999), pkt_hour(d0 + 3599.999)), (20802, 0));
    assert_eq!((pkt_day(d0 + 3600.0), pkt_hour(d0 + 3600.0)), (20802, 1));
    assert_eq!(pkt_hour(T12), 12);
    let mut d = Days::default();
    d.roll(5, 100); d.roll(6, 200); d.roll(6, 250); d.roll(4, 50);
    assert_eq!((d.start(5), d.start(6), d.start(7), d.cur), (Some(100), Some(200), None, 6));
}

// ---- the state machine ----
/// the create slot: the creator's buy (dev0), two insiders (nins, ins0); classes; the holder passes; np12 makes the candidate
#[test]
fn sr1_state_create_slot_classes_and_holders() {
    let (mut c, led, mut s) = (core(), Ledger::default(), Sim::new());
    tick(&mut c, &led, 1000);
    c.create(pk(M), 1000, 5, pk(CRE), true);
    assert!(c.tracked(&pk(M)));
    // slot 1000 (the create slot): the creator buys 2%, wallets 1 and 2 buy 1.5% and 0.4% (insiders)
    tx(&mut c, &led, 1000, 5, &[s.buy(CRE, pct(2.0)), s.buy(1, pct(1.5))]);
    tx(&mut c, &led, 1000, 6, &[s.buy(2, pct(0.4))]);
    let o = tick(&mut c, &led, 1001);
    assert!(o.is_empty() && c.trace.as_ref().unwrap().is_empty(), "nobody can drop the price 12% alone: a state, not a candidate");
    assert_eq!((c.n.states, c.n.cands), (1, 0));
    // slot 1003: wallet 3 buys 8% (a trigger-class whale): np12 = 1
    tx(&mut c, &led, 1003, 0, &[s.buy(3, pct(8.0))]);
    tick(&mut c, &led, 1004);
    let x = last_x(&mut c).x;
    assert_eq!((x[xi("age")], x[xi("ntx")], x[xi("gap_prev")], x[xi("np12")], x[xi("n_hold05")]), (3.0, 3.0, 3.0, 1.0, 3.0), "wallet 2 (0.4%) is no holder");
    assert_eq!((x[xi("top1")], x[xi("top2")], x[xi("top3")]), (8.0, 2.0, 1.5));
    assert_eq!((x[xi("top1_cls")], x[xi("top2_cls")], x[xi("top3_cls")]), (3.0, 1.0, 2.0), "trigger, creator, insider");
    assert_eq!((x[xi("dev0")], x[xi("nins")], x[xi("cr_bal")], x[xi("ins_max")], x[xi("trig_max")]), (2.0, 2.0, 2.0, 1.5, 8.0));
    assert!((x[xi("ins0")] - 1.9).abs() < 1e-6 && (x[xi("ins_sum")] - 1.5).abs() < 1e-6, "ins0 counts every create-slot buy of a non-creator; ins_sum only the holders");
    assert_eq!((x[xi("n1")], x[xi("n3")], x[xi("n6")], x[xi("sum1")]), (3.0, 1.0, 1.0, 11.5));
    assert_eq!((x[xi("since_trig")], x[xi("top1_trig_since")], x[xi("top1_hold_last")], x[xi("top1_hold_first")], x[xi("top1_nb")], x[xi("top1_ns")]), (0.0, 0.0, 0.0, 0.0, 1.0, 0.0));
    assert_eq!((x[xi("since_below")], x[xi("since_dump5")], x[xi("last_ratio")], x[xi("since_cr_sell")], x[xi("age_at_sell6")]), (-1.0, -1.0, -9.0, -1.0, -1.0), "the not-applicable values");
    assert_eq!((x[xi("slot_nb")], x[xi("slot_ns")], x[xi("w5_nb")], x[xi("nw5")], x[xi("v5ago")], x[xi("hour")]), (1.0, 0.0, 4.0, 4.0, 30.0, 12.0));
    assert!((x[xi("top1_mult")] as f64 - 1.08).abs() < 0.05, "the price now over the whale's average buy price: {}", x[xi("top1_mult")]);
    assert_eq!(x[xi("vsol")], (s.v as f64 / 1e9) as f32);
    // equal balances: the EARLIER holder ranks higher (strict >)
    tx(&mut c, &led, 1005, 0, &[s.buy(1, pct(0.5))]);
    tick(&mut c, &led, 1006);
    let sm = last_x(&mut c);
    assert_eq!((sm.x[xi("top2")], sm.x[xi("top3")], sm.top[1], sm.top[2]), (2.0, 2.0, Some(pk(CRE)), Some(pk(1))), "2% each: the creator entered the list first");
    // the whale sells 6.5%: a sell of >= 6% of supply, a holder's sell; it stays a holder; nobody can dump 12% now
    tx(&mut c, &led, 1008, 0, &[s.sell(3, pct(6.5))]);
    tick(&mut c, &led, 1009);
    assert_eq!(c.trace.as_ref().unwrap().len(), 0, "no candidate any more");
    assert_eq!(c.bal(&pk(M), &pk(3)), (pct(1.5) as i64, 1003));
}

/// the window sums keep the research's f32 residue: a row enters with its exact delta and leaves with its f32-rounded delta
#[test]
fn sr1_state_window_sums_keep_the_f32_residue() {
    let (mut c, led, mut s) = (core(), Ledger::default(), Sim::new());
    tick(&mut c, &led, 1000);
    c.create(pk(M), 1000, 0, pk(CRE), true);
    let r = s.buy(3, pct(8.0));
    let d = r.vsol as f64 - K / 1.073e15;
    tx(&mut c, &led, 1000, 1, &[r]);
    tick(&mut c, &led, 1001);
    let x = last_x(&mut c).x;
    assert_eq!((x[xi("w5_nb")], x[xi("w5_sb")], x[xi("slot_net")]), (1.0, (d / 1e9) as f32, (d / 1e9) as f32));
    // 6 slots later the row left the 5-slot window (not the 20): what is left is the rounding error of its f32 delta
    let r2 = s.buy(4, pct(0.1));
    let d2 = r2.vsol as f64 - r.vsol as f64;
    tx(&mut c, &led, 1006, 0, &[r2]);
    tick(&mut c, &led, 1007);
    let x = last_x(&mut c).x;
    let resid = (d - (d as f32) as f64) + d2;
    assert_eq!((x[xi("w5_nb")], x[xi("w20_nb")], x[xi("nw5")], x[xi("nw20")]), (1.0, 2.0, 1.0, 2.0));
    assert_eq!(x[xi("w5_sb")], (resid / 1e9) as f32, "the exact delta in, the f32 delta out");
    assert_ne!(d, (d as f32) as f64, "this delta is not an f32 (the test needs a residue)");
    assert_eq!((x[xi("v5ago")], x[xi("v20ago")], x[xi("vmax100")]), ((r.vsol as f64 / 1e9) as f32, 30.0, (r2.vsol as f64 / 1e9) as f32));
}

/// dumps of the token: the ring, the bounce of the newest (resolved at slot + 2), dip buys in the 100-slot window
#[test]
fn sr1_state_dumps_bounce_and_dip_buys() {
    let (mut c, led, mut s) = (core(), Ledger::default(), Sim::new());
    tick(&mut c, &led, 1000);
    c.create(pk(M), 1000, 0, pk(CRE), true);
    tx(&mut c, &led, 1000, 1, &[s.buy(3, pct(9.0)), s.buy(4, pct(8.0))]);
    // slot 1010: wallet 4 dumps 4% (an 8% price drop: a 5% dump tx, not a 12% one); then a dip buy in the same slot and one in the next
    let v0 = s.v;
    let d = s.sell(4, pct(4.0));
    let drop = 1.0 - (d.vsol as f64 / d.vtok as f64) / (v0 as f64 / (d.vtok - pct(4.0)) as f64);
    assert!(drop > 0.05 && drop < 0.12, "a 5% dump tx, not a 12% one: {drop}");
    tx(&mut c, &led, 1010, 0, &[d]);
    tx(&mut c, &led, 1010, 3, &[s.buy(5, pct(0.3))]);
    tick(&mut c, &led, 1011);
    let x = last_x(&mut c).x;
    assert_eq!((x[xi("nd5")], x[xi("nd12")], x[xi("since_dump5")], x[xi("since_dump12")], x[xi("n_res")], x[xi("last_ratio")], x[xi("dipbuy100")]), (1.0, 0.0, 0.0, -1.0, 0.0, -9.0, 1.0));
    assert_eq!(x[xi("last_drop")], drop as f32);
    let b1 = s.buy(6, pct(0.5));
    let vend = b1.vsol;
    tx(&mut c, &led, 1011, 0, &[b1]);
    tx(&mut c, &led, 1012, 0, &[s.buy(7, pct(0.1))]);      // slot + 2: resolved now; not a dip buy any more
    tick(&mut c, &led, 1013);
    let x = last_x(&mut c).x;
    assert_eq!((x[xi("n_res")], x[xi("dipbuy100")], x[xi("since_dump5")]), (1.0, 2.0, 2.0));
    assert_eq!(x[xi("last_ratio")], (vend as f64 / d.vsol as f64 - 1.0) as f32, "the reserve at the end of slot + 1 over the reserve right after the dump");
    assert_eq!(x[xi("n_bounced")], if vend as f64 / d.vsol as f64 - 1.0 >= 0.016 { 1.0 } else { 0.0 });
    assert_eq!((x[xi("since_hsell")], x[xi("since_sell6")], x[xi("since_bigsell")]), (2.0, -1.0, 2.0));
}

/// a tx whose own pre-state is not the tracked reserve breaks the chain: no state any more, the wallet states are freed
#[test]
fn sr1_state_chain_break_and_bounds() {
    let (mut c, led, mut s) = (core(), Ledger::default(), Sim::new());
    tick(&mut c, &led, 1000);
    c.create(pk(M), 1000, 0, pk(CRE), true);
    tx(&mut c, &led, 1000, 1, &[s.buy(3, pct(8.0))]);
    tick(&mut c, &led, 1001);
    assert_eq!((c.n.cands, c.wallets(), c.full(&pk(M))), (1, 1, Some(true)));
    s.buy(77, pct(1.0));                                    // a trade the feed did not deliver
    tx(&mut c, &led, 1002, 0, &[s.buy(4, pct(0.5))]);
    tick(&mut c, &led, 1003);
    assert_eq!((c.n.breaks, c.n.states, c.wallets(), c.full(&pk(M))), (1, 1, 0, Some(false)));
    // a token that does not start at the initial curve
    c.create(pk(M + 1), 1003, 0, pk(CRE), true);
    let mut o = Vec::new();
    c.tx(&pk(M + 1), 1003, 1, &[Row { user: pk(1), buy: true, tok: pct(1.0), vsol: 40_000_000_000, vtok: 800_000_000_000_000, fbps: 0, cbps: 0 }], &led, &mut o);
    assert_eq!((c.n.init_bad, c.full(&pk(M + 1))), (1, Some(false)));
    // an untracked token's events only feed the creator history
    c.tx(&pk(M + 2), 1003, 2, &[s.buy(1, 1)], &led, &mut o);
    assert_eq!(c.n.untracked, 1);
    // retire: a token the caller no longer follows goes (after its slot was read)
    tick(&mut c, &led, 1004);
    assert_eq!(c.retire(|_| false), 2);
    assert_eq!(c.tokens(), 0);
}

// ---- the ledger inputs ----
fn ev(slot: u64, fl: u8, b32: f32, hold: i32) -> Ev { Ev { slot, fl, b32, hold } }

/// the three statuses read at a buy that leaves the wallet >= 2%; gA / gB / g50_o2 / g50_o3f3; the top holders' ledgers at the slot
#[test]
fn sr1_ledger_statuses_and_top_holder_lookups() {
    let mut led = Ledger::default();
    // wallet 3: 4 events: 3 bounced (one of them glued), 3 fillable of which 2 with a seat-26 bounce
    for (sl, fl) in [(100u64, O0 | F3 | O3), (200, O0 | GLUED | F3), (300, O0 | F3 | O3 | ONE), (400, 0)] { led.push(pk(3), ev(sl, fl, 0.03, 10)); }
    assert_eq!(stat3(&led, &pk(3), 402), [(4.0, 0.75), (4.0, 0.5), (3.0, (2.0f64 / 3.0) as f32)]);
    assert_eq!(stat3(&led, &pk(3), 401)[0], (3.0, 1.0), "the event at slot 400 counts from slot 402");
    assert_eq!(stat3(&led, &pk(8), 402), [(0.0, 0.0); 3]);
    let (mut c, mut s) = (core(), Sim::new());
    tick(&mut c, &led, 1000);
    c.create(pk(M), 1000, 0, pk(CRE), true);
    tx(&mut c, &led, 1000, 1, &[s.buy(3, pct(8.0)), s.buy(4, pct(2.5))]);
    tick(&mut c, &led, 1001);
    let x = last_x(&mut c).x;
    assert_eq!((x[xi("gA")], x[xi("gB")], x[xi("bad")], x[xi("thin")]), (8.0, 8.0, 0.0, 2.5), "wallet 3: n 4, share 0.75; wallet 4 has no event");
    assert_eq!((x[xi("gA_n")], x[xi("gA_sh")], x[xi("gA_age")], x[xi("gA_first")], x[xi("gA_cnt")], x[xi("gB_n")], x[xi("gB_sh")]), (4.0, 0.75, 0.0, 0.0, 1.0, 4.0, 0.75));
    assert_eq!((x[xi("g50_o2")], x[xi("g65_o2")], x[xi("g50f_o2")], x[xi("gn_o2")], x[xi("gsh_o2")], x[xi("gbadmax_o2")], x[xi("gunk_o2")]), (8.0, 0.0, 0.0, 4.0, 0.5, 0.0, 2.5));
    assert_eq!((x[xi("g50_o3f3")], x[xi("g50f_o3f3")], x[xi("gn_o3f3")], x[xi("gsh_o3f3")]), (8.0, 0.0, 3.0, (2.0f64 / 3.0) as f32));
    assert_eq!((x[xi("t1_n")], x[xi("t1_sh")], x[xi("t1_nf")], x[xi("t1_shr")], x[xi("t2_n")], x[xi("t2_sh")], x[xi("t2_nf")], x[xi("t2_shr")]), (4.0, 0.75, 3.0, (2.0f64 / 3.0) as f32, 0.0, -1.0, 0.0, -1.0));
    assert_eq!((x[xi("t3_n")], x[xi("t3_sh")], x[xi("t3_mhold")], x[xi("pl3_n")], x[xi("pl3_sh")]), (0.0, -1.0, -1.0, 0.0, -1.0), "no third holder");
    // the status is the one READ AT THE BUY: a new event of wallet 3 does not change it until its next >= 2% buy; the top holder's
    // own lookup (t1_*) is at the sample slot
    led.push(pk(3), ev(1001, 0, -0.1, 3));
    tx(&mut c, &led, 1004, 0, &[s.buy(5, pct(0.1))]);
    tick(&mut c, &led, 1005);
    let x = last_x(&mut c).x;
    assert_eq!((x[xi("gA_n")], x[xi("gA_sh")], x[xi("t1_n")], x[xi("t1_sh")], x[xi("gA_age")]), (4.0, 0.75, 5.0, 0.6, 4.0));
    tx(&mut c, &led, 1006, 0, &[s.buy(3, pct(0.1))]);
    tick(&mut c, &led, 1007);
    let x = last_x(&mut c).x;
    assert_eq!((x[xi("gA_n")], x[xi("gA_sh")], x[xi("gB")], x[xi("gA_age")], x[xi("gA_first")]), (5.0, 0.6, 0.0, 0.0, 6.0), "read again at its buy: 3 of 5 = 0.6 is A, not B");
}

/// the prior-7-PKT-day sums are slot ranges of the shared ledger: the days D-7 .. D-1, never the day itself; the clip; the hold
#[test]
fn sr1_prior_day_table_from_the_ledger() {
    let mut led = Ledger::default();
    let mut days = Days::default();
    for d in 0..10i64 { days.roll(100 + d, 1_000 + 1_000 * d as u64); }      // day 100 + d starts at slot 1000 + 1000 d
    // day 101: two events; day 107: one; day 108 (the decision's day): one that must not count; day 100: one too old for day 108
    led.push(pk(3), ev(500, O0, 0.9, 5));
    led.push(pk(3), ev(1_500, O0, 0.9, 5));
    led.push(pk(3), ev(2_100, O0 | ONE, 0.04, -1));
    led.push(pk(3), ev(2_900, 0, -0.9, 5000));
    led.push(pk(3), ev(8_200, O0, 0.1, 7));
    led.push(pk(3), ev(9_100, O0, 0.3, 7));
    let mut short = 0;
    let p = p7(&led, &days, None, &pk(3), 108, &mut short);
    assert_eq!((p.n, p.b2, p.one, short), (3, 2, 1, 0), "days 101 .. 107: slots [2000, 9000)");
    assert!((p.sb - ((0.04f32 as f64) - 0.5 + (0.1f32 as f64))).abs() < 1e-12, "each bounce clipped to +/- 0.5: {}", p.sb);
    assert_eq!(p.sh, 0.0 + 2000.0 + 7.0, "a hold of -1 counts 0, a long hold 2000");
    assert_eq!(p7(&led, &days, None, &pk(3), 109, &mut short).n, 2, "day 109: days 102 .. 108");
    assert_eq!(p7(&led, &days, None, &pk(4), 108, &mut short), P7::default());
    // a day table that does not reach back 7 days: the range starts 2,820,000 slots before the day's first slot (counted)
    assert_eq!((p7(&led, &days, None, &pk(3), 105, &mut short).n, short), (4, 1));
    // the tools' research arithmetic: sb = running[<= D-1] - running[<= D-8]
    let cum: FxHashMap<Pk, Vec<(i64, f32)>> = [(pk(3), vec![(100, 0.5f32), (101, 0.75), (107, 0.875)])].into_iter().collect();
    assert_eq!(p7(&led, &days, Some(&cum), &pk(3), 108, &mut short).sb, 0.875 - 0.5);
    assert_eq!(p7(&led, &days, Some(&cum), &pk(3), 109, &mut short).sb, 0.875 - 0.75);
}

// ---- the tables ----
#[test]
fn sr1_dip_buyer_flags_and_counts() {
    let c = |d: i32, n: u32, nm: u32| (d, n, nm);
    assert_eq!(Dip::flag_of(&[c(100, 20, 5)], 101), 1);
    assert_eq!(Dip::flag_of(&[c(100, 19, 5)], 101), 0);
    assert_eq!(Dip::flag_of(&[c(100, 20, 4)], 101), 0);
    assert_eq!(Dip::flag_of(&[c(94, 30, 6), c(100, 20, 4)], 101), 2, "50 buys on 10 token-days over D-7 .. D-1");
    assert_eq!(Dip::flag_of(&[c(93, 30, 6), c(100, 20, 4)], 101), 0, "day D-8 is out");
    assert_eq!(Dip::flag_of(&[c(101, 99, 99)], 101), 0, "the day itself never counts");
    let mut d = Dip::default();
    d.roll(100);
    for k in 0..25u8 { d.add(&pk(1), &pk(k % 5)); }
    for k in 0..19u8 { d.add(&pk(2), &pk(k)); }
    assert_eq!(d.cells[&pk(1)], vec![(100, 25, 5)], "25 dip buys on 5 distinct tokens");
    assert_eq!((d.flag(&pk(1)), d.flags.len()), (0, 0), "no flag on the day of the buys");
    d.roll(101);
    assert_eq!((d.flag(&pk(1)), d.flag(&pk(2)), d.flag(&pk(3)), d.today.len()), (1, 0, 0, 0));
    d.add(&pk(2), &pk(0));
    d.roll(102);
    assert_eq!(d.flag(&pk(2)), 1, "19 + 1 buys, 19 + 1 token-days (the same token on two days counts twice, as the research)");
    d.roll(108);
    assert_eq!((d.flag(&pk(1)), d.flag(&pk(2)), d.heavy.len()), (0, 0, 0), "day 100 left the window");
    assert_eq!((d.cells.len(), d.stale.len()), (2, 2), "its wallets wait on the stale list");
    d.tick(2);
    assert_eq!((d.cells.len(), d.cells[&pk(2)].clone()), (1, vec![(101, 1, 1)]), "a few wallets per clock call: wallet 1 is gone, wallet 2 keeps its day 101");
    d.roll(109);
    d.tick(16);
    assert!(d.cells.is_empty() && d.stale.is_empty() && d.by_day.is_empty(), "the table is bounded by the 7-day window");
}

/// the day roll looks only at the wallets with >= 20 kept dip buys: it must give the flags of the full pass, day after day
#[test]
fn sr1_dip_roll_by_the_heavy_set_equals_the_full_pass() {
    let mut x = 0x9E37_79B9_7F4A_7C15u64;
    let mut rnd = |n: u64| { x ^= x << 13; x ^= x >> 7; x ^= x << 17; x % n };
    let mut d = Dip::default();
    d.roll(500);
    for day in 500..530i64 {
        // 40 wallets with very different appetites, 12 tokens
        for _ in 0..(300 + rnd(400)) { let w = rnd(40); if rnd(40) >= w { d.add(&pk(w as u8), &pk(100 + rnd(12) as u8)); } }
        d.roll(day + 1);
        let fast = d.flags.clone();
        let mut full = d.clone();
        full.reflag();
        assert_eq!(fast, full.flags, "day {}", day + 1);
        assert!(!fast.is_empty() || day < 501);
        if day % 7 == 3 { d.reflag(); }                      // a preload reload in between changes nothing
        assert_eq!(d.flags, fast);
        while !d.stale.is_empty() { d.tick(8); }
        assert!(d.cells.values().all(|c| !c.is_empty() && c.iter().all(|x| (x.0 as i64) >= day + 1 - DAYS_BACK)), "no cell older than the 7-day window, no empty wallet");
    }
    assert!(d.flags.values().any(|f| *f == 2) && d.flags.values().any(|f| *f == 1) && d.flags.len() < 40, "{:?}", d.flags.len());
}

/// the dip buys the core counts: a BUY in a tx that is not an 8% dump tx, within a slot of the token's newest 8% dump tx
#[test]
fn sr1_dip_buys_counted_from_the_feed_and_used_next_day() {
    let (mut c, led, mut s) = (core(), Ledger::default(), Sim::new());
    tick(&mut c, &led, 1000);
    c.create(pk(M), 1000, 0, pk(CRE), true);
    tx(&mut c, &led, 1000, 1, &[s.buy(3, pct(9.0)), s.buy(4, pct(8.0))]);
    tx(&mut c, &led, 1001, 0, &[s.buy(5, pct(0.2))]);                          // no dump yet: not a dip buy
    tx(&mut c, &led, 1002, 0, &[s.sell(4, pct(5.0))]);                         // a 9% dump tx
    for i in 0..20u32 { tx(&mut c, &led, 1002 + (i as u64 % 2), 1 + i, &[s.buy(5, pct(0.01))]); }
    tx(&mut c, &led, 1004, 0, &[s.buy(5, pct(0.01))]);                         // two slots after the dump: not a dip buy
    assert_eq!((c.n.dip_buys, c.tables.dip.cells[&pk(5)].clone()), (20, vec![(20802, 20, 1)]));
    // 20 buys but one token: no flag. Four more tokens' worth of pairs: flag 1 on the next PKT day
    for k in 1..5u8 { c.tables.dip.add(&pk(5), &pk(k)); }
    let mut o = Vec::new();
    c.clock(2000, T12 + 86400.0, &led, &mut o);
    assert_eq!((c.tables.days.cur, c.tables.days.start(20803), c.tables.dip.flag(&pk(5)), c.n.day_rolls), (20803, Some(2000), 1, 2));
    // the flagged wallet trades the token: it is on the token's dip list (dba100) with its balance (dba_hold)
    tx(&mut c, &led, 2000, 0, &[s.buy(5, pct(0.3))]);
    tick(&mut c, &led, 2001);
    let x = last_x(&mut c).x;
    assert_eq!((x[xi("dba100")], x[xi("dbb100")]), (1.0, 0.0));
    assert!((x[xi("dba_hold")] - (0.2 + 0.21 + 0.3)).abs() < 1e-5, "{}", x[xi("dba_hold")]);
}

/// the causal creator history: a launch counts from its first trade, the count is read once the creator was seen trading
#[test]
fn sr1_creator_history_is_causal() {
    let mut h = Creators { on: true, ..Default::default() };
    h.launch(&pk(1), &pk(CRE), 100, 3);
    h.launch(&pk(2), &pk(CRE), 100, 7);
    h.launch(&pk(3), &pk(CRE), 200, 0);
    assert_eq!(h.nprev(&pk(CRE), pos_of(200, 0)), 0, "nothing traded, the creator not seen");
    h.first_trade(&pk(2));
    h.first_trade(&pk(2));
    assert_eq!(h.nprev(&pk(CRE), pos_of(200, 0)), 0, "the creator wallet has not traded");
    h.seen(&pk(CRE));
    assert_eq!((h.nprev(&pk(CRE), pos_of(200, 0)), h.nprev(&pk(CRE), pos_of(100, 7)), h.nprev(&pk(CRE), pos_of(100, 8))), (1, 0, 1));
    h.first_trade(&pk(1));                                 // an older launch trades later: it counts from now on
    h.first_trade(&pk(3));
    assert_eq!((h.nprev(&pk(CRE), pos_of(200, 0)), h.nprev(&pk(CRE), pos_of(300, 0)), h.untraded.len(), h.traded), (2, 3, 0, 3));
    assert_eq!(h.m[&pk(CRE)].own, vec![pos_of(100, 3), pos_of(100, 7), pos_of(200, 0)], "kept in block order");
    assert_eq!(h.nprev(&pk(8), pos_of(300, 0)), 0);
    // untraded launches leave after a day; a history taken from an older file skips what that file already holds
    h.launch(&pk(4), &pk(CRE), 300, 0);
    h.prune(300 + UNTRADED_KEEP + 1);
    assert!(h.untraded.is_empty());
    let mut g = Creators { from: 500, ..Default::default() };
    g.launch(&pk(1), &pk(CRE), 500, 0);
    assert_eq!(g.launches, 0);
    g.launch(&pk(2), &pk(CRE), 501, 0);
    g.first_trade(&pk(2));
    assert_eq!((g.launches, g.traded), (1, 0), "not on before the clock passed the file's slot");
    // through the core: cr_nprev of a token = the creator's earlier traded launches
    let (mut c, led, mut s) = (core(), Ledger::default(), Sim::new());
    tick(&mut c, &led, 1000);
    c.create(pk(50), 1000, 0, pk(CRE), false);              // a mayhem launch of the same creator
    c.other(&pk(50), &pk(1));
    c.create(pk(M), 1000, 4, pk(CRE), true);
    tx(&mut c, &led, 1000, 4, &[s.buy(CRE, pct(8.0))]);
    tick(&mut c, &led, 1001);
    assert_eq!(last_x(&mut c).x[X_CR_NPREV], 1.0);
    // the tools' override: the research's own value
    c.tables.cr_over = Some([(pk(M), 7u32)].into_iter().collect());
    tx(&mut c, &led, 1002, 0, &[s.buy(1, pct(0.1))]);
    tick(&mut c, &led, 1003);
    assert_eq!(last_x(&mut c).x[X_CR_NPREV], 7.0);
}

// ---- the windows ----
/// the two tracks: LOG by the wide threshold, LIVE by the core threshold; open / stay / off / lapse / fill + cooldown / deny
#[test]
fn sr1_windows_two_tracks() {
    let (mut c, led, mut s) = (core(), Ledger::default(), Sim::new());
    tick(&mut c, &led, 1000);
    c.create(pk(M), 1000, 0, pk(CRE), true);
    // 8% bought: reserve 32.4: a candidate, score 0: OFF on both tracks
    tx(&mut c, &led, 1000, 1, &[s.buy(3, pct(8.0))]);
    assert!(tick(&mut c, &led, 1001).is_empty());
    assert_eq!((c.n.cands, c.n.on), (1, [0, 0]));
    // reserve 33.4: score 0.0005: ON at the wide threshold only
    tx(&mut c, &led, 1001, 0, &[s.buy(4, pct(3.0))]);
    let o = tick(&mut c, &led, 1002);
    assert_eq!(o.len(), 1);
    let Out::Cand { tr, st, .. } = &o[0] else { panic!("{o:?}") };
    assert_eq!((*tr, st.on, st.slot, st.score, st.np12, st.age), (LOG, [true, false], 1001, 0.0005, 1, 1));
    assert_eq!(c.pending(&pk(M), LOG).map(|s| s.slot), Some(1001));
    assert!(c.pending(&pk(M), LIVE).is_none() && c.open(&pk(M), LIVE).is_none());
    let w = c.open(&pk(M), LOG).unwrap();
    assert_eq!((w.open_slot, w.armed_slot, w.cap, w.limit, w.x.tr, w.x.core_states, w.x.score0, c.open_windows(LOG), c.open_windows(LIVE)), (1001, 1002, 3, 0.12, LOG, 0, 0.0005, 1, 0));
    // reserve above 36: score 0.001: the LOG window stays, the LIVE track has a candidate
    tx(&mut c, &led, 1002, 0, &[s.buy(5, pct(7.0))]);
    let o = tick(&mut c, &led, 1003);
    assert_eq!(o.len(), 2);
    assert!(matches!(&o[0], Out::Stay { tr: LOG, en_slot: 1005, .. }) && matches!(&o[1], Out::Cand { tr: LIVE, .. }), "{o:?}");
    assert!(c.deny(&pk(M), LIVE, "overlap_armed", true) && !c.deny(&pk(M), LIVE, "overlap_armed", true), "one skip per reason");
    let wl = c.open(&pk(M), LIVE).unwrap();
    assert_eq!((wl.open_slot, wl.x.core_states, c.window(&pk(M), LOG).unwrap().x.core_states, c.window(&pk(M), LOG).unwrap().x.score_max), (1002, 1, 1, 0.001));
    // back under 36 (a small sell): the LIVE window ends "off", the LOG window stays
    tx(&mut c, &led, 1003, 0, &[s.sell(5, pct(6.0))]);
    let o = tick(&mut c, &led, 1004);
    assert!(matches!(&o[0], Out::Stay { tr: LOG, .. }) && matches!(&o[1], Out::End { tr: LIVE, why: "off", slot: 1003, .. }), "{o:?}");
    // no trade for cap slots: the LOG window lapses at its last ON slot + 3
    let o = tick(&mut c, &led, 1007);
    assert!(matches!(&o[0], Out::End { tr: LOG, why: "lapsed", slot: 1006, .. }), "{o:?}");
    assert_eq!((c.open_windows(LOG), c.n.ends[LOG]["lapsed"], c.n.ends[LIVE]["off"]), (0, 1, 1));
    // a new ON state opens again; a fill ends it and holds the track for the cooldown
    tx(&mut c, &led, 1007, 0, &[s.buy(6, pct(0.01))]);
    let o = tick(&mut c, &led, 1008);
    assert!(matches!(&o[0], Out::Cand { tr: LOG, .. }));
    c.open(&pk(M), LOG).unwrap();
    let mut o = Vec::new();
    assert!(c.filled(&pk(M), LOG, 1008, &mut o));
    assert!(matches!(&o[0], Out::End { tr: LOG, why: "filled", .. }));
    tx(&mut c, &led, 1009, 0, &[s.buy(6, pct(0.01))]);
    assert!(tick(&mut c, &led, 1010).is_empty(), "inside the cooldown (slot 1008 + 2)");
    tx(&mut c, &led, 1011, 0, &[s.buy(6, pct(0.01))]);
    assert!(matches!(&tick(&mut c, &led, 1012)[0], Out::Cand { tr: LOG, .. }));
    // a state nobody answered is gone once a window opened now would be past its cap
    tick(&mut c, &led, 1020);
    assert!(c.pending(&pk(M), LOG).is_none() && c.open(&pk(M), LOG).is_none());
    // the token leaves the detector: its windows end "token_gone"
    tx(&mut c, &led, 1020, 0, &[s.buy(6, pct(0.01))]);
    tick(&mut c, &led, 1021);
    c.open(&pk(M), LOG).unwrap();
    let mut o = Vec::new();
    c.drop_mint(&pk(M), &mut o);
    assert!(matches!(&o[0], Out::End { tr: LOG, why: "token_gone", .. }) && !c.tracked(&pk(M)) && c.wallets() == 0);
}

/// the paper inside a window: one sell >= the limit (single), with the "behind" tag; a slide of small sells is a paper too
#[test]
fn sr1_paper_single_and_slide() {
    let (mut c, led, mut s) = (core(), Ledger::default(), Sim::new());
    tick(&mut c, &led, 1000);
    c.create(pk(M), 1000, 0, pk(CRE), true);
    tx(&mut c, &led, 1000, 1, &[s.buy(3, pct(8.0)), s.buy(4, pct(8.0)), s.buy(5, pct(3.0))]);
    tick(&mut c, &led, 1001);
    c.open(&pk(M), LOG).unwrap();
    c.open(&pk(M), LIVE).unwrap();
    // wallet 3 dumps its 8%: a 13% price drop in one tx: a paper on both tracks
    let o = tx(&mut c, &led, 1001, 4, &[s.sell(3, pct(8.0))]);
    assert_eq!(o.len(), 2);
    let Out::Paper(p) = &o[0] else { panic!("{o:?}") };
    assert!(p.single && p.drop > 0.12 && (p.cum_drop - p.drop).abs() < 1e-12 && p.tr == LOG && p.nth == 1 && p.seller == pk(3) && p.score == 0.001, "{p:?}");
    assert_eq!((p.behind.sells2, p.behind.sellers2, p.open_slot, p.lag2), (1, 1, 1000, false));
    assert!((p.behind.sell_drop - p.drop * 100.0).abs() < 1e-9);
    assert_eq!((c.n.papers, c.n.papers_single), ([1, 1], [1, 1]));
    // a slide: three sells of 2% each (under 5% each) by three wallets: the third leaves the price > 12% under the reference
    tick(&mut c, &led, 1002);
    let mut c2 = core();
    let mut s2 = Sim::new();
    tick(&mut c2, &led, 1000);
    c2.create(pk(M), 1000, 0, pk(CRE), true);
    tx(&mut c2, &led, 1000, 1, &[s2.buy(3, pct(8.0)), s2.buy(4, pct(8.0)), s2.buy(5, pct(3.0)), s2.buy(6, pct(3.0)), s2.buy(7, pct(3.0))]);
    tick(&mut c2, &led, 1001);
    c2.open(&pk(M), LOG).unwrap();
    assert!(tx(&mut c2, &led, 1001, 1, &[s2.sell(5, pct(2.0))]).is_empty());
    assert!(tx(&mut c2, &led, 1001, 2, &[s2.sell(6, pct(2.0))]).is_empty());
    let o = tx(&mut c2, &led, 1001, 3, &[s2.sell(7, pct(2.0))]);
    let Out::Paper(p) = &o[0] else { panic!("{o:?}") };
    assert!(!p.single && p.drop < 0.06 && p.cum_drop >= 0.12, "{p:?}");
    assert_eq!((p.behind.sells2, p.behind.sellers2), (3, 3));
    assert_eq!((c2.n.papers[LOG], c2.n.papers_single[LOG]), (1, 0));
}

// ---- the preload file ----
fn sample_core() -> (Core, Ledger) {
    let (mut c, mut led, mut s) = (core(), Ledger::default(), Sim::new());
    c.tables.r83 = [pk(70), pk(71)].into_iter().collect();
    for d in 0..9i64 { c.tables.roll(20793 + d, 10_000 + 1_000 * d as u64); }
    for k in 0..30u8 { c.tables.dip.add(&pk(1), &pk(k % 6)); }
    c.tables.roll(20802, 19_000);
    c.tables.dip.add(&pk(2), &pk(1));
    let mut o = Vec::new();
    c.clock(19_500, T12, &led, &mut o);
    c.create(pk(60), 19_400, 1, pk(CRE), false);
    c.create(pk(61), 19_450, 1, pk(CRE), false);
    c.other(&pk(60), &pk(CRE));
    c.create(pk(M), 19_500, 0, pk(CRE), true);
    c.tx(&pk(M), 19_500, 0, &[s.buy(CRE, pct(8.0))], &led, &mut o);
    c.clock(19_501, T12 + 0.4, &led, &mut o);
    led.push(pk(3), ev(18_000, O0 | F3 | O3, 0.031, 12));
    led.push(pk(3), ev(19_000, GLUED | ONE, -0.2, -1));
    led.push(pk(4), ev(19_400, 0, 0.0, 3));
    (c, led)
}

#[test]
fn sr1_preload_round_trip_and_refusals() {
    let (c, led) = sample_core();
    let p = Preload::make(&c, &led, 123);
    assert_eq!((p.slot, p.day, p.events.len(), p.dip.len(), p.dip_today.len(), p.creators.clone(), p.untraded.len(), p.r83.len()), (19_501, 20802, 3, 2, 1, vec![(pk(CRE), 2, true)], 1, 2));
    assert_eq!(p.days.last(), Some(&(20802, 19_000)));
    let b = p.to_bytes();
    let q = Preload::from_bytes(&b).unwrap();
    assert_eq!(q, p);
    assert_eq!(q.to_bytes(), b, "the same bytes back");
    // refused: the magic, another kind, another rule, a changed body byte, a cut file, bytes after the end
    let hl = u32::from_le_bytes(b[8..12].try_into().unwrap()) as usize;
    let head = String::from_utf8(b[12..12 + hl].to_vec()).unwrap();
    let with_head = |h: &str| { let mut v = b[..8].to_vec(); v.extend_from_slice(&(h.len() as u32).to_le_bytes()); v.extend_from_slice(h.as_bytes()); v.extend_from_slice(&b[12 + hl..]); v };
    let mut bad = b.clone(); bad[0] = b'X';
    assert!(Preload::from_bytes(&bad).unwrap_err().contains("magic"));
    assert!(Preload::from_bytes(&with_head(&head.replace("sr1_tables", "bn1_ledger"))).is_err());
    let e = Preload::from_bytes(&with_head(&head.replace("\"look_back_slots\":2820000", "\"look_back_slots\":100"))).unwrap_err();
    assert!(e.contains("rule.look_back_slots"), "{e}");
    assert!(Preload::from_bytes(&with_head(&head.replace("\"dip_drop\":8.0", "\"dip_drop\":5.0"))).unwrap_err().contains("rule.dip_drop"));
    let mut bad = b.clone(); let n = bad.len(); bad[n - 5] ^= 1;
    assert!(Preload::from_bytes(&bad).unwrap_err().contains("sha256"));
    assert!(Preload::from_bytes(&b[..b.len() - 7]).unwrap_err().contains("bytes"));
    let mut bad = b.clone(); bad.push(0);
    assert!(Preload::from_bytes(&bad).is_err());
    assert!(Preload::from_bytes(b"").is_err() && Preload::from_bytes(&b[..10]).is_err());
    // a body that says more items than it holds is refused, not read past its end
    let mut p2 = p.clone();
    p2.events.truncate(0);
    let mut raw = p2.to_bytes();
    let hl2 = u32::from_le_bytes(raw[8..12].try_into().unwrap()) as usize;
    let o = 12 + hl2 + 4 + p2.days.len() * 16;
    raw[o..o + 4].copy_from_slice(&1_000_000u32.to_le_bytes());
    assert!(Preload::from_bytes(&raw).is_err());
}

#[test]
fn sr1_preload_into_the_tables_and_the_shared_ledger() {
    let (c, led) = sample_core();
    let p = Preload::from_bytes(&Preload::make(&c, &led, 1).to_bytes()).unwrap();
    // THE FIRST LOAD: everything is taken; the flags of the file's day come out of its cells
    let mut tb = Tables::default();
    p.apply_tables(&mut tb, true);
    assert_eq!((tb.loaded, tb.wm_slot, tb.days.cur, tb.days.start(20802), tb.r83.len(), tb.dip.day, tb.dip.flag(&pk(1)), tb.dip.today.len()), (true, 19_501, 20802, Some(19_000), 2, 20802, 1, 1));
    assert_eq!((tb.cr.m[&pk(CRE)].clone(), tb.cr.untraded.len()), (Cr { base: 2, own: vec![], key: true }, 1));
    assert_eq!(tb.cr.nprev(&pk(CRE), pos_of(20_000, 0)), 2);
    // the ledger: BOUNCER's own file knows only [slot, bounced]: SEER's events replace them (the same events with all their bits)
    let mut l2 = Ledger::default();
    l2.push(pk(3), ev(18_000, O0, 0.02, -1));
    l2.push(pk(9), ev(19_600, O0, 0.05, 1));               // newer than the file: stays
    assert_eq!(p.apply_ledger(&mut l2, u64::MAX), (3, 1));
    assert_eq!((l2.events(), l2.get(&pk(3)).unwrap()[0], l2.look0(&pk(9), 19_700)), (4, ev(18_000, O0 | F3 | O3, 0.031, 12), (1, 1)));
    // a core that starts from the file gives the same lookups as the one the file was made from
    let mut short = 0;
    assert_eq!(p7(&l2, &tb.days, None, &pk(3), 20802, &mut short), p7(&led, &c.tables.days, None, &pk(3), 20802, &mut short));
    // A HOT RELOAD into running tables: the days before the file's day are the file's, the later ones stay the core's own
    let mut run = Tables::default();
    run.roll(20802, 19_010);
    run.dip.add(&pk(1), &pk(1));
    run.roll(20803, 20_000);
    run.dip.add(&pk(7), &pk(1));
    run.cr.on = true;
    run.cr.launch(&pk(90), &pk(CRE), 19_480, 0); run.cr.first_trade(&pk(90));     // before the file's slot: inside the file's count
    run.cr.launch(&pk(91), &pk(CRE), 19_600, 0); run.cr.first_trade(&pk(91));     // after it: the core's own
    p.apply_tables(&mut run, false);
    assert_eq!((run.days.cur, run.days.start(20802), run.days.start(20803), run.days.start(20794)), (20803, Some(19_000), Some(20_000), Some(11_000)));
    assert_eq!(run.dip.cells[&pk(1)], vec![(20801, 30, 6), (20802, 1, 1)], "day 20801 from the file, day 20802 the core's own count");
    assert_eq!((run.dip.cells[&pk(7)].clone(), run.dip.flag(&pk(1))), (vec![(20803, 1, 1)], 1));
    assert_eq!((run.cr.m[&pk(CRE)].base, run.cr.m[&pk(CRE)].own.clone()), (0, vec![pos_of(19_480, 0), pos_of(19_600, 0)]), "a reload leaves the creator history as the core counted it");
}

#[test]
fn sr1_driver_histogram() {
    let mut h = crate::seer_run::Hist::default();
    for v in 1..=1000u64 { h.add(v * 1000); }
    let (p50, p99) = (h.q(0.5) as f64, h.q(0.99) as f64);
    assert!((p50 / 500_000.0 - 1.0).abs() < 0.07 && (p99 / 990_000.0 - 1.0).abs() < 0.07, "{p50} {p99}");
    assert_eq!((h.n, h.max), (1000, 1_000_000));
}

/// A REAL TOKEN (15 Dec 2026, ArtwjTXu..., its first 3,700 slots): its tape txs through the engine's detector, BOUNCER's core and
/// SEER's core in the engine's order (the offline driver), against the RESEARCH's own rows of its candidate states: the same
/// states, and every input that comes from the token's own trades (the 77 class (a) inputs) equal as f32 on every one of them.
/// (The ledger / day-table inputs need the other tokens' history: the parity replay on the tape proves those.)
#[test]
fn sr1_fixture_token_equals_the_research_rows() {
    let txs: serde_json::Value = serde_json::from_str(include_str!("../testdata/dip90/sr1_fix_txs.json")).unwrap();
    let want: serde_json::Value = serde_json::from_str(include_str!("../testdata/dip90/sr1_fix_rows.json")).unwrap();
    let k = |v: &serde_json::Value| -> Pk { bs58::decode(v.as_str().unwrap()).into_vec().unwrap().try_into().unwrap() };
    let mint = k(&want["mint"]);
    let mut c = Core::new([0u8; 32], Params::default(), Model::embedded().unwrap(), Tables::default());
    c.trace = Some(Vec::new());
    let mut run = crate::seer_run::Driver::new(c);
    let mut got: Vec<Sample> = Vec::new();
    for t in txs.as_array().unwrap() {
        let ct = crate::tape90::CTx { slot: t["s"].as_u64().unwrap(), idx: t["i"].as_u64().unwrap() as u32, bt: 0, fee: 0, mayhem: t["mh"].as_u64() == Some(1), payer: k(&t["p"]),
            creates: t["c"].as_array().unwrap().iter().map(|c| crate::tape90::CCreate { mint: k(&c[0]), creator: k(&c[1]), user: k(&c[2]) }).collect(),
            rows: t["r"].as_array().unwrap().iter().map(|r| crate::tape90::CRow { mint: k(&r[0]), user: k(&r[1]), buy: r[2].as_u64() == Some(1), sol: r[3].as_u64().unwrap(), tok: r[4].as_u64().unwrap(), vsol: r[5].as_u64().unwrap(), vtok: r[6].as_u64().unwrap() }).collect() };
        run.tx(&ct, T12);
        got.append(run.sr.trace.as_mut().unwrap());
    }
    // the last slot's state
    let last = run.clock + 1;
    let mut o = Vec::new();
    run.sr.clock(last, T12, &run.bn.led, &mut o);
    got.append(run.sr.trace.as_mut().unwrap());
    let rows = want["rows"].as_array().unwrap();
    assert!(rows.len() >= 100, "the fixture has {} research rows", rows.len());
    assert_eq!(got.iter().filter(|s| s.mint == mint).count(), got.len());
    assert_eq!(got.iter().map(|s| (s.slot, s.idx)).collect::<Vec<_>>(), rows.iter().map(|r| (r["slot"].as_u64().unwrap(), r["idx"].as_u64().unwrap() as u32)).collect::<Vec<_>>(), "the same candidate states (slot, block index of the slot's last tx)");
    assert_eq!(run.sr.n.states, want["state_samples_up_to"].as_u64().unwrap(), "the same state samples");
    // the class (a) inputs: 0 ..= 45, 48 ..= 75, 103 ..= 105 (46 / 47 need the bot list, 106 the creator history, 107 the clock)
    let own: Vec<usize> = (0..=45).chain(48..=75).chain(103..=105).collect();
    assert_eq!(own.len(), 77);
    let mut cells = 0usize;
    for (s, r) in got.iter().zip(rows.iter()) {
        let x = r["x"].as_array().unwrap();
        for j in &own {
            let w = x[*j].as_f64().unwrap() as f32;
            assert!(s.x[*j] == w, "slot {} input {} ({}): {} vs the research's {}", s.slot, j, FEATURES[*j], s.x[*j], w);
            cells += 1;
        }
    }
    println!("SEER FIXTURE: {} candidate states of one real token, {} own-state input cells bit-equal to the research rows", got.len(), cells);
}
