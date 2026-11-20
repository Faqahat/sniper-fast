// =====================================================================================================================
// dip55 MH1 LIVE: the trade instructions on a Mayhem curve (pure; tested byte for byte against LANDED transactions of the two
// Mayhem bots FMN9nz2f / 8qtTJ6UP and of ordinary wallets: testdata/mh1/live_txs, fetched 11-20 by ops/strategies/mh1/mh1_fetch_txs.py).
//
// MEASURED on those transactions: a Mayhem token is bought and sold with the SAME two pump instructions every other token takes:
// `buy_exact_quote_in_v3` (e1f7501ed5b38488) and `sell_v3` (1c92de7726c469d5), 17 accounts each, in the order snipe_build::buy_ix /
// sell_ix already build. Nothing of the Mayhem program is passed. What differs between senders:
//   * account 13 (writable): ONE OF pump's fee / buyback pool accounts. Eight different ones were seen on the same tokens, the
//     engine's default (A7hAgC...) among them, used by ordinary wallets on Mayhem tokens. Any of them is accepted.
//   * the buy's data: 24 bytes (the bots) or 25 (a trailing 0: wallets and the engine). Both land.
//   * account 9 (the trader's token account of the mint): the bots (and three ordinary wallets of the fixture) pass a token account of
//     their own that is NOT the associated one (created with a seed in the same transaction, closed after the sell); the engine passes
//     the wallet's associated Token-2022 account, as wallet FAuZXU does (identical to the engine in all 17 accounts). Account 10 (WSOL)
//     is the associated one for every sender.
// No creator account is needed, so a token the engine never followed needs nothing but its mint: no RPC, no create record.
// =====================================================================================================================
use crate::build::Ix;
use crate::snipe::Launch;
use crate::snipe_build;
use crate::tx::Pk;

/// the trade accounts of a Mayhem token from its mint alone (bonding curve and its token account derived; account 13 = the default pool)
pub fn launch_of(mint: Pk) -> Launch {
    let mut l = snipe_build::launch_from_target(mint, mint);
    l.is_mayhem = true;
    l
}
/// the buy (the engine's own v3 buy)
pub fn buy_ix(user: Pk, mint: Pk, spend: u64, min_out: u64) -> Ix { snipe_build::buy_ix(user, &launch_of(mint), spend, min_out, true) }
/// the sell (the engine's own v3 sell)
pub fn sell_ix(user: Pk, mint: Pk, amount: u64, min_sol: u64) -> Ix { snipe_build::sell_ix(user, &launch_of(mint), amount, min_sol) }

