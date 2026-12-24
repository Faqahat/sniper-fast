//! dip96: THE TIP IS PAID BY A FILL ONLY: the engine's exact transactions (dip96_dump_svm: "$DIP96_SVM/tx.txt") in LiteSVM against the real pump program,
//! the real pump fee program, the real Lighthouse program and our guard program at its own address, on a real token's recorded accounts. For every way
//! a try can end the wallet's, the lane's and the Jito tip account's lamports are compared before and after.
//! Files (no test without them): $DIP96_SVM/tx.txt, $DIP96_PROG/{pump.so, pump_fees.so}, $DIP96_LH (lighthouse.so), $DIP96_GUARD (snipe_guard_v04.so / v05).
use litesvm::LiteSVM;
use snipe_guard::logic::*;
use solana_account::Account;
use solana_address::Address;
use solana_transaction::versioned::VersionedTransaction;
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
const LIST: &str = "GCvd3m9sBRXyceWQAC3nJSgViHcYFXCXMwjvsDch2zxp";
const SLOT: u64 = 1_000; // the tries' deadline is SLOT + 1

struct W { svm: LiteSVM, base: Vec<(Address, Account)>, tx: HashMap<String, Vec<u8>>, user: Address, ata: Address, wsol: Address, curve: Address, holders: Vec<(Address, u64)>, lane: Address, jito: Address }
impl W {
    fn new(dir: &str) -> W {
        let e = |k: &str| std::env::var(k).unwrap_or_else(|_| panic!("{k}"));
        let mut svm = LiteSVM::new().with_sigverify(false).with_blockhash_check(false);
        svm.add_program(a("6EF8rrecthR5Dkzon8Nwu78hRvfCKubJ14M5uBEwF6P"), &elf(&format!("{}/pump.so", e("DIP96_PROG")))).unwrap();
        svm.add_program(a("pfeeUxB6jkeY1Hxd7CsFCAjcbHA9rWtchMGdZ6VojVZ"), &elf(&format!("{}/pump_fees.so", e("DIP96_PROG")))).unwrap();
        svm.add_program(a("L2TExMFKdjpN9kozasaurPirfHy9P8sbXoAN1qA3S95"), &elf(&e("DIP96_LH"))).unwrap();
        svm.add_program(a(GUARD), &std::fs::read(e("DIP96_GUARD")).unwrap()).unwrap();
        // mainnet's rent as the recorded accounts show it: 5,080 lamports a byte (1,346,200 for 137 bytes, 1,513,840 for 170); LiteSVM starts at 6,960
        let rent = a("SysvarRent111111111111111111111111111111111");
        let mut x = svm.get_account(&rent).unwrap();
        let old = u64::from_le_bytes(x.data[..8].try_into().unwrap());
        x.data[..8].copy_from_slice(&(5_080 * old / (svm.minimum_balance_for_rent_exemption(0) / 128)).to_le_bytes());
        svm.set_account(rent, x).unwrap();
        assert_eq!((svm.minimum_balance_for_rent_exemption(137), svm.minimum_balance_for_rent_exemption(170)), (1_346_200, 1_513_840));
        let mut w = W { svm, base: vec![], tx: HashMap::new(), user: a(GUARD), ata: a(GUARD), wsol: a(GUARD), curve: a(GUARD), holders: vec![], lane: a(GUARD), jito: a(GUARD) };
        for l in std::fs::read_to_string(format!("{dir}/tx.txt")).unwrap().lines() {
            let f: Vec<&str> = l.split(' ').collect();
            match f[0] {
                "acct" => w.base.push((a(f[1]), Account { lamports: f[3].parse().unwrap(), data: hex(f[4]), owner: a(f[2]), executable: false, rent_epoch: u64::MAX })),
                "who" => { w.user = a(f[1]); w.ata = a(f[2]); w.wsol = a(f[3]); w.curve = a(f[4]); }
                "holder" => w.holders.push((a(f[1]), f[2].parse().unwrap())),
                "tips" => { w.lane = a(f[1]); w.jito = a(f[2]); }
                "tx" => { w.tx.insert(f[1].into(), hex(f[2])); }
                x => panic!("{x}"),
            }
        }
        w.reset();
        w
    }
    /// the recorded accounts, a funded wallet without the token's account and without a WSOL account, the holders at 1.2 x their floor, our wallet on the guard's list, tip accounts funded
    fn reset(&mut self) {
        for (k, v) in self.base.clone() { self.svm.set_account(k, v).unwrap(); }
        self.fund(50_000_000_000);
        for k in [self.ata, self.wsol] { self.svm.set_account(k, Account::default()).unwrap(); }
        for (k, f) in self.holders.clone() { self.hold(k, f * 12 / 10); }
        let (key, bump) = Address::find_program_address(&[&AL_SEED], &a(GUARD));
        assert_eq!(key, a(LIST));
        let mut d = vec![0u8; AL_LEN];
        d[..32].copy_from_slice(&[9; 32]); d[32] = bump; d[33] = 1; d[34..66].copy_from_slice(self.user.as_ref());
        self.svm.set_account(key, Account { lamports: 5_000_000, data: d, owner: a(GUARD), executable: false, rent_epoch: u64::MAX }).unwrap();
        for k in [self.lane, self.jito] { self.svm.set_account(k, Account { lamports: 1_000_000_000, ..Default::default() }).unwrap(); }
        self.svm.warp_to_slot(SLOT);
    }
    fn fund(&mut self, x: u64) { self.svm.set_account(self.user, Account { lamports: x, rent_epoch: u64::MAX, ..Default::default() }).unwrap(); }
    /// `k` holds `x` whole tokens
    fn hold(&mut self, k: Address, x: u64) {
        let mut d = vec![0u8; 170];
        d[64..72].copy_from_slice(&(x * UNIT).to_le_bytes()); d[108] = 1; d[165] = 2;
        self.svm.set_account(k, Account { lamports: 2_000_000, data: d, owner: a(T22), executable: false, rent_epoch: u64::MAX }).unwrap();
    }
    fn lam(&self, k: Address) -> i64 { self.svm.get_account(&k).map_or(0, |x| x.lamports as i64) }
    fn tokens(&self) -> u64 { self.svm.get_account(&self.ata).filter(|x| x.data.len() >= 72).map_or(0, |x| u64::from_le_bytes(x.data[64..72].try_into().unwrap())) }
    /// -> (its error, CU, what the wallet / the lane's account / the Jito account got, tokens held after)
    fn run(&mut self, name: &str) -> (Option<String>, u64, [i64; 3], u64) {
        let t: VersionedTransaction = wincode::deserialize(&self.tx[name]).expect("agave reads the engine's bytes");
        let k = [self.user, self.lane, self.jito];
        let b = k.map(|k| self.lam(k));
        self.svm.expire_blockhash();
        let (e, cu) = match self.svm.send_transaction(t) { Ok(m) => (None, m.compute_units_consumed), Err(f) => { if std::env::var("SHOW").is_ok() { eprintln!("{name}: {:?}\n{}", f.err, f.meta.logs.join("\n")); } (Some(format!("{:?}", f.err)), f.meta.compute_units_consumed) } };
        let n = k.map(|k| self.lam(k));
        (e, cu, [n[0] - b[0], n[1] - b[1], n[2] - b[2]], self.tokens())
    }
}

