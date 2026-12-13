// ===================================================================================================================
// dip78 MC2 tests (ps78_mc2.rs, mc2ctl.rs): the E5-follow arm
//  * the keys (modes, every range, an unknown mc2_* key, t05 refused, the sources), keys_after, THE MODE MACHINE (held at the first
//    read, a dry run refuses probe / live, a budget latches)
//  * THE TRIGGER DECODE on REAL instructions of the 12 Dec recording (testdata/dip78/mc2_decode_fixture.json: E5 05 / 07 / 08, the
//    sibling 34YU 07, MCmC 06; no-ops and buys): source, mint account (6 / 8), type byte; an unknown signer on the program
//  * THE GATE t07 at its edges (4.08 % / 2.0 SOL / the band / V >= S), V_max, min_out, the S freshness rule, and ALL 34,431 decoded
//    gate decisions of E5's mode-07 tries (testdata/dip78/e5_t07_vectors.tsv.zst from TRIES_e5_decoded.tsv.gz: 199 buys, 0 mismatches)
//  * the pure rules: tries per slot by client class + the tail rate, the log's gap, the probe sample, the rate rule, the lane walk, R1
//  * LOG windows on the probe: absent / off = nothing; open rules; same / next slot; extend (+ arm_max); tail / would-fill / vSOL
//    close; cooldown; late; type filter; R1 field; the record; the status; run_end
//  * PROBE end to end: held at the first read; the probe window (own id space, NOT armed); overlap (a T2 window) and T2's take-over;
//    the try's own book; its landing record (trades ahead of us after the crossing, who landed first, the gate at our landing);
//    unseen; the probe fee cap -> back to log; an impossible fill -> orphan
//  * LIVE end to end: held; the live window on the PF1 machinery (armed, MC2's own sender registry); T2 blocked (recorded); a failed
//    try's fee (MC2's 24 h budget, never the run's); the fill (kind mc2, mc2_fill, the window closes "fill"); the max_fills budget;
//    the exit one slot after the landing; realized -> the loss cap
//  * THE REAL SENDER THREAD (dry): per-client tries per slot (Jito / Agave 24, Firedancer / BAM 8), the probe twin unfillable
//    (min_out u64::MAX, the real min_out kept), the live min_out at the gate's V_max, CU limit 95,000, MC2's own rate cap
//    (mc2_max_tps, the refused tries counted), the S freshness rule
// The GOLDEN (every mc2 key absent / off / log = the dip63 digest) is dip78_golden_tests.rs (a child of pslive, beside dip65's)
// ===================================================================================================================
use super::*;
use super::super::mc2ctl::{self as c2, ctl_parse, Keys, Mode, Modes};
use super::super::ps55_mh1::Kv;
use super::super::ps75_e5f::Src;
use super::super::TAP_TESTS;
use super::super::dip63_golden_tests as gold;
use arbx::dip::{CreateEvent, TradeEvent};

const USER: Pk = [0x5Au8; 32];
const CREATOR: Pk = [0xC1u8; 32];
const S: u64 = 1_000_000_000;
const CAP: u64 = 1_000_000_000;

fn pk(s: &str) -> Pk { arbx::tx::pk(s) }
fn hex(s: &str) -> Vec<u8> { (0..s.len() / 2).map(|i| u8::from_str_radix(&s[2 * i..2 * i + 2], 16).unwrap()).collect() }

/// a recorded instruction (the decode study's cache: the instruction data and its resolved accounts)
#[derive(Clone, Debug)]
struct Row { tag: String, slot: u64, tidx: u64, signer: Pk, program: Pk, data: Vec<u8>, accounts: Vec<Pk>, mint: Pk, typ: u8 }
fn rows() -> Vec<Row> {
    let j: serde_json::Value = serde_json::from_str(include_str!("../../../testdata/dip78/mc2_decode_fixture.json")).unwrap();
    j["rows"].as_array().unwrap().iter().map(|r| Row { tag: r["tag"].as_str().unwrap().into(), slot: r["slot"].as_u64().unwrap(), tidx: r["tidx"].as_u64().unwrap(),
        signer: pk(r["signer"].as_str().unwrap()), program: pk(r["program"].as_str().unwrap()), data: hex(r["data"].as_str().unwrap()),
        accounts: r["accounts"].as_array().unwrap().iter().map(|a| pk(a.as_str().unwrap())).collect(), mint: pk(r["mint"].as_str().unwrap()), typ: r["type"].as_u64().unwrap() as u8 }).collect()
}
fn row(tag: &str) -> Row { rows().into_iter().find(|r| r.tag == tag).unwrap_or_else(|| panic!("{tag}")) }
/// the row as a v0 transaction: the payer first, the instruction's accounts as static keys, the program last; `mint` / `payer` replace
/// the recorded mint / signer everywhere
fn tx_of(r: &Row, mint: Option<Pk>, payer: Option<Pk>, n: u64) -> arbx::tx::Tx {
    let sub = |k: Pk| if Some(k) == mint.map(|_| r.mint) { mint.unwrap() } else if k == r.signer { payer.unwrap_or(r.signer) } else { k };
    let mut keys: Vec<Pk> = vec![payer.unwrap_or(r.signer)];
    let mut idx = Vec::new();
    for a in &r.accounts { let a = sub(*a); let i = keys.iter().position(|k| *k == a).unwrap_or_else(|| { keys.push(a); keys.len() - 1 }); idx.push(i as u8); }
    keys.push(r.program);
    let prog = (keys.len() - 1) as u8;
    let mut sig = [0u8; 64]; sig[..8].copy_from_slice(&n.to_be_bytes()); sig[8] = 0x78;
    arbx::tx::Tx { sig, keys, ixs: vec![arbx::tx::Ix { program: prog, accounts: idx, data: r.data.clone() }], ..Default::default() }
}

fn args(extra: &[&str]) -> Vec<String> {
    let mut a: Vec<String> = ["snipe_engine", "--dip", "--live", "--presend-shadow", "--presend-live", "--presend-live-routes", "default=helius-ps", "--presend-live-max-fills", "100",
        "--presend-live-fee-budget-sol", "0.1", "--presend-live-size-sol", "0.4"].iter().map(|s| s.to_string()).collect();
    a.extend(extra.iter().map(|s| s.to_string()));
    a
}
struct Tk { mint: Pk, v: u64, t: u64, launch: Launch }
impl Tk {
    fn new(mint: Pk) -> Tk { Tk { mint, v: 30 * S, t: 1_073_000_000_000_000, launch: snipe_build::launch_from_target(mint, CREATOR) } }
    fn buy(&mut self, user: Pk, sol: u64) -> TradeEvent {
        let q = (self.t as u128 * sol as u128 / (self.v + sol) as u128) as u64;
        self.v += sol; self.t -= q;
        TradeEvent { mint: self.mint, sol, tok: q, buy: true, user, vsol: self.v, vtok: self.t, fbps: 95, cbps: 30 }
    }
    fn sell(&mut self, user: Pk, sol: u64) -> TradeEvent {
        let q = (self.t as u128 * sol as u128).div_ceil((self.v - sol) as u128) as u64;
        self.v -= sol; self.t += q;
        TradeEvent { mint: self.mint, sol, tok: q, buy: false, user, vsol: self.v, vtok: self.t, fbps: 95, cbps: 30 }
    }
    fn create(&self) -> CreateEvent { CreateEvent { mint: self.mint, bonding_curve: self.launch.bonding_curve, user: CREATOR, creator: CREATOR } }
}
struct Ctx { p: PsLive, atx: crossbeam_channel::Sender<Att>, orx: crossbeam_channel::Receiver<Out>, launches: Vec<Launch>, recs: Vec<serde_json::Value>, lines: Vec<String>, n: u64 }
impl Ctx {
    fn new(extra: &[&str]) -> Ctx {
        let c = Cfg::from_argv(&args(extra), &arbx::presend::Params::default(), true, CAP).unwrap().unwrap();
        let (p, atx, orx) = PsLive::for_test(c, USER);
        let mut x = Ctx { p, atx, orx, launches: Vec::new(), recs: Vec::new(), lines: Vec::new(), n: 0 };
        x.drain();
        x
    }
    fn drain(&mut self) { for o in self.orx.try_iter() { match o { Out::Rec(v) => self.recs.push(v), Out::Line(l) => self.lines.push(l) } } }
    fn ev(&self, k: &str) -> Vec<serde_json::Value> { self.recs.iter().filter(|r| r["ev"] == k).cloned().collect() }
    fn keys(&mut self, j: &str) { let cap = self.p.cfg.size_cap; self.p.mc2_apply(ctl_parse(j.as_bytes(), cap), "test"); self.drain(); }
    /// an executed pump tx (its trades / creates) at (slot, idx)
    fn tx(&mut self, slot: u64, idx: u64, trades: Vec<TradeEvent>, creates: Vec<CreateEvent>) {
        self.n += 1;
        let mut sig = [0u8; 64]; sig[..8].copy_from_slice(&self.n.to_be_bytes()); sig[8] = 0xE7;
        self.tx_sig(slot, idx, trades, creates, sig);
    }
    fn tx_sig(&mut self, slot: u64, idx: u64, trades: Vec<TradeEvent>, creates: Vec<CreateEvent>, sig: [u8; 64]) {
        let x = arbx::feeds::ExecInfo { index: idx, fee: 5_000, ok: true, trades, creates, mayhem: false };
        let a = arbx::feeds::Arrival { feed: 0, slot, t_rx: slot * 1_000_000 + idx, t_decoded: slot * 1_000_000 + idx, executed: Some(true),
            tx: arbx::tx::Tx { sig, keys: vec![[0x77; 32]], ..Default::default() }, poh: None, raw: arbx::feeds::RawTx::None, exec: Some(Arc::new(x.clone())) };
        let ls = self.launches.clone();
        self.p.on_arrival(&a, slot);
        self.p.on_exec(&a, &x, slot, move |m: &Pk| ls.iter().find(|l| l.mint == *m).cloned(), &|_| false, None);
        self.drain();
    }
    /// a source's OK try (a recorded instruction on our test mint; no pump event: on_arrival only; its index on the feed's tap)
    fn try_(&mut self, r: &Row, mint: Pk, slot: u64, idx: Option<u64>, payer: Option<Pk>) -> [u8; 64] {
        self.n += 1;
        let t = tx_of(r, Some(mint), payer, 1_000_000 + self.n);
        if let Some(i) = idx { arbx::feeds::e5f_note(&t.sig, t.keys.first().map(|k| &k[..]), i); }
        let a = arbx::feeds::Arrival { feed: 0, slot, t_rx: slot * 1_000_000 + idx.unwrap_or(0), t_decoded: 0, executed: Some(true), tx: t, poh: None, raw: arbx::feeds::RawTx::None, exec: None };
        self.p.on_arrival(&a, slot);
        self.drain();
        a.tx.sig
    }
    /// a followed token created at `s0` and moved to about `vsol` SOL of curve by one buy in the create slot
    fn token(&mut self, k: u8, s0: u64, vsol: u64) -> Tk {
        let mut tk = Tk::new([k; 32]);
        self.launches.push(tk.launch.clone());
        let e = tk.buy(CREATOR, vsol - 30 * S);
        self.tx(s0, 1, vec![e], vec![tk.create()]);
        tk
    }
    fn win(&self, mint: &Pk) -> Option<serde_json::Value> { self.ev("mc2_window").into_iter().rev().find(|r| r["mint"] == b58(mint)) }
    /// our failed tx at (slot, idx) with its fee on the side channel
    fn failed(&mut self, sig: [u8; 64], slot: u64, idx: u64, fee: u64) {
        arbx::feeds::own_fail_note(&sig, Some(&USER[..]), slot, idx, fee, &[8, 0, 0, 0, 5, 25, 0, 0, 0, 0x9A, 0x17, 0, 0]);
        let a = arbx::feeds::Arrival { feed: 0, slot, t_rx: slot * 1_000_000 + idx, t_decoded: 0, executed: Some(false), tx: arbx::tx::Tx { sig, keys: vec![USER], ..Default::default() },
            poh: None, raw: arbx::feeds::RawTx::None, exec: None };
        self.p.on_arrival(&a, slot);
        self.drain();
    }
}
/// a try as the sender registers it
fn att(w: u64, sig: [u8; 64], slot: u64, mint: Pk, min_out: u64, x46: psprobe46::X46) -> Att {
    Att { sp: None, w, n: 1, mint, sig, tag: pl::PS_TAG | sig[0] as u64, path: "helius-ps".into(), client: "JitoLabs".into(), slot, deadline: slot + 1, lim: 1e-8, min_out, p_sign: 1e-8,
        sign_pos: (slot - 1, 0, 0), t_send: 0, roles: pl::Roles { guard: Some(2), ata: Some(3), buy: Some(5), tip: Some(6) }, tip: 0, wst: "dry", ob6: 0.0, grd: Grd::default(), fa: None, bd: None,
        x46, rf: None, rg: None, rv7: None }
}

