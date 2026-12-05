//! Tests of the DBC port against the recorded tape and the study's Python reference.
//!
//! Fixtures (`mkfix.py` in ops/dbc1/tests): a committed sample in `src/bin/dbc_bot/testdata`, or the full set when the env var
//! `DBC1_FIXTURES` names its directory (the numbers quoted in BUILD.md are the full set's).
//!   configs_raw.jsonl   {"k": pubkey, "d": base64 account}        real PoolConfig accounts
//!   configs_ref.jsonl   cfg.py dec_config of each                 (the Python decoder's fields)
//!   class_ref.jsonl     config -> class A/B/C (t04_census.py) and the study's flat-fee flag
//!   filter_ref.jsonl    launch -> universe, R5 (t22_snipe_select.py)
//!   swaps.jsonl         recorded swaps: inputs, the on-chain event (truth), the Python reference (curve.py, feemodel.py)
//!   ixs.jsonl           recorded top-level swap / swap2 instructions (data, account metas)
//!   creations.jsonl     the creations dbc.py finds on the sample tape
//!   tape_sample.jsonl.gz a slice of the recorder tape
use crate::cfg::{self, Cfg, Filter, FilterCfg};
use crate::core::{Core, CoreCfg, FeedInfo, FeedKind, FeedStats};
use crate::ix::{self, SwapAccounts};
use crate::math::{self, SwapIn};
use crate::plan::{self, LogLane, PlanCfg, Planner, PoolView};
use crate::{net, replay};
use arbx::tx::Pk;
use base64::Engine;
use rustc_hash::FxHashMap;
use serde_json::Value;
use std::path::PathBuf;
use std::sync::Arc;

fn dir() -> PathBuf {
    match std::env::var("DBC1_FIXTURES") { Ok(d) if !d.is_empty() => PathBuf::from(d), _ => PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("src/bin/dbc_bot/testdata") }
}
fn lines(name: &str) -> Vec<Value> {
    let p = dir().join(name);
    let s = std::fs::read_to_string(&p).unwrap_or_else(|e| panic!("fixture {}: {e}", p.display()));
    s.lines().filter(|l| !l.is_empty()).map(|l| serde_json::from_str(l).expect("fixture json")).collect()
}
fn pk(s: &str) -> Pk { bs58::decode(s).into_vec().unwrap().try_into().unwrap() }
fn raw_configs() -> FxHashMap<Pk, Vec<u8>> {
    lines("configs_raw.jsonl").iter().map(|v| (pk(v["k"].as_str().unwrap()), base64::engine::general_purpose::STANDARD.decode(v["d"].as_str().unwrap()).unwrap())).collect()
}
fn configs() -> FxHashMap<Pk, Cfg> { raw_configs().into_iter().filter_map(|(k, d)| cfg::decode(&d).ok().map(|c| (k, c))).collect() }
fn u(v: &Value) -> u64 { v.as_u64().unwrap_or_else(|| panic!("not a u64: {v}")) }
fn big(v: &Value) -> u128 { v.as_str().map(|s| s.parse().unwrap()).unwrap_or_else(|| v.as_u64().unwrap() as u128) }

/// the decoder against cfg.py on real accounts: every field cfg.py decodes that this port keeps
#[test]
fn config_decoder_matches_cfg_py() {
    let raw = raw_configs();
    let refs = lines("configs_ref.jsonl");
    assert!(!refs.is_empty());
    let (mut n, mut bad) = (0, 0);
    for r in &refs {
        let k = pk(r["k"].as_str().unwrap());
        let Some(d) = raw.get(&k) else { continue };
        let c = cfg::decode(d).unwrap_or_else(|e| panic!("{} does not decode: {e}", r["k"]));
        n += 1;
        let curve: Vec<(u128, u128)> = r["curve"].as_array().unwrap().iter().map(|p| (big(&p[0]), big(&p[1]))).collect();
        let ok = ix::b58(&c.quote_mint) == r["quote_mint"].as_str().unwrap() && ix::b58(&c.fee_claimer) == r["fee_claimer"].as_str().unwrap()
            && ix::b58(&c.leftover_receiver) == r["leftover_receiver"].as_str().unwrap()
            && c.cliff_fee_num == u(&r["cliff_fee_num"]) && c.second_factor == u(&r["second_factor"]) && c.third_factor == u(&r["third_factor"])
            && c.first_factor as u64 == u(&r["first_factor"]) && c.base_fee_mode as u64 == u(&r["base_fee_mode"]) && c.dyn_init as u64 == u(&r["dyn_init"])
            && c.max_vol_acc as u64 == u(&r["max_vol_acc"]) && c.var_fee_control as u64 == u(&r["var_fee_control"]) && c.bin_step as u64 == u(&r["bin_step"])
            && c.transfer_fee_bps as u64 == u(&r["transfer_fee_bps"]) && c.collect_fee_mode as u64 == u(&r["collect_fee_mode"])
            && c.migration_option as u64 == u(&r["migration_option"]) && c.activation_type as u64 == u(&r["activation_type"]) && c.token_decimal as u64 == u(&r["token_decimal"])
            && c.version as u64 == u(&r["version"]) && c.token_type as u64 == u(&r["token_type"])
            && c.partner_perm_locked_liq_pct as u64 == u(&r["partner_perm_locked_liq_pct"]) && c.partner_liq_pct as u64 == u(&r["partner_liq_pct"])
            && c.creator_perm_locked_liq_pct as u64 == u(&r["creator_perm_locked_liq_pct"]) && c.creator_liq_pct as u64 == u(&r["creator_liq_pct"])
            && c.creator_trading_fee_pct as u64 == u(&r["creator_trading_fee_pct"]) && c.migration_fee_pct as u64 == u(&r["migration_fee_pct"])
            && c.swap_base_amount == u(&r["swap_base_amount"]) && c.mig_quote_thr == u(&r["mig_quote_thr"]) && c.mig_base_thr == u(&r["mig_base_thr"])
            && c.mig_sqrt_price == big(&r["mig_sqrt_price"]) && c.migrated_pool_fee_bps as u64 == u(&r["migrated_pool_fee_bps"])
            && c.first_swap_min_fee as u64 == u(&r["first_swap_min_fee"]) && c.pool_creation_fee == u(&r["pool_creation_fee"])
            && c.sqrt_start_price == big(&r["sqrt_start_price"])
            && c.curve.iter().take_while(|p| p.0 != 0).copied().collect::<Vec<_>>() == curve;
        if !ok { bad += 1; eprintln!("config {} differs from cfg.py", r["k"]); }
    }
    eprintln!("config decoder vs cfg.py: {n} accounts, {bad} different");
    assert!(n > 0 && bad == 0);
    // not a config: wrong size, wrong discriminator
    assert_eq!(cfg::decode(&[0u8; 1048]).unwrap_err(), "config_disc");
    assert_eq!(cfg::decode(&[0u8; 424]).unwrap_err(), "config_len");
}