#[test]
fn tip96_paid_by_a_fill_only() {
    let Ok(dir) = std::env::var("DIP96_SVM") else { eprintln!("no DIP96_SVM: not run"); return };
    let mut w = W::new(&dir);
    const FEE: i64 = 5_000 + 150; // base + 150,000 CU x 1,000 micro-lamports
    const LANE: i64 = 1_000_000;
    const TIP: i64 = 150_000;
    let mut n = 0;
    let mut say = |name: &str, how: &str, r: &(Option<String>, u64, [i64; 3], u64)| { n += 1; println!("{name:22} {how:34} {:44} CU {:6} | wallet {:>12} lane {:>8} jito {:>7} | tokens {}", r.0.as_deref().unwrap_or("SUCCESS"), r.1, r.2[0], r.2[1], r.2[2], r.3); };
    for g in ["guard", "lighthouse"] {
        let (mut fills, mut cu) = (Vec::new(), Vec::new());
        for (t, tip) in [("tip", TIP), ("plain", 0)] {
            let nm = |x: &str| format!("{g}.{t}.{x}");
            // A FILL: the tokens are there, the lane's tip and the Jito tip are paid once
            w.reset();
            let r = w.run(&nm("ok")); say(&nm("ok"), "fill", &r);
            assert!(r.0.is_none() && r.3 > 0 && r.2[1] == LANE && r.2[2] == tip && r.2[0] < -(490_000_000 + FEE + LANE + tip), "{r:?}");
            fills.push((r.1, r.2[0] + tip, r.3));
            // A FILL WITH OUR WSOL ACCOUNT ALREADY THERE (the usual state of a running engine): the same, without that account's rent
            w.svm.set_account(w.ata, Account::default()).unwrap();
            let r2 = w.run(&nm("ok")); say(&nm("ok"), "fill, WSOL account there", &r2);
            assert!(r2.0.is_none() && r2.3 > 0 && r2.2[1] == LANE && r2.2[2] == tip && r2.1 < r.1, "{r2:?}");
            cu.push((r.1, r2.1));
            w.reset(); let r = w.run(&nm("ok"));
            // THE SAME AGAIN: our account exists: nothing but the fee
            let held = r.3;
            let r = w.run(&nm("ok")); say(&nm("ok"), "a second try after our fill", &r);
            assert!(r.0.as_ref().unwrap().contains("InstructionError(3") && r.2 == [-FEE, 0, 0] && r.3 == held, "{r:?}");
            // sold and closed: a later try BUYS again (a real fill: it pays its own tip)
            // TOO LATE: the guard's deadline
            w.reset(); w.svm.warp_to_slot(SLOT + 2);
            let r = w.run(&nm("ok")); say(&nm("ok"), "after its deadline", &r);
            assert!(r.0.as_ref().unwrap().contains("InstructionError(2") && r.2 == [-FEE, 0, 0] && r.3 == 0, "{r:?}");
            // THE FLOORS: three of the six biggest holders sold
            if g == "guard" {
                w.reset(); for i in 0..3 { let k = w.holders[i].0; w.hold(k, 0); }
                let r = w.run(&nm("ok")); say(&nm("ok"), "three of the holders gone", &r);
                assert!(r.0.as_ref().unwrap().contains("InstructionError(2") && r.2 == [-FEE, 0, 0], "{r:?}");
                w.reset(); for i in 0..2 { let k = w.holders[i].0; w.hold(k, 0); }
                let r = w.run(&nm("ok")); say(&nm("ok"), "two of them gone (allowed)", &r);
                assert!(r.0.is_none() && r.2[2] == tip && r.3 > 0, "{r:?}");
            }
            // THE PRICE ABOVE THE LIMIT: pump's 6042
            w.reset();
            let r = w.run(&nm("price")); say(&nm("price"), "price above the limit", &r);
            assert!(r.0.as_ref().unwrap().contains("InstructionError(5, Custom(6042))") && r.2 == [-FEE, 0, 0] && r.3 == 0, "{r:?}");
            // THE CURVE IS COMPLETE (migrated)
            w.reset(); { let c = w.curve; let mut x = w.svm.get_account(&c).unwrap(); x.data[48] = 1; w.svm.set_account(c, x).unwrap(); }
            let r = w.run(&nm("ok")); say(&nm("ok"), "the curve is complete", &r);
            assert!(r.0.as_ref().unwrap().contains("InstructionError(5") && r.2 == [-FEE, 0, 0] && r.3 == 0, "{r:?}");
            // THE WALLET CANNOT PAY EVERYTHING: from too little for the buy up to one lamport less than the whole: never a tip without the buy
            w.reset(); let whole = { let r = w.run(&nm("ok")); -r.2[0] };
            for less in [1i64, 100_000, 149_999, 150_000, 150_001, 1_150_001, 5_000_000, 400_000_000] {
                let min = w.svm.minimum_balance_for_rent_exemption(0) as i64;
                w.reset(); w.fund((whole + min - less) as u64);
                let r = w.run(&nm("ok")); say(&nm("ok"), &format!("{less} lamports short"), &r);
                assert!(r.0.is_some() && r.2[1] == 0 && r.2[2] == 0 && r.3 == 0, "{less}: {r:?}");
            }
        }
        // the tip costs the wallet exactly itself, and buys the same tokens
        assert!(fills[0].1 == fills[1].1 && fills[0].2 == fills[1].2, "{fills:?}");
        println!("{g}: CU of a fill (WSOL account made / already there): with the tip {:?}, without {:?}", cu[0], cu[1]);
    }
    // THE SHAPES THAT SUCCEED WITHOUT A BUY: as the engine builds them (no Jito transfer); the set-up with one forced on would pay it EVERY time
    w.reset(); let r = w.run("setup.engine.ok"); say("setup.engine.ok", "the lean set-up", &r);
    assert!(r.0.is_none() && r.3 == 0 && r.2[1] == LANE && r.2[2] == 0, "{r:?}");
    w.reset(); let r = w.run("setup.forced.ok"); say("setup.forced.ok", "THE MISTAKE the check prevents", &r);
    assert!(r.0.is_none() && r.3 == 0 && r.2[2] == TIP, "{r:?}");
    w.reset(); let r = w.run("lock.engine.ok"); say("lock.engine.ok", "the lock-only probe", &r);
    assert!(r.0.is_none() && r.3 == 0 && r.2[2] == 0, "{r:?}");
    println!("{n} runs");
}
