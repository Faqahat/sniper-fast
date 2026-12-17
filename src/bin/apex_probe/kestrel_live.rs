//! KESTREL glue: the offline modes (warm-start build, parity dump, raw-tx check) and the live adapter.
//!
//! LIVE (apex_probe --select kestrel, shadow only):
//!   * history: the executed feed (yellowstone-tx) -> every successful create registers a launch, every ok tx of a tracked
//!     mint within its 45 slots becomes the tape row the study used (curve-token side from the TradeEvents: buy = the
//!     curve's tokens fell, |delta|, cp = post vtok - 73e12; signer = the fee payer). Mayhem launches give wallet rows only.
//!   * the create's first shred: own-tx fields from the raw tx (args, fee, tips, compute budget, dev legs, predicted log
//!     names), the state advanced to the create's slot, the 122 features, the model, pick if score >= --kestrel-thr.
use crate::kestrel::*;
use crate::kestrel_tape::{self, TapeCfg};
use anyhow::Result;
use arbx::snipe::{self, Launch};
use arbx::tx::{Pk, Tx};
use rustc_hash::{FxHashMap, FxHashSet};
use std::collections::VecDeque;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Mutex;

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

// ==================================================================================================================
// the create's own fields from the raw (shred) tx
// ==================================================================================================================
/// the collector's tip accounts (tipmap.json; plus every account whose base58 starts with "noz")
static TIPS: std::sync::LazyLock<FxHashSet<Pk>> = std::sync::LazyLock::new(|| {
    let v: serde_json::Value = serde_json::from_str(include_str!("kestrel_tipmap.json")).unwrap_or_default();
    v.as_object().map(|o| o.keys().filter_map(|k| crate::logic::parse_pk(k)).collect()).unwrap_or_default()
});
fn is_tip(k: &Pk) -> bool { TIPS.contains(k) || bs58::encode(k).into_string().starts_with("noz") }

