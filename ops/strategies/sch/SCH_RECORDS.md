# dip69 SCH — the engine's journal records and lines (input for the monitor builds)

SCH = the "scheduled dumper" pre-send arm. Hot key "sch": off | log | live in the ledger control file. Absent / off = nothing at all
(no record, no line, no status part). LOG = would-arms + would-windows with a paper P&L, nothing sent. LIVE = real pre-send windows on
the T2 path, every live record tagged "kind": "sch". Engine source: /home/it/sniper-dip69/src/bin/snipe_engine/ps69_sch.rs (read it for
exact field names); tests with example records: /home/it/sniper-dip69/src/bin/snipe_engine/dip69_sch_tests.rs.
Lamports for pnl/fee/spend fields unless the field says SOL (paper fields are SOL floats).

## Records (journal .jsonl, one JSON per line, "ev" = the record type)
- presend_live_ledger_mode {ok: true, dip69: {sch: {state}}, was: {dip69: {sch: {state}}}, path} — a key change. Refusal: {ok: false, key, err,
  dip69: true, path}. HELD (first read said live): {ok: false, key: "sch", err: "held", kept: "log"}. Budget back to log: {ok: true,
  dip69: {sch: {sch: "log"}}, was: {dip69: {sch: {sch: "live"}}}, budget: WHY}. state = {sch: mode, sch_ledger, sch_size (SOL), sch_k, sch_n_min, ...}
- sch_ledger {ok: true, path, wallets, pass_rule, built, days, first_day, last_day, rule, rows_sha256} | {ok: false, err, in_use}
- presend_sch_skip {name: "SCH", mint, wallet, role (creator|insider|normal), why, cross: {slot, idx, j, bag_pct, sig}, ledger: [n, q25, q50, q75, never],
  a, e, check_slot, gates: {bag_pct, bag_kept, vsol, bots, buyers, blocklist}, armed?: {w, kind}, t}
  why ∈ sch_gone, sch_bag, sch_curve, sch_bots_unavailable, sch_bots, sch_buyers, sch_blocklist, sch_dedupe, sch_blocked_armed
- presend_sch_would_arm {name, mode (log|live), sid, mint, wallet, role, cross, ledger, a, e, check_slot, arm_slot, gates, t2_gates, w (live window id | null),
  not_armed (null | stopped | breaker | pause_window | blocked_position | blocked_ata_open | reactive_position | no_launch_accounts | ...), lim0, t}