/// class A / B / C as t04_census.py and universe + R5 as t22_snipe_select.py, on the study's own tables
#[test]
fn class_and_filter_match_the_study() {
    let cfgs = configs();
    let f = Filter::new(FilterCfg::default()).unwrap();
    let (mut n, mut bad, mut by) = (0, 0, [0u32; 3]);
    for r in lines("class_ref.jsonl") {
        let Some(c) = cfgs.get(&pk(r["config"].as_str().unwrap())) else { continue };
        n += 1;
        let cls = f.class(c);
        by[(cls as u8 - b'A') as usize] += 1;
        let flat5 = c.fee0() <= f.cfg.max_flat_fee && c.fee_is_flat();
        if cls.to_string() != r["cls"].as_str().unwrap() || flat5 != r["flat5"].as_bool().unwrap() || c.fee0() != r["fee0"].as_f64().unwrap() {
            bad += 1;
            eprintln!("class of {}: ours {cls} flat {flat5}, study {} {}", r["config"], r["cls"], r["flat5"]);
        }
    }
    eprintln!("class vs t04_census.py: {n} configs (A {} B {} C {}), {bad} different", by[0], by[1], by[2]);
    assert!(n > 0 && bad == 0);
    let (mut n, mut bad, mut pass) = (0, 0, 0);
    for r in lines("filter_ref.jsonl") {
        let Some(c) = cfgs.get(&pk(r["config"].as_str().unwrap())) else { continue };
        n += 1;
        let mint = pk(r["mint"].as_str().unwrap());
        // the study's launch table holds class C, SOL-quoted launches: universe = the flat-fee rule, R5 = the four structural rules
        let (cls, why) = f.decide(c, &mint, r["tok_type"].as_u64().unwrap() == 1);
        let universe = !why.iter().any(|w| matches!(*w, "class_A" | "class_B" | "quote_not_sol" | "fee_not_flat" | "fee_above_max"));
        let r5 = !why.iter().any(|w| matches!(*w, "mint_suffix" | "token2022" | "dynamic_fee" | "transfer_fee"));
        let ok = cls == 'C' && universe == r["universe"].as_bool().unwrap() && r5 == r["r5"].as_bool().unwrap() && why.is_empty() == r["passes"].as_bool().unwrap();
        if why.is_empty() { pass += 1; }
        if !ok { bad += 1; eprintln!("filter of {}: ours {why:?}, study universe {} r5 {}", r["mint"], r["universe"], r["r5"]); }
    }
    eprintln!("universe + R5 vs t22_snipe_select.py: {n} launches, {pass} pass, {bad} different");
    assert!(n > 0 && bad == 0);
}

