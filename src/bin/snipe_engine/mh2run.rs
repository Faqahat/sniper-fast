// ===================================================================================================================
// dip64 --mh2-only: A RUN THAT IS ONLY THE MH2-R ARM (FINDINGS D.iii: the staged Frankfurt test; that server has 3.9 GB of RAM).
//   * EVERY OTHER ARM'S SENDING IS OFF IN CODE: this loop never builds or calls T2 / re-arm / the PD7 family / SPLIT / DX1 / HM1 / MH1 /
//     BT / WF1 / PF1 (the pre-send probe is never started), LR1, the regular IMIT1 / M2 buys, the shred fire or the landing probes;
//     their flags are REFUSED at the start (`only_flags`); and MH2_ONLY is set, which their send gates read (pslive::send_gate ->
//     "mh2_only" for every pre-send try and setup; fastfire::Fast::fire writes nothing): a call that reached them could still not send.
//   * NOTHING ELSE IS LOADED: no IMIT1 / M2 model, no cohort, no FP-NOBOT models, no holder / whale / creator ledgers, no quiet book,
//     no observatory, no token books of non-Mayhem launches. What runs: the feeds, the send paths (and the FAST connections), the
//     blockhash / slot / balance tasks, the Mayhem books, the MH2-R arm, the send-profile keys (for "mh2_send"), the sell loop.
//   flags: --mh2-only --mh2-control FILE [--live --max-sol X --max-loss-sol Y --buy-max-slot-delta N --fast-send] [--dip-log FILE]
//          [--minutes N (0 = none)] [--profit-lock-min-sol M --profit-lock-frac F] [--dip-busy-poll [--pin-core C]]
//          + the engine's own (--config, --send-path, --sell-path, --sell-fallback-path, --sell-cu-limit, --sell-retry-s, ...)
//   The balance kill switch: no new fires when balance + the open MH2 positions' cost < start - --max-loss-sol (2 polls), as --dip's.
//
// --mh2-only-replay DIR: THE SAME ARM OVER A COLLECTOR TAPE DAY (offline: no wallet, no feed, no send path; nothing can be sent):
//   every agent tx is first shown to the arm as an UNEXECUTED arrival carrying its Mayhem instruction (b implied from the trade),
//   then as the executed one, in chain order, in LOG mode; the arm's records go to --dip-log; the process's peak resident memory is
//   printed (the number the Frankfurt box needs). src/bin/mh2_replay.rs is the lean rule-only replay for the parity check.
// ===================================================================================================================
use super::mh2arm::{Mh2, MH2_ONLY};
use super::*;
use arbx::mh1 as m1;

/// the flags of the other arms: refused in an --mh2-only run (pure: unit-tested). The prefixes cover every pre-send flag, the regular /
/// shred / probe / model / dev-list flags of --dip, the observatory, the nonce fan-out and the reactive buy fan-outs
pub const OTHER_ARM_PREFIXES: [&str; 6] = ["--presend", "--dip-", "--obs", "--nonce-", "--react-", "--devage"];
pub const OTHER_ARM_FLAGS: [&str; 6] = ["--multi-send", "--also-send", "--route-by-client", "--probe-paths", "--junk-fanout", "--snipe-once"];
/// --dip-* flags that are not an arm's (the log, the event loop's spin)
pub const DIP_OK: [&str; 2] = ["--dip-log", "--dip-busy-poll"];
pub fn only_flags(argv: &[String]) -> Result<()> {
    for a in argv.iter().skip(1).filter(|a| a.starts_with("--")) {
        if DIP_OK.contains(&a.as_str()) { continue; }
        if OTHER_ARM_PREFIXES.iter().any(|p| a.starts_with(p)) || OTHER_ARM_FLAGS.contains(&a.as_str()) {
            bail!("--mh2-only: {a} belongs to another arm (T2 / re-arm / PD7 / SPLIT / DX1 / HM1 / MH1 / BT / WF1 / PF1 / LR1 / regular / probes): refused. An --mh2-only run sends nothing but the MH2-R arm's transactions");
        }
    }
    Ok(())
}

