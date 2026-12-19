// dip83 GOLDEN BODY: compiled UNCHANGED into the dip82c tree (418a5517, a throwaway worktree: the constants below were printed there) and
// into dip83 (dip83_tests.rs asserts them). Only dip82c APIs are used. Three digests:
//   [0] THE TWINS' BYTES: cells L / F / P (rtwin defaults, leader JitoLabs) through build_pair: every signed variant's wire bytes, in order
//   [1] THE TWIN TEST'S CONTROL RECORDS: RtCtl::check over a recorded sequence of control files (records without "t" / "path", lines with
//       the path replaced), the state after each
//   [2] LWR3'S CONTROL RECORDS: Lwr3::check over the same files (mode off / log-held: no file load), the state after each
// `extra`: JSON members appended to every control file (dip83: the PATH0 keys; "" = the recorded files as they are)

fn g_strip(mut v: serde_json::Value) -> serde_json::Value {
    if let Some(o) = v.as_object_mut() { o.remove("t"); o.remove("path"); }
    v
}

async fn g_lanes() -> std::sync::Arc<arbx::send::Paths> {
    let toml_of = |s: &str| -> arbx::config::SendPath { toml::from_str(s).unwrap() };
    let pcs = vec![
        toml_of("name = \"nozomi\"\nkind = \"nozomi\"\nurl = \"http://127.0.0.1:1/?c=t80\"\ntip_lamports = 1000000\n"),
        toml_of("name = \"helius-swqos\"\nkind = \"helius\"\nurl = \"http://127.0.0.1:1/fast?swqos_only=true\"\ntip_lamports = 200000\n"),
        toml_of("name = \"staked-rpc\"\nkind = \"rpc\"\nurl = \"http://127.0.0.1:1/\"\n"),
        toml_of("name = \"jito-tx-tt\"\nkind = \"jito-tx\"\nurl = \"http://127.0.0.1:1/api/v1/transactions\"\ntip_lamports = 5000\nmax_per_sec = 1\n"),
        toml_of("name = \"astralane-tt\"\nkind = \"iris\"\nurl = \"http://127.0.0.1:1/iris?api-key=t80\"\ntip_lamports = 1000000\nmax_per_sec = 1\n"),
        toml_of("name = \"speedlanding-tt\"\nkind = \"speed-landing\"\nurl = \"http://127.0.0.1:1/sendTx?apikey=t80\"\ntip_lamports = 1000000\nmax_per_sec = 1\n"),
        toml_of("name = \"tpu-direct-tt\"\nkind = \"rpc\"\nurl = \"http://127.0.0.1:1/\"\nmax_per_sec = 1\n"),
    ];
    let (p, _) = arbx::send::Paths::new(&pcs, arbx::send::PathsOpts::default(), arbx::rec::Rec::off(), false).await.unwrap();
    p
}

pub const G_FILES: [&str; 5] = [
    r#"{}"#,
    r#"{"rtwin": "log", "rtwin_size": 0.02, "rtwin_cells": {"L": 1, "F": 1, "P": 1}, "lwr3_theta": 0.02, "lwr3_size": 0.1}"#,
    r#"{"rtwin": "live", "rtwin_slippage": 0.9, "rtwin_lanes": {"JitoLabs": ["astralane-ps"]}, "lwr3": "off", "lwr3_guard": 3}"#,
    r#"{"rtwin": "log", "rtwin_exit": 3, "lwr3": "off", "lwr3_exit": "hold 5"}"#,
    r#"{"rtwin": "off"}"#,
];

