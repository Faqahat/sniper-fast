// dip64 MH2-R: the READ-ONLY mainnet simulations of the arm's transactions, OFFLINE HALF (builds bytes, talks to nothing, signs nothing).
// Every instruction comes from the builders the ENGINE's MH2-R arm calls:
//   * a buy COPY and a LANE PROBE try = mh2arm::copy_ixs = presend_live::attempt_ixs on mh1_ix::launch_of(mint) with the engine's slot
//     deadline (snipe_engine.rs guard_ix_enc at the encoding every engine start verifies on chain: disc 15, op 5, no account): CU limit,
//     CU price, the deadline, the NON-idempotent Token-2022 account create, the idempotent WSOL account, buy_exact_quote_in_v3, the
//     lane's tip last. The lane probe = the same with the deadline LP_PAST (1,000) slots in the past, LP_SPEND (1,000) lamports and
//     min tokens out u64::MAX (mh2arm::build_lane_probe);
//   * the SELL = snipe_engine.rs sell_exact_ixs = snipe_build::sell_message_ixs(user, launch, amount, 0, CU limit, CU price, false),
//     its last instruction (the Token-2022 CloseAccount) dropped when the account is kept open (--keep);
//   * the separate CLOSE = mh2arm Cmd::Deltas: CU limit 20,000, CU price, Token-2022 CloseAccount (rent to the wallet).
// The engine tests pin the same bytes: dip64_mh2_tests.rs dip64_sim_bytes_are_the_arm_bytes and this file's test compare the
// messages of the same fixed inputs against the same hashes (GOLDEN below).
// The RPC half (simulateTransaction, sigVerify false, replaceRecentBlockhash true): ops/strategies/dip64/sim64.py.
//
// usage: mh2_sim --case copy       --payer P --mint M --spend LAMPORTS --min-out TOKENS --deadline SLOT [--cu-limit 100000] [--cu-price 350000] [--tip-kind KIND --tip LAMPORTS [--tip-n I]]
//        mh2_sim --case lane_probe --payer P --mint M --slot SLOT [--cu-limit 90000] [--cu-price N] [--tip-kind KIND --tip LAMPORTS]
//        (copy / lane_probe: [--ll BYTES] = the run's --loaded-data-limit: SetLoadedAccountsDataSizeLimit as the last instruction)
//        mh2_sim --case sell       --payer HOLDER --mint M --amount TOKENS [--cu-limit 120000] [--cu-price 375000] [--keep]
//        mh2_sim --case close      --payer HOLDER --mint M [--cu-price 1000000]
//        mh2_sim --info --payer P --mint M          -> JSON: the wallet's token account, WSOL account, the curve, ...
//        mh2_sim --quote --vsol V --vtok K --spend L [--fee 0.0125] [--drop D]     -> the arm's min tokens out (presend_live::limit_min_out)
//        mh2_sim --classify ERR [--tip]              -> the arm's reading of a copy's error text ("ix3:custom:0x0" ...): pl::classify
//        (the sell loop's stop rule, sell_fail_verdict, lives in the engine: its test dip64_simulated_6005_stops_the_sells reads the
//        simulated error as the RPC returned it)
// prints one line: base64 of [1][64 zero bytes][v0 message] (a v0 transaction with one zeroed signature); stderr: the instruction list
use arbx::{build, mh1_ix, pda, presend_live as pl, snipe_build};
use base64::Engine as _;

type Pk = [u8; 32];
/// mh2arm::LP_PAST / LP_SPEND (the lane probe's deadline distance and spend)
const LP_PAST: u64 = 1_000;
const LP_SPEND: u64 = 1_000;