/// the process's resident memory (kB): now, and its peak (VmRSS / VmHWM of /proc/self/status; 0 = unreadable)
pub fn rss_kb() -> (u64, u64) {
    let Ok(s) = std::fs::read_to_string("/proc/self/status") else { return (0, 0) };
    let f = |k: &str| s.lines().find(|l| l.starts_with(k)).and_then(|l| l.split_whitespace().nth(1)).and_then(|x| x.parse::<u64>().ok()).unwrap_or(0);
    (f("VmRSS:"), f("VmHWM:"))
}

/// the open MH2 positions' cost (lamports) for the balance kill switch (the loop writes it every pass)
static OPEN_COST: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

pub async fn run_mh2_only(probe: &Probe, key: &SigningKey, user: Pk, rpc: &Arc<rpc::Rpc>, path: &Arc<send::Path>, live: bool, stop: &Arc<AtomicBool>) -> Result<()> {
    let argv: Vec<String> = std::env::args().collect();
    only_flags(&argv)?;
    MH2_ONLY.store(true, Ordering::SeqCst);
    let ctl = arg("--mh2-control").filter(|v| !v.starts_with("--")).context("--mh2-only needs --mh2-control FILE (the hot keys' control file)")?;
    let log = Arc::new(DipLog::open(arg("--dip-log"))?);
    if !probe.feeds.iter().any(|f| f.kind == config::FeedKind::YellowstoneTx) { bail!("--mh2-only needs an executed feed (kind = \"yellowstone-tx\") in --config"); }
    let minutes = arg_u64("--minutes", 0);
    let (cap_lamports, loss_cap) = if live {
        let max_sol = arg_f64("--max-sol", -1.0);
        if max_sol <= 0.0 { bail!("--mh2-only --live requires --max-sol <cap> (per-buy cap)"); }
        let max_loss = arg_f64("--max-loss-sol", -1.0);
        if max_loss <= 0.0 { bail!("--mh2-only --live requires --max-loss-sol <cap> (balance kill switch)"); }
        ((max_sol * 1e9) as u64, (max_loss * 1e9) as u64)
    } else { (u64::MAX, u64::MAX) };
    let profit_lock: Option<(i64, f64)> = if has("--profit-lock-min-sol") {
        let (m, f) = (arg_f64("--profit-lock-min-sol", -1.0), arg_f64("--profit-lock-frac", 0.30));
        if !(m > 0.0 && m <= 1_000.0) || !(f > 0.0 && f <= 1.0) { bail!("--profit-lock-min-sol must be > 0 SOL and --profit-lock-frac in (0, 1]"); }
        if !live { bail!("--profit-lock-min-sol needs --live (it watches the wallet's balance)"); }
        Some(((m * 1e9) as i64, f))
    } else { None };
    if live && SLOT_GUARD.get().is_none() { bail!("--mh2-only --live needs --buy-max-slot-delta N: every copy carries the on-chain slot deadline, verified by simulation at the start (fail closed)"); }
    if live && fastfire::get().is_none() { eprintln!("MH2-ONLY WARNING: no --fast-send: the copies go out on the lanes' async sends (slower than the FAST connections)"); }
    let me = b58(&user);
    eprintln!("\nMH2-ONLY {} | wallet {me} | control file {ctl} | every other arm's sending is OFF IN CODE | per-buy cap {} | kill switch {} | profit lock {} | {} | {}",
        if live { "LIVE (the MH2-R arm sends when its key says probe / live; HELD at the first read)" } else { "NO SENDS (started without --live: log only)" },
        if live { format!("{:.3} SOL", cap_lamports as f64 / 1e9) } else { "-".into() }, if live { format!("-{:.4} SOL from the start balance", loss_cap as f64 / 1e9) } else { "-".into() },
        profit_lock.map(|(m, f)| format!("give back max({:.3} SOL, {:.0}% of the peak)", m as f64 / 1e9, f * 100.0)).unwrap_or_else(|| "none".into()),
        if minutes == 0 { "no time limit".to_string() } else { format!("{minutes} min") },
        // dip64d: --loaded-data-limit is the run's own flag (not another arm's): what every MH2 copy and lane-probe try carries
        match speed16::loaded_limit() { Some(b) => format!("loaded-data limit {b} B on every copy and lane-probe try ({} cost units)", speed16::ll_cost(b as u64)),
            None => "NO loaded-data limit (--loaded-data-limit absent): every copy is charged the 64 MiB default (16,384 cost units) in the leader's ordering".to_string() });
    log.w(serde_json::json!({"ev": "run_start", "t": arbx::feeds::clock::now_ns(), "live": live, "wallet": me, "mh2_only": true, "control": ctl, "minutes": minutes,
        "limits": {"per_buy_cap": if live { serde_json::json!(cap_lamports) } else { serde_json::Value::Null }, "kill_switch": if live { serde_json::json!(loss_cap) } else { serde_json::Value::Null },
            "profit_lock": profit_lock.map(|(m, f)| serde_json::json!({"min_sol": m as f64 / 1e9, "frac": f}))},
        "guard": SLOT_GUARD.get().is_some(), "fast": fastfire::get().is_some(), "rss_kb": rss_kb().0, "loaded_limit": speed16::loaded_limit()}));

    // the feeds (their own stop: the exits of open positions need the feed until the loop has closed every position)
    let interest = Arc::new(snipe::pump_interest());
    let (tx, rx) = crossbeam_channel::unbounded();
    let handle = tokio::runtime::Handle::current();
    let feed_stop = Arc::new(AtomicBool::new(false));
    let _feeds = arbx::feeds::start(&probe.feeds, interest, tx, feed_stop.clone(), &handle, &arbx::rec::Rec::off(), None).context("starting the feeds")?;
    set_slot_clock(rpc).await;
    // the records' leader / client (the lane probe's "by leader client"): the leader book, when no route flag loaded it
    if lat::BOOK.read().unwrap().is_none() {
        match lat::refresh(rpc).await { Ok(m) => { eprintln!("  {m}"); lat::start_refresh(rpc.clone(), stop.clone()); } Err(e) => eprintln!("  MH2-ONLY: no leader book ({e:#}): the records' leader / client stay empty") }
    }
    {
        use tokio::signal::unix::{signal, SignalKind};
        let (mut term, mut int, mut hup) = (signal(SignalKind::terminate())?, signal(SignalKind::interrupt())?, signal(SignalKind::hangup())?);
        let st = stop.clone();
        tokio::spawn(async move {
            loop {
                let name = tokio::select! { _ = term.recv() => "SIGTERM", _ = int.recv() => "SIGINT", _ = hup.recv() => "SIGHUP" };
                eprintln!("  SIGNAL {name}: no new fires; open MH2 positions finish their exit, then the run ends");
                st.store(true, Ordering::SeqCst);
            }
        });
    }
    // the balance kill switch and the profit lock (as --dip's: balance + open positions at cost against the start balance)
    let start_bal = if live { native_balance(rpc, user).await.context("--mh2-only --live: the start balance must be readable")? } else { 0 };
    if live {
        ACCT.bal.store(start_bal, Ordering::SeqCst);
        eprintln!("START BALANCE {:.6} SOL; kill switch below {:.6} SOL", start_bal as f64 / 1e9, start_bal.saturating_sub(loss_cap) as f64 / 1e9);
        let (rpc2, stop2, cap) = (rpc.clone(), stop.clone(), loss_cap as i64);
        tokio::spawn(async move {
            let (mut prev_below, mut peak, mut lprev, mut blind) = (false, 0i64, false, 0u32);
            loop {
                tokio::time::sleep(Duration::from_secs(2)).await;
                if stop2.load(Ordering::Relaxed) || DIP_NO_FIRE.load(Ordering::Relaxed) { break; }
                let open = OPEN_COST.load(Ordering::Relaxed);
                let Ok(b) = native_balance_at(&rpc2, user, ACCT.last_slot.load(Ordering::SeqCst)).await else {
                    blind += 1;
                    if blind == 15 { eprintln!("  MH2-ONLY KILL-SWITCH BLIND: no balance read for 30 s (RPC)"); tg::raise(arbx::alerts::Level::Warning, "dip_kill_blind", "blind", "⚠️", "MH2-ONLY KILL-SWITCH BLIND", arbx::alerts::format::Body::new().kv("no balance read", "30 s"), false); }
                    continue
                };
                blind = 0;
                ACCT.bal.store(b, Ordering::SeqCst);
                let pnl = (b + open) as i64 - start_bal as i64;
                let below = pnl < -cap;
                if below && prev_below {
                    eprintln!("  MH2-ONLY KILL-SWITCH: run PnL {:.6} SOL (balance {:.6} + open {:.6}) below -{:.6}: no new fires", pnl as f64 / 1e9, b as f64 / 1e9, open as f64 / 1e9, cap as f64 / 1e9);
                    tg::raise(arbx::alerts::Level::Critical, "dip_kill", "kill", "🛑", "MH2-ONLY KILL-SWITCH", arbx::alerts::format::Body::new().kv("run PnL", sol_str(pnl)).txt("no new fires; open positions finish their exit"), false);
                    let _ = DIP_STOP_WHY.set("kill_switch");
                    DIP_NO_FIRE.store(true, Ordering::SeqCst);
                    break;
                }
                prev_below = below;
                if let Some((m, f)) = profit_lock {
                    if open == 0 { peak = peak.max(pnl); }
                    let (floor, under) = lock_floor(peak, m, f, cap, pnl);
                    if under && lprev {
                        eprintln!("  MH2-ONLY PROFIT LOCK: peak {:+.6}, floor {:+.6}, run PnL {:+.6} -> no new fires; open positions finish their exit", peak as f64 / 1e9, floor as f64 / 1e9, pnl as f64 / 1e9);
                        tg::raise(arbx::alerts::Level::Critical, "dip_profit_lock", "lock", "🔒", "MH2-ONLY PROFIT LOCK", arbx::alerts::format::Body::new().kv("peak", sol_str(peak)).kv("floor", sol_str(floor)).kv("run PnL", sol_str(pnl)), false);
                        let _ = DIP_STOP_WHY.set("profit_lock");
                        DIP_NO_FIRE.store(true, Ordering::SeqCst);
                        break;
                    }
                    lprev = under;
                }
            }
        });
        tg::raise(arbx::alerts::Level::Info, "dip_start", "start", "🚀", "MH2-ONLY RUN START", arbx::alerts::format::Body::new().kv("start balance", sol_str(start_bal as i64)).kv("loss cap", sol_str(loss_cap as i64)), false);
    }
    let (mtx, mut mrx) = tokio::sync::mpsc::unbounded_channel::<Msg>();
    let key_arc = Arc::new(key.clone());
    // the send profile keys (the same control file): "mh2_send" names a reactive profile of the profile file
    let mut sendc = sendctl::SendCtl::new(Some(ctl.clone()), sendctl::SendCtl::lanes_of(&probe.sends, |n| ALL_PATHS.get().is_some_and(|p| p.index(n).is_some())), true);
    send_emit(sendc.check(true), &log);
    let mut mh2 = Mh2::new(live, cap_lamports, user, key_arc, Some(rpc.clone()), Some(path.clone()), Some(log.clone()), Some(mtx), SLOT_GUARD.get().map(|g| g.0), Some(ctl.clone()));
    mh2.check(true);
    let busy = has("--dip-busy-poll");
    if busy { if let Some(c) = arg_u64_opt("--pin-core") { eprintln!("MH2-ONLY BUSY-POLL: event loop pinned to core {c}: {}", arbx::fast::pin_to_core(c as usize)); } }
    let deadline: Option<Instant> = run_deadline(minutes);
    let (mut slot_now, mut n_ev, mut n_exec, mut last_status, mut stop_at) = (0u64, 0u64, 0u64, Instant::now(), None::<Instant>);
    let mut closed = false;
    loop {
        let stopping = deadline.is_some_and(|d| Instant::now() >= d) || stop.load(Ordering::Relaxed) || DIP_NO_FIRE.load(Ordering::Relaxed) || closed;
        if stopping {
            if DIP_STOP_WHY.get().is_none() { let _ = DIP_STOP_WHY.set(if closed { "feeds_closed" } else if stop.load(Ordering::Relaxed) { "signal" } else if deadline.is_some_and(|d| Instant::now() >= d) { "minutes" } else { "no_new_buys" }); }
            if !DIP_NO_FIRE.swap(true, Ordering::SeqCst) { eprintln!("  MH2-ONLY: no new fires from here; {} position(s) finishing", mh2.open_positions()); }
            mh2.stop_new = true;
            let t = *stop_at.get_or_insert_with(Instant::now);
            // the positions finish their exit (the sell loop's own deadline is 30 s; a background retry is left to the exit check)
            if mh2.idle() || t.elapsed() > Duration::from_secs(90) { break; }
        }
        while let Ok(m) = mrx.try_recv() { if let Msg::Mh2(u) = m { mh2.on_msg(u); } }
        if sendc.ctl.is_some() { send_emit(sendc.check(false), &log); }
        for (m, st) in sell_stops_take() { log.w(sell_stop_json(&m, &st)); }
        mh2.tick(slot_now);
        OPEN_COST.store(mh2.led.open_cost() + mh2.m3_open_cost(), Ordering::Relaxed);
        if last_status.elapsed() > Duration::from_secs(60) {
            last_status = Instant::now();
            let (rss, hwm) = rss_kb();
            eprintln!("  MH2-ONLY status: slot {slot_now} arrivals {n_ev} executed {n_exec} | rss {:.0} MB (peak {:.0} MB) | balance {:.6} SOL{}", rss as f64 / 1024.0, hwm as f64 / 1024.0,
                ACCT.bal.load(Ordering::Relaxed) as f64 / 1e9, sendc.line());
            let l = mh2.status();
            if !l.is_empty() { eprintln!("{l}"); }
        }
        let ev = if busy {
            match fastfire::spin_recv(&rx, Duration::from_millis(1)) { Ok(Some(e)) => e, Ok(None) => continue, Err(()) => { closed = true; continue } }
        } else {
            match rx.recv_timeout(Duration::from_millis(20)) { Ok(e) => e, Err(crossbeam_channel::RecvTimeoutError::Timeout) => continue, Err(_) => { closed = true; continue } }
        };
        let arbx::feeds::Event::Tx(a) = ev else { continue };
        n_ev += 1;
        slot_now = slot_now.max(a.slot);
        if let Some(x) = a.exec.as_ref() {
            n_exec += 1;
            if x.ok { for e in &x.trades { curve_complete_note(&e.mint, e.vtok); } }
        }
        mh2.on_arrival(&a, &|_| None);
    }
    // the run's end: whatever is still held is listed (never sold blind here: the sell loop's own stop rules decided)
    let l = mh2.status();
    let (rss, hwm) = rss_kb();
    let mut re = serde_json::json!({"ev": "run_end", "t": arbx::feeds::clock::now_ns(), "mh2_only": true, "stop_why": DIP_STOP_WHY.get().copied().unwrap_or("feeds_closed"), "arrivals": n_ev, "executed": n_exec,
        "slot": slot_now, "rss_kb": rss, "rss_peak_kb": hwm, "balance": ACCT.bal.load(Ordering::Relaxed), "start_balance": start_bal});
    if let Some(j) = mh2.finish() { re["mh2"] = j; eprintln!("=== MH2-ONLY{l}"); }
    if let Some(j) = mh2.finish3() { if re.get("mh2").is_none() { eprintln!("=== MH2-ONLY{l}"); } re["mh3"] = j; }
    if let Some(j) = sendc.json() { re["send_profiles"] = j; }
    log.w(re);
    SELL_GIVEUP.store(true, Ordering::SeqCst);
    feed_stop.store(true, Ordering::SeqCst);
    if live { tg::raise(arbx::alerts::Level::Info, "dip_end", "end", "🏁", "MH2-ONLY RUN END", arbx::alerts::format::Body::new().kv("stop", DIP_STOP_WHY.get().copied().unwrap_or("?")).kv("peak rss", format!("{:.0} MB", hwm as f64 / 1024.0)), false); }
    Ok(())
}

