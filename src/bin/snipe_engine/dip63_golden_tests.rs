// =====================================================================================================================
// dip63 GOLDEN FIXTURE (12-05; written BEFORE any dip63 code change, on the dip62s engine 48ec9f3f): the exact instruction
// lists and signed bytes the engine sends today, so dip63 (send profiles, the lean shape, PF1) can prove that with no new key
// every transaction is byte-identical to dip62s. testdata/dip63/golden_presend.json and golden_reactive.json hold them; these
// tests rebuild every case and compare field by field. They must keep passing UNCHANGED through every later dip63 part.
//
//   (a) PRE-SEND TRIES: `mirror` = the ps-send thread's try composition (pslive.rs sender(), the fee recipe -> the B2 fee tier ->
//       the re-arm CU price -> the DEVX CU price -> ps43_guard::try_ixs_k46 around att_ixs_fee (presend_live::attempt_ixs) +
//       ps52_predl7::add_holder + speed16::add_ll -> compile_v0 + sign; WF1: ps62_wf1::build_try), built from the SAME functions
//       the sender calls. Cases: T2 on a listed / an unlisted leader client (the fee tier), the other guard encoding, no loaded-data
//       limit, re-arm (with and without "rearm_cu_price"), PD7 v1 with the Lighthouse holder check (amount / closed tries), pd7v6,
//       pd7v4, SPLIT, DEVX (with "devx_cu_price"), HM1, MH1 / BT with their own fee settings and with the run's, WF1 v1 and legacy.
//       `dip63_golden_sender_thread` then runs THE SENDER THREAD ITSELF (dry) on a T2, a re-arm and a PD7 window and checks that
//       each first try's signature / size / fee fields are the fixture's "thread_*" cases (so the mirror is the sender's).
//   (b) REACTIVE BUYS: the buy template (fastfire make_template / Template::patch_dl, as prepare_on_x builds it), the full compile
//       it must equal (Fast::reference / lat::build_tx), the fan's tips (lat::tips_for), LR1's CU price override (cu_scope), and the
//       durable-nonce fan-out (tip_groups + nonce_variant_ixs_ll + make_nonce_template_ll / patch_nonce) on real send::Paths.
//
// Regenerate (ONLY on the dip62s commit, never to make a later part pass): DIP63_GOLDEN_WRITE=1 cargo test ... dip63_golden
// =====================================================================================================================
use super::*;
use std::sync::atomic::AtomicU64;

const GOLD_WRITE: &str = "DIP63_GOLDEN_WRITE";
/// the fixed inputs
const KEY: [u8; 32] = [0x63; 32];
const BH: [u8; 32] = [0x5A; 32];
const SLOT: u64 = 63_000_000_000;
const LL: u32 = 16_777_216;
const G_LIVE: GuardEnc = GuardEnc { disc: 15, op: 5, acct: false };
const G_ALT: GuardEnc = GuardEnc { disc: 15, op: 4, acct: true };
const TIER_CLIENTS: &str = "AgaveBam,HarmonicAgave,HarmonicFiredancer,Firedancer,Agave,FireBAM";

fn gold_file(name: &str) -> std::path::PathBuf { std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("testdata/dip63").join(name) }
fn hex(b: &[u8]) -> String { b.iter().map(|x| format!("{x:02x}")).collect() }
fn user_of() -> (SigningKey, Pk) { let k = SigningKey::from_bytes(&KEY); let u = k.verifying_key().to_bytes(); (k, u) }
fn launch() -> Launch { snipe_build::launch_from_target(pk("7oeUduY1zhUwQ3YdSP9CGDYF8nYzfRdhgqtc6wAbpump"), pk("3tNPvytXB9yTZLgh5RGdjrXVxHp89vGeCiwx9juqgp7q")) }
fn tip_acct(kind: config::SendKind, i: usize) -> Pk { pk(send::known_tip_accounts(kind)[i]) }

pub(super) fn ixs_json(ixs: &[build::Ix]) -> serde_json::Value {
    ixs.iter().map(|ix| serde_json::json!({"p": b58(&ix.program), "a": ix.accounts.iter().map(|m| serde_json::json!([b58(&m.key), m.signer, m.writable])).collect::<Vec<_>>(), "d": hex(&ix.data)})).collect()
}
fn roles_json(r: &pl::Roles) -> serde_json::Value { serde_json::json!([r.guard, r.ata, r.buy, r.tip]) }
/// a signed v0 / legacy tx's signature (the first one) or a v1 tx's (the last 64 bytes)
fn sig_of(raw: &[u8], v1: bool) -> String { bs58::encode(if v1 { &raw[raw.len() - 64..] } else { &raw[1..65] }).into_string() }