pub struct OwnOut { pub own: Own, pub creator: Pk, pub user: Pk, pub dev_src: &'static str, pub ix_src: &'static str, pub meta_src: &'static str }

fn key_at(tx: &Tx, i: usize) -> Option<Pk> {
    if let Some(k) = tx.keys.get(i) { return Some(*k); }
    let (w, r) = tx.loaded.as_ref()?;
    let j = i - tx.keys.len();
    w.get(j).or_else(|| r.get(j.checked_sub(w.len())?)).copied()
}
fn prog(tx: &Tx, ix: &arbx::tx::Ix) -> Pk { tx.keys.get(ix.program as usize).copied().unwrap_or([0u8; 32]) }
fn disc(ix: &arbx::tx::Ix) -> [u8; 8] { ix.data.get(..8).and_then(|d| d.try_into().ok()).unwrap_or([0u8; 8]) }
/// three borsh strings after the 8-byte discriminator: (name, symbol, uri)
pub fn create_strings(data: &[u8]) -> Option<(String, String, String)> {
    let mut p = 8usize;
    let mut out = Vec::new();
    for _ in 0..3 {
        let n = u32::from_le_bytes(data.get(p..p + 4)?.try_into().ok()?) as usize;
        let s = data.get(p + 4..p + 4 + n)?;
        out.push(String::from_utf8_lossy(s).to_string());
        p += 4 + n;
    }
    Some((out.remove(0), out.remove(0), out.remove(0)))
}
/// the create instruction (top-level pump create / create_v2, or the pump router's create)
fn create_ix(tx: &Tx) -> Option<(&arbx::tx::Ix, u8)> {
    for ix in &tx.ixs {
        let p = prog(tx, ix);
        let d = disc(ix);
        if p == *snipe::PUMP && d == snipe::CREATE_V2_DISC { return Some((ix, 2)); }
        if p == *snipe::PUMP && d == snipe::CREATE_DISC { return Some((ix, 1)); }
    }
    tx.ixs.iter().find(|ix| prog(tx, ix) == *snipe::PUMP_ROUTER && ix.data.len() > 20).map(|ix| (ix, 3))
}

const EXTEND_DISC: [u8; 8] = [234, 102, 194, 203, 150, 72, 62, 229];
const PUMP_NAMES: [([u8; 8], &str); 9] = [(snipe::CREATE_V2_DISC, "CreateV2"), (snipe::CREATE_DISC, "Create"), (EXTEND_DISC, "ExtendAccount"),
    (snipe::BUY_DISC, "Buy"), (snipe::BUY_V2_DISC, "BuyV2"), (snipe::BUY_V3_DISC, "BuyV3"), (snipe::BUY_EXACT_SOL_IN_DISC, "BuyExactSolIn"),
    (snipe::BUY_EXACT_QUOTE_IN_V2_DISC, "BuyExactQuoteInV2"), (snipe::BUY_EXACT_QUOTE_IN_V3_DISC, "BuyExactQuoteInV3")];
const ATA3: [&str; 3] = ["GetAccountDataSize", "InitializeImmutableOwner", "InitializeAccount3"];
/// a pump-buy proxy seen in 4.5% of SOL creates (16-17 Dec raw txs, 15/15): pump's `buy` data layout with its own first bytes
/// (tokens at [8..16], max SOL at [16..24]); its CPI logs "Buy", "GetFeesWithQuoteMint"
static BUY_PROXY: std::sync::LazyLock<Vec<Pk>> = std::sync::LazyLock::new(|| ["FAdo9NCw1ssek6Z6yeWzWjhLVsr8uiCwcWNUnKgzTnHe"].iter().filter_map(|s| crate::logic::parse_pk(s)).collect());
fn is_buy_proxy(p: &Pk, ix: &arbx::tx::Ix) -> bool { BUY_PROXY.contains(p) && ix.data.len() >= 24 }

/// the create tx's first 12 "Program log: Instruction:" names, PREDICTED from its top-level instructions (the shred has no
/// logs). Rules from the 16-17 Dec tapes (SOL non-mayhem creates): see BUILD.md. -> (names, "exact" | "partial")
pub fn predict_ixn(tx: &Tx, l: &Launch) -> (Vec<String>, &'static str) {
    let mut v: Vec<&str> = Vec::new();
    let mut src = "rules";
    let token22 = *snipe::TOKEN_2022;
    for ix in &tx.ixs {
        let p = prog(tx, ix);
        let d = disc(ix);
        if p == *snipe::PUMP {
            match PUMP_NAMES.iter().find(|x| x.0 == d).map(|x| x.1) {
                Some("CreateV2") => {
                    v.extend(["CreateV2", "InitializeMint2"]); v.extend(ATA3);
                    if l.is_mayhem { v.push("InitializeMayhemState"); v.extend(ATA3); v.extend(["MintTo", "MintTo", "SetAuthority"]); }
                    else if create_extra_ata(tx, ix) { v.extend(ATA3); v.extend(["MintTo", "SetAuthority"]); }
                    else { v.extend(["MintTo", "SetAuthority"]); }
                }
                Some("Create") => { v.push("Create"); src = "partial"; }
                Some("ExtendAccount") => v.push("ExtendAccount"),
                Some(b @ ("Buy" | "BuyV2" | "BuyExactSolIn" | "BuyExactQuoteInV2")) => { v.extend([b, "GetFeesWithQuoteMint", "TransferChecked"]); }
                Some(b @ ("BuyV3" | "BuyExactQuoteInV3")) => { v.extend([b, "TransferChecked"]); }
                _ => { src = "partial"; }
            }
        } else if p == *arbx::pda::ATA_PROGRAM {
            // a new token account (the create tx's ATAs are new: the mint did not exist before)
            v.extend(ATA3);
        } else if p == token22 || p == *arbx::pda::TOKEN_PROGRAM {
            match ix.data.first() { Some(18) => v.push("InitializeAccount3"), Some(12) => v.push("TransferChecked"), _ => { src = "partial"; } }
        } else if is_buy_proxy(&p, ix) {
            v.extend(["Buy", "GetFeesWithQuoteMint", "TransferChecked"]);
        } else if p == *snipe::PUMP_ROUTER {
            v.push("CreateCoinAndBuyBondingCurveV3"); v.extend(["CreateV2", "InitializeMint2"]); v.extend(ATA3); v.extend(["MintTo", "SetAuthority"]); v.extend(ATA3); v.push("BuyExactQuoteInV2");
        } else if p == arbx::tx::COMPUTE_BUDGET || p == *arbx::pda::SYSTEM_PROGRAM || p == *crate::logic::LIGHTHOUSE || is_memo(&p) {
        } else { src = "partial"; }
        if v.len() >= 12 { break; }
    }
    v.truncate(12);
    (v.into_iter().map(|s| s.to_string()).collect(), src)
}
fn hex(b: &[u8]) -> String { b.iter().map(|x| format!("{x:02x}")).collect() }
fn is_memo(p: &Pk) -> bool {
    static M: std::sync::LazyLock<Vec<Pk>> = std::sync::LazyLock::new(|| ["MemoSq4gqABAXKb96qnH8TysNcWxMyWCqXgDLGmfcHr", "Memo1UhkJRfHyvLMcVucJwxXeuD6ALUBdkLyWDmGzBXQ"].iter().filter_map(|s| crate::logic::parse_pk(s)).collect());
    M.contains(p)
}
/// a create_v2 that makes a second token account inside the create (9% of SOL creates on 16-17 Dec): see BUILD.md (rule set
/// from raw txs: create_v2 with more than 16 accounts and a non-SOL quote account, or is_cashback)
fn create_extra_ata(tx: &Tx, ix: &arbx::tx::Ix) -> bool {
    let _ = tx;
    // create_v2 args tail: mayhem(1) cashback(1) [fee(8)] holder(1): the cashback flag
    let Some((n, s, u)) = create_strings(&ix.data) else { return false };
    let p = 8 + 12 + n.len() + s.len() + u.len() + 32;
    ix.data.get(p + 1).is_some_and(|b| *b != 0)
}

/// the prioritization fee Solana charges: legacy/v0 = ceil(price x limit / 1e6) (limit: SetComputeUnitLimit or the
/// default: 200k per non-builtin instruction + 3k per builtin, capped at 1.4M); v1 = the header's total priority fee
fn prio_fee(tx: &Tx) -> u64 {
    if tx.v1 { return tx.cu_price_micro.unwrap_or(0); }
    let Some(price) = tx.cu_price_micro else { return 0 };
    let limit = match tx.cu_limit { Some(l) => l as u64, None => {
        let mut n = 0u64;
        for ix in &tx.ixs {
            let p = prog(tx, ix);
            if p == arbx::tx::COMPUTE_BUDGET || p == *arbx::pda::SYSTEM_PROGRAM { n += 3_000; } else { n += 200_000; }
        }
        n.min(1_400_000)
    } };
    ((price as u128 * limit as u128).div_ceil(1_000_000)) as u64
}

/// the create's own fields as the first shred shows them. `now_bt` = the block time stand-in (wall clock, s); 0 = none
pub fn own_from_tx(tx: &Tx, l: &Launch, now_bt: i64) -> OwnOut {
    let (mut name, mut sym, mut uri, mut meta_src) = (String::new(), String::new(), String::new(), "args");
    let mut user = tx.keys.first().copied().unwrap_or([0u8; 32]);
    if let Some((ix, kind)) = create_ix(tx) {
        if let Some((a, b, c)) = create_strings(&ix.data) { name = a; sym = b; uri = c; } else { meta_src = "unreadable"; }
        let upos = match kind { 2 => Some(5), 1 => Some(7), _ => None };
        if let Some(k) = upos.and_then(|p| ix.accounts.get(p)).and_then(|&i| key_at(tx, i as usize)) { user = k; }
    } else { meta_src = "no_create_ix"; }
    // tips: top-level system transfers to the collector's tip accounts
    let mut tip = 0u64;
    for ix in &tx.ixs {
        if prog(tx, ix) != *arbx::pda::SYSTEM_PROGRAM || ix.data.len() < 12 || ix.data[..4] != [2, 0, 0, 0] { continue; }
        let Some(to) = ix.accounts.get(1).and_then(|&i| key_at(tx, i as usize)) else { continue };
        if is_tip(&to) { tip += u64::from_le_bytes(ix.data[4..12].try_into().unwrap()); }
    }
    let ns = tx.num_signers as f64;
    let fee = 5_000 * tx.num_signers as u64 + prio_fee(tx);
    let (cul, cup) = if tx.v1 { (None, None) } else { (tx.cu_limit.map(|v| v as f64), tx.cu_price_micro.map(|v| v as f64)) };
    // dev tokens: the create tx's own buy legs on the fresh curve (the creator's buy: 1.25%)
    let (cp0, dev_src) = match create_legs_fee(tx, l) {
        Some(legs) if !legs.is_empty() => match legs_on_curve(&legs) { Some((t, _, _)) => (1e15 - t as f64, "legs"), None => (1e15 - dev_tokens_est(l) as f64, "legs_fail") },
        Some(_) => (1e15, "no_buy"),
        None if l.dev_buy_lamports == 0 => (1e15, "unknown_cpi"),
        None => (1e15 - dev_tokens_est(l) as f64, "estimate"),
    };
    let (ixn, ix_src) = predict_ixn(tx, l);
    let creator = crate::logic::event_creator(l);
    OwnOut { own: Own { name, sym, uri, bt: now_bt, fee: fee as f64, tip: tip as f64, ns, cul, cup, ixn, cp0 }, creator, user, dev_src, ix_src, meta_src }
}
/// the create tx's own top-level pump buy legs on `mint`, in order (exact-in: (true, SOL in, min tokens); cap: (false, tokens,
/// max SOL)); other pump instructions (create, extend, ...) are skipped. None = another program in the tx touches the mint
/// (a CPI that may buy: the dev buy is not readable from the shred)
pub fn create_legs(tx: &Tx, mint: &Pk) -> Option<Vec<(bool, u64, u64, Option<Pk>)>> {
    let read = |ix: &arbx::tx::Ix, off: usize| ix.data.get(off..off + 8).and_then(|s| <[u8; 8]>::try_from(s).ok()).map(u64::from_le_bytes).unwrap_or(0);
    let mut v = Vec::new();
    let mut other = false;
    for ix in &tx.ixs {
        let p = prog(tx, ix);
        if p == *snipe::PUMP {
            let d = disc(ix);
            let at8 = snipe::DEV_BUY_SOL_AT_8.contains(&d);
            if at8 || snipe::DEV_BUY_SOL_AT_16.contains(&d) {
                let pos = if d == snipe::BUY_DISC || d == snipe::BUY_EXACT_SOL_IN_DISC { 2 } else { 1 };
                // the buyer: buy / buy_exact_sol_in [6], the 17-account v3 layouts [8], the 27-account v2 layouts [13]
                let upos = if pos == 2 { 6 } else if ix.accounts.len() >= 27 { 13 } else { 8 };
                let who = ix.accounts.get(upos).and_then(|&i| key_at(tx, i as usize));
                if ix.accounts.get(pos).and_then(|&i| key_at(tx, i as usize)).map_or(true, |m| m == *mint) { v.push((at8, read(ix, 8), read(ix, 16), who)); }
            }
            continue;
        }
        if is_buy_proxy(&p, ix) { v.push((false, read(ix, 8), read(ix, 16), None)); continue; }
        let known = p == arbx::tx::COMPUTE_BUDGET || p == *arbx::pda::SYSTEM_PROGRAM || p == *arbx::pda::ATA_PROGRAM || p == *snipe::TOKEN_2022
            || p == *arbx::pda::TOKEN_PROGRAM || p == *crate::logic::LIGHTHOUSE || is_memo(&p);
        if !known && ix.accounts.iter().any(|&i| key_at(tx, i as usize) == Some(*mint)) { other = true; }
    }
    if other && v.is_empty() { None } else { Some(v) }
}
fn dev_tokens_est(l: &Launch) -> u64 { snipe::curve_tokens_out(snipe::CURVE_VQ0, crate::logic::net_of_fee(l.dev_buy_lamports)) }

/// pump's creator fee on SOL curves (bps; TradeEvent creator_fee_basis_points on the 16-17 Dec raw creates)
pub const CREATOR_FEE_BPS: u64 = 30;
/// the protocol fee of a buy by the curve's creator / by anyone else in the create slot (MEASURED: 95 / 195 bps)
pub const PROTO_FEE_CREATOR_BPS: u64 = 95;
pub const PROTO_FEE_CREATE_SLOT_BPS: u64 = 195;

/// an exact-in buy of `a` lamports: the largest curve SOL x with x + ceil(x fb/1e4) + ceil(x cb/1e4) <= a (pump's fees are
/// rounded up separately; MEASURED on the raw creates: the TradeEvent sol)
pub fn exact_in_budget(a: u64, fb: u64, cb: u64) -> u64 {
    let fee = |x: u128| x + (x * fb as u128).div_ceil(10_000) + (x * cb as u128).div_ceil(10_000);
    let mut x = a as u128 * 10_000 / (10_000 + fb as u128 + cb as u128) + 2;
    while x > 0 && fee(x) > a as u128 { x -= 1; }
    x as u64
}
/// one buy leg on the curve (vq, vt) -> (tokens, curve SOL) or None (its own limit fails). exact-in: the tokens of x - 1
/// lamports (MEASURED: 236/256 create-tx legs exact, the rest non-SOL curves), cap: its token amount at the curve cost.
pub fn leg_on_curve(vq: u128, vt: u128, exact: bool, a: u64, b: u64, fb: u64, cb: u64) -> Option<(u128, u128)> {
    let kk = vq * vt;
    if exact {
        let x = exact_in_budget(a, fb, cb) as u128;
        if x == 0 { return Some((0, 0)); }
        let t = vt.saturating_sub(kk.div_ceil(vq + x - 1));
        if b > 0 && t < b as u128 { return None; }
        Some((t, x))
    } else {
        if a as u128 >= vt { return None; }
        let c = kk.div_ceil(vt - a as u128) - vq;
        if b > 0 && c + (c * fb as u128).div_ceil(10_000) + (c * cb as u128).div_ceil(10_000) > b as u128 { return None; }
        Some((a as u128, c))
    }
}
/// the legs in order on the fresh curve: (exact, a, b, protocol fee bps) -> (total tokens, final vq, final vt); None = a leg fails
pub fn legs_on_curve(legs: &[(bool, u64, u64, u64)]) -> Option<(u64, u64, u64)> {
    let (mut vq, mut vt) = (snipe::CURVE_VQ0 as u128, snipe::CURVE_VT0 as u128);
    for &(exact, a, b, fb) in legs {
        let (t, c) = leg_on_curve(vq, vt, exact, a, b, fb, CREATOR_FEE_BPS)?;
        vq += c; vt -= t;
    }
    Some(((snipe::CURVE_VT0 as u128 - vt) as u64, vq as u64, vt as u64))
}
/// the create tx's own legs with their protocol fee: the curve's creator buying = 95 bps, anyone else (a bundled wallet
/// signing the create tx) = the create-slot 195 bps (MEASURED on the raw creates)
pub fn create_legs_fee(tx: &Tx, l: &Launch) -> Option<Vec<(bool, u64, u64, u64)>> {
    Some(create_legs(tx, &l.mint)?.into_iter().map(|(e, a, b, who)| (e, a, b, if who.is_some_and(|w| w != l.creator) { PROTO_FEE_CREATE_SLOT_BPS } else { PROTO_FEE_CREATOR_BPS })).collect())
}
/// FIRST-OR-REVERT for a KESTREL pick: the curve after the create's legs (their own fees) and the window's bundle legs
/// (non-creator buys in the create slot: `create_slot_bps` total), then min_out of OUR spend at the create-slot fee
pub fn kestrel_guard(create: &[(bool, u64, u64, u64)], bundle: &[(bool, u64, u64)], create_slot_bps: u64, spend: u64, tol: f64) -> Option<(u64, u64, u64)> {
    let fb = create_slot_bps.saturating_sub(CREATOR_FEE_BPS);
    let mut all: Vec<(bool, u64, u64, u64)> = create.to_vec();
    all.extend(bundle.iter().map(|&(e, a, b)| (e, a, b, fb)));
    let (_, vq, vt) = legs_on_curve(&all)?;
    let (t, _) = leg_on_curve(vq as u128, vt as u128, true, spend, 0, fb, CREATOR_FEE_BPS)?;
    let exp = t as u64;
    Some((vq, exp, ((exp as f64) * (1.0 - tol)).floor().max(1.0) as u64))
}

// ==================================================================================================================
// the executed feed -> tape rows
// ==================================================================================================================
/// the ex.py row of `mint` in one executed tx (ok txs only): the curve's token delta from the tx's TradeEvents on the mint
/// (buys take tokens out of the curve), cp = the last event's virtual token reserve - 73e12; a create tx: the curve went
/// 0 -> cp (a "sell" row for wt, buy forced to 1 by build). None = the tx does not move the curve's tokens.
pub fn exec_row(mint: &Pk, trades: &[arbx::dip::TradeEvent], is_create: bool, s: u64, i: u32, uid: i64) -> Option<Row> {
    let mut d: i128 = 0;
    let mut last: Option<u64> = None;
    for t in trades.iter().filter(|t| t.mint == *mint) { d += if t.buy { -(t.tok as i128) } else { t.tok as i128 }; last = Some(t.vtok); }
    if is_create {
        let cp = last.map_or(1e15, |v| v as f64 - 73e12);
        return Some(Row { s, i, uid, buy: false, tok: cp, cp });
    }
    if d == 0 { return None; }
    let cp = last? as f64 - 73e12;
    Some(Row { s, i, uid, buy: d < 0, tok: d.unsigned_abs() as f64, cp })
}

struct Trk { cs: u64, id: Option<u64>, keys: FxHashSet<(u64, u32)> }

#[derive(Default, serde::Serialize, Clone)]
pub struct LiveStats { pub creates_ok: u64, pub creates_mayhem: u64, pub creates_meta_unknown: u64, pub rows: u64, pub rows_dup: u64, pub scored: u64, pub picks: u64,
    pub skipped_nonsol: u64, pub skipped_mayhem: u64 }

pub struct Live {
    pub st: Mutex<KState>,
    pub model: KModel,
    pub thr: f64,
    pub fee_bps: u64,
    pub snap_meta: serde_json::Value,
    pub snap_cur: u64,
    trk: Mutex<(FxHashMap<Pk, Trk>, VecDeque<(u64, Pk)>)>,
    pub max_exec_slot: AtomicU64,
    pub stats: Mutex<LiveStats>,
    /// scored creates waiting for their executed create (the live check of the first-shred own fields)
    scored: Mutex<(FxHashMap<Pk, (u64, f64, f64, f64, f64)>, VecDeque<(u64, Pk)>)>,
}
/// dev SOL (the study's dev_sol) from the curve's token balance after the create tx
pub fn dev_sol_of(cp0: f64) -> f64 { let vt0 = cp0 + 73e12; (K / vt0 - K / (vt0 + (1e15 - cp0))).abs() / 1e9 }

/// one scored create
pub struct Scored { pub x: [f64; NF], pub score: f64, pub pick: bool, pub n_nan: usize, pub own: OwnOut, pub us: u64, pub exec_lag: i64, pub snap_gap: i64, pub sol_quote: bool }

impl Live {
    pub fn open(model: &str, state: &str, thr: f64, fee_bps: u64) -> Result<Live, String> {
        let model = KModel::load(model)?;
        let b = std::fs::read(state).map_err(|e| format!("--kestrel-state {state}: {e}"))?;
        let (st, meta) = KState::load(&b)?;
        let cur = st.cur;
        Ok(Live { st: Mutex::new(st), model, thr, fee_bps, snap_meta: meta, snap_cur: cur, trk: Mutex::new((FxHashMap::default(), VecDeque::new())),
            max_exec_slot: AtomicU64::new(0), stats: Mutex::new(LiveStats::default()), scored: Mutex::new((FxHashMap::default(), VecDeque::new())) })
    }

