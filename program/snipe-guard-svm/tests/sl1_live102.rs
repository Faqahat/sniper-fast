//! dip102 SELLER: THE ENGINE'S EXACT TRY (dip102_dump_svm: "$DIP96_SVM/tx.txt", built by the sender's own function) in LiteSVM against the real pump
//! program, the real pump fee program and our guard program at its own address, on a real token's recorded accounts. The coin's state is set for every case:
//! what the named holder's token account holds, and the price (the curve's reserves, their product unchanged).
//!   he did not sell / sold too little -> stopped by the guard; he sold (half, all, closed his account) and the price is under the limit -> bought;
//!   he moved his tokens without a sale -> the guard lets it through and the PRICE LIMIT stops the buy; with the price down as well it buys (known, measured)
//! In every case: what the wallet pays. Files (no test without them): $DIP96_SVM/tx.txt, $DIP96_PROG/{pump.so, pump_fees.so}, $DIP96_GUARD (v0.4 / v0.5)
use litesvm::LiteSVM;
use snipe_guard::client::decode;
use snipe_guard::logic::*;
use solana_account::Account;
use solana_address::Address;
use solana_instruction_error::InstructionError;
use solana_transaction::versioned::VersionedTransaction;
use solana_transaction_error::TransactionError;
use std::collections::HashMap;
use std::str::FromStr;

fn a(s: &str) -> Address { Address::from_str(s).unwrap() }
fn hex(s: &str) -> Vec<u8> { (0..s.len() / 2).map(|i| u8::from_str_radix(&s[2 * i..2 * i + 2], 16).unwrap()).collect() }
/// the programdata's zero tail is cut (the loader wants the file alone)
fn elf(p: &str) -> Vec<u8> {
    let mut b = std::fs::read(p).unwrap_or_else(|e| panic!("{p}: {e}"));
    let u = |i: usize, n: usize| (0..n).fold(0usize, |s, k| s | (b[i + k] as usize) << (8 * k));
    let n = u(0x28, 8) + u(0x3a, 2) * u(0x3c, 2);
    b.truncate(n); b
}
const T22: &str = "TokenzQdBNbLqP5VEhdkAS6EPFLC1PHnBqCXEpPxuEb";
const GUARD: &str = "CYBERjpcrxMLkZyuvP3D3aEKpvuTKHiwwU8cvT5TudiZ";
const SLOT: u64 = 1_000; // the coin-slot is SLOT + 1
#[derive(Debug, PartialEq)]
enum R { Bought, Guard(u8), Price, Other(String) }

