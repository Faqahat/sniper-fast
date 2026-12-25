//! THE THIRD REVIEW'S FIVE POINTS IN THE FINISHED PROGRAM, and the alarm beside it. The network and the life are the reviewer's (dress_review3.rs of his
//! branch, with his own tests left out). Every address in here is 127.0.0.1.
//!   LPBOT_BIN=.../release/lpbot LPBOT_DIR=/some/folder cargo test --test dress_third -- --ignored --nocapture --test-threads 1
//! (one after the other; ALARM=.../lpbot-alarm.sh for another copy of the script than the one in tools/)
#![allow(dead_code)]
mod common;
#[path = "common/market.rs"] mod market;
#[path = "../../../src/bin/lpbot/ix.rs"] mod ix;
use arbx::build::{self, Ix};
use arbx::feeds::grpc::{pool::synth, SubscribeUpdate};
use arbx::gd;
use arbx::pda::{ata, TOKEN_2022};
use arbx::tx::{b58, Pk};
use base64::Engine as _;
use common::*;
use market::*;
use prost::Message;
use serde_json::{json, Value};
use std::io::Write;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

#[derive(Clone)]
struct Snap { slot: u64, bh: [u8; 32], lam: u64, acc: Vec<(String, Value)> }
struct Net { /** the live stream does not bring our transactions that went through after he left */ miss_exit: bool, /** review 5: (nodes, slots): these nodes show EVERYTHING as it was so many slots ago */ lag: (u8, u64), snaps: std::collections::VecDeque<Snap>, /** these nodes show these accounts of ours at a fresh slot, whatever is true */ ghost: (u8, Vec<(String, Value)>), /** (nodes, lamports): a wrong balance */ rich: (u8, i64), /** (nodes, answers a second): HTTP 429 above that */ rate: (u8, u32), tokens: [(u64, u32); 2], too_many: [u32; 2], /** (nodes, ms) before every answer */ slow: (u8, u64), /** nodes that refuse to list accounts */ no_list: u8, /** (node, method, answered) -> how often */ calls: std::collections::BTreeMap<(u8, String), u32>, t0: Option<Instant>, /** review 4: nodes (1 first, 2 second) whose list of the wallet is empty at a fresh slot */ empty: u8, /** nodes that refuse the history of a token account */ no_hist: u8, /** nodes that do not know these transactions */ miss: (u8, Vec<String>), /** nodes that show the wallet as it was, so many slots behind */ old: Option<(u8, u64, Value)>, /** 1: another copy lands than the one the stream shows, 2: and it lands unseen; 3 and 4: the steps after that */ alt: u8, alt_at: Option<Instant>, /** 1: the first node has no history, 2: the second */ weak: u8, /** the same: it never answers a question */ mute: u8, hold: bool, held: Vec<Vec<u8>>, no_status: bool, dead2: bool, seq: u8, seq_at: Option<Instant>, only2: bool, dead1: bool, no_tx: bool, no_sale: bool, miss_entry: bool, seen_in: bool, refuse: bool, gone_fee: u64, reads: u32, stuck_bh: Option<[u8; 32]>, m: Market, slot: u64, idx: u64, n: u32, feed: tokio::sync::broadcast::Sender<Vec<u8>>, left_at: Option<Instant>, exit_us: Vec<f64>, got: Vec<(String, bool)>, bh: [u8; 32], silent: bool, hist: Vec<Value>, asked: std::collections::BTreeMap<String, u32>, bhs: std::collections::HashMap<[u8; 32], u64>, stale: Option<(u64, [u8; 32])>, dead: u32, fork: Option<Instant>, forked: u32, want_fork: bool, stale2: bool, hide: bool, lose: bool, lost: u32, /** copies of what is in the chain already */ again: u32, bht: std::collections::HashMap<[u8; 32], u64> }
impl Net {
    fn send(&mut self, sig: &[u8], signer: Pk, ok: bool, fee: u64, keys: &[Pk], evs: &[Vec<u8>]) {
        if self.silent || (self.miss_exit && signer == self.m.me && ok && self.left_at.is_some()) { return; }
        if self.miss_entry && signer == self.m.me && ok && !self.seen_in { self.seen_in = true; println!("the stream loses our entry"); return; }
        let keys: Vec<Pk> = keys.iter().filter(|k| **k != *gd::PUMPSWAP).copied().collect(); // synth names the program itself
        let mut u = synth(self.slot, self.idx, signer, ok, None, fee, &keys, evs);
        u.transaction.as_mut().unwrap().signature = sig.to_vec();
        let mut b = SubscribeUpdate { transaction: Some(u), ..Default::default() }.encode_to_vec();
        let mut f = vec![0u8]; f.extend((b.len() as u32).to_be_bytes()); f.append(&mut b);
        let _ = self.feed.send(f);
    }
    fn run(&mut self, raw: &[u8]) -> Res {
        self.idx += 1;
        let b0 = self.m.sim.lam(&self.m.me);
        let r = self.m.sim.run(raw);
        let (t, _) = arbx::tx::parse_wire(raw).unwrap();
        if t.keys[0] == self.m.me { // as getTransaction tells it
            let (mut keys, me): (Vec<String>, _) = (t.keys.iter().map(b58).collect(), b58(&gd::PUMPSWAP));
            let pi = keys.iter().position(|k| *k == me).unwrap_or_else(|| { keys.push(me); keys.len() - 1 });
            let ins: Vec<Value> = r.evs.iter().map(|e| { let mut d = gd::EV_CPI.to_vec(); d.extend(e); json!({"programIdIndex": pi, "accounts": [], "data": bs58::encode(d).into_string()}) }).collect();
            self.hist.push(json!({"slot": self.slot, "blockTime": 1_797_000_000u64, "transaction": {"signatures": [bs58::encode(&raw[1..65]).into_string()], "message": {"accountKeys": keys}},
                "meta": {"err": r.err, "fee": r.fee, "innerInstructions": [{"index": 0, "instructions": ins}], "loadedAddresses": {"writable": [], "readonly": []}, "preBalances": [b0], "postBalances": [self.m.sim.lam(&self.m.me)]}}));
        }
        self.send(&raw[1..65], t.keys[0], r.err.is_none(), r.fee, &t.keys[1..], &r.evs);
        r
    }
    fn by(&mut self, who: u8, ixs: Vec<Ix>) { self.n += 1; let k = key(who); let mut v = vec![build::cu_limit_ix(400_000 + self.n)]; v.extend(ixs); let raw = build::sign(&build::compile_v0(pkof(&k), &v, [9; 32], &[], &[]).unwrap(), &k); let r = self.run(&raw); assert!(r.err.is_none(), "{:?} {:?}", r.err, r.logs); }
    fn norm(&mut self, sol: u64) { let i = buy_v2(&self.m.norm, pkof(&key(3)), ix::buyback(0), sol); self.by(3, vec![i]); }
    fn swap(&mut self, sol: u64, back: bool) {
        let (s, u) = (self.m.side.clone(), pkof(&key(3)));
        let i = if back { let (b, q) = (self.m.sim.tokens(&s.base_vault), self.m.sim.tokens(&s.quote_vault)); buy_v2(&s, u, ix::buyback(2), (sol as u128 * q as u128 / b as u128) as u64) } else { ix::sell_v2(&s, u, ix::buyback(2), sol, 1) };
        self.by(3, vec![i]);
    }
    fn high(&self) -> bool { let t = |k: &Pk| self.m.sim.tokens(k) as f64; let (s, n) = (&self.m.side, &self.m.norm); t(&s.base_vault) / t(&s.quote_vault) > t(&n.quote_vault) / t(&n.base_vault) }
    /// a CreatePoolEvent as the program writes it (the fields the reader uses)
    fn created(&mut self, pool: Pk, creator: Pk, base: Pk, quote: Pk, b: u64, q: u64, index: u16, liq: u64) {
        let mut e = vec![0u8; 340];
        e[..8].copy_from_slice(&gd::EV_CREATE_POOL);
        e[16..18].copy_from_slice(&index.to_le_bytes()); e[18..50].copy_from_slice(&creator); e[50..82].copy_from_slice(&base); e[82..114].copy_from_slice(&quote);
        e[116..124].copy_from_slice(&b.to_le_bytes()); e[124..132].copy_from_slice(&q.to_le_bytes()); e[156..164].copy_from_slice(&liq.to_le_bytes()); e[173..205].copy_from_slice(&pool);
        self.idx += 1; self.n += 1;
        let mut sig = [0u8; 64]; sig[..4].copy_from_slice(&self.n.to_le_bytes()); sig[5] = 7;
        self.send(&sig, creator, true, 5_000, &[pool], &[e]);
    }
    fn account(&self, k: &Pk) -> Value {
        // the two program accounts: only their heads are asked for
        for (p, s) in [("6naEzKeUuFh1Jeeu51NXQgr5qkXgXtc9WKNct4xynVJc", 477_469_907u64), ("75Uu23mqWBb8LM8vDppqC1mQAnCcBuLXhVaDezVMQLRw", 471_854_409)] { if *k == arbx::tx::pk(p) { let mut d = vec![3u8, 0, 0, 0]; d.extend(s.to_le_bytes()); d.resize(45, 0); return json!({"lamports": 1, "owner": "BPFLoaderUpgradeab1e11111111111111111111111", "data": [base64::engine::general_purpose::STANDARD.encode(d), "base64"], "executable": false, "rentEpoch": 0, "space": 45}); } }
        self.m.sim.get(k).map_or(Value::Null, |a| json!({"lamports": a.lamports, "owner": b58(&a.owner.to_bytes()), "data": [base64::engine::general_purpose::STANDARD.encode(&a.data), "base64"], "executable": false, "rentEpoch": 0, "space": a.data.len()})) }
    /// review 5: a node that lags, or that shows what is not there
    fn special(&mut self, q: &Value, who: u8) -> Option<Value> {
        let m = q["method"].as_str().unwrap_or("").to_string();
        let own = |k: &str, l: &[(String, Value)]| l.iter().find(|a| a.0 == k).map(|a| a.1.clone());
        if self.ghost.0 & who != 0 {
            let l = self.ghost.1.clone(); let s = self.slot;
            if m == "getTokenAccountsByOwner" { return Some(json!({"context": {"slot": s}, "value": l.iter().filter(|a| !a.1.is_null()).map(|(k, a)| json!({"pubkey": k, "account": a})).collect::<Vec<_>>()})); }
            if m == "getMultipleAccounts" { let ks: Vec<String> = q["params"][0].as_array().unwrap().iter().map(|k| k.as_str().unwrap().into()).collect(); if ks.iter().any(|k| own(k, &l).is_some()) { return Some(json!({"context": {"slot": s}, "value": ks.iter().map(|k| own(k, &l).unwrap_or_else(|| self.account(&arbx::tx::pk(k)))).collect::<Vec<_>>()})); } }
        }
        if self.rich.0 & who != 0 && m == "getBalance" { return Some(json!({"context": {"slot": self.slot}, "value": self.m.sim.lam(&self.m.me) as i64 + self.rich.1})); }
        if self.lag.0 & who == 0 || self.lag.1 == 0 { return None; }
        let s = self.slot - self.lag.1; let x = self.snaps.iter().rev().find(|x| x.slot <= s).or(self.snaps.front())?.clone(); let ctx = |v: Value| Some(json!({"context": {"slot": s}, "value": v}));
        match m.as_str() {
            "getSlot" => Some(json!(s)), "getBlockHeight" => Some(json!(s - 40)), "getBalance" => ctx(json!(x.lam)),
            "getLatestBlockhash" => ctx(json!({"blockhash": bs58::encode(x.bh).into_string(), "lastValidBlockHeight": s + 150})),
            "getTokenAccountsByOwner" => ctx(json!(x.acc[1..].iter().filter(|a| !a.1.is_null()).map(|(k, a)| json!({"pubkey": k, "account": a})).collect::<Vec<_>>())),
            "getMultipleAccounts" => { let ks: Vec<String> = q["params"][0].as_array().unwrap().iter().map(|k| k.as_str().unwrap().into()).collect(); ctx(Value::Array(ks.iter().map(|k| own(k, &x.acc).unwrap_or_else(|| self.account(&arbx::tx::pk(k)))).collect())) }
            "getSignatureStatuses" => ctx(Value::Array(q["params"][0].as_array().unwrap().iter().map(|g| self.hist.iter().find(|t| t["transaction"]["signatures"][0] == *g && t["slot"].as_u64().unwrap() <= s).map_or(Value::Null, |t| json!({"slot": t["slot"], "err": t["meta"]["err"], "confirmationStatus": "confirmed"}))).collect())),
            "getSignaturesForAddress" if q["params"][0] != b58(&gd::PUMPSWAP).as_str() => Some(Value::Array(self.hist.iter().rev().filter(|t| t["slot"].as_u64().unwrap() <= s && t["transaction"]["message"]["accountKeys"].as_array().unwrap().contains(&q["params"][0])).map(|t| json!({"signature": t["transaction"]["signatures"][0], "slot": t["slot"], "err": t["meta"]["err"]})).collect())),
            "getTransaction" => self.hist.iter().find(|t| t["transaction"]["signatures"][0] == q["params"][0]).map(|t| if t["slot"].as_u64().unwrap() <= s { t.clone() } else { Value::Null }),
            _ => None,
        }
    }
    fn snap(&mut self) { let me = self.m.me; let ks = [self.m.side.lp_mint, ata(&me, &self.m.side.lp_mint, &TOKEN_2022), ata(&me, &self.m.coin, &TOKEN_2022)]; let acc = ks.iter().map(|k| (b58(k), self.account(k))).collect(); let (slot, bh, lam) = (self.slot, self.bh, self.m.sim.lam(&me)); self.snaps.push_back(Snap { slot, bh, lam, acc }); if self.snaps.len() > 400 { self.snaps.pop_front(); } }
    /// is this call over the limit of this node?
    fn over_rate(&mut self, who: u8) -> bool { if self.rate.0 & who == 0 { return false; } let sec = self.t0.get_or_insert_with(Instant::now).elapsed().as_secs(); let t = &mut self.tokens[who as usize - 1]; if t.0 != sec { *t = (sec, 0); } t.1 += 1; if t.1 > self.rate.1 { self.too_many[who as usize - 1] += 1; true } else { false } }
    /// the node and the sender
    fn answer(&mut self, q: &Value, first: bool) -> Value {
        if (self.dead1 && first) || (self.dead2 && !first) || (self.no_tx && q["method"] == "getTransaction") { return json!({"__error": "not available in your plan"}); }
        if q["method"] == "getTokenAccountsByOwner" { self.reads += 1; }
        let who = if first { 1u8 } else { 2 };
        if self.no_list & who != 0 && q["method"] == "getTokenAccountsByOwner" { return json!({"__error": "getTokenAccountsByOwner is not available in your plan"}); }
        if let Some(v) = self.special(q, who) { return v; }
        if q["method"] == "getTokenAccountsByOwner" { if self.empty & who != 0 { return json!({"context": {"slot": self.slot}, "value": []}); } if let Some((w, behind, v)) = &self.old { if w & who != 0 { return json!({"context": {"slot": self.slot - behind}, "value": v}); } } }
        if self.no_hist & who != 0 && q["method"] == "getSignaturesForAddress" && q["params"][0] != b58(&self.m.me).as_str() && q["params"][0] != b58(&gd::PUMPSWAP).as_str() { return json!({"__error": "Too many requests"}); }
        if self.miss.0 & who != 0 { let l = self.miss.1.clone(); match q["method"].as_str().unwrap_or("") { "getSignaturesForAddress" if q["params"][0] != b58(&gd::PUMPSWAP).as_str() => return Value::Array(self.hist.iter().rev().filter(|t| t["transaction"]["message"]["accountKeys"].as_array().unwrap().contains(&q["params"][0]) && !l.iter().any(|x| t["transaction"]["signatures"][0] == x.as_str())).map(|t| json!({"signature": t["transaction"]["signatures"][0], "slot": t["slot"], "err": t["meta"]["err"]})).collect()), "getTransaction" if l.iter().any(|x| q["params"][0] == x.as_str()) => return Value::Null, _ => {} } }
        let some = json!(bs58::encode([5u8; 64]).into_string()); if q["method"] == "getSignaturesForAddress" && q["params"][0] == b58(&gd::PUMPSWAP).as_str() { return json!([{"signature": some, "slot": self.slot, "err": null}]); }
        if q["method"] == "getTransaction" && q["params"][0] == some { return if self.weak & (if first { 1 } else { 2 }) != 0 { Value::Null } else { json!({"slot": self.slot}) }; }
        if self.weak & (if first { 1 } else { 2 }) != 0 { match q["method"].as_str().unwrap_or("") { "getSignaturesForAddress" => return json!([]), "getTransaction" => return Value::Null, "getSignatureStatuses" => { let s = self.slot; return json!({"context": {"slot": s}, "value": q["params"][0].as_array().unwrap().iter().map(|g| self.hist.iter().find(|t| t["transaction"]["signatures"][0] == *g && t["slot"].as_u64().unwrap() + 150 > s).map_or(Value::Null, |t| json!({"slot": t["slot"], "err": t["meta"]["err"], "confirmationStatus": "confirmed"}))).collect::<Vec<_>>()}); } _ => {} } }
        if self.no_status && q["method"] == "getSignatureStatuses" { return json!({"context": {"slot": self.slot}, "value": q["params"][0].as_array().unwrap().iter().map(|_| Value::Null).collect::<Vec<_>>()}); }
        if let (true, true, Some((s, _)), "getTokenAccountsByOwner") = (self.hide, (first && !self.only2) || (!first && (self.stale2 || self.only2)), self.stale, q["method"].as_str().unwrap_or("")) { return json!({"context": {"slot": s}, "value": []}); }
        if let (Some((s, b)), true) = (self.stale, (first && !self.only2) || (!first && (self.stale2 || self.only2))) { match q["method"].as_str().unwrap_or("") {
            "getLatestBlockhash" => return json!({"context": {"slot": s}, "value": {"blockhash": bs58::encode(b).into_string(), "lastValidBlockHeight": s + 150}}),
            "getSlot" => return json!(s),
            "getSignatureStatuses" => return json!({"context": {"slot": s}, "value": q["params"][0].as_array().unwrap().iter().map(|_| Value::Null).collect::<Vec<_>>()}),
            _ => {} } }
        let ctx = |v: Value, s: u64| json!({"context": {"slot": s}, "value": v});
        *self.asked.entry(q["method"].as_str().unwrap_or("").into()).or_default() += 1;
        match q["method"].as_str().unwrap_or("") {
            "getSignatureStatuses" => ctx(Value::Array(q["params"][0].as_array().unwrap().iter().map(|s| self.hist.iter().find(|t| t["transaction"]["signatures"][0] == *s).map_or(Value::Null, |t| json!({"slot": t["slot"], "err": t["meta"]["err"], "confirmationStatus": "confirmed"}))).collect()), self.slot),
            "getSignaturesForAddress" => Value::Array(self.hist.iter().rev().filter(|t| t["transaction"]["message"]["accountKeys"].as_array().unwrap().contains(&q["params"][0])).map(|t| json!({"signature": t["transaction"]["signatures"][0], "slot": t["slot"], "err": t["meta"]["err"]})).collect()),
            "getTransaction" => self.hist.iter().find(|t| t["transaction"]["signatures"][0] == q["params"][0]).cloned().unwrap_or(Value::Null),
            "getHealth" => json!("ok"),
            "getBlockHeight" => json!(self.slot.saturating_sub(40)),
            "getGenesisHash" => json!("5eykt4UsFv8P8NJdTREpY1vzqKqZKvdpKuc147dw2N9d"),
            "getSlot" => json!(self.slot),
            "getBalance" => ctx(json!(self.m.sim.lam(&self.m.me)), self.slot),
            "getLatestBlockhash" => ctx(json!({"blockhash": bs58::encode(self.bh).into_string(), "lastValidBlockHeight": self.slot + 150}), self.slot),
            "getMultipleAccounts" => ctx(Value::Array(q["params"][0].as_array().unwrap().iter().map(|k| self.account(&arbx::tx::pk(k.as_str().unwrap()))).collect()), self.slot),
            "getTokenAccountsByOwner" => { let me = self.m.me; let v: Vec<Value> = [ata(&me, &self.m.side.lp_mint, &TOKEN_2022), ata(&me, &self.m.coin, &TOKEN_2022)].iter().filter(|k| self.m.sim.get(k).is_some()).map(|k| json!({"pubkey": b58(k), "account": self.account(k)})).collect(); ctx(json!(v), self.slot) }
            "getTokenLargestAccounts" => ctx(Value::Array((0..20u8).map(|i| json!({"address": b58(&[i + 1; 32]), "amount": if i < 3 { NB as u128 * (i as u128 + 1) } else { BAGC as u128 }.to_string(), "decimals": 6})).collect()), self.slot),
            "sendTransaction" => {
                let s = q["params"][0].as_str().unwrap();
                let raw = base64::engine::general_purpose::STANDARD.decode(s).or_else(|_| bs58::decode(s).into_vec()).unwrap();
                if let Some(t) = self.left_at { self.exit_us.push(t.elapsed().as_nanos() as f64 / 1e3); }
                let (t, _) = arbx::tx::parse_wire(&raw).unwrap();
                let bh = bh_of(&raw, &t); let age = self.bhs.get(&bh).map(|s| self.slot.saturating_sub(*s));
                if age.is_none_or(|a| a > 150) { self.dead += 1; return json!(bs58::encode(&raw[1..65]).into_string()); } // the leaders drop it, the sender says "taken"
                if self.hold { self.held.push(raw.clone()); return json!(bs58::encode(&raw[1..65]).into_string()); }
                if self.alt > 0 { let (a, b) = (t.keys.contains(&self.m.side.pool), t.keys.contains(&self.m.norm.pool)); let gone = json!(bs58::encode(&raw[1..65]).into_string());
                    if self.alt <= 2 && a && b { let keep: Vec<_> = t.keys.iter().map(|k| (*k, self.m.sim.get(k))).collect(); let h = self.hist.len(); let r = self.run(&raw); self.hist.truncate(h); println!("block N, dropped, shown: withdrawal and sale in one {:?}", r.err); for (k, a) in keep { if a.as_ref().is_some_and(|a| a.executable) { continue; } self.m.sim.set(&k, a.unwrap_or_default()); } self.alt += 2; return gone; }
                    if self.alt >= 3 && self.alt <= 4 && a && !b { let q = self.alt == 4; self.silent = q; let r = self.run(&raw); self.silent = false; println!("block N for good: the withdrawal alone {:?}{}", r.err, if q { ", the stream does not show it" } else { "" }); self.alt = 5; self.alt_at = Some(Instant::now()); return gone; }
                    if self.alt <= 4 || self.alt_at.is_some_and(|t| t.elapsed() < Duration::from_millis(40)) { return gone; } }
                if self.seq > 0 { let (a, b) = (t.keys.contains(&self.m.side.pool), t.keys.contains(&self.m.norm.pool)); let gone = json!(bs58::encode(&raw[1..65]).into_string());
                    match self.seq { 1 => { if a && !b { let r = self.run(&raw); println!("block N: the withdrawal alone {:?}", r.err); if r.err.is_none() { self.seq = 2; } } return gone; }
                        2 => { if b && !a { let keep: Vec<_> = t.keys.iter().map(|k| (*k, self.m.sim.get(k))).collect(); let h = self.hist.len(); let r = self.run(&raw); self.hist.truncate(h); println!("block N+1, dropped: the sale {:?}", r.err); for (k, a) in keep { if a.as_ref().is_some_and(|a| a.executable) { continue; } self.m.sim.set(&k, a.unwrap_or_default()); } self.seq = 3; self.seq_at = Some(Instant::now()); } return gone; }
                        _ => if self.seq_at.is_some_and(|t| t.elapsed() < Duration::from_millis(60)) { return gone; } } }
                if self.no_sale && t.keys.contains(&self.m.norm.pool) && lp_out(self) { self.lost += 1; return json!(bs58::encode(&raw[1..65]).into_string()); }
                if self.lose { self.lost += 1; return json!(bs58::encode(&raw[1..65]).into_string()); } // gone on the way
                if self.fork.is_some_and(|t| t.elapsed() < Duration::from_millis(600)) || (self.fork.is_none() && self.forked == 0 && self.want_fork) {
                    if self.fork.is_none() { // the block with our exit: on the stream, and then dropped by the chain
                        self.fork = Some(Instant::now());
                        let b: Vec<_> = t.keys.iter().map(|k| (*k, self.m.sim.get(k))).collect();
                        let h = self.hist.len(); let r = self.run(&raw); self.hist.truncate(h);
                        println!("in a block that is dropped: {:?}", r.err);
                        for (k, a) in b { if a.as_ref().is_some_and(|a| a.executable) { continue; } self.m.sim.set(&k, a.unwrap_or_default()); }
                    }
                    self.forked += 1;
                    return json!(bs58::encode(&raw[1..65]).into_string());
                }
                // the chain takes no transaction twice as long as its blockhash lives; LiteSVM forgets a signature after 32 others and would
                let name = bs58::encode(&raw[1..65]).into_string(); if self.hist.iter().any(|t| t["transaction"]["signatures"][0] == name.as_str()) { self.again += 1; return json!(name); }
                let r = self.run(&raw);
                self.got.push((bs58::encode(&raw[1..65]).into_string(), r.err.is_none()));
                json!(bs58::encode(&raw[1..65]).into_string())
            }
            m => { println!("the node was asked for {m}"); Value::Null }
        }
    }
}
fn lp_out(_: &Net) -> bool { true }
type N = Arc<Mutex<Net>>;
/// the recent blockhash of a v0 / legacy message
fn bh_of(raw: &[u8], t: &arbx::tx::Tx) -> [u8; 32] { let _ = t; let mut o = 65; if raw[o] & 0x80 != 0 { o += 1; } o += 3; let n = raw[o] as usize; o += 1 + 32 * n; raw[o..o + 32].try_into().unwrap() }

