//! KESTREL glue: the offline modes (warm-start build, parity dump, raw-tx check) and the live adapter.
//!
//! LIVE (apex_probe --select kestrel, shadow only):
//!   * history: the executed feed (yellowstone-tx) -> every successful create registers a launch, every ok tx of a tracked
//!     mint within its 45 slots becomes the tape row the study used (curve-token side from the TradeEvents: buy = the
//!     curve's tokens fell, |delta|, cp = post vtok - 73e12; signer = the fee payer). Mayhem launches give wallet rows only.
//!   * the create's first shred: own-tx fields from the raw tx (args, fee, tips, compute budget, dev legs, predicted log
//!     names), the state advanced to the create's slot, the 122 features, the model, pick if score >= --kestrel-thr.
use crate::kestrel::*;
pub use arbx::kestrel::live::*;
use crate::kestrel_tape::{self, TapeCfg};
use anyhow::Result;
use arbx::snipe;
use arbx::tx::{Pk, Tx};
use rustc_hash::{FxHashMap, FxHashSet};

// ==================================================================================================================
// offline modes
// ==================================================================================================================
/// --kestrel-build-state / --kestrel-parity / --kestrel-rawcheck (offline, tape host; no network, no keys)
pub fn offline(a: &crate::Args) -> Result<()> {
    let cfg = TapeCfg { tapes: a.kestrel_tapes.clone(), ex: a.kestrel_ex.clone(), bfb: a.kestrel_bfb.clone(), until_run: a.kestrel_until_run.clone(),
        model: Some(a.kestrel_model.clone()).filter(|p| std::path::Path::new(p).exists()) };
    if let Some(f) = &a.kestrel_rawcheck { return rawcheck(f); }
    if let Some(runs) = &a.kestrel_live_replay {
        let out = a.kestrel_parity.clone().ok_or_else(|| anyhow::anyhow!("--kestrel-live-replay needs --kestrel-parity OUT"))?;
        let r = live_replay(a, runs, &out).map_err(|e| anyhow::anyhow!("kestrel live replay: {e}"))?;
        println!("{}", serde_json::to_string_pretty(&r)?);
        return Ok(());
    }
    if let Some(out) = &a.kestrel_build_state {
        let r = kestrel_tape::build_state(&cfg, out).map_err(|e| anyhow::anyhow!("kestrel build state: {e}"))?;
        println!("{}", serde_json::to_string_pretty(&r)?);
    }
    if let Some(out) = &a.kestrel_parity {
        let r = kestrel_tape::parity_dump(&cfg, out, a.kestrel_parity_from_slot).map_err(|e| anyhow::anyhow!("kestrel parity: {e}"))?;
        println!("{}", serde_json::to_string_pretty(&r)?);
    }
    Ok(())
}