struct W { svm: LiteSVM, base: Vec<(Address, Account)>, tx: HashMap<String, Vec<u8>>, user: Address, ata: Address, wsol: Address, curve: Address, lane: Address, jito: Address, his: Address, real: u64, b: u64, min_out: u64 }
impl W {
    fn new(dir: &str) -> W {
        let e = |k: &str| std::env::var(k).unwrap_or_else(|_| panic!("{k}"));
        let mut svm = LiteSVM::new().with_sigverify(false).with_blockhash_check(false);
        svm.add_program(a("6EF8rrecthR5Dkzon8Nwu78hRvfCKubJ14M5uBEwF6P"), &elf(&format!("{}/pump.so", e("DIP96_PROG")))).unwrap();
        svm.add_program(a("pfeeUxB6jkeY1Hxd7CsFCAjcbHA9rWtchMGdZ6VojVZ"), &elf(&format!("{}/pump_fees.so", e("DIP96_PROG")))).unwrap();
        svm.add_program(a(GUARD), &std::fs::read(e("DIP96_GUARD")).unwrap()).unwrap();
        // mainnet's rent as the recorded accounts show it (tip96.rs)
        let rent = a("SysvarRent111111111111111111111111111111111");
        let mut x = svm.get_account(&rent).unwrap();
        let old = u64::from_le_bytes(x.data[..8].try_into().unwrap());
        x.data[..8].copy_from_slice(&(5_080 * old / (svm.minimum_balance_for_rent_exemption(0) / 128)).to_le_bytes());
        svm.set_account(rent, x).unwrap();
        let g = a(GUARD);
        let mut w = W { svm, base: vec![], tx: HashMap::new(), user: g, ata: g, wsol: g, curve: g, lane: g, jito: g, his: g, real: 0, b: 0, min_out: 0 };
        for l in std::fs::read_to_string(format!("{dir}/tx.txt")).unwrap().lines() {
            let f: Vec<&str> = l.split(' ').collect();
            match f[0] {
                "acct" => w.base.push((a(f[1]), Account { lamports: f[3].parse().unwrap(), data: hex(f[4]), owner: a(f[2]), executable: false, rent_epoch: u64::MAX })),
                "who" => { w.user = a(f[1]); w.ata = a(f[2]); w.wsol = a(f[3]); w.curve = a(f[4]); }
                "tips" => { w.lane = a(f[1]); w.jito = a(f[2]); }
                "his" => { w.his = a(f[1]); w.real = f[2].parse().unwrap(); w.b = f[3].parse().unwrap(); w.min_out = f[4].parse().unwrap(); }
                "tx" => { w.tx.insert(f[1].into(), hex(f[2])); }
                x => panic!("{x}"),
            }
        }
        w
    }
    /// the recorded accounts, our funded wallet (on the guard's list, no token account), his account with `his` units (None: closed), the price at `p` x the recorded one
    fn state(&mut self, his: Option<u64>, p: f64) {
        for (k, v) in self.base.clone() { self.svm.set_account(k, v).unwrap(); }
        self.svm.set_account(self.user, Account { lamports: 50_000_000_000, rent_epoch: u64::MAX, ..Default::default() }).unwrap();
        for k in [self.ata, self.wsol] { self.svm.set_account(k, Account::default()).unwrap(); }
        let (key, bump) = Address::find_program_address(&[&AL_SEED], &a(GUARD));
        let mut d = vec![0u8; AL_LEN];
        d[..32].copy_from_slice(&[9; 32]); d[32] = bump; d[33] = 1; d[34..66].copy_from_slice(self.user.as_ref());
        self.svm.set_account(key, Account { lamports: 5_000_000, data: d, owner: a(GUARD), executable: false, rent_epoch: u64::MAX }).unwrap();
        for k in [self.lane, self.jito] { self.svm.set_account(k, Account { lamports: 1_000_000_000, ..Default::default() }).unwrap(); }
        self.his(his);
        let mut c = self.svm.get_account(&self.curve).unwrap();
        let g = |i: usize| u64::from_le_bytes(c.data[i..i + 8].try_into().unwrap());
        let (vt, vs, rt, rs) = (g(8), g(16), g(24), g(32));
        let vs2 = (vs as f64 * p.sqrt()) as u64; let vt2 = (vt as u128 * vs as u128 / vs2 as u128) as u64;
        for (i, x) in [(8, vt2), (16, vs2), (24, (rt as i128 + vt2 as i128 - vt as i128) as u64), (32, (rs as i128 + vs2 as i128 - vs as i128) as u64)] { c.data[i..i + 8].copy_from_slice(&x.to_le_bytes()); }
        c.lamports = (c.lamports as i128 + vs2 as i128 - vs as i128) as u64;
        self.svm.set_account(self.curve, c).unwrap();
        self.svm.warp_to_slot(SLOT);
    }
    fn his(&mut self, x: Option<u64>) {
        let k = self.his;
        let Some(x) = x else { self.svm.set_account(k, Account { lamports: 0, data: vec![], owner: Address::new_from_array([0; 32]), executable: false, rent_epoch: 0 }).unwrap(); return };
        let mut d = vec![0u8; 170];
        d[64..72].copy_from_slice(&x.to_le_bytes()); d[108] = 1; d[165] = 2;
        self.svm.set_account(k, Account { lamports: 2_000_000, data: d, owner: a(T22), executable: false, rent_epoch: u64::MAX }).unwrap();
    }
    fn lam(&self, k: Address) -> i64 { self.svm.get_account(&k).map_or(0, |x| x.lamports as i64) }
    fn tokens(&self) -> u64 { self.svm.get_account(&self.ata).filter(|x| x.data.len() >= 72).map_or(0, |x| u64::from_le_bytes(x.data[64..72].try_into().unwrap())) }
    /// -> (what happened, CU, what the wallet / the lane / the Jito account got, our tokens)
    fn run(&mut self, name: &str) -> (R, u64, [i64; 3], u64) {
        let t: VersionedTransaction = wincode::deserialize(&self.tx[name]).expect("agave reads the engine's bytes");
        let k = [self.user, self.lane, self.jito];
        let b = k.map(|k| self.lam(k));
        self.svm.expire_blockhash();
        let (r, cu) = match self.svm.send_transaction(t) {
            Ok(m) => (R::Bought, m.compute_units_consumed),
            Err(f) => (match &f.err {
                TransactionError::InstructionError(2, InstructionError::Custom(c)) if decode(*c).is_some() => R::Guard(decode(*c).unwrap().kind),
                TransactionError::InstructionError(5, InstructionError::Custom(6042)) => R::Price,
                e => R::Other(format!("{e:?}")),
            }, f.meta.compute_units_consumed),
        };
        let n = k.map(|k| self.lam(k));
        (r, cu, [n[0] - b[0], n[1] - b[1], n[2] - b[2]], self.tokens())
    }
}

