//! dip70 PAPER: the frozen, versioned LANDING MODEL (DESIGN.md section 4; the study's `out/landing_model_v2.json` = LM-v2, sha256
//! e3b351de..fb661b6684). Loaded and checked here; a file that does not pass the checks is refused (the engine keeps the old one).
//!
//! Contents (all MEASURED on the fit runs, then frozen): `cells` = per cell 50 landing patterns ([offset, signed before C, send age at
//! C ms, limit / price before C, limit / price after C] per landed try, in landing order); `scheme` = the cell keys (arm x features);
//! `offset_mode` (tx / reb / ratio / bg); `sell` = 50 sell landings per exit set ([slots after the buy, idx]); `land_rate` = landed share
//! of sent tries per group; `sell_cost` = sell fee + tip per group; the rule flags `sell_by_buy_idx`, `sell_by_slot_pos`, `dead_lanes`,
//! `tpsl`.

use crate::paper::{cell_keys, Feat, PatEnt};
use sha2::Digest;
use std::collections::HashMap;

pub const FEATURES: [&str; 5] = ["lead", "cib", "flb", "rb", "nbb"];
pub const OFFSET_MODES: [&str; 4] = ["tx", "reb", "ratio", "bg"];

#[derive(Clone, Debug)]
pub struct Model {
    pub version: String,
    /// sha256 of the file's bytes (hex) and its first 12 characters (the prototype's `sha`)
    pub sha256: String, pub sha12: String,
    pub scheme: Vec<String>, pub offset_mode: String, pub bg: bool,
    pub cells: HashMap<String, Vec<Vec<PatEnt>>>,
    pub sell: HashMap<String, Vec<(i64, i64)>>,
    pub land_rate: HashMap<String, f64>, pub sell_cost: HashMap<String, i64>,
    pub sell_by_buy_idx: bool, pub sell_by_slot_pos: bool, pub dead_lanes: bool,
    pub tpsl: Option<(f64, f64)>,
    pub fit_runs: Vec<String>, pub kinds: Vec<String>, pub n_windows: u64, pub n_with_c: u64, pub bytes: usize,
}

fn num_i(v: &serde_json::Value) -> Option<i64> { v.as_i64().or_else(|| v.as_f64().filter(|x| x.fract() == 0.0 && x.is_finite()).map(|x| x as i64)) }

