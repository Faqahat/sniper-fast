//! dip104: THE SIZE INSTRUCTION (snipe-guard v0.6) in LiteSVM against the real pump program and its fee program, on a real token's recorded accounts, with
//! the engine's exact transactions (dip104_dump_svm: "$DIP104_SVM/tx.txt"). Every cell of the size table, both sides of each line, a failed buy inside,
//! the price limit, wrong accounts, somebody else's account in the named holder's place, "no buy", the compute units beside today's try, and the bytes.
//! Files (no test without them): $DIP104_SVM/tx.txt, $DIP96_PROG/{pump.so, pump_fees.so}, $DIP104_GUARD (snipe_guard_v06.so), $DIP104_GUARD_OLD (v05).
use litesvm::LiteSVM;
use snipe_guard::client::{size_data, size_fail, size_map};
use snipe_guard::logic::*;
use solana_account::Account;
use solana_address::Address;
use solana_message::VersionedMessage;
use solana_transaction::versioned::VersionedTransaction;
use std::collections::HashMap;
use std::str::FromStr;

fn a(s: &str) -> Address { Address::from_str(s).unwrap() }
fn hex(s: &str) -> Vec<u8> { (0..s.len() / 2).map(|i| u8::from_str_radix(&s[2 * i..2 * i + 2], 16).unwrap()).collect() }
fn elf(p: &str) -> Vec<u8> {
    let mut b = std::fs::read(p).unwrap_or_else(|e| panic!("{p}: {e}"));
    let u = |i: usize, n: usize| (0..n).fold(0usize, |s, k| s | (b[i + k] as usize) << (8 * k));
    let n = u(0x28, 8) + u(0x3a, 2) * u(0x3c, 2);
    b.truncate(n); b
}
const T22: &str = "TokenzQdBNbLqP5VEhdkAS6EPFLC1PHnBqCXEpPxuEb";
const GUARD: &str = "CYBERjpcrxMLkZyuvP3D3aEKpvuTKHiwwU8cvT5TudiZ";
const LIST: &str = "GCvd3m9sBRXyceWQAC3nJSgViHcYFXCXMwjvsDch2zxp";
const SLOT: u64 = 1_000;
const FEE: i64 = 5_000 + 110; // base + 110,000 CU x 1,000 micro-lamports
const LANE: i64 = 1_000_000;
/// the most an old instruction may cost more on v0.6 than on v0.5 (one compare of its answer)
const OLD_PATH_CU: u64 = 3;
const BAG: u64 = 10_000_000; // the named holder's bag at signing, whole tokens: the instruction's ceiling is 7,500,000