/// compare the cases with the stored file (or write it with DIP63_GOLDEN_WRITE=1): every case, every field
pub(super) fn check_gold(file: &str, cases: Vec<serde_json::Value>) {
    let p = gold_file(file);
    if std::env::var(GOLD_WRITE).as_deref() == Ok("1") {
        std::fs::create_dir_all(p.parent().unwrap()).unwrap();
        let j = serde_json::json!({"golden": file, "engine": "dip62s 48ec9f3f", "note": "dip63 golden fixture: the exact dip62s send bytes; never regenerate on a later commit", "cases": cases});
        std::fs::write(&p, serde_json::to_string_pretty(&j).unwrap() + "\n").unwrap();
        eprintln!("dip63 golden: WROTE {} ({} cases)", p.display(), cases.len());
        return;
    }
    let want: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(&p).unwrap_or_else(|e| panic!("{}: {e}", p.display()))).unwrap();
    let wc = want["cases"].as_array().unwrap();
    let names = |v: &[serde_json::Value]| v.iter().map(|c| c["name"].as_str().unwrap_or("?").to_string()).collect::<Vec<_>>();
    assert_eq!(names(&cases), names(wc), "{file}: the case list");
    for (g, w) in cases.iter().zip(wc) {
        let n = w["name"].as_str().unwrap_or("?");
        for (k, wv) in w.as_object().unwrap() {
            let gv = &g[k];
            if k == "ixs" && gv != wv {
                let (ga, wa) = (gv.as_array().unwrap(), wv.as_array().unwrap());
                for i in 0..ga.len().max(wa.len()) { assert_eq!(ga.get(i), wa.get(i), "{file} case {n}: instruction {i} differs"); }
            }
            assert_eq!(gv, wv, "{file} case {n}: field \"{k}\" differs from the dip62s golden");
        }
        assert_eq!(g.as_object().unwrap().len(), w.as_object().unwrap().len(), "{file} case {n}: the field set");
    }
}

/// the run's pre-send Cfg (r123's fee recipe: CU limit 110,000, CU price 1,000, the fee tier 1:50000 on the six listed clients)
pub(super) fn gold_cfg() -> Cfg {
    let a: Vec<String> = ["snipe_engine", "--dip", "--live", "--presend-shadow", "--presend-live", "--presend-live-routes", "default=helius-ps", "--presend-live-max-fills", "20",
        "--presend-live-fee-budget-sol", "0.03", "--presend-live-size-sol", "0.65", "--presend-live-cu-limit", "110000", "--presend-live-fee-tier", &format!("1:50000:{TIER_CLIENTS}")]
        .iter().map(|s| s.to_string()).collect();
    let c = Cfg::from_argv(&a, &arbx::presend::Params::default(), true, 1_000_000_000).unwrap().unwrap();
    assert_eq!((c.cu_limit, c.cu_price, c.deadline_slots, c.tip), (110_000, 1_000, 1, None), "the run's recipe the fixture was taken with");
    c
}

/// a window as the sender holds it: the token at 40 SOL / 800M tokens, 0.65 SOL
pub(super) fn gold_win(id: u64, rearm: bool, pd7: Option<ps52_predl7::Pd7W>, n: u32) -> SWin {
    let l = launch();
    SWin { id, mint: l.mint, launch: l, st_ns: 0, stop_ns: u64::MAX, en_slot: SLOT + 10, vsol: 40_000_000_000, vtok: 800_000_000_000_000, fr: 0.0125, pos: (SLOT, 3, 0),
        pace: pl::Pace::new(0, 12, 400_000_000), n, done: false, spend: 650_000_000, rearm, ob6: 0.0, grd: Grd::default(), fpg: None, fab: None, blk: None, bd: None, g43: Default::default(),
        p46: None, rfl: Default::default(), rg: Default::default(), pd7, mh1: None, bt: None, wf1: None }
}
/// a PD7-family window's sender view: `var` (0 v1, 1 pd7v6, 2 pd7v4, 3 split, 4 devx, 5 hm1), the holder's real token account checked
pub(super) fn gold_pd7(var: u8) -> ps52_predl7::Pd7W {
    ps52_predl7::Pd7W { ref_vsol: 60e9, bal: 300e12, cap: Arc::new(AtomicBool::new(false)), hold: Some((pk("9pQQc1xyqwPzYdHztDHEYkgNucYWSQsZTrzNRzdCrRdN"), 150_000_000_001)),
        grp: Arc::new(AtomicBool::new(false)), rv: Default::default(), var, m: None, h: (var == arbx::hm1::KIND).then_some(pshm1::HW { lim: 41e9, wh: None }) }
}

/// the arm whose own fee settings a try takes (None: the run's recipe, the fee tier, the re-arm / DEVX prices)
pub(super) enum Own<'a> { Run, Mh1(&'a ps55_mh1::Mh1Sh), Bt(&'a ps57_bt::BtSh), Wf1(&'a ps62_wf1::Wf1W, usize) }