impl Model {
    /// parse + check a model file's bytes. Err = refused (why)
    pub fn from_bytes(raw: &[u8]) -> Result<Model, String> {
        let sha: String = sha2::Sha256::digest(raw).iter().map(|b| format!("{b:02x}")).collect();
        let v: serde_json::Value = json_parse(raw).map_err(|e| format!("bad JSON: {e}"))?;
        let o = v.as_object().ok_or("not an object")?;
        let version = o.get("version").and_then(|x| x.as_str()).filter(|s| !s.is_empty()).ok_or("no version")?.to_string();
        let scheme: Vec<String> = match o.get("scheme") {
            Some(serde_json::Value::Array(a)) => a.iter().map(|x| x.as_str().map(String::from).ok_or("scheme: not strings")).collect::<Result<_, _>>()?,
            None | Some(serde_json::Value::Null) => vec!["lead".into(), "cib".into(), "flb".into()],
            _ => return Err("scheme: not a list".into()),
        };
        if let Some(b) = scheme.iter().find(|s| !FEATURES.contains(&s.as_str())) { return Err(format!("scheme: unknown feature {b}")); }
        let offset_mode = o.get("offset_mode").and_then(|x| x.as_str()).unwrap_or("tx").to_string();
        if !OFFSET_MODES.contains(&offset_mode.as_str()) { return Err(format!("offset_mode {offset_mode}")); }
        let mut cells = HashMap::new();
        for (k, l) in o.get("cells").and_then(|x| x.as_object()).ok_or("no cells")? {
            if k.split('|').count() != scheme.len() + 1 { return Err(format!("cell {k}: not {} parts", scheme.len() + 1)); }
            let mut pats = Vec::new();
            for p in l.as_array().ok_or_else(|| format!("cell {k}: not a list"))? {
                let mut pat = Vec::new();
                for e in p.as_array().ok_or_else(|| format!("cell {k}: a pattern is not a list"))? {
                    let a = e.as_array().filter(|a| a.len() >= 3).ok_or_else(|| format!("cell {k}: an entry is not [off, pre, age, ..]"))?;
                    let off = num_i(&a[0]).ok_or_else(|| format!("cell {k}: offset"))?;
                    let pre = a[1].as_bool().ok_or_else(|| format!("cell {k}: pre"))?;
                    let age = a[2].as_f64().filter(|x| x.is_finite()).ok_or_else(|| format!("cell {k}: age"))?;
                    pat.push(PatEnt { off, pre, age });
                }
                pats.push(pat);
            }
            cells.insert(k.clone(), pats);
        }
        let star = vec!["*"; scheme.len() + 1].join("|");
        if !cells.get(&star).is_some_and(|c| !c.is_empty()) { return Err(format!("no pooled cell {star}")); }
        let mut sell = HashMap::new();
        for (k, l) in o.get("sell").and_then(|x| x.as_object()).ok_or("no sell")? {
            let mut s = Vec::new();
            for e in l.as_array().ok_or_else(|| format!("sell {k}: not a list"))? {
                let a = e.as_array().filter(|a| a.len() == 2).ok_or_else(|| format!("sell {k}: an entry is not [ds, x]"))?;
                let (ds, x) = (num_i(&a[0]).ok_or("sell ds")?, num_i(&a[1]).ok_or("sell x")?);
                if ds < 0 { return Err(format!("sell {k}: negative slots")); }
                s.push((ds, x));
            }
            sell.insert(k.clone(), s);
        }
        if !sell.get("*").is_some_and(|s| !s.is_empty()) { return Err("no pooled sell set *".into()); }
        let mut land_rate = HashMap::new();
        for (k, x) in o.get("land_rate").and_then(|x| x.as_object()).ok_or("no land_rate")? {
            let r = x.as_f64().filter(|r| *r > 0.0 && *r <= 1.0).ok_or_else(|| format!("land_rate {k}"))?;
            land_rate.insert(k.clone(), r);
        }
        let mut sell_cost = HashMap::new();
        for (k, x) in o.get("sell_cost").and_then(|x| x.as_object()).ok_or("no sell_cost")? {
            let c = num_i(x).filter(|c| *c >= 0 && *c < 100_000_000).ok_or_else(|| format!("sell_cost {k}"))?;
            sell_cost.insert(k.clone(), c);
        }
        if !sell_cost.contains_key("*") { return Err("no sell_cost *".into()); }
        let tpsl = match o.get("tpsl") {
            None | Some(serde_json::Value::Null) => None,
            Some(t) => {
                let tp = t.get("tp").and_then(|x| x.as_f64()).filter(|x| *x > 0.0 && *x < 10.0).ok_or("tpsl.tp")?;
                let sl = t.get("sl").and_then(|x| x.as_f64()).filter(|x| *x > 0.0 && *x < 1.0).ok_or("tpsl.sl")?;
                Some((tp, sl))
            }
        };
        let strs = |k: &str| o.get(k).and_then(|x| x.as_array()).map(|a| a.iter().filter_map(|x| x.as_str().map(String::from)).collect()).unwrap_or_default();
        Ok(Model {
            version, sha12: sha[..12].to_string(), sha256: sha, scheme, bg: offset_mode == "bg", offset_mode, cells, sell, land_rate, sell_cost,
            sell_by_buy_idx: o.get("sell_by_buy_idx").and_then(|x| x.as_bool()).unwrap_or(false),
            sell_by_slot_pos: o.get("sell_by_slot_pos").and_then(|x| x.as_bool()).unwrap_or(false),
            dead_lanes: o.get("dead_lanes").and_then(|x| x.as_bool()).unwrap_or(false),
            tpsl, fit_runs: strs("fit_runs"), kinds: strs("kinds"),
            n_windows: o.get("n_windows").and_then(|x| x.as_u64()).unwrap_or(0), n_with_c: o.get("n_with_C").and_then(|x| x.as_u64()).unwrap_or(0), bytes: raw.len(),
        })
    }
    pub fn load(path: &str) -> Result<Model, String> {
        let raw = std::fs::read(path).map_err(|e| format!("{path}: {e}"))?;
        Model::from_bytes(&raw).map_err(|e| format!("{path}: {e}"))
    }
    /// the cell for a crossing's features: the most specific key with a pattern, else the pooled cell
    pub fn lib(&self, f: &Feat) -> (Option<String>, &[Vec<PatEnt>]) {
        for k in cell_keys(&self.scheme, f) {
            if let Some(c) = self.cells.get(&k) { if !c.is_empty() { return (Some(k), c.as_slice()); } }
        }
        (None, &[])
    }
    pub fn sell_set(&self, k: &str) -> Option<&[(i64, i64)]> { self.sell.get(k).filter(|s| !s.is_empty()).map(|s| s.as_slice()) }
    pub fn land_rate_of(&self, group: &str) -> f64 { self.land_rate.get(group).or_else(|| self.land_rate.get("*")).copied().unwrap_or(0.98) }
    pub fn sell_cost_of(&self, group: &str) -> i64 { self.sell_cost.get(group).or_else(|| self.sell_cost.get("*")).copied().unwrap_or(1_265_000) }
    /// the arm group has its own landing library in this version (else its paper is "borrowed:<pooled>")
    pub fn own_landing(&self, group: &str) -> bool { self.cells.keys().any(|k| k.split('|').next() == Some(group)) }
    pub fn own_sells(&self, group: &str) -> bool { self.sell.contains_key(group) }
    /// the start record's summary
    pub fn json(&self) -> serde_json::Value {
        serde_json::json!({"version": self.version, "sha256": self.sha256, "scheme": self.scheme, "offset_mode": self.offset_mode, "fit_runs": self.fit_runs,
            "kinds": self.kinds, "cells": self.cells.len(), "sell_sets": self.sell.len(), "land_rate": self.land_rate, "sell_cost": self.sell_cost,
            "sell_by_buy_idx": self.sell_by_buy_idx, "sell_by_slot_pos": self.sell_by_slot_pos, "dead_lanes": self.dead_lanes,
            "tpsl": self.tpsl.map(|(tp, sl)| serde_json::json!({"tp": tp, "sl": sl})), "n_windows": self.n_windows, "n_with_C": self.n_with_c, "bytes": self.bytes})
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn exact_floats() {
        // a 17-digit float serde_json's fast path may round one ulp off: this reader is str::parse's
        for t in ["0.9658414473404482", "9.180317123857897e-05", "-1122713.415217484", "1e-300", "123456789012345678"] {
            let v = json_parse(format!("[{t}]").as_bytes()).unwrap();
            let x = v[0].as_f64().unwrap();
            assert_eq!(x, t.parse::<f64>().unwrap(), "{t}");
        }
        let v = json_parse(br#"{"a": [1, -2, 3.5, true, null, "x\u00e9\n"], "b": {}}"#).unwrap();
        assert_eq!(v["a"][1].as_i64(), Some(-2));
        assert_eq!(v["a"][5].as_str(), Some("x\u{e9}\n"));
        assert!(json_parse(b"[1,]").is_err());
    }
    #[test]
    fn refuses_bad_files() {
        assert!(Model::from_bytes(b"[]").is_err());
        assert!(Model::from_bytes(b"{\"version\": \"x\"}").is_err());
        let ok = br#"{"version": "t", "scheme": ["rb", "flb"], "offset_mode": "ratio", "cells": {"*|*|*": [[[3, true, 10.0, 1.0, 1.0]]]},
            "sell": {"*": [[1, 20]]}, "land_rate": {"*": 0.97}, "sell_cost": {"*": 1265000}, "tpsl": {"tp": 0.2, "sl": 0.2}}"#;
        let m = Model::from_bytes(ok).unwrap();
        assert_eq!(m.version, "t");
        assert_eq!(m.tpsl, Some((0.2, 0.2)));
        let bad_cell = String::from_utf8_lossy(ok).replace("\"*|*|*\"", "\"*|*\"");
        assert!(Model::from_bytes(bad_cell.as_bytes()).is_err(), "a cell key with the wrong number of parts");
        let bad_mode = String::from_utf8_lossy(ok).replace("ratio", "weird");
        assert!(Model::from_bytes(bad_mode.as_bytes()).is_err());
        let bad_rate = String::from_utf8_lossy(ok).replace("0.97", "1.7");
        assert!(Model::from_bytes(bad_rate.as_bytes()).is_err());
    }
}

// ------------------------------------------------------------------------------------------------ a JSON reader with exact floats
/// JSON -> serde_json::Value with CORRECTLY ROUNDED floats (`str::parse::<f64>`). serde_json without its "float_roundtrip" feature
/// (this crate's build: the feature is crate-wide and would touch the engine's parsing) can be one ulp off on 17-digit floats; the
/// paper's files (the model, the prototype's fixtures) and the offline journal reads go through this reader so that a float written by
/// Python's repr / ryu reads back bit for bit
pub fn json_parse(b: &[u8]) -> Result<serde_json::Value, String> {
    let mut p = Jp { b, i: 0 };
    p.ws();
    let v = p.val(0)?;
    p.ws();
    if p.i != b.len() { return Err(format!("trailing bytes at {}", p.i)); }
    Ok(v)
}
struct Jp<'a> { b: &'a [u8], i: usize }
impl Jp<'_> {
    fn ws(&mut self) { while self.i < self.b.len() && matches!(self.b[self.i], b' ' | b'\n' | b'\r' | b'\t') { self.i += 1; } }
    fn err<T>(&self, w: &str) -> Result<T, String> { Err(format!("{w} at byte {}", self.i)) }
    fn val(&mut self, depth: u32) -> Result<serde_json::Value, String> {
        if depth > 128 { return self.err("too deep"); }
        let Some(&c) = self.b.get(self.i) else { return self.err("end") };
        match c {
            b'{' => {
                self.i += 1;
                let mut m = serde_json::Map::new();
                self.ws();
                if self.b.get(self.i) == Some(&b'}') { self.i += 1; return Ok(serde_json::Value::Object(m)); }
                loop {
                    self.ws();
                    let k = self.string()?;
                    self.ws();
                    if self.b.get(self.i) != Some(&b':') { return self.err("':'"); }
                    self.i += 1;
                    self.ws();
                    let v = self.val(depth + 1)?;
                    m.insert(k, v);
                    self.ws();
                    match self.b.get(self.i) { Some(b',') => { self.i += 1; } Some(b'}') => { self.i += 1; return Ok(serde_json::Value::Object(m)); } _ => return self.err("',' or '}'") }
                }
            }
            b'[' => {
                self.i += 1;
                let mut a = Vec::new();
                self.ws();
                if self.b.get(self.i) == Some(&b']') { self.i += 1; return Ok(serde_json::Value::Array(a)); }
                loop {
                    self.ws();
                    a.push(self.val(depth + 1)?);
                    self.ws();
                    match self.b.get(self.i) { Some(b',') => { self.i += 1; } Some(b']') => { self.i += 1; return Ok(serde_json::Value::Array(a)); } _ => return self.err("',' or ']'") }
                }
            }
            b'"' => Ok(serde_json::Value::String(self.string()?)),
            b't' if self.b[self.i..].starts_with(b"true") => { self.i += 4; Ok(serde_json::Value::Bool(true)) }
            b'f' if self.b[self.i..].starts_with(b"false") => { self.i += 5; Ok(serde_json::Value::Bool(false)) }
            b'n' if self.b[self.i..].starts_with(b"null") => { self.i += 4; Ok(serde_json::Value::Null) }
            b'N' if self.b[self.i..].starts_with(b"NaN") => { self.i += 3; Ok(serde_json::Value::Null) }
            b'I' if self.b[self.i..].starts_with(b"Infinity") => { self.i += 8; Ok(serde_json::Value::Null) }
            b'-' if self.b[self.i..].starts_with(b"-Infinity") => { self.i += 9; Ok(serde_json::Value::Null) }
            b'-' | b'0'..=b'9' => {
                let s0 = self.i;
                let mut float = false;
                while self.i < self.b.len() && matches!(self.b[self.i], b'-' | b'+' | b'0'..=b'9' | b'.' | b'e' | b'E') {
                    if matches!(self.b[self.i], b'.' | b'e' | b'E') { float = true; }
                    self.i += 1;
                }
                let t = std::str::from_utf8(&self.b[s0..self.i]).map_err(|e| e.to_string())?;
                if !float {
                    if let Ok(x) = t.parse::<i64>() { return Ok(serde_json::Value::Number(x.into())); }
                    if let Ok(x) = t.parse::<u64>() { return Ok(serde_json::Value::Number(x.into())); }
                }
                let x: f64 = t.parse().map_err(|_| format!("bad number {t}"))?;
                Ok(serde_json::Number::from_f64(x).map(serde_json::Value::Number).unwrap_or(serde_json::Value::Null))
            }
            _ => self.err("a value"),
        }
    }
    fn string(&mut self) -> Result<String, String> {
        if self.b.get(self.i) != Some(&b'"') { return self.err("'\"'"); }
        self.i += 1;
        let mut out: Vec<u8> = Vec::new();
        while let Some(&c) = self.b.get(self.i) {
            self.i += 1;
            match c {
                b'"' => return String::from_utf8(out).map_err(|e| e.to_string()),
                b'\\' => {
                    let Some(&e) = self.b.get(self.i) else { return self.err("escape") };
                    self.i += 1;
                    match e {
                        b'"' => out.push(b'"'), b'\\' => out.push(b'\\'), b'/' => out.push(b'/'), b'b' => out.push(8), b'f' => out.push(12), b'n' => out.push(b'\n'),
                        b'r' => out.push(b'\r'), b't' => out.push(b'\t'),
                        b'u' => {
                            let h = |s: &[u8]| std::str::from_utf8(s).ok().and_then(|x| u32::from_str_radix(x, 16).ok());
                            let Some(mut cp) = self.b.get(self.i..self.i + 4).and_then(h) else { return self.err("\\u") };
                            self.i += 4;
                            if (0xD800..0xDC00).contains(&cp) && self.b.get(self.i..self.i + 2) == Some(b"\\u") {
                                if let Some(lo) = self.b.get(self.i + 2..self.i + 6).and_then(h) { cp = 0x10000 + ((cp - 0xD800) << 10) + (lo - 0xDC00); self.i += 6; }
                            }
                            let ch = char::from_u32(cp).unwrap_or('\u{FFFD}');
                            let mut buf = [0u8; 4];
                            out.extend_from_slice(ch.encode_utf8(&mut buf).as_bytes());
                        }
                        _ => return self.err("escape"),
                    }
                }
                _ => out.push(c),
            }
        }
        self.err("unterminated string")
    }
}