pub async fn gold_digests(extra: &str) -> [String; 3] {
    use sha2::Digest;
    use super::rtwin::build_pair;
    use super::rtwinctl::{b_lanes, quote_min_out, recipes, Cell, Keys, RtCtl};
    let hex = |h: sha2::Sha256| h.finalize().iter().map(|b| format!("{b:02x}")).collect::<String>();
    const SOL: u64 = 1_000_000_000;
    // [0] the twins' bytes
    let paths = g_lanes().await;
    let main = ed25519_dalek::SigningKey::from_bytes(&[0x80; 32]);
    let mu: arbx::tx::Pk = main.verifying_key().to_bytes();
    let tk = ed25519_dalek::SigningKey::from_bytes(&[0x81; 32]);
    let tu: arbx::tx::Pk = tk.verifying_key().to_bytes();
    let fm = super::fastfire::for_test(&main, mu, &paths.list);
    let f = fm.twin_fast(&tk, tu);
    let by = |n: &str| paths.list[paths.index(n).unwrap()].clone();
    let k = Keys::defaults(SOL);
    let fan_a: Vec<std::sync::Arc<arbx::send::Path>> = ["nozomi", "staked-rpc"].iter().map(|n| by(n)).collect();
    let fan_b: Vec<std::sync::Arc<arbx::send::Path>> = fan_a.iter().cloned().chain(b_lanes(&k.lanes, &["JitoLabs"], &k.drop).iter().map(|n| by(n))).collect();
    let mut mint = [0x80u8; 32];
    mint[31] = 0x16;
    let launch = arbx::snipe_build::launch_from_target(mint, [0xC8; 32]);
    let (n1, n2) = (([0xA1u8; 32], [0x11u8; 32]), ([0xB2u8; 32], [0x22u8; 32]));
    let (_, mo) = quote_min_out(k.size, 30_000_000_000, 1_073_000_000_000_000, 95, 30, k.slip);
    let meta = super::lat::Meta { route: "dip83-golden".into(), ..Default::default() };
    let mut h0 = sha2::Sha256::new();
    for cell in [Cell::L, Cell::F, Cell::P] {
        let rs = recipes(cell, &k, &["JitoLabs"]);
        let fans = [fan_a.clone(), if cell == Cell::L { fan_b.clone() } else { fan_a.clone() }];
        let mut pp = build_pair(&f, &launch, 1000, mo, k.size, [0; 6], [n1, n2], &rs, fans, &meta).unwrap();
        for p in pp.iter_mut() {
            f.nv_sign_all(p);
            h0.update(p.deadline.unwrap_or(u64::MAX).to_le_bytes());
            for v in &p.nonce.as_ref().unwrap().vars { h0.update((v.raw.len() as u32).to_le_bytes()); h0.update(&v.raw); }
        }
    }
    // [1] / [2] the control records over the recorded files
    let dir = std::env::temp_dir().join(format!("dip83_golden_{}_{}", std::process::id(), extra.len()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("ctl.json");
    let ps = path.to_string_lossy().to_string();
    let mut rt = RtCtl::new(true, SOL, Some(ps.clone()));
    let mut lw = super::lwr3ctl::Lwr3::new(true, SOL, Some(ps.clone()));
    let (mut h1, mut h2) = (sha2::Sha256::new(), sha2::Sha256::new());
    for fi in G_FILES {
        let body = if extra.is_empty() { fi.to_string() } else { let t = fi.trim_end().trim_end_matches('}').trim_end(); format!("{t}{}{extra}}}", if t.ends_with('{') { "" } else { ", " }) };
        std::fs::write(&path, body).unwrap();
        for o in rt.check(true) {
            // a dip83 record (only with `extra`) is not dip82c's: left out of the digest (the tests check them on their own)
            if o.rec.get("dip83").is_some() { continue; }
            h1.update(g_strip(o.rec).to_string()); h1.update(o.line.replace(&ps, "P"));
        }
        h1.update(serde_json::json!(rt.state()).to_string());
        for o in lw.check(true) {
            if o.rec.get("dip83").is_some() { continue; }
            h2.update(g_strip(o.rec).to_string()); h2.update(o.line.replace(&ps, "P"));
        }
        h2.update(serde_json::json!(lw.state()).to_string());
    }
    let _ = std::fs::remove_dir_all(&dir);
    [hex(h0), hex(h1), hex(h2)]
}