struct W { svm: LiteSVM, base: Vec<(Address, Account)>, tx: HashMap<String, Vec<u8>>, user: Address, ata: Address, wsol: Address, curve: Address, mint: Address, holders: Vec<(Address, u64)>, lane: Address, jito: Address, named: Address, args: SizeArgs, vsol: u64 }
/// how a try ended
#[derive(Debug, Clone)]
struct R { err: Option<String>, cu: u64, wallet: i64, lane: i64, jito: i64, tokens: u64, dv: i64 }
impl W {
    fn new(guard_env: &str) -> Option<W> {
        let Ok(dir) = std::env::var("DIP104_SVM") else { eprintln!("no DIP104_SVM: not run"); return None };
        let e = |k: &str| std::env::var(k).unwrap_or_else(|_| panic!("{k}"));
        let mut svm = LiteSVM::new().with_sigverify(false).with_blockhash_check(false);
        svm.add_program(a("6EF8rrecthR5Dkzon8Nwu78hRvfCKubJ14M5uBEwF6P"), &elf(&format!("{}/pump.so", e("DIP96_PROG")))).unwrap();
        svm.add_program(a("pfeeUxB6jkeY1Hxd7CsFCAjcbHA9rWtchMGdZ6VojVZ"), &elf(&format!("{}/pump_fees.so", e("DIP96_PROG")))).unwrap();
        svm.add_program(a(GUARD), &std::fs::read(e(guard_env)).unwrap()).unwrap();
        let rent = a("SysvarRent111111111111111111111111111111111");
        let mut x = svm.get_account(&rent).unwrap();
        let old = u64::from_le_bytes(x.data[..8].try_into().unwrap());
        x.data[..8].copy_from_slice(&(5_080 * old / (svm.minimum_balance_for_rent_exemption(0) / 128)).to_le_bytes());
        svm.set_account(rent, x).unwrap();
        let z = a(GUARD);
        let mut w = W { svm, base: vec![], tx: HashMap::new(), user: z, ata: z, wsol: z, curve: z, mint: z, holders: vec![], lane: z, jito: z, named: z, args: size_parse(&[OP_SIZE; 30]).unwrap_or(SizeArgs { ceil: 0, v1: 0, dv: 0, map: 0, spend: [0; 3], min_out: [0; 3] }), vsol: 0 };
        for l in std::fs::read_to_string(format!("{dir}/tx.txt")).unwrap().lines() {
            let f: Vec<&str> = l.split(' ').collect();
            match f[0] {
                "acct" => w.base.push((a(f[1]), Account { lamports: f[3].parse().unwrap(), data: hex(f[4]), owner: a(f[2]), executable: false, rent_epoch: u64::MAX })),
                "who" => { w.user = a(f[1]); w.ata = a(f[2]); w.wsol = a(f[3]); w.curve = a(f[4]); w.mint = a(f[5]); }
                "holder" => w.holders.push((a(f[1]), f[2].parse().unwrap())),
                "tips" => { w.lane = a(f[1]); w.jito = a(f[2]); }
                "named" => w.named = a(f[1]),
                "curve" => w.vsol = f[1].parse().unwrap(),
                "args" => w.args = size_parse(&hex(f[1])).unwrap(),
                "tx" => { w.tx.insert(f[1].into(), hex(f[2])); }
                x => panic!("{x}"),
            }
        }
        w.reset();
        Some(w)
    }
    /// the recorded accounts, a funded wallet without the token's account and without a WSOL account, the floor holders at 1.2 x their floor, the named
    /// holder with his whole bag, our wallet on the guard's list, tip accounts funded
    fn reset(&mut self) {
        for (k, v) in self.base.clone() { self.svm.set_account(k, v).unwrap(); }
        self.svm.set_account(self.user, Account { lamports: 50_000_000_000, rent_epoch: u64::MAX, ..Default::default() }).unwrap();
        for k in [self.ata, self.wsol] { self.svm.set_account(k, Account::default()).unwrap(); }
        for (k, f) in self.holders.clone() { self.hold(k, f * 12 / 10 * UNIT); }
        self.hold(self.named, BAG * UNIT);
        let (key, bump) = Address::find_program_address(&[&AL_SEED], &a(GUARD));
        assert_eq!(key, a(LIST));
        let mut d = vec![0u8; AL_LEN];
        d[..32].copy_from_slice(&[9; 32]); d[32] = bump; d[33] = 1; d[34..66].copy_from_slice(self.user.as_ref());
        self.svm.set_account(key, Account { lamports: 5_000_000, data: d, owner: a(GUARD), executable: false, rent_epoch: u64::MAX }).unwrap();
        for k in [self.lane, self.jito] { self.svm.set_account(k, Account { lamports: 1_000_000_000, ..Default::default() }).unwrap(); }
        self.svm.warp_to_slot(SLOT);
    }
    /// `k` is a Token-2022 account of our mint holding `raw`
    fn hold(&mut self, k: Address, raw: u64) { let m = self.mint; self.tok(k, &m, raw, a(T22)); }
    fn tok(&mut self, k: Address, mint: &Address, raw: u64, owner: Address) {
        let mut d = vec![0u8; 170];
        d[..32].copy_from_slice(mint.as_ref()); d[64..72].copy_from_slice(&raw.to_le_bytes()); d[108] = 1; d[165] = 2;
        self.svm.set_account(k, Account { lamports: 2_000_000, data: d, owner, executable: false, rent_epoch: u64::MAX }).unwrap();
    }
    fn lam(&self, k: Address) -> i64 { self.svm.get_account(&k).map_or(0, |x| x.lamports as i64) }
    fn tokens(&self) -> u64 { self.svm.get_account(&self.ata).filter(|x| x.data.len() >= 72).map_or(0, |x| u64::from_le_bytes(x.data[64..72].try_into().unwrap())) }
    fn cv(&self) -> u64 { self.svm.get_account(&self.curve).map_or(0, |x| u64::from_le_bytes(x.data[16..24].try_into().unwrap())) }
    fn tx(&self, name: &str) -> VersionedTransaction { wincode::deserialize(self.tx.get(name).unwrap_or_else(|| panic!("no tx {name}"))).expect("agave reads the engine's bytes") }
    /// the transaction with its SIZE instruction's data replaced by `args` and its account indices changed by `f`
    fn with(&self, name: &str, args: &SizeArgs, f: impl FnOnce(&mut Vec<u8>, &mut Vec<u8>)) -> VersionedTransaction {
        let mut t = self.tx(name);
        let VersionedMessage::V0(m) = &mut t.message else { panic!("v0") };
        let g = m.account_keys.iter().position(|k| *k == a(GUARD)).unwrap() as u8;
        let ix = m.instructions.iter_mut().find(|i| i.program_id_index == g && i.data.first() == Some(&OP_SIZE)).expect("a SIZE instruction");
        ix.data = size_data(args);
        f(&mut ix.accounts, &mut ix.data);
        t
    }
    fn key_index(&self, name: &str, k: &Address) -> u8 { let t = self.tx(name); let VersionedMessage::V0(m) = &t.message else { panic!() }; m.account_keys.iter().position(|x| x == k).unwrap() as u8 }
    fn run(&mut self, t: VersionedTransaction) -> R {
        let k = [self.user, self.lane, self.jito];
        let (b, v0) = (k.map(|k| self.lam(k)), self.cv() as i64);
        self.svm.expire_blockhash();
        let (err, cu) = match self.svm.send_transaction(t) { Ok(m) => (None, m.compute_units_consumed), Err(f) => { if std::env::var("SHOW").is_ok() { eprintln!("{:?}\n{}", f.err, f.meta.logs.join("\n")); } (Some(format!("{:?}", f.err)), f.meta.compute_units_consumed) } };
        let n = k.map(|k| self.lam(k));
        R { err, cu, wallet: n[0] - b[0], lane: n[1] - b[1], jito: n[2] - b[2], tokens: self.tokens(), dv: self.cv() as i64 - v0 }
    }
    /// the depth numbers that put the recorded curve into class 0 / 1 / 2
    fn class(&self, c: u8) -> (u32, u16) { let q = (self.vsol >> SZ_V_SHIFT) as u32; match c { 0 => (q - 1, 0), 1 => (q, 1), _ => (q + 5, 5) } }
}
/// our own failure of an instruction error text: (sub-reason, cell)
fn ours(e: &Option<String>) -> Option<(u8, u8)> {
    let s = e.as_ref()?;
    let c: u32 = s.split("Custom(").nth(1)?.split(')').next()?.parse().ok()?;
    size_fail(c)
}
fn ix_of(e: &Option<String>) -> Option<u32> { e.as_ref()?.split("InstructionError(").nth(1)?.split(',').next()?.parse().ok() }
fn say(what: &str, r: &R) { println!("{what:74} {:46} CU {:6} | wallet {:>12} lane {:>8} jito {:>8} | tokens {:>15} | curve {:+}", r.err.as_deref().unwrap_or("SUCCESS"), r.cu, r.wallet, r.lane, r.jito, r.tokens, r.dv); }

