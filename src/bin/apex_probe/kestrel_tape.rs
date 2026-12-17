//! KESTREL tape replay: the study's data path (sniper-flashwatch-1216 pipe.py run_base / run_one + feats_honest.py) re-run on
//! the ex.py rows of /data/tapes/collect, through the SAME state code the live probe runs (kestrel.rs). Two uses:
//!   * WARM START (--kestrel-build-state OUT): the state after the last processed launch, one snapshot file the probe loads
//!   * PARITY (--kestrel-parity OUT): every stream launch's 122 features (+ the model score) for a comparison with the study's
//!     feats_honest.parquet / test_scores_B.parquet (kestrel_parity.py)
//! Group rules reproduced from pipe.py: the base group (6 base runs, region insiders, first-appearance k), then every run
//! (its new launches only, rows from its chunks + the next run's first 3, tail_wait = the last 50 slots of its rows, mayhem
//! skipped). Rows: ok rows, de-duplicated on (mint, slot, idx) keeping the first seen (file order).
use crate::kestrel::*;
use rustc_hash::{FxHashMap, FxHashSet};
use std::io::{BufRead, Write};

pub const BASE_RUNS: [&str; 6] = ["backfill_20261109", "backfill_20261109b", "run_20261108_1220", "run_20261109_1215", "run_20261110_0249", "run_20261111_0245"];
pub const BASE_END_BT: i64 = 1794388701;
pub const FIRST_RUN: &str = "run_20261111_0245";

pub struct TapeCfg { pub tapes: String, pub ex: String, pub bfb: String, pub until_run: Option<String>, pub model: Option<String> }

/// one launches.jsonl record (the fields the features read)
#[derive(Clone, Debug)]
pub struct La { pub mint: String, pub name: String, pub symbol: String, pub uri: String, pub user: String, pub creator: String, pub slot: u64, pub idx: u32, pub bt: i64, pub ixn: Vec<String> }

pub fn read_launches(path: &str) -> Vec<La> {
    let Ok(f) = std::fs::File::open(path) else { return Vec::new() };
    let mut out = Vec::new();
    for l in std::io::BufReader::new(f).split(b'\n') {
        let Ok(l) = l else { break };
        let Ok(d) = serde_json::from_slice::<serde_json::Value>(&l) else { continue };
        if !d.get("err").is_none_or(|e| e.is_null()) { continue; }
        let s = |k: &str| d.get(k).and_then(|v| v.as_str()).unwrap_or("").to_string();
        let (Some(slot), Some(idx), Some(bt)) = (d["slot"].as_u64(), d["idx"].as_u64(), d["bt"].as_i64()) else { continue };
        let creator = s("creator");
        let user = d.get("user").and_then(|v| v.as_str()).filter(|x| !x.is_empty()).map(|x| x.to_string()).unwrap_or_else(|| creator.clone());
        let ixn = d["ixn"].as_array().map(|a| a.iter().filter_map(|x| x.as_str().map(|y| y.to_string())).collect()).unwrap_or_default();
        out.push(La { mint: s("mint"), name: s("name"), symbol: s("symbol"), uri: s("uri"), user, creator, slot, idx: idx as u32, bt, ixn });
    }
    out
}

/// one ex.py row as load_group reads it (fee / ns / tip / cup / cul as float32 values; NaN = null)
#[derive(Clone, Debug)]
pub struct ExRow { pub s: u64, pub i: u32, pub uid: i64, pub buy: i8, pub tok: f64, pub cp: f64, pub fee: f64, pub ns: f64, pub tip: f64, pub err: i8, pub cup: f64, pub cul: f64 }

fn num(t: &str) -> f64 { let t = t.trim(); if t == "null" || t.is_empty() { f64::NAN } else { t.parse::<f64>().unwrap_or(f64::NAN) } }
fn f32n(t: &str) -> f64 { (num(t) as f32) as f64 }