async fn feed_server(l: tokio::net::TcpListener, tx: tokio::sync::broadcast::Sender<Vec<u8>>) {
    while let Ok((s, _)) = l.accept().await {
        let _ = s.set_nodelay(true);
        let tx = tx.clone();
        tokio::spawn(async move {
            let Ok(mut c) = h2::server::handshake(s).await else { return };
            while let Some(Ok((req, mut resp))) = c.accept().await {
                let mut rx = tx.subscribe();
                tokio::spawn(async move {
                    let _body = req.into_body();
                    let Ok(mut st) = resp.send_response(http::Response::builder().status(200).header("content-type", "application/grpc").body(()).unwrap(), false) else { return };
                    loop { match rx.recv().await { Ok(b) => if st.send_data(bytes::Bytes::from(b), false).is_err() { return }, Err(tokio::sync::broadcast::error::RecvError::Lagged(_)) => {}, Err(_) => return } }
                });
            }
        });
    }
}
async fn rpc_server(l: tokio::net::TcpListener, net: N, first: bool) {
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    while let Ok((mut s, _)) = l.accept().await {
        let _ = s.set_nodelay(true);
        let net = net.clone();
        tokio::spawn(async move {
            let (mut buf, mut x) = (Vec::new(), vec![0u8; 65_536]);
            loop {
                let (h, len) = loop {
                    if let Some(h) = buf.windows(4).position(|w: &[u8]| w == b"\r\n\r\n") {
                        let head = String::from_utf8_lossy(&buf[..h]).to_lowercase();
                        let len: usize = head.lines().find_map(|l| l.strip_prefix("content-length:")).map_or(0, |v| v.trim().parse().unwrap());
                        if buf.len() >= h + 4 + len { break (h, len); }
                    }
                    let Ok(n) = s.read(&mut x).await else { return }; if n == 0 { return; } buf.extend(&x[..n]);
                };
                let body: Vec<u8> = buf[h + 4..h + 4 + len].to_vec();
                buf.drain(..h + 4 + len);
                let who = if first { 1u8 } else { 2 }; let mut code = "200 OK"; let r = match serde_json::from_slice::<Value>(&body) { Ok(q) => { { let mut n = net.lock().unwrap(); *n.calls.entry((who, q["method"].as_str().unwrap_or("").into())).or_default() += 1; if q["method"] != "sendTransaction" && n.over_rate(who) { code = "429 Too Many Requests"; } } let ms = { let n = net.lock().unwrap(); if n.slow.0 & who != 0 && q["method"] != "sendTransaction" { n.slow.1 } else { 0 } }; if ms > 0 { tokio::time::sleep(Duration::from_millis(ms)).await; } if code != "200 OK" { "{}".to_string() } else { while net.lock().unwrap().mute & (if first { 1 } else { 2 }) != 0 && q["method"] != "sendTransaction" { tokio::time::sleep(Duration::from_millis(100)).await; } let v = net.lock().unwrap().answer(&q, first); if v["__error"].is_string() { json!({"jsonrpc": "2.0", "id": q["id"], "error": {"code": -32600, "message": v["__error"]}}).to_string() } else { json!({"jsonrpc": "2.0", "id": q["id"], "result": v}).to_string() } } } Err(_) => "{}".into() };
                if s.write_all(format!("HTTP/1.1 {code}\r\ncontent-type: application/json\r\ncontent-length: {}\r\n\r\n{r}", r.len()).as_bytes()).await.is_err() { return; }
            }
        });
    }
}
struct Child(std::process::Child);
impl Drop for Child { fn drop(&mut self) { let _ = self.0.kill(); let _ = self.0.wait(); } }
/// `out`: its folder; what it says goes to stdoutN.log, or into a pipe that the caller closes
fn begin(dir: &str, n: u32, out: &str, new: bool, piped: bool) -> Child {
    let log = std::fs::File::create(format!("{dir}/stdout{n}.log")).unwrap();
    let mut c = std::process::Command::new(bin());
    c.args(["live", "--config", &format!("{dir}/lpbot.toml"), "--out", &format!("{dir}/{out}"), "--start-live", "--max-sol", "2"]).args(if new { vec!["--new-test"] } else { vec![] }).current_dir(dir).stdin(std::process::Stdio::piped());
    if piped { c.stdout(std::process::Stdio::piped()).stderr(std::process::Stdio::piped()); } else { c.stdout(log.try_clone().unwrap()).stderr(log); }
    // a clock that can be set back while it runs (tests/shim.c)
    if let Ok(s) = std::env::var("LPBOT_SHIM") { c.env("LD_PRELOAD", s).env("LPBOT_SHIFT", format!("{dir}/shift")); }
    let mut c = c.spawn().unwrap();
    let _ = c.stdin.take().unwrap().write_all(b"a passphrase only for this test\n");
    Child(c)
}
fn bin() -> String { std::env::var("LPBOT_BIN").expect("LPBOT_BIN") }
fn start(dir: &str, n: u32, new: bool) -> Child { begin(dir, n, "out", new, false) }
/// another command of the program -> (did it end well, everything it said)
fn tell(dir: &str, args: &[&str]) -> (bool, String) { let o = std::process::Command::new(bin()).args(args).current_dir(dir).output().unwrap(); (o.status.success(), format!("{}{}", String::from_utf8_lossy(&o.stdout), String::from_utf8_lossy(&o.stderr))) }
/// the end of a process within `secs`
fn ended(c: &mut Child, secs: u64) -> Option<std::process::ExitStatus> { let t = Instant::now(); loop { if let Some(c) = c.0.try_wait().unwrap() { return Some(c); } if t.elapsed().as_secs() >= secs { return None; } std::thread::sleep(Duration::from_millis(20)); } }
fn journal(dir: &str) -> Vec<Value> { journal_of(dir, "out") }
fn journal_of(dir: &str, out: &str) -> Vec<Value> { std::fs::read_to_string(format!("{dir}/{out}/journal.jsonl")).unwrap_or_default().lines().filter_map(|l| serde_json::from_str(l).ok()).collect() }
fn wait(what: &str, secs: u64, f: impl Fn() -> bool) { let t = Instant::now(); while !f() { assert!(t.elapsed().as_secs() < secs, "waited {secs} s for: {what}"); std::thread::sleep(Duration::from_millis(5)); } println!("{:6.1} s  {what}", t.elapsed().as_secs_f64()); }