/// THE BYTES: which of the engine's tries fit one packet (1,232 bytes), by floors carried
#[test]
fn size104_bytes() {
    let Some(w) = W::new("DIP104_GUARD") else { return };
    println!("bytes of the engine's try by holder floors carried (8 .. 0); * = over 1,232, does not fit one packet. The run's loaded-data instruction and the lane's tip are in every try");
    let mut most = HashMap::new();
    for nm in ["today", "new", "in"] { for tn in ["plain", "tip"] {
        let v: Vec<(usize, usize)> = (0..=8usize).rev().filter_map(|nf| w.tx.get(&format!("{nm}.{tn}.f{nf}")).map(|b| (nf, b.len()))).collect();
        let fit = v.iter().filter(|x| x.1 <= 1232).map(|x| x.0).max();
        most.insert((nm, tn), fit);
        println!("  {:34} {} | most floors that fit: {:?}", match nm { "today" => "today's try (guard + pump's buy)", "new" => "SIZE, his account a NEW key", _ => "SIZE, his account one of the floors" }.to_string() + if tn == "tip" { " + Jito tip" } else { "" },
            v.iter().map(|x| format!("{}{}", x.1, if x.1 > 1232 { "*" } else { "" })).collect::<Vec<_>>().join(" "), fit);
    } }
    let b = |n: &str| w.tx[n].len() as i64;
    // SIZE in the buy's place: 30 data bytes and 18 account indices for the buy's 25 and 17 = 6 bytes more; a new key 32 more
    assert_eq!((b("in.plain.f4") - b("today.plain.f4"), b("new.plain.f4") - b("today.plain.f4"), b("today.tip.f4") - b("today.plain.f4"), b("today.plain.f5") - b("today.plain.f4")), (6, 38, 49, 37));
    assert_eq!((most[&("today", "plain")], most[&("today", "tip")]), (Some(8), Some(6)), "today: 8 floors, 6 with a tip (r148's real tries: 1,231 and 1,206 bytes)");
    assert_eq!((most[&("new", "plain")], most[&("in", "plain")], most[&("new", "tip")], most[&("in", "tip")]), (Some(7), Some(7), Some(5), Some(6)));
    assert_eq!((b("today.plain.f8"), b("today.tip.f6"), b("new.plain.f7"), b("in.plain.f7")), (1231, 1206, 1232, 1200));
}