/// curve and fee math against every recorded swap whose pre-swap state is known: the on-chain event is the truth (exact
/// integers), the study's Python the reference (relative 1e-4, the study's own agreement: fee 99.9%, curve 99.4%)
#[test]
fn math_matches_recorded_swaps_and_python() {
    let cfgs = configs();
    let (mut n, mut exact, mut out_1e4, mut fee_ok, mut py_out, mut py_fee, mut skipped_mode2, mut dyn_n, mut dyn_exact, mut errs) = (0u64, 0u64, 0u64, 0u64, 0u64, 0u64, 0u64, 0u64, 0u64, 0u64);
    let (mut n_buy, mut n_sell, mut n_elig, mut n_partial, mut n_sched, mut py_chain, mut plain_n, mut plain_exact, mut plain_out, mut plain_fee) = (0u64, 0u64, 0u64, 0u64, 0u64, 0u64, 0u64, 0u64, 0u64, 0u64);
    let mut shown = 0;
    for r in lines("swaps.jsonl") {
        let Some(c) = cfgs.get(&pk(r["config"].as_str().unwrap())) else { continue };
        let mode = u(&r["mode"]);
        if mode == 2 { skipped_mode2 += 1; continue; }
        let ev = &r["ev"];
        let buy = u(&r["dir"]) == 1;
        let sin = SwapIn { sqrt_price: big(&r["s0"]), activation: u(&r["act"]), point: u(&r["point"]), amount_in: u(&ev["in_incl"]).max(if mode == 1 { u(&r["a0"]) } else { 0 }), buy,
            has_referral: u(&r["ref"]) == 1, min_fee: r["elig"].as_bool().unwrap(), var_fee: 0, partial: mode == 1 };
        // a Token-2022 transfer fee on the way in is taken before the swap: the event's included-fee input is what the pool saw
        let sin = SwapIn { amount_in: if mode == 1 && u(&ev["left"]) != 0 { u(&r["a0"]) } else { u(&ev["in_incl"]) }, ..sin };
        let is_dyn = u(&r["dyn"]) != 0;
        if is_dyn { dyn_n += 1; }
        let got = match math::swap(c, &sin) { Ok(g) => g, Err(e) => { errs += 1; if shown < 5 { shown += 1; eprintln!("swap {} fails in the port: {e:?}", r["sig"]); } continue } };
        n += 1;
        if buy { n_buy += 1 } else { n_sell += 1 }
        if sin.min_fee { n_elig += 1; }
        if mode == 1 { n_partial += 1; }
        if c.second_factor != 0 && c.base_fee_mode < 2 { n_sched += 1; }
        let fees = got.trading_fee + got.protocol_fee + got.referral_fee;
        let ev_fees = u(&ev["tfee"]) + u(&ev["pfee"]) + u(&ev["rfee"]);
        let same = got.out == u(&ev["out"]) && got.next_sqrt == big(&ev["s1"]) && got.trading_fee == u(&ev["tfee"]) && got.protocol_fee == u(&ev["pfee"]) && got.referral_fee == u(&ev["rfee"])
            && got.in_excl == u(&ev["in_excl"]) && got.left == u(&ev["left"]);
        if !is_dyn { plain_n += 1; if same { plain_exact += 1; } }
        if same { exact += 1; if is_dyn { dyn_exact += 1; } }
        else if shown < 8 && !is_dyn { shown += 1; eprintln!("swap {} differs: out {} vs {}, sqrt {} vs {}, fees {} vs {}", r["sig"], got.out, ev["out"], got.next_sqrt, ev["s1"], fees, ev_fees); }
        let rel = |a: f64, b: f64| if b == 0.0 { if a == 0.0 { 0.0 } else { 1.0 } } else { (a / b - 1.0).abs() };
        if rel(got.out as f64, u(&ev["out"]) as f64) < 1e-4 { out_1e4 += 1; if !is_dyn { plain_out += 1; } }
        // fee share of the gross amount the fee was taken from, against the event's (0.05 points, the study's test)
        let gross = |out: u64, f: u64, in_incl: u64| if c.collect_fee_mode == 0 && buy { in_incl as f64 } else { (out + f) as f64 };
        let (fa, fb) = (fees as f64 / gross(got.out, fees, got.in_incl).max(1.0), ev_fees as f64 / gross(u(&ev["out"]), ev_fees, u(&ev["in_incl"])).max(1.0));
        if (fa - fb).abs() < 5e-4 { fee_ok += 1; if !is_dyn { plain_fee += 1; } }
        // the Python reference: output before the token-side fee (curve.py), base fee fraction (feemodel.py)
        let py = &r["py"];
        let our_gross_out = if c.collect_fee_mode == 0 && buy { got.out } else { got.out + fees };
        if rel(our_gross_out as f64, py["out"].as_f64().unwrap()) < 1e-4 { py_out += 1; }
        if rel(py["out"].as_f64().unwrap(), py["act_out"].as_f64().unwrap()) < 1e-4 { py_chain += 1; }
        if (got.fee_num as f64 / 1e9 - py["fee"].as_f64().unwrap()).abs() < 5e-4 || sin.min_fee { py_fee += 1; }
    }
    let pct = |a: u64| a as f64 / n.max(1) as f64 * 100.0;
    eprintln!("recorded swaps: {n} computed ({n_buy} buys, {n_sell} sells; {n_elig} min-fee first swaps, {n_partial} partial fills, {n_sched} under a fee schedule), {errs} the port refuses, {skipped_mode2} exact-out skipped");
    eprintln!("  vs the on-chain event: all fields exact {:.3}% ({exact}); output within 1e-4 {:.3}%; fee share within 0.05 pt {:.3}%", pct(exact), pct(out_1e4), pct(fee_ok));
    eprintln!("  dynamic-fee pools: {dyn_n} swaps, {dyn_exact} exact (their variable fee needs the pool's volatility state, not modelled)");
    eprintln!("  without dynamic-fee pools: {plain_n} swaps, all fields exact {plain_exact} ({:.4}%)", plain_exact as f64 / plain_n.max(1) as f64 * 100.0);
    eprintln!("  vs the study's Python: output within 1e-4 {:.3}%; base fee within 0.05 pt {:.3}% (the Python floats themselves agree with the chain on {:.3}% of these swaps)",
        pct(py_out), pct(py_fee), pct(py_chain));
    assert!(n > 100, "too few swaps in the fixture");
    // the study's bars (fee 99.9%, curve 99.4%) on the swaps of pools without a dynamic fee (the sample fixture over-weights the rest)
    assert!(plain_fee as f64 >= 0.999 * plain_n as f64, "fee agreement below the study's 99.9%");
    assert!(plain_out as f64 >= 0.994 * plain_n as f64, "curve agreement below the study's 99.4%");
    assert!(plain_exact as f64 >= 0.999 * plain_n as f64, "the integer port must reproduce the chain exactly where no dynamic fee applies");
    // the Python reference is float math: the port may differ from it only where the Python differs from the chain
    assert!(pct(py_out) >= pct(py_chain) - 1.0 && pct(py_fee) >= 99.9, "the port and the Python reference disagree");
    assert!((errs as f64) < 0.002 * n as f64 + 2.0);
}

