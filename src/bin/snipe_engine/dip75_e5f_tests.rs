// ===================================================================================================================
// dip75 E5F tests (ps75_e5f.rs): the LOG-ONLY shadow arm that follows a rival's on-chain tries
//  * the keys: "e5f" off | log, "live" REFUSED; the sources (their per-source mint account index), the ranges; the control FILE
//  * THE TRIGGER DECODE on REAL transactions (public RPC reads, 11 Dec 2026): two first tries and one buy of the study's proof
//    table (PROOF_e5_fills.tsv: the mint = instruction account 6) and one try of the second source (the mint = account 8)
//  * the reference state and both verdicts at their edges
//  * the window on the probe: open (followed, age, vSOL band), our would-tries from the next slot, extended by further tries, the
//    tail close, the would-fill close, the vSOL close, the cooldown; the record; the counters, the status line, run_end
//  * absent / off = dip74: nothing written, the hot-path switch off; the GOLDEN with "e5f": "off" and with "e5f": "log"
//  * the cost of the trigger test per executed arrival and per trade (printed)
// ===================================================================================================================
use super::*;
use super::super::dip65_tests::{golden_ra_lines, ra_digest, CTL_R124ISH, DIP63_GOLDEN_RA};
use arbx::dip::{CreateEvent, TradeEvent};

const USER: Pk = [0x5Au8; 32];
const CREATOR: Pk = [0xC1u8; 32];
const S: u64 = 1_000_000_000;

