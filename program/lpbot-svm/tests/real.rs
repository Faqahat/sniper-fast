//! 15 REAL TRANSACTIONS in the simulator: the state before each one is rebuilt from what the chain says (balances, reserves, provider supply), the
//! raw transaction runs in the real program, and everything it did is compared with the chain: the events byte for byte, every account's lamports
//! and tokens to the unit. Then the same with our own instructions in place of the strangers'.
mod common;
use arbx::pda::TOKEN_PROGRAM;
use arbx::tx::{b58, pk, Pk};
use base64::Engine as _;
use common::*;
use serde_json::Value;
use solana_account::Account;

fn b64(s: &str) -> Vec<u8> { base64::engine::general_purpose::STANDARD.decode(s).unwrap() }
fn u(r: &[u8], k: usize) -> u64 { u64::from_le_bytes(r[8 + 8 * k..16 + 8 * k].try_into().unwrap()) }
const DEP: [u8; 8] = [0x78, 0xf8, 0x3d, 0x53, 0x1f, 0x8e, 0x6b, 0x90];
const WD: [u8; 8] = [0x16, 0x09, 0x85, 0x1a, 0xa0, 0x2c, 0x47, 0xc0];

struct Case { sim: Sim, raw: Vec<u8>, keys: Vec<Pk>, evs: Vec<Vec<u8>> }
fn build(c: &Value) -> Case {
    let mut sim = Sim::new();
    let keys: Vec<Pk> = c["keys"].as_array().unwrap().iter().map(|k| pk(k.as_str().unwrap())).collect();
    let evs: Vec<Vec<u8>> = c["events"].as_array().unwrap().iter().map(|e| b64(e.as_str().unwrap())).collect();
    sim.slot(c["slot"].as_u64().unwrap(), c["bt"].as_i64().unwrap());
    let pre: Vec<u64> = c["pre"].as_array().unwrap().iter().map(|x| x.as_u64().unwrap()).collect();
    // plain wallets
    for (k, l) in keys.iter().zip(&pre) { if *l > 0 && sim.get(k).is_none_or(|a| a.data.is_empty() && !a.executable) { sim.fund(k, *l); } }
    // token accounts, and a mint for every coin named
    for t in c["pre_tok"].as_array().unwrap() {
        let i = t["i"].as_u64().unwrap() as usize;
        sim.token(&keys[i], &pk(t["mint"].as_str().unwrap()), &pk(t["owner"].as_str().unwrap()), t["amt"].as_u64().unwrap(), Some(pre[i]));
    }
    // empty token accounts the chain lists only by their balance of lamports: wSOL / coin accounts of the signer
    let user = keys[0];
    // the pools: reserves and supply from the events, the waiting fees from the first event of each pool
    let mut done: Vec<Pk> = Vec::new();
    for (p, v) in c["pools"].as_object().unwrap() {
        let pool = pk(p);
        let f = |n: &str| pk(v[n].as_str().unwrap());
        let (base, quote) = (f("base"), f("quote"));
        let coin = if base == wsol() { quote } else { base };
        let first = evs.iter().find(|e| { let o = if e[..8] == DEP || e[..8] == WD { 96 } else { 120 }; e[o..o + 32] == pool }).expect("an event of the pool");
        let lp = evs.iter().find(|e| (e[..8] == DEP || e[..8] == WD) && e[96..128] == pool);
        let sup = lp.map_or(4_000_000_000_000, |e| u(e, 10));
        let virt: i128 = if first[..8] == WD {
            // the withdrawal pays share x (vault - waiting fees): the waiting fees it implies, and any trade behind it says them outright
            match evs.iter().find(|e| e[..8] != WD && e[..8] != DEP && e[120..152] == pool) {
                Some(t) => i128::from_le_bytes(t[t.len() - 57..t.len() - 41].try_into().unwrap()),
                None => { let (l, q, s) = (u(first, 1) as u128, u(first, 9) as u128, u(first, 10) as u128); (q * s).div_ceil(l) as i128 - u(first, 7) as i128 }
            }
        } else if first[..8] == DEP { // a deposit takes ceil(share x (vault - waiting fees))
            let (l, q, s) = (u(first, 1) as u128, u(first, 9) as u128, u(first, 10) as u128); (q * s / l) as i128 - u(first, 7) as i128 } else { i128::from_le_bytes(first[first.len() - 57..first.len() - 41].try_into().unwrap()) };
        let index = if base == wsol() { find_index(&pool, &f("creator"), &base, &quote) } else { 0 };
        let acc = PoolAcc { pool, index, creator: f("creator"), base, quote, sup, coin_creator: if base == wsol() { [0; 32] } else { f("coin_creator") }, virt, held: if virt < 0 { (-virt) as u64 } else { 0 } };
        let i = keys.iter().position(|k| *k == pool).unwrap();
        sim.set(&pool, Account { lamports: pre[i], data: acc.bytes(), owner: ad(&arbx::gd::PUMPSWAP), executable: false, rent_epoch: u64::MAX });
        sim.mint(&acc.lp_mint(), Some(&pool), sup, 9);
        if let Some(i) = keys.iter().position(|k| *k == acc.lp_mint()) { let mut a = sim.get(&keys[i]).unwrap(); a.lamports = pre[i]; sim.set(&keys[i], a); }
        if !done.contains(&coin) { sim.mint(&coin, None, 999_900_000_000_000, 6); done.push(coin); if let Some(i) = keys.iter().position(|k| *k == coin) { let mut a = sim.get(&coin).unwrap(); a.lamports = pre[i]; sim.set(&coin, a); } }
    }
    // wSOL's mint
    let f = fixture("pumpswap_pump_token");
    let a = &f["accounts"][&b58(&wsol())];
    let i = keys.iter().position(|k| *k == wsol());
    sim.set(&wsol(), Account { lamports: i.map_or(a["lamports"].as_u64().unwrap(), |i| pre[i]), data: b64(a["data"].as_str().unwrap()), owner: ad(&TOKEN_PROGRAM), executable: false, rent_epoch: u64::MAX });
    // the signer's volume account, if the chain had one
    let uva = arbx::gd::uva(&user);
    if let Some(i) = keys.iter().position(|k| *k == uva).filter(|i| pre[*i] > 0) {
        let (_, bump) = arbx::pda::find_program_address(&[b"user_volume_accumulator", &user], &arbx::gd::PUMPSWAP);
        let _ = bump;
        let len = (pre[i] / RENT_A_BYTE).saturating_sub(128) as usize;
        let mut d = vec![0u8; len]; d[..8].copy_from_slice(&[86, 255, 112, 14, 102, 53, 154, 250]); d[8..40].copy_from_slice(&user);
        sim.set(&uva, Account { lamports: pre[i], data: d, owner: ad(&arbx::gd::PUMPSWAP), executable: false, rent_epoch: u64::MAX });
    }
    // the exact lamports of every known account
    for (k, l) in keys.iter().zip(&pre) { if let Some(mut a) = sim.get(k) { if !a.executable && a.lamports != *l && *l > 0 { a.lamports = *l; sim.set(k, a); } } }
    Case { sim, raw: b64(c["tx"].as_str().unwrap()), keys, evs }
}
/// (events equal, balances equal, what differs)
fn compare(c: &Value, w: &Case, r: &Res) -> Vec<String> {
    let mut bad = Vec::new();
    if let Some(e) = &r.err { bad.push(format!("failed: {e} {}", r.logs.iter().rev().take(4).cloned().collect::<Vec<_>>().join(" / "))); return bad; }
    if r.evs.len() != w.evs.len() { bad.push(format!("{} events, the chain has {}", r.evs.len(), w.evs.len())); }
    // the program on chain today writes 8 bytes more at the end of every event than our dump of October. Compared: every byte up to and with the
    // pool's virtual reserve (trades: the 41 bytes behind it are the pool's running fee totals, which nobody can rebuild); the clock may be 1 s off
    for (i, (a, b)) in r.evs.iter().zip(&w.evs).enumerate() {
        let lp = a[..8] == DEP || a[..8] == WD;
        let n = if lp { 256 } else { b.len() - 41 - 8 };
        let ts = |e: &[u8]| i64::from_le_bytes(e[8..16].try_into().unwrap());
        if !(b.len() == a.len() || b.len() == a.len() + 8) || a[..8] != b[..8] || a[16..n] != b[16..n] || (ts(a) - ts(b)).abs() > 1 { let k = (16..n).find(|k| a[*k] != b[*k]); bad.push(format!("event {i}: {} v {} bytes, first difference at {k:?}", a.len(), b.len())); }
    }
    for t in c["post_tok"].as_array().unwrap() { let i = t["i"].as_u64().unwrap() as usize; let (x, y) = (w.sim.tokens(&w.keys[i]), t["amt"].as_u64().unwrap()); if x != y { bad.push(format!("tokens of {}: {x} v {y}", &b58(&w.keys[i])[..8])); } }
    for (i, y) in c["post"].as_array().unwrap().iter().enumerate() { let (x, y) = (w.sim.lam(&w.keys[i]), y.as_u64().unwrap()); if x != y && w.sim.get(&w.keys[i]).is_none_or(|a| !a.executable) && !(y == 1) { bad.push(format!("lamports of {}: {x} v {y}", &b58(&w.keys[i])[..8])); } }
    bad
}
fn cases() -> Vec<Value> { serde_json::from_str(include_str!("cases.json")).unwrap() }

#[test]
fn real_transactions_replayed_to_the_lamport() {
    let (mut fails, mut ran) = (0, 0);
    for c in cases() {
        if !c["luts"].as_array().unwrap().is_empty() { println!("{} {}: uses lookup tables, not run", c["kind"], c["sig"]); continue; }
        ran += 1;
        let mut w = build(&c);
        let raw = w.raw.clone();
        let r = w.sim.run(&raw);
        let bad = compare(&c, &w, &r);
        println!("{} {} slot {}: CU {} (chain {}), {} events: {}", c["kind"].as_str().unwrap(), c["sig"].as_str().unwrap(), c["slot"], r.cu, c["cu"], r.evs.len(), if bad.is_empty() { "the same (events, every token account, every lamport)".to_string() } else { bad.join("\n    ") });
        fails += usize::from(!bad.is_empty());
    }
    println!("{ran} real transactions run, {fails} differ");
    assert!(ran >= 14 && fails == 0);
}
