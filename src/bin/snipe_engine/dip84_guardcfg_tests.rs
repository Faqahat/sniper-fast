// dip84 tests: --guard-program / --guard-expect (ps84_guardcfg) and the GOLDEN (both absent = dip83, byte for byte)
use super::*;
use super::ps84_guardcfg as gc;

#[path = "dip84_golden_body.rs"]
mod body;

/// dip88: the dip87 digest of body::golden84(), printed by test dip84_gold_print in a throwaway dip87 worktree at 911e29be
/// (/home/it/sniper-dip88-gold, /home/it/sniper-data/dip88-build/gold_87.log). (dip84 held dip83's here.)
pub(super) const DIP83_GOLDEN: &str = include_str!("../../../testdata/guard84/dip87_golden.sha256");

const CY: &str = "CYBERjpcrxMLkZyuvP3D3aEKpvuTKHiwwU8cvT5TudiZ";
const NEWG: &str = "75hbt6uvDqjPZ9WgFtMhBnTeyHw7cinoHiz4FD2vEz2d";
const V04_LEN: usize = 17_616;
const V04_SHA: &str = "58767be5acd845bb33f24486add9a7c8529d333ea8f095d00d96d0d7c6f34b52";

fn td(name: &str) -> Vec<u8> { std::fs::read(format!("{}/testdata/guard84/{name}", env!("CARGO_MANIFEST_DIR"))).unwrap() }
fn parse(v: &[&str]) -> Result<Option<gc::St>> {
    let has = |x: &str| v.contains(&x);
    let arg = |x: &str| v.iter().position(|y| *y == x).and_then(|i| v.get(i + 1)).map(|s| s.to_string());
    gc::parse(&arg, &has)
}
fn sha_hex(b: &[u8]) -> String { arbx::provenance::sha256_hex(b) }
/// the template patched with `w`, its tpl spec
fn patched(w: &Pk) -> (Vec<u8>, String) {
    let mut t = td("snipe_guard_v04t_template.so");
    let m = t.windows(8).position(|x| x == gc::MAGIC).unwrap();
    let off = m + 16;
    let mut z = t.clone();
    for b in &mut z[off..off + 32] { *b = 0; }
    t[off..off + 32].copy_from_slice(w);
    (t.clone(), format!("tpl:4:{}:{off}:{}", t.len(), sha_hex(&z)))
}

#[test]
fn dip84_golden_absent_equals_dip83() {
    gc::set(None);
    assert_eq!(gc::init_from_args_with(&[]).unwrap(), None, "no flag: no state");
    let d = body::golden84_digest();
    assert_eq!(d, DIP83_GOLDEN.trim(), "dip84 with --guard-program / --guard-expect absent must equal dip87\n{}", body::golden84());
    // --guard-program CYBER.. (+ its sha check): the same defaults (but now ANOTHER program in a hot key / start flag is refused:
    // one guard per run, so the transcript differs there by design)
    gc::set(parse(&["--guard-program", CY, "--guard-expect", &format!("sha:{V04_LEN}:{V04_SHA}")]).unwrap());
    assert_eq!(ps68_cx::Cx68::default().program, arbx::tx::pk(CY));
    assert_eq!(lc1ctl::Keys::defaults(1_000_000_000).program, arbx::tx::pk(CY));
    gc::set(None);
    assert_eq!(body::golden84_digest(), DIP83_GOLDEN.trim(), "cleared again: dip87");
}

#[test]
fn dip84_flags_parse_and_refuse() {
    assert_eq!(parse(&[]).unwrap(), None);
    assert!(parse(&["--guard-program", CY]).unwrap().is_some(), "CYBER without a check: allowed (= today)");
    let e = |v: &[&str]| parse(v).unwrap_err().to_string();
    assert!(e(&["--guard-program", NEWG]).contains("needs --guard-expect"));
    assert!(e(&["--guard-program", "0OIl"]).contains("not a base58"));
    assert!(e(&["--guard-program", "nope"]).contains("32-byte"));
    assert!(e(&["--guard-program"]).contains("needs a value"));
    assert!(e(&["--guard-program", "11111111111111111111111111111111", "--guard-expect", &format!("sha:1:{V04_SHA}")]).contains("not a guard program"));
    assert!(e(&["--guard-program", NEWG, "--guard-expect", "sha:1:00"]).contains("sha256"));
    assert!(e(&["--guard-program", "6EF8rrecthR5Dkzon8Nwu78hRvfCKubJ14M5uBEwF6P", "--guard-expect", &format!("sha:1:{V04_SHA}")]).contains("not a guard program"));
    let tpl = format!("tpl:4:18368:296:{V04_SHA}");
    assert!(parse(&["--guard-program", NEWG, "--guard-expect", &tpl]).unwrap().is_some());
    assert!(e(&["--guard-program", NEWG, "--guard-expect", &format!("tpl:5:18368:296:{V04_SHA}")]).contains("not one this engine was built for"));
    assert!(e(&["--guard-program", NEWG, "--guard-expect", &format!("tpl:4:100:90:{V04_SHA}")]).contains("OFF must"));
    assert!(e(&["--guard-program", NEWG, "--guard-expect", "md5:1:2"]).contains("sha:LEN:SHA256 | tpl"));
    // one guard per run: a per-arm start flag naming another program refuses the start; the same one passes
    assert!(e(&["--guard-program", NEWG, "--guard-expect", &tpl, "--presend-live-guard-program", CY]).contains("one guard per run"));
    assert!(e(&["--guard-program", NEWG, "--guard-expect", &tpl, "--presend-live-wf1-guard-program", CY]).contains("one guard per run"));
    assert!(parse(&["--guard-program", NEWG, "--guard-expect", &tpl, "--presend-live-guard-program", NEWG]).is_ok());
    // --guard-expect alone checks CYBER.. (the absent program); a per-arm flag naming another one is refused
    assert!(e(&["--guard-expect", &format!("sha:{V04_LEN}:{V04_SHA}"), "--presend-live-guard-program", NEWG]).contains("one guard per run"));
}