/// the engine's slot deadline (snipe_engine.rs guard_ix_enc, GuardEnc {disc 15, op 5, acct false}: "SLOT-GUARD verified on chain")
fn guard_ix(deadline: u64) -> build::Ix {
    let mut d = vec![15u8, 0, 0];
    d.extend(deadline.to_le_bytes());
    d.push(5);
    build::Ix { program: arbx::tx::pk("L2TExMFKdjpN9kozasaurPirfHy9P8sbXoAN1qA3S95"), accounts: vec![], data: d }
}
/// mh2arm::copy_ixs. `ll` (dip64d, the run's --loaded-data-limit): SetLoadedAccountsDataSizeLimit as the LAST instruction
/// (speed16::add_ll = build::loaded_data_limit_ix pushed last)
#[allow(clippy::too_many_arguments)]
fn copy_ixs(user: Pk, mint: Pk, spend: u64, min_out: u64, cu_limit: u32, cu_price: u64, deadline: u64, tip: Option<(Pk, u64)>, ll: Option<u32>) -> (Vec<build::Ix>, pl::Roles) {
    let (mut v, r) = pl::attempt_ixs(user, &mh1_ix::launch_of(mint), spend, min_out, cu_limit, cu_price, guard_ix(deadline), tip);
    if let Some(b) = ll { v.push(build::loaded_data_limit_ix(b)); }
    (v, r)
}
/// mh2arm::build_lane_probe's instructions
fn lane_probe_ixs(user: Pk, mint: Pk, cu_limit: u32, cu_price: u64, slot: u64, tip: Option<(Pk, u64)>, ll: Option<u32>) -> (Vec<build::Ix>, pl::Roles) {
    copy_ixs(user, mint, LP_SPEND, u64::MAX, cu_limit, cu_price, slot.saturating_sub(LP_PAST), tip, ll)
}
/// snipe_engine.rs sell_exact_ixs (wrap false: the run has no --wrap)
fn sell_ixs(user: Pk, mint: Pk, amount: u64, cu_limit: u32, cu_price: u64, keep_ata: bool) -> Vec<build::Ix> {
    let l = mh1_ix::launch_of(mint);
    let mut v = snipe_build::sell_message_ixs(user, &l, amount, 0, cu_limit, cu_price, false);
    if keep_ata {
        let base = snipe_build::assoc_user(&user, &l.mint);
        if v.last().is_some_and(|ix| ix.program == *pda::TOKEN_2022 && ix.data == [9] && ix.accounts.first().is_some_and(|a| a.key == base)) { v.pop(); }
    }
    v
}
/// mh2arm Cmd::Deltas' close of a kept-open token account
fn close_ixs(user: Pk, mint: Pk, cu_price: u64) -> Vec<build::Ix> {
    vec![build::cu_limit_ix(20_000), build::cu_price_ix(cu_price.min(1_000_000)), build::close_account_ix(pda::ata(&user, &mint, &pda::TOKEN_2022), user, user, *pda::TOKEN_2022)]
}
/// the unsigned message of `ixs` with `user` as the fee payer and a zero blockhash
fn message(user: Pk, ixs: &[build::Ix]) -> anyhow::Result<Vec<u8>> {
    Ok(build::compile_v0(user, ixs, [0u8; 32], &[], &[]).map_err(|e| anyhow::anyhow!("{e}"))?.bytes)
}

