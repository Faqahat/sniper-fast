// =====================================================================================================================
// dip121 CV's two ways into the feed, both DEAD until "cv_mode" first leaves "off" (then: nothing of it changes what any other reader of the feed gets).
// A child module of feeds/grpc.rs: it shares the connection code and changes none of it.
//   THE SIDE CHANNEL (the main feed, executed pump transactions): what the study's tape had and the executed feed's ExecInfo does not carry, by
//     signature: the tips to the collector's tip accounts (the input "fee" is fee + tips), how many trade events stand in the first 12 "Program data"
//     lines (the tape keeps no more), and of a create: the number of instruction names in its log (the input "nix", at most 12), was it made through
//     the wrapper program (never bought), did it run InitializeMayhemState (no launch for the study), each created coin's name (the input "same").
//     OFF: one relaxed load a pump transaction in grpc.rs, nothing else; the map is emptied.
//   THE POOL STREAM (its own Yellowstone subscription: successful transactions that name PumpSwap): the events as the collector took them, from the
//     first 12 "Program data" lines of the log; fee and tips. Nothing runs unless CV's own thread starts it ("cv_pools" on).
//     dip122, only in a run started with CV's start option (`live`): a second filter on the same stream, every transaction that names our wallet, FAILED ONES TOO (`Own`: what became of a buy or
//     a sale of CV, and what the wallet's SOL changed by); and of each pool trade what a buy or sale of ours must name (`PoolLv`).
// =====================================================================================================================
use super::*;
use crate::cv::{self, PoolEv};
use std::collections::HashSet;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::RwLock;

pub static ON: AtomicBool = AtomicBool::new(false);
static TIPS: RwLock<Option<Arc<HashSet<Pk>>>> = RwLock::new(None);
/// of a create transaction
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Create { pub nix: u8, pub refused: bool, pub mayhem: bool, pub names: Vec<(Pk, u64)> }
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Note { pub tip: u64, /// trade events in the first 12 "Program data" lines (255: all of them)
    pub n12: u8, pub create: Option<Create> }