#[test]
fn dip84_engine_knows_the_flags() {
    // check_flags refuses unknown flags: the two are named in dipmode.rs (ENGINE_SRC)
    assert_eq!(super::super::GUARD_FLAGS84, [gc::FLAG_PROGRAM, gc::FLAG_EXPECT]);
    let argv: Vec<String> = ["snipe_engine", "--guard-program", NEWG, "--guard-expect", "sha:1:2"].iter().map(|s| s.to_string()).collect();
    crate::check_flags(&argv).unwrap();
}

#[test]
fn dip84_image_check_sha_on_the_real_chain_bytes() {
    // the CYBER.. programdata as on chain 19 Dec 2026 (getAccountInfo, 45-byte header removed; zero padding to the allocated length)
    let elf = td("cyber_onchain_20261219.so");
    assert!(elf.len() > V04_LEN);
    let ex = gc::parse_expect(&format!("sha:{V04_LEN}:{V04_SHA}")).unwrap();
    let u = arbx::tx::pk("8dhWiET8JZY57gnUNcpfdQJGHHRxvtKteTP2LJR2VCEA");
    assert!(gc::check_image(&elf, &ex, &u).unwrap().contains(V04_SHA));
    // = program/snipe-guard/release/snipe_guard_v04.so (the source build of sniper-dip79 38510ee6)
    let rel = std::fs::read(format!("{}/program/snipe-guard/release/snipe_guard_v04.so", env!("CARGO_MANIFEST_DIR"))).unwrap();
    assert_eq!(&elf[..V04_LEN], &rel[..]);
    // refusals: a wrong hash, a short image, a non-zero tail
    assert!(gc::check_image(&elf, &gc::parse_expect(&format!("sha:{V04_LEN}:{}", "00".repeat(32))).unwrap(), &u).unwrap_err().contains("hashes to"));
    assert!(gc::check_image(&elf[..100], &ex, &u).unwrap_err().contains("bytes"));
    let mut bad = elf.clone();
    *bad.last_mut().unwrap() = 1;
    assert!(gc::check_image(&bad, &ex, &u).unwrap_err().contains("non-zero"));
    // the v0.4 image has no template id block: a tpl spec refuses it
    let tex = gc::parse_expect(&format!("tpl:4:{V04_LEN}:296:{V04_SHA}")).unwrap();
    assert!(gc::check_image(&elf, &tex, &u).unwrap_err().contains("id block"));
}

#[test]
fn dip84_image_check_tpl_on_the_template() {
    let w = arbx::tx::pk("8dhWiET8JZY57gnUNcpfdQJGHHRxvtKteTP2LJR2VCEA");
    let (img, spec) = patched(&w);
    let ex = gc::parse_expect(&spec).unwrap();
    let mut onchain = img.clone();
    onchain.extend(vec![0u8; 4_000]);
    let ok = gc::check_image(&onchain, &ex, &w).unwrap();
    assert!(ok.contains("template iface 4") && ok.contains("8dhWiET8"), "{ok}");
    // another wallet compiled in: refused (the guard is not ours)
    let other = arbx::tx::pk(NEWG);
    assert!(gc::check_image(&onchain, &ex, &other).unwrap_err().contains("compiled for wallet"));
    // one code byte changed: refused by the hash
    let mut x = onchain.clone();
    x[1000] ^= 1;
    assert!(gc::check_image(&x, &ex, &w).unwrap_err().contains("hashes to"));
    // the interface version byte changed: refused before the hash
    let mut y = onchain.clone();
    let m = y.windows(8).position(|q| q == gc::MAGIC).unwrap();
    y[m + 8] = 5;
    assert!(gc::check_image(&y, &ex, &w).unwrap_err().contains("interface version is 5"));
}