/// THE SENDER'S TRY COMPOSITION (pslive.rs sender(), dip62s): the fee recipe, the B2 tier, the re-arm / DEVX CU prices, the guard
/// (try_ixs_k46: the Lighthouse deadline with --presend-live-guard off), att_ixs_fee + add_holder + add_ll, compile + sign. -> the case
#[allow(clippy::too_many_arguments)]
pub(super) fn mirror(name: &str, cfg: &Cfg, guard: GuardEnc, w: &SWin, own: Own, client: &str, path_tip: Option<(Pk, u64)>, slot: u64, min_out: u64, ll: Option<u32>,
                     tctr: &mut ps43_b::TierCtr, rearm_cu: &AtomicU64) -> serde_json::Value {
    let (key, user) = user_of();
    let run = matches!(own, Own::Run);
    let (cu_limit, cu_price, tip, fa) = match &own {
        Own::Mh1(m) => { let (l, p, t) = m.fee(cfg.cu_limit, cfg.cu_price, cfg.tip, path_tip); (l, p, t, None) }
        Own::Bt(b) => { let (l, p, t) = b.fee(cfg.cu_limit, cfg.cu_price, cfg.tip, path_tip); (l, p, t, None) }
        Own::Wf1(x, _) => { let (l, p, t) = x.sh.fee(cfg.cu_limit, cfg.cu_price, cfg.tip, path_tip); (l, p, t, None) }
        Own::Run => psfeeab::att_fee(cfg, w.fab, client, path_tip),
    };
    let (cu_price, fa, tier) = if !run { (cu_price, fa, None) } else { ps43_b::tier_apply(&cfg.b43, tctr, w.id, slot, client, cu_price, fa) };
    let (cu_price, fa, _o61) = ps61::rearm_fee(rearm_cu, w.rearm, cu_price, fa);
    let (cu_price, _fa, _o62) = ps62m::devx_fee(w.pd7.as_ref().is_some_and(|x| x.var == arbx::predl7m::DEVX), tier.is_some_and(|t| t.on), cu_price, fa);
    let deadline = match &own { Own::Mh1(_) => slot, Own::Bt(b) => slot + b.t61.dl(), Own::Wf1(x, _) => slot + x.dl, Own::Run => (slot + cfg.deadline_slots).min(w.en_slot) };
    let gt = ps43_guard::try_ixs_k46(cfg.g43.as_ref().filter(|_| run), w.id, w.rearm, false, &w.g43, 0, user, deadline, BH, None, |d| guard_ix_enc(guard, d), |gix| {
        let (mut ixs, mut roles) = att_ixs_fee(user, w, min_out, cu_limit, cu_price, gix, tip);
        ps52_predl7::add_holder(w.pd7.as_ref(), w.n, &mut ixs, &mut roles);
        speed16::add_ll(&mut ixs, ll);
        (ixs, roles)
    });
    let (raw, roles, v1, ixs) = if let Own::Wf1(x, slice) = &own {
        let (raw, roles, _) = ps62_wf1::build_try(x, user, &key, &w.launch, *slice, w.spend, min_out, cu_limit, cu_price, tip, BH, x.loaded).unwrap();
        (raw, roles, !x.legacy, serde_json::Value::Null)
    } else {
        let raw = build::sign(&build::compile_v0(user, &gt.ixs, BH, &[], &[]).unwrap(), &key);
        (raw, gt.roles, false, ixs_json(&gt.ixs))
    };
    assert!(v1 || raw.len() <= 1232, "{name}: {} bytes", raw.len());
    serde_json::json!({"name": name, "cu_limit": cu_limit, "cu_price": cu_price, "tip": tip.map(|t| serde_json::json!([b58(&t.0), t.1])), "slot": slot, "deadline": deadline,
        "min_out": min_out, "roles": roles_json(&roles), "ixs": ixs, "bytes": raw.len(), "raw": hex(&raw), "sig": sig_of(&raw, v1)})
}

/// a T2 / re-arm window's min tokens out as the sender computes it (att_limit at att_drop)
fn t2_min_out(cfg: &Cfg, w: &SWin) -> u64 { att_limit(w, att_drop(w, cfg)).unwrap().0 }
fn pd7_min_out(w: &SWin) -> u64 { ps52_predl7::att_limit(w.pd7.as_ref().unwrap(), w.vsol, w.vtok, w.spend, w.fr).unwrap().0 }