/// EVERY CELL OF THE TABLE on the real pump program: his balance and the curve's depth pick one of the three written sizes; the middle size buys exactly what
/// today's try buys for the same money; both sides of the holder's line and of the two depth lines
#[test]
fn size104_every_cell_and_line() {
    let Some(mut w) = W::new("DIP104_GUARD") else { return };
    let base = w.args;
    assert_eq!((base.ceil, base.spend, base.map), (7_500_000, [7_500, 4_900, 2_500], size_map([2, 2, 1, 1, 0, 0])));
    // today's try at 0.49: what the middle size must be
    w.reset();
    let today = w.run(w.tx("today.plain.f7")); say("TODAY'S TRY, 0.49 SOL", &today);
    assert!(today.err.is_none() && today.tokens > 0 && today.lane == LANE);
    let spend = [750_000_000i64, 490_000_000, 250_000_000];
    let mut cu = Vec::new();
    for (sold, held) in [(false, BAG), (true, BAG / 2), (true, 0)] { for class in 0..3u8 {
        let (v1, dv) = w.class(class);
        let args = SizeArgs { v1, dv, ..base };
        let cell = sold as u8 * 3 + class;
        let pair = [2usize, 2, 1, 1, 0, 0][cell as usize];
        w.reset(); let n = w.named; w.hold(n, held * UNIT);
        let r = w.run(w.with("new.plain.f7", &args, |_, _| ()));
        say(&format!("cell {cell} (he {} {held} of {BAG} M, depth class {class}) -> {} {}", if sold { "sold: holds" } else { "holds" }, ["TOP", "MIDDLE", "LOW"][pair], spend[pair] as f64 / 1e9), &r);
        assert!(r.err.is_none() && r.tokens > 0 && r.lane == LANE && r.jito == 0, "{r:?}");
        // the wallet paid exactly this size more or less than today's 0.49; the middle size is today's buy to the token and the lamport
        assert_eq!(r.wallet - today.wallet, -(spend[pair] - 490_000_000), "cell {cell}: {r:?}");
        if pair == 1 { assert_eq!((r.tokens, r.dv), (today.tokens, today.dv)); } else { assert_eq!(r.tokens > today.tokens, pair == 0); }
        cu.push(r.cu);
    } }
    println!("compute units of a fill with SIZE, by cell: {cu:?}; today's try: {}; the most SIZE adds: {}", today.cu, cu.iter().max().unwrap() - today.cu);
    // THE HOLDER'S LINE: exactly 7,500,000 tokens left = sold; one raw unit more = not sold (class 2: MIDDLE v TOP)
    let (v1, dv) = w.class(2);
    let args = SizeArgs { v1, dv, ..base };
    for (raw, pair) in [(7_500_000 * UNIT, 0usize), (7_500_000 * UNIT + 1, 1)] {
        w.reset(); let n = w.named; w.hold(n, raw);
        let r = w.run(w.with("new.plain.f7", &args, |_, _| ())); say(&format!("he holds {raw} raw (the line: {}): {}", 7_500_000 * UNIT, ["TOP", "MIDDLE"][pair]), &r);
        assert_eq!((r.err.is_none(), r.wallet - today.wallet), (true, -(spend[pair] - 490_000_000)));
    }
    // THE DEPTH LINES in the program's unit: the curve exactly at the line = deep; the line one unit lower = not
    let q = (w.vsol >> SZ_V_SHIFT) as u32;
    for (v1, dv, held, pair, what) in [(q, 0u16, BAG / 2, 0usize, "sold, the curve AT the first line: TOP"), (q - 1, 0, BAG / 2, 1, "sold, one unit above it: MIDDLE"),
        (q + 9, 9, BAG, 1, "not sold, the curve AT the second line: MIDDLE"), (q + 9, 10, BAG, 2, "not sold, one unit above it: LOW")] {
        w.reset(); let n = w.named; w.hold(n, held * UNIT);
        let r = w.run(w.with("new.plain.f7", &SizeArgs { v1, dv, ..base }, |_, _| ())); say(what, &r);
        assert_eq!((r.err.is_none(), r.wallet - today.wallet), (true, -(spend[pair] - 490_000_000)), "{what}");
    }
    // the engine's own numbers on the recorded curve (the limit 10 % above the price: 0.75 SOL and 1.5 SOL under it are both passed): class 2
    w.reset();
    let r = w.run(w.tx("new.plain.f7")); say("the engine's own bytes, he holds his bag: MIDDLE", &r);
    assert_eq!((r.err.is_none(), r.wallet - today.wallet, r.tokens), (true, 0, today.tokens));
    // HIS ACCOUNT ONE OF THE FLOOR ACCOUNTS (no new key): the same pick; he sold 30 %: one floor broken (two are allowed) and the TOP size
    w.reset(); let k0 = w.holders[0].0; w.hold(k0, 7_000_000 * UNIT);
    let r = w.run(w.tx("in.plain.f7")); say("his account is floor account 0, he holds 7.0 M of 10 M: TOP", &r);
    assert_eq!((r.err.is_none(), r.wallet - today.wallet), (true, -(spend[0] - 490_000_000)));
    // WITH A JITO TIP behind it: paid once by the fill
    w.reset(); let n = w.named; w.hold(n, 0);
    let r = w.run(w.tx("new.tip.f5")); say("with a 2,500,000 Jito tip, he sold everything: TOP", &r);
    assert_eq!((r.err.is_none(), r.jito, r.lane), (true, 2_500_000, LANE));
}