// ---------------------------------------------------------------------------------------------------------------- the tape replay

#[derive(serde::Deserialize)]
struct Line<'a> {
    s: u64, i: u64, #[serde(default)] bt: Option<i64>, #[serde(default, borrow)] sig: Option<&'a str>, #[serde(default)] err: Option<serde::de::IgnoredAny>,
    #[serde(default)] fee: Option<u64>, #[serde(default, borrow)] signers: Vec<&'a str>, #[serde(default, borrow)] ev: Vec<&'a str>, #[serde(default, borrow)] ixn: Vec<&'a str>,
}
fn b64(s: &str) -> Option<Vec<u8>> {
    let pad = (4 - s.len() % 4) % 4;
    let mut t = s.to_string(); for _ in 0..pad { t.push('='); }
    base64::engine::general_purpose::STANDARD.decode(t).ok()
}

/// an UNEXECUTED arrival of an agent tx carrying its Mayhem instruction (what the shreds show before the trade executes)
pub fn agent_shred_arrival(slot: u64, t_rx: u64, sig: [u8; 64], mint: Pk, sell: bool, b: u16) -> arbx::feeds::Arrival {
    let k = |s: &str| m1::pk(s).expect("a constant key");
    // keys: 0 the agent's signer, 1..3 fillers, 4 the mint, 5 the Mayhem program. A Sell names the mint at account 4, a Buy at account 3
    let keys = vec![k(m1::AGENT_SIGNER), [1u8; 32], [2u8; 32], [3u8; 32], mint, k(m1::MAYHEM_PROGRAM)];
    let mut data = vec![0u8; m1::IX_LEN];
    data[..8].copy_from_slice(if sell { &m1::IX_SELL } else { &m1::IX_BUY });
    data[24..26].copy_from_slice(&2400u16.to_le_bytes());
    data[26..28].copy_from_slice(&b.to_le_bytes());
    let accounts = if sell { vec![0, 1, 2, 3, 4, 1, 2, 3, 1, 2] } else { vec![0, 1, 2, 4, 3, 1, 2, 3, 1, 2] };
    arbx::feeds::Arrival { feed: 7, slot, t_rx, t_decoded: t_rx, executed: None, tx: arbx::tx::Tx { sig, keys, ixs: vec![arbx::tx::Ix { program: 5, accounts, data }], ..Default::default() }, poh: None,
        raw: arbx::feeds::RawTx::None, exec: None }
}

