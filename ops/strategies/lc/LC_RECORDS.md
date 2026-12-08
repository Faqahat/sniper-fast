# dip71 LEADCOPY (LC1) — the records and lines (engine `ps71_lc.rs`, pure `src/lc.rs`)

Every record is one JSON line in the run's journal. Amounts: lamports unless the key says SOL (`sol`, `vsol`, `paper.*`: SOL). Nothing below
exists unless the ledger control file has `"leadcopy": "log"` or `"live"` (absent / `"off"` = dip70a byte for byte).

## Keys (ledger control file; a refused value keeps the old one; a first-read "live" is HELD at log)
`leadcopy` off|log|live · `lc_tables` path (/root/dip/lc_tables.json) · `lc_window` 20 · `lc_k` 12 · `lc_exit` 25 · `lc_size` 0.1 ·
`lc_max_windows` 3 · `lc_max_up` 0.9 · `lc_after` 2 · `lc_max_age` 0 (off) · `lc_program` CYBERjpcr.. · `lc_max_fills` 150 · `lc_fee_cap` 0.3 ·
`lc_loss_cap` 0.15 · `lc_stop_mean` -2 · `lc_stop_after` 60 · `lc_stop_tx` 60 · `lc_stop_hours` 2 · `lc_note` (free text) · `send_lc` /
`send_lc_ab` (dip63 send profile; absent = base = T2's path).
- `presend_live_ledger_mode {ok, dip71: {leadcopy: {...}}, was: {...}, path}` + line `PRESEND LIVE LEDGER MODES dip71: <changes> | <meaning>`;
  a refusal `{ok: false, key, err}` + `... "<key>" REFUSED (<why>): the old value stays`; the hold `{ok: false, key: "leadcopy", err: "held"}`.

## Tables
- `lc_tables {ok: true, path, leaders: [wallet..], precursors: N, meta: {built, days, first_day, last_day, rule, leaders_source, leaders_evidence, rows_sha256, version}}`
  + line `  LEADCOPY TABLES loaded: 6 leaders (CyaE1Vxv ..), 133 precursors, built .., 12 days (path)`.
- refused: `lc_tables {ok: false, err, in_use}` + `  LEADCOPY TABLES NOT loaded (<err>): the old ones stay` (or `LEADCOPY waits (nothing arms without tables)`).

## Log (and live): the would-window
- `presend_lc_would_arm {name: "LEADCOPY", mode, sid, mint, precursor, prec: {n, hits, prec, value}, buy: {slot, idx, j, sol, tok, vsol},
  lo, hi, age, leaders, leader_wallets, floor_raw, after, exit, w (live window id | null), not_armed (why a live window did not arm | null),
  lim_x, k, size, drop (= -lc_max_up), t}` + line `  LC WOULD ARM s<sid> <mint> | precursor <8> bought .. SOL at slot .. (age ..) | slots lo..hi | vSOL ..`
  (`not_armed`: held, guard_verifying, guard_not_live, stopped, breaker, pause_window, blocked_position, blocked_ata_open,
  reactive_position, lc_max_windows, no_launch_accounts / legacy_create / ...).
- `presend_lc_skip {why, mint, precursor, slot, idx, sol, vsol, t, +}`: `lc_one_trip` (+trip_slot), `lc_age` (+age), `lc_leader_holds`
  (+leader {wallet, tok, src: book | trades}), `lc_blocked_armed` (+armed {w, kind}). A precursor's buy on a token the detector does not
  follow (Mayhem, created before the run, non-standard curve) or at >= 100 vSOL is only counted (`not_followed` in lc_status).
- `presend_lc_window_end {name, mode, sid, w, mint, precursors: [[wallet, slot, idx]..], lo, hi, arm_slot, end: {why, slot}, live_end,
  leader_bought, leader: {wallet, slot, idx, j, sol, tok, vsol_post, first_buy, slots_into_window, slots_after_arm} | null,
  would_fill: {k: 27, slot, idx, vsol, x_pre_leader, exit_slot} | null, paper: {size: 1.0, ours, grid: {k1, k5, k9, k27, k60}, at_size:
  {size, ours}, bill, armed_slots, tries, net_ours, net_at_size}, exit, overlap, live_fill, t}`
  `end.why`: leader_bought (the would-fill), expired, leader_before_window, superseded (T2 / RA / wide armed on the token), gone, live_end.
  The paper = the study's sim.backrun (`src/lc.rs`): a buy landing k tx behind the leader's buy in its slot (the state before (slot, idx + k)),
  "ours" = the mean over our 367 measured T2 / RA landings (r124-r126), sold at the end of slot fill + `exit` with our SOL in the curve,
  pump 1.25 % a side, 0.0015 SOL per round trip; bill = lc_k x 10,500 lamports per armed slot (lo .. the leader's slot or the last slot).

## Status (every 60 s)
`lc_status {name, mode, held, budget, budget_what, guard (null | verifying | live | refused: ..), tables {leaders, precursors, built, days},
prec_buys, not_followed, would_arms, merged, skips, blocked, open, ended, ends, leader_in, would_fills, armed_slots, bill, paper {size 1,
ours, k27, net}, paper_at_size {size, ours, net}, days {MM-DD: {ended, fills, net}}, stage0 {arms_per_day, arms_ok, leader_share,
share_ok, paper_msol_per_fill, paper_ok, would_fills, net_sol, model_msol 98.4, model_share 0.139, model_arms_per_day 155.6}, live {arms,
open, not_armed, tries, lands, failed, guard_aborts, fee_failed, fee_today, fills, exits, closed, unsold, realized, realized_n,
superseded}, keys, t}` + line
`LC status: LOG | tables 6 leaders 133 precursors | precursor buys .. | would-arms .. (../day) merged .. skips .. | ended ..: leader bought .. (..%) | would-fills .. paper +.. SOL at 1 SOL (+.. mSOL/fill) bill .. net +.. (+.. at 0.10) | STAGE-0 arms/day .. [ok|no] leader in window ..% [ok|no] paper +.. of 49.2 mSOL/fill n .. [ok|no|wait]`
(+ ` | LIVE arms .. open .. tries .. lands .. failed .. (guard ..) fees .. SOL (today ..) fills .. realized ..` once live).
The engine's status line gets ` | LC LOG: would-arms .. ended .. would-fills .. live arms .. fills ..`; run_end gets `dip71_lc {...}`; the
filter state gets `dip71_lc` (the keys).

## Live
- going live: line `  LEADCOPY: going live: checking the guard CYBER.. for our wallet by simulation (nothing sent) ...`, then
  `lc_live {ok: true, what, program}` + `  LEADCOPY LIVE: ...` or `lc_live {ok: false, err}` + `  LEADCOPY live REFUSED: ... stays LOG`.
- `presend_live_arm {kind: "lc", w, mint, en_slot, k, spend, drop (-lc_max_up), lim0, arm_slot, dry, lc: {sid, precursor, lo, hi, exit, after,
  leaders: [..], floor_raw, max_viol, program}}` + line `  LC ARM w<id> (s<sid>) <mint> | ...`.
- `presend_attempt {kind: "lc", lc: {name, leaders, n_floors, floor_tokens 1, max_viol, up, bytes}, ...}` (both send paths). A try that cannot
  carry every leader floor is not sent (skip `lc_guard_size`).
- `presend_attempt_land {kind: "lc", res: ok | guard_abort (guard_abort {kind: "floors", ..} = no leader held) | deadline | ...}`.
- `presend_live_fill {kind: "lc", spend, lc: {name, sid, precursor, lo, hi, leader {wallet, slot, idx, sol, first_buy}, tx_behind (txs between
  the leader's buy and ours), trig {slot, idx, src: "arm"}, slots_after_leader, lim, fee, tip, path, spend, exit}}` + `PRESEND LIVE FILL .. [lc]`.
- `presend_live_disarm {kind: "lc", why (filled | expired | lc_after | superseded | leader_before_window | lc_mode | lc_budget | lc_stop), lc {sid, ..}}`.
- `presend_live_exit {kind: "lc", why: "time-limit", slots_held}` (lc_exit slots after the fill; no take-profit / stop-loss),
  `presend_live_sell_land` / `presend_live_close` / `presend_live_late_fill` / `presend_live_realized` `{kind: "lc"}` (realized: `wd` ("lc", "lc", {sid, spend, exit})).
- budgets / stops: `lc_budget {why: lc_max_fills | lc_fee_cap | lc_loss_cap | lc_stop_mean | lc_stop_landing, what, stage1_stop, fills}` +
  `presend_live_ledger_mode {dip71: {leadcopy: {leadcopy: "log"}}, budget}` + line `  LC BUDGET REACHED (..)` / `  LC STOP (..)`; Telegram
  warning `dip_lc_budget`. Back to LOG, held until "leadcopy" is written again ("log", then "live").

## Paper (dip70 PAPER, "paper": "on")
`PaperArm "lc"` (name LEADCOPY): exit TimerSlots 25 (sell set shifted 24 slots), no TP / SL, asserts [lc_leader_floors, own_balance, slot],
dry sender k 12 / deadline + 1 / 0.1 SOL / limit Drop(-0.9) (= 1.9x the signing price), caps 150 fills / 1 position / 3 windows / 0.3 SOL
fees / 0.15 SOL loss, landing borrowed. Log windows: `presend_lc_would_arm` (w null) opens [lo, hi]; `presend_lc_window_end` closes it at
the leader's slot + lc_after (or its last slot; a leader before the window = no try). try_valid = a leader holds >= floor_raw at the
landing (its trades of the mint on the feed). Live windows: their own tries, the same assert from the arm record's `lc.leaders`.
`paper_window {arm: "lc", name: "LEADCOPY", guard: "lc_leader_floors", ...}`; `paper_status.arms[]` lists LEADCOPY in the common shape.
