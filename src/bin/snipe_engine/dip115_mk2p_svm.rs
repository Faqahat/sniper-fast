// =====================================================================================================================
// dip115 (coordinator's order of 29 Dec): A POOL BUY WITH THE SELLER CHECK OF THE GUARD THAT IS DEPLOYED TODAY (v0.4, sha256 58767be5..), one name a try, in LiteSVM with the real PumpSwap and fee programs
// (program/pp1-svm). One guard instruction holds BOTH conditions, the last valid slot and the holder's balance; it stands where the pool buy's slot check stands today. Printed: bytes and compute units of the whole
// signed transaction. TEST numbers: nothing here touches a network. P32_SVM=<pp1-svm binary> cargo test .. dip115_pool_buy_with_the_seller_check -- --ignored --nocapture
// =====================================================================================================================
use super::super::super::ps101_sl1live::guard;
use super::super::super::ps43_guard::HSet;
use super::*;
use snipe_guard::client as sgc;
const HIS: u8 = 21;
/// his token account of the coin with `bal` in it, as the coin's own token program keeps it
fn his_acc(prog: &Pk, mint: &Pk, bal: u64) -> Acc { let mut a = token_acc(mint, &pubk(HIS), 0); a.data[64..72].copy_from_slice(&bal.to_le_bytes()); a.data[109..121].fill(0); a.owner = *prog; a }
fn is_buy(e: &[u8]) -> bool { e[..8] == gd::EV_BUY }

