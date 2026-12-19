// dip84 GOLDEN BODY: compiled UNCHANGED into dip83 (22f82aea, a throwaway worktree, test dip84_gold_print) and into dip84. It names
// only dip83 APIs (nothing of ps84_guardcfg) and returns a transcript of every guard-program default and guard-program input the
// dip84 change touches: the CROWDEXIT / CROWDEXIT2 / LEADCOPY / LC1 defaults and hot keys, --presend-live-guard(-program,
// -allowlist), check_wallet, the guard instruction's accounts (compiled wallet / stranger, with / without an allowlist) and
// --presend-live-wf1-guard-program. dip84 asserts the dip83 digest with --guard-program / --guard-expect absent.
use super::*;

pub fn golden84() -> String {
    const CY: &str = "CYBERjpcrxMLkZyuvP3D3aEKpvuTKHiwwU8cvT5TudiZ";
    const OTHER: &str = "75hbt6uvDqjPZ9WgFtMhBnTeyHw7cinoHiz4FD2vEz2d";
    const AMS: &str = "EgxfYgEbruk94yjiWrMa9ex8fS3jeQFLwkrkHg3BtdtR";
    const STRANGER: &str = "8dhWiET8JZY57gnUNcpfdQJGHHRxvtKteTP2LJR2VCEA";
    const AL: &str = "GCvd3m9sBRXyceWQAC3nJSgViHcYFXCXMwjvsDch2zxp";
    let mut t = String::new();
    let mut w = |s: String| { t.push_str(&s); t.push('\n'); };
    // the defaults
    w(format!("cx68 default {}", b58(&ps68_cx::Cx68::default().program)));
    w(format!("cx2 default {}", b58(&ps79_cx2::Cx2::default().program)));
    w(format!("lc71 defaults {}", ps71_lc::Keys::defaults().json()));
    w(format!("lc1 defaults {}", lc1ctl::Keys::defaults(1_000_000_000).json()));
    // the hot keys
    for body in [format!(r#"{{"crowdexit_program": "{CY}"}}"#), format!(r#"{{"crowdexit_program": "{OTHER}"}}"#), r#"{"crowdexit_program": "nope"}"#.to_string(),
                 format!(r#"{{"crowdexit_allowlist": "{AL}"}}"#), r#"{"crowdexit_allowlist": null}"#.to_string(), "{}".to_string()] {
        let c = ps68_cx::ctl_parse(body.as_bytes());
        w(format!("cx68 ctl {body} -> {:?}", c.map(|c| (c.prog, c.al, c.errs))));
    }
    for body in [format!(r#"{{"lc_program": "{CY}"}}"#), format!(r#"{{"lc_program": "{OTHER}"}}"#), r#"{"lc_program": 5}"#.to_string()] {
        w(format!("lc71 ctl {body} -> {:?}", ps71_lc::ctl_parse(body.as_bytes(), 1_000_000_000)));
    }
    for v in [CY, OTHER, "11111111111111111111111111111111", "x"] {
        let mut k = lc1ctl::Keys::defaults(1_000_000_000);
        let r = k.set("lc1_guard_program", &serde_json::json!(v));
        w(format!("lc1 set {v} -> {r:?} {}", b58(&k.program)));
    }
    // --presend-live-guard
    let flags: Vec<Vec<&str>> = vec![vec!["--presend-live-guard", "deadline", "--presend-live-guard-program", CY], vec!["--presend-live-guard", "holders", "--presend-live-guard-program", OTHER, "--presend-live-guard-allowlist", AL],
        vec!["--presend-live-guard", "deadline"], vec!["--presend-live-guard-program", CY], vec![]];
    for f in &flags {
        let has = |x: &str| f.contains(&x);
        let arg = |x: &str| f.iter().position(|y| *y == x).and_then(|i| f.get(i + 1)).map(|s| s.to_string());
        let g = ps43_guard::G43::from_flags(&has, &arg);
        w(format!("g43 {f:?} -> {:?}", g.as_ref().map_err(|e| e.to_string())));
        if let Ok(Some(g)) = g {
            for u in [AMS, STRANGER] { w(format!("  check_wallet {u} -> {:?}", g.check_wallet(&arbx::tx::pk(u)).map_err(|e| e.to_string()))); }
        }
    }
    // the guard instruction's accounts
    let gd = snipe_guard::client::Guard { deadline: Some(1234), floors: vec![([7u8; 32], 5), ([8u8; 32], 6)], max_viol: 1, ..Default::default() };
    for u in [AMS, STRANGER] {
        for al in [None, Some(arbx::tx::pk(AL))] {
            let ix = ps43_guard::guard_ix(arbx::tx::pk(CY), &gd, arbx::tx::pk(u), al);
            w(format!("guard_ix {u} {:?} -> {} {:?} {:?}", al.map(|a| b58(&a)), b58(&ix.program), ix.accounts.iter().map(|m| (b58(&m.key), m.signer, m.writable)).collect::<Vec<_>>(), ix.data));
        }
    }
    // --presend-live-wf1-guard-program
    for f in [vec!["--presend-live-wf1-live-allow", "on", "--presend-live-wf1-guard-program", CY], vec!["--presend-live-wf1-live-allow", "on"], vec![]] {
        let argv: Vec<String> = std::iter::once("snipe_engine").chain(f.iter().copied()).map(String::from).collect();
        let c = ps62_wf1::LiveCfg::from_argv(&argv, &D62FLAGS, true, 1_000_000_000, true, 40);
        w(format!("wf1 {f:?} -> {:?}", c.map(|c| c.guard.map(|g| b58(&g))).map_err(|e| e.to_string())));
    }
    t
}

pub fn golden84_digest() -> String { arbx::provenance::sha256_hex(golden84().as_bytes()) }
