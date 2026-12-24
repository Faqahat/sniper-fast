//! P32 AGAINST THE REAL PROGRAM FILES: LiteSVM behind a pipe. The engine's test (dip98_p32_svm_tests.rs) starts it, puts real accounts in, and hands over
//! every transaction the arm's live thread signs, byte for byte; the program's own events go back. Nothing here touches a network.
//!   prog <key> <file> | acct <key> <owner> <lamports> <hex or -> | del <key> | slot <n> | get <key> | tx <hex>      -> one line each
use litesvm::LiteSVM;
use solana_account::Account;
use solana_address::Address;
use solana_transaction::versioned::VersionedTransaction;
use std::io::{BufRead, Write};
use std::str::FromStr;

fn a(s: &str) -> Address { Address::from_str(s).unwrap() }
fn unhex(s: &str) -> Vec<u8> { if s == "-" { return vec![]; } (0..s.len() / 2).map(|i| u8::from_str_radix(&s[2 * i..2 * i + 2], 16).unwrap()).collect() }
fn hex(b: &[u8]) -> String { b.iter().map(|x| format!("{x:02x}")).collect() }
/// the program file without the account's zero tail
fn elf(p: &str) -> Vec<u8> {
    let mut b = std::fs::read(p).unwrap_or_else(|e| panic!("{p}: {e}"));
    let u = |i: usize, n: usize| (0..n).fold(0usize, |s, k| s | (b[i + k] as usize) << (8 * k));
    let n = u(0x28, 8) + u(0x3a, 2) * u(0x3c, 2);
    b.truncate(n);
    b
}
fn main() {
    // signatures are checked; the blockhash is the test's own, so that check is off
    let mut v = LiteSVM::new().with_sigverify(true).with_blockhash_check(false);
    // mainnet's rent as recorded accounts show it: 5,080 lamports a byte (dip96)
    let rent = a("SysvarRent111111111111111111111111111111111");
    let mut x = v.get_account(&rent).unwrap();
    let old = u64::from_le_bytes(x.data[..8].try_into().unwrap());
    x.data[..8].copy_from_slice(&(5_080 * old / (v.minimum_balance_for_rent_exemption(0) / 128)).to_le_bytes());
    v.set_account(rent, x).unwrap();
    let out = std::io::stdout();
    for l in std::io::stdin().lock().lines() {
        let l = l.unwrap();
        let f: Vec<&str> = l.split(' ').collect();
        let ans = match f[0] {
            "prog" => { let b = elf(f[2]); let n = b.len(); v.add_program(a(f[1]), &b).unwrap(); format!("ok {n}") }
            "acct" => { v.set_account(a(f[1]), Account { lamports: f[3].parse().unwrap(), data: unhex(f[4]), owner: a(f[2]), executable: false, rent_epoch: u64::MAX }).unwrap(); "ok".into() }
            "del" => { v.set_account(a(f[1]), Account::default()).unwrap(); "ok".into() }
            "slot" => { let s: u64 = f[1].parse().unwrap(); v.warp_to_slot(s); let mut c: solana_clock::Clock = v.get_sysvar(); c.slot = s; c.unix_timestamp = f[2].parse().unwrap(); v.set_sysvar(&c); "ok".into() }
            "rent" => format!("{}", v.minimum_balance_for_rent_exemption(f[1].parse().unwrap())),
            "get" => match v.get_account(&a(f[1])).filter(|x| x.lamports > 0) { Some(x) => format!("{} {} {}", x.owner, x.lamports, if x.data.is_empty() { "-".into() } else { hex(&x.data) }), None => "none".into() },
            "tx" => {
                let t: VersionedTransaction = wincode::deserialize(&unhex(f[1])).unwrap();
                let (ok, m, e) = match v.send_transaction(t) { Ok(m) => (true, m, String::new()), Err(e) => (false, e.meta, format!("{:?}", e.err).replace(' ', "")) };
                // every self-call of a program with one account: Anchor's events, in order; with the instruction that made them
                let ev: Vec<String> = m.inner_instructions.iter().enumerate().flat_map(|(k, x)| x.iter().filter(|i| i.instruction.data.len() >= 100 && i.instruction.accounts.len() == 1).map(move |i| format!("{k}:{}", hex(&i.instruction.data)))).collect();
                let log = m.logs.iter().filter(|l| l.contains("Error") || l.contains("failed")).cloned().collect::<Vec<_>>().join(" / ").replace(' ', "_");
                format!("{} {} {} {} {} {}", if ok { "ok" } else { "err" }, m.compute_units_consumed, m.fee, if ev.is_empty() { "-".into() } else { ev.join(",") }, if e.is_empty() { "-".into() } else { e }, if log.is_empty() { "-".into() } else { log })
            }
            x => panic!("{x}"),
        };
        writeln!(out.lock(), "{ans}").unwrap();
        out.lock().flush().unwrap();
    }
}