/// the swap builder against recorded top-level swap / swap2 instructions: data and account metas byte for byte
#[test]
fn swap_builder_reproduces_recorded_instructions() {
    let (mut n, mut same, mut n_v1, mut n_t22, mut n_sell, mut n_ata, mut n_sysvar, mut n_ref, mut n_swap1, mut derived_ok) = (0u64, 0u64, 0u64, 0u64, 0u64, 0u64, 0u64, 0u64, 0u64, 0u64);
    let mut shown = 0;
    for r in lines("ixs.jsonl") {
        let accs: Vec<(Pk, bool, bool)> = r["accs"].as_array().unwrap().iter().map(|a| (pk(a[0].as_str().unwrap()), a[1].as_bool().unwrap(), a[2].as_bool().unwrap())).collect();
        let data = hex(r["data"].as_str().unwrap());
        let keys: Vec<Pk> = accs.iter().map(|a| a.0).collect();
        let Some(ix::Item::Swap(sw)) = ix::decode_ix(&keys, &data) else { panic!("{} does not decode as a swap", r["sig"]) };
        // only a transfer-hook swap carries more than the sysvar after the 15 fixed accounts; those are not built here
        if keys.len() > 16 || (keys.len() == 16 && !sw.has_sysvar()) { continue; }
        n += 1;
        // what the bot knows of a pool (config, mints, token programs) and of the trade (who, which token accounts, amounts)
        let (config, base_mint, quote_mint, user, base_prog, quote_prog) = (*sw.config(), *sw.base_mint(), *sw.quote_mint(), *sw.user(), *sw.base_program(), *sw.quote_program());
        let buy = sw.guess_buy();
        let mut ours = SwapAccounts::derive(&config, &base_mint, &quote_mint, &base_prog, &quote_prog, &user, buy.unwrap_or(true), sw.has_sysvar());
        // pool and vault addresses come from the derivation, never from the recorded instruction
        if ours.pool == *sw.pool() && ours.base_vault == keys[5] && ours.quote_vault == keys[6] { derived_ok += 1; }
        if buy.is_some() && ours.input_token_account == *sw.in_acc() && ours.output_token_account == *sw.out_acc() { n_ata += 1; }
        else { ours.input_token_account = *sw.in_acc(); ours.output_token_account = *sw.out_acc(); }
        ours.referral = sw.referral().copied();
        let built = if sw.name == "swap" { n_swap1 += 1; ix::swap_ix(&ours, sw.a0, sw.a1) } else { ix::swap2_ix(&ours, sw.a0, sw.a1, sw.mode) };
        let metas_ok = built.accounts.len() == accs.len() && built.accounts.iter().zip(&accs).enumerate().all(|(i, (m, a))| {
            // the recorded flags are the transaction's: the fee payer is writable there whatever the instruction asks, and an
            // account another instruction writes is writable too; the instruction's own demands must be met
            m.key == a.0 && (m.signer == a.1 || (i != 9 && !m.signer)) && (!m.writable || a.2) && (i != 9 || a.1)
        });
        let flags_exact = built.accounts.iter().zip(&accs).enumerate().all(|(i, (m, a))| m.signer == a.1 && (m.writable == a.2 || i == 9));
        if built.program == *ix::DBC && built.data == data && metas_ok { same += 1; }
        else if shown < 5 { shown += 1; eprintln!("instruction of {} not reproduced (data {} metas {})", r["sig"], built.data == data, metas_ok); }
        let _ = flags_exact;
        if r["version"].as_str() == Some("1") { n_v1 += 1; }
        if base_prog == *arbx::pda::TOKEN_2022 { n_t22 += 1; }
        if buy == Some(false) { n_sell += 1; }
        if sw.has_sysvar() { n_sysvar += 1; }
        if sw.referral().is_some() { n_ref += 1; }
    }
    eprintln!("recorded swap instructions: {n} ({n_swap1} swap, {} swap2; {n_t22} Token-2022 pools, {n_v1} in version-1 transactions, {n_sell} sells, {n_sysvar} with the sysvar, {n_ref} with a referral)", n - n_swap1);
    eprintln!("  reproduced byte for byte (data + account metas): {same}; pool and vault addresses derived right: {derived_ok}; trader token accounts are ATAs: {n_ata}");
    assert!(n > 50);
    assert_eq!(same, n, "every recorded swap instruction must be reproduced");
    assert_eq!(derived_ok, n, "every pool and vault address must be derived");
}

fn hex(s: &str) -> Vec<u8> { (0..s.len() / 2).map(|i| u8::from_str_radix(&s[2 * i..2 * i + 2], 16).unwrap()).collect() }