/// the pre-send cases (the "thread_*" ones are what the sender thread itself must sign in dip63_golden_sender_thread)
pub(super) fn presend_cases() -> Vec<serde_json::Value> {
    let cfg = gold_cfg();
    let (fb, sl, he) = (tip_acct(config::SendKind::FlashBlock, 1), tip_acct(config::SendKind::SpeedLanding, 2), tip_acct(config::SendKind::Helius, 3));
    let zero = AtomicU64::new(0);
    let mut v = Vec::new();
    let mut tc = ps43_b::TierCtr::default();
    // T2: an unlisted leader client (the run's 1,000), a listed one (the tier's 50,000), the other guard encoding, no loaded-data limit
    let w = gold_win(11, false, None, 1);
    let mo = t2_min_out(&cfg, &w);
    v.push(mirror("t2_unlisted_client", &cfg, G_LIVE, &w, Own::Run, "JitoLabs", Some((fb, 100_000)), SLOT, mo, Some(LL), &mut tc, &zero));
    v.push(mirror("t2_tier_client", &cfg, G_LIVE, &gold_win(12, false, None, 1), Own::Run, "AgaveBam", Some((sl, 1_000_000)), SLOT, mo, Some(LL), &mut tc, &zero));
    v.push(mirror("t2_tier_second_try", &cfg, G_LIVE, &gold_win(12, false, None, 2), Own::Run, "HarmonicFiredancer", Some((fb, 100_000)), SLOT, mo, Some(LL), &mut tc, &zero));
    v.push(mirror("t2_guard_alt_enc", &cfg, G_ALT, &gold_win(13, false, None, 1), Own::Run, "JitoLabs", Some((he, 200_000)), SLOT, mo, Some(LL), &mut tc, &zero));
    v.push(mirror("t2_no_loaded_limit", &cfg, G_LIVE, &gold_win(14, false, None, 1), Own::Run, "AgaveBam", Some((fb, 100_000)), SLOT + 1, mo, None, &mut tc, &zero));
    v.push(mirror("t2_tipless_lane", &cfg, G_LIVE, &gold_win(15, false, None, 1), Own::Run, "JitoLabs", None, SLOT, mo, Some(LL), &mut tc, &zero));
    // RE-ARM: the run's price / the tier, then with "rearm_cu_price" 20,000 (the cell holds price + 1)
    let wr = gold_win(21, true, None, 1);
    let mr = t2_min_out(&cfg, &wr);
    v.push(mirror("rearm_tier_client", &cfg, G_LIVE, &wr, Own::Run, "AgaveBam", Some((fb, 100_000)), SLOT, mr, Some(LL), &mut tc, &zero));
    v.push(mirror("rearm_cu_price_key", &cfg, G_LIVE, &gold_win(22, true, None, 1), Own::Run, "JitoLabs", Some((fb, 100_000)), SLOT, mr, Some(LL), &mut tc, &AtomicU64::new(20_001)));
    // THE PD7 FAMILY with the Lighthouse holder check: odd try = amount ceiling, even = account closed
    for (name, var, n) in [("pd7_v1_amount", 0u8, 1u32), ("pd7_v1_closed", 0, 2), ("pd7v6_amount", 1, 3), ("pd7v4_closed", 2, 4)] {
        let w = gold_win(30 + n as u64, false, Some(gold_pd7(var)), n);
        let mo = pd7_min_out(&w);
        v.push(mirror(name, &cfg, G_LIVE, &w, Own::Run, "AgaveBam", Some((fb, 100_000)), SLOT, mo, Some(LL), &mut tc, &zero));
    }
    // SPLIT / HM1 (their own limits: a fixed min_out here; the bytes' shape is PD7's)
    v.push(mirror("split_amount", &cfg, G_LIVE, &gold_win(41, false, Some(gold_pd7(arbx::predl7m::SPLIT)), 1), Own::Run, "JitoLabs", Some((fb, 100_000)), SLOT, 12_345_678_901, Some(LL), &mut tc, &zero));
    v.push(mirror("hm1_closed", &cfg, G_LIVE, &gold_win(42, false, Some(gold_pd7(arbx::hm1::KIND)), 2), Own::Run, "AgaveBam", Some((sl, 1_000_000)), SLOT, 12_345_678_902, Some(LL), &mut tc, &zero));
    // DEVX: the tier on a listed client, and "devx_cu_price" 60,000 on top (the cell holds price + 1; ACCT_TESTS guards the static)
    {
        let _acct = ACCT_TESTS.lock().unwrap_or_else(|e| e.into_inner());
        ps62m::DEVX_CU.store(0, Ordering::Relaxed);
        v.push(mirror("devx_tier", &cfg, G_LIVE, &gold_win(51, false, Some(gold_pd7(arbx::predl7m::DEVX)), 1), Own::Run, "AgaveBam", Some((fb, 100_000)), SLOT, 12_345_678_903, Some(LL), &mut tc, &zero));
        ps62m::DEVX_CU.store(60_001, Ordering::Relaxed);
        v.push(mirror("devx_cu_price_key", &cfg, G_LIVE, &gold_win(52, false, Some(gold_pd7(arbx::predl7m::DEVX)), 1), Own::Run, "AgaveBam", Some((fb, 100_000)), SLOT, 12_345_678_903, Some(LL), &mut tc, &zero));
        v.push(mirror("devx_unlisted_client", &cfg, G_LIVE, &gold_win(53, false, Some(gold_pd7(arbx::predl7m::DEVX)), 1), Own::Run, "JitoLabs", Some((fb, 100_000)), SLOT, 12_345_678_903, Some(LL), &mut tc, &zero));
        ps62m::DEVX_CU.store(0, Ordering::Relaxed);
    }
    // MH1 / BT: their own CU limit / price / tip (never the tier, never snipe-guard; MH1's deadline = its armed slot), then the run's
    let mut mc = cfg.mh1x.clone(); mc.cu_limit = Some(90_000); mc.cu_price = Some(150_000); mc.tip = Some(1_000_000);
    let m_own = ps55_mh1::Mh1Sh::new(&mc);
    let m_run = ps55_mh1::Mh1Sh::new(&cfg.mh1x);
    v.push(mirror("mh1_own_fee", &cfg, G_LIVE, &gold_win(61, false, None, 1), Own::Mh1(&m_own), "AgaveBam", Some((sl, 1_000_000)), SLOT, 9_876_543_210, Some(LL), &mut tc, &zero));
    v.push(mirror("mh1_run_fee", &cfg, G_LIVE, &gold_win(62, false, None, 1), Own::Mh1(&m_run), "AgaveBam", Some((fb, 100_000)), SLOT, 9_876_543_210, Some(LL), &mut tc, &zero));
    let mut bc = cfg.bt.clone(); bc.cu_limit = Some(100_000); bc.cu_price = Some(7_000); bc.tip = Some(300_000);
    let b_own = ps57_bt::BtSh::new(&bc);
    let b_run = ps57_bt::BtSh::new(&cfg.bt);
    v.push(mirror("bt_own_fee", &cfg, G_LIVE, &gold_win(71, false, None, 1), Own::Bt(&b_own), "AgaveBam", Some((fb, 100_000)), SLOT, 8_765_432_109, Some(LL), &mut tc, &zero));
    v.push(mirror("bt_run_fee", &cfg, G_LIVE, &gold_win(72, false, None, 1), Own::Bt(&b_run), "JitoLabs", Some((fb, 100_000)), SLOT, 8_765_432_109, Some(LL), &mut tc, &zero));
    // WF1: its own build (the guard first; v1 with the header's fee fields, and the legacy v0 fallback)
    let mut wc = cfg.wf1x.clone(); wc.cu_limit = Some(95_000); wc.cu_price = Some(2_000);
    let wsh = Arc::new(ps62_wf1::Wf1Sh::new(&wc));
    let l = launch();
    let atas: Vec<Pk> = (1..=80u8).map(|i| arbx::pda::ata(&[i; 32], &l.mint, &arbx::pda::TOKEN_2022)).collect();
    let x1 = ps62_wf1::Wf1W { slot: SLOT, rf: (40_000_000_000, 800_000_000_000_000), fr: 0.0125, size: 650_000_000, b: 41_000_000_000, t: 12_345_678, dl: 1, cap: 1.135, n0: 0,
        atas: Arc::new(atas), slices: Arc::new(vec![(0..39u8).collect(), (39..78u8).collect()]), legacy: false, guard: [0x47; 32], loaded: Some(LL), active: false, sh: wsh.clone() };
    v.push(mirror("wf1_v1", &cfg, G_LIVE, &gold_win(81, false, None, 1), Own::Wf1(&x1, 1), "AgaveBam", Some((fb, 100_000)), SLOT, 7_654_321_098, Some(LL), &mut tc, &zero));
    let xl = ps62_wf1::Wf1W { legacy: true, slices: Arc::new(vec![(0..9u8).collect()]), ..x1.clone() };
    v.push(mirror("wf1_legacy", &cfg, G_LIVE, &gold_win(82, false, None, 1), Own::Wf1(&xl, 0), "AgaveBam", Some((fb, 100_000)), SLOT, 7_654_321_098, Some(LL), &mut tc, &zero));
    // what the sender thread signs below (no leader book in a test: client "", no loaded-data limit, a fresh helius lane's tips in turn)
    let h = |i: usize| Some((tip_acct(config::SendKind::Helius, i), 100_000));
    let mut t0 = ps43_b::TierCtr::default();
    let (a, b, c) = (gold_win(901, false, None, 1), gold_win(902, true, None, 1), gold_win(903, false, Some(gold_pd7(0)), 1));
    v.push(mirror("thread_t2", &cfg, G_LIVE, &a, Own::Run, "", h(0), SLOT, t2_min_out(&cfg, &a), None, &mut t0, &zero));
    v.push(mirror("thread_rearm", &cfg, G_LIVE, &b, Own::Run, "", h(1), SLOT, t2_min_out(&cfg, &b), None, &mut t0, &zero));
    v.push(mirror("thread_pd7_amount", &cfg, G_LIVE, &c, Own::Run, "", h(2), SLOT, pd7_min_out(&c), None, &mut t0, &zero));
    v
}