type Map = (rustc_hash::FxHashMap<[u8; 64], Note>, std::collections::VecDeque<[u8; 64]>);
static NOTES: std::sync::LazyLock<std::sync::Mutex<Map>> = std::sync::LazyLock::new(Default::default);
pub const MAX: usize = 20_000;
/// turn the side channel on or off; a list replaces the tip accounts
pub fn tap_set(on: bool, tips: Option<Vec<Pk>>) {
    if let Some(t) = tips { *TIPS.write().unwrap_or_else(|e| e.into_inner()) = Some(Arc::new(t.into_iter().collect())); }
    ON.store(on, Ordering::SeqCst);
    if !on { *NOTES.lock().unwrap_or_else(|e| e.into_inner()) = Default::default(); }
}
#[inline]
pub fn tap_is_on() -> bool { ON.load(Ordering::Relaxed) }
fn tips() -> Option<Arc<HashSet<Pk>>> { TIPS.read().unwrap_or_else(|e| e.into_inner()).clone() }
/// the positive SOL changes of the collector's tip accounts (collect.py "tips": its list, or an address that starts with "noz")
pub fn tip_of(m: &PbMeta, keys: &[Vec<u8>], lw: &[Vec<u8>], lr: &[Vec<u8>], tips: Option<&HashSet<Pk>>) -> u64 {
    let n = m.pre_balances.len().min(m.post_balances.len()).min(keys.len() + lw.len() + lr.len()); let mut tip = 0u64;
    for j in 0..n {
        let (a, b) = (m.pre_balances[j], m.post_balances[j]); if b <= a { continue; }
        let k = keys.get(j).or_else(|| lw.get(j.wrapping_sub(keys.len()))).or_else(|| lr.get(j.wrapping_sub(keys.len() + lw.len())));
        let Some(k) = k.and_then(|k| <[u8; 32]>::try_from(k.as_slice()).ok()) else { continue };
        if tips.is_some_and(|t| t.contains(&k)) || bs58::encode(k).into_string().starts_with("noz") { tip += b - a; }
    }
    tip
}
/// the log's "Program data" lines, decoded, at most `cap` of them (the collector's `ev`)
fn data_lines(logs: &[String], cap: usize) -> Vec<Vec<u8>> {
    use base64::Engine as _;
    logs.iter().filter_map(|l| l.strip_prefix("Program data: ")).take(cap).map(|s| base64::engine::general_purpose::STANDARD.decode(s.trim()).unwrap_or_default()).collect()
}
/// what the side channel notes of one executed pump transaction (pure)
pub fn note_of(m: &PbMeta, pb: &PbTransaction, lw: &[Vec<u8>], lr: &[Vec<u8>], has_create: bool, tips: Option<&HashSet<Pk>>) -> Note {
    let keys: &[Vec<u8>] = pb.message.as_ref().map_or(&[], |x| &x.account_keys[..]);
    let lines = m.log_messages.iter().filter(|l| l.starts_with("Program data: ")).count();
    let n12 = if lines <= cv::EV_CAP { 255 } else { data_lines(&m.log_messages, cv::EV_CAP).iter().filter(|r| crate::dip::trade_event_raw(r).is_some()).count() as u8 };
    let create = has_create.then(|| {
        let names: Vec<&str> = m.log_messages.iter().filter_map(|l| l.strip_prefix("Program log: Instruction: ")).collect();
        let key_at = |i: u32| -> Option<&Vec<u8>> { let i = i as usize; keys.get(i).or_else(|| lw.get(i.wrapping_sub(keys.len()))).or_else(|| lr.get(i.wrapping_sub(keys.len() + lw.len()))) };
        let wrapped = |i: u32| key_at(i).is_some_and(|k| bs58::encode(k).into_string().starts_with(cv::WRAPPER));
        let progs = pb.message.as_ref().is_some_and(|x| x.instructions.iter().any(|ix| wrapped(ix.program_id_index))) || m.inner_instructions.iter().any(|g| g.instructions.iter().any(|ix| wrapped(ix.program_id_index)));
        let mut c = Create { nix: names.len().min(12) as u8, refused: progs || names.first() == Some(&cv::WRAPPER_IX), mayhem: names.iter().take(12).any(|n| *n == "InitializeMayhemState"), names: Vec::new() };
        for raw in data_lines(&m.log_messages, usize::MAX) {
            if raw.len() < 12 || raw[..8] != crate::dip::CREATE_EVENT_DISC { continue; }
            let n = u32::from_le_bytes(raw[8..12].try_into().unwrap()) as usize; let Some(name) = raw.get(12..12 + n) else { continue }; let mut o = 12 + n;
            for _ in 0..2 { let Some(l) = raw.get(o..o + 4).map(|x| u32::from_le_bytes(x.try_into().unwrap()) as usize) else { break }; o += 4 + l; }
            if let Some(mint) = raw.get(o..o + 32).and_then(|x| <[u8; 32]>::try_from(x).ok()) { c.names.push((mint, cv::name_key(name))); }
        }
        c
    });
    Note { tip: tip_of(m, keys, lw, lr, tips), n12, create }
}
/// the feed's side: one executed OK pump transaction
pub fn note(sig: &[u8], m: &PbMeta, pb: &PbTransaction, lw: &[Vec<u8>], lr: &[Vec<u8>], has_create: bool) {
    let Ok(s) = <[u8; 64]>::try_from(sig) else { return }; let n = note_of(m, pb, lw, lr, has_create, tips().as_deref());
    let mut g = NOTES.lock().unwrap_or_else(|e| e.into_inner()); let (map, order) = &mut *g;
    if map.insert(s, n).is_none() { order.push_back(s); }
    while order.len() > MAX { if let Some(k) = order.pop_front() { map.remove(&k); } }
}
/// the note of `sig` (taken). None: the feed told none (the channel was off then, or the transaction is older than the map holds)
pub fn take(sig: &[u8; 64]) -> Option<Note> { if !tap_is_on() { return None; } NOTES.lock().unwrap_or_else(|e| e.into_inner()).0.remove(sig) }