#[test]
#[ignore = "needs P32_SVM (the program/pp1-svm binary)"]
fn dip115_pool_buy_with_the_seller_check() {
    let (sets, _) = sets(); let gp = pk("CYBERjpcrxMLkZyuvP3D3aEKpvuTKHiwwU8cvT5TudiZ"); let so = format!("{}/snipe-guard/release/snipe_guard_v04.so", root()); assert!(arbx::seer::sha256_hex(&std::fs::read(&so).unwrap()).starts_with("58767be5"), "the deployed guard's code"); let tip = pk(arbx::send::known_tip_accounts(arbx::config::SendKind::Helius)[0]); let (mut n, mut bytes, mut most) = (0, Vec::new(), 0u64);
    let (al, bump) = arbx::pda::find_program_address(&[&snipe_guard::logic::AL_SEED], &gp); let me = pubk(ME);
    for (set, fxs) in sets.iter().filter(|s| s.0.new) { for fx in fxs {
        if fx.p()[244] == 1 || fx.name == "9qKx" { continue; }
        for listed in [true, false] { for size in [1_500_000_000u64, 500_000_000] {
            let mut vm = vm_for(set, fx); assert!(vm.ask(&format!("prog {} {so}", b58(&gp))).starts_with("ok")); if listed { let mut d = vec![0u8; snipe_guard::logic::AL_LEN]; d[..32].copy_from_slice(&[9; 32]); d[32] = bump; d[33] = 1; d[34..66].copy_from_slice(&me); vm.put(&al, &Acc { owner: gp, lam: 5_000_000, data: d }); }
            let id = fx.id(); let k = gd::PoolKeys::new(id.pool, id.mint, id.coin_creator, id.base_prog); let rc = { let c = vm.get(&gd::GLOBAL_CONFIG).unwrap().data; let mut r = gd::Recipients::from_global(&c).unwrap(); if fx.p()[243] == 1 { r.protocol = (0..7).map(|i| c[418 + 32 * i..450 + 32 * i].try_into().unwrap()).collect(); } r }; let g = guard(gp, listed.then_some(al)); let bag = 20_000_000_000_000u64; let hi = bag / 10; let his = arbx::pda::ata(&pubk(HIS), &id.mint, &id.base_prog); let ata = arbx::pda::ata(&me, &id.mint, &id.base_prog);
            let raw = |i: u64, min: u64, tipped: bool| { let c = g.ix(me, S0 + 2, &HSet::default(), 0, Some((his, hi))); let mut v = gd::buy_tx_ixs(&k, me, &rc, size, min, 220_000, 1 + i, Some(c)); if tipped { v.push(build::transfer_ix(me, tip, 1_000_000)); } build::sign(&build::compile_v0(me, &v, [0x5B; 32], &[], &[]).unwrap(), &key(ME)) };
            let today = { let mut v = gd::buy_tx_ixs(&k, me, &rc, size, 1, 220_000, 1, Some(guard_ix_enc(GuardEnc { disc: 0, op: 0, acct: false }, S0 + 2))); let a = build::sign(&build::compile_v0(me, &v, [0x5B; 32], &[], &[]).unwrap(), &key(ME)).len(); v.push(build::transfer_ix(me, tip, 1_000_000)); (a, build::sign(&build::compile_v0(me, &v, [0x5B; 32], &[], &[]).unwrap(), &key(ME)).len()) };
            let (bare, len) = (raw(0, 1, false).len(), raw(0, 1, true).len()); if size == 1_500_000_000 { println!("BYTES {:22} {:10} wallet {} | with the seller check: {bare} without a tip, {len} with one | today's pool buy (slot check alone): {} / {}", fx.name, if id.base_prog == *arbx::pda::TOKEN_PROGRAM { "Token" } else { "Token-2022" }, if listed { "on the list " } else { "compiled in " }, today.0, today.1); }
            bytes.push(bare); if !listed { continue; } let tipped = len <= 1232; if bare > 1232 { println!("DOES NOT FIT"); continue; } let len = if tipped { len } else { bare };
            // what his account holds when our try runs -> what must happen. The limit stands wide open here (min 1) unless the case is about it
            let cases: [(&str, Option<u64>, u64, u64, &str); 9] = [("he did not sell", Some(bag), S0 + 1, 1, "guard"), ("he sold half", Some(bag / 2), S0 + 1, 1, "guard"), ("he sold 89.99 %", Some(hi + 1), S0 + 1, 1, "guard"), ("he sold all and got a fifth back", Some(bag / 5), S0 + 1, 1, "guard"), ("he bought more", Some(bag * 2), S0 + 1, 1, "guard"),
                ("he sold 90 %, a slot too late", Some(hi), S0 + 3, 1, "guard"), ("he sold 90 %, the price is over the limit", Some(hi), S0 + 1, u64::MAX / 4, "price"), ("he sold 90 %", Some(hi), S0 + 2, 1, "buy"), ("he sold everything", Some(0), S0 + 1, 1, "have")];
            let mut said = Vec::new();
            for (i, (what, bal, slot, min, want)) in cases.iter().enumerate() {
                vm.at(*slot); vm.put(&his, &his_acc(&id.base_prog, &id.mint, bal.unwrap())); let (l0, t0) = (vm.lam(&me), vm.tok(&ata)); let x = vm.tx(&raw(i as u64, *min, tipped)); let (l1, t1) = (vm.lam(&me), vm.tok(&ata)); let code = x.code.unwrap_or(0);
                let got = if x.ok { "buy" } else if x.ix == Some(2) && sgc::decode(code).is_some() { "guard" } else if x.ix == Some(3) { "have" } else if x.ix == Some(7) { "price" } else { "other" }; assert_eq!(got, *want, "{} {what}: {x:?}", fx.name);
                if x.ok { most = most.max(x.cu); assert!(t1 > t0 && x.evs.iter().any(|e| is_buy(e)) && l0 - l1 >= size, "{what}"); } else { assert_eq!((t1, l0 - l1), (t0, x.fee), "{what}: a refused try costs its fee alone, the tip stays"); } n += 1; said.push(format!("{what}: {got}{} {} CU", if got == "guard" { format!(" (kind {})", sgc::decode(code).unwrap().kind) } else { String::new() }, x.cu));
            }
            // his account closed: nothing of his is left. A new wallet of ours buys again
            println!("{:22} {:.1} SOL, {} coin, {len} bytes{}: {}", fx.name, size as f64 / 1e9, if id.base_prog == *arbx::pda::TOKEN_PROGRAM { "Token" } else { "Token-2022" }, if tipped { " with a tip" } else { " (no tip)" }, said.join(" | "));
        } }
    } }
    bytes.sort(); println!("TEST: {n} cases; bytes {:?} .. {:?} of 1232 (the wallet on the program's list: one account more); most compute units of a buy {most}", bytes[0], bytes[bytes.len() - 1]); assert!(n >= 9);
}