fn main() -> anyhow::Result<()> {
    let argv: Vec<String> = std::env::args().collect();
    let has = |f: &str| argv.iter().any(|x| x == f);
    let arg = |f: &str| argv.iter().position(|x| x == f).and_then(|i| argv.get(i + 1)).cloned();
    let num = |f: &str, d: u64| arg(f).and_then(|s| s.parse::<u64>().ok()).unwrap_or(d);
    let b58 = |k: &Pk| bs58::encode(k).into_string();
    let pk = |s: &str| -> anyhow::Result<Pk> { bs58::decode(s).into_vec()?.try_into().map_err(|_| anyhow::anyhow!("{s}: not a 32-byte key")) };
    if has("--quote") {
        let fnum = |f: &str, d: f64| arg(f).and_then(|s| s.parse::<f64>().ok()).unwrap_or(d);
        let (q, lim, vl) = pl::limit_min_out(num("--vsol", 0), num("--vtok", 0), num("--spend", 0), fnum("--fee", 0.0125), fnum("--drop", 0.40)).ok_or_else(|| anyhow::anyhow!("untradeable"))?;
        println!("{}", serde_json::json!({"min_out": q, "limit_price": lim, "limit_vsol": vl}));
        return Ok(());
    }
    if let Some(e) = arg("--classify") {
        let tip = has("--tip").then_some(([9u8; 32], 1u64));
        let (_, r) = copy_ixs([1; 32], [2; 32], 1, 1, 1, 1, 1, tip, None);
        println!("{}", pl::classify(&e, &r));
        return Ok(());
    }
    let pka = |f: &str| -> anyhow::Result<Pk> { pk(&arg(f).ok_or_else(|| anyhow::anyhow!("{f} needed"))?) };
    let (user, mint) = (pka("--payer")?, pka("--mint")?);
    let l = mh1_ix::launch_of(mint);
    if has("--info") {
        println!("{}", serde_json::json!({"ata": b58(&pda::ata(&user, &mint, &pda::TOKEN_2022)), "wsol_ata": b58(&snipe_build::assoc_quote(&user)), "curve": b58(&l.bonding_curve),
            "curve_ata": b58(&l.assoc_bonding_curve), "buyback": b58(&l.buyback_fee_recipient), "user_volume": b58(&snipe_build::user_volume_accumulator(&user))}));
        return Ok(());
    }
    let tip = match arg("--tip-kind") {
        Some(k) => {
            let kind: arbx::config::SendKind = serde_json::from_value(serde_json::Value::String(k.clone()))?;
            let accts = arbx::send::known_tip_accounts(kind);
            let acct = accts.get(num("--tip-n", 0) as usize % accts.len().max(1)).ok_or_else(|| anyhow::anyhow!("{k}: no known tip account"))?;
            Some((pk(acct)?, num("--tip", kind.min_tip())))
        }
        None => None,
    };
    let case = arg("--case").ok_or_else(|| anyhow::anyhow!("--case needed"))?;
    // --ll BYTES: the run's --loaded-data-limit on a copy / a lane-probe try (absent: none, the 64 MiB default)
    let ll = arg("--ll").and_then(|s| s.parse::<u32>().ok());
    let (ixs, roles) = match case.as_str() {
        "copy" => { let (v, r) = copy_ixs(user, mint, num("--spend", 57_000_000), num("--min-out", 1), num("--cu-limit", 100_000) as u32, num("--cu-price", 350_000), num("--deadline", 0), tip, ll); (v, Some(r)) }
        "lane_probe" => { let (v, r) = lane_probe_ixs(user, mint, num("--cu-limit", 90_000) as u32, num("--cu-price", 350_000), num("--slot", 0), tip, ll); (v, Some(r)) }
        "sell" => (sell_ixs(user, mint, num("--amount", 0), num("--cu-limit", 120_000) as u32, num("--cu-price", 375_000), has("--keep")), None),
        "close" => (close_ixs(user, mint, num("--cu-price", 1_000_000)), None),
        x => anyhow::bail!("unknown --case {x}"),
    };
    let names: Vec<String> = ixs.iter().enumerate().map(|(i, ix)| {
        let p = b58(&ix.program);
        format!("{i}:{}[{}]", &p[..6], ix.data.iter().take(3).map(|b| b.to_string()).collect::<Vec<_>>().join(","))
    }).collect();
    let msg = message(user, &ixs)?;
    let mut raw = vec![1u8];
    raw.extend([0u8; 64]);
    raw.extend(&msg);
    eprintln!("{case}: {} ixs, {} bytes: {}{}", ixs.len(), raw.len(), names.join(" "), roles.map(|r| format!(" | roles guard {:?} ata {:?} buy {:?} tip {:?}", r.guard, r.ata, r.buy, r.tip)).unwrap_or_default());
    if raw.len() > 1232 { anyhow::bail!("{case}: {} bytes > 1232", raw.len()); }
    println!("{}", base64::engine::general_purpose::STANDARD.encode(&raw));
    Ok(())
}

/// FIXED INPUTS and the sha256 of their messages: the same table is asserted by the ENGINE's test
/// (src/bin/snipe_engine/dip64_mh2_tests.rs dip64_sim_bytes_are_the_arm_bytes) on the arm's own functions
#[cfg(test)]
mod tests {
    use super::*;
    use sha2::{Digest, Sha256};

