//! dip52 S-ARM tests (run through the standalone binary: `cargo test --release --bin sarm_parity`). The recorded files are made by
//! ops/strategies/sarm52/{export_model,sarm_re,make_testdata}.py from the frozen model and the shadow's tape.
use super::ps52_sarm::*;
use super::{read_file, read_fixture, read_rows, run_feats, run_parity};
use sha2::{Digest, Sha256};

fn td(name: &str) -> String { format!("{}/testdata/sarm52/{}", env!("CARGO_MANIFEST_DIR"), name) }

#[test]
fn sarm_model_is_the_frozen_export() {
    let h = Sha256::digest(MODEL_BYTES);
    let hex: String = h.iter().map(|b| format!("{b:02x}")).collect();
    assert_eq!(hex, MODEL_SHA256, "data/sarm52/sarm_a2s2.bin is not the pinned export");
    let m = Model::embedded();
    assert_eq!((m.n_trees(), m.n_nodes(), m.n_features), (250, 9446, NF));
    assert!((m.baseline - (-15.808286962091561)).abs() < 1e-12);
    // input order = the meta file's
    let meta: serde_json::Value = serde_json::from_slice(&std::fs::read(format!("{}/data/sarm52/sarm_a2s2.meta.json", env!("CARGO_MANIFEST_DIR"))).unwrap()).unwrap();
    let names: Vec<&str> = meta["features"].as_array().unwrap().iter().map(|v| v.as_str().unwrap()).collect();
    assert_eq!(names, FEATURES.to_vec());
    assert_eq!(meta["export_sha256"].as_str(), Some(MODEL_SHA256));
    assert_eq!(meta["threshold"]["th30"].as_f64(), Some(THETA));
    // every tape feature has one place in the input, the 9 others are the hour and the ledger priors
    let mut seen = [false; NF];
    for (k, &x) in SLOT_TO_X.iter().enumerate() { assert_eq!(FEATURES[x], SLOT_NAMES[k]); assert!(!seen[x]); seen[x] = true; }
    let rest: Vec<&str> = (0..NF).filter(|&k| !seen[k]).map(|k| FEATURES[k]).collect();
    assert_eq!(rest, ["hour", "sel_ev", "sel_n", "tok_ev", "tok_n", "cre_ev", "cre_n", "selfol_ev", "crefol_ev"]);
    // a truncated / foreign file is refused
    assert!(Model::from_bytes(&MODEL_BYTES[..MODEL_BYTES.len() - 1]).is_err());
    assert!(Model::from_bytes(b"nope").is_err());
}

#[test]
fn sarm_inference_parity_recorded_rows() {
    // 20,000 recorded candidate rows of the shadow's window (float32 inputs + sklearn's score)
    let rows = read_rows(&read_file(&td("parity_20k.binz")).unwrap()).unwrap();
    assert_eq!(rows.x.len(), 20_000);
    let p = run_parity(&Model::embedded(), &rows);
    assert_eq!(p.max_abs, 0.0, "{p:?}");
    assert_eq!((p.agree30, p.agree20), (20_000, 20_000));
    assert!(p.armed_py > 500 && p.armed_py < 19_000, "both sides of the threshold are in the sample: {p:?}");
    // missing inputs take the trained default side
    let m = Model::embedded();
    assert!(m.score(&[f32::NAN; NF]).is_finite());
}

#[test]
fn sarm_features_parity_recorded_tapes() {
    let fx = read_fixture(&read_file(&td("fixture_small.binz")).unwrap()).unwrap();
    let r = run_feats(&fx, &Model::embedded());
    assert!(r.queries >= 500 && r.mayhem_mints >= 3 && r.mints > r.mayhem_mints, "{r:?}");
    // the candidate (top holder, its balance, the count of >= 3% holders) is the shadow's on every query
    assert_eq!((r.no_cand, r.top_diff, r.bal_diff, r.nh_diff), (0, 0, 0, 0), "{r:?}");
    // the 31 tape features: same missing pattern, float64 values equal to rounding
    for k in 0..NSLOT { assert_eq!(r.slot_nan[k], 0, "{}", SLOT_NAMES[k]); assert!(r.slot_max[k] <= 1e-9 * (1.0 + r.slot_max[k]), "{} {}", SLOT_NAMES[k], r.slot_max[k]); }
    // the 40 inputs as float32 (the ledger means are sums over many events: equal to float32 rounding)
    for k in 0..NF { assert_eq!(r.x_nan[k], 0, "{}", FEATURES[k]); assert!(r.x_max[k] <= 2e-3, "{} {}", FEATURES[k], r.x_max[k]); }
    assert_eq!(r.gate_diff, 0);
    assert!(r.agree30 as f64 >= 0.999 * r.queries as f64, "{r:?}");
    assert!(r.score_max < 0.5, "{r:?}");
    // the ledger's new events: found, same outcome
    assert!(r.evs > 0 && r.ev_missing == 0 && r.ev_y_max < 1e-3 && r.ev_fol_max < 1e-9, "{r:?}");
}

