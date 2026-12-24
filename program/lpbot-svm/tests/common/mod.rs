#![allow(dead_code)]
// the real PumpSwap program (dump of Oct 2026) and its fee program in LiteSVM, with accounts built field by field
use arbx::pda::{ata, find_program_address, TOKEN_2022, TOKEN_PROGRAM};
use arbx::tx::{pk, Pk};
use base64::Engine as _;
use litesvm::LiteSVM;
use solana_account::Account;
use solana_address::Address;
use solana_transaction::versioned::VersionedTransaction;

pub const RENT_A_BYTE: u64 = 2_575; // mainnet today: 767,350 lamports for a 170-byte token account
pub fn ad(k: &Pk) -> Address { Address::from(*k) }
pub fn rent(len: usize) -> u64 { (len as u64 + 128) * RENT_A_BYTE }
pub fn wsol() -> Pk { *arbx::gd::WSOL }

pub struct Sim { pub svm: LiteSVM }
pub fn fixture(name: &str) -> serde_json::Value { serde_json::from_str(&std::fs::read_to_string(format!("{}/../arbx-exec/tests/fixtures/venues/{name}.json", env!("CARGO_MANIFEST_DIR"))).unwrap()).unwrap() }

impl Sim {
    pub fn new() -> Sim {
        let mut svm = LiteSVM::new().with_sigverify(true).with_blockhash_check(false);
        for p in ["pAMMBay6oceH9fJKBRHGP5D4bD4sWpmSwMn52FMfXEA", "pfeeUxB6jkeY1Hxd7CsFCAjcbHA9rWtchMGdZ6VojVZ"] {
            // PROGRAM_DIR: a folder with newer dumps (<address>.so) of the two programs
            let dir = std::env::var("PROGRAM_DIR").unwrap_or_else(|_| format!("{}/../arbx-exec/tests/fixtures/programs", env!("CARGO_MANIFEST_DIR")));
            svm.add_program(ad(&pk(p)), &std::fs::read(format!("{dir}/{p}.so")).unwrap()).unwrap();
        }
        let r = ad(&pk("SysvarRent111111111111111111111111111111111"));
        let mut x = svm.get_account(&r).unwrap();
        let old = u64::from_le_bytes(x.data[..8].try_into().unwrap());
        x.data[..8].copy_from_slice(&(RENT_A_BYTE * old / (svm.minimum_balance_for_rent_exemption(0) / 128)).to_le_bytes());
        svm.set_account(r, x).unwrap();
        assert_eq!(svm.minimum_balance_for_rent_exemption(170), 767_350);
        let mut s = Sim { svm };
        // the program's own accounts as recorded: config, fee table, volume account, fee and buy-back wallets
        let f = fixture("pumpswap_pump_token");
        for (role, key) in f["roles"].as_object().unwrap() {
            if ["pool", "vault", "mint0", "creator_vault", "pool_v2"].iter().any(|x| role.starts_with(x)) { continue; }
            let Some(a) = f["accounts"].get(key.as_str().unwrap()) else { continue };
            s.set(&pk(key.as_str().unwrap()), Account { lamports: a["lamports"].as_u64().unwrap(), data: base64::engine::general_purpose::STANDARD.decode(a["data"].as_str().unwrap()).unwrap(), owner: ad(&pk(a["owner"].as_str().unwrap())), executable: false, rent_epoch: u64::MAX });
        }
        s
    }
    pub fn set(&mut self, k: &Pk, a: Account) { self.svm.set_account(ad(k), a).unwrap(); }
    pub fn get(&self, k: &Pk) -> Option<Account> { self.svm.get_account(&ad(k)).filter(|a| a.lamports > 0 || !a.data.is_empty()) }
    pub fn lam(&self, k: &Pk) -> u64 { self.get(k).map_or(0, |a| a.lamports) }
    pub fn tokens(&self, k: &Pk) -> u64 { self.get(k).filter(|a| a.data.len() >= 72).map_or(0, |a| u64::from_le_bytes(a.data[64..72].try_into().unwrap())) }
    pub fn fund(&mut self, k: &Pk, l: u64) { self.set(k, Account { lamports: l, rent_epoch: u64::MAX, ..Default::default() }); }
    /// a token account at any address. wSOL carries its lamports
    pub fn token(&mut self, k: &Pk, mint: &Pk, owner: &Pk, amt: u64, lamports: Option<u64>) {
        let t22 = *mint != wsol();
        let len = if t22 { 170 } else { 165 };
        let mut d = vec![0u8; len];
        d[..32].copy_from_slice(mint); d[32..64].copy_from_slice(owner); d[64..72].copy_from_slice(&amt.to_le_bytes()); d[108] = 1;
        let base = lamports.map_or(rent(len), |l| if t22 { l } else { l - amt });
        if t22 { d[165] = 2; d[166] = 7; } else { d[109] = 1; d[113..121].copy_from_slice(&base.to_le_bytes()); }
        self.set(k, Account { lamports: if t22 { base } else { base + amt }, data: d, owner: ad(if t22 { &TOKEN_2022 } else { &TOKEN_PROGRAM }), executable: false, rent_epoch: u64::MAX });
    }
    pub fn mint(&mut self, k: &Pk, auth: Option<&Pk>, supply: u64, decimals: u8) {
        let mut d = vec![0u8; 82];
        if let Some(a) = auth { d[0] = 1; d[4..36].copy_from_slice(a); }
        d[36..44].copy_from_slice(&supply.to_le_bytes()); d[44] = decimals; d[45] = 1;
        self.set(k, Account { lamports: rent(82), data: d, owner: ad(&TOKEN_2022), executable: false, rent_epoch: u64::MAX });
    }
    pub fn slot(&mut self, slot: u64, bt: i64) {
        self.svm.warp_to_slot(slot);
        let mut c: solana_clock::Clock = self.svm.get_sysvar();
        c.slot = slot; c.unix_timestamp = bt;
        self.svm.set_sysvar(&c);
    }
    /// raw bytes in, (error, CU, PumpSwap events) out
    pub fn run(&mut self, raw: &[u8]) -> Res {
        let t: VersionedTransaction = wincode::deserialize(raw).expect("a transaction");
        self.svm.expire_blockhash();
        let keys: Vec<Pk> = t.message.static_account_keys().iter().map(|k| k.to_bytes()).collect();
        let (err, m) = match self.svm.send_transaction(t) { Ok(m) => (None, m), Err(f) => (Some(format!("{:?}", f.err)), f.meta) };
        // today's program writes 8 bytes more behind every event than our dump of October: the readers count from the end, so they get them here
        let old = std::env::var("PROGRAM_DIR").is_err();
        let mut evs = Vec::new();
        for g in &m.inner_instructions { for i in g { if i.instruction.data.len() > 16 && i.instruction.data[..8] == arbx::gd::EV_CPI && keys.get(i.instruction.program_id_index as usize).is_none_or(|k| *k == *arbx::gd::PUMPSWAP) { let mut e = i.instruction.data[8..].to_vec(); if old { e.extend([0u8; 8]); } evs.push(e); } } }
        Res { err, cu: m.compute_units_consumed, evs, logs: m.logs, fee: m.fee }
    }
}
pub struct Res { pub err: Option<String>, pub cu: u64, pub evs: Vec<Vec<u8>>, pub logs: Vec<String>, pub fee: u64 }