/// THE SIZE of a try: `size` capped at `frac` (0.6) x the virtual SOL of the limit state (the pool as it stands right after the dump the
/// try waits for: 8qt's cap), never under `floor` (0.01 SOL). `v_ref`: the slot-start virtual SOL, `limit`: the price limit (0.7)
pub fn size_capped(size: u64, v_ref: f64, limit: f64, frac: f64, floor: u64) -> u64 {
    let v_limit = v_ref * limit.sqrt();
    let cap = (frac * v_limit).max(0.0) as u64;
    size.min(cap).max(floor.min(size))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tx::{b58, pk};

    /// every pump instruction of the fetched transactions: (file, signer, accounts with (key, signer, writable) as the MESSAGE flags them, data, ok)
    #[allow(clippy::type_complexity)]
    fn landed() -> Vec<(String, Pk, Vec<(Pk, bool, bool)>, Vec<u8>, bool)> {
        let dir = format!("{}/testdata/mh1/live_txs", env!("CARGO_MANIFEST_DIR"));
        let mut out = Vec::new();
        let mut files: Vec<_> = std::fs::read_dir(&dir).unwrap().filter_map(|e| e.ok()).map(|e| e.path()).filter(|p| p.extension().is_some_and(|x| x == "json")).collect();
        files.sort();
        for f in files {
            let t: serde_json::Value = serde_json::from_slice(&std::fs::read(&f).unwrap()).unwrap();
            let m = &t["transaction"]["message"];
            let keys: Vec<Pk> = m["accountKeys"].as_array().unwrap().iter().map(|k| pk(k.as_str().unwrap())).collect();
            let (ns, nrs, nru) = (m["header"]["numRequiredSignatures"].as_u64().unwrap() as usize, m["header"]["numReadonlySignedAccounts"].as_u64().unwrap() as usize, m["header"]["numReadonlyUnsignedAccounts"].as_u64().unwrap() as usize);
            let flags = |i: usize| (i < ns, if i < ns { i < ns - nrs } else { i < keys.len() - nru });
            for ix in m["instructions"].as_array().unwrap() {
                if keys[ix["programIdIndex"].as_u64().unwrap() as usize] != *crate::snipe::PUMP { continue; }
                let accs: Vec<(Pk, bool, bool)> = ix["accounts"].as_array().unwrap().iter().map(|a| { let i = a.as_u64().unwrap() as usize; let (s, w) = flags(i); (keys[i], s, w) }).collect();
                let data = bs58::decode(ix["data"].as_str().unwrap()).into_vec().unwrap();
                out.push((f.file_name().unwrap().to_string_lossy()[..12].to_string(), keys[0], accs, data, t["meta"]["err"].is_null()));
            }
        }
        out
    }

    /// THE BUILDERS AGAINST LANDED TRANSACTIONS: for every buy and sell on a Mayhem token in the fixture, the engine's instruction for the
    /// same wallet, mint and amounts has the same 17 accounts in the same order with the same signer / writable flags and the same data
    /// (the trader's own token account at 9 and the pool account at 13 are the two places a sender chooses)
    #[test]
    fn builders_match_landed_mayhem_trades() {
        let txs = landed();
        let (mut buys, mut sells, mut exact, mut own9) = (0, 0, 0, 0);
        let mut pools = std::collections::BTreeSet::new();
        for (f, signer, accs, data, _ok) in &txs {
            assert_eq!(accs.len(), 17, "{f}: a pump trade instruction has 17 accounts");
            let (user, mint) = (accs[8].0, accs[1].0);
            assert_eq!(user, *signer, "{f}: account 8 is the signer");
            let buy = data[..8] == snipe_build::BUY_EXACT_QUOTE_IN_V3_DISC;
            assert!(buy || data[..8] == snipe_build::SELL_V3_DISC, "{f}: an instruction the engine does not build: {:02x?}", &data[..8]);
            let a = u64::from_le_bytes(data[8..16].try_into().unwrap());
            let b = u64::from_le_bytes(data[16..24].try_into().unwrap());
            let mut l = launch_of(mint);
            l.buyback_fee_recipient = accs[13].0;
            pools.insert(b58(&accs[13].0));
            let ix = if buy { buys += 1; snipe_build::buy_ix(user, &l, a, b, true) } else { sells += 1; snipe_build::sell_ix(user, &l, a, b) };
            // the data: the sell's 24 bytes exactly; the buy's 24 bytes + the engine's trailing 0 (the wallets' 25-byte form; the bots send 24)
            assert_eq!(&ix.data[..24], &data[..24], "{f}: discriminator and the two amounts");
            if buy { assert_eq!(ix.data.len(), 25); assert_eq!(ix.data[24], 0); if data.len() == 25 { assert_eq!(ix.data, *data, "{f}"); } } else { assert_eq!(ix.data, *data, "{f}: the sell's data"); }
            assert_eq!(ix.program, *crate::snipe::PUMP);
            let mut same = true;
            for (i, (m, x)) in ix.accounts.iter().zip(accs).enumerate() {
                // the trader's own token account (9): the engine's is the associated one; a bot may pass an account of its own
                if i == 9 && m.key != x.0 { same = false; own9 += 1; assert!(m.writable && x.2, "{f}: account 9 is writable either way"); continue; }
                assert_eq!(b58(&m.key), b58(&x.0), "{f}: account {i}");
                assert_eq!(m.signer, x.1, "{f}: account {i} signer flag");
                // the message's flags are the union over the tx's instructions: an account the engine marks writable must be writable there;
                // one it marks read-only may be writable in the message only because ANOTHER instruction writes it (the mint in an ATA create never is)
                if m.writable { assert!(x.2, "{f}: account {i} must be writable"); }
                else if x.2 { assert!(i == 1 || i == 2, "{f}: account {i} is writable in the landed tx, read-only in ours"); }
            }
            exact += same as usize;
        }
        eprintln!("mh1_ix: {buys} landed buys and {sells} landed sells on Mayhem tokens checked; {exact} identical in all 17 accounts, {own9} with the sender's own token account at 9; pool accounts seen at 13: {}", pools.len());
        assert!(buys >= 5 && sells >= 10 && exact >= 4 && exact + own9 == buys + sells, "the fixture holds bot and wallet trades: {buys} buys, {sells} sells, {exact} exact");
        assert!(pools.contains(&b58(&crate::snipe::DEFAULT_BUYBACK)), "the engine's default pool account is one of those in use on Mayhem tokens");
        assert!(pools.len() >= 4);
    }

    #[test]
    fn launch_and_size() {
        let mint = pk("8xYYTEBm166hhMGqfWXkmURVdxBWfioLZYijW6NSpump");
        let l = launch_of(mint);
        assert!(l.is_mayhem && l.is_create_v2);
        assert_eq!(b58(&l.bonding_curve), "Bp7SPjNizmCLF3AfHS3DetDy1Mq47HFe3fdwND8cFn24", "the curve read on chain 11-20 (mh1_sim.py)");
        assert_eq!(l.buyback_fee_recipient, *crate::snipe::DEFAULT_BUYBACK);
        assert_eq!(buy_ix([7; 32], mint, 57_000_000, 123).accounts.len(), 17);
        assert_eq!(sell_ix([7; 32], mint, 5, 0).data.len(), 24);
        // the size: 0.057 SOL stays below 0.6 x the limit state's pool down to a pool of 0.1135 SOL; under it the cap, never under the floor
        let s = 57_000_000u64;
        assert_eq!(size_capped(s, 2.0e9, 0.7, 0.6, 10_000_000), s);
        assert_eq!(size_capped(s, 0.15e9, 0.7, 0.6, 10_000_000), s, "the rule's smallest pool (0.15 SOL): 0.6 x 0.1255 = 0.0753 SOL > 0.057");
        assert_eq!(size_capped(1_000_000_000, 2.0e9, 0.7, 0.6, 10_000_000), 1_000_000_000, "1 SOL into a 2 SOL pool: under the cap 0.6 x 1.673 = 1.004 SOL");
        assert_eq!(size_capped(2_000_000_000, 2.0e9, 0.7, 0.6, 10_000_000), (0.6 * 2.0e9 * 0.7f64.sqrt()) as u64, "2 SOL into a 2 SOL pool: capped at 0.6 x 1.673");
        assert_eq!(size_capped(s, 0.01e9, 0.7, 0.6, 10_000_000), 10_000_000, "the floor");
        assert_eq!(size_capped(5_000_000, 0.01e9, 0.7, 0.6, 10_000_000), 5_000_000, "a size under the floor is never raised");
    }
}