fn lp(net: &N) -> u64 { let n = net.lock().unwrap(); n.m.sim.tokens(&ata(&n.m.me, &n.m.side.lp_mint, &TOKEN_2022)) }
fn coins(net: &N) -> u64 { let n = net.lock().unwrap(); n.m.sim.tokens(&ata(&n.m.me, &n.m.coin, &TOKEN_2022)) }
fn op_out(net: &N) -> u64 { let mut n = net.lock().unwrap(); let (o, side) = (n.m.op, n.m.side.clone()); let l = n.m.sim.tokens(&ata(&o, &side.lp_mint, &TOKEN_2022)); n.left_at = Some(Instant::now()); n.by(2, vec![ix::withdraw(&side, o, l, 0, 0)]); n.slot }
fn slot(net: &N) -> u64 { net.lock().unwrap().slot }
fn status(dir: &str) -> String { std::fs::read_to_string(format!("{dir}/out/status.txt")).unwrap_or_default().lines().filter(|l| l.contains("LIVE") || l.contains("DEPOSIT") || l.contains("THE TEST")).collect::<Vec<_>>().join("\n") }
/// slots until our provider tokens are out (None: not within `secs`)
fn out_after(net: &N, s0: u64, secs: u64) -> Option<u64> { let t = Instant::now(); while lp(net) > 0 { if t.elapsed().as_secs() >= secs { return None; } std::thread::sleep(Duration::from_millis(5)); } Some(slot(net) - s0) }
fn signal(c: &Child, s: &str) { std::process::Command::new("kill").args([s, &c.0.id().to_string()]).status().unwrap(); }
/// everything out, everything sold
fn clean(net: &N) -> bool { lp(net) == 0 && coins(net) == 0 }