/// the pool account, field by field (interface file; 301 bytes as every pool of today)
#[derive(Clone, Debug)]
pub struct PoolAcc { pub pool: Pk, pub index: u16, pub creator: Pk, pub base: Pk, pub quote: Pk, pub sup: u64, pub coin_creator: Pk, pub virt: i128, pub held: u64 }
impl PoolAcc {
    pub fn bytes(&self) -> Vec<u8> {
        let mut d = vec![0u8; 301];
        d[..8].copy_from_slice(&[241, 154, 109, 4, 17, 177, 109, 188]);
        let (k, bump) = find_program_address(&[b"pool", &self.index.to_le_bytes(), &self.creator, &self.base, &self.quote], &arbx::gd::PUMPSWAP);
        assert_eq!(k, self.pool, "the pool's own address");
        d[8] = bump; d[9..11].copy_from_slice(&self.index.to_le_bytes());
        let prog = |m: &Pk| if *m == wsol() { *TOKEN_PROGRAM } else { *TOKEN_2022 };
        for (o, v) in [(11, self.creator), (43, self.base), (75, self.quote), (107, find_program_address(&[b"pool_lp_mint", &self.pool], &arbx::gd::PUMPSWAP).0), (139, ata(&self.pool, &self.base, &prog(&self.base))), (171, ata(&self.pool, &self.quote, &prog(&self.quote))), (211, self.coin_creator)] { d[o..o + 32].copy_from_slice(&v); }
        d[203..211].copy_from_slice(&self.sup.to_le_bytes());
        d[245..261].copy_from_slice(&self.virt.to_le_bytes());
        d[271..279].copy_from_slice(&self.held.to_le_bytes());
        d
    }
    pub fn lp_mint(&self) -> Pk { find_program_address(&[b"pool_lp_mint", &self.pool], &arbx::gd::PUMPSWAP).0 }
}
pub fn find_index(pool: &Pk, creator: &Pk, base: &Pk, quote: &Pk) -> u16 { (0..=u16::MAX).find(|i| find_program_address(&[b"pool", &i.to_le_bytes(), creator, base, quote], &arbx::gd::PUMPSWAP).0 == *pool).expect("the pool's index") }