#[test]
fn dip84_override_drives_every_default_and_refuses_other_programs() {
    let (img, spec) = patched(&arbx::tx::pk("8dhWiET8JZY57gnUNcpfdQJGHHRxvtKteTP2LJR2VCEA"));
    let _ = img;
    gc::set(parse(&["--guard-program", NEWG, "--guard-expect", &spec]).unwrap());
    let g = arbx::tx::pk(NEWG);
    assert_eq!(ps68_cx::Cx68::default().program, g);
    assert_eq!(ps79_cx2::Cx2::default().program, g);
    assert_eq!(ps71_lc::Keys::defaults().program, g);
    assert_eq!(lc1ctl::Keys::defaults(1_000_000_000).program, g);
    // hot keys: the run's guard passes, another program is refused (old value kept)
    let c = ps68_cx::ctl_parse(format!(r#"{{"crowdexit_program": "{NEWG}"}}"#).as_bytes()).unwrap();
    assert_eq!(c.prog, ps55_mh1::Kv::Val(g));
    let c = ps68_cx::ctl_parse(format!(r#"{{"crowdexit_program": "{CY}"}}"#).as_bytes()).unwrap();
    assert_eq!(c.prog, ps55_mh1::Kv::Bad);
    assert!(c.errs.iter().any(|(_, e)| e.contains("one guard per run")), "{:?}", c.errs);
    let c = ps71_lc::ctl_parse(format!(r#"{{"lc_program": "{CY}"}}"#).as_bytes(), 1_000_000_000).unwrap();
    assert!(c.errs.iter().any(|(_, e)| e.contains("one guard per run")), "{:?}", c.errs);
    let mut k = lc1ctl::Keys::defaults(1_000_000_000);
    assert!(k.set("lc1_guard_program", &serde_json::json!(CY)).unwrap_err().contains("one guard per run"));
    assert!(k.set("lc1_guard_program", &serde_json::json!(NEWG)).is_ok());
    // start flags: --presend-live-guard without a program takes the run's guard; WF1 too
    let f = ["--presend-live-guard", "deadline"];
    let has = |x: &str| f.contains(&x);
    let arg = |x: &str| f.iter().position(|y| *y == x).and_then(|i| f.get(i + 1)).map(|s| s.to_string());
    assert_eq!(ps43_guard::G43::from_flags(&has, &arg).unwrap().unwrap().program, g);
    let argv: Vec<String> = ["snipe_engine", "--presend-live-wf1-live-allow", "on"].iter().map(|s| s.to_string()).collect();
    assert_eq!(ps62_wf1::LiveCfg::from_argv(&argv, &D62FLAGS, true, 1_000_000_000, true, 40).unwrap().guard, Some(g));
    gc::set(None);
    assert_eq!(ps68_cx::Cx68::default().program, arbx::tx::pk(CY), "cleared: back to CYBER..");
}

#[test]
fn dip84_compiled_wallet_from_the_check_drops_the_allowlist() {
    let w = arbx::tx::pk("8dhWiET8JZY57gnUNcpfdQJGHHRxvtKteTP2LJR2VCEA");
    let al = arbx::tx::pk("GCvd3m9sBRXyceWQAC3nJSgViHcYFXCXMwjvsDch2zxp");
    let gd = snipe_guard::client::Guard { deadline: Some(9), ..Default::default() };
    gc::set(None);
    // today: 8dhWiET8 is not compiled into v0.4: the allowlist goes last; check_wallet needs it
    assert_eq!(ps43_guard::guard_ix(arbx::tx::pk(CY), &gd, w, Some(al)).accounts.len(), 2);
    assert!(!gc::is_compiled(&w));
    // a tpl check that PROVED w compiled into the new guard: no list account, check_wallet passes without one
    let (_, spec) = patched(&w);
    let st = parse(&["--guard-program", NEWG, "--guard-expect", &spec]).unwrap().unwrap();
    gc::set(Some(gc::St { compiled: Some(w), ..st }));
    assert!(gc::is_compiled(&w) && !gc::is_compiled(&al));
    let ix = ps43_guard::guard_ix(arbx::tx::pk(NEWG), &gd, w, Some(al));
    assert_eq!(ix.accounts.len(), 1, "the compiled wallet carries no list");
    let g43 = ps43_guard::G43 { mode: ps43_guard::Mode::Deadline, program: arbx::tx::pk(NEWG), n: 6, theta: 0.9, max_leavers: 1, min_pct: 1.0, ab: false, allowlist: None,
        max_age_ms: 2_000, curve_deep: None, floor_rearm: true };
    assert!(g43.check_wallet(&w).is_ok());
    // another wallet: unchanged rules (needs the list)
    assert!(g43.check_wallet(&al).is_err());
    gc::set(None);
}