struct NoEnv;
impl Env<u8> for NoEnv {
    fn is_bot(&self, w: &u8) -> bool { *w == 9 }
    fn is_fleet(&self, _: &u8) -> bool { false }
    fn fleet_fails(&self, _: i64, _: i64) -> u32 { 0 }
    fn prior_seller(&self, _: &u8, _: i64) -> Prior { Prior::NONE }
    fn prior_token(&self, _: i64) -> Prior { Prior::NONE }
    fn prior_creator(&self, _: i64) -> Prior { Prior::NONE }
    fn hour_pkt(&self, _: i64) -> f32 { 3.0 }
}

/// a trade on the standard curve: `vtok` after it
fn tr(slot: i64, user: u8, buy: bool, sol: f64, tok: f64, vtok: f64) -> STrade<u8> { STrade { slot, tau: tau_mid(slot), user, buy, sol, tok, vtok } }

#[test]
fn sarm_book_candidate_and_features_by_hand() {
    let mut b: Book<u8> = Book::new(Some(1));
    let mut ev = Vec::new();
    // reserves 1.073e15 at 30 SOL; wallet 1 (creator) buys 20%, wallet 2 buys 5%, wallet 9 (a bot) 1%, then wallet 2 dumps its 5%
    let t0 = 1.073e15;
    b.push(&tr(100, 1, true, 7.0e9, 2.0e14, t0 - 2.0e14), &mut ev);
    assert!(b.candidate(101).is_none(), "no dump yet");
    b.push(&tr(101, 2, true, 2.5e9, 5.0e13, t0 - 2.5e14), &mut ev);
    b.push(&tr(102, 9, true, 0.6e9, 1.0e13, t0 - 2.6e14), &mut ev);
    b.push(&tr(104, 2, false, 2.4e9, 5.0e13, t0 - 2.1e14), &mut ev);
    assert!(b.candidate(104).is_none(), "the dump's own slot is not a slot start after it");
    let c = b.candidate(105).expect("candidate");
    assert_eq!((c.top, c.bal, c.n_holders, c.last_dump_slot), (1, 2.0e14, 1, 104));
    assert!((c.v_pre - KK / (t0 - 2.1e14) / 1e9).abs() < 1e-9);
    assert!(b.candidate(124).is_some() && b.candidate(125).is_none(), "the dump gate is 20 slots");
    let f = b.slot_feats(105, &1, &NoEnv);
    let g = |n: &str| f[SLOT_NAMES.iter().position(|x| *x == n).unwrap()];
    assert_eq!(g("bal_pct_s"), 20.0); assert_eq!(g("sfirst_age_s"), 0.0); assert_eq!(g("shold_s"), 5.0); assert_eq!(g("sn_buys_s"), 1.0); assert_eq!(g("sbuysol_s"), 7.0);
    assert_eq!(g("n20_s"), 4.0); assert_eq!(g("sells20_s"), 1.0); assert_eq!(g("n100_s"), 4.0); assert_eq!(g("sells100_s"), 1.0);
    assert_eq!(g("buyers100_s"), 3.0); assert_eq!(g("bots100_s"), 1.0); assert_eq!(g("nonbot_b20_s"), 2.0); assert_eq!(g("fleet100_s"), 0.0);
    assert_eq!(g("ndump_prior_s"), 1.0); assert_eq!(g("nd12_s"), 0.0); assert_eq!(g("dsell20_s"), 1.0);
    assert_eq!(g("n5_s"), 4.0); assert!((g("buysol5_s") - 10.1).abs() < 1e-12); assert!((g("buysol20_s") - 10.1).abs() < 1e-12); assert_eq!(g("sellsol20_s"), 2.4);
    assert_eq!(g("lastgap_s"), 0.5); assert_eq!(g("dump_gap_s"), 0.5); assert_eq!(g("fol3_prior"), 0.0); assert_eq!(g("fol3_ratio_prior"), 0.0);
    assert_eq!(g("age"), 5.0); assert_eq!(g("is_creator"), 1.0);
    // price now vs the 100-slot high (reserves were lowest, the price highest, after wallet 9's buy)
    assert!((g("ppre_vs_hi_s") - ((t0 - 2.6e14) / (t0 - 2.1e14)).powi(2)).abs() < 1e-12);
    // 100 slots on: nothing in the window, the dump is out of the gate
    let f = b.slot_feats(300, &1, &NoEnv);
    assert_eq!(f[SLOT_NAMES.iter().position(|x| *x == "lastgap_s").unwrap()], 9999.0);
    assert!(f[SLOT_NAMES.iter().position(|x| *x == "dump_gap_s").unwrap()].is_nan());
    // the whole decision: no ledger -> the model still answers; a mega top holder is no candidate
    let m = Model::embedded();
    let v = decide(&b, 105, &m, THETA, |_| false, &NoEnv).unwrap();
    assert!(v.gate && v.score.is_finite() && v.x[18] == 3.0 && v.x[19].is_nan() && v.x[20] == 0.0);
    assert!(decide(&b, 105, &m, THETA, |w| *w == 1, &NoEnv).is_none());
    // the dump is a ledger event (>= 3%, reserve in 29..110): finished once its exit time has passed
    assert!(ev.is_empty());
    b.drain_events(109, &mut ev);
    assert!(ev.is_empty(), "the exit (12 ms + 5 slots + 70 ms after slot 104.5) is inside slot 109");
    b.drain_events(110, &mut ev);
    assert_eq!(ev.len(), 1);
    // nobody traded after it: bought and sold at the same reserves = the 2 x 1.25% fees + the fixed cost
    assert_eq!((ev[0].row, ev[0].slot, ev[0].seller, ev[0].fol), (3, 104, 2, 0.0));
    assert!(ev[0].y < -15.0 && ev[0].y > -30.0, "{}", ev[0].y);
}