/// --kestrel-live-replay RUN[,RUN...] --kestrel-state SNAP --kestrel-parity OUT: the LIVE adapter (Live::on_exec + the
/// first-shred scoring) fed from the raw tape records of the runs, in chunk order: the executed feed = each tape tx's
/// events (TradeEvent / CreateEvent from its "ev" log data), err, index; each stream launch is scored at its create record
/// BEFORE its own execution is fed (as at the first shred), own-tx fields from the tape record. Output = the parity format.
pub fn live_replay(a: &crate::Args, runs: &str, out: &str) -> Result<serde_json::Value, String> {
    use base64::Engine as _;
    use std::io::Write as _;
    let t0 = std::time::Instant::now();
    let live = Live::open(&a.kestrel_model, &a.kestrel_state, a.kestrel_thr, a.kestrel_create_fee_bps)?;
    let tapes = a.kestrel_tapes.trim_end_matches('/');
    let f = std::fs::File::create(out).map_err(|e| format!("{out}: {e}"))?;
    let mut w = std::io::BufWriter::new(f);
    w.write_all(b"KPAR0001").and_then(|_| w.write_all(&(NF as u32).to_le_bytes())).map_err(|e| e.to_string())?;
    let (mut n_rec, mut n_scored, mut n_tx, mut n_skip) = (0u64, 0u64, 0u64, 0u64);
    let mut lat_us: Vec<u64> = Vec::new();
    let mut scored: FxHashSet<String> = FxHashSet::default();
    // the runs' chunks merged by their wall-clock name (a run's 20-min tail overlaps the next run's start: block order)
    let mut want: FxHashMap<String, kestrel_tape::La> = FxHashMap::default();
    let mut files: Vec<(String, String)> = Vec::new();
    for run in runs.split(',') {
        for la in kestrel_tape::read_launches(&format!("{tapes}/{run}/launches.jsonl")) {
            if la.ixn.iter().any(|x| x == "InitializeMayhemState") { continue; }
            want.entry(la.mint.clone()).or_insert(la);
        }
        let dir = format!("{tapes}/{run}/txs");
        for e in std::fs::read_dir(&dir).map_err(|e| format!("{dir}: {e}"))?.filter_map(|e| e.ok()) {
            let n = e.file_name().to_string_lossy().to_string();
            if n.starts_with("txs_") { files.push((n.clone(), format!("{dir}/{n}"))); }
        }
    }
    files.sort();
    {
        for (_, path) in &files {
            let data = std::process::Command::new("gzip").arg("-dc").arg(path).stderr(std::process::Stdio::null()).output().map(|o| o.stdout).unwrap_or_default();
            for line in data.split(|b| *b == b'\n') {
                let Ok(r) = serde_json::from_slice::<serde_json::Value>(line) else { continue };
                n_rec += 1;
                let (Some(s), Some(i)) = (r["s"].as_u64(), r["i"].as_u64()) else { continue };
                // the state already holds every slot before its end (as a probe started after the snapshot): skip them
                if s < live.snap_cur { n_skip += 1; continue; }
                let ok = r["err"].is_null();
                let mut trades = Vec::new();
                let mut creates = Vec::new();
                for e in r["ev"].as_array().map(|v| v.as_slice()).unwrap_or(&[]) {
                    let Some(b) = e.as_str().and_then(|x| base64::engine::general_purpose::STANDARD.decode(x.trim_end_matches('=').to_string() + &"=".repeat((4 - x.trim_end_matches('=').len() % 4) % 4)).ok()) else { continue };
                    if let Some(t) = arbx::dip::trade_event_raw(&b) { trades.push(t); } else if let Some(c) = arbx::dip::create_event_raw(&b) { creates.push(c); }
                }
                if trades.is_empty() && creates.is_empty() { continue; }
                n_tx += 1;
                let signers: Vec<Pk> = r["signers"].as_array().map(|v| v.iter().filter_map(|x| x.as_str()).filter_map(crate::logic::parse_pk).collect()).unwrap_or_default();
                let mayhem = r["ixn"].as_array().is_some_and(|v| v.iter().any(|x| x.as_str() == Some("InitializeMayhemState")));
                // the first shred of each stream launch created here: score it before its own execution is known
                if ok {
                    for c in &creates {
                        let m = bs58::encode(c.mint).into_string();
                        let Some(la) = want.get(&m) else { continue };
                        if !scored.insert(m.clone()) { continue; }
                        let bc = bs58::encode(c.bonding_curve).into_string();
                        let cp0 = r["tb"].as_array().and_then(|v| v.iter().find(|e| e[0].as_str() == Some(&m) && e[1].as_str() == Some(&bc))).and_then(|e| e[3].as_f64()).unwrap_or(1e15);
                        let tip: f64 = r["tips"].as_array().map(|v| v.iter().filter_map(|t| t[1].as_f64()).sum()).unwrap_or(0.0);
                        let f32n = |v: &serde_json::Value| v.as_f64().map(|x| (x as f32) as f64);
                        let own = Own { name: la.name.clone(), sym: la.symbol.clone(), uri: la.uri.clone(), bt: r["bt"].as_i64().unwrap_or(la.bt),
                            fee: f32n(&r["fee"]).unwrap_or(f64::NAN), tip: (tip as f32) as f64, ns: signers.len() as f64, cul: f32n(&r["cul"]), cup: f32n(&r["cup"]), ixn: la.ixn.clone(), cp0 };
                        let tq = std::time::Instant::now();
                        let x = {
                            let mut st = live.st.lock().unwrap();
                            st.advance(s);
                            st.features(h64pk(&c.creator), h64pk(&c.user), &py_lower(&la.symbol), &la.uri, s, &own)
                        };
                        let sc = live.model.score(&x);
                        lat_us.push(tq.elapsed().as_nanos() as u64 / 1000);
                        let mut rec = Vec::with_capacity(72 + NF * 4);
                        let mut mb = m.as_bytes().to_vec(); mb.resize(44, 0);
                        rec.extend(&mb); rec.extend(s.to_le_bytes()); rec.extend((i as u32).to_le_bytes()); rec.extend(n_scored.to_le_bytes()); rec.extend(sc.to_le_bytes());
                        for v in &x { rec.extend((*v as f32).to_le_bytes()); }
                        w.write_all(&rec).map_err(|e| e.to_string())?;
                        n_scored += 1;
                    }
                }
                // the executed feed: a synthetic tx (payer + one create_v2 ix per create carrying its strings, for the history's symbol / uri)
                let mut tx = Tx { keys: signers.clone(), num_signers: signers.len() as u8, ..Default::default() };
                tx.keys.push(*snipe::PUMP);
                for c in &creates {
                    let m = bs58::encode(c.mint).into_string();
                    let (sy, ur) = want.get(&m).map(|l| (l.symbol.clone(), l.uri.clone())).unwrap_or_default();
                    let mut d = snipe::CREATE_V2_DISC.to_vec();
                    for st in ["", sy.as_str(), ur.as_str()] { d.extend((st.len() as u32).to_le_bytes()); d.extend(st.as_bytes()); }
                    tx.ixs.push(arbx::tx::Ix { program: (tx.keys.len() - 1) as u8, accounts: vec![], data: d });
                }
                let fee = r["fee"].as_u64().unwrap_or(0);
                let xi = arbx::feeds::ExecInfo { index: i, fee, ok, trades, creates, mayhem };
                let _ = live.on_exec(s, &tx, &xi);
            }
        }
        eprintln!("kestrel live replay: {runs} scored {n_scored} txs {n_tx} ({} s)", t0.elapsed().as_secs());
    }
    w.flush().map_err(|e| e.to_string())?;
    let st = live.st.lock().unwrap();
    lat_us.sort_unstable();
    let q = |f: f64| lat_us.get(((lat_us.len() as f64 - 1.0) * f) as usize).copied();
    Ok(serde_json::json!({ "score_us_p50_p90_p99_max": [q(0.5), q(0.9), q(0.99), lat_us.last()], "out": out, "records": n_rec, "skipped_before_state": n_skip, "snapshot_cur": live.snap_cur, "event_txs": n_tx, "scored": n_scored, "state": st.summary(), "live": live.stats.lock().unwrap().clone(), "secs": t0.elapsed().as_secs() }))
}

