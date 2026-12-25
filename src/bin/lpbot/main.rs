// =====================================================================================================================
// LPBOT: provider deposits in the side pools a coin's operator opens by hand (base = wSOL, quote = his own pump.fun coin).
// Its own program with its own wallet; it shares the library of the engine and changes nothing of it.
//   lpbot watch --tape RUN_DIR [--journal F] [--threads N] [--a SOL]        replay of one recorded day, no network
//       more: --bags FILE (coin -> equal bag), --fall X, --px-gap X, --dump X, --lag-in N, --lag-out N; tapes only: --quiet N, --clock-gap N, --old-slots N (a coin counts as old after N slots)
//   lpbot watch --lines FILE   [--journal F] [--as-live]                     the same from a small extract; --as-live: as the live watcher keeps it
//   lpbot watch --feed lpbot.toml --out DIR [--secs N]                       the live feed: journal.jsonl + status.txt in DIR
//       more: --allow-old-coins: older coins are entered like any other (default: only on paper)
//   lpbot live --config lpbot.toml --out DIR --start-live --max-sol SOL [--new-test]   REAL MONEY: only the owner starts this (START.md)
//   lpbot check --config lpbot.toml [--out DIR]   everything that can be checked before a start, and whether a deposit is open. No key, sends nothing
//   lpbot sell-coins --config lpbot.toml [--out DIR]   coins that came out of a side pool and were not sold (broken or new ledger): shows the price, asks, sells
//   lpbot send-back --config lpbot.toml --to ADDRESS   after the test: everything in the wallet but the fee, to one address of the owner's
//   lpbot --version                      the commit it was built from
//   lpbot lanes --config lpbot.toml      the senders, how many copies go out, what a failed and a landed exit cost
//   lpbot report DIR                     the test's pass marks in plain words
//   lpbot pool --config lpbot.toml POOL  what the chain says about one side pool
//   lpbot extract --tape RUN_DIR --pools FILE --out FILE                     that extract
// WATCH never sends anything and never sees a wallet. Design: sniper-handoff/lpbot/DESIGN.md
// =====================================================================================================================
mod bot;
mod desk;
mod eyes;
mod ev;
mod facts;
mod feed;
mod guard;
mod ix;
mod live;
mod node;
mod pen;
mod plan;
mod record;
mod rule;
mod tape;
mod util;
mod watch;

pub use util::{pkt, Args};

use anyhow::{bail, Result};
use serde_json::Value;
use std::io::Write;
use std::path::PathBuf;
use std::sync::Arc;

pub fn cfg(a: &Args) -> Result<eyes::Cfg> {
    let d = eyes::Cfg::default();
    Ok(eyes::Cfg { a: a.num("--a", d.a)?, lag_in: a.num("--lag-in", d.lag_in)?, lag_out: a.num("--lag-out", d.lag_out)?, px_gap: a.num("--px-gap", d.px_gap)?, dump: a.num("--dump", d.dump)?, fall: a.num("--fall", d.fall)?, quiet: a.num("--quiet", d.quiet)?, clock_gap: a.num("--clock-gap", d.clock_gap)?, old: a.num("--old-slots", d.old)?, allow_old: a.has("--allow-old-coins"), ..d })
}

