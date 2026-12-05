// dip63 part 5: the READ-ONLY simulation of the lean try shape, OFFLINE HALF (builds bytes, talks to nothing, signs nothing).
// Every instruction comes from the ENGINE's own builders (lib arbx): presend_lean (setup_ixs, setup_tx_ixs, marker_assert_ix,
// marker_set_ix, lean_attempt_ixs, mark_v3), presend_live::attempt_ixs (today's v3 try), snipe_build (buy_ix / sell_ix),
// build (cu_limit_ix, close_account_ix, loaded_data_limit_ix, compile_v0). The slot deadline is the engine's guard_ix_enc with the
// encoding every engine start verifies on chain (GuardEnc {disc 15, op 5, acct false}: "SLOT-GUARD verified on chain").
// The RPC half (simulateTransaction, sigVerify false, replaceRecentBlockhash true) is part5_scratch/sim63.py.
//
// usage: dip63_sim --case CASE --payer PUBKEY --mint MINT [--spend LAMPORTS] [--min-out TOKENS] [--deadline SLOT] [--amount TOKENS]
//                  [--cu-limit N] [--cu-price N] [--tip-kind flash-block] [--tip LAMPORTS] [--ll BYTES] [--buyback PUBKEY]
//        dip63_sim --info --payer PUBKEY --mint MINT       -> JSON: our token account, the WSOL account, the curve, MARKER, ...
// prints one line: base64 of [1][64 zero bytes][v0 message] (a v0 tx with one zeroed signature); stderr: the instruction list
//
// CASES (the setup = presend_lean::setup_ixs: the idempotent creates of our Token-2022 account and the WSOL account):
//   setup_only           setup                                                       (no compute-budget ix: the creates' own CU)
//   setup_tx             presend_lean::setup_tx_ixs: CU SETUP_CU, price, deadline, setup, [tip]   (the engine's setup tx exactly)
//   buy_only             CU, setup, buy                                              (its post-state: the tokens one buy gives)
//   check_after_approve  CU, setup, buy, Approve(MARKER), marker check               -> must FAIL at the marker check (ix 5)
//   check_no_approve     CU, setup, buy, marker check                                -> must pass
//   sell_then_check      CU, setup, buy, Approve, sell(amount), marker check         -> must FAIL at the check: the delegate survives the sell
//   sell_keep            CU, setup, buy, Approve, sell(amount)                       (its post-state shows the account after the sell)
//   roundtrip_close      CU, setup, buy, Approve, sell(amount), CloseAccount         -> must succeed (close works with a delegate set)
//   lean_after_setup     setup, then ONE LEAN TRY (presend_lean::lean_attempt_ixs: CU limit, CU price, deadline, marker check, buy,
//                        Approve, tip, loaded-data limit)
//   lean_alone           ONE LEAN TRY alone (for an account that exists already)
//   v3_marker            today's v3 try (presend_live::attempt_ixs) + presend_lean::mark_v3 + the loaded-data limit (a lean window's
//                        try before its setup landed)
//   v3_base              today's v3 try + the loaded-data limit (the base path)
use arbx::{build, pda, presend_lean as plean, presend_live as pl, snipe_build};
use base64::Engine as _;

/// the engine's slot deadline (snipe_engine.rs guard_ix_enc) with the encoding the engine verifies at its start (disc 15, op 5, no account)
fn guard_ix_enc(disc: u8, op: u8, deadline: u64) -> build::Ix {
    let mut d = vec![disc, 0, 0];
    d.extend(deadline.to_le_bytes());
    d.push(op);
    build::Ix { program: *plean::LIGHTHOUSE, accounts: vec![], data: d }
}