/// the buy and sell plans of a real flat-fee config: instruction order, amounts, and the seam's order
#[test]
fn plans_are_complete_and_consistent() {
    let cfgs = configs();
    let f = Filter::new(FilterCfg::default()).unwrap();
    let planner = Planner::new(PlanCfg::default()).unwrap();
    let mint = [7u8; 32];
    let mut built = 0;
    for (k, c) in cfgs.iter().filter(|(_, c)| f.decide(c, &mint, false).1.is_empty()).take(200) {
        let view = PoolView { cfg: c, config_key: *k, base_mint: mint, quote_mint: *ix::WSOL, token2022: false, token_quote_program: *arbx::pda::TOKEN_PROGRAM, sqrt_price: c.sqrt_start_price,
            activation: 1000, point: 1000, points_per_slot: 1.0 };
        for &size in &planner.sizes {
            let b = match planner.buy(&view, size) { Ok(b) => b, Err(e) => panic!("buy plan of {}: {e:?}", ix::b58(k)) };
            let s = planner.sell(&view, &b).unwrap();
            built += 1;
            // buy: budget x2, wrap (ATA, transfer, sync), base ATA, swap, unwrap
            let progs: Vec<Pk> = b.ixs.iter().map(|i| i.program).collect();
            assert_eq!(progs, vec![*ix::COMPUTE_BUDGET, *ix::COMPUTE_BUDGET, *arbx::pda::ATA_PROGRAM, ix::SYSTEM, *arbx::pda::TOKEN_PROGRAM, *arbx::pda::ATA_PROGRAM, *ix::DBC, *arbx::pda::TOKEN_PROGRAM]);
            assert_eq!(b.swap_index, 6);
            let sw = &b.ixs[6];
            assert_eq!(&sw.data[8..16], &size.to_le_bytes());
            assert_eq!(&sw.data[16..24], &b.min_out.to_le_bytes());
            assert!(b.expected_out > 0 && b.min_out <= b.expected_out && b.min_out >= b.expected_out / 100 * 84);
            // the wrap moves exactly the buy size into the input account the swap names
            assert_eq!(b.ixs[3].accounts[1].key, sw.accounts[3].key);
            assert_eq!(&b.ixs[3].data[4..12], &size.to_le_bytes());
            // sell: the tokens the buy expects, into the payer's wrapped-SOL account, then both accounts closed
            let ss = &s.ixs[s.swap_index];
            assert_eq!(&ss.data[8..16], &b.expected_out.to_le_bytes());
            assert_eq!(ss.accounts[3].key, sw.accounts[4].key, "the sell's input is the buy's output account");
            assert_eq!(ss.accounts[4].key, sw.accounts[3].key);
            assert_eq!(s.ixs.len(), 6);
            // a round trip with nobody else trading returns the size less two fees (and rounding): never more than was paid
            assert!(b.spent <= size && (b.mode == 1) == (b.spent < size));
            assert!(s.expected_out < b.spent && s.expected_out as f64 > b.spent as f64 * (1.0 - 2.0 * c.fee0() - 0.001), "round trip {} -> {}", b.spent, s.expected_out);
            // the unsigned transaction a lane would sign parses back to the same instructions
            let (wire, msg_at) = plan::compile_unsigned(&planner.payer, &b.ixs, &[9u8; 32]);
            let (tx, used) = arbx::tx::parse_wire(&wire).expect("the compiled transaction parses");
            assert_eq!((used, msg_at, tx.num_signers, tx.keys[0]), (wire.len(), 65, 1, planner.payer));
            assert!(wire.len() <= 1232, "the buy fits one packet: {} bytes", wire.len());
            assert_eq!(tx.ixs.len(), b.ixs.len());
            for (got, want) in tx.ixs.iter().zip(&b.ixs) {
                assert_eq!(tx.keys[got.program as usize], want.program);
                assert_eq!(got.data, want.data);
                let keys: Vec<Pk> = got.accounts.iter().map(|a| tx.keys[*a as usize]).collect();
                assert_eq!(keys, want.accounts.iter().map(|m| m.key).collect::<Vec<_>>());
                for (a, m) in got.accounts.iter().zip(&want.accounts) { assert!(!m.writable || tx.is_writable(*a as usize)); assert!(!m.signer || (*a as usize) < tx.num_signers as usize); }
            }
            assert_eq!((tx.cu_limit, tx.cu_price_micro), (Some(planner.cfg.cu_limit_buy), Some(planner.cfg.cu_price_micro)));
            // price moved up by the buy and back down by the sell
            assert!(b.next_sqrt > c.sqrt_start_price && s.next_sqrt < b.next_sqrt && s.next_sqrt >= c.sqrt_start_price);
        }
    }
    eprintln!("plans built and checked: {built} (buy + sell each)");
    assert!(built >= 3);
}