/// WHAT CAN GO WRONG: nothing is bought, nothing but the fee is paid, and the error says which check it was
#[test]
fn size104_failures() {
    let Some(mut w) = W::new("DIP104_GUARD") else { return };
    let base = w.args;
    let (v1, dv) = w.class(2);
    let deep = SizeArgs { v1, dv, ..base };
    let fee_only = |r: &R| r.wallet == -FEE && r.lane == 0 && r.jito == 0 && r.tokens == 0 && r.dv == 0;
    let size_ix = 5u32; // CU limit, CU price, guard, token account, WSOL account, SIZE
    let mut n = 0;
    // ---- A FAILED BUY INSIDE: pump's own error comes out unchanged, at SIZE's place in the transaction
    // the price above the limit: more tokens asked for than the money buys (pump's 6042), for each of the three sizes
    for (held, class, what) in [(0, 2u8, "TOP"), (BAG, 2, "MIDDLE"), (BAG, 0, "LOW")] {
        let (v1, dv) = w.class(class);
        w.reset(); let nm = w.named; w.hold(nm, held * UNIT);
        let r = w.run(w.with("new.tip.f5", &SizeArgs { v1, dv, min_out: [900_000_000; 3], ..base }, |_, _| ())); say(&format!("the price above the limit, the {what} size (a 2.5 M tip in the try)"), &r); n += 1;
        assert!(r.err.as_ref().unwrap().contains(&format!("InstructionError({size_ix}, Custom(6042))")) && fee_only(&r), "{r:?}");
    }
    // the curve is complete (migrated)
    w.reset(); { let c = w.curve; let mut x = w.svm.get_account(&c).unwrap(); x.data[48] = 1; w.svm.set_account(c, x).unwrap(); }
    let r = w.run(w.with("new.plain.f7", &deep, |_, _| ())); say("the curve is complete", &r); n += 1;
    assert!(ix_of(&r.err) == Some(size_ix) && ours(&r.err).is_none() && fee_only(&r), "{r:?}");
    // the wallet cannot pay the size that was picked
    w.reset(); let u = w.user; w.svm.set_account(u, Account { lamports: 300_000_000, rent_epoch: u64::MAX, ..Default::default() }).unwrap();
    let r = w.run(w.with("new.plain.f7", &deep, |_, _| ())); say("the wallet holds 0.3 SOL, the MIDDLE size is 0.49", &r); n += 1;
    assert!(r.err.is_some() && r.lane == 0 && r.tokens == 0 && r.dv == 0, "{r:?}");
    // a second try after our own fill: our token account exists: it fails BEFORE SIZE
    w.reset(); let r1 = w.run(w.with("new.plain.f7", &deep, |_, _| ())); assert!(r1.err.is_none());
    let r = w.run(w.with("new.plain.f7", &deep, |_, _| ())); say("a second try after our own fill", &r); n += 1;
    assert!(ix_of(&r.err) == Some(3) && r.wallet == -FEE && r.tokens == r1.tokens && r.dv == 0, "{r:?}");
    // after the deadline / three floor holders gone: our ASSERT stops it before SIZE, as today
    w.reset(); w.svm.warp_to_slot(SLOT + 2);
    let r = w.run(w.with("new.plain.f7", &deep, |_, _| ())); say("after its deadline (our ASSERT, unchanged)", &r); n += 1;
    assert!(ix_of(&r.err) == Some(2) && fee_only(&r), "{r:?}");
    w.reset(); for i in 0..3 { let k = w.holders[i].0; w.hold(k, 0); }
    let r = w.run(w.with("new.plain.f7", &deep, |_, _| ())); say("three floor holders gone (our ASSERT, unchanged)", &r); n += 1;
    assert!(ix_of(&r.err) == Some(2) && fee_only(&r), "{r:?}");
    // ---- NO BUY IN THE CELL: the map says 3, or the cell's size is 0: SIZE's own code with the cell, the fee only
    w.reset(); let nm = w.named; w.hold(nm, 0);
    let r = w.run(w.with("new.plain.f7", &SizeArgs { map: size_map([2, 2, 1, 1, 0, 3]), ..deep }, |_, _| ())); say("the map says no buy in cell 5", &r); n += 1;
    assert!(ours(&r.err) == Some((Z_NOBUY, 5)) && ix_of(&r.err) == Some(size_ix) && fee_only(&r), "{r:?}");
    w.reset();
    let r = w.run(w.with("new.plain.f7", &SizeArgs { spend: [7_500, 0, 2_500], ..deep }, |_, _| ())); say("the middle size is 0 (cell 2)", &r); n += 1;
    assert!(ours(&r.err) == Some((Z_NOBUY, 2)) && fee_only(&r), "{r:?}");
    // ---- THE NAMED HOLDER'S ACCOUNT
    // another mint's token account in his place (an EMPTY one would read "he sold"): refused
    w.reset(); let (nm, other) = (w.named, a(T22)); w.tok(nm, &other, 0, a(T22));
    let r = w.run(w.with("new.plain.f7", &deep, |_, _| ())); say("ANOTHER MINT'S empty token account in his place", &r); n += 1;
    assert!(ours(&r.err) == Some((Z_HOLDER, 0)) && fee_only(&r), "{r:?}");
    // an account of an attacker's program dressed as his token account with nothing in it: refused
    w.reset(); let (nm, m) = (w.named, w.mint); w.tok(nm, &m, 0, a(LIST));
    let r = w.run(w.with("new.plain.f7", &deep, |_, _| ())); say("an account of ANOTHER PROGRAM dressed as his, amount 0", &r); n += 1;
    assert!(ours(&r.err) == Some((Z_HOLDER, 0)) && fee_only(&r), "{r:?}");
    // the mint itself, the curve's own token account (a real token account of this mint, far above any ceiling: "not sold", the buy goes on at that cell's size)
    let (mi, cta) = (w.key_index("new.plain.f7", &w.mint.clone()), w.svm.get_account(&w.curve).map(|_| 0u8).unwrap_or(0));
    let _ = cta;
    w.reset();
    let r = w.run(w.with("new.plain.f7", &deep, |acc, _| acc[SZ_HOLDER] = mi)); say("the MINT account in his place", &r); n += 1;
    assert!(ours(&r.err) == Some((Z_HOLDER, 0)) && fee_only(&r), "{r:?}");
    // his account closed (he sold everything and closed it), and the same address with a few lamports sent to it: 0 = sold
    for (lam, what) in [(0u64, "his account is CLOSED: he sold (TOP)"), (5_000_000, "his closed account's address was sent lamports: still sold (TOP)")] {
        w.reset(); let nm = w.named; w.svm.set_account(nm, Account { lamports: lam, ..Default::default() }).unwrap();
        let r = w.run(w.with("new.plain.f7", &deep, |_, _| ())); say(what, &r); n += 1;
        assert!(r.err.is_none() && r.tokens > 0, "{r:?}");
    }
    // ---- WRONG ACCOUNTS
    let sysi = w.key_index("new.plain.f7", &a("11111111111111111111111111111111"));
    w.reset();
    let r = w.run(w.with("new.plain.f7", &deep, |acc, _| acc[SZ_PUMP] = sysi)); say("account 16 is not the pump program", &r); n += 1;
    assert!(ours(&r.err) == Some((Z_PUMP, 0)) && fee_only(&r), "{r:?}");
    w.reset();
    let r = w.run(w.with("new.plain.f7", &deep, |acc, _| { acc.pop(); })); say("17 accounts (his account missing)", &r); n += 1;
    assert!(ours(&r.err) == Some((Z_ACCOUNTS, 0)) && fee_only(&r), "{r:?}");
    w.reset();
    let r = w.run(w.with("new.plain.f7", &deep, |acc, _| acc.push(sysi))); say("19 accounts", &r); n += 1;
    assert!(ours(&r.err) == Some((Z_ACCOUNTS, 0)) && fee_only(&r), "{r:?}");
    w.reset();
    let r = w.run(w.with("new.plain.f7", &deep, |acc, _| acc[SZ_CURVE] = sysi)); say("the system program in the curve's place", &r); n += 1;
    assert!(ours(&r.err) == Some((Z_CURVE, 0)) && fee_only(&r), "{r:?}");
    // another token's curve / a wrong account anywhere in pump's list: SIZE may pick a size, pump itself refuses the buy
    w.reset();
    let r = w.run(w.with("new.plain.f7", &deep, |acc, _| acc.swap(6, 7))); say("two of pump's accounts swapped", &r); n += 1;
    assert!(ix_of(&r.err) == Some(size_ix) && ours(&r.err).is_none() && fee_only(&r), "{r:?}");
    // ---- THE SAME ACCOUNT TWICE in SIZE's own list
    // the curve's own token account (pump's account 6) in his place: a real token account of this mint that holds far more than any ceiling = "not sold"
    w.reset();
    let r = w.run(w.with("new.plain.f7", &deep, |acc, _| acc[SZ_HOLDER] = acc[6])); say("the curve's own token account in his place: not sold (MIDDLE)", &r); n += 1;
    assert!(r.err.is_none() && r.tokens > 0 && r.dv == 483_950_617, "{r:?}");
    // one of pump's accounts given twice: pump refuses the buy
    w.reset();
    let r = w.run(w.with("new.plain.f7", &deep, |acc, _| acc[7] = acc[6])); say("pump's account 7 is account 6 again", &r); n += 1;
    assert!(ix_of(&r.err) == Some(size_ix) && ours(&r.err).is_none() && fee_only(&r), "{r:?}");
    // ---- ANOTHER UNKNOWN OP with 18 accounts: the old answer "unknown op"
    w.reset();
    let r = w.run(w.with("new.plain.f7", &deep, |_, d| d[0] = 0x5c)); say("an op nobody knows, 18 accounts", &r); n += 1;
    assert!(ix_of(&r.err) == Some(size_ix) && r.err.as_ref().unwrap().contains(&format!("Custom({})", code(Fail::new(K_DATA, D_OP)))) && fee_only(&r), "{r:?}");
    // the same with 19 accounts whose last is the 18th again (a repeat past pump's 17): still the old answer; with SIZE's own op: "accounts"
    w.reset();
    let r = w.run(w.with("new.plain.f7", &deep, |acc, d| { acc.push(acc[SZ_HOLDER]); d[0] = 0x5c; })); say("an op nobody knows, 19 accounts, the last one a repeat", &r); n += 1;
    assert!(r.err.as_ref().unwrap().contains(&format!("Custom({})", code(Fail::new(K_DATA, D_OP)))) && fee_only(&r), "{r:?}");
    w.reset();
    let r = w.run(w.with("new.plain.f7", &deep, |acc, _| acc.push(acc[SZ_HOLDER]))); say("SIZE with 19 accounts, the last one a repeat", &r); n += 1;
    assert!(ours(&r.err) == Some((Z_ACCOUNTS, 0)) && fee_only(&r), "{r:?}");
    // ---- WRONG DATA
    for (what, f) in [("29 data bytes", Box::new(|d: &mut Vec<u8>| { d.pop(); }) as Box<dyn Fn(&mut Vec<u8>)>), ("31 data bytes", Box::new(|d: &mut Vec<u8>| d.push(0))), ("the map's high bits set", Box::new(|d: &mut Vec<u8>| d[11] |= 0x80))] {
        w.reset();
        let r = w.run(w.with("new.plain.f7", &deep, |_, d| f(d))); say(what, &r); n += 1;
        assert!(ours(&r.err) == Some((Z_DATA, 0)) && fee_only(&r), "{what}: {r:?}");
    }
    println!("{n} runs");
}