    /// remember a scored create's first-shred own fields (dev SOL, fee, tips, cp0) for the check at its execution
    pub fn note_scored(&self, mint: Pk, slot: u64, o: &Own) {
        let mut g = self.scored.lock().unwrap();
        g.0.insert(mint, (slot, dev_sol_of(o.cp0), o.fee, o.tip, o.cp0));
        g.1.push_back((slot, mint));
        while g.1.front().is_some_and(|f| f.0 + 300 < slot) { let (_, m) = g.1.pop_front().unwrap(); g.0.remove(&m); }
    }
    /// bulk thread: one executed tx (the yellowstone-tx feed). Returns the live-check records of scored creates it executed.
    pub fn on_exec(&self, slot: u64, tx: &Tx, x: &arbx::feeds::ExecInfo) -> Vec<serde_json::Value> {
        let mut out = Vec::new();
        if !x.ok {
            for c in &x.creates { if self.scored.lock().unwrap().0.remove(&c.mint).is_some() { out.push(serde_json::json!({ "mint": bs58::encode(c.mint).into_string(), "slot": slot, "idx": x.index, "ok": false })); } }
            return out;
        }
        for c in &x.creates {
            if let Some((s0, dev_shred, fee_shred, tip_shred, cp_shred)) = self.scored.lock().unwrap().0.remove(&c.mint) {
                let cp = exec_row(&c.mint, &x.trades, true, slot, x.index as u32, 0).map_or(1e15, |r| r.cp);
                out.push(serde_json::json!({ "mint": bs58::encode(c.mint).into_string(), "slot": slot, "idx": x.index, "ok": true, "shred_slot": s0,
                    "dev_sol_shred": dev_shred, "dev_sol_exec": dev_sol_of(cp), "dev_exact": cp == cp_shred, "fee_shred": fee_shred, "fee_exec": x.fee, "tip_shred": tip_shred, "mayhem": x.mayhem }));
            }
        }
        self.max_exec_slot.fetch_max(slot, Ordering::Relaxed);
        let idx = x.index as u32;
        let mut tk = self.trk.lock().unwrap();
        // new launches (created in this tx)
        let mut new_ids: Vec<(Pk, Option<u64>)> = Vec::new();
        for c in &x.creates {
            if tk.0.contains_key(&c.mint) { continue; }
            let mut id = None;
            let mut stats = self.stats.lock().unwrap();
            stats.creates_ok += 1;
            if x.mayhem { stats.creates_mayhem += 1; } else {
                let (sym, uri) = match create_ix(tx).and_then(|(ix, _)| create_strings(&ix.data)) {
                    Some((_, s, u)) => (s, u),
                    None => { stats.creates_meta_unknown += 1; (String::new(), String::new()) }
                };
                drop(stats);
                let sym_l = py_lower(&sym);
                let mut st = self.st.lock().unwrap();
                id = Some(st.add_launch(h64pk(&c.creator), h64pk(&c.user), h64s(&sym_l), h64s(&uri), slot, idx, idx as u64, idx as u64, false, Vec::new()));
            }
            new_ids.push((c.mint, id));
        }
        for (m, id) in new_ids {
            tk.0.insert(m, Trk { cs: slot, id, keys: FxHashSet::default() });
            tk.1.push_back((slot, m));
        }
        // rows of tracked mints (within 45 slots of their create)
        let payer = tx.keys.first().copied().unwrap_or([0u8; 32]);
        let mut mints: Vec<Pk> = x.trades.iter().map(|t| t.mint).chain(x.creates.iter().map(|c| c.mint)).collect();
        mints.sort_unstable(); mints.dedup();
        let mut uid: Option<i64> = None;
        for m in mints {
            let Some(t) = tk.0.get_mut(&m) else { continue };
            if slot < t.cs || slot - t.cs > W { continue; }
            if !t.keys.insert((slot, idx)) { self.stats.lock().unwrap().rows_dup += 1; continue; }
            let is_create = x.creates.iter().any(|c| c.mint == m);
            let u = *uid.get_or_insert_with(|| h64pk(&payer));
            let Some(r) = exec_row(&m, &x.trades, is_create, slot, idx, u) else { continue };
            let mut st = self.st.lock().unwrap();
            if let Some(id) = t.id { st.launch_row(id, r); }
            st.wt_row(slot, r.uid, r.buy);
            drop(st);
            self.stats.lock().unwrap().rows += 1;
        }
        // forget mints past their window
        while tk.1.front().is_some_and(|f| f.0 + W + 2 < slot) { let (_, m) = tk.1.pop_front().unwrap(); tk.0.remove(&m); }
        out
    }

    /// hot thread: a create's first shred -> features, score, pick
    pub fn score(&self, tx: &Tx, l: &Launch, cs: u64) -> Scored {
        let t0 = std::time::Instant::now();
        let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs() as i64).unwrap_or(0);
        let own = own_from_tx(tx, l, now);
        let sym_l = py_lower(&own.own.sym);
        let x = {
            let mut st = self.st.lock().unwrap();
            st.advance(cs);
            st.features(h64pk(&own.creator), h64pk(&own.user), &sym_l, &own.own.uri, cs, &own.own)
        };
        let score = self.model.score(&x);
        let sol_quote = snipe::create_quote_mint(tx).is_none();
        let pick = score >= self.thr && sol_quote && !l.is_mayhem;
        let n_nan = x.iter().filter(|v| v.is_nan()).count();
        let me = self.max_exec_slot.load(Ordering::Relaxed);
        Scored { x, score, pick, n_nan, own, us: t0.elapsed().as_micros() as u64, exec_lag: if me == 0 { -1 } else { cs as i64 - me as i64 },
            snap_gap: cs as i64 - self.snap_cur as i64, sol_quote }
    }
}