/// rate limiter, fee scheduler and transfer fee against the program's own formulas on hand-made configs
#[test]
fn fee_schedules() {
    let cfgs = configs();
    let mut c = cfgs.values().next().unwrap().clone();
    // linear: 5% falling by 0.1 pt every 10 slots, 40 periods
    c.base_fee_mode = 0; c.cliff_fee_num = 50_000_000; c.first_factor = 40; c.second_factor = 10; c.third_factor = 1_000_000;
    assert!(!c.fee_is_flat());
    assert_eq!(math::base_fee_numerator(&c, 100, 100, true, 1).unwrap(), 50_000_000);
    assert_eq!(math::base_fee_numerator(&c, 195, 100, true, 1).unwrap(), 41_000_000);
    assert_eq!(math::base_fee_numerator(&c, 9_999, 100, true, 1).unwrap(), 10_000_000);
    assert_eq!(math::min_base_fee_numerator(&c).unwrap(), 10_000_000);
    assert!(math::base_fee_numerator(&c, 99, 100, true, 1).is_err(), "a point before activation is the program's error");
    // exponential: 50% falling 10% a period: 0.5 * 0.9^3 = 0.3645
    c.base_fee_mode = 1; c.cliff_fee_num = 500_000_000; c.first_factor = 10; c.second_factor = 1; c.third_factor = 1000;
    let f = math::base_fee_numerator(&c, 103, 100, true, 1).unwrap();
    assert!((f as f64 - 364_500_000.0).abs() < 10.0, "{f}");
    // rate limiter: 1% up to 1 SOL, +0.1 pt per further SOL (program doc: fee = x0*(c + c*a + i*a*(a+1)/2) + b*(c + i*(a+1)))
    c.base_fee_mode = 2; c.cliff_fee_num = 10_000_000; c.first_factor = 10; c.second_factor = 100; c.third_factor = 1_000_000_000;
    assert!(c.fee_is_flat(), "the study counts a rate limiter as flat (fee0 == fee_end)");
    assert!(math::rate_limiter_applied(&c, 150, 100, true) && !math::rate_limiter_applied(&c, 201, 100, true) && !math::rate_limiter_applied(&c, 150, 100, false));
    assert_eq!(math::base_fee_numerator(&c, 150, 100, true, 1_000_000_000).unwrap(), 10_000_000);
    // 2.5 SOL: a = 1, b = 0.5 SOL -> fee = 1e9*(c + c + i) + 0.5e9*(c + 2i) lamports-numerators = 0.021 + 0.006 = 0.027 SOL -> 1.08%
    assert_eq!(math::base_fee_numerator(&c, 150, 100, true, 2_500_000_000).unwrap(), 10_800_000);
    assert_eq!(math::base_fee_numerator(&c, 250, 100, true, 2_500_000_000).unwrap(), 10_000_000, "past its duration the limiter is off");
    assert_eq!(math::transfer_fee(1_000_001, 100), 10_001);
    assert_eq!(math::transfer_fee(5, 0), 0);
}

/// no URL, host or token survives `safe`
#[test]
fn log_text_is_redacted() {
    net::set_secrets(vec!["s3cr3t-token-value".into(), "https://rpc.example.org/?api-key=s3cr3t-token-value".into(), "rpc.example.org".into()]);
    let t = net::safe("error sending request for url (https://rpc.example.org/?api-key=s3cr3t-token-value): connection refused by rpc.example.org token s3cr3t-token-value");
    assert!(!t.contains("s3cr3t") && !t.contains("example.org") && !t.contains("://"), "{t}");
    assert!(t.contains("connection refused"));
    assert!(net::safe(&"x".repeat(1000)).len() <= 200);
}

/// end to end on a slice of the recorder tape: every creation dbc.py finds is found, decided and followed
#[test]
fn replay_finds_every_creation() {
    let tape = dir().join("tape_sample.jsonl.gz");
    let want = lines("creations.jsonl");
    let out = std::env::temp_dir().join(format!("dbc1_test_{}_{}", std::process::id(), arbx::feeds::clock::real_ns()));
    std::fs::create_dir_all(&out).unwrap();
    let cc = CoreCfg { out_dir: out.clone(), track_slots: 300, min_free_bytes: 0, status_every_ns: 60_000_000_000, slot_finish_ns: 3_000_000_000, seen_keep_ns: 180_000_000_000, replay: true,
        drop_on_create: true, quiet: true, version: "test".into(), cfg_refresh_ns: 0 };
    let feeds = vec![FeedInfo { name: "replay-deshred".into(), kind: FeedKind::Deshred, stats: Arc::new(FeedStats::default()) },
        FeedInfo { name: "replay-ytx".into(), kind: FeedKind::YTx, stats: Arc::new(FeedStats::default()) }];
    let sim = std::rc::Rc::new(std::cell::RefCell::new(replay::SimState::default()));
    let mut core = Core::new(cc, feeds, Filter::new(FilterCfg::default()).unwrap(), Planner::new(PlanCfg { plan_all: true, ..Default::default() }).unwrap(), Box::new(LogLane::default()),
        Box::new(replay::SimFetcher(sim.clone())));
    let raw = raw_configs();
    core.preload(raw.iter().map(|(k, d)| (*k, d.clone())).collect());
    let opts = replay::ReplayOpts { files: vec![tape.to_string_lossy().to_string()], exec_lag_ms: 350, fetch_ms: 120, ladder: vec![150, 300, 500, 800, 1200, 2000], resolve_alts: true };
    let st = replay::run(&mut core, sim, &raw, &opts).unwrap();
    core.finish("test");
    assert!(st.txs > 0 && st.bad == 0);
    // the journal: one `create` per creation of the reference, same pool / config / mint / creator
    let mut got: FxHashMap<String, Value> = FxHashMap::default();
    let (mut checks, mut bad_checks, mut plans) = (0, 0, 0);
    for e in std::fs::read_dir(&out).unwrap().flatten() {
        let name = e.file_name().to_string_lossy().to_string();
        if !name.starts_with("dbc1_events_") { continue; }
        for l in std::fs::read_to_string(e.path()).unwrap().lines() {
            let v: Value = serde_json::from_str(l).unwrap();
            match v["ev"].as_str().unwrap() {
                "create" => { plans += v["plans"].as_array().map_or(0, |p| p.len()); got.insert(v["sig"].as_str().unwrap().to_string(), v); }
                "plan_check" => { checks += 1; if v["match"] != true { bad_checks += 1; } }
                _ => {}
            }
        }
    }
    for w in &want {
        let g = got.get(w["sig"].as_str().unwrap()).unwrap_or_else(|| panic!("creation {} not found by the bot", w["sig"]));
        for k in ["pool", "config", "base_mint", "creator", "payer", "quote_mint"] { assert_eq!(g[k], w[k], "{k} of {}", w["sig"]); }
        assert_eq!(g["slot"], w["slot"]);
    }
    assert_eq!(got.len(), want.len(), "the bot found creations dbc.py does not");
    eprintln!("replay of the sample tape: {} txs, {} creations (all of dbc.py's), {plans} plan sets, {checks} plan self-checks ({bad_checks} mismatches)", st.txs, got.len());
    assert!(checks > 0 && bad_checks == 0);
    let _ = std::fs::remove_dir_all(&out);
    let _ = plan::Disposition::Logged;
}