#[test]
fn sl1_live102_the_engines_own_try() {
    let Ok(dir) = std::env::var("DIP96_SVM") else { eprintln!("no DIP96_SVM: not run"); return };
    let mut w = W::new(&dir);
    let (real, b, min) = (w.real, w.b, w.min_out);
    const FEE: i64 = 5_000 + 5_500; // base + 110,000 CU x 50,000 micro-lamports: the paper's 10,500
    const SPEND: i64 = 250_000_000;
    let (mut n, mut cu_buy) = (0, 0);
    for (tx, tip) in [("plain", 0i64), ("tip", 150_000)] {
        let mut go = |w: &mut W, what: &str, want: R| {
            let r = w.run(tx); n += 1;
            println!("{tx:5} {what:78} {:36} CU {:6} wallet {:>12} tokens {}", format!("{:?}", r.0), r.1, r.2[0], r.3);
            assert_eq!(r.0, want, "{what}");
            if want == R::Bought { assert!(r.3 >= min && r.2[1] == 1_000_000 && r.2[2] == tip && r.2[0] <= -(FEE + 1_000_000 + tip) && r.2[0] > -(SPEND + SPEND / 40 + FEE + 1_000_000 + tip + 6_000_000), "{r:?}"); cu_buy = cu_buy.max(r.1); }
            else { assert!(r.2 == [-FEE, 0, 0], "only the fee: {r:?}"); }
        };
        w.state(Some(real), 1.0); go(&mut w, "he did not sell", stop_());
        w.state(Some(real), 0.80); go(&mut w, "somebody else sold: 20 % lower, he still holds all", stop_());
        w.state(Some(real - real / 100 * 49), 0.85); go(&mut w, "he sold 49 %, 15 % lower", stop_());
        w.state(Some(b + 1), 0.85); go(&mut w, "one unit above B is left, 15 % lower", stop_());
        w.state(Some(b), 0.85); go(&mut w, "B is left, 15 % lower", R::Bought);
        w.state(Some(real - real / 2), 0.85); go(&mut w, "he sold exactly half of an odd balance, 15 % lower", R::Bought);
        assert!(real - real / 2 > real / 2);
        go(&mut w, "a second try behind our fill (our token account exists)", R::Other("InstructionError(3, IllegalOwner)".into()));
        w.state(Some(0), 0.75); go(&mut w, "he sold all, the account stays, 25 % lower", R::Bought);
        w.state(None, 0.75); go(&mut w, "he sold all and closed the account, 25 % lower", R::Bought);
        w.state(Some(0), 0.95); go(&mut w, "he sold all, somebody bought it up again: only 5 % lower", R::Price);
        w.state(Some(0), 0.925); go(&mut w, "7.5 % lower", R::Price);
        w.state(Some(0), 0.90); go(&mut w, "10 % lower", R::Bought);
        // MOVED, NOT SOLD: the guard cannot tell; the price limit stops the buy
        w.state(Some(0), 1.0); go(&mut w, "HE MOVED all of it to another account, no sale: the price has not moved", R::Price);
        w.state(None, 1.0); go(&mut w, "HE MOVED all of it and closed the account, no sale", R::Price);
        w.state(Some(0), 0.85); go(&mut w, "he moved it AND somebody else sold: 15 % lower (it buys; 0 of 17,546 coin-slots on tape)", R::Bought);
        // the slot
        w.state(Some(0), 0.80); w.svm.warp_to_slot(SLOT + 1); go(&mut w, "in the coin-slot itself", R::Bought);
        w.state(Some(0), 0.80); w.svm.warp_to_slot(SLOT + 2); go(&mut w, "a slot too late", R::Guard(K_DEADLINE));
        // the coin left its curve
        w.state(Some(0), 0.80); { let c = w.curve; let mut x = w.svm.get_account(&c).unwrap(); x.data[48] = 1; w.svm.set_account(c, x).unwrap(); }
        let r = w.run(tx); assert!(matches!(r.0, R::Other(_)) && r.2 == [-FEE, 0, 0] && r.3 == 0, "{r:?}"); println!("{tx:5} the coin has left its curve: {:?}", r.0);
    }
    println!("{n} cases as expected; a buy uses up to {cu_buy} CU of 110,000");
    assert!(cu_buy < 110_000);
}
fn stop_() -> R { R::Guard(K_CURVE_DEEP) }