fn show(dir: &str, out: &str) { for v in journal_of(dir, out).iter().filter(|v| !["accounts read", "a sender did not take it", "decision", "entry sent"].contains(&v["ev"].as_str().unwrap_or(""))).rev().take(22).collect::<Vec<_>>().into_iter().rev() { println!("  | {}", v.to_string().chars().take(260).collect::<String>()); } }
fn ledger_of(dir: &str, out: &str) -> Value { serde_json::from_str(&std::fs::read_to_string(format!("{dir}/{out}/ledger.json")).unwrap_or_default()).unwrap_or(Value::Null) }
fn book(dir: &str, out: &str, net: &N) { let l = ledger_of(dir, out); let n = net.lock().unwrap(); println!("the ledger: {} deposit(s), {} open, {} unsettled, realized {}; the wallet since the start: {}; stopped for good: {}", l["deposits"], l["open"].as_array().map_or(0, |v| v.len()), l["unsettled"].as_array().map_or(0, |v| v.len()), l["realized"], n.m.sim.lam(&n.m.me) as i64 - 2_150_000_000, l["stopped_for_good"]); }

fn sleep(s: f64) { std::thread::sleep(Duration::from_secs_f64(s)); }
fn wallet(net: &N) -> i64 { let n = net.lock().unwrap(); n.m.sim.lam(&n.m.me) as i64 }
fn pay(net: &N, sol: f64) { let mut n = net.lock().unwrap(); let me = n.m.me; let mut a = n.m.sim.get(&me).unwrap(); a.lamports = (a.lamports as i64 + (sol * 1e9) as i64) as u64; n.m.sim.set(&me, a); }
fn turn(net: &N, bit: u8, off: bool) { let mut n = net.lock().unwrap(); let c = *gd::GLOBAL_CONFIG; let mut x = n.m.sim.get(&c).unwrap(); if off { x.data[56] |= bit; } else { x.data[56] &= !bit; } n.m.sim.set(&c, x); }
fn tty(dir: &str, cmd: &str, lines: &[(&str, &str)], n: &str, secs: u64) -> (bool, String) {
    let log = format!("{dir}/tty{n}.log"); let _ = std::fs::remove_file(&log);
    let mut c = std::process::Command::new("script").args(["-qefc", &format!("{} {cmd}", bin()), &log]).current_dir(dir).stdin(std::process::Stdio::piped()).stdout(std::process::Stdio::null()).spawn().unwrap();
    let mut i = c.stdin.take().unwrap(); let t = Instant::now(); let text = || std::fs::read_to_string(&log).unwrap_or_default();
    for (w, l) in lines { while !text().contains(w) && t.elapsed().as_secs() < 60 && c.try_wait().unwrap().is_none() { sleep(0.05); } sleep(0.3); let _ = i.write_all(format!("{l}\n").as_bytes()); }
    let t = Instant::now(); let ok = loop { if let Some(s) = c.try_wait().unwrap() { break s.success(); } if t.elapsed().as_secs() > secs { let p = c.id(); let kids = std::fs::read_to_string(format!("/proc/{p}/task/{p}/children")).unwrap_or_default(); for k in kids.split_whitespace() { let _ = std::process::Command::new("kill").args(["-9", k]).status(); } let _ = c.kill(); let _ = c.wait(); println!("   (killed after {secs} s)"); break false; } sleep(0.05); };
    (ok, text().lines().filter(|l| !l.starts_with("Script")).collect::<Vec<_>>().join("\n"))
}
const PASSW: &str = "a passphrase only for this test";
/// withdrawn, not sold, killed, the ledger empty
fn only_coins(dir: &str, net: &N, a: &mut Child) -> u64 { net.lock().unwrap().no_sale = true; op_out(net); wait("the withdrawal", 40, || lp(net) == 0); sleep(0.1); a.0.kill().unwrap(); a.0.wait().unwrap(); net.lock().unwrap().no_sale = false; std::fs::write(format!("{dir}/out/ledger.json"), "").unwrap(); coins(net) }
fn chk(dir: &str, out: &str) -> String { let (ok, t) = tell(dir, &["check", "--config", &format!("{dir}/lpbot.toml"), "--secs", "2", "--out", &format!("{dir}/{out}")]); format!("(good end: {ok}) {}", t.lines().filter(|l| l.contains("FAIL") || l.contains("READY") || l.contains("KNOWN") || l.contains("START") || l.contains("RUNNING") || l.contains("coins")).collect::<Vec<_>>().join("\n   ")) }