/// --kestrel-rawcheck FILE: raw create txs (getTransaction base64 + meta logs, tools/fetch_creates.py) -> the first-shred
/// own-tx fields as the probe derives them (JSON lines on stdout) + the truth the logs / meta give, for kestrel_rawcheck.py
fn rawcheck(path: &str) -> Result<()> {
    use base64::Engine as _;
    let text = std::fs::read_to_string(path)?;
    for l in text.lines() {
        let Ok(v) = serde_json::from_str::<serde_json::Value>(l) else { continue };
        let Some(b) = v["tx"].as_str().and_then(|s| base64::engine::general_purpose::STANDARD.decode(s).ok()) else { continue };
        let Some((mut tx, _)) = arbx::tx::parse_wire(&b) else { println!("{}", serde_json::json!({ "mint": v["mint"], "err": "unparsable" })); continue };
        let pks = |k: &str| -> Vec<Pk> { v["loaded"][k].as_array().map(|a| a.iter().filter_map(|x| x.as_str()).filter_map(crate::logic::parse_pk).collect()).unwrap_or_default() };
        let (lw, lr) = (pks("writable"), pks("readonly"));
        if !lw.is_empty() || !lr.is_empty() { tx.loaded = Some((lw, lr)); }
        let launch = snipe::detect_launch(&tx).or_else(|| crate::logic::router_launch(&tx));
        let Some(launch) = launch else { println!("{}", serde_json::json!({ "mint": v["mint"], "err": "not_detected" })); continue };
        let o = own_from_tx(&tx, &launch, v["rec"]["bt"].as_i64().unwrap_or(0));
        let empty = KState::new();
        let ox = empty.features(h64pk(&o.creator), h64pk(&o.user), &py_lower(&o.own.sym), &o.own.uri, v["rec"]["slot"].as_u64().unwrap_or(0), &o.own);
        let own_x: serde_json::Map<String, serde_json::Value> = OWN_FEATS.iter().map(|k| (k.to_string(), { let x = ox[fi(k)]; if x.is_nan() { serde_json::Value::Null } else { serde_json::json!(x) } })).collect();
        let logs: Vec<String> = v["logs"].as_array().map(|a| a.iter().filter_map(|x| x.as_str().map(|s| s.to_string())).collect()).unwrap_or_default();
        let truth_ixn: Vec<String> = logs.iter().filter_map(|l| l.strip_prefix("Program log: Instruction: ").map(|s| s.to_string())).take(12).collect();
        let ev = arbx::dip::create_events(&logs);
        let tr: Vec<arbx::dip::TradeEvent> = arbx::dip::trade_events(&logs).into_iter().filter(|t| t.mint == launch.mint).collect();
        let cp_truth = tr.last().map(|t| t.vtok as f64 - 73e12).unwrap_or(1e15);
        println!("{}", serde_json::json!({ "mint": v["mint"], "name": o.own.name, "sym": o.own.sym, "uri": o.own.uri, "fee": o.own.fee, "fee_truth": v["fee"],
            "tip": o.own.tip, "ns": o.own.ns, "cul": o.own.cul, "cup": o.own.cup, "cp0": o.own.cp0, "cp0_truth": cp_truth, "dev_src": o.dev_src,
            "ixn": o.own.ixn, "ixn_truth": truth_ixn, "ix_src": o.ix_src, "user": bs58::encode(o.user).into_string(), "creator": bs58::encode(o.creator).into_string(),
            "ev_user": ev.first().map(|e| bs58::encode(e.user).into_string()), "ev_creator": ev.first().map(|e| bs58::encode(e.creator).into_string()),
            "own_x": own_x, "rec_user": v["rec"]["user"], "rec_creator": v["rec"]["creator"], "v1": tx.v1, "mayhem": launch.is_mayhem, "sol_quote": snipe::create_quote_mint(&tx).is_none(),
            "legs": create_legs_fee(&tx, &launch).map(|v| v.iter().map(|x| serde_json::json!([x.0, x.1, x.2, x.3])).collect::<Vec<_>>()),
            "buy_accts": tx.ixs.iter().filter(|ix| prog(&tx, ix) == *snipe::PUMP && (snipe::DEV_BUY_SOL_AT_8.contains(&disc(ix)) || snipe::DEV_BUY_SOL_AT_16.contains(&disc(ix))))
                .map(|ix| (hex(&disc(ix)), ix.accounts.iter().map(|&i| key_at(&tx, i as usize).map(|k| bs58::encode(k).into_string()).unwrap_or_default()).collect::<Vec<_>>())).collect::<Vec<_>>(),
            "signers": tx.keys.iter().take(tx.num_signers as usize).map(|k| bs58::encode(k).into_string()).collect::<Vec<_>>(),
            "cfee_args": create_ix(&tx).map(|(ix, _)| ix.data.len()),
            "progs": tx.ixs.iter().map(|ix| (bs58::encode(prog(&tx, ix)).into_string(), hex(&ix.data[..ix.data.len().min(40)]), ix.accounts.len())).collect::<Vec<_>>(),
            "ev_trades": tr.iter().map(|t| serde_json::json!({ "sol": t.sol, "tok": t.tok, "buy": t.buy, "vsol": t.vsol, "vtok": t.vtok, "fbps": t.fbps, "cbps": t.cbps })).collect::<Vec<_>>() }));
    }
    Ok(())
}

/// the features read from the create tx alone (no history)
pub const OWN_FEATS: [&str; 33] = ["dev_sol", "dev_bought", "c_fee", "c_tip", "c_ns", "c_jito", "c_prio", "name_len", "sym_len", "sym_up", "name_nonascii", "name_dollar",
    "name_digit", "name_words", "name_eq_sym", "uri_len", "uri_host", "hour", "hour_s", "hour_c", "c_cul", "c_cup", "e_fee_per_cul", "ix_n", "ix_first", "ix_buy", "ix_extend",
    "ix_split", "ix_feeshare", "ix_migcre", "ix_getfees", "ix_xfer", "ix_setauth"];