/// the rows of one ex file in file order: (mint, row)
pub fn read_ex(path: &str) -> Vec<(String, ExRow)> {
    let data = if path.ends_with(".gz") {
        match std::process::Command::new("gzip").arg("-dc").arg(path).stderr(std::process::Stdio::null()).output() { Ok(o) => o.stdout, Err(_) => return Vec::new() }
    } else { std::fs::read(path).unwrap_or_default() };
    let mut v = Vec::new();
    let first = data.split(|b| *b == b'\n').next().unwrap_or(&[]);
    let ncol = first.iter().filter(|b| **b == b',').count() + 1;
    for line in data.split(|b| *b == b'\n') {
        if line.is_empty() { continue; }
        let s = String::from_utf8_lossy(line);
        let s = s.replace(['[', ']'], "");
        let f: Vec<&str> = s.split(',').collect();
        if f.len() < 13 { continue; }
        let st = |k: usize| f[k].trim().trim_matches('"');
        let g = |k: usize| if k < ncol && k < f.len() { f[k] } else { "null" };
        let row = ExRow {
            s: st(1).parse().unwrap_or(0), i: st(2).parse().unwrap_or(0), uid: h64s(st(3)), buy: st(4).parse::<i64>().unwrap_or(0) as i8,
            tok: num(f[6]), cp: num(f[7]), fee: f32n(f[8]), ns: f32n(f[9]), tip: f32n(f[11]), err: st(12).parse::<i64>().unwrap_or(1) as i8,
            cup: f32n(g(15)), cul: f32n(g(16)),
        };
        v.push((st(0).to_string(), row));
    }
    v
}

fn ls_sorted(dir: &str, pre: &str) -> Vec<String> {
    let mut v: Vec<String> = std::fs::read_dir(dir).map(|it| it.filter_map(|e| e.ok()).map(|e| e.file_name().to_string_lossy().to_string()).filter(|n| n.starts_with(pre)).collect()).unwrap_or_default();
    v.sort();
    v
}
fn is_dir(p: &str) -> bool { std::path::Path::new(p).is_dir() }

/// load_group: ok rows of the given files, de-duplicated on (mint, slot, idx) keeping the first seen, per mint in (slot, idx) order.
/// keep(None) = every mint (base: ids by first appearance incl. err rows); keep(Some(set)) = those mints only.
pub struct Group { pub order: Vec<String>, pub rows: FxHashMap<String, Vec<ExRow>>, pub all: Vec<(u64, i64, bool)>, pub smax: u64 }
pub fn load_group(files: &[String], keep: Option<&FxHashSet<String>>) -> Group {
    let mut g = Group { order: Vec::new(), rows: FxHashMap::default(), all: Vec::new(), smax: 0 };
    let mut seen_m: FxHashSet<String> = FxHashSet::default();
    let mut dedup: FxHashSet<(String, u64, u32)> = FxHashSet::default();
    for f in files {
        for (m, r) in read_ex(f) {
            if let Some(k) = keep { if !k.contains(&m) { continue; } }
            if keep.is_none() && !seen_m.contains(&m) { seen_m.insert(m.clone()); g.order.push(m.clone()); }
            if r.err != 0 { continue; }
            if !dedup.insert((m.clone(), r.s, r.i)) { continue; }
            if r.s > g.smax { g.smax = r.s; }
            g.all.push((r.s, r.uid, r.buy == 1));
            g.rows.entry(m).or_default().push(r);
        }
    }
    for v in g.rows.values_mut() { v.sort_by_key(|r| (r.s, r.i)); }
    g
}

fn to_rows(v: &[ExRow]) -> Vec<Row> { v.iter().map(|r| Row { s: r.s, i: r.i, uid: r.uid, buy: r.buy == 1, tok: r.tok, cp: r.cp }).collect() }

/// one stream launch ready for the state
pub struct Ln { pub la: La, pub rows: Vec<ExRow>, pub ks: u64, pub region: bool }

