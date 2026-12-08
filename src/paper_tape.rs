//! dip70 PAPER: the market the paper replays, offline (`paper_check`, `paper_fit`, `paper_replay`): per mint every pump bonding-curve
//! TradeEvent with its post-trade reserves, sorted by block position, duplicates dropped. Two sources:
//!  * the recorder's tapes (`/data/tapes/collect/run_*/txs/*.jsonl.gz`, read-only, a `gzip -dc | grep -F` pipe per chunk as the other
//!    replays): `extract`, the study's x2_tape.py scan in Rust (the TradeEvent decode, the per-mint slot ranges, failed txs out);
//!  * a cache file "PTAPE1" (`read` / `write`): what `extract` produced, or the study's tape caches exported by its own exporter.
//! The engine never reads tapes: its market is the executed feed (ps70_paper.rs).

use crate::paper::MintTape;
use std::collections::{HashMap, HashSet};
use std::io::{BufRead, Read, Write};

pub const MAGIC: &[u8; 8] = b"PTAPE1\0\0";
/// the pump program's TradeEvent log prefix in the tape's base64 event strings
pub const TRADE_PREFIX: &str = "vdt/007mYe";

#[derive(Default, Debug)]
pub struct Tape {
    /// mints and traders (base58)
    pub keys: Vec<String>, pub ix: HashMap<String, u32>,
    pub by: HashMap<String, MintTape>,
}
impl Tape {
    pub fn key(&mut self, k: &str) -> u32 {
        if let Some(i) = self.ix.get(k) { return *i; }
        let i = self.keys.len() as u32;
        self.keys.push(k.to_string()); self.ix.insert(k.to_string(), i);
        i
    }
    pub fn rows(&self) -> usize { self.by.values().map(|m| m.len()).sum() }
    /// mark our wallets' trades (taken out of the paper's market)
    pub fn set_ours(&mut self, ours: &HashSet<String>) {
        let ids: HashSet<u32> = ours.iter().filter_map(|u| self.ix.get(u).copied()).collect();
        for m in self.by.values_mut() { for k in 0..m.len() { m.ours[k] = ids.contains(&m.user[k]); } }
    }
    /// the traders of the trades whose tx signature's first 8 bytes are in `sigs` -> (trader, count)
    pub fn users_of_sigs(&self, sigs: &HashSet<u64>) -> HashMap<String, usize> {
        let mut c: HashMap<String, usize> = HashMap::new();
        for m in self.by.values() { for k in 0..m.len() { if m.sig8[k] != 0 && sigs.contains(&m.sig8[k]) { *c.entry(self.keys[m.user[k] as usize].clone()).or_default() += 1; } } }
        c
    }
    pub fn read(path: &str) -> Result<Tape, String> {
        let mut f = std::io::BufReader::with_capacity(1 << 22, std::fs::File::open(path).map_err(|e| format!("{path}: {e}"))?);
        let mut h = [0u8; 24];
        f.read_exact(&mut h).map_err(|e| format!("{path}: {e}"))?;
        if &h[..8] != MAGIC { return Err(format!("{path}: not a PTAPE1 file")); }
        let nk = u64::from_le_bytes(h[8..16].try_into().unwrap()) as usize;
        let nr = u64::from_le_bytes(h[16..24].try_into().unwrap()) as usize;
        let mut t = Tape::default();
        for _ in 0..nk {
            let mut l = [0u8; 2];
            f.read_exact(&mut l).map_err(|e| e.to_string())?;
            let mut b = vec![0u8; u16::from_le_bytes(l) as usize];
            f.read_exact(&mut b).map_err(|e| e.to_string())?;
            t.key(&String::from_utf8(b).map_err(|e| e.to_string())?);
        }
        let mut r = [0u8; 64];
        for _ in 0..nr {
            f.read_exact(&mut r).map_err(|e| format!("{path}: {e}"))?;
            let q = |o: usize| u64::from_le_bytes(r[o..o + 8].try_into().unwrap());
            let d = |o: usize| u32::from_le_bytes(r[o..o + 4].try_into().unwrap());
            let (s, i, j, buy) = (q(0), d(8) as i64, u16::from_le_bytes(r[12..14].try_into().unwrap()) as i64, r[14] == 1);
            let (sol, tok, vs, vt, mint, user, sig8) = (q(16), q(24), q(32), q(40), d(48), d(52), q(56));
            let mk = t.keys[mint as usize].clone();
            t.by.entry(mk).or_default().push(s, i, j, buy, sol, tok, vs, vt, false, user, 0, sig8);
        }
        for m in t.by.values_mut() { m.finish(); }
        Ok(t)
    }
    pub fn write(&self, path: &str) -> Result<(), String> {
        let mut f = std::io::BufWriter::with_capacity(1 << 22, std::fs::File::create(path).map_err(|e| format!("{path}: {e}"))?);
        let io = |e: std::io::Error| e.to_string();
        f.write_all(MAGIC).map_err(io)?;
        f.write_all(&(self.keys.len() as u64).to_le_bytes()).map_err(io)?;
        f.write_all(&(self.rows() as u64).to_le_bytes()).map_err(io)?;
        for k in &self.keys { f.write_all(&(k.len() as u16).to_le_bytes()).map_err(io)?; f.write_all(k.as_bytes()).map_err(io)?; }
        let mut mints: Vec<&String> = self.by.keys().collect();
        mints.sort();
        for m in mints {
            let mi = self.ix[m];
            let d = &self.by[m];
            for k in 0..d.len() {
                let mut r = [0u8; 64];
                r[0..8].copy_from_slice(&d.s[k].to_le_bytes()); r[8..12].copy_from_slice(&(d.i[k] as u32).to_le_bytes()); r[12..14].copy_from_slice(&(d.j[k] as u16).to_le_bytes());
                r[14] = d.buy[k] as u8; r[16..24].copy_from_slice(&d.sol[k].to_le_bytes()); r[24..32].copy_from_slice(&d.tok[k].to_le_bytes());
                r[32..40].copy_from_slice(&d.vs[k].to_le_bytes()); r[40..48].copy_from_slice(&d.vt[k].to_le_bytes()); r[48..52].copy_from_slice(&mi.to_le_bytes());
                r[52..56].copy_from_slice(&d.user[k].to_le_bytes()); r[56..64].copy_from_slice(&d.sig8[k].to_le_bytes());
                f.write_all(&r).map_err(io)?;
            }
        }
        f.flush().map_err(io)
    }
}