struct RealTx { tag: &'static str, sig: &'static str, slot: u64, idx: u64, mint: Option<&'static str>, keys: &'static [&'static str], lw: &'static [&'static str], lr: &'static [&'static str],
    ixs: &'static [(u8, &'static [u8], &'static str)] }
/// REAL transactions, as the public RPC returned them (getTransaction, encoding json): the message's static keys, the loaded
/// addresses, every instruction (program index, account indexes, data in hex)
const REAL: &[RealTx] = &[
    RealTx { tag: "PROOF S7 first try", sig: "629iU7qmgu3JJLDY64NYyiCHgcd8VUiKDmWY5moUexAe25v5XyYdx2cj6kBw6KAgtEbd3xkix1G2aVpgoHzRZdbk", slot: 479225489, idx: 147, mint: Some("83YCoE9aPEbyDD5VEdNrUYJWwyaQLbnJxfQavPFYpump"),
        keys: &["E5Tpm4adrxA6bYdNPyrSU8FLKrCa4QGaCbjSniNHVMrq", "8ZxzHd7QQa1tPShcGZ1iUsDQe8C1e8eH36r1aiK6Wvy2", "4B8srwASsPoSZDyWgDow19NTb4jeDEqCRSajM3WBafZd", "4ACfpUFoaSD9bfPdeu6DBt89gB6ENTeHBXCAi87NhDEE", "DxUeShComy6vziaRRoYk2HFbyfR7ZDFrxDL9NtgUH1HA", "2Gzv9SoK3Ja7f4MdwYd9o7F5nMUzLtvTYPUEWE4nK1qR", "72JSax394Ug5uBFvmidPT1opGviksijCiRGrbft7QuoK", "2Cb2XuJjCRefsjQm4NePzxkvUPmy77XBke1bXFxJadHK", "DXrfNHe7ZaHeLBngBwkbG2ntCv1XLNhMJ35LJgNP6cY4", "ComputeBudget111111111111111111111111111111", "9bx6HYjeuzMUBfwm3YB3mef6RcSWnwR3BnagXZW7a11e", "83YCoE9aPEbyDD5VEdNrUYJWwyaQLbnJxfQavPFYpump", "11111111111111111111111111111111", "6EF8rrecthR5Dkzon8Nwu78hRvfCKubJ14M5uBEwF6P", "F2USdvPt8T4yexQpHUp5CDr4EQe359z2bN1oos3yLYFN"],
        lw: &["5cjcW9wExnJJiqgLjq7DEG75Pm6JBgE1hNv4B2vHXUW6"], lr: &["TokenzQdBNbLqP5VEhdkAS6EPFLC1PHnBqCXEpPxuEb", "4wTV1YmiEkRvAtNtsSGPtUrqRYQMe5SKy2uB4Jjaxnjf", "So11111111111111111111111111111111111111112", "TokenkegQfeZyiNwAJbNbGKPFXCWuBvf9Ss623VQ5DA", "8Wf5TiAheLUqBrKXeYg2JtAFFMWtKdG2BSFgqUcPVwTt", "Ce6TQqeHC9p8KetsN6JsjHK7UTZk7nasjjnr7XxXp9F1"],
        ixs: &[(9, &[], "0243e30000"), (9, &[], "035034030000000000"), (14, &[0, 1, 2, 10, 3, 4, 11, 16, 12, 17, 11, 18, 16, 19, 2, 5, 6, 0, 4, 7, 8, 20, 15, 12, 21, 13], "0107008f66901c000000009266901c0000000001000000000000000094357700000000ffffffffffffffff609f00000000000000046bf41400000000db8b55070000000065cd1d000000000100000000000000000000000000000000406352bfc60100ffffffffffffffff9007180000000000b600000000000000383359436f4539615045627944443556"), (9, &[], "0419feff00")] },
    RealTx { tag: "PROOF S5 first try", sig: "37jruK7h4GwG4CFttceGps3Ud4qN5saHRmtVBMapyYbrMDiWbEbDN7Y6tkaocpV2hsWMsZMYLofyH6pTGCFrNVDA", slot: 479229818, idx: 139, mint: Some("9GiufMNYtYXWZhp8kcyvmBZ22QHUgtU7m3FnYG9zpump"),
        keys: &["E5Tpm4adrxA6bYdNPyrSU8FLKrCa4QGaCbjSniNHVMrq", "6NhNxWuNVSh2RfMnPE3iaW6BJtPBnsxZuhXDeFo2oCNv", "GHRH29J4NxqsSh5WwhAgGDJaVhAARG4JUt9tE7JSyFTH", "2q5pghRs6arqVjRvT5gfgWfWcHWmw1ZuCzphgd5KfWGJ", "75EURGXndt21tncuHaHqPcNLJ5ULP1mYNkYdgU9ASSnW", "EZbZE4y24XZBDnJubY1vgwsuY5hh7uP1WEutDvogF5Hg", "6VPP9WbQ8oHp7MwWTA5pzUG2B5SMRXpgbuAws99M94fe", "2Cb2XuJjCRefsjQm4NePzxkvUPmy77XBke1bXFxJadHK", "DXrfNHe7ZaHeLBngBwkbG2ntCv1XLNhMJ35LJgNP6cY4", "ComputeBudget111111111111111111111111111111", "9GiufMNYtYXWZhp8kcyvmBZ22QHUgtU7m3FnYG9zpump", "11111111111111111111111111111111", "6EF8rrecthR5Dkzon8Nwu78hRvfCKubJ14M5uBEwF6P", "F2USdvPt8T4yexQpHUp5CDr4EQe359z2bN1oos3yLYFN"],
        lw: &["A7hAgCzFw14fejgCp387JUJRMNyz4j89JKnhtKU8piqW"], lr: &["TokenzQdBNbLqP5VEhdkAS6EPFLC1PHnBqCXEpPxuEb", "4wTV1YmiEkRvAtNtsSGPtUrqRYQMe5SKy2uB4Jjaxnjf", "So11111111111111111111111111111111111111112", "TokenkegQfeZyiNwAJbNbGKPFXCWuBvf9Ss623VQ5DA", "8Wf5TiAheLUqBrKXeYg2JtAFFMWtKdG2BSFgqUcPVwTt", "Ce6TQqeHC9p8KetsN6JsjHK7UTZk7nasjjnr7XxXp9F1"],
        ixs: &[(9, &[], "02554e0000"), (9, &[], "036c1a010000000000"), (13, &[0, 1, 2, 2, 3, 4, 10, 15, 11, 16, 10, 17, 15, 18, 2, 5, 6, 0, 4, 7, 8, 19, 14, 11, 20, 12], "01080000000000000000007a77901c0000000000000000000000000000000000000000ffffffffffffffff0000000000000000ffffffffffffffff21e845660c0000000065cd1d0000000001000000000000000000000000000000ffffffffffffffffffffffffffffffff9007180000000000b60000000000000039476975664d4e59745958575a687038")] },
    RealTx { tag: "PROOF S7 buy", sig: "4g1sNSA5UA4FbTKiY8XUYH8PjRiBZkcDZ6KjmFBo5qDq2JzAktxuoxxpvRcU2Rztwt1oVS3DrJxkBGF6KbqYfdRi", slot: 479225490, idx: 115, mint: Some("83YCoE9aPEbyDD5VEdNrUYJWwyaQLbnJxfQavPFYpump"),
        keys: &["E5Tpm4adrxA6bYdNPyrSU8FLKrCa4QGaCbjSniNHVMrq", "8ZxzHd7QQa1tPShcGZ1iUsDQe8C1e8eH36r1aiK6Wvy2", "4B8srwASsPoSZDyWgDow19NTb4jeDEqCRSajM3WBafZd", "3KCKozbAaF75qEU33jtzozcJ29yJuaLJTy2jFdzUY8bT", "DxUeShComy6vziaRRoYk2HFbyfR7ZDFrxDL9NtgUH1HA", "2Gzv9SoK3Ja7f4MdwYd9o7F5nMUzLtvTYPUEWE4nK1qR", "72JSax394Ug5uBFvmidPT1opGviksijCiRGrbft7QuoK", "2Cb2XuJjCRefsjQm4NePzxkvUPmy77XBke1bXFxJadHK", "DXrfNHe7ZaHeLBngBwkbG2ntCv1XLNhMJ35LJgNP6cY4", "ComputeBudget111111111111111111111111111111", "9bx6HYjeuzMUBfwm3YB3mef6RcSWnwR3BnagXZW7a11e", "83YCoE9aPEbyDD5VEdNrUYJWwyaQLbnJxfQavPFYpump", "11111111111111111111111111111111", "6EF8rrecthR5Dkzon8Nwu78hRvfCKubJ14M5uBEwF6P", "F2USdvPt8T4yexQpHUp5CDr4EQe359z2bN1oos3yLYFN"],
        lw: &["3BpXnfJaUTiwXnJNe7Ej1rcbzqTTQUvLShZaWazebsVR"], lr: &["TokenzQdBNbLqP5VEhdkAS6EPFLC1PHnBqCXEpPxuEb", "4wTV1YmiEkRvAtNtsSGPtUrqRYQMe5SKy2uB4Jjaxnjf", "So11111111111111111111111111111111111111112", "TokenkegQfeZyiNwAJbNbGKPFXCWuBvf9Ss623VQ5DA", "8Wf5TiAheLUqBrKXeYg2JtAFFMWtKdG2BSFgqUcPVwTt", "Ce6TQqeHC9p8KetsN6JsjHK7UTZk7nasjjnr7XxXp9F1"],
        ixs: &[(9, &[], "0243e30000"), (9, &[], "035034030000000000"), (14, &[0, 1, 2, 10, 3, 4, 11, 16, 12, 17, 11, 18, 16, 19, 2, 5, 6, 0, 4, 7, 8, 20, 15, 12, 21, 13], "0107009066901c000000009366901c0000000001000000000000000094357700000000ffffffffffffffff609f00000000000000046bf41400000000db8b55070000000065cd1d000000000100000000000000000000000000000000406352bfc60100ffffffffffffffff9007180000000000b600000000000000383359436f4539615045627944443556"), (9, &[], "0412feff00")] },
    RealTx { tag: "MCMC tape", sig: "2ZijHgUNtJmWGizZ4ybxwYcUPMq9ayb58AvwUXSDWp6i8FKhAT2agm3keKPGs5YHk5fC8UQEz81DVEq1owi7u4P3", slot: 479614701, idx: 426, mint: Some("2U7mvE5rsMwB5A1HgrnG5mDdL2PYnABKAsEA1tB7pump"),
        keys: &["MCmCLWLusVm1xKeomM2LeqG8ujw6WXKmK9SmNM9MCmC", "F7cdP9PjPEBxERaeFaq2RXbWGsMPhT67XuGnFDmdHAB", "2nyhqdwKcJZR2vcqCyrYsaPVdAnFoJjiksCXJ7hfEYgD", "4hPir2to2ZwDuT7YpgDNhAeicaY51Bcj83SaLH7wTYzC", "5YxQFdt3Tr9zJLvkFccqXVUwhdTWJQc1fFg2YPbxvxeD", "6LGEm5H54CwL8cmGthmZdkPo8pNkdj8Bs7EZbLNcZHqC", "9GwCJcYt4QFXRwmwJB6RE938Fn6UjfeK2hdUzGnN5huP", "AUVbrwJnxKd6Nev2vXUTiXyfoUqWFeNd4oFWJGD6A8y2", "BdMafJCkoDHa6W6We3mBuxWTKNeG3kKdaDDJi24GsYMm", "GCfFi9ivUtvNSFC23zD95nEDDbqhLa6Red1MHyT2Hk74", "11111111111111111111111111111111", "6EF8rrecthR5Dkzon8Nwu78hRvfCKubJ14M5uBEwF6P", "ComputeBudget111111111111111111111111111111", "So11111111111111111111111111111111111111112", "TokenkegQfeZyiNwAJbNbGKPFXCWuBvf9Ss623VQ5DA", "TokenzQdBNbLqP5VEhdkAS6EPFLC1PHnBqCXEpPxuEb", "2U7mvE5rsMwB5A1HgrnG5mDdL2PYnABKAsEA1tB7pump", "4LfgsxT5fuY7nfV5FdgRdnzMXRtm3wQvMn1uLE5YMCMC", "4wTV1YmiEkRvAtNtsSGPtUrqRYQMe5SKy2uB4Jjaxnjf", "8Wf5TiAheLUqBrKXeYg2JtAFFMWtKdG2BSFgqUcPVwTt", "Ce6TQqeHC9p8KetsN6JsjHK7UTZk7nasjjnr7XxXp9F1"],
        lw: &[], lr: &[],
        ixs: &[(12, &[], "0276f50000"), (12, &[], "0320a1070000000000"), (17, &[0, 3, 5, 0, 9, 0, 10, 9, 16, 15, 18, 16, 13, 15, 14, 5, 7, 8, 0, 9, 6, 1, 19, 4, 10, 20, 11, 0, 2], "0006046d6230303e01ec56961c000040a5ae02000000000000000000000000f256961c0000000002020087930300000000b2c0972d0000000000b4c4040000000044137b3a00000000040603036e0003000000052cea5ea4c7bbf5d0e1670885fd652b132a234c1831c7632152dc84c94dc0ef12000000000000003255376d76453572734d77423541314830302a2e0c0000000000b60000000000000006ddf6e1ee758fde18425dbce46ccddab61afc4d83b90d27febdf928d8a18bfc090702210012052cea5ea4c7bbf5d0e1670885fd652b132a234c1831c7632152dc84c94dc0ef1a0a111800e1f7501ed5b38488e85d851e000000000100000000000000061b020c00020000008813000000000000"), (12, &[], "0400000001")] },
];
fn pk(s: &str) -> Pk { arbx::tx::pk(s) }
fn hex(s: &str) -> Vec<u8> { (0..s.len() / 2).map(|i| u8::from_str_radix(&s[2 * i..2 * i + 2], 16).unwrap()).collect() }
fn real(r: &RealTx) -> arbx::tx::Tx {
    let mut sig = [0u8; 64]; sig.copy_from_slice(&bs58::decode(r.sig).into_vec().unwrap());
    arbx::tx::Tx { sig, keys: r.keys.iter().map(|k| pk(k)).collect(), loaded: Some((r.lw.iter().map(|k| pk(k)).collect(), r.lr.iter().map(|k| pk(k)).collect())),
        ixs: r.ixs.iter().map(|(p, a, d)| arbx::tx::Ix { program: *p, accounts: a.to_vec(), data: hex(d) }).collect(), ..Default::default() }
}

fn args(extra: &[&str]) -> Vec<String> {
    let mut a: Vec<String> = ["snipe_engine", "--dip", "--live", "--presend-shadow", "--presend-live", "--presend-live-routes", "default=helius-ps", "--presend-live-max-fills", "100",
        "--presend-live-fee-budget-sol", "0.1", "--presend-live-size-sol", "0.4"].iter().map(|s| s.to_string()).collect();
    a.extend(extra.iter().map(|s| s.to_string()));
    a
}
struct Tk { mint: Pk, v: u64, t: u64, launch: Launch }
impl Tk {
    fn new(mint: Pk) -> Tk { Tk { mint, v: 30 * S, t: 1_073_000_000_000_000, launch: snipe_build::launch_from_target(mint, CREATOR) } }
    fn buy(&mut self, user: Pk, sol: u64) -> TradeEvent {
        let q = (self.t as u128 * sol as u128 / (self.v + sol) as u128) as u64;
        self.v += sol; self.t -= q;
        TradeEvent { mint: self.mint, sol, tok: q, buy: true, user, vsol: self.v, vtok: self.t, fbps: 95, cbps: 30 }
    }
    fn sell(&mut self, user: Pk, sol: u64) -> TradeEvent {
        let q = (self.t as u128 * sol as u128).div_ceil((self.v - sol) as u128) as u64;
        self.v -= sol; self.t += q;
        TradeEvent { mint: self.mint, sol, tok: q, buy: false, user, vsol: self.v, vtok: self.t, fbps: 95, cbps: 30 }
    }
    fn create(&self) -> CreateEvent { CreateEvent { mint: self.mint, bonding_curve: self.launch.bonding_curve, user: CREATOR, creator: CREATOR } }
}
struct Ctx { p: PsLive, _atx: crossbeam_channel::Sender<Att>, orx: crossbeam_channel::Receiver<Out>, launches: Vec<Launch>, recs: Vec<serde_json::Value>, lines: Vec<String>, n: u64 }
impl Ctx {
    fn new(extra: &[&str]) -> Ctx {
        let c = Cfg::from_argv(&args(extra), &arbx::presend::Params::default(), true, 1_000_000_000).unwrap().unwrap();
        let (p, atx, orx) = PsLive::for_test(c, USER);
        Ctx { p, _atx: atx, orx, launches: Vec::new(), recs: Vec::new(), lines: Vec::new(), n: 0 }
    }
    fn drain(&mut self) { for o in self.orx.try_iter() { match o { Out::Rec(v) => self.recs.push(v), Out::Line(l) => self.lines.push(l) } } }
    fn ev(&self, k: &str) -> Vec<serde_json::Value> { self.recs.iter().filter(|r| r["ev"] == k).cloned().collect() }
    fn keys(&mut self, j: &str) { self.p.e5f_apply(ctl_parse(j.as_bytes()), "test"); self.drain(); }
    /// an executed pump tx (its trades / creates) at (slot, idx)
    fn tx(&mut self, slot: u64, idx: u64, trades: Vec<TradeEvent>, creates: Vec<CreateEvent>) {
        self.n += 1;
        let mut sig = [0u8; 64]; sig[..8].copy_from_slice(&self.n.to_be_bytes()); sig[8] = 0xE5;
        let x = arbx::feeds::ExecInfo { index: idx, fee: 5_000, ok: true, trades, creates, mayhem: false };
        let a = arbx::feeds::Arrival { feed: 0, slot, t_rx: slot * 1_000_000 + idx, t_decoded: slot * 1_000_000 + idx, executed: Some(true),
            tx: arbx::tx::Tx { sig, keys: vec![[0x77; 32]], ..Default::default() }, poh: None, raw: arbx::feeds::RawTx::None, exec: Some(Arc::new(x.clone())) };
        let ls = self.launches.clone();
        self.p.on_arrival(&a, slot);
        self.p.on_exec(&a, &x, slot, move |m: &Pk| ls.iter().find(|l| l.mint == *m).cloned(), &|_| false, None);
        self.drain();
    }
    /// a source's OK try on `mint` at (slot, idx): the real transaction `r` with its mint account replaced (no pump event: on_arrival only;
    /// its block index on the feed's tap)
    fn try_(&mut self, r: &RealTx, mint: Pk, slot: u64, idx: u64) -> [u8; 64] {
        self.n += 1;
        let mut t = real(r);
        let old = pk(r.mint.unwrap());
        for k in t.keys.iter_mut() { if *k == old { *k = mint; } }
        t.sig[..8].copy_from_slice(&self.n.to_be_bytes()); t.sig[8] = 0xE6;
        arbx::feeds::e5f_note(&t.sig, t.keys.first().map(|k| &k[..]), idx);
        let a = arbx::feeds::Arrival { feed: 0, slot, t_rx: slot * 1_000_000 + idx, t_decoded: slot * 1_000_000 + idx, executed: Some(true), tx: t, poh: None, raw: arbx::feeds::RawTx::None, exec: None };
        self.p.on_arrival(&a, slot);
        self.drain();
        a.tx.sig
    }
    /// a followed token created at `s0` and moved to about `vsol` SOL of curve by one buy in the create slot
    fn token(&mut self, k: u8, s0: u64, vsol: u64) -> Tk {
        let mut tk = Tk::new([k; 32]);
        self.launches.push(tk.launch.clone());
        let e = tk.buy(CREATOR, vsol - 30 * S);
        self.tx(s0, 1, vec![e], vec![tk.create()]);
        tk
    }
    fn win(&self, w: u64) -> Option<serde_json::Value> { self.ev("e5f_window").into_iter().find(|r| r["w"] == w) }
}
const ON: &str = r#"{"e5f": "log"}"#;
/// the tests that switch the arm on share the feed's process-wide tap: one at a time
/// dip78: shared with MC2's tests (the tap is the union of both arms' signers)
use super::super::TAP_TESTS as E5F_TESTS;

/// THE KEYS (pure): the modes, "live" refused, the sources and their mint account index, the ranges
#[test]
fn dip75_e5f_ctl_parse() {
    let p = |j: &str| ctl_parse(j.as_bytes()).unwrap();
    assert_eq!(p(r#"{"size_t2": 0.3}"#), Ctl::default());
    assert_eq!((p(r#"{"e5f": "log"}"#).mode, p(r#"{"e5f": "off"}"#).mode, p(r#"{"e5f": null}"#).mode), (Some(Ok(true)), Some(Ok(false)), None));
    let e = p(r#"{"e5f": "live"}"#).mode.unwrap().unwrap_err();
    assert!(e.contains("LOG ONLY") && e.contains("nothing is ever sent"), "{e}");
    assert!(p(r#"{"e5f": "on"}"#).mode.unwrap().is_err() && p(r#"{"e5f": true}"#).mode.unwrap().is_err());
    // the defaults: the two sources of the spec at their VERIFIED account indexes (6 and 8)
    let d = Keys::default();
    assert_eq!(d.src, vec![Src { signer: pk(E5_SIGNER), program: pk(E5_PROGRAM), mint_ix: Some(6) }, Src { signer: pk(MC_SIGNER), program: pk(MC_PROGRAM), mint_ix: Some(8) }]);
    assert_eq!((d.on, d.vsol, d.min_age, d.tail, d.cool, d.size, d.gap), (false, (31_500_000_000, 90_000_000_000), 8, 2, 2, 500_000_000, 90));
    // a pair without an index: a known program's verified index, an unknown program = scan (None); an explicit index wins
    let j = format!(r#"{{"e5f_sources": [["{E5_SIGNER}", "{E5_PROGRAM}"], ["{MC_SIGNER}", "{MC_PROGRAM}"], ["{E5_SIGNER}", "{MC_SIGNER}"], ["{MC_SIGNER}", "{E5_PROGRAM}", 11]]}}"#);
    let s = p(&j).src.unwrap().unwrap();
    assert_eq!(s.iter().map(|x| x.mint_ix).collect::<Vec<_>>(), vec![Some(6), Some(8), None, Some(11)]);
    for bad in [r#"{"e5f_sources": []}"#, r#"{"e5f_sources": [["x", "y"]]}"#, r#"{"e5f_sources": "E5"}"#, r#"{"e5f_sources": [["E5Tpm4adrxA6bYdNPyrSU8FLKrCa4QGaCbjSniNHVMrq"]]}"#] {
        assert!(p(bad).src.unwrap().is_err(), "{bad}");
    }
    assert!(p(&format!(r#"{{"e5f_sources": [["{E5_SIGNER}", "{E5_PROGRAM}", 64]]}}"#)).src.unwrap().is_err());
    assert_eq!(p(r#"{"e5f_vsol": [28, 85.5], "e5f_min_age": 0, "e5f_tail": 3, "e5f_cooldown": 5, "e5f_size": 0.75, "e5f_gap_tx": 75}"#),
        Ctl { vsol: Some(Ok((28_000_000_000, 85_500_000_000))), min_age: Some(Ok(0)), tail: Some(Ok(3)), cool: Some(Ok(5)), size: Some(Ok(750_000_000)), gap: Some(Ok(75)), ..Default::default() });
    for bad in [r#"{"e5f_vsol": [90, 31.5]}"#, r#"{"e5f_vsol": [31.5]}"#, r#"{"e5f_vsol": 31.5}"#] { assert!(p(bad).vsol.unwrap().is_err(), "{bad}"); }
    assert!(p(r#"{"e5f_size": 0}"#).size.unwrap().is_err() && p(r#"{"e5f_size": 2.5}"#).size.unwrap().is_err() && p(r#"{"e5f_gap_tx": 0}"#).gap.unwrap().is_err()
        && p(r#"{"e5f_tail": 65}"#).tail.unwrap().is_err() && p(r#"{"e5f_min_age": -1}"#).min_age.unwrap().is_err());
    assert!(ctl_parse(b"[]").is_err());
}

/// THE TRIGGER DECODE on real transactions: the proof table's first tries (type 7 and type 8) and a real buy (the mint = account 6
/// of the 139-byte instruction), the second source's try (the mint = account 8 of its 273-byte instruction, NOT 6); a wrong index,
/// the scan mode, a signer that does not invoke its program, another payer
#[test]
fn dip75_e5f_decode_real_transactions() {
    let srcs = default_sources();
    let all = |_: &Pk| true;
    for r in REAL {
        let t = real(r);
        let (src, mint, typ) = decode(&srcs, &t, &all).unwrap_or_else(|| panic!("{}: decoded", r.tag));
        let ix = t.ixs.iter().find(|ix| t.keys[ix.program as usize] == srcs[src].program).unwrap();
        if r.tag.starts_with("PROOF") {
            assert_eq!((src, mint, ix.data.len(), ix.accounts.len(), ix.data[0]), (0, r.mint.map(pk), 139, 26, 1), "{}", r.tag);
            assert!(matches!(typ, 5 | 7 | 8) && typ == ix.data[1], "{}: type byte {typ}", r.tag);
            // the same account under the scan mode when only that mint is followed; the instruction also names it at account 10
            let m = mint.unwrap();
            assert_eq!(decode(&[Src { mint_ix: None, ..srcs[0] }], &t, &|k| *k == m), Some((0, Some(m), typ)));
            assert_eq!(acct(&t, ix.accounts[10]), Some(m));
            // the pump program is a static key of the transaction (the pump-filtered executed feed delivers the try)
            assert!(t.keys.contains(&pk("6EF8rrecthR5Dkzon8Nwu78hRvfCKubJ14M5uBEwF6P")), "{}", r.tag);
        } else {
            assert_eq!((src, ix.data.len(), ix.accounts.len(), &ix.data[..2], typ), (1, 273, 29, &[0u8, 6][..], 6), "{}", r.tag);
            let m = mint.expect("account 8");
            assert!(Some(m) == r.mint.map(pk) && b58(&m).ends_with("pump") && acct(&t, ix.accounts[11]) == Some(m), "{}: {}", r.tag, b58(&m));
            // account 6 of THIS program is the system program: the first source's index would be wrong here
            assert_eq!(acct(&t, ix.accounts[6]), Some([0u8; 32]));
            assert!(t.keys.contains(&pk("6EF8rrecthR5Dkzon8Nwu78hRvfCKubJ14M5uBEwF6P")));
        }
        eprintln!("dip75 e5f decode {}: slot {} idx {} source {src} type {typ} mint {}", r.tag, r.slot, r.idx, mint.map(|m| b58(&m)).unwrap_or_default());
    }
    assert_eq!((REAL[0].tag, REAL[1].tag, REAL[2].tag, REAL.len()), ("PROOF S7 first try", "PROOF S5 first try", "PROOF S7 buy", 4));
    let t = real(&REAL[0]);
    // the signer with another program in its source: no trigger; another payer: none; an index past the instruction: no mint
    assert_eq!(decode(&[Src { program: pk(MC_PROGRAM), ..srcs[0] }], &t, &all), None);
    let mut other = t.clone(); other.keys[0] = [9u8; 32];
    assert_eq!(decode(&srcs, &other, &all), None);
    assert_eq!(decode(&[Src { mint_ix: Some(40), ..srcs[0] }], &t, &all).map(|x| x.1), Some(None));
    assert_eq!(decode(&[Src { mint_ix: None, ..srcs[0] }], &t, &|_| false).map(|x| x.1), Some(None));
    // an account index into the loaded addresses resolves (writable, then readonly)
    let (lw, lr) = t.loaded.clone().unwrap();
    assert_eq!((acct(&t, t.keys.len() as u8), acct(&t, (t.keys.len() + lw.len()) as u8), acct(&t, 200)), (lw.first().copied(), lr.first().copied(), None));
}

/// THE REFERENCE and BOTH VERDICTS at their edges
#[test]
fn dip75_e5f_reference_and_verdicts() {
    let st = |s: u64, i: u64, vsol: u64| St { s, i, vsol, vtok: (1_073_000_000_000_000u128 * 30 * S as u128 / vsol as u128) as u64 };
    let pre = st(99, 500, 50 * S);
    let tape = [st(100, 40, 49 * S), st(100, 200, 48 * S), st(101, 10, 47 * S), st(101, 300, 46 * S)];
    // idx >= gap: the last state at or before (slot, idx - gap); idx < gap: the end of the previous slot; nothing earlier: the open state
    assert_eq!(reference(&tape, pre, 100, 290, 90), tape[1]);
    assert_eq!(reference(&tape, pre, 100, 289, 90), tape[0], "one transaction short of the second trade");
    assert_eq!(reference(&tape, pre, 100, 129, 90), pre, "the first trade of the slot is 89 txs back: the state before it");
    assert_eq!(reference(&tape, pre, 100, 130, 90), tape[0]);
    assert_eq!(reference(&tape, pre, 101, 89, 90), tape[1], "idx < gap: the end of the previous slot");
    assert_eq!(reference(&tape, pre, 101, 100, 90), tape[2]);
    assert_eq!(reference(&tape, pre, 100, 10, 90), pre);
    assert_eq!(reference(&[], pre, 101, 500, 90), pre);
    // (a) our limit: price <= 0.88 x the reference price (the constant-product curve: price ~ vSOL^2)
    let r = st(100, 0, 50 * S);
    let at = |v: u64| St { s: 100, i: 100, vsol: v, vtok: (r.vsol as u128 * r.vtok as u128 / v as u128) as u64 };
    let edge = (50.0 * S as f64 * 0.88f64.sqrt()) as u64;
    assert!(verdict_a(&r, &at(edge - 1_000)) && !verdict_a(&r, &at(edge + 1_000)), "the 0.88 line at vSOL {edge}");
    assert!((at(edge).p() / r.p() - 0.88).abs() < 1e-6);
    assert!(!verdict_a(&r, &r) && !verdict_a(&St::default(), &at(edge - 1_000)));
    // (b) the rival's gate: >= 4.08 % AND >= 2.0 SOL lower. At 50 SOL the relative line (2.04 SOL) binds, at 40 SOL the absolute one
    assert!(verdict_b(&r, &at(50 * S - 2_040_000_000)) && !verdict_b(&r, &at(50 * S - 2_039_999_999)));
    let r40 = st(100, 0, 40 * S);
    let at40 = |v: u64| St { s: 100, i: 100, vsol: v, vtok: 1 };
    assert!(verdict_b(&r40, &at40(38 * S)) && !verdict_b(&r40, &at40(38 * S + 1)), "40 SOL: 4.08 % = 1.632 SOL, the 2.0 SOL line binds");
    assert!(!verdict_b(&r40, &at40(41 * S)) && !verdict_b(&r40, &r40));
    // (a) implies (b) once the drop is >= 2 SOL: 0.88 on price = 6.2 % of vSOL
    assert!(verdict_b(&r, &at(edge - 1_000)));
    // the value one slot later: our buy layered on the recorded curve; sold at the same recorded state = the two pump fees
    let e = st(100, 100, 45 * S);
    let q = entry(&e, 500_000_000, 0.0125);
    assert_eq!(q, pl::buy_out(e.vsol, e.vtok, 500_000_000, 0.0125));
    let flat = ret_at(&e, q, 0.0125, 500_000_000);
    assert!(flat < -0.02 && flat > -0.03, "bought and sold on the same curve: about -2.5 % ({flat})");
    let up = ret_at(&st(101, 5, 47 * S), q, 0.0125, 500_000_000);
    assert!(up > flat + 0.05, "the curve 4.4 % higher in vSOL: {up}");
    assert_eq!((ret_at(&e, 0, 0.0125, 500_000_000), ret_at(&e, e.vtok, 0.0125, 500_000_000)), (-1.0, -1.0));
}

/// THE WINDOW ON THE PROBE: absent / off = nothing; the open rules; our would-tries from the next slot; further tries extend it; the
/// tail close; the would-fill close with both verdicts, the next slot's value and who lands first; the vSOL close; the cooldown; a
/// second source at its own account index; the record, the counters, the status line, run_end; "live" refused on the probe
#[test]
fn dip75_e5f_window_on_the_probe() {
    let (e5, mc) = (&REAL[0], &REAL[3]);
    let rival = pk(E5_SIGNER);
    let _l = E5F_TESTS.lock().unwrap_or_else(|e| e.into_inner());
    let mut c = Ctx::new(&[]);
    // absent: the switch is off, a source's try and the trades write nothing
    let mut t0 = c.token(1, 1000, 45 * S);
    let mut low = c.token(3, 1001, 33 * S);
    let mut z = c.token(9, 1001, 40 * S);
    let e = t0.sell(CREATOR, S); c.tx(1010, 5, vec![e], vec![]);
    c.try_(e5, t0.mint, 1011, 7);
    assert!(!c.p.e5f.on && !c.p.e5f.used && c.p.e5f.last.is_empty() && c.p.e5f.open.is_empty() && c.p.e5f.n.tries == 0);
    assert!(c.p.e5f_status().is_empty() && !c.p.status().contains("E5F") && c.recs.iter().all(|r| r["ev"] != "e5f_window" && r.get("dip75").is_none()));
    // "live" is refused (the arm stays off); the other keys alone write nothing
    c.keys(r#"{"e5f_size": 0.75}"#);
    assert!(!c.p.e5f.used && c.recs.iter().all(|r| r.get("dip75").is_none()));
    c.keys(r#"{"e5f": "live"}"#);
    assert!(!c.p.e5f.on && c.p.e5f.used && c.p.e5f.ctl_errors == 1);
    assert!(c.ev("presend_live_ledger_mode").iter().any(|r| r["ok"] == false && r["key"] == "e5f") && c.lines.iter().any(|l| l.contains("\"e5f\" REFUSED") && l.contains("LOG ONLY")), "{:?}", c.lines);
    c.keys(ON);
    assert!(c.p.e5f.on && arbx::feeds::e5f_on());
    let l = c.lines.iter().rev().find(|l| l.contains("LEDGER MODES dip75")).unwrap().clone();
    assert!(l.contains("e5f \"off\" -> \"log\"") && l.contains("E5F LOG (a shadow arm: NOTHING IS SENT)") && l.contains("E5Tpm4ad.. on F2USdvPt.. (mint = account 6) / MCmCLWLu.. on 4LfgsxT5.. (mint = account 8)"), "{l}");

    // THE OPEN RULES. No curve state yet (the arm saw no trade of the mint since it went on): not opened, counted
    c.try_(e5, t0.mint, 1012, 3);
    assert_eq!((c.p.e5f.n.tries, c.p.e5f.n.no_state, c.p.e5f.open.len()), (1, 1, 0));
    // a mint we do not follow (no create seen); a young token (age 7 < 8); a curve outside 31.5..90 SOL
    c.try_(e5, [0xEEu8; 32], 1012, 4);
    let mut young = c.token(2, 1006, 45 * S);
    let e = young.sell(CREATOR, S / 10); c.tx(1012, 6, vec![e], vec![]);
    c.try_(e5, young.mint, 1013, 2);
    let e = low.sell(CREATOR, 2 * S); c.tx(1013, 3, vec![e], vec![]);
    c.try_(e5, low.mint, 1013, 4);
    assert_eq!((c.p.e5f.n.not_followed, c.p.e5f.n.young, c.p.e5f.n.vsol_out, c.p.e5f.n.windows), (1, 1, 1, 0));
    // age 8 = opened
    c.try_(e5, young.mint, 1014, 2);
    assert_eq!((c.p.e5f.n.windows, c.p.e5f.open[&young.mint].lo, c.p.e5f.open[&young.mint].hi, c.p.e5f.open[&young.mint].age), (1, 1015, 1016, 8));

    // WINDOW 2 on t0 (45 -> 44 SOL): the first try at 1020 idx 7; its type byte, block index (the feed's tap), signature on the record
    let e = t0.buy([0x21; 32], S / 100); c.tx(1019, 9, vec![e], vec![]);
    let sig = c.try_(e5, t0.mint, 1020, 7);
    let w = &c.p.e5f.open[&t0.mint];
    assert_eq!((w.first.0, w.first.1, w.first.3, w.lo, w.hi, w.tries, w.pre.vsol), (1020, Some(7), 7, 1021, 1022, 1, t0.v));
    // a trade in the try's own slot is not a landing position of ours (our would-tries start in the next slot), even a deep one
    let e = t0.sell([0x22; 32], 3 * S); c.tx(1020, 50, vec![e], vec![]);
    assert_eq!((c.p.e5f.open[&t0.mint].n_pos, c.p.e5f.open[&t0.mint].a), (0, None));
    // further tries keep it open: 3 more in 1021, 1 in 1023 (the tail is 2 slots: still open at 1023) -> hi 1025
    for i in 0..3 { c.try_(e5, t0.mint, 1021, 20 + i); }
    c.try_(mc, t0.mint, 1023, 4);
    let w = &c.p.e5f.open[&t0.mint];
    assert_eq!((w.tries, w.try_slots, w.last_try, w.hi), (5, 3, 1023, 1025), "the second source's try on the mint extends it too");
    // armed slots: a small sell (no verdict), then the rival's real buy, then THE DUMP at 1024 idx 400: -3 SOL of 42 = 7.1 % of
    // vSOL = -13.8 % of price against the state 90 txs before -> (b) and (a) at the same position: the window closes "would_fill"
    let e = t0.sell([0x23; 32], S / 5); c.tx(1023, 100, vec![e], vec![]);
    let v_ref = t0.v;
    let e = t0.sell([0x24; 32], 3 * S); c.tx(1024, 400, vec![e], vec![]);
    let (v_at, t_at) = (t0.v, t0.t);
    assert!(c.p.e5f.open.is_empty() && c.p.e5f.pend.len() == 1 && c.win(2).is_none(), "closed, waiting for the next slot's value");
    // the rival buys 12 txs behind the dump; the next slot: two trades (the curve 1 SOL up, then 0.2 down)
    let e = t0.buy(rival, S / 2); c.tx(1024, 412, vec![e], vec![]);
    let e = t0.buy([0x25; 32], S); c.tx(1025, 30, vec![e], vec![]);
    let v_first = (t0.v, t0.t);
    let e = t0.sell([0x26; 32], S / 5); c.tx(1025, 700, vec![e], vec![]);
    let v_last = (t0.v, t0.t);
    assert!(c.win(2).is_none(), "slot 1025 is not over yet");
    // a try while the mint cools down (2 slots after the close at 1024) is counted, no window; the clock at 1026: the record is written
    c.try_(e5, t0.mint, 1026, 3);
    assert_eq!((c.p.e5f.n.cooldown, c.p.e5f.open.len(), c.p.e5f.pend.len()), (1, 0, 0));
    let e = z.buy([0x27; 32], S / 100); c.tx(1027, 1, vec![e], vec![]);
    let r = c.win(2).expect("written once slot 1025 was over");
    assert_eq!((r["w"].as_u64(), r["mint"].as_str().map(|s| s.to_string()), r["mode"].as_str(), r["src"].as_u64(), r["signer"].as_str(), r["program"].as_str()),
        (Some(2), Some(b58(&t0.mint)), Some("log"), Some(0), Some(E5_SIGNER), Some(E5_PROGRAM)), "{r}");
    assert_eq!(r["first"], serde_json::json!({"slot": 1020, "idx": 7, "sig": bs58::encode(&sig).into_string(), "typ": 7, "cu_price": null}));
    assert_eq!((r["tries"].as_u64(), r["try_slots"].as_u64(), r["last_try"].as_u64(), r["lo"].as_u64(), r["hi"].as_u64(), r["close"].as_str(), r["age"].as_u64()),
        (Some(5), Some(3), Some(1023), Some(1021), Some(1024), Some("would_fill"), Some(20)), "{r}");
    assert_eq!((r["k"].as_u64(), r["size"].as_u64(), r["drop"].as_f64(), r["gap_tx"].as_u64(), r["n_pos"].as_u64()), (Some(12), Some(500_000_000), Some(0.12), Some(90), Some(2)));
    for k in ["a", "b"] {
        let f = &r[k];
        assert_eq!((f["slot"].as_u64(), f["idx"].as_u64(), f["pos"].as_u64(), f["vsol"].as_f64(), f["ref_vsol"].as_f64(), f["ref"].clone()),
            (Some(1024), Some(400), Some(2), Some(v_at as f64 / 1e9), Some(v_ref as f64 / 1e9), serde_json::json!([1023, 100])), "{k}: {f}");
        assert!(f["ratio"].as_f64().unwrap() < 0.88 && f["drop_vsol"] == 3.0 && f["next"]["n"] == 2, "{f}");
        let q = pl::buy_out(v_at, t_at, 500_000_000, arbx::presend::fee_rate(95, 30));
        assert_eq!(f["tokens"].as_u64(), Some(q));
        let fr = arbx::presend::fee_rate(95, 30);
        let want = |s: (u64, u64)| (ret_at(&St { s: 0, i: 0, vsol: s.0, vtok: s.1 }, q, fr, 500_000_000) * 1e4).round() / 1e4;
        assert_eq!((f["next"]["ret_first"].as_f64(), f["next"]["ret_last"].as_f64()), (Some(want(v_first)), Some(want(v_last))), "{f}");
        assert!(f["next"]["ret_first"].as_f64().unwrap() > f["next"]["ret_last"].as_f64().unwrap() && f["next"]["ret_last"].as_f64().unwrap() > 0.0, "the curve is higher one slot later: {f}");
    }
    // the rival's real buy: same slot, 12 txs behind the crossing: within our median landing (30) = the rival first
    assert_eq!((r["rival_buy"].clone(), r["rival_first"].as_bool(), r["rival_behind"].as_u64(), r["land_med_tx"].as_u64()), (serde_json::json!([1024, 412]), Some(true), Some(12), Some(30)));
    // our gates are fields only
    let g = &r["gates"];
    assert!(g["blocklist"].is_null() && g["botdepth_n"].is_null() && g["age"] == 20 && g["rearm_age_skip"] == false && g["holders6"].is_u64() && g["crowdexit"].is_null() && g["quiet"].is_null(), "{g}");

    // the young token's window (opened at 1014, no more tries): closed by the tail at 1016, no would-fill, its record written at once
    let y = c.win(1).expect("the tail close");
    assert_eq!((y["close"].as_str(), y["lo"].as_u64(), y["hi"].as_u64(), y["a"].is_null(), y["b"].is_null(), y["rival_first"].is_null(), y["tries"].as_u64()), (Some("tail"), Some(1015), Some(1016), true, true, true, Some(1)));

    // WINDOW 3 (the second source alone, on z): (b) without (a): -2.1 SOL of 40 = 5.2 % of vSOL (price 0.898): kept, the window stays
    // open; then the curve leaves the band (a buy to above 90 SOL): closed "vsol_out"
    c.try_(mc, z.mint, 1030, 9);
    assert_eq!(c.p.e5f.open[&z.mint].src, 1);
    let e = z.sell([0x28; 32], 2_100_000_000); c.tx(1031, 300, vec![e], vec![]);
    assert!(c.p.e5f.open[&z.mint].b.is_some() && c.p.e5f.open[&z.mint].a.is_none());
    let e = z.buy([0x29; 32], 60 * S); c.tx(1031, 500, vec![e], vec![]);
    assert!(c.p.e5f.open.is_empty());
    let e = t0.buy([0x2A; 32], S / 100); c.tx(1033, 1, vec![e], vec![]);
    let r3 = c.win(3).expect("written once slot 1032 was over");
    assert_eq!((r3["w"].as_u64(), r3["src"].as_u64(), r3["signer"].as_str(), r3["close"].as_str(), r3["hi"].as_u64(), r3["a"].is_null(), r3["b"]["idx"].as_u64(), r3["first"]["typ"].as_u64()),
        (Some(3), Some(1), Some(MC_SIGNER), Some("vsol_out"), Some(1031), true, Some(300), Some(6)), "{r3}");
    assert!(r3["b"]["ratio"].as_f64().unwrap() > 0.88 && r3["b"]["next"]["n"] == 0 && r3["rival_buy"].is_null() && r3["rival_first"].is_null(), "{r3}");
    // after the cooldown (close 1024 + 2) a new window opens on t0
    c.try_(e5, t0.mint, 1034, 2);
    assert_eq!((c.p.e5f.n.windows, c.p.e5f.open.len()), (4, 1));
    // the counters, the status line, run_end (the open window ends "run_end")
    let st = c.p.e5f_status();
    assert!(st.contains(" | E5F LOG: tries 13 (no mint 0, not followed 1, young 1, no state 1, vSOL out 1, cooldown 1) | windows 4 (open 1, waiting 0) armed mint-slots 7 ")
        && st.contains("would-fills (a) 1 (b) 2") && st.contains("rival bought in 1 of them, first in 1 (100%)"), "{st}");
    assert!(c.p.status().contains(&st));
    let fin = c.p.finish(1040, None);
    c.drain();
    let j = &fin["dip75_e5f"];
    assert!(j["windows"] == 4 && j["would_fills_a"] == 1 && j["would_fills_b"] == 2 && j["tries_by_source"] == serde_json::json!([11, 2]) && j["closes"]["run_end"] == 1
        && j["keys"]["e5f"] == "log" && j["rival_first"] == 1, "{j}");
    assert_eq!(c.ev("e5f_window").len(), 4);
    // off again: the open state is dropped, the feed's tap is off
    c.keys(r#"{"e5f": "off"}"#);
    assert!(!c.p.e5f.on && c.p.e5f.last.is_empty() && !arbx::feeds::e5f_on());
}

/// THE CONTROL FILE (the reload by the clock; no hold: a log arm sends nothing); the paper thread takes the window record
#[test]
fn dip75_e5f_control_file_and_paper_window() {
    let _l = E5F_TESTS.lock().unwrap_or_else(|e| e.into_inner());
    let p = std::env::temp_dir().join(format!("dip75-e5f-{}.json", std::process::id())).to_string_lossy().to_string();
    std::fs::write(&p, r#"{"e5f": "log", "e5f_tail": 3, "e5f_vsol": [28, 90]}"#).unwrap();
    let mut c = Ctx::new(&["--presend-live-wh-loss", "2:0.207", "--presend-live-ledger-control", &p]);
    c.drain();
    assert!(c.p.e5f.on && c.p.e5f.k.tail == 3 && c.p.e5f.k.vsol.0 == 28_000_000_000 && c.p.e5f.ctl_changes == 1, "taken at the start");
    std::fs::write(&p, r#"{"e5f": "live", "e5f_tail": 4}"#).unwrap();
    if let Some(x) = c.p.e5f.ctl.as_mut() { x.1 = None; x.2 = Instant::now() - Duration::from_secs(11); }
    c.p.e5f_ctl_check(false); c.drain();
    assert!(c.p.e5f.on && c.p.e5f.k.tail == 4 && c.p.e5f.k.vsol.0 == 31_500_000_000, "\"live\" refused: the mode stays log; the file's other keys apply");
    std::fs::write(&p, "{}").unwrap();
    c.p.e5f_ctl_check(true); c.drain();
    assert!(!c.p.e5f.on && c.p.e5f.k == Keys::default());
    let _ = std::fs::remove_file(&p);
    // the paper thread takes the record (its reader: src/paper_online.rs dip75_e5f_window_record)
    assert!(super::super::ps70_paper::wanted("e5f_window"));
}

/// GOLDEN: "e5f": "off" = the dip63 digest (= dip65 .. dip74's); "e5f": "log" on tapes without a source try = the same digest once
/// its own change record / line and its status / run_end parts are cut: no other record moved. + THE COST of the hot-path tests
#[test]
fn dip75_e5f_golden_and_cost() {
    let _l = E5F_TESTS.lock().unwrap_or_else(|e| e.into_inner());
    let _acct = ACCT_TESTS.lock().unwrap_or_else(|e| e.into_inner());
    arbx::feeds::own_fail_watch([0x5Au8; 32]);
    let rt = tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap();
    let _g = rt.enter();
    let with = |x: &str| format!("{}, {x}}}", CTL_R124ISH.trim_end_matches('}'));
    let p = golden_ra_lines(&with(r#""e5f": "off""#)).expect("testdata/presend_parity.json");
    assert_eq!(ra_digest(&p).0, DIP63_GOLDEN_RA, "\"e5f\": \"off\" must be dip74 byte for byte");
    let p = golden_ra_lines(&with(r#""e5f": "log""#)).unwrap();
    let mut own = 0usize;
    let ps: Vec<(u8, Vec<String>)> = p.iter().map(|(t, lines)| (*t, lines.iter().filter_map(|l| {
        if let Some(j) = l.strip_prefix("R ") { if j.contains("\"dip75\":") { own += 1; return None; } assert!(!j.contains("\"ev\":\"e5f_window\""), "no source try on the tapes: {j}"); Some(l.clone()) }
        else if let Some(j) = l.strip_prefix("F ") { Some(format!("F {}", super::super::dip65_tests::cut_key(j, "dip75_e5f").unwrap_or_else(|| j.to_string()))) }
        else if l.starts_with("L ") && l.contains("PRESEND LIVE LEDGER MODES dip75") { own += 1; None }
        else if l.starts_with("L ") { Some(match l.find(" | E5F LOG: ") { Some(i) => l[..i].to_string(), None => l.clone() }) }
        else { Some(l.clone()) }
    }).collect())).collect();
    let (d, n, ..) = ra_digest(&ps);
    eprintln!("dip75 golden, e5f log: {n} lines after the strip ({own} dip75 records / lines out), sha256 {d}");
    assert!(own >= 4);
    assert_eq!(d, DIP63_GOLDEN_RA, "\"e5f\": \"log\" must not change any other record");
    // THE COST (printed; generous bounds only): the per-arrival signer test and the per-trade hook, on and off
    let mut c = Ctx::new(&[]);
    let tk = c.token(1, 1000, 45 * S);
    let t = pl::Trade { mint: tk.mint, s: 1001, i: 5, j: 0, sig: [0u8; 64], user: [7u8; 32], buy: true, sol: 1, tok: 1, vsol: tk.v, vtok: tk.t, fbps: 95, cbps: 30, t_rx: 0 };
    let a = arbx::feeds::Arrival { feed: 0, slot: 1001, t_rx: 0, t_decoded: 0, executed: Some(true), tx: arbx::tx::Tx { keys: vec![[0x77; 32]], ..Default::default() }, poh: None, raw: arbx::feeds::RawTx::None, exec: None };
    const N: u32 = 2_000_000;
    let time = |f: &mut dyn FnMut()| { let t0 = Instant::now(); for _ in 0..N { f(); } t0.elapsed().as_nanos() as f64 / N as f64 };
    let off_a = time(&mut || { if std::hint::black_box(c.p.e5f.on) && a.executed == Some(true) { c.p.e5f_arrival(&a); } });
    c.keys(ON);
    let on_a = time(&mut || { if std::hint::black_box(c.p.e5f.on) && a.executed == Some(true) { c.p.e5f_arrival(std::hint::black_box(&a)); } });
    let on_t = time(&mut || { c.p.e5f_trade(std::hint::black_box(&t)); });
    c.try_(&REAL[0], tk.mint, 1010, 9);
    assert_eq!(c.p.e5f.open.len(), 1);
    let t2 = pl::Trade { s: 1011, ..t.clone() };
    let on_tw = time(&mut || { c.p.e5f_trade(std::hint::black_box(&t2)); });
    let tap = time(&mut || { arbx::feeds::e5f_note(std::hint::black_box(&[1u8; 64]), Some(&[0x77u8; 32]), 5); });
    c.keys(r#"{"e5f": "off"}"#);
    let tap_off = time(&mut || { arbx::feeds::e5f_note(std::hint::black_box(&[1u8; 64]), Some(&[0x77u8; 32]), 5); });
    eprintln!("dip75 e5f cost (ns per call): arrival test off {off_a:.1}, on (not a source) {on_a:.1} | trade hook on: no window on the mint {on_t:.1}, a window on it (tape full: the bound) {on_tw:.1} | feed tap: off {tap_off:.1}, on (not a source) {tap:.1}");
    assert!(off_a < 50.0 && on_a < 500.0 && on_t < 2_000.0 && on_tw < 5_000.0 && tap < 1_000.0, "far above anything expected: a regression");
}