pub fn own_of(la: &La, ixn: &[String], create: &ExRow) -> Own {
    Own { name: la.name.clone(), sym: la.symbol.clone(), uri: la.uri.clone(), bt: la.bt, fee: create.fee, tip: create.tip, ns: create.ns,
        cul: (!create.cul.is_nan()).then_some(create.cul), cup: (!create.cup.is_nan()).then_some(create.cup), ixn: ixn.to_vec(), cp0: create.cp }
}

/// what a replay step hands to the sink: the launch, its features, its own-tx inputs
pub type Sink<'a> = dyn FnMut(&Ln, &[f64; NF], u64) + 'a;

/// the replay. `sink` gets every stream launch's features in processing order. Returns the state and a summary.
pub fn replay(cfg: &TapeCfg, sink: &mut Sink) -> Result<(KState, serde_json::Value), String> {
    let t0 = std::time::Instant::now();
    let mut st = KState::new();
    let ex = cfg.ex.trim_end_matches('/');
    let tapes = cfg.tapes.trim_end_matches('/');
    // feats_honest LA: first record per mint over BASE_RUNS + RUNS (user, ixn)
    let mut runs: Vec<String> = ls_sorted(ex, "run_2026").into_iter().filter(|r| r.as_str() >= FIRST_RUN && is_dir(&format!("{ex}/{r}"))).collect();
    if let Some(u) = &cfg.until_run { runs.retain(|r| r <= u); }
    let allr: Vec<String> = ls_sorted(tapes, "run_2026").into_iter().filter(|r| is_dir(&format!("{tapes}/{r}"))).collect();
    let mut first_rec: FxHashMap<String, (String, Vec<String>)> = FxHashMap::default();
    let mut run_la: FxHashMap<String, Vec<La>> = FxHashMap::default();
    for r in BASE_RUNS.iter().map(|s| s.to_string()).chain(runs.iter().cloned()) {
        if !run_la.contains_key(&r) { run_la.insert(r.clone(), read_launches(&format!("{tapes}/{r}/launches.jsonl"))); }
        for la in &run_la[&r] { first_rec.entry(la.mint.clone()).or_insert_with(|| (la.user.clone(), la.ixn.clone())); }
    }
    let mut seen: FxHashSet<String> = FxHashSet::default();
    let mut n_feat = 0u64;
    let mut kf = 0u64;
    let mut counts: Vec<serde_json::Value> = Vec::new();
    let mut feed = |st: &mut KState, lns: Vec<Ln>, g_all: Vec<(u64, i64, bool)>, sink: &mut Sink, n_feat: &mut u64, kf: &mut u64| {
        for (s, u, b) in g_all { st.wt_row(s, u, b); }
        for ln in lns {
            let cs = ln.la.slot;
            st.advance(cs);
            let (user, ixn) = first_rec.get(&ln.la.mint).cloned().unwrap_or((ln.la.user.clone(), ln.la.ixn.clone()));
            let own = own_of(&ln.la, &ixn, &ln.rows[0]);
            let creator = h64s(&ln.la.creator);
            let uh = h64s(&user);
            let sym_l = py_lower(&ln.la.symbol);
            let x = st.features(creator, uh, &sym_l, &ln.la.uri, cs, &own);
            sink(&ln, &x, *kf);
            *n_feat += 1;
            st.add_launch(creator, uh, h64s(&sym_l), h64s(&ln.la.uri), cs, ln.la.idx, ln.ks, *kf, ln.region, to_rows(&ln.rows));
            *kf += 1;
        }
    };
    // ---------------- base
    {
        let bfb: FxHashSet<String> = std::fs::read_to_string(&cfg.bfb).map_err(|e| format!("bfb list {}: {e}", cfg.bfb))?.split_whitespace().map(|s| s.to_string()).collect();
        let mut files = Vec::new();
        for r in BASE_RUNS {
            for f in ls_sorted(&format!("{ex}/{r}"), "txs_") {
                let ts = f.split('.').next().unwrap_or("").trim_start_matches("txs_").to_string();
                if r == "backfill_20261109b" && !bfb.contains(&ts) { continue; }
                if r == FIRST_RUN && ts.parse::<u64>().unwrap_or(u64::MAX) > 1794388218 { continue; }
                files.push(format!("{ex}/{r}/{f}"));
            }
        }
        let g = load_group(&files, None);
        let mut la_map: FxHashMap<String, La> = FxHashMap::default();
        for r in BASE_RUNS { for la in &run_la[r] { if !la_map.contains_key(&la.mint) && la.bt <= BASE_END_BT { la_map.insert(la.mint.clone(), la.clone()); } } }
        let mut built: Vec<Ln> = Vec::new();
        let mut bad: FxHashMap<&str, u64> = FxHashMap::default();
        let mut k = 0u64;
        for m in &g.order {
            let Some(la) = la_map.get(m) else { *bad.entry("nola").or_default() += 1; continue };
            let rows = g.rows.get(m).cloned().unwrap_or_default();
            let mayhem = la.ixn.iter().any(|x| x == "InitializeMayhemState");
            if let Err(why) = build(&to_rows(&rows), la.slot, la.idx, h64s(&la.creator), true) { *bad.entry(why).or_default() += 1; continue; }
            let ks = k;
            k += 1;
            if mayhem { continue; }
            built.push(Ln { la: la.clone(), rows, ks, region: true });
        }
        built.sort_by_key(|l| (l.la.slot, l.la.idx, l.ks));
        seen.extend(la_map.keys().cloned());
        counts.push(serde_json::json!({ "group": "base", "files": files.len(), "rows": g.all.len(), "built_k": k, "stream": built.len(), "bad": bad }));
        let mut kk = k;
        feed(&mut st, built, g.all, sink, &mut n_feat, &mut kf);
        // ---------------- runs
        for run in &runs {
            let i = allr.iter().position(|r| r == run);
            let nxt = i.and_then(|i| allr.get(i + 1)).filter(|n| is_dir(&format!("{ex}/{n}"))).cloned();
            let mut lan: Vec<La> = Vec::new();
            let mut inr: FxHashSet<String> = FxHashSet::default();
            for la in run_la.get(run).cloned().unwrap_or_else(|| read_launches(&format!("{tapes}/{run}/launches.jsonl"))) {
                if seen.contains(&la.mint) || inr.contains(&la.mint) { continue; }
                inr.insert(la.mint.clone()); lan.push(la);
            }
            let mut files: Vec<String> = ls_sorted(&format!("{ex}/{run}"), "txs_").into_iter().map(|f| format!("{ex}/{run}/{f}")).collect();
            if let Some(n) = &nxt { files.extend(ls_sorted(&format!("{ex}/{n}"), "txs_").into_iter().take(3).map(|f| format!("{ex}/{n}/{f}"))); }
            let g = load_group(&files, Some(&inr));
            lan.sort_by_key(|l| (l.slot, l.idx));
            let mut bad: FxHashMap<&str, u64> = FxHashMap::default();
            let mut out: Vec<Ln> = Vec::new();
            for la in lan {
                if g.smax < 50 || la.slot > g.smax - 50 { *bad.entry("tail_wait").or_default() += 1; continue; }
                seen.insert(la.mint.clone());
                if la.ixn.iter().any(|x| x == "InitializeMayhemState") { *bad.entry("mayhem").or_default() += 1; continue; }
                let rows = g.rows.get(&la.mint).cloned().unwrap_or_default();
                if let Err(why) = build(&to_rows(&rows), la.slot, la.idx, h64s(&la.creator), false) { *bad.entry(why).or_default() += 1; continue; }
                out.push(Ln { la, rows, ks: kk, region: false });
                kk += 1;
            }
            counts.push(serde_json::json!({ "group": run, "next": nxt, "files": files.len(), "rows": g.all.len(), "smax": g.smax, "stream": out.len(), "bad": bad, "t_s": t0.elapsed().as_secs() }));
            eprintln!("kestrel replay: {run} stream {} rows {} ({} s)", out.len(), g.all.len(), t0.elapsed().as_secs());
            feed(&mut st, out, g.all, sink, &mut n_feat, &mut kf);
        }
    }
    let end = st.launches.values().map(|l| l.cs).max().unwrap_or(st.cur);
    st.advance(end + 1);
    let summary = serde_json::json!({ "launches_scored": n_feat, "groups": counts, "state": st.summary(), "secs": t0.elapsed().as_secs() });
    Ok((st, summary))
}