/// dip108 "sl1_deadline_slots": 1. THE TRIES OF TWO NEIGHBOURING COIN-SLOTS (1,001 = S and 1,002 = S + 1), each good for a slot longer ("dl1") and not ("dl0"),
/// the engine's own bytes (dip108_dump_svm: "$DIP96_SVM/late108.txt"): where each may buy, that TWO NEVER DO, what the older limit lets through
#[test]
fn sl1_late108_two_neighbours() {
    let Ok(dir) = std::env::var("DIP96_SVM") else { eprintln!("no DIP96_SVM: not run"); return };
    let Ok(t) = std::fs::read_to_string(format!("{dir}/late108.txt")) else { eprintln!("no late108.txt: not run"); return };
    let mut w = W::new(&dir);
    for l in t.lines() { let f: Vec<&str> = l.split(' ').collect(); w.tx.insert(f[1].into(), hex(f[3])); }
    const FEE: i64 = 10_500;
    let twice = || R::Other("InstructionError(3, IllegalOwner)".into());
    let mut n = 0;
    let mut go = |w: &mut W, tx: &str, what: &str, want: R| {
        let had = w.tokens(); let r = w.run(tx); n += 1;
        println!("{tx:11} {what:92} {:36} wallet {:>12} tokens {}", format!("{:?}", r.0), r.2[0], r.3);
        assert_eq!(r.0, want, "{tx}: {what}");
        if want == R::Bought { assert!(had == 0 && r.3 > 0 && r.2[0] < -250_000_000); } else { assert!(r.2 == [-FEE, 0, 0] && r.3 == had, "only the fee, no more tokens: {r:?}"); }
    };
    let (b, real) = (w.b, w.real);
    // where each may buy (he sold all, the price is 15 % lower)
    for (tx, first, last) in [("s1_dl0", 1_000, 1_001), ("s1_dl1", 1_000, 1_002), ("s2_dl0", 1_000, 1_002), ("s2_dl1", 1_000, 1_003)] {
        for s in first..=last + 1 { w.state(Some(0), 0.85); w.svm.warp_to_slot(s); go(&mut w, tx, &format!("alone, executed in slot {s}"), if s <= last { R::Bought } else { R::Guard(K_DEADLINE) }); }
    }
    // BOTH SLOTS' TRIES IN S + 1, either order, and in every number: one buys, every other one fails on our token account
    for order in [["s1_dl1", "s2_dl1", "s1_dl1", "s2_dl0"], ["s2_dl1", "s1_dl1", "s2_dl1", "s1_dl1"], ["s2_dl0", "s1_dl1", "s1_dl1", "s2_dl1"]] {
        w.state(Some(0), 0.80); w.svm.warp_to_slot(1_002);
        for (i, tx) in order.into_iter().enumerate() { go(&mut w, tx, &format!("S and S + 1 in the same slot: number {}", i + 1), if i == 0 { R::Bought } else { twice() }); }
    }
    // bought in S already: the late tries of S and those of S + 1 fail, in S, S + 1 and S + 2
    w.state(Some(0), 0.80); w.svm.warp_to_slot(1_001); go(&mut w, "s1_dl1", "S: bought", R::Bought);
    for s in [1_001, 1_002] { w.svm.warp_to_slot(s); for tx in ["s1_dl1", "s2_dl1"] { go(&mut w, tx, &format!("we hold it: slot {s}"), twice()); } }
    w.svm.warp_to_slot(1_003); go(&mut w, "s2_dl1", "we hold it: slot 1003", twice()); go(&mut w, "s1_dl1", "slot 1003: too late for S's", R::Guard(K_DEADLINE));
    // what the check says is as of S + 1: he holds more than B then (he did not sell, or sold and bought back)
    w.state(Some(real), 0.80); w.svm.warp_to_slot(1_002); go(&mut w, "s1_dl1", "in S + 1 he still holds all, somebody else sold", stop_());
    w.state(Some(b + 1), 0.80); w.svm.warp_to_slot(1_002); go(&mut w, "s1_dl1", "in S + 1 he holds one unit over B", stop_());
    w.state(Some(0), 0.95); w.svm.warp_to_slot(1_002); go(&mut w, "s1_dl1", "he sold, by S + 1 it was bought up to 5 % under the end of S-2", R::Price);
    // THE LIMIT IS A SLOT OLDER: the price fell 10 % in S-1 without him; then he moves his tokens (or sells next to nothing). S + 1's own try wants 8 % under THAT price
    w.state(Some(0), 0.90); w.svm.warp_to_slot(1_002); go(&mut w, "s2_dl1_low", "S + 1's own limit (8 % under the end of S-1): not low enough", R::Price);
    go(&mut w, "s1_dl1", "S's older limit (8 % under the end of S-2): IT BUYS", R::Bought);
    // our account is what stops the second buy: gone (we sold and closed it) = the second one buys too. The engine closes it 3 slots behind the last slot a try can land in
    w.state(Some(0), 0.80); w.svm.warp_to_slot(1_002); go(&mut w, "s1_dl1", "S + 1: bought", R::Bought);
    let k = w.ata; w.svm.set_account(k, Account::default()).unwrap();
    go(&mut w, "s2_dl1", "our account closed in the same slot (the engine never does that): buys again", R::Bought);
    println!("{n} cases as expected");
}