/// a tx signature (base58) -> its first 8 bytes as a little-endian u64 (0: not decodable)
pub fn sig8_of(sig: &str) -> u64 {
    match bs58::decode(sig).into_vec() { Ok(b) if b.len() >= 8 => u64::from_le_bytes(b[..8].try_into().unwrap()), _ => 0 }
}

/// one decoded pump TradeEvent
#[derive(Clone, Debug, PartialEq)]
pub struct TradeEv { pub mint: String, pub sol: u64, pub tok: u64, pub buy: bool, pub user: String, pub vs: u64, pub vt: u64 }
/// the TradeEvent in a tape event string (base64 of the program log data), None: another event or too short
pub fn decode_trade(ev: &str) -> Option<TradeEv> {
    use base64::Engine;
    if !ev.starts_with(TRADE_PREFIX) { return None; }
    let rw = base64::engine::general_purpose::STANDARD.decode(ev).ok()?;
    if rw.len() < 129 { return None; }
    let q = |o: usize| u64::from_le_bytes(rw[o..o + 8].try_into().unwrap());
    Some(TradeEv { mint: bs58::encode(&rw[8..40]).into_string(), sol: q(40), tok: q(48), buy: rw[56] != 0, user: bs58::encode(&rw[57..89]).into_string(), vs: q(97), vt: q(105) })
}

/// the recorder's runs: (name, first slot, the next run's first slot)
pub fn tape_days(root: &str) -> Vec<(String, u64, u64)> {
    let mut v: Vec<(String, u64)> = Vec::new();
    if let Ok(rd) = std::fs::read_dir(root) {
        for e in rd.flatten() {
            let p = e.path();
            let name = e.file_name().to_string_lossy().to_string();
            if !p.is_dir() || !name.starts_with("run_2026") { continue; }
            let Ok(b) = std::fs::read(p.join("run.json")) else { continue };
            let Ok(j) = serde_json::from_slice::<serde_json::Value>(&b) else { continue };
            if let Some(s) = j["start_slot"].as_u64() { v.push((name, s)); }
        }
    }
    v.sort();
    (0..v.len()).map(|k| (v[k].0.clone(), v[k].1, v.get(k + 1).map_or(u64::MAX, |x| x.1))).collect()
}