#[test]
fn sarm_ledger_prior_is_causal() {
    let mut l: Ledger<u8> = Ledger::default();
    assert_eq!(l.prior(&1, 1000).n, 0.0);
    assert!(l.prior(&1, 1000).ev.is_nan());
    l.add(1, 100, 10.0, 1.0);
    l.add(1, 120, -30.0, 3.0);
    l.add(1, 110, 50.0, 2.0); // out of order
    assert_eq!((l.keys(), l.events()), (1, 3));
    // an event counts from 10 slots after it
    assert!(l.prior(&1, 109).ev.is_nan());
    assert_eq!(l.prior(&1, 110), Prior { ev: 10.0, n: 2f32.ln(), fol: 1.0 });
    assert_eq!(l.prior(&1, 120), Prior { ev: 30.0, n: 3f32.ln(), fol: 1.5 });
    assert_eq!(l.prior(&1, 130), Prior { ev: 10.0, n: 4f32.ln(), fol: 2.0 });
    assert!(l.prior(&2, 130).ev.is_nan());
    l.prune_idle(121);
    assert_eq!(l.keys(), 0);
}

#[test]
fn sarm_window_machine() {
    let mut w = Win52::default();
    let t = 8.0e14;
    let lim = t / 0.88f64.sqrt();
    assert_eq!(w.slot_start(10, false, t), None);
    assert_eq!(w.slot_start(11, true, t), Some(WinEv::Armed { slot: 11, limit_vtok: lim }));
    // the limit stays the first slot's while the run goes on
    assert_eq!(w.slot_start(12, true, t * 1.01), None);
    assert_eq!(w.limit_vtok(), Some(lim));
    // a buy never crosses; a sell short of the limit neither; a sell of an older slot neither
    assert_eq!(w.trade(12, true, lim * 1.1), None);
    assert_eq!(w.trade(12, false, lim * 0.999), None);
    assert_eq!(w.trade(11, false, lim * 1.1), None);
    assert_eq!(w.trade(12, false, lim), Some(WinEv::Cross { slot: 12, armed_slots: 2, vtok: lim }));
    assert!(!w.armed());
    // 20 slots of cooldown after the would-fill
    assert_eq!(w.slot_start(13, true, t), None);
    assert_eq!(w.slot_start(31, true, t), None);
    assert!(matches!(w.slot_start(32, true, t), Some(WinEv::Armed { slot: 32, .. })));
    // the run breaks without a crossing: ended, no cooldown
    assert_eq!(w.slot_start(33, false, t), Some(WinEv::Ended { slot: 32, armed_slots: 1 }));
    assert!(matches!(w.slot_start(34, true, t), Some(WinEv::Armed { slot: 34, .. })));
    // a skipped slot with the next one armed: a new window with a new limit
    assert_eq!(w.slot_start(36, true, t * 2.0), Some(WinEv::Armed { slot: 36, limit_vtok: t * 2.0 / 0.88f64.sqrt() }));
}

#[test]
fn sarm_clock() {
    assert_eq!(tau_of(10, 0, 0), 10.0 * SMS + 0.5 * SMS);
    assert_eq!(tau_of(10, 3, 7), 10.0 * SMS + 3.5 / 8.0 * SMS);
    assert_eq!(tau_mid(10), 10.5 * SMS);
    // 2026-11-18 00:00:00 UTC = 05:00 PKT
    assert_eq!(hour_pkt(1_795_046_400.0 - 1_795_046_400.0 % 86400.0), 5.0);
    assert_eq!(hour_pkt(19.0 * 3600.0 + 59.0), 0.0);
}