/// the options that loosen the frozen rule are for tapes only
fn frozen(k: eyes::Cfg) -> eyes::Cfg { let d = eyes::Cfg::default(); eyes::Cfg { quiet: d.quiet, clock_gap: d.clock_gap, old: d.old, ..k } }
fn watch_tape(a: &Args) -> Result<()> {
    // --as-live: keep and write only what the live watcher does (no hindsight lines, short memory)
    let k = eyes::Cfg { hindsight: !a.has("--as-live"), ..cfg(a)? };
    let mut core = eyes::Core::new(k);
    // the operators' equal bags, coin -> raw amount (live they are read from the chain)
    if let Some(p) = a.get("--bags") { let v: std::collections::HashMap<String, u64> = serde_json::from_str(&std::fs::read_to_string(p)?)?; for (c, b) in v { if let Some(c) = bs58::decode(c).into_vec().ok().and_then(|c| c.try_into().ok()) { core.bags.insert(c, b); } } }
    let mut out: Box<dyn Write> = match a.get("--journal") { Some(p) => Box::new(std::io::BufWriter::new(std::fs::File::create(p)?)), None => Box::new(std::io::stdout()) };
    let fl: Vec<PathBuf> = match (a.get("--tape"), a.get("--lines")) { (Some(d), None) => tape::files(std::path::Path::new(&d)), (None, Some(f)) => vec![f.into()], _ => bail!("one of --tape RUN_DIR / --lines FILE") };
    if fl.is_empty() { bail!("no tape files there"); }
    let t0 = std::time::Instant::now();
    let (mut st, mut err) = (tape::St::default(), None);
    tape::run(fl, a.num("--threads", 4)?, None, |_, v, _, s| {
        st.files += s.files; st.lines += s.lines; st.kept += s.kept; st.bad += s.bad;
        for t in v {
            let top = core.top;
            core.on_tx(t);
            // a slot is over when one 40 slots later is on the tape (the tape's lines are in block order but for a few)
            if core.top > top { core.close_to(core.top.saturating_sub(40)); }
            core.now.clear();
        }
        for x in std::mem::take(&mut core.out) { if let Err(e) = write_line(&mut out, x) { err = Some(e); } }
    });
    core.finish();
    for x in std::mem::take(&mut core.out) { write_line(&mut out, x)?; }
    out.flush()?;
    if let Some(e) = err { return Err(e); }
    if a.has("--as-live") { eprintln!("memory at the end: {}", std::fs::read_to_string("/proc/self/status").unwrap_or_default().lines().find(|l| l.starts_with("VmHWM")).unwrap_or("?")); }
    eprintln!("{} files, {} lines, {} PumpSwap transactions, {} unreadable; {:?}; {:.0} s", st.files, st.lines, st.kept, st.bad, core.n, t0.elapsed().as_secs_f64());
    Ok(())
}
fn write_line(o: &mut dyn Write, v: Value) -> Result<()> { serde_json::to_writer(&mut *o, &v)?; o.write_all(b"\n")?; Ok(()) }

/// the lines of the transactions that touch the listed pools, and every creation / deposit / withdrawal
fn extract(a: &Args) -> Result<()> {
    let want: rustc_hash::FxHashSet<arbx::tx::Pk> = std::fs::read_to_string(a.need("--pools")?)?.split_whitespace().filter_map(|s| bs58::decode(s).into_vec().ok()?.try_into().ok()).collect();
    let mut o = std::io::BufWriter::new(std::fs::File::create(a.need("--out")?)?);
    let keep = Arc::new(move |t: &ev::Tx| t.evs.iter().any(|e| match e { ev::E::Trade(t, _) => want.contains(&t.pool), _ => true }));
    let mut st = tape::St::default();
    tape::run(tape::files(std::path::Path::new(&a.need("--tape")?)), a.num("--threads", 4)?, Some(keep), |_, _, raw, s| { st.lines += s.lines; st.kept += s.kept; st.bad += s.bad; o.write_all(&raw).expect("write"); });
    o.flush()?;
    eprintln!("{st:?}");
    Ok(())
}

fn main() -> Result<()> {
    let a = Args(std::env::args().skip(1).collect());
    match a.0.first().map(String::as_str) {
        Some("watch") if a.get("--feed").is_some() => watch::live(&a.need("--feed")?, &a.need("--out")?, frozen(cfg(&a)?), a.num("--secs", 0)?),
        Some("watch") => watch_tape(&a),
        Some("live") => live::run(&a, frozen(cfg(&a)?)),
        Some("extract") => extract(&a),
        Some("report") => { let d = a.0.get(1).filter(|d| !d.starts_with("--")).cloned().map_or_else(|| a.need("--out"), Ok)?; print!("{}", record::report(std::path::Path::new(&d))?); Ok(()) }
        Some("lanes") => desk::lanes(&a),
        Some("check") => desk::check(&a),
        Some("pool") => desk::pool(&a),
        Some("send-back") => desk::send_back(&a),
        Some("sell-coins") => desk::sell_coins(&a),
        // stamped by the build script (buildinfo.rs)
        Some("--version" | "version") => { println!("lpbot, commit {}{}, {}", env!("ARBX_GIT_COMMIT"), if env!("ARBX_GIT_DIRTY") == "false" { "" } else { " WITH CHANGES THAT ARE IN NO COMMIT" }, env!("ARBX_RUSTC")); Ok(()) }
        _ => bail!("lpbot watch | live | check | lanes | report | pool | sell-coins | send-back | extract | --version (BUILD.md; the head of src/bin/lpbot/main.rs)"),
    }
}