/// (a) every pre-send case = the dip62s fixture
#[test]
fn dip63_golden_presend() {
    let v = presend_cases();
    // sanity on what the fixture holds (the layout today): CU limit, CU price, guard, ATA create, WSOL ATA, buy, tip, loaded-data limit
    let t2 = &v[0];
    assert_eq!((t2["roles"].clone(), t2["ixs"].as_array().unwrap().len()), (serde_json::json!([2, 3, 5, 6]), 8), "{t2}");
    assert_eq!((v[0]["cu_price"].as_u64(), v[1]["cu_price"].as_u64(), v[2]["cu_price"].as_u64()), (Some(1_000), Some(50_000), Some(50_000)), "the fee tier on listed clients only");
    let pd7 = v.iter().find(|c| c["name"] == "pd7_v1_amount").unwrap();
    assert_eq!(pd7["roles"], serde_json::json!([2, 4, 6, 7]), "the holder check right after the guard");
    let rc = v.iter().find(|c| c["name"] == "rearm_cu_price_key").unwrap();
    assert_eq!(rc["cu_price"].as_u64(), Some(20_000));
    let dx = v.iter().find(|c| c["name"] == "devx_cu_price_key").unwrap();
    assert_eq!(dx["cu_price"].as_u64(), Some(60_000));
    check_gold("golden_presend.json", v);
}