/// --mh2-only-replay DIR: the arm over a collector tape run, in LOG mode (see the header). No wallet, no feed, no send path
pub fn replay(dir: &str) -> Result<()> {
    let argv: Vec<String> = std::env::args().collect();
    let argf = |f: &str| argv.iter().position(|x| x == f).and_then(|i| argv.get(i + 1)).cloned();
    MH2_ONLY.store(true, Ordering::SeqCst);
    let log = Arc::new(DipLog::open(argf("--dip-log"))?);
    let files: Vec<(u64, std::path::PathBuf)> = { let mut f = arbx::presend_quiet::chunks(std::path::Path::new(dir), 0, u64::MAX); f.sort(); f };
    if files.is_empty() { bail!("--mh2-only-replay {dir}: no chunk files (run_*/txs/txs_<unix>.jsonl.gz)"); }
    let max_files: usize = argf("--mh2-replay-files").and_then(|x| x.parse().ok()).unwrap_or(usize::MAX);
    // a key that signs nothing: the replay's arm queues its work (q) and its mode is log
    let key = Arc::new(SigningKey::from_bytes(&[0x64u8; 32]));
    let user: Pk = key.verifying_key().to_bytes();
    let mut mh2 = Mh2::new(false, u64::MAX, user, key, None, None, Some(log.clone()), None, None, None);
    mh2.q = Some(Vec::new());
    let keys = argf("--mh2-replay-keys").unwrap_or_else(|| r#"{"mh2": "log"}"#.to_string());
    mh2.apply(&keys);
    if let Some(p) = argf("--mh2-preload") { mh2.apply(&serde_json::json!({"mh2": "log", "mh2_preload": p}).to_string()); }
    let (agent_signer, agent_user) = (b58(&m1::pk(m1::AGENT_SIGNER).unwrap()), m1::pk(m1::AGENT_USER).unwrap());
    let t0 = Instant::now();
    let (mut n_tx, mut n_ev, mut slot_now, mut last) = (0u64, 0u64, 0u64, Instant::now());
    eprintln!("MH2-ONLY REPLAY {dir}: {} chunk files; keys {keys}; records -> {}", files.len().min(max_files), argf("--dip-log").unwrap_or_else(|| "(none)".into()));
    for (_, p) in files.iter().take(max_files) {
        let Ok(mut ch) = std::process::Command::new("gzip").arg("-dc").arg("--").arg(p).stdout(std::process::Stdio::piped()).stderr(std::process::Stdio::null()).spawn() else { continue };
        let rd = std::io::BufReader::with_capacity(1 << 20, ch.stdout.take().unwrap());
        use std::io::BufRead as _;
        for l in rd.split(b'\n') {
            let Ok(l) = l else { break };
            // only txs with a pump TradeEvent (its base64 starts "vdt/007mYe") or a Mayhem create
            if !l.windows(11).any(|w| w == b"\"vdt/007mYe") && !l.windows(21).any(|w| w == b"InitializeMayhemState") { continue; }
            let Ok(x) = serde_json::from_slice::<Line>(&l) else { continue };
            if x.err.is_some() { continue; }
            let (mut trades, mut creates) = (Vec::new(), Vec::new());
            arbx::dip::rsol_on();
            for e in &x.ev { let Some(raw) = b64(e) else { continue }; if let Some(c) = arbx::dip::create_event_raw(&raw) { creates.push(c); } else if let Some(t) = arbx::dip::trade_event_raw(&raw) { trades.push(t); } }
            if trades.is_empty() && creates.is_empty() { continue; }
            let mayhem = x.ixn.iter().any(|n| *n == "InitializeMayhemState");
            let by_agent = x.signers.first().is_some_and(|s| *s == agent_signer);
            // only what the arm follows goes on (the engine's loop sees every pump tx; the arm drops the rest at its first lookup)
            let mut sig = [0u8; 64];
            if let Some(b) = x.sig.and_then(|s| bs58::decode(s).into_vec().ok()).filter(|b| b.len() == 64) { sig.copy_from_slice(&b); }
            let t_rx = (x.bt.unwrap_or(0).max(0) as u64) * 1_000_000_000 + x.i * 300_000;
            n_tx += 1; n_ev += trades.len() as u64;
            slot_now = slot_now.max(x.s);
            // the agent's tx is seen BEFORE it executes: its instruction with the b its trade implies on the book as it stands
            if by_agent || trades.iter().any(|t| t.user == agent_user) {
                if let Some(t) = trades.iter().find(|t| t.tok != 0) {
                    if let Some(b) = mh2.core.implied_b(&t.mint, t.sol) { mh2.on_arrival(&agent_shred_arrival(x.s, t_rx.saturating_sub(800_000), sig, t.mint, !t.buy, b), &|_| None); }
                }
            }
            for t in &trades { curve_complete_note(&t.mint, t.vtok); }
            let payer: Pk = if by_agent { m1::pk(m1::AGENT_SIGNER).unwrap() } else { x.signers.first().and_then(|s| m1::pk(s)).unwrap_or([0u8; 32]) };
            let exec = Arc::new(arbx::feeds::ExecInfo { index: x.i, fee: x.fee.unwrap_or(0), ok: true, trades, creates, mayhem });
            let a = arbx::feeds::Arrival { feed: 0, slot: x.s, t_rx, t_decoded: t_rx, executed: Some(true), tx: arbx::tx::Tx { sig, keys: vec![payer], ..Default::default() }, poh: None, raw: arbx::feeds::RawTx::None,
                exec: Some(exec) };
            mh2.on_arrival(&a, &|_| None);
            if n_tx % 256 == 0 { mh2.tick(slot_now); }
            if last.elapsed() > Duration::from_secs(20) { last = Instant::now(); let (r, h) = rss_kb(); eprintln!("  replay: slot {slot_now} txs {n_tx} trades {n_ev} | rss {:.0} MB (peak {:.0} MB) | {:.0} s", r as f64 / 1024.0, h as f64 / 1024.0, t0.elapsed().as_secs_f64()); }
        }
        let _ = ch.wait();
        mh2.drop_cmds();
    }
    mh2.tick(slot_now);
    let l = mh2.status();
    let (rss, hwm) = rss_kb();
    let mut re = serde_json::json!({"ev": "run_end", "t": arbx::feeds::clock::now_ns(), "mh2_only": true, "replay": dir, "stop_why": "replay_end", "txs": n_tx, "trades": n_ev, "slot": slot_now, "rss_kb": rss, "rss_peak_kb": hwm,
        "seconds": t0.elapsed().as_secs_f64()});
    if let Some(j) = mh2.finish() { re["mh2"] = j; }
    if let Some(j) = mh2.finish3() { re["mh3"] = j; }
    log.w(re);
    eprintln!("{l}");
    eprintln!("MH2-ONLY REPLAY done: {n_tx} txs, {n_ev} trades, {:.0} s | resident memory now {:.1} MB, PEAK {:.1} MB", t0.elapsed().as_secs_f64(), rss as f64 / 1024.0, hwm as f64 / 1024.0);
    Ok(())
}