// ------------------------------------------------------------------------------------------------ fourth look (reviewer): nodes that lag, are empty or fail
fn all_check(dir: &str) -> String { let (ok, t) = tell(dir, &["check", "--config", &format!("{dir}/lpbot.toml"), "--secs", "2", "--out", &format!("{dir}/out")]); format!("(good end: {ok}) {}", t.lines().filter(|l| l.contains("FAIL") || l.contains("READY") || l.contains("KNOWN") || l.contains("START") || l.contains("RUNNING") || l.contains("coins") || l.contains("STOPPED")).collect::<Vec<_>>().join("\n     ")) }
/// the signatures of our withdrawals (transactions of ours that touch the side pool and that went through, but for the entry)
fn outs(net: &N) -> Vec<String> { let n = net.lock().unwrap(); let (me, p) = (b58(&n.m.me), b58(&n.m.side.pool)); let v: Vec<String> = n.hist.iter().filter(|t| { let k = t["transaction"]["message"]["accountKeys"].as_array().unwrap(); k[0] == me.as_str() && k.iter().any(|x| *x == p.as_str()) && t["meta"]["err"].is_null() }).map(|t| t["transaction"]["signatures"][0].as_str().unwrap().to_string()).collect(); v[1..].to_vec() }
fn list(net: &N) -> Value { let n = net.lock().unwrap(); let me = n.m.me; json!([ata(&me, &n.m.side.lp_mint, &TOKEN_2022), ata(&me, &n.m.coin, &TOKEN_2022)].iter().filter(|k| n.m.sim.get(k).is_some()).map(|k| json!({"pubkey": b58(k), "account": n.account(k)})).collect::<Vec<_>>()) }
const SAY: &[(&str, &str)] = &[("to sell them", "SELL"), ("assphrase", PASSW)];
fn cmds(dir: &str) -> (String, String) { (format!("sell-coins --config {dir}/lpbot.toml --out {dir}/out"), format!("send-back --config {dir}/lpbot.toml --out {dir}/out --to {}", b58(&pkof(&key(77))))) }