fn main() -> anyhow::Result<()> {
    let argv: Vec<String> = std::env::args().collect();
    let has = |f: &str| argv.iter().any(|x| x == f);
    let arg = |f: &str| argv.iter().position(|x| x == f).and_then(|i| argv.get(i + 1)).cloned();
    // --profiles FILE --lanes "name:kind[:off],...": the engine's own profile-file parser (sendprof::parse) against a run's lane list
    // (the engine's lanes: sendctl::SendCtl::lanes_of = every [[send]] entry, enabled when enabled in the TOML and built, its kind's
    // minimum tip and kind name), as the run would read it. Prints each profile's summary or the refusal; exit 1 on a refusal.
    if let Some(f) = arg("--profiles") {
        let spec = arg("--lanes").ok_or_else(|| anyhow::anyhow!("--lanes needed"))?;
        let mut lanes = Vec::new();
        for e in spec.split(',').filter(|x| !x.is_empty()) {
            let p: Vec<&str> = e.split(':').collect();
            let kind: arbx::config::SendKind = serde_json::from_value(serde_json::Value::String(p.get(1).copied().unwrap_or("").to_string()))
                .map_err(|x| anyhow::anyhow!("{e}: kind: {x}"))?;
            let kname = serde_json::to_value(kind)?.as_str().unwrap_or("").to_string();
            lanes.push(arbx::sendprof::LaneInfo::of_kind(p[0], p.get(2) != Some(&"off"), kind.min_tip(), &kname));
        }
        match arbx::sendprof::parse(&std::fs::read(&f)?, &lanes) {
            Ok(pf) => {
                println!("OK: {} profiles {:?} id {}", pf.profiles.len(), pf.names(), pf.id_hex());
                for (n, p) in &pf.profiles { println!("  {n}: k {} top price {} {}", p.k(), p.top_price(), p.json()); }
                return Ok(());
            }
            Err(e) => { println!("REFUSED: {e}"); std::process::exit(1); }
        }
    }
    let pk = |s: &str| -> anyhow::Result<[u8; 32]> { bs58::decode(s).into_vec()?.try_into().map_err(|_| anyhow::anyhow!("{s}: not a 32-byte key")) };
    let pka = |f: &str| -> anyhow::Result<[u8; 32]> { pk(&arg(f).ok_or_else(|| anyhow::anyhow!("{f} needed"))?) };
    let num = |f: &str, d: u64| arg(f).and_then(|s| s.parse::<u64>().ok()).unwrap_or(d);
    let b58 = |k: &[u8; 32]| bs58::encode(k).into_string();
    let (user, mint) = (pka("--payer")?, pka("--mint")?);
    // the engine's launch of a known mint (the v3 buy / sell take no creator account; account 13 = DEFAULT_BUYBACK unless given)
    let mut l = snipe_build::launch_from_target(mint, mint);
    if let Some(bb) = arg("--buyback") { l.buyback_fee_recipient = pk(&bb)?; }
    let ata = pda::ata(&user, &mint, &pda::TOKEN_2022);
    if has("--info") {
        println!("{}", serde_json::json!({"ata": b58(&ata), "wsol_ata": b58(&snipe_build::assoc_quote(&user)), "curve": b58(&l.bonding_curve),
            "curve_ata": b58(&l.assoc_bonding_curve), "marker": b58(&plean::MARKER), "lighthouse": b58(&plean::LIGHTHOUSE), "setup_cu": plean::SETUP_CU,
            "buyback": b58(&l.buyback_fee_recipient), "user_volume": b58(&snipe_build::user_volume_accumulator(&user))}));
        return Ok(());
    }
    let case = arg("--case").ok_or_else(|| anyhow::anyhow!("--case needed"))?;
    let (spend, min_out, amount) = (num("--spend", 10_000_000), num("--min-out", 1), num("--amount", 0));
    let (cu_limit, cu_price) = (num("--cu-limit", 400_000) as u32, num("--cu-price", 50_000));
    let guard = guard_ix_enc(15, 5, num("--deadline", 0));
    let tip = match arg("--tip-kind") {
        Some(k) => {
            let kind: arbx::config::SendKind = serde_json::from_value(serde_json::Value::String(k.clone()))?;
            let acct = arbx::send::known_tip_accounts(kind).first().ok_or_else(|| anyhow::anyhow!("{k}: no known tip account"))?;
            Some((pk(acct)?, num("--tip", kind.min_tip())))
        }
        None => None,
    };
    let ll = arg("--ll").and_then(|s| s.parse::<u32>().ok());
    let buy = || snipe_build::buy_ix(user, &l, spend, min_out, true);
    let setup = || plean::setup_ixs(user, mint, *pda::TOKEN_2022);
    let cu = || build::cu_limit_ix(cu_limit);
    let sell = || snipe_build::sell_ix(user, &l, amount, 0);
    let mut ixs: Vec<build::Ix> = Vec::new();
    match case.as_str() {
        "setup_only" => ixs.extend(setup()),
        "setup_tx" => ixs = plean::setup_tx_ixs(user, mint, cu_price, guard, tip),
        "buy_only" => { ixs.push(cu()); ixs.extend(setup()); ixs.push(buy()); }
        "check_after_approve" => { ixs.push(cu()); ixs.extend(setup()); ixs.push(buy()); ixs.push(plean::marker_set_ix(ata, user, *pda::TOKEN_2022)); ixs.push(plean::marker_assert_ix(ata)); }
        "check_no_approve" => { ixs.push(cu()); ixs.extend(setup()); ixs.push(buy()); ixs.push(plean::marker_assert_ix(ata)); }
        "sell_then_check" | "sell_keep" | "roundtrip_close" => {
            ixs.push(cu()); ixs.extend(setup()); ixs.push(buy()); ixs.push(plean::marker_set_ix(ata, user, *pda::TOKEN_2022)); ixs.push(sell());
            match case.as_str() {
                "sell_then_check" => ixs.push(plean::marker_assert_ix(ata)),
                // the engine's close (pslive close_ixs: Token-2022 CloseAccount of our account, rent to us)
                "roundtrip_close" => ixs.push(build::close_account_ix(ata, user, user, *pda::TOKEN_2022)),
                _ => {}
            }
        }
        "lean_after_setup" | "lean_alone" => {
            if case == "lean_after_setup" { ixs.extend(setup()); }
            let (v, r) = plean::lean_attempt_ixs(user, &l, spend, min_out, cu_limit, cu_price, guard, None, tip, ll);
            eprintln!("lean roles (indices within the lean try): {r:?}");
            ixs.extend(v);
        }
        "v3_marker" | "v3_base" => {
            let (mut v, mut r) = pl::attempt_ixs(user, &l, spend, min_out, cu_limit, cu_price, guard, tip);
            if case == "v3_marker" { plean::mark_v3(&mut v, &mut r, ata, user); }
            if let Some(b) = ll { v.push(build::loaded_data_limit_ix(b)); }
            eprintln!("v3 roles: {r:?}");
            ixs = v;
        }
        x => anyhow::bail!("unknown --case {x}"),
    }
    let names: Vec<String> = ixs.iter().enumerate().map(|(i, ix)| {
        let p = b58(&ix.program);
        format!("{i}:{}[{}]", &p[..6], ix.data.iter().take(3).map(|b| b.to_string()).collect::<Vec<_>>().join(","))
    }).collect();
    let msg = build::compile_v0(user, &ixs, [0u8; 32], &[], &[]).map_err(|e| anyhow::anyhow!("{e}"))?;
    let mut raw = vec![1u8];
    raw.extend([0u8; 64]);
    raw.extend(&msg.bytes);
    eprintln!("{case}: {} ixs, {} bytes: {}", ixs.len(), raw.len(), names.join(" "));
    if raw.len() > 1232 { anyhow::bail!("{case}: {} bytes > 1232", raw.len()); }
    println!("{}", base64::engine::general_purpose::STANDARD.encode(&raw));
    Ok(())
}