/// THE TWO WAYS TO MAKE ROOM FOR A TIP (coordinator's order of 29 Dec): T is what the engine's pool buys use since; W was only measured. The sale never names a table:
///   T  one lookup table that holds only what every pool buy shares (programs, configs, the 15 + 8 fee recipients with their SOL accounts, our own standing accounts, the guard's list)
///   W  a standing wrapped-SOL account of our wallet: no create / transfer / sync in front of the buy, no close behind it
/// Every case with a tip and our wallet on the guard's list; today's instructions beside them. Nothing here touches a network
#[test]
#[ignore = "needs P32_SVM (the program/pp1-svm binary)"]
fn dip115_pool_buy_two_ways_to_fit_a_tip() {
    let (sets, _) = sets(); let gp = pk("CYBERjpcrxMLkZyuvP3D3aEKpvuTKHiwwU8cvT5TudiZ"); let so = format!("{}/snipe-guard/release/snipe_guard_v04.so", root()); let tip = pk(arbx::send::known_tip_accounts(arbx::config::SendKind::Helius)[0]);
    let (al, bump) = arbx::pda::find_program_address(&[&snipe_guard::logic::AL_SEED], &gp); let me = pubk(ME); let wsol = arbx::pda::ata(&me, &gd::WSOL, &arbx::pda::TOKEN_PROGRAM); let (tk, uva) = (*arbx::pda::TOKEN_PROGRAM, gd::uva(&me)); let mut sum: BTreeMap<String, (usize, usize, u64, u64)> = BTreeMap::new(); let mut n = 0; let mut sales: BTreeMap<String, (usize, usize)> = BTreeMap::new();
    for (set, fxs) in sets.iter().filter(|s| s.0.new) { for fx in fxs {
        if fx.p()[244] == 1 || fx.name == "9qKx" { continue; }
        for way in ["today", "T", "W", "T+W"] {
            let mut vm = vm_for(set, fx); assert!(vm.ask(&format!("prog {} {so}", b58(&gp))).starts_with("ok")); let mut d = vec![0u8; snipe_guard::logic::AL_LEN]; d[..32].copy_from_slice(&[9; 32]); d[32] = bump; d[33] = 1; d[34..66].copy_from_slice(&me); vm.put(&al, &Acc { owner: gp, lam: 5_000_000, data: d });
            let c = vm.get(&gd::GLOBAL_CONFIG).unwrap().data; let all = gd::Recipients::from_global(&c).unwrap(); let may: Vec<Pk> = arbx::build::decode_pump_global(&c).unwrap().reserved; let mut rc = all.clone(); if fx.p()[243] == 1 { rc.protocol = may.clone(); }
            // THE ENGINE'S OWN LIST (src/markhor_alt.rs), and what the program accepts today is all in it
            let addr: Vec<Pk> = arbx::markhor_alt::list(&me, Some(al)).iter().map(|e| e.key).collect(); for x in all.protocol.iter().chain(&may).chain(&all.buyback) { assert!(addr.contains(x) && addr.contains(&arbx::pda::ata(x, &gd::WSOL, &tk))); }
            let tkey: Pk = [0xA7; 32]; let table = build::Alt::new(tkey, &addr); let mut td = vec![0u8; arbx::buy_alt::HEADER]; td[0..4].copy_from_slice(&1u32.to_le_bytes()); td[4..12].copy_from_slice(&u64::MAX.to_le_bytes()); td[12..20].copy_from_slice(&(S0 - 100).to_le_bytes()); td[21] = 1; td[22..54].copy_from_slice(&[3; 32]); for a in &addr { td.extend(a); } let tb = td.len(); vm.put(&tkey, &Acc { owner: arbx::buy_alt::alt_program(), lam: 5_080 * (tb as u64 + 128), data: td });
            const PARK: u64 = 5_000_000_000; if way.contains('W') { vm.put(&wsol, &token_acc(&gd::WSOL, &me, PARK)); }
            let id = fx.id(); let k = gd::PoolKeys::new(id.pool, id.mint, id.coin_creator, id.base_prog); let g = guard(gp, Some(al)); let bag = 20_000_000_000_000u64; let hi = bag / 10; let his = arbx::pda::ata(&pubk(HIS), &id.mint, &id.base_prog); let ata = arbx::pda::ata(&me, &id.mint, &id.base_prog);
            let sign = |v: &[build::Ix], tab: bool| { let t: Vec<&build::Alt> = if tab && way.contains('T') { vec![&table] } else { vec![] }; build::sign(&build::compile_v0(me, v, [0x5B; 32], &t, &[tip]).unwrap(), &key(ME)) };
            let raw = |i: u64, spend: u64, min: u64| { let c = g.ix(me, S0 + 2, &HSet::default(), 0, Some((his, hi))); let mut v = gd::buy_tx_ixs(&k, me, &rc, spend, min, 220_000, 5_000_000 + i, Some(c)); if way.contains('W') { v = vec![v[0].clone(), v[1].clone(), v[2].clone(), v[3].clone(), v[7].clone()]; } v.push(build::transfer_ix(me, tip, 3_500_000)); sign(&v, true) };
            let buy_at = if way.contains('W') { 4 } else { 7 }; let size = 1_500_000_000u64; let len = raw(0, size, 1).len(); let kind = if id.base_prog == tk { "classic" } else { "Token-2022" };
            let sell = |i: u64, t: u64| { let mut v = gd::sell_tx_ixs(&k, me, &rc, t, 1, 220_000, 5_000_000 + i, true); if way.contains('W') { v.remove(4); v.remove(2); } v.push(build::transfer_ix(me, tip, 1_000_000)); sign(&v, false) };
            let e = sum.entry(format!("{kind:10} {way:5}")).or_insert((usize::MAX, 0, u64::MAX, 0)); e.0 = e.0.min(len); e.1 = e.1.max(len);
            if len > 1232 { if way != "today" { println!("{:22} {kind} {way}: {len} bytes DOES NOT FIT", fx.name); } continue; }
            let mut cases = vec![("he did not sell", bag, S0 + 1, size, 1, "guard"), ("he sold half", bag / 2, S0 + 1, size, 1, "guard"), ("he sold 89.99 %", hi + 1, S0 + 1, size, 1, "guard"), ("sold all, bought a fifth back", bag / 5, S0 + 1, size, 1, "guard"), ("he bought more", bag * 2, S0 + 1, size, 1, "guard"), ("90 %, a slot too late", hi, S0 + 3, size, 1, "guard"), ("90 %, over the limit", hi, S0 + 1, size, u64::MAX / 4, "price")];
            if way.contains('W') { cases.push(("90 %, too little parked", hi, S0 + 2, PARK + 1, 1, "price")); } cases.extend([("he sold 90 %", hi, S0 + 2, size, 1, "buy"), ("a second try behind the buy", 0, S0 + 2, size, 1, "have")]); let mut said = Vec::new(); let (mut cu, mut toks) = (0, 0);
            for (i, (what, bal, slot, spend, min, want)) in cases.iter().enumerate() {
                vm.at(*slot); vm.put(&his, &his_acc(&id.base_prog, &id.mint, *bal)); let (l0, w0, t0) = (vm.lam(&me), vm.lam(&wsol), vm.tok(&ata)); let x = vm.tx(&raw(i as u64, *spend, *min)); let (l1, w1, t1) = (vm.lam(&me), vm.lam(&wsol), vm.tok(&ata));
                let got = if x.ok { "buy" } else if x.ix == Some(2) && x.code.is_some_and(|c| sgc::decode(c).is_some()) { "guard" } else if x.ix == Some(3) { "have" } else if x.ix == Some(buy_at) { "price" } else { "other" }; assert_eq!(got, *want, "{} {way} {what}: {x:?}", fx.name); n += 1;
                if x.ok { cu = x.cu; toks = t1; assert!(t1 > t0 && (l0 + w0) - (l1 + w1) > size); if way.contains('W') { assert_eq!(w0 - w1, size, "the parked SOL pays the buy, nothing more"); } said.push(format!("{what}: buy, {} CU, own money {} lamports, parked {}", x.cu, l0 - l1, w0 - w1)); } else { assert_eq!((t1, w1, l0 - l1), (t0, w0, x.fee), "{way} {what}: a refused try costs its fee alone"); said.push(format!("{what}: {got} {} CU", x.cu)); }
            }
            e.2 = e.2.min(cu); e.3 = e.3.max(cu);
            // the way out: with W what it brings stays wrapped
            // (THE SALE NAMES NO TABLE, as the engine's: with a tip it must fit)
            let s = sell(50, toks); assert!(s.len() <= 1232 && arbx::tx::parse_wire(&s).unwrap().0.lookups.is_empty()); let e = sales.entry(format!("{kind:10} {way:5}")).or_insert((usize::MAX, 0)); e.0 = e.0.min(s.len()); e.1 = e.1.max(s.len()); let (l0, w0) = (vm.lam(&me), vm.lam(&wsol)); let x = vm.tx(&s); let (l1, w1) = (vm.lam(&me), vm.lam(&wsol)); assert!(x.ok, "{} {way} sale {x:?}", fx.name); assert!(if way.contains('W') { w1 > w0 && l1 < l0 + 3_000_000 } else { l1 > l0 }); said.push(format!("sale {} bytes, {} CU, own money {:+}, parked {:+}", s.len(), x.cu, l1 as i64 - l0 as i64, w1 as i64 - w0 as i64));
            println!("{:22} {kind} {way}: {len} bytes | {} | table {} addresses, {tb} bytes, rent {} lamports", fx.name, said.join(" | "), addr.len(), 5_080 * (tb as u64 + 128));
        }
    } }
    for (k, v) in &sum { println!("TEST with a tip, wallet on the list: {k} {}..{} bytes, buy {}..{} CU", v.0, v.1, if v.2 == u64::MAX { 0 } else { v.2 }, v.3); } for (k, v) in &sales { println!("TEST a sale with a tip and NO table: {k} {}..{} bytes", v.0, v.1); } println!("{n} cases"); assert!(n > 100);
}