/// dip109 "sl1_inflight": "free": TWO ARMS' TRIES ON ONE COIN AT THE SAME TIME, SELLER's (S = 1,001: good for S, "dl1" for S + 1; dip108_dump_svm) and BOTH's
/// (dip109_dump_svm: "$DIP96_SVM/free109.txt": sent in 1,001 or 1,002, good a slot longer; the slot alone, or with 8 holder floors), the engine's own bytes: in
/// every order one buys and every other one fails at our token account, for its fee; also while the account is empty and kept open (sold); closed once the last
/// slot of BOTH arms' tries is over none can buy; and what stops them is the account alone (closed too early, the next one buys: the engine must never do that)
#[test]
fn sl1_free109_two_arms_one_account() {
    let Ok(dir) = std::env::var("DIP96_SVM") else { eprintln!("no DIP96_SVM: not run"); return };
    let (Ok(t), Ok(t8)) = (std::fs::read_to_string(format!("{dir}/free109.txt")), std::fs::read_to_string(format!("{dir}/late108.txt"))) else { eprintln!("no free109.txt / late108.txt: not run"); return };
    let mut w = W::new(&dir);
    let mut holders: Vec<(Address, u64)> = vec![];
    for l in t8.lines().chain(t.lines()) { let f: Vec<&str> = l.split(' ').collect(); if f[0] == "holder" { holders.push((a(f[1]), f[2].parse().unwrap())); } else { w.tx.insert(f[1].into(), hex(f[3])); } }
    assert_eq!(holders.len(), 8);
    // he sold all, the price 20 % lower: SELLER's check and both arms' limits let a buy through; the holders of BOTH's floors hold
    let fresh = |w: &mut W, slot: u64| {
        w.state(Some(0), 0.80);
        for (k, f) in &holders { let mut d = vec![0u8; 170]; d[64..72].copy_from_slice(&(f * 1_000_000 * 12 / 10).to_le_bytes()); d[108] = 1; d[165] = 2; w.svm.set_account(*k, Account { lamports: 2_000_000, data: d, owner: a(T22), executable: false, rent_epoch: u64::MAX }).unwrap(); }
        w.svm.warp_to_slot(slot);
    };
    let fee = |tx: &str| if tx.starts_with('s') { 10_500i64 } else { 5_000 + 7_500 };
    let spend = |tx: &str| if tx.starts_with('s') { 250_000_000i64 } else { 490_000_000 };
    let mut n = 0;
    let mut go = |w: &mut W, tx: &str, what: &str, want: Option<R>| {
        let had = w.tokens(); let r = w.run(tx); n += 1;
        println!("{tx:8} {what:84} {:36} wallet {:>12} tokens {}", format!("{:?}", r.0), r.2[0], r.3);
        match want {
            Some(R::Bought) => assert!(r.0 == R::Bought && had == 0 && r.3 > 0 && r.2[0] < -spend(tx), "{tx}: {what}: {r:?}"),
            Some(x) => { assert_eq!(r.0, x, "{tx}: {what}"); assert!(r.2 == [-fee(tx), 0, 0] && r.3 == had, "only the fee: {r:?}"); }
            // (the create of our token account: it is there already)
            None => { assert!(matches!(&r.0, R::Other(e) if e.contains("IllegalOwner")), "{tx}: {what}: {r:?}"); assert!(r.2 == [-fee(tx), 0, 0] && r.3 == had, "only the fee, no more tokens: {r:?}"); }
        }
    };
    let (sellers, boths) = (["s1_dl0", "s1_dl1", "s2_dl0", "s2_dl1"], ["b1_dl", "b1_fl", "b2_dl", "b2_fl"]);
    // each alone buys: nothing else stops them in slot 1,001 (S-2's tries of the next slot too: a guard's slot is a last slot)
    for tx in sellers.iter().chain(&boths) { fresh(&mut w, 1_001); go(&mut w, tx, "alone", Some(R::Bought)); }
    // EVERY PAIR, BOTH ORDERS, in the same slot and with the second one a slot later
    for s in sellers { for b in boths { for (x, y) in [(s, b), (b, s)] { for later in [0u64, 1] {
        if later == 1 && y == "s1_dl0" { continue; }          // (its slot is over then)
        fresh(&mut w, 1_001); go(&mut w, x, "first", Some(R::Bought));
        w.svm.warp_to_slot(1_001 + later); go(&mut w, y, &format!("behind {x}, {later} slot(s) later"), None);
    } } } }
    // all of them, four orders: one buys
    let all = ["s1_dl1", "b1_fl", "s2_dl1", "b2_dl", "s2_dl0", "b1_dl", "s1_dl1", "b2_fl"];
    for k in [0usize, 1, 3, 6] { fresh(&mut w, 1_002); for i in 0..8 { let tx = all[(i + k) % 8]; go(&mut w, tx, &format!("eight tries of two arms in slot 1002: number {}", i + 1), if i == 0 { Some(R::Bought) } else { None }); } }
    // SOLD, THE ACCOUNT KEPT OPEN AND EMPTY (as the engine leaves it while a try can land): no one buys again
    for (x, rest) in [("s1_dl1", &boths[..]), ("b1_fl", &sellers[..])] {
        fresh(&mut w, 1_001); go(&mut w, x, "first", Some(R::Bought));
        let k = w.ata; let mut e = w.svm.get_account(&k).unwrap(); e.data[64..72].copy_from_slice(&0u64.to_le_bytes()); w.svm.set_account(k, e).unwrap();
        for tx in rest { if *tx != "s1_dl0" { w.svm.warp_to_slot(1_002); go(&mut w, tx, &format!("{x}'s tokens are sold, the account is empty and open"), None); } }
        // CLOSED AT ONCE (never done): the next one buys. The account is all that stops it
        w.svm.set_account(k, Account::default()).unwrap(); go(&mut w, rest[3], "the account closed while tries can land (the engine never does that): BUYS AGAIN", Some(R::Bought));
    }
    // CLOSED BEHIND THE LAST SLOT OF EITHER ARM'S TRIES: every one of them is too late by its guard
    for x in ["s1_dl1", "b1_fl"] {
        fresh(&mut w, 1_001); go(&mut w, x, "first", Some(R::Bought));
        let k = w.ata; w.svm.set_account(k, Account::default()).unwrap(); w.svm.warp_to_slot(1_004);
        for tx in sellers.iter().chain(&boths) { go(&mut w, tx, "slot 1004: the account is closed, the last slot of every try is over", Some(R::Guard(K_DEADLINE))); }
    }
    println!("{n} cases as expected");
}