    fn h(b: &[u8]) -> String { Sha256::digest(b).iter().map(|x| format!("{x:02x}")).collect() }

    pub const USER: Pk = [0x11; 32];
    pub const MINT: Pk = [0x22; 32];
    pub const TIP: Pk = [0x33; 32];

    #[test]
    fn sim_bytes_are_pinned() {
        let copy = message(USER, &copy_ixs(USER, MINT, 57_000_000, 123_456_789, 100_000, 350_001, 400_000_001, Some((TIP, 100_000)), None).0).unwrap();
        let copy_notip = message(USER, &copy_ixs(USER, MINT, 20_000_000, 987_654, 90_000, 350_002, 400_000_001, None, None).0).unwrap();
        let probe = message(USER, &lane_probe_ixs(USER, MINT, 90_000, 400_000, 400_000_000, Some((TIP, 5_000)), None).0).unwrap();
        let sell = message(USER, &sell_ixs(USER, MINT, 5_000_000_000, 120_000, 375_000, false)).unwrap();
        let sell_keep = message(USER, &sell_ixs(USER, MINT, 5_000_000_000, 120_000, 375_000, true)).unwrap();
        let close = message(USER, &close_ixs(USER, MINT, 3_000_000)).unwrap();
        let got = [h(&copy), h(&copy_notip), h(&probe), h(&sell), h(&sell_keep), h(&close)];
        if std::env::var("MH2_SIM_PRINT").is_ok() { for g in &got { println!("GOLDEN {g}"); } }
        assert_eq!(got.iter().map(|s| s.as_str()).collect::<Vec<_>>(), GOLDEN.to_vec());
        // dip64d: with the run's --loaded-data-limit (16 MiB)
        let ll = Some(16u32 << 20);
        let got = [h(&message(USER, &copy_ixs(USER, MINT, 57_000_000, 123_456_789, 100_000, 350_001, 400_000_001, Some((TIP, 100_000)), ll).0).unwrap()),
            h(&message(USER, &copy_ixs(USER, MINT, 20_000_000, 987_654, 90_000, 350_002, 400_000_001, None, ll).0).unwrap()),
            h(&message(USER, &lane_probe_ixs(USER, MINT, 100_000, 400_000, 400_000_000, Some((TIP, 5_000)), ll).0).unwrap())];
        if std::env::var("MH2_SIM_PRINT").is_ok() { for g in &got { println!("GOLDENLL {g}"); } }
        assert_eq!(got.iter().map(|s| s.as_str()).collect::<Vec<_>>(), GOLDEN_LL.to_vec());
    }

    /// with --ll 16777216: copy with a tip, copy without, lane probe at CU limit 100,000
    pub const GOLDEN_LL: [&str; 3] = [
        "02404d8652de8af20365138c36607aeab4701a02a56b4bb74baf2a29f69eca31",
        "e2adb979f4e7a4e33b89c3a6674da199aca59cf4f9c0649eed2279692bab8f4e",
        "1629a6617099dbdc2e3ce28932db1ab3702b88923b1fa2d7a9f832d2217bb1cb",
    ];

    /// copy (tip), copy (no tip), lane probe, sell with the close inside, sell keeping the account, the separate close
    pub const GOLDEN: [&str; 6] = [
        "f84bf2dded96799182c6048a790f21be326283e19c612a3858c616ff48772d83",
        "0eadf501999e1e5f8076452afd824d805fd7ded781b914a0d7013599feebe5b5",
        "5f15fcf6a0cd2d052d3aed68951bd0910814b727cb53e655113244209a269745",
        "7f62bf15e7202baebbc88c66fe4c7faf5b75a68b389498aa3cab67897b239cb1",
        "7a894553f40b560138fcef7004fb9527ca46dc0865035e2eccfce1916003d3b8",
        "d1812a69713f888d360b3254976c39ec54642b7af39b5ac13066ea8ff970c4b3",
    ];
}