// ---------------------------------------------------------------------------------------------------------------- the pool stream
/// dip122: a pool's opening or the state behind a trade of it, with the addresses a transaction of ours names
#[derive(Clone, Debug, PartialEq)]
pub struct PoolLv { pub pool: Pk, /// the coin (an opening only)
    pub mint: Option<Pk>, pub prog: Pk, pub st: crate::gd::PoolSt, pub creator: Pk, pub fee_to: Pk, pub user: Pk }
/// dip122: a transaction of our own wallet, landed or failed
#[derive(Clone, Debug, PartialEq)]
pub struct Own { pub sig: [u8; 64], pub slot: u64, pub idx: u32, pub t: u64, pub ok: bool, pub err: Option<u32>, pub err_ix: Option<u8>, pub fee: u64, pub delta: i64, /// pump's and PumpSwap's events of a landed one
    pub evs: Vec<Vec<u8>> }
/// one successful PumpSwap transaction as CV's stream hands it over
#[derive(Clone, Debug)]
pub struct PTx { /// dip122: empty but in a run that may have CV live
    pub lv: Vec<PoolLv>, pub slot: u64, pub idx: u32, pub t: u64, pub fee: u64, pub tip: u64, pub evs: Vec<PoolEv>, /// the whole address of the coin of each pool that opens in it
    pub mints: Vec<(u64, Pk)>, /// PumpSwap events the transaction holds beyond the first 12 log lines (the tape does not have them, so they are not taken)
    pub beyond: u32 }