/// THE COMPUTE UNITS, and that today's try costs the same on v0.6 as on v0.5: the old instruction's path is not touched
#[test]
fn size104_compute_and_old_path() {
    let (Some(mut w6), Some(mut w5)) = (W::new("DIP104_GUARD"), W::new("DIP104_GUARD_OLD")) else { return };
    let mut rows = Vec::new();
    let mut old = Vec::new();
    for nf in [8usize, 7, 6, 0] {
        for (name, wsol) in [("WSOL account made", false), ("WSOL account there", true)] {
            // (SIZE with lines so wide that the curve is in the deepest class before and after the first buy: he holds his bag, so the MIDDLE size, today's)
            let run = |w: &mut W, tx: &str| {
                let t = |w: &W| if tx.starts_with("new") { w.with(tx, &SizeArgs { v1: 0xff_ffff, dv: 0, ..w.args }, |_, _| ()) } else { w.tx(tx) };
                w.reset(); if wsol { let r = w.run(t(w)); assert!(r.err.is_none()); let k = w.ata; w.svm.set_account(k, Account::default()).unwrap(); } w.run(t(w)) };
            let (t5, t6) = (run(&mut w5, &format!("today.plain.f{nf}")), run(&mut w6, &format!("today.plain.f{nf}")));
            // the old instruction on v0.6: the same result to the lamport and the token; v0.5's code and one compare behind it
            assert!(t5.err.is_none() && (t5.wallet, t5.tokens, t5.dv, t5.lane) == (t6.wallet, t6.tokens, t6.dv, t6.lane) && t6.cu >= t5.cu && t6.cu - t5.cu <= OLD_PATH_CU, "today's try on v0.5 and v0.6: {t5:?} {t6:?}");
            old.push(t6.cu - t5.cu);
            if nf > 7 { rows.push((nf, name, t6.cu, None)); continue; }
            let s6 = run(&mut w6, &format!("new.plain.f{nf}"));
            assert!(s6.err.is_none() && s6.tokens == t6.tokens);
            rows.push((nf, name, t6.cu, Some(s6.cu)));
        }
    }
    println!("today's try (our ASSERT + pump's buy) on v0.6 less on v0.5, compute units, by shape: {old:?}");
    assert!(old.iter().all(|d| *d == old[0]), "the same on every shape: one compare behind the old code");
    // a FAILED old try too (after its deadline; three floor holders gone): the same error, the same units but for that compare
    for late in [true, false] {
        let mut go = |w: &mut W| { w.reset(); if late { w.svm.warp_to_slot(SLOT + 2); } else { for i in 0..3 { let k = w.holders[i].0; w.hold(k, 0); } } w.run(w.tx("today.plain.f8")) };
        let (a, b) = (go(&mut w5), go(&mut w6));
        assert!(a.err.is_some() && a.err == b.err && a.wallet == b.wallet && b.cu >= a.cu && b.cu - a.cu <= OLD_PATH_CU, "{a:?} {b:?}");
        println!("  a failed old try ({}): {:?}, v0.5 {} CU, v0.6 {} CU", if late { "after its deadline" } else { "three floor holders gone" }, a.err.as_deref().unwrap_or(""), a.cu, b.cu);
    }
    println!("compute units of a FILL (the whole transaction), CU limit 110,000:");
    for (nf, name, t, s) in &rows { println!("  {nf} floors, {name:18}: today's try {t} on v0.6 (2 fewer on v0.5){}", s.map_or(String::new(), |s| format!(" | with SIZE {s} = +{}", s - t))); }
    let add = rows.iter().filter_map(|r| r.3.map(|s| s - r.2)).max().unwrap();
    let most = rows.iter().filter_map(|r| r.3).max().unwrap();
    assert!(add < 6_000 && most < 110_000, "SIZE adds {add} CU; the most a fill used {most}");
    // a failed try's units: what the leader's block gives up for it
    w6.reset(); w6.svm.warp_to_slot(SLOT + 2);
    let late = w6.run(w6.tx("new.plain.f7"));
    w6.reset();
    let (v1, dv) = w6.class(2);
    let price = w6.run(w6.with("new.plain.f7", &SizeArgs { v1, dv, min_out: [900_000_000; 3], ..w6.args }, |_, _| ()));
    println!("a FAILED try with SIZE: after its deadline {} CU; the price above the limit {} CU; SIZE adds at most {add} CU to a fill, the largest fill here {most}", late.cu, price.cu);
    // a v0.5 program refuses the new instruction outright: nothing is bought (a try sent before the upgrade costs its fee)
    w5.reset();
    let r = w5.run(w5.tx("new.plain.f7")); say("the SIZE try on the OLD program (v0.5)", &r);
    assert!(ix_of(&r.err) == Some(5) && r.wallet == -FEE && r.tokens == 0, "{r:?}");
}