/// (a) THE SENDER THREAD ITSELF (dry), one window at a time (each gets exactly one try: its window stops 60 ms after its start):
/// T2, re-arm, PD7 v1 with the holder check. Each try's signature, size and fee fields are the fixture's "thread_*" case
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn dip63_golden_sender_thread() {
    let _g = crate::audit_tests::BH_GLOBALS.lock().unwrap_or_else(|e| e.into_inner());
    let want: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(gold_file("golden_presend.json")).unwrap()).unwrap();
    let case = |n: &str| want["cases"].as_array().unwrap().iter().find(|c| c["name"] == n).cloned().unwrap_or_else(|| panic!("no case {n}"));
    let mut cfg = gold_cfg();
    cfg.dry = true;
    let (key, user) = user_of();
    let pc: arbx::config::SendPath = toml::from_str("name = \"helius-ps\"\nkind = \"helius\"\nurl = \"http://127.0.0.1:1/fast?swqos_only=true\"\ntip_lamports = 100000\n").unwrap();
    let (paths, _) = send::Paths::new(&[pc], send::PathsOpts::default(), arbx::rec::Rec::off(), false).await.unwrap();
    let mut routes: FxHashMap<String, Vec<RouteP>> = FxHashMap::default();
    routes.insert("default".into(), vec![RouteP { path: paths.list[0].clone(), fast: None, bucket: send::TokenBucket::new(40.0, 10) }]);
    let (p, _atx, orx) = PsLive::for_test(cfg.clone(), user);
    let sc = SCfg { cfg, user, key, guard: G_LIVE, routes, handle: tokio::runtime::Handle::current(), fpg: None };
    *BLOCKHASH_CACHE.lock().unwrap() = Some((BH, Instant::now(), 1_000));
    let (sh, out) = (p.sh.clone(), p.out.clone());
    sh.slot.store(SLOT, Ordering::Relaxed);
    let (atx, _arx) = crossbeam_channel::unbounded::<Att>();
    sh.exited.store(false, Ordering::SeqCst);
    let th = { let sh = sh.clone(); std::thread::spawn(move || sender(sh, sc, out, atx)) };
    let mut recs: Vec<serde_json::Value> = Vec::new();
    for (name, mut w) in [("thread_t2", gold_win(901, false, None, 0)), ("thread_rearm", gold_win(902, true, None, 0)), ("thread_pd7_amount", gold_win(903, false, Some(gold_pd7(0)), 0))] {
        let now = arbx::fast::mono_ns();
        w.st_ns = now; w.stop_ns = now + 60_000_000; w.pace = pl::Pace::new(now, 1, 400_000_000);
        let id = w.id;
        sh.wins.lock().unwrap().push(w);
        let t = Instant::now();
        let r = loop {
            while let Ok(o) = orx.try_recv() { if let Some(r) = o.rec() { recs.push(r); } }
            if let Some(r) = recs.iter().find(|r| r["ev"] == "presend_attempt" && r["w"] == id) { break r.clone(); }
            assert!(t.elapsed() < Duration::from_secs(8), "{name}: no try; skips {:?}", sh.skips.lock().unwrap());
            std::thread::sleep(Duration::from_millis(2));
        };
        std::thread::sleep(Duration::from_millis(80));
        sh.wins.lock().unwrap().retain(|x| x.id != id);
        let c = case(name);
        assert_eq!((r["sig"].as_str(), r["bytes"].as_u64()), (c["sig"].as_str(), c["bytes"].as_u64()), "{name}: the sender's try is not the fixture's: {r}");
        assert_eq!((r["cu"].clone(), r["cu_price"].clone(), r["tip"].clone(), r["min_out"].clone(), r["deadline"].clone(), r["slot"].clone()),
            (c["cu_limit"].clone(), c["cu_price"].clone(), c["tip"][1].clone(), c["min_out"].clone(), c["deadline"].clone(), c["slot"].clone()), "{name}: {r}");
    }
    while let Ok(o) = orx.try_recv() { if let Some(r) = o.rec() { recs.push(r); } }
    assert_eq!(recs.iter().filter(|r| r["ev"] == "presend_attempt").count(), 3, "exactly one try per window");
    sh.stop.store(true, Ordering::SeqCst);
    th.join().unwrap();
    *BLOCKHASH_CACHE.lock().unwrap() = None;
}