- presend_sch_window_end {name, mode, sid, w (live id | null), mint, wallet, role, cross_slot, a, e, arm_slot, ledger,
  end: {why: w_sold|quiet|expired|superseded|gone|live_end, slot}, live_end (the live disarm reason | null), others, quiet_stop,
  w_sell: {slot, idx, tok, pct_supply, pct_bag, sol (SOL), slots_after_cross, in_window} | null   (W's first sell after the arm),
  w_sold_in_window (bool), w_d50: {...same...} | null (W's first >= 50%-of-bag sell since its crossing), w_d50_in_window (bool: THE stage-0 metric),
  w_first_sell, would_fill: {slot, idx, j, p, ref, lim, drop_pct, trader, by_w, buy, sol, tok, vsol, sig} | null,
  paper: {size (SOL), gross (SOL | null), net (SOL | null: gross - tip - 2 tx - failed tries), bill (SOL), slots, tries, exit_slot, hold, why, pmin, untradeable},
  paper_t2: {same at the run's T2 size}, overlap (kind of another window on the token | null), t2_gates, gates, crowdexit, live_fill, t}
  A window without a would-fill: paper.gross = 0, paper.net = -bill (the failed tries only). "would-fills" = windows with would_fill != null.
- sch_status (every 60 s) {name, mode, held, budget, budget_what, ledger: {...}, crossings, ledger_crossings, cands, pending, would_arms, would_role{},
  skips{why: n}, blocked{kind: n}, open, ended, ends{why: n}, w_d50_in, w_sold_in, would_fills, paper: {net (SOL), n, size}, paper_t2: {net, n},
  days: {"MM-DD": {ended, fills, net, net_t2}}, stage0: {arms_per_day, arms_ok, w_in_window, w_in_ok, paper_msol_per_fill_t2, paper_ok, would_fills, model_msol},
  live: {arms, open, not_armed{}, tries, lands, failed, fee_failed (lamports), fee_today, fills, exits{}, closed, unsold, realized (lamports), realized_n, superseded},
  keys: {sch_size (SOL), sch_k, sch_max_fills, sch_fee_cap (SOL/day), sch_loss_cap (SOL), sch_stop_mean, sch_stop_after, sch_stop_tx, sch_stop_hours, ...}, t}
- sch_budget {name, why (sch_max_fills|sch_fee_cap|sch_loss_cap|sch_stop_mean|sch_stop_landing), what, stage1_stop (bool), fills, t}
- LIVE records (the usual pre-send records, tagged "kind": "sch"; they count in the run's NET exactly like T2's):
  presend_live_arm {kind: "sch", w, mint, en_slot, k, spend, drop, lim0, dry, sch: {sid, wallet, role, cross_slot, a, e, ledger}, t}
  presend_attempt {kind: "sch", ...as T2}, presend_attempt_land {kind: "sch", ...as T2: res, fee}
  presend_live_fill {kind: "sch", spend, sch: {name, sid, wallet, cross_slot, a, e, slots_into_window, tx_behind, trig, w_sold_before, lim, fee, tip, path, spend}, ...as T2}
  presend_live_disarm {kind: "sch", sch: {sid, wallet, cross_slot, a, e, others}, why, ...}
  presend_live_exit / presend_live_sell_land / presend_live_close / presend_live_late_fill {kind: "sch", ...as T2}
  presend_live_realized {kind: "sch", sch: {sid, spend}, pnl, ...as T2}
- run_end: "dip69_sch": {name, mode, held, budget, keys, ledger, crossings, would_arms, skips, ended, w_d50_in, would_fills, paper_net [sch size, T2 size],
  paper_n, stage0: {...}, live_arms, tries, lands, failed, fee_failed, fills, exits, closed, realized, realized_n, superseded, ...}

## Lines (the engine's .log)
- "SCH status: LOG | ledger N wallets | crossings N ledger N | would-arms N (X/day) skips bag N curve N ... | ended N: W's >=50% sell in window N (P%), W sold
  after arm in window N | would-fills N paper +S SOL at 0.10 (+S at T2 size, +M mSOL/fill) | STAGE-0 arms/day X [ok|no] W in window P% [ok|no] paper +M of
  12.4 mSOL/fill n N [ok|no|wait]" + (live) " | LIVE arms .. open .. tries .. lands .. failed .. fees .. SOL (today ..) fills .. realized .. SOL (.. known)"
- "  SCH WOULD ARM s<sid> <mint> | <role> <wallet8> crossed X% at slot S | clock n.. q25/q50/q75 -> slots a..e | vSOL .. bots .. buyers .. bag kept ..%"
- "  SCH ARM w<id> (s<sid>) <mint> | ..." (live), "  SCH QUIET STOP w<id> ...", "  SCH LEDGER loaded: ...", "  SCH LEDGER NOT loaded (...)"
- "  SCH BUDGET REACHED (<why>: <what>): back to LOG ...", "  SCH STAGE-1 STOP (<why>: <what>): back to LOG ..."
- "  PRESEND LIVE LEDGER MODES dip69: ..." (key changes / refusals / HELD)
- the 60 s status line gets " | SCH LOG: would-arms N ended N would-fills N live arms N fills N" (or LIVE)
- PRESEND LIVE FILL / EXIT / CLOSED / REALIZED lines of an SCH position end with " [sch]"

## Stage-0 pass lines (log, 2-3 days; the SPEC): would-arms ~300-400/day; W's >= 50% sell inside [a, e] >= 55% (paper 70%); paper >= 50% of the
model (24.8 mSOL/fill at T2 size -> >= 12.4) and positive over >= 150 would-fills.
Stage 1 (live probe 0.1 SOL x ~150 fills): budgets 0.15 SOL realized loss (run), 0.3 SOL failed-try fees per PKT day, 150 fills; stops mean (realized -
failed-try fees)/fill < -2 mSOL after 60 fills; median tx_behind > 110 over the last 2 h.