// ------------------------------------------------------------------------------------------------ fifth look (reviewer): what build 5 opened
fn count(net: &N) -> std::collections::BTreeMap<(u8, String), u32> { net.lock().unwrap().calls.clone() }
fn load(what: &str, a: &std::collections::BTreeMap<(u8, String), u32>, b: &std::collections::BTreeMap<(u8, String), u32>, secs: f64) {
    for w in [1u8, 2] { let mut v: Vec<(u32, String)> = b.iter().filter(|x| x.0.0 == w).map(|x| (x.1 - a.get(x.0).unwrap_or(&0), x.0.1.clone())).filter(|x| x.0 > 0).collect(); v.sort(); v.reverse(); let n: u32 = v.iter().filter(|x| x.1 != "sendTransaction").map(|x| x.0).sum(); println!("  {what}: node {w}: {:.2} questions a second ({})", n as f64 / secs, v.iter().map(|x| format!("{} {}", x.1, x.0)).collect::<Vec<_>>().join(", ")); }
}
fn alarm5(dir: &str) -> Child { let sh = std::env::var("ALARM").expect("ALARM"); std::fs::write(format!("{dir}/alarm.conf"), format!("folder = {dir}/out\ncommand = printf '%s\\n' \"$1\" >> {dir}/rang\nevery = 60\nlook =\n")).unwrap(); Child(std::process::Command::new(&sh).arg(format!("{dir}/alarm.conf")).stdout(std::fs::File::create(format!("{dir}/alarm.log")).unwrap()).spawn().unwrap()) }
fn rang5(dir: &str) -> String { std::fs::read_to_string(format!("{dir}/rang")).unwrap_or_default() }
fn open5(dir: &str) -> usize { ledger_of(dir, "out")["open"].as_array().map_or(99, |v| v.len()) }
/// FAULT=what:nodes:number, set in the network
fn fault(net: &N, on: bool) -> String {
    let f = std::env::var("FAULT").unwrap_or("none:0:0".into()); let v: Vec<&str> = f.split(':').collect(); let (w, k): (u8, u64) = if on { (v[1].parse().unwrap(), v[2].parse().unwrap()) } else { (0, 0) };
    let mut n = net.lock().unwrap(); match v[0] { "none" => {} "lag" => n.lag = (w, k), "mute" => n.mute = w, "slow" => n.slow = (w, k), "rate" => n.rate = (w, k as u32), "nolist" => n.no_list = w, "dead" => { n.dead1 = w & 1 != 0; n.dead2 = w & 2 != 0; } "empty" => n.empty = w, x => panic!("{x}") }
    f.replace(':', "_")
}
/// Y1. ONE WHOLE LIFE beside a node with a fault (FAULT) and the alarm: OPEN seconds with the deposit in, he leaves; when is it out, sold, out of the book, and how long
/// until the program has ended after the stop file? How many questions does each node get? Was anything stopped for good, did the alarm ring?
#[test] #[ignore] fn y1_a_life_beside_a_node_with_a_fault() { let secs: f64 = std::env::var("OPEN").map_or(30.0, |s| s.parse().unwrap()); let name = format!("y1_{}{}", std::env::var("FAULT").unwrap_or("none".into()).replace(':', "_"), std::env::var("TAG").unwrap_or_default()); life(&name, false, |dir, net, mut a| {
    let _al = alarm5(dir); let w0 = wallet(net); println!("the fault: {}", fault(net, true)); let (c0, t0) = (count(net), Instant::now()); sleep(secs); let open = open5(dir); load("open", &c0, &count(net), t0.elapsed().as_secs_f64()); println!("after {secs} s: {} in the ledger; {}", open, status(dir));
    let c1 = count(net); let t = Instant::now(); let s = op_out(net); let o = out_after(net, s, 60); while coins(net) > 0 && t.elapsed().as_secs() < 90 { sleep(0.01); } let sold = t.elapsed().as_secs_f64(); let c2 = count(net);
    let us = net.lock().unwrap().exit_us.clone(); println!("he left: first copy after {:.0} us, out after {o:?} slots, sold after {sold:.2} s, copies sent {}", us.first().unwrap_or(&-1.0), us.len());
    while open5(dir) > 0 && t.elapsed().as_secs() < 180 { sleep(0.05); } let gone = t.elapsed().as_secs_f64(); println!("OUT OF THE BOOK after {gone:.1} s ({} open)", open5(dir)); load("from his leaving until out of the book", &c1, &count(net), gone); let _ = c2;
    let t = Instant::now(); std::fs::write(format!("{dir}/STOP"), "").unwrap(); let e = ended(&mut a, 240).map(|s| s.success()); println!("THE END after the stop file: {e:?} after {:.1} s", t.elapsed().as_secs_f64());
    let over = net.lock().unwrap().too_many; println!("over the limit (429): {over:?}; the wallet {:+.5}; the alarm rang: {:?}", (wallet(net) - w0) as f64 / 1e9, rang5(dir)); show(dir, "out"); book(dir, "out", net); println!("status:\n{}", std::fs::read_to_string(format!("{dir}/out/status.txt")).unwrap()); println!("check beside the fault {}", all_check(dir));
    if std::env::var("BACK").is_ok() { let (_, back) = cmds(dir); let (ok, x) = tty(dir, &back, &[("again", "no")], "back", 60); println!("send-back beside the fault ({ok}) {x}"); }
}); }
/// accounts of ours with other amounts than they have
fn made_up(net: &N, lp: Option<u64>, coins: Option<u64>, from: &[(String, Value)]) -> Vec<(String, Value)> { let _ = net; from.iter().enumerate().map(|(i, (k, a))| { let n = if i == 0 { lp } else { coins }; if a.is_null() { return (k.clone(), a.clone()); } let mut a = a.clone(); if let Some(n) = n { let mut d = base64::engine::general_purpose::STANDARD.decode(a["data"][0].as_str().unwrap()).unwrap(); d[64..72].copy_from_slice(&n.to_le_bytes()); a["data"][0] = json!(base64::engine::general_purpose::STANDARD.encode(d)); } (k.clone(), a) }).collect() }
fn ours5(net: &N) -> Vec<(String, Value)> { let n = net.lock().unwrap(); n.snaps.back().unwrap().acc[1..].to_vec() }
/// Y2. ONE NODE LIES WITH "MORE". WHAT=after: he left, all is out and sold, and one node (NODE) goes on showing our provider tokens for SECS seconds, at fresh slots.
/// WHAT=double: the deposit is open and one node shows twice the provider tokens; he leaves in the middle. WHAT=coins: after the sale one node goes on showing the coins
#[test] #[ignore] fn y2_one_node_shows_more() { let (what, node, secs) = (std::env::var("WHAT").unwrap_or("after".into()), std::env::var("NODE").map_or(1u8, |s| s.parse().unwrap()), std::env::var("SECS").map_or(60.0, |s| s.parse::<f64>().unwrap())); life(&format!("y2_{what}_{node}"), false, |dir, net, mut a| {
    let _al = alarm5(dir); let w0 = wallet(net); let real = ours5(net); let l = lp(net); let g = |n: &N| { let n = n.lock().unwrap(); (n.got.len(), n.got.iter().filter(|x| !x.1).count()) };
    let watch = |t: &str, secs: f64, a: &mut Child| { let i = Instant::now(); while i.elapsed().as_secs_f64() < secs && a.0.try_wait().unwrap().is_none() { sleep(10.0); println!("  {t} {:4.0} s: provider tokens {}, coins {}, {} in the ledger, transactions landed/refused {:?}, the wallet {:+.5}, stopped for good: {}", i.elapsed().as_secs_f64(), lp(net), coins(net), open5(dir), g(net), (wallet(net) - w0) as f64 / 1e9, ledger_of(dir, "out")["stopped_for_good"]); } };
    match what.as_str() {
        "double" => { net.lock().unwrap().ghost = (node, made_up(net, Some(2 * l), None, &real)); watch("one node shows twice as much,", secs, &mut a); let s = op_out(net); println!("he leaves: out after {:?} slots", out_after(net, s, 60)); watch("he left,", 30.0, &mut a); }
        "after" => { net.lock().unwrap().ghost = (node, made_up(net, None, None, &real)); let s = op_out(net); println!("he leaves: out after {:?} slots", out_after(net, s, 60)); watch("one node goes on showing the deposit,", secs, &mut a); }
        "late" => { let s = op_out(net); println!("he leaves: out after {:?} slots", out_after(net, s, 60)); let t = Instant::now(); while open5(dir) > 0 && t.elapsed().as_secs() < 60 { sleep(0.1); } println!("out of the book after {:.1} s", t.elapsed().as_secs_f64()); net.lock().unwrap().ghost = (node, made_up(net, None, None, &real)); watch("it is over, and one node shows it again,", secs, &mut a); }
        "coins" => { net.lock().unwrap().no_sale = true; let s = op_out(net); println!("he leaves: out after {:?} slots", out_after(net, s, 60)); sleep(1.0); let held = ours5(net); { let mut n = net.lock().unwrap(); n.no_sale = false; n.ghost = (node, held); } watch("sold, and one node goes on showing the coins,", secs, &mut a); }
        // the list alone is of yesterday (at a fresh slot); by address the same node tells the truth: the accounts are closed
        "list" | "listlate" => { let l = list(net); if what == "list" { net.lock().unwrap().old = Some((node, 0, l.clone())); } let s = op_out(net); println!("he leaves: out after {:?} slots", out_after(net, s, 60)); if what != "list" { let t = Instant::now(); while open5(dir) > 0 && t.elapsed().as_secs() < 60 { sleep(0.1); } println!("out of the book after {:.1} s", t.elapsed().as_secs_f64()); net.lock().unwrap().old = Some((node, 0, l)); } watch("the list of one node goes on showing the deposit,", secs, &mut a); }
        x => panic!("{x}") }
    net.lock().unwrap().old = None; net.lock().unwrap().ghost = (0, vec![]); println!("the node is well again"); watch("well,", 30.0, &mut a);
    let t = Instant::now(); std::fs::write(format!("{dir}/STOP"), "").unwrap(); println!("THE END after the stop file: {:?} after {:.1} s", ended(&mut a, 240).map(|s| s.success()), t.elapsed().as_secs_f64()); println!("the wallet {:+.5}; the alarm: {:?}", (wallet(net) - w0) as f64 / 1e9, rang5(dir)); show(dir, "out"); book(dir, "out", net); println!("check {}", all_check(dir));
}); }
/// Y3. ONE NODE SHOWS A WRONG BALANCE (SOL more, NODE) for SECS seconds after the deposit is over, and then the right one again: a false "SOL is missing"?
#[test] #[ignore] fn y3_one_node_shows_a_wrong_balance() { let (sol, node, secs) = (std::env::var("SOL").map_or(0.1, |s| s.parse::<f64>().unwrap()), std::env::var("NODE").map_or(1u8, |s| s.parse().unwrap()), std::env::var("SECS").map_or(40.0, |s| s.parse::<f64>().unwrap())); life(&format!("y3_{node}"), false, |dir, net, mut a| {
    let s = op_out(net); println!("he leaves: out after {:?} slots", out_after(net, s, 60)); let t = Instant::now(); while open5(dir) > 0 && t.elapsed().as_secs() < 60 { sleep(0.1); } sleep(25.0);
    net.lock().unwrap().rich = (node, (sol * 1e9) as i64); sleep(secs); println!("beside a node that shows {sol} SOL too much:"); book(dir, "out", net); net.lock().unwrap().rich = (0, 0); sleep(40.0); println!("the node is well again:"); book(dir, "out", net);
    std::fs::write(format!("{dir}/STOP"), "").unwrap(); println!("THE END: {:?}", ended(&mut a, 240).map(|s| s.success())); show(dir, "out"); println!("check {}", all_check(dir));
}); }
/// Y4. SALES ARE LOST for SECS seconds beside a node with a fault: he left, our coins wait; then sales go through
#[test] #[ignore] fn y4_selling_beside_a_node_with_a_fault() { let secs: f64 = std::env::var("SECS").map_or(20.0, |s| s.parse().unwrap()); let name = format!("y4_{}", std::env::var("FAULT").unwrap_or("none".into()).replace(':', "_")); life(&name, false, |dir, net, mut a| {
    let _al = alarm5(dir); let w0 = wallet(net); println!("the fault: {}", fault(net, true)); net.lock().unwrap().no_sale = true; let t = Instant::now(); let s = op_out(net); println!("he left: out after {:?} slots", out_after(net, s, 60)); let c = coins(net); sleep(secs); println!("after {secs} s: {} coins there, {} in the ledger, sales lost {}", coins(net), open5(dir), net.lock().unwrap().lost);
    net.lock().unwrap().no_sale = false; let t1 = Instant::now(); while coins(net) > 0 && t1.elapsed().as_secs() < 90 { sleep(0.01); } println!("sales possible again: {} of {c} coins there after {:.2} s", coins(net), t1.elapsed().as_secs_f64()); while open5(dir) > 0 && t.elapsed().as_secs() < 200 { sleep(0.05); } println!("OUT OF THE BOOK {:.1} s after sales were possible", t1.elapsed().as_secs_f64());
    let t = Instant::now(); std::fs::write(format!("{dir}/STOP"), "").unwrap(); println!("THE END after the stop file: {:?} after {:.1} s; the wallet {:+.5}; the alarm: {:?}", ended(&mut a, 240).map(|s| s.success()), t.elapsed().as_secs_f64(), (wallet(net) - w0) as f64 / 1e9, rang5(dir)); show(dir, "out"); book(dir, "out", net);
}); }
/// Y5. KILLED WITH THE DEPOSIT IN, he leaves, and the program is started again beside a node with a fault: how long until it is out, sold and out of the book?
#[test] #[ignore] fn y5_a_start_beside_a_node_with_a_fault() { let name = format!("y5_{}{}", std::env::var("FAULT").unwrap_or("none".into()).replace(':', "_"), std::env::var("TAG").unwrap_or_default()); life(&name, false, |dir, net, mut a| {
    let w0 = wallet(net); a.0.kill().unwrap(); a.0.wait().unwrap(); println!("killed; the fault: {}", fault(net, true)); sleep(1.0); let s = op_out(net); sleep(3.0); let t = Instant::now(); let s1 = slot(net); let mut b = start(dir, 2, false);
    println!("started again; out {:?} slots after the start ({:?} after he left)", out_after(net, s1, 90), slot(net) - s); while coins(net) > 0 && t.elapsed().as_secs() < 120 { sleep(0.01); } println!("out and sold {:.1} s after the start", t.elapsed().as_secs_f64()); while open5(dir) > 0 && t.elapsed().as_secs() < 180 { sleep(0.05); } println!("OUT OF THE BOOK {:.1} s after the start", t.elapsed().as_secs_f64());
    sleep(5.0); println!("status:\n{}", std::fs::read_to_string(format!("{dir}/out/status.txt")).unwrap_or_default()); let t = Instant::now(); std::fs::write(format!("{dir}/STOP"), "").unwrap(); println!("THE END: {:?} after {:.1} s; the wallet {:+.5}", ended(&mut b, 240).map(|s| s.success()), t.elapsed().as_secs_f64(), (wallet(net) - w0) as f64 / 1e9); show(dir, "out"); book(dir, "out", net);
}); }
/// Y6. THE STREAM IS SILENT and one node has a fault; he leaves unseen. How long until out, sold, and out of the book? And how many copies?
#[test] #[ignore] fn y6_a_silent_stream_and_a_node_with_a_fault() { let name = format!("y6_{}{}", std::env::var("FAULT").unwrap_or("none".into()).replace(':', "_"), std::env::var("TAG").unwrap_or_default()); life(&name, false, |dir, net, mut a| {
    let _al = alarm5(dir); let w0 = wallet(net); println!("the fault: {}", fault(net, true)); sleep(2.0); net.lock().unwrap().silent = true; let t = Instant::now(); let s = op_out(net); println!("he left, the stream is silent; out after {:?} slots", out_after(net, s, 90)); while coins(net) > 0 && t.elapsed().as_secs() < 120 { sleep(0.01); } println!("sold after {:.1} s", t.elapsed().as_secs_f64()); while open5(dir) > 0 && t.elapsed().as_secs() < 180 { sleep(0.05); } println!("OUT OF THE BOOK after {:.1} s", t.elapsed().as_secs_f64());
    sleep(3.0); let n = net.lock().unwrap().got.len(); println!("transactions of ours that got into a block: {n}; the wallet {:+.5}; the alarm: {:?}; {}", (wallet(net) - w0) as f64 / 1e9, rang5(dir), status(dir)); net.lock().unwrap().silent = false; sleep(5.0); let t = Instant::now(); std::fs::write(format!("{dir}/STOP"), "").unwrap(); println!("THE END: {:?} after {:.1} s", ended(&mut a, 240).map(|s| s.success()), t.elapsed().as_secs_f64()); show(dir, "out"); book(dir, "out", net);
}); }
/// Y7. THE STREAM LIVES BUT LOSES OUR EXITS (after he left), beside a node with a fault; NOTX=1: and no node gives a transaction. Is it seen in time, is anything stopped for good?
#[test] #[ignore] fn y7_the_stream_loses_our_exit() { let name = format!("y7_{}{}", std::env::var("FAULT").unwrap_or("none".into()).replace(':', "_"), std::env::var("TAG").unwrap_or_default()); life(&name, false, |dir, net, mut a| {
    let _al = alarm5(dir); let w0 = wallet(net); println!("the fault: {}", fault(net, true)); { let mut n = net.lock().unwrap(); n.miss_exit = true; n.no_tx = std::env::var("NOTX").is_ok(); } sleep(2.0); let t = Instant::now(); let s = op_out(net); println!("he left; out after {:?} slots", out_after(net, s, 90)); while coins(net) > 0 && t.elapsed().as_secs() < 120 { sleep(0.01); } println!("sold after {:.1} s", t.elapsed().as_secs_f64()); while open5(dir) > 0 && t.elapsed().as_secs() < 180 { sleep(0.05); } println!("OUT OF THE BOOK after {:.1} s", t.elapsed().as_secs_f64());
    sleep(3.0); let n = net.lock().unwrap().got.len(); println!("transactions of ours that got into a block: {n}; the wallet {:+.5}; the alarm: {:?}", (wallet(net) - w0) as f64 / 1e9, rang5(dir)); { let mut n = net.lock().unwrap(); n.miss_exit = false; n.no_tx = false; } sleep(5.0); let t = Instant::now(); std::fs::write(format!("{dir}/STOP"), "").unwrap(); println!("THE END: {:?} after {:.1} s", ended(&mut a, 240).map(|s| s.success()), t.elapsed().as_secs_f64()); show(dir, "out"); book(dir, "out", net);
}); }