/// THE EXTRACTION: every successful pump curve trade of `win`'s mints inside each mint's slot range, from the tape days overlapping them.
/// `log`: progress lines
pub fn extract(root: &str, win: &HashMap<String, (u64, u64)>, scratch: &str, log: &mut dyn FnMut(String)) -> Result<Tape, String> {
    let mut t = Tape::default();
    if win.is_empty() { return Ok(t); }
    let (lo_all, hi_all) = (win.values().map(|x| x.0).min().unwrap(), win.values().map(|x| x.1).max().unwrap());
    let pf = format!("{scratch}/paper_tape_mints_{}.txt", std::process::id());
    std::fs::write(&pf, win.keys().cloned().collect::<Vec<_>>().join("\n") + "\n").map_err(|e| e.to_string())?;
    let mut n_lines = 0u64;
    for (day, s0, s1) in tape_days(root) {
        if hi_all < s0 || lo_all >= s1 { continue; }
        let dir = format!("{root}/{day}/txs");
        let mut ch: Vec<String> = std::fs::read_dir(&dir).map(|r| r.flatten().map(|e| e.path().to_string_lossy().to_string()).filter(|p| p.ends_with(".jsonl.gz")).collect()).unwrap_or_default();
        ch.sort();
        for f in ch {
            // a chunk starting beyond every window is skipped (its first line's slot)
            if let Some(s) = first_slot(&f) { if s > hi_all + 5000 { continue; } }
            let mut p = std::process::Command::new("sh").arg("-c").arg(format!("gzip -dc -- '{f}' | grep -F -f '{pf}'"))
                .stdout(std::process::Stdio::piped()).stderr(std::process::Stdio::null()).spawn().map_err(|e| e.to_string())?;
            let rd = std::io::BufReader::with_capacity(1 << 20, p.stdout.take().unwrap());
            for line in rd.lines() {
                let Ok(line) = line else { break };
                let Ok(d) = serde_json::from_str::<serde_json::Value>(&line) else { continue };
                let (Some(s), Some(i)) = (d["s"].as_u64(), d["i"].as_u64()) else { continue };
                if s < lo_all || s > hi_all { continue; }
                n_lines += 1;
                if !d["err"].is_null() { continue; }
                let sig = d["sig"].as_str().unwrap_or("");
                let s8 = sig8_of(sig);
                let mut j = 0i64;
                for x in d["ev"].as_array().map(|a| a.as_slice()).unwrap_or(&[]) {
                    let Some(x) = x.as_str() else { continue };
                    if !x.starts_with(TRADE_PREFIX) { continue; }
                    let Some(e) = decode_trade(x) else { continue };
                    let ok = win.get(&e.mint).is_some_and(|w| w.0 <= s && s <= w.1);
                    if ok {
                        let ui = t.key(&e.user);
                        t.key(&e.mint);
                        t.by.entry(e.mint.clone()).or_default().push(s, i as i64, j, e.buy, e.sol, e.tok, e.vs, e.vt, false, ui, 0, s8);
                    }
                    j += 1;
                }
            }
            let _ = p.wait();
            log(format!("{day} {} lines {n_lines} rows {}", f.rsplit('/').next().unwrap_or(""), t.rows()));
        }
    }
    let _ = std::fs::remove_file(&pf);
    for m in t.by.values_mut() { m.finish(); }
    Ok(t)
}
fn first_slot(f: &str) -> Option<u64> {
    let mut p = std::process::Command::new("sh").arg("-c").arg(format!("gzip -dc -- '{f}' | head -c 64")).stdout(std::process::Stdio::piped()).stderr(std::process::Stdio::null()).spawn().ok()?;
    let mut b = String::new();
    p.stdout.take()?.read_to_string(&mut b).ok()?;
    let _ = p.wait();
    let r = b.strip_prefix("{\"s\":")?;
    r[..r.find(',')?].parse().ok()
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn decodes_a_trade_event() {
        // the first TradeEvent of run_20261207_2310's first chunk (a Mayhem launch's dev buy): mint 7R3mterQ.., 59.4 M tokens for 0.06 SOL
        let ev = "vdt/007mYe5fTzKQpnY0TYvJPRqGmduiUL99LYHOSN2FOk3QPPSGb3o5iAMAAAAADDdbg+wBAAABJ2MR1HrHs62Raol22Sy+2eAXaBMRp+xpCs2Mtn3B6jPKPBdrAAAAAHrlq/8GAAAA9Nh8xPbNAwB6OYgDAAAAAPRAanhlzwIAM5h6nrsTZ5mrWZJbE+XcizCB3wBdtCfBR4+kb/jDR6BfAAAAAAAAABOXCAAAAAAAJ2MR1HrHs62Raol22Sy+2eAXaBMRp+xpCs2Mtn3B6jMeAAAAAAAAAHK2AgAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAwAAAGJ1eQEAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAHo5iAMAAAAAeuWr/wYAAAB6OYgDAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA=";
        let e = decode_trade(ev).unwrap();
        assert_eq!(e.mint, "7R3mterQ1gdcRZtkNDNaMqop59M3g2khDcZLD4yopump");
        assert!(e.buy);
        assert_eq!(e.user, "3ekX3FqtR6yhohn3MGhnMQFX4R9mpeVAjNonbnzhgUNn");
        assert!(e.vs > 0 && e.vt > 0 && e.tok > 0 && e.sol > 0);
        assert!(decode_trade("G3KpTd7rY3YN").is_none());
    }
    #[test]
    fn cache_round_trip() {
        let mut t = Tape::default();
        let (m, u) = (t.key("MINT"), t.key("USER"));
        let _ = m;
        t.by.entry("MINT".into()).or_default().push(5, 3, 0, true, 10, 20, 30, 40, false, u, 0, 77);
        t.by.entry("MINT".into()).or_default().push(5, 1, 1, false, 11, 21, 31, 41, false, u, 0, 78);
        for x in t.by.values_mut() { x.finish(); }
        let p = std::env::temp_dir().join(format!("ptape_{}.bin", std::process::id()));
        t.write(&p.display().to_string()).unwrap();
        let r = Tape::read(&p.display().to_string()).unwrap();
        let _ = std::fs::remove_file(&p);
        let d = &r.by["MINT"];
        assert_eq!((d.i.clone(), d.sig8.clone(), d.buy.clone()), (vec![1, 3], vec![78, 77], vec![false, true]));
    }
}