// ---------------------------------------------------------------------------------------------------------------- (b) reactive

/// the multi-tip buy template exactly as fastfire::Fast::make_template builds it (the probe launch, the probe deadline, the probe
/// keys mapped to the template's variable slots, the tips first, the CU limit raised past 2 tips), with the loaded-data limit given
fn template_of(user: Pk, tips: &[(Pk, u64)], spend: u64, g: Option<GuardEnc>, ll: Option<u32>) -> arbx::fast::Template {
    let probe = Launch { mint: arbx::fast::probe_var(0), bonding_curve: arbx::fast::probe_var(1), assoc_bonding_curve: arbx::fast::probe_var(2), creator: arbx::fast::probe_var(9),
        dev_buy_lamports: 0, is_create_v2: true, is_mayhem: false, is_cashback: false, creator_fee_bps: 0, is_holder_reward: false, buyback_fee_recipient: arbx::fast::probe_var(5) };
    let (ixs, _) = build_buy_spend_ll(user, &probe, None, spend, arbx::fast::PROBE_MIN_OUT, ll);
    let mut ixs = match g { Some(g) => insert_guard(ixs, g, arbx::fast::PROBE_DEADLINE), None => ixs };
    let (p0, p1) = (probe.mint, probe.bonding_curve);
    let map = [(pda::ata(&p1, &p0, &pda::TOKEN_2022), arbx::fast::probe_var(2)), (pda::ata(&p1, &snipe_build::WSOL, &pda::TOKEN_PROGRAM), arbx::fast::probe_var(3)),
        (pda::ata(&user, &p0, &pda::TOKEN_2022), arbx::fast::probe_var(4))];
    for ix in ixs.iter_mut() { for a in ix.accounts.iter_mut() { if let Some((_, to)) = map.iter().find(|(from, _)| *from == a.key) { a.key = *to; } } }
    let mut v: Vec<build::Ix> = tips.iter().enumerate().map(|(i, (_, l))| build::transfer_ix(user, arbx::fast::probe_tip(i), *l)).collect();
    v.extend(ixs);
    if tips.len() > 2 { lat::bump_cu_limit(&mut v, 300 * (tips.len() as u32 - 2)); }
    let msg = build::compile_v0(user, &v, arbx::fast::PROBE_BH, &[], &[]).unwrap();
    assert!(1 + 64 + msg.bytes.len() <= 1232);
    arbx::fast::Template::from_probe_msg_dl(msg.bytes, tips.len(), g.is_some()).unwrap()
}
/// the full compile the template must equal (Fast::reference): the tips first, the buy (+ the guard before the pump buy)
fn reference_ixs(user: Pk, l: &Launch, tips: &[(Pk, u64)], spend: u64, min_out: u64, g: Option<(GuardEnc, u64)>, ll: Option<u32>) -> Vec<build::Ix> {
    let (ixs, _) = build_buy_spend_ll(user, l, None, spend, min_out, ll);
    let ixs = match g { Some((g, dl)) => insert_guard(ixs, g, dl), None => ixs };
    let mut v: Vec<build::Ix> = tips.iter().map(|(t, l)| build::transfer_ix(user, *t, *l)).collect();
    v.extend(ixs);
    if tips.len() > 2 { lat::bump_cu_limit(&mut v, 300 * (tips.len() as u32 - 2)); }
    v
}

async fn reactive_paths() -> Arc<send::Paths> {
    let toml_of = |s: &str| -> arbx::config::SendPath { toml::from_str(s).unwrap() };
    let pcs = vec![
        toml_of("name = \"nozomi\"\nkind = \"nozomi\"\nurl = \"http://127.0.0.1:1/?c=golden\"\ntip_lamports = 1000000\n"),
        toml_of("name = \"helius-swqos\"\nkind = \"helius\"\nurl = \"http://127.0.0.1:1/fast?swqos_only=true\"\ntip_lamports = 200000\n"),
        toml_of("name = \"0slot\"\nkind = \"0slot\"\nurl = \"http://127.0.0.1:1/?api-key=golden\"\ntip_lamports = 1000000\n"),
        toml_of("name = \"staked-rpc\"\nkind = \"rpc\"\nurl = \"http://127.0.0.1:1/\"\n"),
    ];
    send::Paths::new(&pcs, send::PathsOpts::default(), arbx::rec::Rec::off(), false).await.unwrap().0
}

