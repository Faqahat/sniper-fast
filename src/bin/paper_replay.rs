//! dip70 PAPER — `paper_replay`: the one paper offline, for studies (it replaces PAPER2, the window models and every CAL / psome /
//! fol0.8 / strict haircut). Read-only on its inputs; it never builds or sends a transaction, no RPC, no keys.
//!
//!   paper_replay journal --journal J.jsonl --model M.json (--tape T.ptape | --tapes /data/tapes/collect [--tape-out T.ptape]) [--out O.jsonl]
//!                        [--md S.md] [--include-dry] [--no-budgets (dip70a: log arms' run budgets off, a diagnostic)]
//!       A RUN'S OWN DECISIONS: every window of every arm the journal recorded -> the engine's paper code (paper_online: live windows on
//!       their own tries, log arms' would-windows on the DRY SENDER with the arms' live caps / one-position rules) -> paper_window /
//!       paper_pair records + the per-arm status (the engine's common shape). The tape: a PTAPE1 cache, or extracted from the recorder's
//!       tapes for the run's mints (the slot ranges of its windows - 400 / + 260).
//!   paper_replay engine --in DAY.schr1 --ctl CTL.json --out O.jsonl [--engine PATH] [--ours B58] [-- extra engine flags]
//!       THE ENGINE'S DECISION CODE ON A TAPE DAY: runs `snipe_engine --paper-replay` (no sender thread, no send path, no RPC: the test
//!       probe's PsLive) over a recorder day in chain order (ops/strategies/sch/parity/mk_replay_input.py from extract2's trades.bin),
//!       every arm as the control file says (log: their would-windows; T2 / RA: their windows without a sender = the dry sender), paper on.

use arbx::paper_model::Model;
use arbx::paper_online::{FeedTrade, Online, OnlineCfg};
use arbx::paper_tape::{self, Tape};
use arbx::paper_win::{self as pw, Run};
use std::collections::HashMap;
use std::io::Write;

fn arg(a: &[String], k: &str) -> Option<String> { a.iter().position(|x| x == k).and_then(|i| a.get(i + 1).cloned()) }
fn need(a: &[String], k: &str) -> String { arg(a, k).unwrap_or_else(|| { eprintln!("paper_replay: {k} is required"); std::process::exit(2) }) }

/// the records the replay reads: the assembler's + the log arms' would-window records (the engine's paper tee: ps70_paper::wanted)
pub fn evs() -> Vec<&'static str> {
    let mut v: Vec<&'static str> = pw::EVS.to_vec();
    v.extend(["presend_live_mh1", "presend_live_wf1_trig", "presend_live_bt_win", "presend_sch_would_arm", "lr1_decision", "gd_arm", "gd_trigger"]);
    // dip70a: MC1 / PF1 / PF2 (the ledger-mode records carry the run's keys; send_profiles the lean_only profiles)
    v.extend(["mc1_arm", "mc1_window_end", "mc1_paper", "pf1_decision", "presend_live_ledger_mode", "send_profiles", "gd_grad", "gd_paper"]);
    // dip71 LEADCOPY: its would-window and its end
    v.extend(["presend_lc_would_arm", "presend_lc_window_end"]);
    for k in ["predl7", "pd7v4", "pd7v6", "devx", "split", "hm1"] {
        v.push(Box::leak(format!("presend_live_{k}_arm").into_boxed_str()));
        v.push(Box::leak(format!("presend_live_{k}_result").into_boxed_str()));
    }
    v
}

fn main() {
    let a: Vec<String> = std::env::args().collect();
    match a.get(1).map(|s| s.as_str()) {
        Some("journal") => journal(&a),
        Some("engine") => engine(&a),
        _ => { eprintln!("usage: paper_replay journal|engine ... (see the file's header)"); std::process::exit(2) }
    }
}