fn life(name: &str, piped: bool, what: impl FnOnce(&str, &N, Child)) {
    let dir = format!("{}/{name}", std::env::var("LPBOT_DIR").expect("LPBOT_DIR"));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let rt = tokio::runtime::Builder::new_multi_thread().worker_threads(4).enable_all().build().unwrap();
    let (tx, _keep) = tokio::sync::broadcast::channel(100_000);
    let mut m = Market::new(1_031, 8_421, 2_150_000_000);
    let (coin, bagk) = (m.coin, pkof(&key(5)));
    m.sim.fund(&bagk, SOL); m.sim.token(&ata(&bagk, &coin, &TOKEN_2022), &coin, &bagk, BAGC, None); m.sim.token(&ata(&bagk, &wsol(), &arbx::pda::TOKEN_PROGRAM), &wsol(), &bagk, SOL, None);
    let (me, slot) = (m.me, m.slot);
    let net: N = Arc::new(Mutex::new(Net { miss_exit: false, lag: (0, 0), snaps: Default::default(), ghost: (0, vec![]), rich: (0, 0), rate: (0, 0), tokens: [(0, 0); 2], too_many: [0; 2], slow: (0, 0), no_list: 0, calls: Default::default(), t0: None, empty: 0, no_hist: 0, miss: (0, vec![]), old: None, alt: 0, alt_at: None, weak: 0, mute: 0, hold: false, held: vec![], no_status: false, dead2: false, seq: 0, seq_at: None, only2: false, dead1: false, no_tx: false, no_sale: false, miss_entry: std::env::var("MISS").is_ok(), seen_in: false, refuse: false, gone_fee: 0, reads: 0, stuck_bh: None, m, slot, idx: 0, n: 0, feed: tx.clone(), left_at: None, exit_us: vec![], got: vec![], bh: [9; 32], silent: false, hist: vec![], asked: Default::default(), bhs: Default::default(), stale: None, dead: 0, fork: None, forked: 0, want_fork: false, stale2: false, hide: false, lose: false, lost: 0, again: 0, bht: Default::default() }));
    let (lf, lr, lr2) = rt.block_on(async { (tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap(), tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap(), tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap()) });
    let (pf, pr, pr2) = (lf.local_addr().unwrap().port(), lr.local_addr().unwrap().port(), lr2.local_addr().unwrap().port());
    rt.spawn(feed_server(lf, tx)); rt.spawn(rpc_server(lr, net.clone(), true)); rt.spawn(rpc_server(lr2, net.clone(), false));
    let mut sec = key(1).to_bytes().to_vec(); sec.extend(me);
    std::fs::write(format!("{dir}/wallet.enc"), arbx::wallet::encrypt(&bs58::encode(sec).into_string(), b"a passphrase only for this test", 14).unwrap()).unwrap();
    std::fs::write(format!("{dir}/lpbot.toml"), format!(r#"
[[feed]]
name = "mock-a"
kind = "yellowstone-tx"
url = "http://127.0.0.1:{pf}"
[[feed]]
name = "mock-b"
kind = "yellowstone-tx"
url = "http://127.0.0.1:{pf}"

[live]
wallet = "{}"
wallet_keystore = "{dir}/wallet.enc"
rpc_url = "http://127.0.0.1:{pr}"
rpc_backup_url = "http://127.0.0.1:{pr2}"
deposit_sol = 0.5
max_total_sol = 2.0
max_open = 4
max_deposits = 20
loss_cap_sol = 0.6
max_exit_slots = 40
max_drop_pct = {}
allow_old_coins = true
stop_file = "{dir}/STOP"
[[live.send]]
name = "node-a"
kind = "rpc"
url = "http://127.0.0.1:{pr2}"
[[live.send]]
name = "node-b"
kind = "rpc"
url = "http://127.0.0.1:{pr}"
"#, b58(&me), "5.0")).unwrap();
    let a = begin(&dir, 1, "out", true, piped);
    wait("the program runs", 30, || std::path::Path::new(&format!("{dir}/out/status.txt")).exists());
    std::thread::sleep(Duration::from_millis(1500));
    {
        let mut n = net.lock().unwrap();
        let (norm, side, coin, op, sb, sq, nb, sup, index) = (n.m.norm.pool, n.m.side.pool, n.m.coin, n.m.op, n.m.sb, n.m.sq, n.m.nb, n.m.sup, n.m.index);
        n.slot -= 100_000;
        n.created(norm, gd::pool_authority(&coin), coin, wsol(), nb, 85 * SOL, 0, 4_000_000_000_000);
        n.slot += 100_000; n.idx = 0;
        n.norm(SOL);
        n.created(side, op, wsol(), coin, sb, sq, index, sup);
    }
    // the clock: 25 ms a slot until our deposit is in, real slots of 216 ms after that; strangers trade in both pools
    let fast = Arc::new(std::sync::atomic::AtomicBool::new(true));
    let end = Arc::new(std::sync::atomic::AtomicBool::new(false));
    let th = { let (net, fast, end) = (net.clone(), fast.clone(), end.clone()); std::thread::spawn(move || { let mut i = 0u64; while !end.load(std::sync::atomic::Ordering::Relaxed) {
        std::thread::sleep(Duration::from_millis(if fast.load(std::sync::atomic::Ordering::Relaxed) { 25 } else { 216 }));
        let mut n = net.lock().unwrap();
        n.slot += 1; n.idx = 0; i += 1; let s = n.slot; n.m.sim.slot(s, 1_797_000_000 + (i / 5) as i64); let mut b = [7u8; 32]; b[..8].copy_from_slice(&i.to_le_bytes()); n.bh = b; n.bhs.insert(b, s); n.snap();
        if n.left_at.is_none() && i % 12 == 0 { let b = n.high(); n.swap(12 * SOL, b); }
        if i % 3 == 0 { n.norm(SOL / 50); }
    } }) };
    if std::env::var("MISS").is_ok() { net.lock().unwrap().no_tx = true; wait("our deposit is in, unseen", 90, || lp(&net) > 0); } else { wait("our deposit is in", 90, || journal(&dir).iter().any(|v| v["ev"] == "ours landed" && v["phase"] == "open")); }
    fast.store(false, std::sync::atomic::Ordering::Relaxed);
    std::thread::sleep(Duration::from_secs(4));
    assert!(lp(&net) > 0);
    let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| what(&dir, &net, a)));
    end.store(true, std::sync::atomic::Ordering::Relaxed); let _ = th.join();
    for (n, f) in ["stdout1.log", "stdout2.log", "stdout3.log"].iter().enumerate() { if let Ok(t) = std::fs::read_to_string(format!("{dir}/{f}")) { if !t.trim().is_empty() { println!("---- start {}\n{}", n + 1, t.lines().filter(|l| !l.starts_with("  ") || l.contains("DEPOSIT")).take(30).collect::<Vec<_>>().join("\n")); } } }
    if let Err(e) = r { std::panic::resume_unwind(e); }
}