pub(super) async fn reactive_cases() -> Vec<serde_json::Value> {
    let (key, user) = user_of();
    let l = launch();
    let (spend, min_out, dl) = (200_000_000u64, 6_543_210_987u64, SLOT + 1);
    let paths = reactive_paths().await;
    let fan: Vec<Arc<send::Path>> = paths.list.clone();
    let vars = fastfire::var_keys_of(user, false, &l);
    let mut v = Vec::new();
    let names = |f: &[Arc<send::Path>]| f.iter().map(|p| p.name.clone()).collect::<Vec<_>>();
    let tips_json = |t: &[(Pk, u64)]| t.iter().map(|(a, n)| serde_json::json!([b58(a), n])).collect::<Vec<_>>();
    // prepare_on_x: the fan's tips, the template patched (the hot path) == the full compile; with the slot guard and the loaded-data limit
    for (name, cu) in [("buy_template_fan", None), ("buy_template_lr1_cu_price", Some(80_000u64))] {
        let _c = cu_scope(cu);
        let tips = lat::tips_for(&fan);
        let t = template_of(user, &tips, spend, Some(G_LIVE), Some(LL));
        let mut msg = Vec::new();
        let tk: Vec<Pk> = tips.iter().map(|x| x.0).collect();
        t.patch_dl(&mut msg, &vars, &tk, &BH, min_out, Some(dl)).unwrap();
        let ixs = reference_ixs(user, &l, &tips, spend, min_out, Some((G_LIVE, dl)), Some(LL));
        let reference = build::compile_v0(user, &ixs, BH, &[], &[]).unwrap();
        assert_eq!(msg, reference.bytes, "{name}: the template's bytes are the full compile's");
        let raw = build::sign(&reference, &key);
        v.push(serde_json::json!({"name": name, "fan": names(&fan), "tips": tips_json(&tips), "deadline": dl, "min_out": min_out, "spend": spend,
            "ixs": ixs_json(&ixs), "bytes": raw.len(), "raw": hex(&raw), "sig": sig_of(&raw, false)}));
    }
    // the full-compile fallback (lat::build_tx: the tips taken again from the fan, a tx over 1,232 bytes drops lanes from the end)
    {
        let mut f = fan.clone();
        let (ixs, _) = build_buy_spend_ll(user, &l, None, spend, min_out, Some(LL));
        let ixs = insert_guard(ixs, G_LIVE, dl);
        let (raw, tips) = lat::build_tx(&key, user, &ixs, &mut f, BH).unwrap();
        v.push(serde_json::json!({"name": "buy_build_tx_fan", "fan": names(&f), "tips": tips_json(&tips), "deadline": dl, "min_out": min_out, "spend": spend,
            "ixs": ixs_json(&ixs), "bytes": raw.len(), "raw": hex(&raw), "sig": sig_of(&raw, false)}));
    }
    // the durable-nonce fan-out (--nonce-fanout): one variant per tip family, each = advance nonce + one tip + the buy; template == compile
    {
        let nonce: (Pk, [u8; 32]) = ([0x4F; 32], [0x4E; 32]);
        let info: Vec<(Option<(Pk, u64)>, &[Pk])> = fan.iter().map(|p| (p.tip(0), p.tip_accounts())).collect();
        let groups = fastfire::tip_groups(&info);
        for (gi, (tip, idx)) in groups.iter().enumerate() {
            let ixs = fastfire::nonce_variant_ixs_ll(user, &l, nonce.0, *tip, spend, min_out, Some((G_LIVE, dl)), Some(LL));
            let m = build::compile_v0(user, &ixs, nonce.1, &[], &[]).unwrap();
            let t = fastfire::make_nonce_template_ll(user, tip.map(|t| t.1), spend, Some(G_LIVE), Some(LL)).unwrap();
            let mut msg = Vec::new();
            let tk: Vec<Pk> = tip.iter().map(|t| t.0).collect();
            t.patch_nonce(&mut msg, &vars, &tk, &nonce.0, &nonce.1, min_out, Some(dl)).unwrap();
            assert_eq!(msg, m.bytes, "nonce variant {gi}: the template's bytes are the compile's");
            let raw = build::sign(&m, &key);
            v.push(serde_json::json!({"name": format!("nonce_variant_{gi}"), "fan": idx.iter().map(|&i| fan[i].name.clone()).collect::<Vec<_>>(), "tips": tips_json(&tip.iter().copied().collect::<Vec<_>>()),
                "deadline": dl, "min_out": min_out, "spend": spend, "ixs": ixs_json(&ixs), "bytes": raw.len(), "raw": hex(&raw), "sig": sig_of(&raw, false)}));
        }
    }
    v
}

/// (b) the reactive buy (template, full compile, LR1's CU price, the nonce fan-out) = the dip62s fixture
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn dip63_golden_reactive() {
    let v = reactive_cases().await;
    assert_eq!(v[0]["tips"].as_array().unwrap().len(), 3, "nozomi, helius-swqos, 0slot tipped; staked-rpc tipless");
    assert!(v.iter().filter(|c| c["name"].as_str().unwrap().starts_with("nonce_variant_")).count() == 4, "three tip families and the tipless one");
    check_gold("golden_reactive.json", v);
}