/// --kestrel-build-state OUT: replay, then write the snapshot (atomic rename)
pub fn build_state(cfg: &TapeCfg, out: &str) -> Result<serde_json::Value, String> {
    let t0 = std::time::Instant::now();
    let mut last: Option<(u64, i64, String)> = None;
    let (st, summary) = replay(cfg, &mut |ln: &Ln, _x: &[f64; NF], _k: u64| { last = Some((ln.la.slot, ln.la.bt, ln.la.mint.clone())); })?;
    let (slot, bt, mint) = last.unwrap_or_default();
    let meta = serde_json::json!({ "kind": "kestrel-lite warm start", "built_at_unix": std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0),
        "last_launch_slot": slot, "last_launch_bt": bt, "last_launch_mint": mint, "state_cur_slot": st.cur, "ex": cfg.ex, "tapes": cfg.tapes, "until_run": cfg.until_run,
        "model_sha256": MODEL_SHA256, "replay": summary });
    let bytes = st.save(&meta);
    let tmp = format!("{out}.tmp");
    std::fs::write(&tmp, &bytes).map_err(|e| format!("{tmp}: {e}"))?;
    std::fs::rename(&tmp, out).map_err(|e| format!("{out}: {e}"))?;
    // round trip: the file loads back
    let back = std::fs::read(out).map_err(|e| format!("{out}: {e}"))?;
    let (st2, _) = KState::load(&back)?;
    if st2.cur != st.cur || st2.cr.len() != st.cr.len() || st2.wt.len() != st.wt.len() { return Err("snapshot round trip differs".into()); }
    Ok(serde_json::json!({ "out": out, "bytes": bytes.len(), "secs": t0.elapsed().as_secs(), "meta": meta }))
}