fn journal(a: &[String]) {
    let model = Model::load(&need(a, "--model")).unwrap_or_else(|e| { eprintln!("paper_replay: model REFUSED: {e}"); std::process::exit(1) });
    eprintln!("model {} sha256 {}", model.version, model.sha256);
    let t0 = std::time::Instant::now();
    let jp = need(a, "--journal");
    let ev = evs();
    let recs = pw::read_journal(&jp, &ev).unwrap_or_else(|e| { eprintln!("{e}"); std::process::exit(1) });
    let run = Run::from_records(&recs);
    if run.run_starts > 1 { eprintln!("note: {} sessions in the journal; window ids restart per session: replay one session per file for exact pairing", run.run_starts); }
    let mut tape = match arg(a, "--tape") {
        Some(p) => Tape::read(&p).unwrap_or_else(|e| { eprintln!("{e}"); std::process::exit(1) }),
        None => {
            // the windows' mints and slot ranges (- 400 / + 260 slots, the study's x2_tape ranges)
            let mut win: HashMap<String, (u64, u64)> = HashMap::new();
            for (_, v) in &recs {
                // (dip70a: a PF1 decision that is not a would-arm opens no window: its mint is not needed)
                if v.get("ev").and_then(|x| x.as_str()) == Some("pf1_decision") && v.get("would_arm").and_then(|x| x.as_bool()) != Some(true) { continue; }
                let (Some(m), Some(s)) = (v.get("mint").and_then(|x| x.as_str()), ["slot", "arm_slot", "first_slot", "en_slot", "last_slot", "lo", "fire_slot"].iter().find_map(|k| v.get(*k).and_then(|x| x.as_u64()))) else { continue };
                let e = win.entry(m.to_string()).or_insert((s, s));
                e.0 = e.0.min(s); e.1 = e.1.max(s);
                // dip70a: an MC1 window's last slot; a PF1 decision's window cap (create + 200 at most)
                if let Some(h) = v.get("hi").and_then(|x| x.as_u64()) { e.1 = e.1.max(h); }
                if v.get("ev").and_then(|x| x.as_str()) == Some("pf1_decision") { e.1 = e.1.max(s + 200); }
            }
            for v in win.values_mut() { v.0 = v.0.saturating_sub(400); v.1 += 260; }
            let root = arg(a, "--tapes").unwrap_or_else(|| "/data/tapes/collect".into());
            let scratch = arg(a, "--scratch").unwrap_or_else(|| ".".into());
            eprintln!("extracting {} mints from {root} ...", win.len());
            // dip70a: GD's graduations' mints also get their PumpSwap pool trades (GD-P)
            let pools: std::collections::HashSet<String> = recs.iter().filter(|(_, v)| v.get("ev").and_then(|x| x.as_str()) == Some("gd_grad")).filter_map(|(_, v)| v.get("mint").and_then(|x| x.as_str()).map(String::from)).collect();
            let t = paper_tape::extract2(&root, &win, &pools, &scratch, &mut |l| eprintln!("  {l}")).unwrap_or_else(|e| { eprintln!("{e}"); std::process::exit(1) });
            if let Some(o) = arg(a, "--tape-out") { t.write(&o).unwrap(); eprintln!("tape cache -> {o}"); }
            t
        }
    };
    let ours = run.ours(&tape);
    tape.set_ours(&ours);
    eprintln!("{} records, {} windows (live), tape {} mints / {} rows, ours {:?} ({:.1} s)", recs.len(), run.wins.len(), tape.by.len(), tape.rows(), ours, t0.elapsed().as_secs_f64());
    let mut o = Online::new(OnlineCfg { ours: ours.iter().cloned().collect(), include_dry_tries: a.iter().any(|x| x == "--include-dry"), keep_slots: u64::MAX / 4, lane_keep_ns: u64::MAX,
        synth_clock: true, no_budgets: a.iter().any(|x| x == "--no-budgets"), ..Default::default() });
    let t1 = std::time::Instant::now();
    for (mint, d) in &tape.by {
        for k in 0..d.len() {
            o.push_trade(d.s[k], d.i[k] as u64, d.j[k], 0, &FeedTrade { mint: mint.clone(), buy: d.buy[k], sol: d.sol[k], tok: d.tok[k], user: tape.keys[d.user[k] as usize].clone(), vs: d.vs[k], vt: d.vt[k] });
        }
    }
    o.finish_tape();
    for (_, v) in &recs { o.on_rec(v); }
    let set = o.poll(&model, true);
    let el = t1.elapsed().as_secs_f64();
    let (arms, parts, _) = o.status(&model);
    if let Some(p) = arg(a, "--out") {
        let mut f = std::io::BufWriter::new(std::fs::File::create(&p).unwrap());
        for s in &set { writeln!(f, "{}", s.rec).unwrap(); }
        writeln!(f, "{}", serde_json::json!({"ev": "paper_status", "model": model.version, "sha": model.sha12, "arms": arms, "src": jp})).unwrap();
    }
    let mut md = format!("## paper_replay `{}` ({}) on {jp}\n\n{} windows settled, {} pairs; {:.1} s for {} trades + {} records\n\n| arm | mode | windows | would-fills / paper fills | live fills | paper ◎ ± σ | live ◎ | capped | trust |\n|---|---|---|---|---|---|---|---|---|\n",
        model.version, model.sha12, set.iter().filter(|s| s.rec["ev"] == "paper_window").count(), set.iter().filter(|s| s.rec["ev"] == "paper_pair").count(), el, o.n_trades, o.n_recs);
    for x in &arms {
        let f = |k: &str| x.get(k).and_then(|v| v.as_f64());
        md += &format!("| {} | {} | {} | {} | {} | {} | {} | {} | {} |\n", x["name"].as_str().unwrap_or("?"), x["mode"].as_str().unwrap_or("?"), x["windows"],
            if x["mode"] == "log" { format!("{:.1}", f("would_fills").unwrap_or(0.0)) } else { format!("{:.1}", f("paper_fills").unwrap_or(0.0)) }, x["fills"],
            match (f("paper_sol"), f("sigma_sol")) { (Some(p), Some(s)) => format!("{p:+.3} ± {s:.3}"), _ => x["why"].as_str().map(|w| format!("unsupported: {w}")).unwrap_or_else(|| "-".into()) },
            f("live_sol").map(|l| format!("{l:+.3}")).unwrap_or_else(|| "-".into()), x["capped"], x["trust"].as_str().unwrap_or("?"));
    }
    md += &format!("\nPAPER status: {}\n", parts.join(" | "));
    print!("{md}");
    if let Some(p) = arg(a, "--md") { std::fs::write(p, md).unwrap(); }
}

fn engine(a: &[String]) {
    let exe = arg(a, "--engine").unwrap_or_else(|| {
        let me = std::env::current_exe().unwrap();
        me.parent().unwrap().join("snipe_engine").display().to_string()
    });
    let mut c = std::process::Command::new(&exe);
    c.arg("--paper-replay").arg(need(a, "--in")).arg("--paper-replay-ctl").arg(need(a, "--ctl")).arg("--paper-replay-out").arg(need(a, "--out"));
    if let Some(o) = arg(a, "--ours") { c.arg("--paper-replay-ours").arg(o); }
    if let Some(i) = a.iter().position(|x| x == "--") { c.arg("--paper-replay-flags").arg(a[i + 1..].join(" ")); }
    eprintln!("paper_replay engine: {exe} --paper-replay ...");
    let st = c.status().unwrap_or_else(|e| { eprintln!("{exe}: {e}"); std::process::exit(1) });
    std::process::exit(st.code().unwrap_or(1));
}