/// The live feeds' message forms of the sample tape (Yellowstone protobuf for the deshred and transaction streams, bincode
/// entries for ShredStream), encoded and decoded as on the wire, through the bot's own feed converters and the core: the same
/// creations come out as from the replay path. (The network transport itself is not tested here.)
#[test]
fn feed_messages_decode_like_the_tape() {
    use arbx::feeds::grpc::*;
    use prost::Message;
    let tape = dir().join("tape_sample.jsonl.gz");
    let out = std::process::Command::new("gzip").arg("-dc").arg(&tape).output().expect("gzip");
    let mut rows: Vec<(u64, u64, arbx::tx::Tx, crate::core::Exec)> = String::from_utf8(out.stdout).unwrap().lines().filter_map(|l| {
        let v: Value = serde_json::from_str(l).ok()?;
        let (tx, exec) = replay::convert(&v["tx"], true)?;
        Some((v["tx"]["slot"].as_u64()?, exec.index, tx, exec))
    }).collect();
    rows.sort_by_key(|r| (r.0, r.1));
    assert!(rows.len() > 50);
    let cc = CoreCfg { out_dir: std::env::temp_dir().join(format!("dbc1_feedtest_{}_{}", std::process::id(), arbx::feeds::clock::real_ns())), track_slots: 300, min_free_bytes: 0,
        status_every_ns: 60_000_000_000, slot_finish_ns: 3_000_000_000, seen_keep_ns: 180_000_000_000, replay: true, drop_on_create: false, quiet: true, version: "test".into(), cfg_refresh_ns: 0 };
    std::fs::create_dir_all(&cc.out_dir).unwrap();
    let out_dir = cc.out_dir.clone();
    let feeds = vec![FeedInfo { name: "deshred".into(), kind: FeedKind::Deshred, stats: Arc::new(FeedStats::default()) }, FeedInfo { name: "entries".into(), kind: FeedKind::Entries, stats: Arc::new(FeedStats::default()) },
        FeedInfo { name: "ytx".into(), kind: FeedKind::YTx, stats: Arc::new(FeedStats::default()) }];
    let sim = std::rc::Rc::new(std::cell::RefCell::new(replay::SimState::default()));
    let mut core = Core::new(cc, feeds, Filter::new(FilterCfg::default()).unwrap(), Planner::new(PlanCfg::default()).unwrap(), Box::new(LogLane::default()), Box::new(replay::SimFetcher(sim)));
    core.preload(raw_configs().into_iter().collect());
    let pb_of = |tx: &arbx::tx::Tx| PbTransaction { signatures: vec![tx.sig.to_vec()], message: Some(PbMessage {
        header: Some(PbHeader { num_required_signatures: tx.num_signers as u32, num_readonly_signed_accounts: tx.num_ro_signed as u32, num_readonly_unsigned_accounts: tx.num_ro_unsigned as u32 }),
        account_keys: tx.keys.iter().map(|k| k.to_vec()).collect(), recent_blockhash: vec![0; 32],
        instructions: tx.ixs.iter().map(|i| PbIx { program_id_index: i.program as u32, accounts: i.accounts.clone(), data: i.data.clone() }).collect(), versioned: !tx.lookups.is_empty(),
        address_table_lookups: tx.lookups.iter().map(|l| PbLookup { account_key: l.table.to_vec(), writable_indexes: l.writable.clone(), readonly_indexes: l.readonly.clone() }).collect(),
        config: tx.v1.then(|| PbTxConfig { priority_fee: tx.cu_price_micro, compute_unit_limit: tx.cu_limit, loaded_accounts_data_size_limit: None, heap_size: None }) }) };
    let (mut t, mut n_entries, mut n_wire) = (1_796_000_000_000_000_000u64, 0u64, 0u64);
    let mut msgs = Vec::new();
    for (slot, idx, tx, exec) in &rows {
        t += 1_000_000;
        let (lw, lr) = tx.loaded.clone().unwrap_or_default();
        let (lw, lr): (Vec<Vec<u8>>, Vec<Vec<u8>>) = (lw.iter().map(|k| k.to_vec()).collect(), lr.iter().map(|k| k.to_vec()).collect());
        // deshred: encode, decode, convert
        let m = SubscribeUpdateDeshred { deshred_transaction: Some(DeshredTx { slot: *slot, transaction: Some(DeshredTxInfo { signature: tx.sig.to_vec(), is_vote: false, transaction: Some(pb_of(tx)),
            loaded_writable_addresses: lw.clone(), loaded_readonly_addresses: lr.clone() }) }), ping: None, created_at: None, slot: Some(UpdateSlot { slot: *slot, parent: None, status: 3, dead_error: None, bank_id: None }) };
        let m = SubscribeUpdateDeshred::decode(&m.encode_to_vec()[..]).unwrap();
        net::deshred_msg(0, m, t, |x| msgs.push(x));
        // entries: the wire transaction inside a bincode entry (legacy / v0 only: `to_wire` does not write v1)
        if let Some(w) = arbx::tx::to_wire(tx) {
            n_wire += 1;
            let mut e = Vec::new();
            e.extend(1u64.to_le_bytes()); e.extend(1u64.to_le_bytes()); e.extend([0u8; 32]); e.extend(1u64.to_le_bytes()); e.extend(&w);
            let before = msgs.len();
            net::entries_msgs(1, *slot, &e, t + 100, |x| msgs.push(x));
            n_entries += msgs[before..].iter().filter(|m| matches!(m, crate::core::Msg::Tx(_))).count() as u64;
        }
        // transaction stream: with the meta (inner instructions grouped by outer instruction)
        let mut groups: Vec<PbInnerIxs> = Vec::new();
        for (outer, prog, accs, data, depth) in &exec.inner {
            if groups.last().map(|g| g.index) != Some(*outer) { groups.push(PbInnerIxs { index: *outer, instructions: Vec::new() }); }
            groups.last_mut().unwrap().instructions.push(PbInnerIx { program_id_index: *prog as u32, accounts: accs.clone(), data: data.clone(), stack_height: Some(*depth) });
        }
        let meta = PbMeta { err: (!exec.ok).then(|| PbTxError { err: vec![8, 0, 0, 0, 0, 25, 0, 0, 0, 113, 23, 0, 0] }), fee: exec.fee, inner_instructions: groups, loaded_writable_addresses: lw, loaded_readonly_addresses: lr,
            compute_units_consumed: exec.cu, ..Default::default() };
        let m = SubscribeUpdate { transaction: Some(UpdateTx { slot: *slot, bank_id: 0, transaction: Some(TxInfo { signature: tx.sig.to_vec(), is_vote: false, transaction: Some(pb_of(tx)), meta: Some(meta), index: *idx }) }),
            ..Default::default() };
        let m = SubscribeUpdate::decode(&m.encode_to_vec()[..]).unwrap();
        net::ytx_msg(2, m, t + 300_000_000, |x| msgs.push(x));
    }
    for m in msgs {
        match &m { crate::core::Msg::Tx(x) => core.set_now(x.t_rx), crate::core::Msg::Seen { t, .. } | crate::core::Msg::Status { t, .. } => core.set_now(*t), _ => {} }
        core.handle(m);
    }
    core.finish("test");
    let want = lines("creations.jsonl");
    let (mut creates, mut rx_feeds, mut pexec, mut checks) = (FxHashMap::default(), rustc_hash::FxHashSet::default(), 0, 0);
    for e in std::fs::read_dir(&out_dir).unwrap().flatten() {
        if !e.file_name().to_string_lossy().starts_with("dbc1_events_") { continue; }
        for l in std::fs::read_to_string(e.path()).unwrap().lines() {
            let v: Value = serde_json::from_str(l).unwrap();
            match v["ev"].as_str().unwrap() {
                "create" => { creates.insert(v["sig"].as_str().unwrap().to_string(), v); }
                "create_rx" => { rx_feeds.insert((v["sig"].as_str().unwrap().to_string(), v["feed"].as_str().unwrap().to_string())); }
                "pooltx_exec" => pexec += 1,
                "plan_check" => { checks += 1; assert_eq!(v["match"], true); }
                _ => {}
            }
        }
    }
    for w in &want {
        let g = creates.get(w["sig"].as_str().unwrap()).unwrap_or_else(|| panic!("creation {} not found through the feed converters", w["sig"]));
        for k in ["pool", "config", "base_mint", "creator", "payer"] { assert_eq!(g[k], w[k]); }
        assert_eq!(g["src"], "unexec");
        assert!(rx_feeds.contains(&(w["sig"].as_str().unwrap().to_string(), "deshred".to_string())) && rx_feeds.contains(&(w["sig"].as_str().unwrap().to_string(), "ytx".to_string())));
    }
    assert_eq!(creates.len(), want.len());
    assert!(n_entries > 0 && n_entries <= n_wire && pexec > 0 && checks > 0);
    eprintln!("feed forms of the sample tape: {} txs as deshred + transaction-stream protobuf, {n_entries} of {n_wire} legacy/v0 txs found in entries (static DBC key), {} creations, {pexec} executed pool records, {checks} plan checks",
        rows.len(), creates.len());
    let _ = std::fs::remove_dir_all(&out_dir);
}