// ------------------------------------------------------------------------------------------------------------------- the keys
#[test]
fn dip78_mc2_ctl_parse_and_modes() {
    let p = |j: &str| ctl_parse(j.as_bytes(), CAP).unwrap();
    let c = p(r#"{"size_t2": 0.3, "e5f": "log"}"#);
    assert!(!c.any && c.mode == Kv::Absent && c.errs.is_empty() && c.vals.iter().all(|v| v.1 == Kv::Absent));
    for (j, m) in [("off", Mode::Off), ("log", Mode::Log), ("probe", Mode::Probe), ("live", Mode::Live)] { assert_eq!(p(&format!(r#"{{"mc2": "{j}"}}"#)).mode, Kv::Val(m)); }
    let c = p(r#"{"mc2": "on", "mc2_tail": 65, "mc2_gate": "t07+t05", "mc2_size": 1.5, "mc2_vsol": [90, 31.5], "mc2_filters_live": ["crowdexit"], "mc2_tries_jito": 0, "mc2_bogus": 1}"#);
    assert_eq!(c.mode, Kv::Bad);
    let keys: Vec<&str> = c.errs.iter().map(|e| e.0).collect();
    assert_eq!(keys, vec!["mc2", "mc2_vsol", "mc2_tail", "mc2_gate", "mc2_size", "mc2_tries_jito", "mc2_filters_live", "mc2_?"], "{:?}", c.errs);
    assert!(c.errs.iter().any(|e| e.1.contains("t05 is not in v1")) && c.errs.iter().any(|e| e.1.contains("unknown MC2 key")) && c.errs.iter().any(|e| e.1.contains("crowdexit is a field only")));
    assert!(c.errs.iter().any(|e| e.0 == "mc2_size" && e.1.contains("<= 1")), "{:?}", c.errs);
    let c = ctl_parse(br#"{"mc2_size": 0.6}"#, 500_000_000).unwrap();
    assert!(c.errs.iter().any(|e| e.0 == "mc2_size" && e.1.contains("<= 0.5 = --max-sol")), "the size above the per-buy cap: {:?}", c.errs);
    // the defaults: the decode's three sources (E5 + its sibling on F2US at account 6, MCmC at 8), every number of the brief
    let d = Keys::defaults(CAP);
    assert_eq!(d.src[1].signer, pk(c2::E5_SIBLING));
    assert_eq!(d.src.iter().map(|s| (b58(&s.signer)[..8].to_string(), b58(&s.program)[..8].to_string(), s.mint_ix)).collect::<Vec<_>>(),
        vec![("E5Tpm4ad".to_string(), "F2USdvPt".to_string(), Some(6)), ("34YUq3nu".to_string(), "F2USdvPt".to_string(), Some(6)), ("MCmCLWLu".to_string(), "4LfgsxT5".to_string(), Some(8))]);
    assert_eq!((d.any, d.types.clone(), d.vsol, d.min_age, d.max_age, d.same_idx, d.tail, d.cool, d.arm_max), (true, vec![5, 6, 7, 8], (31_500_000_000, 90_000_000_000), 8, 3_000, 150, 2, 2, 4));
    assert_eq!((d.size, d.exit, d.tries_jito, d.tries_batched, d.tail_rate, d.tail_from, d.max_tps, d.cu_limit, d.max_open), (250_000_000, 1, 24, 8, 0.5, 6, 30, 95_000, 2));
    assert_eq!((d.max_fills, d.loss_cap, d.fee_cap, d.probe_rate, d.probe_fee_cap, d.slot_txs, d.filters.len()), (150, 150_000_000, 100_000_000, 0.10, 300_000_000, 1_080, 0));
    assert_eq!(Keys::defaults(200_000_000).size, 200_000_000, "the default size never above --max-sol");
    // keys_after: absent = default, value = it, refused = the old value
    let old = Keys { tail: 5, size: 300_000_000, filters: vec!["quiet"], ..Keys::defaults(CAP) };
    let c = p(r#"{"mc2": "log", "mc2_tail": 99, "mc2_size": 0.4, "mc2_probe_rate": 0.25, "mc2_filters_live": ["blocklist", "freshwhale"], "mc2_sources": [["E5Tpm4adrxA6bYdNPyrSU8FLKrCa4QGaCbjSniNHVMrq", "F2USdvPt8T4yexQpHUp5CDr4EQe359z2bN1oos3yLYFN"]]}"#);
    let k = c2::keys_after(&c, &old, CAP);
    assert_eq!((k.tail, k.size, k.probe_rate, k.probe_ppm(), k.filters.clone(), k.src.len(), k.src[0].mint_ix), (5, 400_000_000, 0.25, 250_000, vec!["blocklist", "freshwhale"], 1, Some(6)));
    assert_eq!(c2::keys_after(&p(r#"{"mc2": "log"}"#), &old, CAP), Keys::defaults(CAP), "absent keys go back to their defaults");
    assert!(ctl_parse(b"[1]", CAP).is_err() && ctl_parse(b"{", CAP).is_err());
    // THE MODE MACHINE: probe / live at the FIRST read are HELD at log; log then live applies; a dry run refuses; a budget latches
    let mut m = Modes::default();
    let st = m.step(&Kv::Val(Mode::Live), false);
    assert_eq!((st.mode, st.held_now, m.held), (Mode::Log, true, true));
    assert_eq!(m.step(&Kv::Val(Mode::Live), false).mode, Mode::Log, "still held");
    assert_eq!(m.step(&Kv::Val(Mode::Log), false).mode, Mode::Log);
    assert_eq!(m.step(&Kv::Val(Mode::Probe), false).mode, Mode::Probe);
    assert_eq!(m.step(&Kv::Bad, false).mode, Mode::Probe, "a refused mode keeps the old one");
    m.latch();
    assert_eq!((m.cur(), m.step(&Kv::Val(Mode::Probe), false).mode), (Mode::Log, Mode::Log), "after a budget: held until the key reads something else");
    m.step(&Kv::Val(Mode::Log), false);
    assert_eq!(m.step(&Kv::Val(Mode::Live), false).mode, Mode::Live);
    let mut m = Modes::default();
    m.step(&Kv::Absent, false);
    let st = m.step(&Kv::Val(Mode::Live), true);
    assert_eq!((st.mode, st.refused_dry, st.held_now), (Mode::Log, true, false), "a dry run refuses probe / live (not a first read: no hold)");
}

// ------------------------------------------------------------------------------------------------------------------- the decode
#[test]
fn dip78_mc2_decode_real_instructions() {
    let srcs = c2::default_sources();
    let all = |_: &Pk| true;
    let rs = rows();
    assert_eq!(rs.len(), 10);
    for r in &rs {
        let t = tx_of(r, None, None, 1);
        let (src, mint, typ) = super::super::ps75_e5f::decode(&srcs, &t, &all).unwrap_or_else(|| panic!("{}: decoded", r.tag));
        let want_src = if r.tag.starts_with("E5 ") { 0 } else if r.tag.starts_with("34YU") { 1 } else { 2 };
        assert_eq!((src, mint, typ), (want_src, Some(r.mint), r.typ), "{}", r.tag);
        assert!(r.accounts.contains(&pk("6EF8rrecthR5Dkzon8Nwu78hRvfCKubJ14M5uBEwF6P")), "{}: the pump program in the instruction's accounts", r.tag);
        let (dl, na) = (r.data.len(), r.accounts.len());
        if src < 2 { assert_eq!((dl, na, r.data[0]), (139, 26, 1), "{}", r.tag); assert!(matches!(typ, 5 | 7 | 8)); assert_eq!(r.accounts[6], r.accounts[10], "{}: the mint again at account 10", r.tag); }
        else { assert_eq!((dl, na, &r.data[..2], typ), (273, 29, &[0u8, 6][..], 6), "{}", r.tag); assert_eq!(r.accounts[6], [0u8; 32], "{}: MCmC's account 6 is the system program", r.tag); }
        eprintln!("dip78 mc2 decode {}: slot {} idx {} source {src} type {typ} mint {}", r.tag, r.slot, r.tidx, b58(&r.mint));
    }
    // the sibling is type 07 only in the recording; E5's types 05 / 07 / 08 and MCmC's 06 are all there
    let types: std::collections::BTreeSet<(usize, u8)> = rs.iter().map(|r| (if r.tag.starts_with("E5 ") { 0 } else if r.tag.starts_with("34YU") { 1 } else { 2 }, r.typ)).collect();
    assert_eq!(types.into_iter().collect::<Vec<_>>(), vec![(0, 5), (0, 7), (0, 8), (1, 7), (2, 6)]);
    // an UNKNOWN signer on F2US: not a listed source; with any-signer the program's rows decode it (the payer as their signer)
    let r = row("E5 type 07 buy");
    let stranger = [0x33u8; 32];
    let t = tx_of(&r, None, Some(stranger), 2);
    assert_eq!(super::super::ps75_e5f::decode(&srcs, &t, &all), None);
    let any: Vec<Src> = srcs.iter().map(|s| Src { signer: stranger, ..*s }).collect();
    assert_eq!(super::super::ps75_e5f::decode(&any, &t, &all), Some((0, Some(r.mint), 7)));
    // the MCmC instruction under F2US's index (6) would name the system program: the per-source index matters
    let m = row("MCmC buy");
    let wrong = vec![Src { mint_ix: Some(6), ..srcs[2] }];
    assert_eq!(super::super::ps75_e5f::decode(&wrong, &tx_of(&m, None, None, 3), &all), Some((0, Some([0u8; 32]), 6)));
}

// ------------------------------------------------------------------------------------------------------------------- the gate
#[test]
fn dip78_mc2_gate_edges_and_e5_vectors() {
    let band = (31_500_000_000u64, 90_000_000_000u64);
    // 50 SOL: 4.08 % = 2.04 SOL binds; 40 SOL: 4.08 % = 1.632 SOL, the 2.0 SOL line binds
    assert!(gate07(50 * S, 50 * S - 2_040_000_000, band) && !gate07(50 * S, 50 * S - 2_039_999_999, band));
    assert!(gate07(40 * S, 38 * S, band) && !gate07(40 * S, 38 * S + 1, band));
    // the band on V (now): 31.5 and 90 inclusive
    assert!(gate07(34 * S, 31_500_000_000, band) && !gate07(34 * S, 31_499_999_999, band));
    assert!(gate07(95 * S, 90 * S, band) && !gate07(95 * S, 90 * S + 1, band));
    assert!(!gate07(40 * S, 40 * S, band) && !gate07(40 * S, 41 * S, band) && !gate07(0, 0, band));
    // V_max: the highest passing V (the band's top caps it), none below the band
    for s in [33_500_000_000u64, 33_499_999_999, 40 * S, 49_019_607_843, 49_019_607_844, 50 * S, 77_777_777_777, 93 * S, 95 * S, 120 * S] {
        match gate_vmax(s, band) {
            Some(v) => { assert!(gate07(s, v, band), "{s}: {v}"); if v < band.1 { assert!(!gate07(s, v + 1, band), "{s}: {v} + 1"); } }
            None => assert!((band.0..=band.1).all(|_| true) && !gate07(s, band.0, band), "{s}: nothing in the band passes"),
        }
    }
    assert_eq!(gate_vmax(33_499_999_999, band), None);
    assert_eq!(gate_vmax(33_500_000_000, band), Some(31_500_000_000));
    assert_eq!(gate_vmax(120 * S, band), Some(90 * S));
    // min_out at V_max on the latest curve's k: our buy fills at V <= V_max, never above it
    let (vs, vt, spend, fr) = (50 * S, 643_800_000_000_000u64, 250_000_000u64, 0.0125);
    let vmax = gate_vmax(vs, band).unwrap();
    let (mo, lim, vl) = gate_min_out(vs, vt, spend, fr, vmax).unwrap();
    assert_eq!(vl, vmax);
    let at = |v: u64| pl::buy_out(v, (vs as u128 * vt as u128 / v as u128) as u64, spend, fr);
    // (min_out is the float formula floored, as T2 / RA's limit: within ~1e-9 of V_max the gate is a hair stricter, never looser)
    assert!(at(vmax - 1_000_000) >= mo && at(vmax + 1_000_000) < mo && at(vmax + 100) < mo, "fills up to V_max, never above it");
    assert!((lim - vmax as f64 / (vs as f64 * vt as f64 / vmax as f64)).abs() < 1e-18);
    assert!(gate_min_out(vs, vt, spend, fr, vs + 1).is_none() && gate_min_out(0, vt, spend, fr, vmax).is_none());
    // THE S FRESHNESS RULE: the executed feed at most one slot behind the slot we send into
    assert!(s_fresh(1000, 1000) && s_fresh(1000, 1001) && !s_fresh(1000, 1002) && s_fresh(1005, 1001));
    // THE DECODED VECTORS: every mode-07 try whose decoded branch was the gate (drop / BUY / band), its own parameters
    let raw = zstd::decode_all(&include_bytes!("../../../testdata/dip78/e5_t07_vectors.tsv.zst")[..]).unwrap();
    let txt = String::from_utf8(raw).unwrap();
    // the decoded per-try formula with a try's own parameters (f02 <= drop <= f03, drop x 1e6 >= f04 x S, f06 <= V <= f05; -1 = none)
    let general = |s: i64, v: i64, f02: i64, f03: i64, f04: i64, f05: i64, f06: i64| {
        if v < f06 || (f05 >= 0 && v > f05) { return false; }
        let d = (s - v).max(0) as i128;
        d >= f02 as i128 && (f03 < 0 || d <= f03 as i128) && d * 1_000_000 >= f04 as i128 * s.max(0) as i128
    };
    let (mut n, mut buys, mut std, mut std_buys, mut ours, mut lo28) = (0u64, 0u64, 0u64, 0u64, 0u64, 0u64);
    for l in txt.lines().skip(1) {
        let f: Vec<&str> = l.split('\t').collect();
        let num = |i: usize| f[i].parse::<f64>().unwrap() as i64;
        let (s, v, f02, f03, f04, f05, f06, buy) = (num(0), num(1), num(2), num(3), num(4), num(5), num(6), f[8] == "1");
        assert_eq!(general(s, v, f02, f03, f04, f05, f06), buy, "the decoded formula vs the recorded branch: {l}");
        n += 1; if buy { buys += 1; }
        // the type-07 parameters (2.0 SOL, no top, 40,800 ppm, 90 SOL): MC2's gate07, exactly
        if (f02, f03, f04, f05) == (2_000_000_000, -1, 40_800, 90_000_000_000) {
            assert_eq!(gate07(s.max(0) as u64, v as u64, (f06 as u64, f05 as u64)), buy, "gate07 vs the decoded branch: {l}");
            std += 1; if buy { std_buys += 1; }
            if f06 == 31_500_000_000 { ours += 1; assert_eq!(gate07(s.max(0) as u64, v as u64, band), buy); } else { lo28 += 1; }
        }
    }
    eprintln!("dip78 mc2 gate vectors: {n} decisions ({buys} buys) = the decoded formula; {std} with the type-07 parameters ({std_buys} buys) = gate07 ({ours} at our band 31.5..90, {lo28} on the 28 SOL tier); 0 mismatches");
    assert_eq!((n, buys, std, std_buys, ours, lo28), (34_431, 199, 34_107, 197, 25_974, 8_133));
}

// ------------------------------------------------------------------------------------------------------------------- the pure rules
#[test]
fn dip78_mc2_pure_rules() {
    let k = SKeys::default();
    // tries per slot by the leader's client class; the tail rate from window slot 6
    for (c, n) in [("jito", 24), ("agave", 24), ("bam", 8), ("harmonic", 8), ("fd", 8), ("other", 8), ("unknown", 8)] { assert_eq!(tries_for(c, 0, &k), n, "{c}"); assert_eq!(tries_for(c, 5, &k), n); }
    assert_eq!((tries_for("jito", 6, &k), tries_for("fd", 6, &k), tries_for("fd", 40, &k)), (12, 4, 4));
    let k1 = SKeys { tries_batched: 1, tail_rate: 0.05, ..k };
    assert_eq!(tries_for("bam", 9, &k1), 1, "never 0");
    // the log's reference gap: 1080 block txs per slot / the slot's tries
    assert_eq!((gap_of(1_080, 24), gap_of(1_080, 8), gap_of(1_080, 12), gap_of(1_080, 0), gap_of(10, 64)), (45, 135, 90, 1_080, 1));
    // the probe sample: deterministic, about its rate, the mint and the slot both matter
    let m = [0x42u8; 32];
    assert_eq!(probe_hash(&m, 7), probe_hash(&m, 7));
    assert_ne!(probe_hash(&m, 7), probe_hash(&m, 8));
    assert_ne!(probe_hash(&m, 7), probe_hash(&[0x43u8; 32], 7));
    let hits = (0..20_000u64).filter(|i| { let mut x = [0u8; 32]; x[..8].copy_from_slice(&i.to_le_bytes()); sampled(probe_hash(&x, 1_000 + i), 100_000) }).count();
    assert!((1_700..=2_300).contains(&hits), "10 % of 20,000: {hits}");
    assert!(!sampled(probe_hash(&m, 7), 0) && sampled(probe_hash(&m, 7), 1_000_000));
    // THE RATE RULE: room ABOVE the reserve (half the burst) in the lane and the global bucket; the lane walk stops on the global
    let full = |r: f64, b: u32| send::TokenBucket::new(r, b);
    let (g, mut l) = (full(130.0, 32), full(40.0, 10));
    assert_eq!(rate_ok(&g, &l, 1), Ok(()));
    for _ in 0..5 { l.try_take(1); }
    assert_eq!(rate_ok(&g, &l, 1), Err("mc2_reserve_lane"), "5 left of 10: the reserve is T2 / RA's");
    let mut g2 = full(130.0, 32);
    for _ in 0..16 { g2.try_take(1); }
    assert_eq!(rate_ok(&g2, &full(40.0, 10), 1), Err("mc2_reserve_global"));
    let mut seen = Vec::new();
    assert_eq!(pick(3, 1, |j| { seen.push(j); if j == 0 { Ok(()) } else { Err("mc2_reserve_lane") } }), Ok(0));
    assert_eq!(seen, vec![1, 2, 0], "the planned lane, then the next ones in route order");
    let mut seen = Vec::new();
    assert_eq!(pick(3, 0, |j| { seen.push(j); Err("mc2_reserve_global") }), Err("mc2_reserve_global"));
    assert_eq!(seen, vec![0]);
    // R1: >= 6 SOL by >= 3 buys in a slot, or >= 8 SOL over two slots
    let mut r = R1St::default();
    assert!(!r1_buy(&mut r, 10, 2 * S) && !r1_buy(&mut r, 10, 2 * S) && r1_buy(&mut r, 10, 2 * S), "3 buys, 6 SOL");
    let mut r = R1St::default();
    assert!(!r1_buy(&mut r, 10, 3 * S) && !r1_buy(&mut r, 10, 3 * S + 1), "6 SOL in 2 buys is not the slot rule");
    assert!(r1_buy(&mut r, 11, 2 * S), "6 + 2 = 8 SOL over two slots");
    assert!(!r1_buy(&mut r, 13, 2 * S), "a gap resets the previous slot");
}

// ------------------------------------------------------------------------------------------------------------------- log windows
#[test]
fn dip78_mc2_log_windows_on_the_probe() {
    let _l = TAP_TESTS.lock().unwrap_or_else(|e| e.into_inner());
    let (e7, e5, e8, mc) = (row("E5 type 07 no-op"), row("E5 type 05 no-op"), row("E5 type 08 no-op"), row("MCmC no-op"));
    let mut c = Ctx::new(&[]);
    let mut t0 = c.token(1, 1000, 45 * S);
    let mut z = c.token(9, 1001, 40 * S);
    let e = t0.sell(CREATOR, S); c.tx(1010, 5, vec![e], vec![]);
    // ABSENT: nothing runs (a try, trades: no state, no record)
    c.try_(&e7, t0.mint, 1011, Some(7), None);
    assert!(!c.p.mc2.on && !c.p.mc2.used && c.p.mc2.last.is_empty() && c.p.mc2.open.is_empty() && c.p.mc2.n.tries == 0 && c.p.mc2_status().is_empty());
    assert!(c.recs.iter().all(|r| r.get("dip78").is_none() && !r["ev"].as_str().unwrap_or("").starts_with("mc2_")));
    // "off" with every other key: nothing written; a refused value alone: nothing
    c.keys(r#"{"mc2": "off", "mc2_tail": 3, "mc2_size": 0.1, "mc2_bogus": 1}"#);
    assert!(!c.p.mc2.used && !c.p.mc2.on && c.recs.iter().all(|r| r.get("dip78").is_none()));
    // LOG: the switch, the tap (E5F's tap: MC2's signers), the change record / line
    c.keys(r#"{"mc2": "log", "mc2_types": [5, 6, 7]}"#);
    assert!(c.p.mc2.on && c.p.mc2.used && c.p.mc2.mode == Mode::Log && arbx::feeds::e5f_on());
    let r = c.ev("presend_live_ledger_mode").into_iter().last().unwrap();
    assert!(r["ok"] == true && r["dip78"]["mc2"]["mc2"] == "log" && r["was"]["dip78"]["mc2"]["mc2"] == "off", "{r}");
    let l = c.lines.iter().rev().find(|l| l.contains("LEDGER MODES dip78")).unwrap().clone();
    assert!(l.contains("mc2 \"off\" -> \"log\"") && l.contains("MC2 LOG") && l.contains("NOTHING SENT") && l.contains("E5Tpm4ad.. on F2USdvPt.. (mint = account 6) / 34YUq3nu.. on F2USdvPt.. (mint = account 6) / MCmCLWLu.. on 4LfgsxT5.. (mint = account 8)"), "{l}");
    // THE OPEN RULES: no curve since on; the type filter (08 not listed now); a mint we do not follow; young; vSOL out of the band
    c.try_(&e7, t0.mint, 1012, Some(3), None);
    c.try_(&e8, t0.mint, 1012, Some(4), None);
    c.try_(&e7, [0xEEu8; 32], 1012, Some(5), None);
    let mut young = c.token(2, 1006, 45 * S);
    let e = young.sell(CREATOR, S / 10); c.tx(1012, 6, vec![e], vec![]);
    c.try_(&e7, young.mint, 1013, Some(2), None);
    let mut low = c.token(3, 1001, 33 * S);
    let e = low.sell(CREATOR, 2 * S); c.tx(1013, 3, vec![e], vec![]);
    c.try_(&e5, low.mint, 1013, Some(4), None);
    let n = &c.p.mc2.n;
    assert_eq!((n.tries, n.type_skip, n.no_state, n.not_followed, n.young, n.vsol_out, n.windows), (4, 1, 1, 1, 1, 1, 0), "{n:?}");
    c.keys(r#"{"mc2": "log"}"#);
    // R1 (a log field): 3 buys of 2.1 SOL in slot 1018 on t0 (vSOL 44..50, age 18) -> fired at 1018
    for i in 0..3 { let e = t0.buy([0x60 + i; 32], 2_100_000_000); c.tx(1018, 10 + i as u64, vec![e], vec![]); }
    assert_eq!(c.p.mc2.r1[&t0.mint].fired, 1018);
    let e = t0.sell([0x21; 32], 6_300_000_000); c.tx(1019, 9, vec![e], vec![]);
    // WINDOW on t0: a type-07 try at block index 7 (<= 150): our tries the SAME slot; its signer, type, the R1 field
    let v_pre = t0.v;
    let sig = c.try_(&e7, t0.mint, 1020, Some(7), None);
    let w = &c.p.mc2.open[&t0.mint];
    assert_eq!((w.first.0, w.first.1, w.first.3, w.start, w.lo, w.hi, w.tries, w.pre.vsol, w.src), (1020, Some(7), 7, "same_slot", 1020, 1022, 1, v_pre, 0));
    assert_eq!((w.r1["fired"].as_bool(), w.r1["slots_before"].as_u64()), (Some(true), Some(2)));
    // further tries of any source keep it open (the sibling's type 07, MCmC's 06): +2 slots after the last
    c.try_(&row("34YU type 07 no-op"), t0.mint, 1021, Some(20), None);
    c.try_(&mc, t0.mint, 1022, Some(4), None);
    let w = &c.p.mc2.open[&t0.mint];
    assert_eq!((w.tries, w.try_slots, w.last_try, w.hi, w.by_type.get(&6).copied()), (3, 3, 1022, 1024, Some(1)));
    // a small sell in an armed slot (no gate pass), then THE DUMP at 1023 idx 300: -3 SOL from ~44 = 6.8 % > 4.08 % and >= 2 SOL against the
    // state 135 txs before (1080 / 8 tries: no leader book = a batched client) -> the would-fill closes the window (log)
    let e = t0.sell([0x23; 32], S / 5); c.tx(1023, 100, vec![e], vec![]);
    let v_ref = t0.v;
    let e = t0.sell([0x24; 32], 3 * S); c.tx(1023, 300, vec![e], vec![]);
    let v_at = t0.v;
    assert!(c.p.mc2.open.is_empty() && c.p.mc2.pend.len() == 1, "closed, waiting for the next slot");
    // the source buys 12 txs behind the crossing (E5's signer); the next slot: two trades; the clock past 1024 writes the record
    let e = t0.buy(pk(super::super::ps75_e5f::E5_SIGNER), S / 2); c.tx(1023, 312, vec![e], vec![]);
    let e = t0.buy([0x25; 32], S); c.tx(1024, 30, vec![e], vec![]);
    let e = t0.sell([0x26; 32], S / 5); c.tx(1024, 700, vec![e], vec![]);
    assert!(c.win(&t0.mint).is_none());
    // a try while the mint cools down (2 slots after the close at 1023): counted
    c.try_(&e7, t0.mint, 1025, Some(3), None);
    let e = z.buy([0x27; 32], S / 100); c.tx(1026, 1, vec![e], vec![]);
    let r = c.win(&t0.mint).expect("written once 1024 was over");
    assert_eq!(c.p.mc2.n.cooldown, 1);
    assert_eq!((r["mode"].as_str(), r["trigger"].as_str(), r["start"].as_str(), r["first"]["idx"].as_u64(), r["first"]["typ"].as_u64(), r["first"]["sig"].as_str().map(String::from)),
        (Some("log"), Some("follow"), Some("same_slot"), Some(7), Some(7), Some(bs58::encode(&sig).into_string())), "{r}");
    assert_eq!((r["lo"].as_u64(), r["hi"].as_u64(), r["close"].as_str(), r["tries"].as_u64(), r["gate"].as_str(), r["k"].as_u64(), r["size"].as_u64(), r["n_pos"].as_u64()),
        (Some(1020), Some(1023), Some("would_fill"), Some(3), Some("t07"), Some(8), Some(250_000_000), Some(2)), "{r}");
    assert_eq!(r["ks"], serde_json::json!([8, 8, 8, 8]));
    let f = &r["wf"];
    assert_eq!((f["slot"].as_u64(), f["idx"].as_u64(), f["vsol"].as_f64(), f["ref_vsol"].as_f64(), f["next"]["n"].as_u64()), (Some(1023), Some(300), Some(v_at as f64 / 1e9), Some(v_ref as f64 / 1e9), Some(2)), "{f}");
    assert!(f["drop_pct"].as_f64().unwrap() > 4.08 && f["drop_vsol"].as_f64().unwrap() >= 2.0, "{f}");
    assert_eq!((r["rival_buy"].clone(), r["rival_first"].as_bool(), r["rival_behind"].as_u64()), (serde_json::json!([1023, 312]), Some(true), Some(12)));
    let g = &r["gates"];
    assert!(g["blocklist"].is_null() && g["age"] == 20 && g["rearm_age_skip"] == false && g["holders6"].is_u64() && g["quiet"].is_null() && r["block"] == serde_json::json!([]), "{g}");
    assert!(r["r1"]["fired"] == true && r["overlap"].is_null() && r["probe"].is_null() && r["live"].is_null(), "{r}");
    // NEXT SLOT start: a try at index 200 (> 150) on z; an unknown signer's try (any signer on F2US, no index known) on another token
    c.try_(&e7, z.mint, 1030, Some(200), None);
    assert_eq!((c.p.mc2.open[&z.mint].start, c.p.mc2.open[&z.mint].lo, c.p.mc2.open[&z.mint].hi), ("next_slot", 1031, 1032));
    let mut u = c.token(4, 1001, 50 * S);
    let e = u.sell(CREATOR, S / 10); c.tx(1030, 7, vec![e], vec![]);
    c.try_(&e7, u.mint, 1030, None, Some([0x33; 32]));
    assert_eq!((c.p.mc2.open[&u.mint].start, c.p.mc2.n.any_signer, b58(&c.p.mc2.open[&u.mint].signer)), ("next_slot", 1, b58(&[0x33; 32])));
    // the curve leaves the band in an armed slot (a buy to above 90 SOL): z closes "vsol_out"
    let e = z.buy([0x29; 32], 60 * S); c.tx(1031, 500, vec![e], vec![]);
    assert!(!c.p.mc2.open.contains_key(&z.mint));
    // the TAIL: u (no more tries, no gate pass) closes when the clock passes its last slot; ARM_MAX caps a long tail
    c.keys(r#"{"mc2": "log", "mc2_tail": 10}"#);
    let mut v = c.token(5, 1001, 60 * S);
    let e = v.sell(CREATOR, S / 10); c.tx(1034, 7, vec![e], vec![]);
    c.try_(&e7, v.mint, 1034, Some(9), None);
    assert_eq!(c.p.mc2.open[&v.mint].hi, 1038, "tail 10 capped by arm_max 4");
    let e = v.buy([0x2A; 32], S / 100); c.tx(1039, 1, vec![e], vec![]);
    assert!(!c.p.mc2.open.contains_key(&u.mint) && !c.p.mc2.open.contains_key(&v.mint));
    assert_eq!((c.win(&u.mint).unwrap()["close"].as_str(), c.win(&v.mint).unwrap()["close"].as_str(), c.win(&z.mint).unwrap()["close"].as_str()), (Some("tail"), Some("tail"), Some("vsol_out")));
    // LATE: a try seen when the clock is already more than arm_max (4) slots past it opens nothing
    c.try_(&e7, v.mint, 1033, Some(3), None);
    assert_eq!(c.p.mc2.n.late, 1);
    // OLD: age > 3000 slots
    let mut o = c.token(6, 1001, 50 * S);
    let e = o.sell(CREATOR, S / 10); c.tx(4100, 7, vec![e], vec![]);
    c.try_(&e7, o.mint, 4101, Some(9), None);
    assert_eq!(c.p.mc2.n.old, 1);
    // the status line, run_end, the paper wants the record
    let st = c.p.mc2_status();
    assert!(st.starts_with(" | MC2 LOG: tries ") && st.contains("would-fills 1") && st.contains("rival first 1/1"), "{st}");
    assert!(c.p.status().contains(" | MC2 LOG: "));
    let fin = c.p.finish(4200, None);
    c.drain();
    let j = &fin["dip78_mc2"];
    assert!(j["counts"]["windows"] == 4 && j["counts"]["would_fills"] == 1 && j["counts"]["r1_windows"] == 1 && j["mode"] == "log" && j["keys"]["mc2_tail"] == 10, "{j}");
    assert!(super::super::ps70_paper::wanted("mc2_window"));
    // off: the state goes, the tap goes
    c.keys(r#"{"mc2": "off"}"#);
    assert!(!c.p.mc2.on && c.p.mc2.last.is_empty() && !arbx::feeds::e5f_on());
}

// ------------------------------------------------------------------------------------------------------------------- probe
#[test]
fn dip78_mc2_probe_end_to_end() {
    let _l = TAP_TESTS.lock().unwrap_or_else(|e| e.into_inner());
    let _acct = ACCT_TESTS.lock().unwrap_or_else(|e| e.into_inner());
    arbx::feeds::own_fail_watch(USER);
    let e7 = row("E5 type 07 no-op");
    let mut c = Ctx::new(&[]);
    // "probe" at the FIRST read: HELD at log (a record + a line)
    c.keys(r#"{"mc2": "probe", "mc2_probe_rate": 1.0}"#);
    assert_eq!(c.p.mc2.mode, Mode::Log);
    assert!(c.ev("presend_live_ledger_mode").iter().any(|r| r["ok"] == false && r["err"] == "held") && c.lines.iter().any(|l| l.contains("HELD at log")), "{:?}", c.lines);
    c.keys(r#"{"mc2": "log", "mc2_probe_rate": 1.0}"#);
    c.keys(r#"{"mc2": "probe", "mc2_probe_rate": 1.0, "mc2_probe_fee_cap": 0.004}"#);
    assert_eq!(c.p.mc2.mode, Mode::Probe);
    assert!(c.lines.iter().rev().find(|l| l.contains("LEDGER MODES dip78")).unwrap().contains("MC2 PROBE"));
    let mut t = c.token(1, 1000, 45 * S);
    let e = t.sell(CREATOR, S); c.tx(1010, 5, vec![e], vec![]);
    // a window: sampled (rate 1.0); its probe part at the next executed pump tx: an own-id-space window, NOT armed, MC2's sender registry
    c.try_(&e7, t.mint, 1020, Some(7), None);
    assert_eq!(c.p.mc2.arm_q, vec![t.mint]);
    let e = t.buy([0x21; 32], S / 100); c.tx(1020, 20, vec![e], vec![]);
    let pid = c.p.mc2.open[&t.mint].pid.expect("a probe window");
    assert!(is_probe_id(pid) && pid == M2P0 + 1 && !c.p.armed.contains_key(&t.mint) && c.p.blocks_reactive(&t.mint).is_none(), "never armed: T2 / RA / the reactive buys go on");
    assert_eq!(c.p.sh.m2.get(pid), Some(M2W { probe: true, lo: 1020 }));
    { let g = c.p.sh.wins.lock().unwrap(); let sw = g.iter().find(|s| s.id == pid).unwrap(); assert_eq!((sw.en_slot, sw.spend, sw.vsol), (1022, 250_000_000, t.v)); }
    let w = c.p.mc2.open[&t.mint].id;
    // a probe try (as the sender registers it): MC2's own book (not the real tries' book, no last deadline on the mint)
    let x46 = |sv: u64, st: u64, min: u64| psprobe46::X46 { probe: None, ab: 0, spend: 250_000_000, fr: arbx::presend::fee_rate(95, 30), sv, st, min };
    let (sv, st) = (t.v, t.t);
    let real = gate_min_out(sv, st, 250_000_000, arbx::presend::fee_rate(95, 30), gate_vmax(sv, (31_500_000_000, 90_000_000_000)).unwrap()).unwrap().0;
    c.atx.send(att(pid, [0xA1; 64], 1021, t.mint, psprobe46::PROBE_MIN_OUT, x46(sv, st, real))).unwrap();
    c.atx.send(att(pid, [0xA2; 64], 1021, t.mint, psprobe46::PROBE_MIN_OUT, x46(sv, st, real))).unwrap();
    c.p.tick(1020, None);
    assert!(c.p.mc2.patts.contains_key(&[0xA1; 64]) && !c.p.atts.contains_key(&[0xA1; 64]) && !c.p.last_deadline.contains_key(&t.mint));
    // THE DUMP at 1021 idx 100 (the crossing), a trade at 105, OUR PROBE lands (failed) at 110, the source buys at 120
    let e = t.sell([0x24; 32], 3 * S); c.tx(1021, 100, vec![e], vec![]);
    let e = t.buy([0x25; 32], S / 50); c.tx(1021, 105, vec![e], vec![]);
    c.failed([0xA1; 64], 1021, 110, 2_000_000);
    let e = t.buy(pk(super::super::ps75_e5f::E5_SIGNER), S / 2); c.tx(1021, 120, vec![e], vec![]);
    assert_eq!((c.p.mc2.n.p_landed, c.p.mc2.n.p_fees), (1, 2_000_000));
    assert_eq!((c.p.st.fees, c.p.fee_24h), (0, 0), "never the run's fee budget");
    c.p.tick(1023, None);
    c.drain();
    let r = c.ev("mc2_probe").into_iter().find(|r| r["sig"] == bs58::encode([0xA1u8; 64]).into_string()).expect("the landing record");
    assert_eq!((r["w"].as_u64(), r["pw"].as_u64(), r["slot"].as_u64(), r["idx"].as_u64(), r["cross"].clone(), r["ahead"].as_u64(), r["next_slot"].as_bool(), r["first"].as_str()),
        (Some(w), Some(pid), Some(1021), Some(110), serde_json::json!([1021, 100]), Some(1), Some(false), Some("us")), "{r}");
    assert_eq!((r["min_out"].as_u64(), r["would_min_out"].as_u64(), r["first_try"].clone(), r["trades_after_try"].as_u64()), (Some(u64::MAX), Some(real), serde_json::json!([1020, 7]), Some(3)), "{r}");
    assert!(r["gate"]["pass"] == true && r["would_fill"] == true && r["gate"]["s"] == sv, "the gate at our landing: S at signing, V after the dump: {r}");
    // the second try never seen: unseen past its deadline + 3
    c.p.tick(1026, None);
    c.drain();
    assert!(c.ev("mc2_probe").iter().any(|r| r["res"] == "unseen" && r["sig"] == bs58::encode([0xA2u8; 64]).into_string()));
    // an impossible fill (our buy carrying a probe's signature): never a fill, loud, the orphan path
    c.atx.send(att(pid, [0xA3; 64], 1021, t.mint, psprobe46::PROBE_MIN_OUT, x46(sv, st, real))).unwrap();
    c.p.tick(1021, None);
    let e = t.buy(USER, S / 10); c.tx_sig(1022, 50, vec![e], vec![], [0xA3; 64]);
    assert!(c.ev("mc2_probe_filled").len() == 1 && c.lines.iter().any(|l| l.contains("MC2 PROBE FILLED?!")) && c.p.st.orphans == 1 && c.p.st.fills == 0);
    // OVERLAP: a mint a T2 window holds: the window opens (log part), no probe part (mc2_overlap); a T2 arm takes a probe's token over
    let mut a = c.token(2, 1000, 45 * S);
    let e = a.sell(CREATOR, S); c.tx(1030, 5, vec![e], vec![]);
    c.p.armed.insert(a.mint, 9_999);
    c.try_(&e7, a.mint, 1031, Some(7), None);
    let e = a.buy([0x21; 32], S / 100); c.tx(1031, 20, vec![e], vec![]);
    assert_eq!((c.p.mc2.open[&a.mint].pid, c.p.mc2.open[&a.mint].not_armed, c.p.mc2.open[&a.mint].overlap), (None, Some("overlap_armed"), Some("t2")));
    assert!(c.ev("mc2_overlap").iter().any(|r| r["mint"] == b58(&a.mint) && r["other"] == "t2" && r["side"] == "mc2_not_armed"));
    c.p.armed.remove(&a.mint);
    let mut b = c.token(3, 1000, 45 * S);
    let e = b.sell(CREATOR, S); c.tx(1032, 5, vec![e], vec![]);
    c.try_(&e7, b.mint, 1033, Some(7), None);
    let e = b.buy([0x21; 32], S / 100); c.tx(1033, 20, vec![e], vec![]);
    let pb = c.p.mc2.open[&b.mint].pid.unwrap();
    c.p.mc2_take_over(&b.mint);
    c.drain();
    assert!(c.p.sh.m2.get(pb).is_none() && !c.p.sh.wins.lock().unwrap().iter().any(|s| s.id == pb) && c.p.mc2.n.p_superseded == 1);
    assert!(c.ev("mc2_overlap").iter().any(|r| r["side"] == "probe_superseded" && r["mint"] == b58(&b.mint)));
    // THE PROBE FEE CAP (0.004 SOL): a second landing of 2.5 mSOL -> back to LOG by itself, held; the probe windows end
    let mut d = c.token(4, 1000, 45 * S);
    let e = d.sell(CREATOR, S); c.tx(1034, 5, vec![e], vec![]);
    c.try_(&e7, d.mint, 1035, Some(7), None);
    let e = d.buy([0x21; 32], S / 100); c.tx(1035, 20, vec![e], vec![]);
    let pd = c.p.mc2.open[&d.mint].pid.unwrap();
    c.atx.send(att(pd, [0xA4; 64], 1035, d.mint, psprobe46::PROBE_MIN_OUT, x46(d.v, d.t, u64::MAX / 2))).unwrap();
    c.p.tick(1035, None);
    c.failed([0xA4; 64], 1035, 40, 2_500_000);
    assert_eq!((c.p.mc2.mode, c.p.mc2.latch), (Mode::Log, Some("mc2_probe_fee_cap")));
    assert!(c.ev("mc2_budget").iter().any(|r| r["budget"] == "mc2_probe_fee_cap") && c.lines.iter().any(|l| l.contains("MC2 BUDGET REACHED (mc2_probe_fee_cap")));
    assert!(c.p.sh.m2.get(pd).is_none() && c.p.mc2.pby.is_empty(), "the probe windows end");
    c.keys(r#"{"mc2": "probe", "mc2_probe_rate": 1.0, "mc2_probe_fee_cap": 0.004}"#);
    assert_eq!(c.p.mc2.mode, Mode::Log, "held after the budget");
    let fin = c.p.finish(1100, None);
    let j = &fin["dip78_mc2"]["counts"]["probe"];
    assert!(j["windows"] == 3 && j["landed"] == 2 && j["unseen"] == 1 && j["ahead_p50"] == 1 && j["first_us"] == 1 && j["would_fill"] == 1 && j["impossible"] == 1, "{j}");
    arbx::feeds::e5f_watch(&[]);
}

// ------------------------------------------------------------------------------------------------------------------- live
#[test]
fn dip78_mc2_live_end_to_end() {
    let _l = TAP_TESTS.lock().unwrap_or_else(|e| e.into_inner());
    let _acct = ACCT_TESTS.lock().unwrap_or_else(|e| e.into_inner());
    arbx::feeds::own_fail_watch(USER);
    let e7 = row("E5 type 07 no-op");
    let mut c = Ctx::new(&[]);
    c.keys(r#"{"mc2": "live", "mc2_max_fills": 1}"#);
    assert_eq!(c.p.mc2.mode, Mode::Log, "live at the first read: HELD");
    c.keys(r#"{"mc2": "log", "mc2_max_fills": 1}"#);
    c.keys(r#"{"mc2": "live", "mc2_max_fills": 1}"#);
    assert_eq!(c.p.mc2.mode, Mode::Live);
    assert!(c.lines.iter().rev().find(|l| l.contains("LEDGER MODES dip78")).unwrap().contains("MC2 LIVE: "));
    let mut t = c.token(1, 1000, 45 * S);
    let e = t.sell(CREATOR, S); c.tx(1010, 5, vec![e], vec![]);
    c.try_(&e7, t.mint, 1050, Some(7), None);
    let e = t.buy([0x21; 32], S / 100); c.tx(1050, 20, vec![e], vec![]);
    let lid = c.p.mc2.open[&t.mint].lid.expect("a live window");
    // the live window: in `armed` (one window per token), the PF1 machinery's story (MC2's), MC2's sender registry (not PF1's)
    assert!(c.p.armed.get(&t.mint) == Some(&lid) && c.p.mc2_w(lid) && c.p.pf1_m2(lid) && c.p.pf1_w(lid) && c.p.sh.pf1.get(lid).is_none());
    assert_eq!(c.p.sh.m2.get(lid), Some(M2W { probe: false, lo: 1050 }));
    assert_eq!(c.p.blocks_reactive(&t.mint), Some("presend_armed"));
    assert!(c.lines.iter().any(|l| l.starts_with(&format!("  MC2 ARM w{lid} "))));
    assert_eq!(c.p.pf1_tag(lid).map(|x| x.0), Some("mc2"));
    assert!(c.p.pf1_rz(lid).is_some() && c.p.pf1_exit(lid) == Some((1, 0)));
    // a T2 trigger on the token is blocked_armed: recorded as MC2's overlap
    c.p.mc2_blocked_note(&t.mint, "t2");
    c.drain();
    assert!(c.ev("mc2_overlap").iter().any(|r| r["side"] == "t2_blocked" && r["mint"] == b58(&t.mint)));
    // two tries (as the sender registers them): one FAILS (its fee: MC2's 24 h budget, never the run's), one FILLS
    let x46 = psprobe46::X46 { probe: None, ab: 0, spend: 250_000_000, fr: 0.0125, sv: t.v, st: t.t, min: 1 };
    c.atx.send(att(lid, [0xB1; 64], 1051, t.mint, 1, x46)).unwrap();
    c.atx.send(att(lid, [0xB2; 64], 1051, t.mint, 1, x46)).unwrap();
    c.p.tick(1050, None);
    assert_eq!(c.p.mc2.live[&lid].sent, 2);
    let fees0 = (c.p.st.fees, c.p.fee_24h);
    c.failed([0xB2; 64], 1051, 40, 7_000);
    assert_eq!(((c.p.st.fees, c.p.fee_24h), c.p.mc2.fee_24h, c.p.mc2.n.l_fee_failed), (fees0, 7_000, 7_000));
    let e = t.sell([0x24; 32], 3 * S); c.tx(1051, 100, vec![e], vec![]);
    let e = t.buy(USER, 250_000_000); c.tx_sig(1051, 110, vec![e], vec![], [0xB1; 64]);
    let fill = c.ev("presend_live_fill").into_iter().last().expect("the fill");
    assert_eq!((fill["kind"].as_str(), fill["mc2"]["w"].as_u64(), fill["mc2"]["slot"].as_u64(), fill["spend"].as_u64()), (Some("mc2"), Some(c.p.mc2.n.windows), Some(1051), Some(250_000_000)), "{fill}");
    assert!(c.lines.iter().any(|l| l.contains("PRESEND LIVE FILL") && l.ends_with("[mc2]")), "{:?}", c.lines);
    assert!(c.ev("mc2_fill").len() == 1 && c.ev("mc2_live_end").iter().any(|r| r["why"] == "fill"));
    assert_eq!((c.p.sh.m2.open_pos.load(Ordering::Relaxed), c.p.sh.pause_pos.load(Ordering::Relaxed), c.p.st.fills), (1, false, 0), "MC2's own position count; no one-position pause; not the run's fills");
    // the window closed at our fill; its gate pass (the dump at idx 100) is valued once the next slot is over
    assert!(c.p.mc2.open.is_empty() && c.p.mc2.pend.len() == 1 && c.win(&t.mint).is_none());
    // the budget (mc2_max_fills 1): back to LOG by itself
    assert_eq!((c.p.mc2.mode, c.p.mc2.latch), (Mode::Log, Some("mc2_max_fills")));
    assert!(c.ev("mc2_budget").iter().any(|r| r["budget"] == "mc2_max_fills") && c.lines.iter().any(|l| l.contains("MC2 BUDGET REACHED (mc2_max_fills: 1 fills >= 1)")));
    // the exit one slot after the landing (the slot timer), the plain sell round
    c.p.tick(1051, None);
    assert!(c.p.pos[&t.mint].exit.is_none());
    c.p.tick(1052, None);
    c.drain();
    let ex = c.ev("presend_live_exit").into_iter().last().expect("the exit");
    assert_eq!((ex["kind"].as_str(), ex["slots_held"].as_i64()), (Some("mc2"), Some(1)));
    assert!(c.p.take_cmds().iter().any(|x| matches!(x, Cmd::Sell { .. })));
    // the land records say "mc2"; the clock past 1052 writes the window's record
    let mut o = c.token(7, 1001, 45 * S);
    let e = o.buy([0x2B; 32], S / 100); c.tx(1053, 1, vec![e], vec![]);
    let wr = c.win(&t.mint).expect("the window's record");
    assert_eq!((wr["close"].as_str(), wr["mode"].as_str(), wr["live"]["w"].as_u64(), wr["live"]["fill"]["slot"].as_u64(), wr["wf"]["idx"].as_u64()), (Some("fill"), Some("live"), Some(lid), Some(1051), Some(100)), "{wr}");
    c.p.tick(1060, None);
    c.drain();
    assert!(c.ev("presend_attempt_land").iter().filter(|r| r["w"] == lid).all(|r| r["kind"] == "mc2") && c.ev("presend_attempt_land").iter().any(|r| r["w"] == lid));
    // realized -> mc2_realized; live again (log, then live): the loss cap
    c.p.mc2.rz_tx.send((lid, -60_000_000)).unwrap();
    c.p.tick(1061, None);
    c.drain();
    assert!(c.ev("mc2_realized").iter().any(|r| r["pnl"] == -60_000_000) && c.p.mc2.n.realized == -60_000_000);
    c.keys(r#"{"mc2": "log", "mc2_max_fills": 100, "mc2_loss_cap": 0.1}"#);
    c.keys(r#"{"mc2": "live", "mc2_max_fills": 100, "mc2_loss_cap": 0.1}"#);
    assert_eq!(c.p.mc2.mode, Mode::Live);
    c.p.mc2.rz_tx.send((lid, -50_000_000)).unwrap();
    c.p.tick(1062, None);
    c.drain();
    assert_eq!((c.p.mc2.mode, c.p.mc2.latch), (Mode::Log, Some("mc2_loss_cap")));
    // the failed-try fee budget (24 h): live again with a tiny cap
    c.keys(r#"{"mc2": "log", "mc2_max_fills": 100, "mc2_loss_cap": 5, "mc2_fee_cap": 0.001}"#);
    c.keys(r#"{"mc2": "live", "mc2_max_fills": 100, "mc2_loss_cap": 5, "mc2_fee_cap": 0.001}"#);
    c.p.mc2_fee(1_000_000, arbx::feeds::clock::now_ns());
    assert_eq!(c.p.mc2.latch, Some("mc2_fee_cap"));
    let fin = c.p.finish(1100, None);
    let j = &fin["dip78_mc2"]["counts"]["live"];
    assert!(j["windows"] == 1 && j["fills"] == 1 && j["realized"] == -110_000_000 && j["tries"] == 2, "{j}");
    arbx::feeds::e5f_watch(&[]);
}

// ------------------------------------------------------------------------------------------------------------------- the sender
/// THE REAL SENDER THREAD (dry) with a live and a probe MC2 window: per-client tries per slot from the leader book, the probe twin can
/// never fill, the live limit at the gate's V_max, CU limit 95,000, MC2's own rate cap, the S freshness rule
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn dip78_mc2_sender_tries_cap_and_probe_twin() {
    let _g = crate::audit_tests::BH_GLOBALS.lock().unwrap_or_else(|e| e.into_inner());
    const SLOT: u64 = 78_000_000_000;
    let toml_of = |s: &str| -> arbx::config::SendPath { toml::from_str(s).unwrap() };
    let pcs = vec![toml_of("name = \"flashblock-ps\"\nkind = \"helius\"\nurl = \"http://127.0.0.1:1/fast?swqos_only=true\"\ntip_lamports = 100000\n"),
                   toml_of("name = \"speedlanding-ps\"\nkind = \"nozomi\"\nurl = \"http://127.0.0.1:1/?c=t78\"\ntip_lamports = 1000000\n")];
    let paths = send::Paths::new(&pcs, send::PathsOpts::default(), arbx::rec::Rec::off(), false).await.unwrap().0;
    let mut cfg = gold::gold_cfg();
    cfg.dry = true; cfg.max_per_sec = 1_000; cfg.path_max_per_sec = 1_000;
    let key = SigningKey::from_bytes(&[0x78; 32]);
    let user = key.verifying_key().to_bytes();
    let mut routes: FxHashMap<String, Vec<RouteP>> = FxHashMap::default();
    routes.insert("default".into(), paths.list.iter().map(|p| RouteP { path: p.clone(), fast: None, bucket: send::TokenBucket::new(1_000.0, 250) }).collect());
    let (p, _atx, orx) = PsLive::for_test(cfg.clone(), user);
    let sc = SCfg { cfg, user, key, guard: GuardEnc { disc: 15, op: 5, acct: false }, routes, handle: tokio::runtime::Handle::current(), fpg: None };
    *BLOCKHASH_CACHE.lock().unwrap() = Some(([0x5A; 32], Instant::now(), 1_000));
    // the leader book: two Jito slots, two Firedancer slots, then BAM
    lat::test_book(SLOT, Some(&["JitoLabs", "JitoLabs", "Firedancer", "Firedancer", "AgaveBam", "AgaveBam", "AgaveBam", "AgaveBam"]));
    let (sh, out) = (p.sh.clone(), p.out.clone());
    sh.slot.store(SLOT, Ordering::Relaxed);
    sh.m2.exec.store(SLOT, Ordering::Relaxed);
    sh.m2.set_keys(SKeys { max_tps: 1_000, ..SKeys::default() });
    let (atx, arx) = crossbeam_channel::unbounded::<Att>();
    sh.exited.store(false, Ordering::SeqCst);
    let th = { let sh = sh.clone(); std::thread::spawn(move || sender(sh, sc, out, atx)) };
    let now = arbx::fast::mono_ns();
    let mk = |id: u64| { let mut w = gold::gold_win(id, false, None, 0); w.st_ns = now; w.en_slot = SLOT + 7; w.spend = 250_000_000; w.pace = pl::Pace::new(now, 8, 400_000_000); w };
    let pid = M2P0 + 1;
    sh.m2.put(801, M2W { probe: false, lo: SLOT });
    sh.m2.put(pid, M2W { probe: true, lo: SLOT });
    sh.wins.lock().unwrap().push(mk(801));
    sh.wins.lock().unwrap().push(mk(pid));
    // four slots of 400 ms (the tests' slot length): Jito, Jito, Firedancer, Firedancer
    let t = Instant::now();
    for s in 0..4u64 {
        sh.slot.store(SLOT + s, Ordering::Relaxed);
        sh.m2.exec.store(SLOT + s, Ordering::Relaxed);
        while t.elapsed() < Duration::from_millis(400 * (s + 1)) { std::thread::sleep(Duration::from_millis(2)); }
    }
    // the S freshness rule: the executed feed 2 slots behind -> no try
    sh.slot.store(SLOT + 6, Ordering::Relaxed);
    let t1 = Instant::now();
    while t1.elapsed() < Duration::from_millis(250) { std::thread::sleep(Duration::from_millis(2)); }
    let stale = sh.m2.skips.lock().unwrap().get("mc2_stale_s").copied().unwrap_or(0);
    // MC2'S OWN RATE CAP: 5 tries / s (burst 1) on a fresh BAM slot past the tail (4 per slot each window: 8 intents in 400 ms)
    sh.m2.set_keys(SKeys { max_tps: 5, ..SKeys::default() });
    sh.slot.store(SLOT + 7, Ordering::Relaxed);
    sh.m2.exec.store(SLOT + 7, Ordering::Relaxed);
    let n0 = sh.m2.dry.load(Ordering::Relaxed) + sh.m2.pdry.load(Ordering::Relaxed);
    let t2 = Instant::now();
    while t2.elapsed() < Duration::from_millis(1_000) { std::thread::sleep(Duration::from_millis(2)); }
    let capped = sh.m2.dry.load(Ordering::Relaxed) + sh.m2.pdry.load(Ordering::Relaxed) - n0;
    sh.wins.lock().unwrap().clear();
    std::thread::sleep(Duration::from_millis(40));
    sh.stop.store(true, Ordering::SeqCst);
    th.join().unwrap();
    *BLOCKHASH_CACHE.lock().unwrap() = None;
    lat::test_book(0, None);
    let recs: Vec<serde_json::Value> = orx.try_iter().filter_map(|o| o.rec()).collect();
    let per = |ev: &str, w: u64, s: u64| recs.iter().filter(|r| r["ev"] == ev && r["w"] == w && r["slot"] == s).count();
    let live: Vec<usize> = (0..4).map(|s| per("presend_attempt", 801, SLOT + s)).collect();
    let probe: Vec<usize> = (0..4).map(|s| per("mc2_probe_send", pid, SLOT + s)).collect();
    eprintln!("dip78 mc2 sender: live tries per slot {live:?}, probe {probe:?} (Jito, Jito, Firedancer, Firedancer); stale skips {stale}; capped 1 s at 5/s: {capped}");
    for v in [&live, &probe] {
        assert!(v[0] >= 21 && v[0] <= 25 && v[1] >= 21 && v[1] <= 25, "24 per Jito slot: {v:?}");
        assert!(v[2] >= 6 && v[2] <= 9 && v[3] >= 6 && v[3] <= 9, "8 per Firedancer slot: {v:?}");
    }
    assert!(stale > 0 && per("presend_attempt", 801, SLOT + 6) == 0 && per("mc2_probe_send", pid, SLOT + 6) == 0, "the executed feed 2 slots behind: no try");
    assert!(capped <= 8, "MC2's own cap (5 / s, burst 1) over 1 s: {capped}");
    assert!(sh.m2.rate.lock().unwrap().get("mc2_tps").copied().unwrap_or(0) > 0, "the refused tries are counted");
    // the live try: kind mc2, min_out at the gate's V_max on the window's curve (40 SOL / 800M), CU limit 95,000, the deadline slot + 1
    let (vs, vt) = (40_000_000_000u64, 800_000_000_000_000u64);
    let vmax = gate_vmax(vs, (31_500_000_000, 90_000_000_000)).unwrap();
    let (mo, lim, _) = gate_min_out(vs, vt, 250_000_000, 0.0125, vmax).unwrap();
    let l = recs.iter().find(|r| r["ev"] == "presend_attempt" && r["w"] == 801).unwrap();
    assert_eq!((l["kind"].as_str(), l["min_out"].as_u64(), l["cu"].as_u64(), l["spend"].as_u64(), l["mc2"]["probe"].as_bool(), l["mc2"]["v_max"].as_u64()),
        (Some("mc2"), Some(mo), Some(95_000), Some(250_000_000), Some(false), Some(vmax)), "{l}");
    assert!((l["lim"].as_f64().unwrap() - lim).abs() <= lim * 1e-12 && l["deadline"].as_u64() == Some(l["slot"].as_u64().unwrap() + 1) && l.get("guard").is_none(), "{l}");
    // the probe: the SAME try signed with min_out u64::MAX (can never fill), the real min_out kept
    let pr = recs.iter().find(|r| r["ev"] == "mc2_probe_send" && r["w"] == pid).unwrap();
    assert_eq!((pr["min_out"].as_u64(), pr["would_min_out"].as_u64(), pr["cu"].as_u64(), pr["spend"].as_u64(), pr["mc2"]["probe"].as_bool()),
        (Some(u64::MAX), Some(mo), Some(95_000), Some(250_000_000), Some(true)), "{pr}");
    let same_lane = recs.iter().find(|r| r["ev"] == "presend_attempt" && r["w"] == 801 && r["path"] == pr["path"]).expect("a live try on the probe's lane");
    assert_eq!(pr["bytes"], same_lane["bytes"], "the same instructions, accounts and size: the same bytes on the same lane");
    assert!(recs.iter().all(|r| !(r["ev"] == "presend_attempt" && r["w"] == pid)), "a probe is never a presend_attempt (the paper / dipmon count real tries)");
    // MC2's own counts (never the T2 sent / dry counts); the registered tries carry the probe's real min_out
    assert!(sh.m2.dry.load(Ordering::Relaxed) > 0 && sh.m2.pdry.load(Ordering::Relaxed) > 0 && sh.dry.load(Ordering::Relaxed) == 0);
    assert!(arx.try_iter().next().is_none(), "a dry run registers nothing");
}

/// E5F and MC2 both on: the feed's tap is the union of their signers; MC2 reads a shared try's block index without taking it, E5F takes it
/// after (both windows know it); E5F off keeps MC2's signers on the tap, MC2 off then turns it off
#[test]
fn dip78_mc2_with_e5f_shares_the_tap() {
    let _l = TAP_TESTS.lock().unwrap_or_else(|e| e.into_inner());
    let e7 = row("E5 type 07 no-op");
    let mut c = Ctx::new(&[]);
    c.p.e5f_apply(super::super::ps75_e5f::ctl_parse(br#"{"e5f": "log"}"#), "t");
    c.keys(r#"{"mc2": "log"}"#);
    assert!(c.p.e5f.on && c.p.mc2.on && arbx::feeds::e5f_on());
    let mut t = c.token(1, 1000, 45 * S);
    let e = t.sell(CREATOR, S); c.tx(1010, 5, vec![e], vec![]);
    c.try_(&e7, t.mint, 1020, Some(7), None);
    assert_eq!((c.p.e5f.open[&t.mint].first.1, c.p.mc2.open[&t.mint].first.1, c.p.mc2.open[&t.mint].start), (Some(7), Some(7), "same_slot"), "both arms know the try's index");
    // the sibling (an MC2 source only): MC2 takes its index itself
    let mut u = c.token(2, 1000, 45 * S);
    let e = u.sell(CREATOR, S); c.tx(1010, 6, vec![e], vec![]);
    c.try_(&row("34YU type 07 no-op"), u.mint, 1021, Some(9), None);
    assert_eq!((c.p.mc2.open[&u.mint].first.1, c.p.e5f.open.contains_key(&u.mint)), (Some(9), false));
    c.p.e5f_apply(super::super::ps75_e5f::ctl_parse(br#"{"e5f": "off"}"#), "t");
    assert!(!c.p.e5f.on && arbx::feeds::e5f_on(), "MC2's signers stay on the tap");
    c.keys(r#"{"mc2": "off"}"#);
    assert!(!arbx::feeds::e5f_on());
}