/// --kestrel-parity OUT: one binary record per stream launch: mint (44 bytes, NUL padded), cs u64, ci u32, kf u64, score f64 (NaN = no model),
/// 122 x f32 features. Header: "KPAR0001" + u32 NF.
pub fn parity_dump(cfg: &TapeCfg, out: &str, from_slot: u64) -> Result<serde_json::Value, String> {
    let model = match &cfg.model { Some(p) => Some(KModel::load(p)?), None => None };
    let f = std::fs::File::create(out).map_err(|e| format!("{out}: {e}"))?;
    let mut w = std::io::BufWriter::new(f);
    w.write_all(b"KPAR0001").map_err(|e| e.to_string())?;
    w.write_all(&(NF as u32).to_le_bytes()).map_err(|e| e.to_string())?;
    let mut n = 0u64;
    let mut err: Option<String> = None;
    let (_st, summary) = replay(cfg, &mut |ln: &Ln, x: &[f64; NF], kf: u64| {
        if ln.la.slot < from_slot || err.is_some() { return; }
        let mut rec = Vec::with_capacity(72 + NF * 4);
        let mut m = ln.la.mint.as_bytes().to_vec(); m.resize(44, 0);
        rec.extend(&m); rec.extend(ln.la.slot.to_le_bytes()); rec.extend(ln.la.idx.to_le_bytes()); rec.extend(kf.to_le_bytes());
        let sc = model.as_ref().map_or(f64::NAN, |m| m.score(x));
        rec.extend(sc.to_le_bytes());
        for v in x { rec.extend((*v as f32).to_le_bytes()); }
        if let Err(e) = w.write_all(&rec) { err = Some(e.to_string()); }
        n += 1;
    })?;
    if let Some(e) = err { return Err(e); }
    w.flush().map_err(|e| e.to_string())?;
    Ok(serde_json::json!({ "out": out, "records": n, "replay": summary }))
}