/// a PumpSwap event's bytes -> what the study's extractor takes of it (pxp.cpp)
pub fn pool_ev(raw: &[u8]) -> Option<PoolEv> {
    if crate::pool::is_create(raw) {
        let pk = |o: usize| -> Pk { raw[o..o + 32].try_into().unwrap() }; let u = |o: usize| u64::from_le_bytes(raw[o..o + 8].try_into().unwrap());
        return Some(PoolEv::Create { pool: cv::key(&pk(173)), coin: cv::key(&pk(50)), wsol: pk(82) == *crate::gd::WSOL, base: u(132), quote: u(140) });
    }
    match crate::pool::event(raw)? { crate::pool::Ev::Trade(t) => Some(PoolEv::Trade { pool: cv::key(&t.pool), user: cv::key(&t.user), buy: t.buy, base: t.base, q: t.q, y: t.pool_base, x: t.pool_quote, virt: t.virt, lp_bps: t.lp_bps }), crate::pool::Ev::Bad => Some(PoolEv::Bad), crate::pool::Ev::Create(_) => None }
}
/// dip122: an update -> our own transaction (None: our wallet does not pay it). Pure
pub fn own_tx(u: &UpdateTx, t: u64, own: &Pk) -> Option<Own> {
    let info = u.transaction.as_ref()?; if info.is_vote { return None; } let pb = info.transaction.as_ref()?; let meta = info.meta.as_ref()?; if pb.message.as_ref()?.account_keys.first()?.as_slice() != own.as_slice() { return None; } let e = meta.err.as_ref();
    // (InstructionError: the variant's number 8, the instruction's place)
    Some(Own { sig: info.signature.as_slice().try_into().unwrap_or([0u8; 64]), slot: u.slot, idx: info.index as u32, t, ok: e.is_none(), err: e.and_then(|e| crate::feeds::custom_code(&e.err)), err_ix: e.and_then(|e| (e.err.get(0..4) == Some(&8u32.to_le_bytes()[..])).then(|| e.err.get(4).copied()).flatten()), fee: meta.fee,
        delta: meta.post_balances.first().copied().unwrap_or(0) as i64 - meta.pre_balances.first().copied().unwrap_or(0) as i64, evs: if e.is_none() { data_lines(&meta.log_messages, usize::MAX) } else { Vec::new() } })
}
/// dip122: what a trade or an opening says of the pool for a transaction of ours
fn pool_lv(raws: &[Vec<u8>], m: &PbMeta, keys: &[Vec<u8>]) -> Vec<PoolLv> {
    raws.iter().filter_map(|r| match crate::pool::event(r)? {
        crate::pool::Ev::Trade(t) => Some(PoolLv { pool: t.pool, mint: None, prog: [0; 32], st: t.after(), creator: t.coin_creator, fee_to: t.fee_to, user: t.user }),
        crate::pool::Ev::Create(c) => { let has = |p: &Pk| { let a = crate::pda::ata(&c.pool, &c.base_mint, p); keys.iter().chain(&m.loaded_writable_addresses).chain(&m.loaded_readonly_addresses).any(|k| k.as_slice() == a.as_slice()) }; let prog = if has(&crate::pda::TOKEN_2022) || !has(&crate::pda::TOKEN_PROGRAM) { *crate::pda::TOKEN_2022 } else { *crate::pda::TOKEN_PROGRAM };
            Some(PoolLv { pool: c.pool, mint: Some(c.base_mint), prog, st: Default::default(), creator: c.coin_creator, fee_to: [0; 32], user: c.creator }) }
        crate::pool::Ev::Bad => None }).collect()
}
/// one Yellowstone transaction update -> PTx (None: a vote, a failed one, or one without a PumpSwap event). Pure
pub fn pool_tx(u: UpdateTx, t: u64, tips: Option<&HashSet<Pk>>) -> Option<PTx> { pool_tx_lv(u, t, tips, false) }
/// dip122: the same; `lv`: with what a transaction of ours must name
pub fn pool_tx_lv(u: UpdateTx, t: u64, tips: Option<&HashSet<Pk>>, lv: bool) -> Option<PTx> {
    let info = u.transaction?; if info.is_vote { return None; } let pb = info.transaction.as_ref()?; let meta = info.meta.as_ref()?; if meta.err.is_some() { return None; }
    let keys: &[Vec<u8>] = pb.message.as_ref().map_or(&[], |x| &x.account_keys[..]);
    let raws = data_lines(&meta.log_messages, cv::EV_CAP); let evs: Vec<PoolEv> = raws.iter().filter_map(|r| pool_ev(r)).collect();
    let mints: Vec<(u64, Pk)> = raws.iter().filter(|r| crate::pool::is_create(r)).map(|r| { let m: Pk = r[50..82].try_into().unwrap(); (cv::key(&m), m) }).collect();
    let all = meta.log_messages.iter().filter(|l| l.starts_with("Program data: ")).count();
    let beyond = if all > cv::EV_CAP { data_lines(&meta.log_messages, usize::MAX)[cv::EV_CAP..].iter().filter(|r| pool_ev(r).is_some()).count() as u32 } else { 0 };
    if evs.is_empty() && beyond == 0 { return None; }
    Some(PTx { lv: if lv { pool_lv(&raws, meta, keys) } else { Vec::new() }, slot: u.slot, idx: info.index as u32, t, fee: meta.fee, tip: tip_of(meta, keys, &meta.loaded_writable_addresses, &meta.loaded_readonly_addresses, tips), evs, mints, beyond })
}
/// CV's subscription, once: every update to `sink` (its size on the wire; the PumpSwap transaction in it, if it is one that counts). false: stop. The caller reconnects
pub async fn pool_once(url: &str, token: Option<&str>, header: Option<&str>, tips: Option<Arc<HashSet<Pk>>>, own: Option<Pk>, sink: &mut (dyn FnMut(usize, Option<PTx>, Option<Own>, Option<i64>) -> bool + Send)) -> Result<()> {
    let mut grpc = tonic::client::Grpc::new(channel(url).await?).max_decoding_message_size(256 * 1024 * 1024);
    grpc.ready().await.context("service not ready")?;
    let filter = FilterTx { vote: Some(false), failed: Some(false), account_include: vec![bs58::encode(*crate::gd::PUMPSWAP).into_string()], ..Default::default() };
    let mut tx = HashMap::from([("cv".to_string(), filter)]); if let Some(w) = own { tx.insert("own".to_string(), FilterTx { vote: Some(false), failed: None, account_include: vec![bs58::encode(w).into_string()], ..Default::default() }); }
    let first = SubscribeRequest { transactions: tx, commitment: Some(0), ..Default::default() };
    let ping = SubscribeRequest { ping: Some(Ping { id: 1 }), ..Default::default() };
    bidi(&mut grpc, "/geyser.Geyser/Subscribe", first, ping, token, header, |m: SubscribeUpdate| {
        let t = now_ns(); let bytes = prost::Message::encoded_len(&m);
        let lag = m.created_at.as_ref().map(|c| t as i64 - (c.seconds * 1_000_000_000 + c.nanos as i64));
        let o = own.and_then(|w| m.transaction.as_ref().and_then(|u| own_tx(u, t, &w))); let x = m.transaction.and_then(|u| pool_tx_lv(u, t, tips.as_deref(), own.is_some())); sink(bytes, x, o, lag)
    }).await
}
/// the update a provider would send (the tests): events as log lines, balances of the named accounts before and after
pub fn synth(slot: u64, idx: u64, ok: bool, fee: u64, keys: &[Pk], bal: &[(u64, u64)], evs: &[Vec<u8>], logs: &[&str]) -> UpdateTx {
    use base64::Engine as _;
    let mut l: Vec<String> = logs.iter().map(|s| s.to_string()).collect(); l.extend(evs.iter().map(|e| format!("Program data: {}", base64::engine::general_purpose::STANDARD.encode(e))));
    let meta = PbMeta { fee, err: (!ok).then(|| PbTxError { err: vec![0; 4] }), log_messages: l, pre_balances: bal.iter().map(|b| b.0).collect(), post_balances: bal.iter().map(|b| b.1).collect(), ..Default::default() };
    let msg = PbMessage { account_keys: keys.iter().map(|k| k.to_vec()).collect(), ..Default::default() };
    UpdateTx { transaction: Some(TxInfo { signature: vec![0u8; 64], is_vote: false, transaction: Some(PbTransaction { message: Some(msg), ..Default::default() }), meta: Some(meta), index: idx }), slot, bank_id: 0 }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn pk(n: u8) -> Pk { [n; 32] }
    fn create_ev(name: &str, mint: Pk) -> Vec<u8> { let mut b = crate::dip::CREATE_EVENT_DISC.to_vec(); for s in [name, "SYM", "ipfs://x/y"] { b.extend((s.len() as u32).to_le_bytes()); b.extend(s.as_bytes()); } for k in [mint, pk(0xB2), pk(0xC3), pk(0xD4)] { b.extend(k); } b }
    /// the side channel: off = no note at all; on = the tips of the listed accounts, the create's facts, the cap of 12
    #[test]
    fn dip121_side_channel() {
        let tipk = pk(0x77); let wrapper: Pk = bs58::decode(format!("{}{}", cv::WRAPPER, "2".repeat(36))).into_vec().unwrap().try_into().unwrap();
        let u = synth(5, 3, true, 6_000, &[pk(1), tipk, pk(9)], &[(100, 90), (10, 510), (7, 9)], &[create_ev("  Dog Coin ", pk(0x41))], &["Program log: Instruction: CreateV2", "Program log: Instruction: InitializeMint2", "Program log: Instruction: Buy"]);
        let (info, sig) = (u.transaction.unwrap(), [0u8; 64]); let (m, pb) = (info.meta.unwrap(), info.transaction.unwrap());
        assert!(!tap_is_on()); assert_eq!(take(&sig), None, "off: nothing is asked, nothing is kept");
        let set: HashSet<Pk> = [tipk].into_iter().collect(); let n = note_of(&m, &pb, &[], &[], true, Some(&set));
        assert_eq!(n.tip, 500, "only the listed account's gain"); assert_eq!(n.n12, 255); let c = n.create.clone().unwrap(); assert_eq!((c.nix, c.refused, c.mayhem), (3, false, false)); assert_eq!(c.names, vec![(pk(0x41), cv::name_key(b"dog coin"))]);
        assert_eq!(note_of(&m, &pb, &[], &[], false, None), Note { tip: 0, n12: 255, create: None });
        // a wrapped create, a mayhem one, more than 12 names
        let mut m2 = m.clone(); m2.log_messages.insert(0, format!("Program log: Instruction: {}", cv::WRAPPER_IX)); assert!(note_of(&m2, &pb, &[], &[], true, None).create.unwrap().refused);
        let mut pb2 = pb.clone(); pb2.message.as_mut().unwrap().account_keys.push(wrapper.to_vec()); assert!(!note_of(&m, &pb2, &[], &[], true, None).create.unwrap().refused, "named, not run"); pb2.message.as_mut().unwrap().instructions.push(PbIx { program_id_index: 3, ..Default::default() }); assert!(note_of(&m, &pb2, &[], &[], true, None).create.unwrap().refused);
        let mut m4 = m.clone(); m4.inner_instructions.push(PbInnerIxs { index: 0, instructions: vec![PbInnerIx { program_id_index: 0, ..Default::default() }] }); assert!(note_of(&m4, &pb, &[], &[wrapper.to_vec()], true, None).create.is_some_and(|c| !c.refused)); m4.inner_instructions[0].instructions[0].program_id_index = 3; assert!(note_of(&m4, &pb, &[], &[wrapper.to_vec()], true, None).create.unwrap().refused, "run from inside, found behind a lookup table");
        let mut m3 = m.clone(); for _ in 0..12 { m3.log_messages.push("Program log: Instruction: X".into()); } m3.log_messages.push("Program log: Instruction: InitializeMayhemState".into()); let c3 = note_of(&m3, &pb, &[], &[], true, None).create.unwrap(); assert_eq!((c3.nix, c3.mayhem), (12, false), "the launch table keeps 12 names: a name behind them is not seen");
        m3.log_messages.insert(1, "Program log: Instruction: InitializeMayhemState".into()); assert!(note_of(&m3, &pb, &[], &[], true, None).create.unwrap().mayhem);
        // the 13th "Program data" line is not in the tape
        let tr = |n: u8| { let mut r = crate::dip::TRADE_EVENT_DISC.to_vec(); r.resize(217, n); r }; let many: Vec<Vec<u8>> = (0..14).map(tr).collect(); let u = synth(5, 4, true, 5_000, &[pk(1)], &[], &many, &[]); let info = u.transaction.unwrap();
        assert_eq!(note_of(&info.meta.unwrap(), &info.transaction.unwrap(), &[], &[], false, None).n12, 12);
        // on: kept by signature, taken once; off again: emptied
        tap_set(true, Some(vec![tipk])); note(&sig, &m, &pb, &[], &[], true); let got = take(&sig).unwrap(); assert_eq!(got.tip, 500); assert_eq!(take(&sig), None); note(&sig, &m, &pb, &[], &[], true); tap_set(false, None); assert_eq!(take(&sig), None);
        tap_set(true, None); assert_eq!(take(&sig), None, "turning it off emptied the map"); tap_set(false, None);
        // off: nothing is handed out, even a note that a decoder call stored just behind the switch
        note(&sig, &m, &pb, &[], &[], true); assert_eq!(take(&sig), None); tap_set(false, None);
    }
    /// the pool stream's reader: the events of the first 12 log lines, fee and tips; failed and empty ones are nothing
    #[test]
    fn dip121_pool_tx() {
        let (pool, user, mint) = (pk(0x50), pk(0x51), pk(0x52)); let st = crate::gd::PoolSt { base: 900_000_000_000_000, quote: 80_000_000_000, vq: 0, lp: 20, proto: 5, cr: 5 };
        let (buy, _) = crate::pool::synth::buy(&pool, &user, 1_000_000_000, 0, &st); let mut cr = crate::pool::synth::create(&pool, &mint, &crate::gd::WSOL, 1, 2); cr[132..140].copy_from_slice(&900_000_000_000_000u64.to_le_bytes()); cr[140..148].copy_from_slice(&80_000_000_000u64.to_le_bytes());
        let tipk = pk(0x77); let set: HashSet<Pk> = [tipk].into_iter().collect();
        let x = pool_tx(synth(9, 4, true, 5_900, &[user, tipk], &[(50, 40), (1, 31)], &[cr.clone(), buy.clone()], &[]), 77, Some(&set)).unwrap();
        assert_eq!((x.slot, x.idx, x.t, x.fee, x.tip, x.evs.len(), x.beyond), (9, 4, 77, 5_900, 30, 2, 0)); assert_eq!(x.mints, vec![(cv::key(&mint), mint)]);
        assert!(matches!(x.evs[0], PoolEv::Create { pool: p, coin: c, wsol: true, base: 900_000_000_000_000, quote: 80_000_000_000 } if p == cv::key(&pool) && c == cv::key(&mint)), "the pool's own amounts, as the study's extractor reads them");
        assert!(matches!(x.evs[1], PoolEv::Trade { pool: p, user: w, buy: true, x: 80_000_000_000, y: 900_000_000_000_000, .. } if p == cv::key(&pool) && w == cv::key(&user)));
        assert!(pool_tx(synth(9, 4, false, 5_900, &[user], &[], &[buy.clone()], &[]), 0, None).is_none(), "a failed one");
        assert!(pool_tx(synth(9, 4, true, 5_900, &[user], &[], &[], &[]), 0, None).is_none(), "one that did nothing");
        let many: Vec<Vec<u8>> = (0..15).map(|_| buy.clone()).collect(); let x = pool_tx(synth(9, 5, true, 5_000, &[user], &[], &many, &[]), 0, None).unwrap(); assert_eq!((x.evs.len(), x.beyond), (12, 3));
    }
    /// dip122: our own transactions, landed and failed: what the wallet's SOL changed by, where it failed; nobody else's. And what a pool's opening and trade say for a transaction of ours
    #[test]
    fn dip122_our_own_transactions_and_the_pools_addresses() {
        let (us, pool, mint) = (pk(0x5A), pk(0x50), pk(0x52)); let u = synth(9, 4, true, 5_900, &[us, pk(3)], &[(1_000_000, 400_000)], &[vec![1, 2, 3]], &[]); let x = own_tx(&u, 77, &us).unwrap(); assert_eq!((x.slot, x.idx, x.t, x.ok, x.fee, x.delta, x.evs.len(), x.err), (9, 4, 77, true, 5_900, -600_000, 1, None)); assert!(own_tx(&u, 77, &pk(3)).is_none(), "named, not the payer: not ours");
        let mut f = synth(9, 5, false, 5_000, &[us], &[(1_000, 900)], &[vec![1]], &[]); let mut e = 8u32.to_le_bytes().to_vec(); e.push(4); e.extend(25u32.to_le_bytes()); e.extend(6005u32.to_le_bytes()); f.transaction.as_mut().unwrap().meta.as_mut().unwrap().err = Some(PbTxError { err: e }); let x = own_tx(&f, 1, &us).unwrap(); assert_eq!((x.ok, x.err, x.err_ix, x.delta, x.evs.len()), (false, Some(6005), Some(4), -100, 0)); assert!(pool_tx_lv(f, 1, None, true).is_none(), "a failed one is no row"); let mut v = u.clone(); v.transaction.as_mut().unwrap().is_vote = true; assert!(own_tx(&v, 1, &us).is_none());
        let st = crate::gd::PoolSt { base: 900_000_000_000_000, quote: 80_000_000_000, vq: 3, lp: 20, proto: 5, cr: 100 }; let (buy, after) = crate::pool::synth::buy(&pool, &pk(7), 1_000_000_000, 0, &st); let cr = crate::pool::synth::create(&pool, &mint, &crate::gd::WSOL, 900_000_000_000_000, 80_000_000_000);
        for prog in [*crate::pda::TOKEN_2022, *crate::pda::TOKEN_PROGRAM] { let acc = crate::pda::ata(&pool, &mint, &prog); let x = pool_tx_lv(synth(9, 4, true, 5_900, &[pk(7), acc], &[], &[cr.clone(), buy.clone()], &[]), 1, None, true).unwrap(); assert!(x.lv.len() == 2 && x.lv[0].mint == Some(mint) && x.lv[0].pool == pool && x.lv[0].prog == prog, "{:?}", x.lv); assert!(x.lv[1].mint.is_none() && x.lv[1].pool == pool && x.lv[1].user == pk(7) && (x.lv[1].st.base, x.lv[1].st.quote) == (after.base, after.quote)); }
        assert!(pool_tx(synth(9, 4, true, 5_900, &[pk(7)], &[], &[buy], &[]), 1, None).unwrap().lv.is_empty(), "without the start option nothing of it is made");
    }
}
