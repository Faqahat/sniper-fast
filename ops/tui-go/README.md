# REWIND: dipmon v5 + dipview, the live monitor and run explorer for the dip-bot runs (Go)

## dip90 (12-22): dipmon-go-90

Additive on `dipmon-go-89`; a journal without a `bn1_*` / `sr1_*` record, a `"kind": "bn1"` / `"sr1"` record and a `bn1` / `sr1` key
gives the same output as before (`--snapshot --json` byte-identical to 89's on r138, r140 and a copy of r142; `TestD90Absent`,
`TestD90NotesIgnored`, every older test unchanged). Code: `internal/core/d90arm.go` (+ hooks in `d52.go`, `d63.go`, `logrules.go`,
`ui/trades.go`); tests `d90arm_test.go`.

- **The state arms' table** (`d90Specs`): BOUNCER (ticker BN1, kind / key / record prefix `bn1`, JSON section `d90bn1`) and SEER (SR1,
  `sr1`, `d90sr1`). A new arm of the same shape is one more entry: its block, its name in the kind tables and CONTROL STATE, its
  short type in the trades.
- **The block** (after the BT blocks; only when the journal has a record of the arm). Its source is the LAST `<k>_status` record
  (run_end's `dip90_bouncer` part over it after the run's end; the arm's records while there is no status yet): mode (+ live HELD /
  BUDGET), the ledger (wallets, events, good wallets) and its preload, windows opened / open / waiting, NOT ARMED by reason (largest
  first; the skip records' details), window ends by reason, PAPER dumps (all / lag-2 / by the holder, per PKT day), the common
  paper's arm row (`paper_status` arms of kind `<k>`: EXPECTED FILLS = would_fills + paper_fills, PAPER P&L), LIVE (arms, tries,
  landed / failed, fills, failed-try fees, REALIZED, exits) and the budgets (fills used / `<k>_max_fills`, failed-try fees /
  `<k>_fee_cap`, realized vs `<k>_loss_cap`), a cross-check line counted from the file's `"kind": "<k>"` records, the keys, the
  added work p50 / p99 (us per tx / per slot end), ledger saves; a REFUSED line when a key value was refused. A status field outside
  the shared shape (SEER's model / threshold) goes on a "status, more" line as it comes. PAPER is never part of the run total.
- **P&L BY ARM KIND**: a `"kind": "bn1"` window's tries / failed-try fees / fills / realized / rent are the BOUNCER row (the generic
  kind path), never T2's and never the re-arm's; they count in the RUN P&L as every arm's (`TestD90BouncerLive`, `TestD90InRunNet`).
  Trades tables: type `BN1` (phones `BN`); the fill's detail title `BOUNCER FILL`. The older T2 / RA tables (Filters, skips, v5
  fills, dip43 fills): its own lane `BN1` (`laneKind`); the T2-only LOG rules (group at signing, FP strict) never judge its fill.
  SEND PROFILES: its fills / bill / realized are its own rows (`bn1/<profile>`), never `t2/..` or `rearm/..` (the engine sends a state
  arm's window with the re-arm arm's profile: with a profile file its own SEND counters count those tries under `rearm/..`).
- CONTROL STATE: `BOUNCER (key "bn1")`, the changed `bn1_*` keys under their words (`BOUNCER limit (price drop) (key "bn1_limit")`); a
  path key is printed as written. The ledger's notes on other arms' records (`"bn1": {..}` on a T2 / re-arm arm, `"bn1_mult"`) are
  not read.

## dip87 (12-21): dipmon-go-87

Additive on `dipmon-go-74b`; a journal without `mc3_*` records / an `mc3` key, without a twin cell `T` and without the dip87 LC1 keys
gives the same output as before (r138's journal: `--snapshot` text and JSON byte-identical to 74b's; `TestD87MC3Absent`, every older
golden unchanged). Code: `internal/core/d87mc3.go` (+ hooks in `d52.go`), `d80.go` (cell T), `d81.go` (catch keep); tests
`d87mc3_test.go`, `d87_test.go`.

- **MC3 block** (after MC1's; JSON section `d87mc3`): MC1's block for the dip87 arm (MC1 with the retrained scorer, 81 trees): mode /
  hold / budget, preload, thr / tiers, windows per day, PAPER by PKT day, STAGE 0, LIVE arms / tries by tier / landings, fills, REALIZED
  vs paper, budgets (`mc3_*` keys), run_end `dip87_mc3`. Its tries / realized are `"kind": "mc3"`: the kind row MC3 and the RUN P&L
  count them as every arm's (`TestD87MC3InRunNet`). CONTROL STATE: `MC3 (key "mc3")` and the changed `mc3_*` keys (`dip87` records).
- **Twin test** (dip85): the cells table has a `T (B-tip)` row when a T pair closed; the spend line shows `cell T tips A / B` when
  `rtwin_tip_a` / `rtwin_tip_b` is set.
- **LC1** (dip87 keys): a `last valid = target slot + 1` line while `lc1_last_valid_next` is true; a `CATCH KEEP` line while
  `lc1_catch_keep` is true or a window was kept (windows kept past a take-over, ended, tries sent after the keep, leader buys on them
  after the keep and how many were caught; JSON `catch_keep`).

## dip82 (12-18): dipmon-go-74

Additive on `dipmon-go-73`; a journal without `kestrel_*` records / a `kestrel` key gives the same output as before (`TestD82Absent`,
the dip81 journal included). Code: `internal/core/d82.go` (fed from `D52Acc.feed`), tests `internal/core/d82_test.go` + `testdata/golden82`.

- **KESTREL block** (after LC1; JSON section `d82`): the mode (held / the STOPPED ITSELF banner), the model + state load (gap in minutes
  against `kestrel_state_max_age_min`; probe / live REFUSED shown in warn when the state is too old; LOAD FAILED with the reason, e.g. the
  model's sha256), creates scored and picks (per hour, from `kestrel_state`), **LEGS KNOWN** share of the shred picks (the
  `kestrel_legs_unknown` rule), the decision time p50 / p99, the creates not scored (Mayhem / non-SOL / ...), the decisions (would_buy,
  buy, legs_unknown, legs_unreadable, late, blocked_armed, max_open, ...), tries resolved / landed / unseen / **REVERTS** and their fees,
  the results and lanes, fills (median trades behind the create), closed, realized, the paper value by decision, the budgets left, the
  first-shred own-field check at the executed create (dev buy inexact count), refused keys.
- **CONTROL STATE**: `KESTREL (key "kestrel")` and every `kestrel_*` key with its changes and refusals (`presend_live_ledger_mode` `dip82`).
- **P&L BY ARM KIND**: the `KESTREL` row from the generic kind split (`"kind":"kestrel"` on tries / fills / realized); `laneKind("kestrel")`
  = `KESTREL`. **RUN P&L**: KESTREL's failed tries are `presend_attempt_land` records like every arm's (no special case).

## dip81 (12-18): dipmon-go-73

Additive on `dipmon-go-72`; a journal without `lc1_*` records / an `lc1` key gives the same output as before (`TestD81Absent`). Code:
`internal/core/d81.go` (fed from `D52Acc.feed`), tests `internal/core/d81_test.go` + `testdata/golden81`.

- **LC1 block** (after TWIN TEST; JSON section `d81`): the mode (held / the STOPPED ITSELF banner / the on-target WARNING), armed now,
  armed of creates and why not, the lists; tries resolved / landed / unseen and ON TARGET / early / late (overall and per lane: the try's
  landing slot against its target slot), rate drops, the results; the lanes the engine saw a catch try land on; leader events, armed +
  sending, CAUGHT %, tries landed before / after the leader in his slot, the miss reasons; **THE SEAT** histogram 0 / 1 / 2 / 3 / 4+
  (`trades_behind` of the first try landed after the leader, in every sending mode) and the seat 0-1 share (the go / no-go line); fills
  (their seats), closed, wins, realized, failed-try fees, catch fees, the leader-exit counts; the budgets left (the engine's `lc1_state`).
- **CONTROL STATE**: `LC1 (key "lc1")` and every `lc1_*` key with its changes and refusals (`presend_live_ledger_mode` `dip81`).
- **P&L BY ARM KIND**: the `LC1` row comes from the generic kind split (`"kind":"lc1"` on tries / fills / realized); `laneKind("lc1")` =
  `LC1` (an LC1 fill is never a T2 fill in the older tables).
- **RUN P&L**: a landed CATCH try's fee (`lc1_try` with `"catch":true`) is added to the run's failed-try fees and to the LC1 row
  (`Model.jLC1Try`): catch tries have no `presend_attempt_land` record (the engine keeps them in LC1's own book), but their fee is SOL the
  wallet paid. A probe / live try's failed fee is counted once, from its `presend_attempt_land` record, as every arm's.

## dip80 (12-16): dipmon-go-72

- **TWIN TEST** (`d80.go`; absent without an rtwin record / key: an older journal's output unchanged). The reactive LWR3 twin landing
  test (engine key `rtwin` off | log | live; two real buys per accepted LWR3 pick from the test's own wallet): the mode (HELD, STOPPED
  with the stop's reason), the wallet / its nonce accounts / its balance, the SPEND (the budget file's, across runs) against the hard stop
  `rtwin_loss_cap` and the wallet's balance drop, the pairs against the stop-and-read marker `rtwin_stop_pairs`; the plans (would fire,
  fired, why not); the twins landed / landed failed / unseen, the sells (UNSOLD warns); **per cell** (L = A vs B-lanes, F = A vs B-fee,
  P = A vs A): pairs, A / B in a block / unseen, B first (earlier slot, then lower block index; both unseen = dropped), same slot, spill
  A / B, the round trip (the placebo off its 0.35-0.65 band after 20 ordered pairs warns); **per lane**: twin copies sent / in the landed
  variant / in an unseen twin (a lane over 30 % unseen after 20 sends warns: the plan's read check).
- **CONTROL STATE** names every rtwin key (the generic ledger-mode reader).
- Tests: `TestD80Records`, `TestD80Stages`, `TestD80Golden` (testdata/golden80; `-update80` rewrites), `TestD80Absent`. The trades
  ahead per twin are the paper side's: `ops/rtwin/rtwin_ahead.py`.

## dip79 (12-16): dipmon-go-71

- **WIDE GUARD + BUY TABLE** (`d79.go`; absent without a dip79 field / record / key: an older journal's output unchanged).
  CROWDEXIT2 (the engine's second, wider holder set next to CROWDEXIT, key `crowdexit2` off | log | live): the mode (HELD, the guard
  check pending / REFUSED), the set in words (CROWDEXIT's own set / the biggest of a band / the most recent buyers; the thresholds:
  k of all, or k_a of the first n_a), `guard_max_floors`; the fills judged: FLAGGED (would_abort) with their wins, losses and NET,
  the passed ones; landings judged; live tries (floors per try, dropped for the program's cap / size, fills whose try carried the
  wide guard, guard aborts by kind `floors` / `floors_a`, guard checks). THE BUY TABLE (key `buy_alt`): the table's state (reading /
  ON: addresses, taken by index, bytes saved, frozen or not / REFUSED / SWITCHED OFF) and the **landing A/B table** (key `buy_alt_ab`:
  windows with id mod 4 = 2, 3 with the table): tries, landed, unseen, same-slot %, median block index, fills, realized, WITH /
  without the table, from the `"alt"` mark on presend_attempt / presend_attempt_land / presend_live_fill.
- **FILTERS LOG row "CROWDEXIT2 (log)"** (`cx2`): the fills the wide set flagged, scored on their real results (flagged, wins, losses,
  net) as every log row.
- **CONTROL STATE** names every dip79 key with its value and its last changes (the generic ledger-mode reader); `buy_alt` is shown as
  written (an address: not upper-cased). CROWDEXIT's own block no longer takes `crowdexit2`'s hold / refusals for its own.
- Tests: `TestD79Records`, `TestD79Stages`, `TestD79Golden` (testdata/golden79: the block's text and JSON, the filter row, the CONTROL
  lines; `-update79` rewrites), `TestD79Absent`. Build: `OUT=/home/it/sniper-handoff/dip79/dipmon-go-71 sh build.sh` (the vendor
  directory copied from dip78; it is git-ignored).

## dip69 (12-08): dipmon-go-69

- **SCH** (`d69sch.go`, the scheduled-dumper arm, key `sch`; absent without an SCH record / line / key: an older journal's output
  unchanged). LOG / stage 0: mode (HELD, the budget / stage-1 stop in force, the last refused `sch_*` key), the ledger (wallets, pass the
  rule, built, days), crossings / candidates (the engine's status), would-arms (per day, by role, by mode), skips by reason (the armed
  window's kind for `sch_blocked_armed`), would-windows ended by reason, W's >= 50% sell in [a, e] (`w_d50_in_window`, the stage-0
  metric), W sold after the arm in the window, would-fills, PAPER net at the SCH size and at the run's T2 size (mSOL per would-fill vs
  the model's 24.8), PAPER by PKT arm day, the STAGE-0 line (would-arms 300-400 / day, W in window >= 55%, paper >= 12.4 mSOL and
  positive over >= 150 would-fills: ok / no / wait; the engine's `sch_status.stage0` when there, else counted from
  `presend_sch_would_arm` / `presend_sch_window_end`). LIVE (records tagged `"kind": "sch"`, looked at, never consumed): arms / not armed
  by reason, open, ends, tries, landings, failed, fills (tx_behind median, <= 30, later slot, W sold before), W / L, REALIZED, failed-try
  fees (total / today PKT), NET = realized - failed fees, exits, the SCH row of P&L BY ARM KIND (with rent back), the budgets vs the keys
  (150 fills, 0.3 SOL fees / day, 0.15 SOL loss), the STAGE-1 stop lines (mean < -2 mSOL after 60 fills; median tx_behind > 110 over the
  last 2 h), budget / stop events, the last 5 SCH trades; run_end.dip69_sch. The engine's `SCH status:` / `SCH BUDGET REACHED` /
  `SCH STAGE-1 STOP` / `SCH LEDGER` lines stand in when their records are missing; the budget / stop / ledger-refused lines are
  important log lines. Its nested ledger keys {dip69: {sch: {..}}} go into CONTROL STATE as MC1's (`ctlNested`).
- SCH fills count in RUN P&L as every pre-send kind (the generic kind rows; tested with a fill, its realized, rent back and a failed
  try). Kind `sch` is named **SCH** everywhere kinds are listed: P&L BY ARM KIND, the trades' tag (phones `SC`), SEND PROFILES (the
  engine's 13th arm `sch`), the Filters tab (an SCH window's withheld sends: the engine's gate record says "T2", the arm says sch; no
  shadow, no paper), the v5 / dip43 fill lists, the skip rows.
- Build: `OUT=/home/it/sniper-studies/sniper-dip69-build/mon/dipmon-go-69 sh build.sh` (the vendor directory copied from dip68).

## dip68 (12-07): dipmon-go-68

Three dip68 blocks (each absent without its records / fields / keys; an older journal's figures unchanged) and the owner's new names.

- **PF2** (`d68.go`): the honest landing of the live PF1 windows (`pf1_window_end` "land").
- **CROWDEXIT** (`d68cx.go`, the study's B-deep, key `crowdexit`): mode (HELD / verifying the guard / ON CHAIN / REFUSED), k of the
  top n in the band, floor; the T2 / re-arm fills judged: would_abort vs pass and their realized SOL (joined by window to
  `presend_live_realized`, as HOLDFLOOR's), the losers saved / winners given up if aborted, the 2x2 against HOLDFLOOR on the same
  fills, the later tries' landings judged; live: tries that carried our guard, floors per try, dropped floors, guard aborts, the
  guard checks (`crowdexit_live`); run_end.dip68_crowdexit.
- **MC1** (`d68mc1.go`, the MCMC5fP2 copy, key `mc1`; its ledger keys come as one nested object, flattened into CONTROL STATE: the
  mode always, other keys when changed): mode / hold / budget, the preload, thr and tiers, the scorer's counts, windows per day,
  PAPER per PKT day (dumps, expected fills, gross at our measured landing), the STAGE 0 line (paper per expected fill, the count
  toward 500 would-fills); live: arms / not armed by reason, tries / landings / fills by tier, landed per armed slot, realized vs the
  paper of the same windows, the budgets; run_end.dip68_mc1.

New names (labels only; keys and numbers unchanged): rule A re-arm fleet fingerprint = **FLEETSHIELD**, rule B small_floor =
**HOLDFLOOR**, rule C rearm_nohist = **FRESHWHALE** (the dip65 block, CONTROL STATE rows), the dip47 re-arm fleet rule =
**FLEETFLOW-OLD**, group risk = **GROUPRISK**, landing guard = **LANDGUARD**, safe sell timer = **SELLTIMER**, deeper limit =
**DEEPLIMIT**, ctx85 = **CTX85**, GRAD-DUMP = **GD**. Build: `OUT=/home/it/sniper-handoff/dip68/dipmon-go-68 sh build.sh` (the
vendor directory copied from dip67).

## dip57 (11-20): dipmon-go-57

`internal/core/d57.go` (+ `d57_test.go`, `testdata/dip57/`): two blocks for the engine's arm kinds `bt1` / `bt2` (busy-token dip
pre-send, ps57_bt.rs).

- **BT LOG** (`paper_bt`): PAPER, never part of the run total. Summed from the window and paper records themselves, per sequence
  (BT1 alone, BT2 alone, both together with one position per token): windows, armed slots, would-send tries and their bill, dumps,
  fills / sum / NET at +20 for 0.35 SOL, the stress NET, NET at +10 / +40 / next slot; the overlap with our other kinds; arm timing
  (late trades, how long after our clock the executed feed entered the armed slot); capacity from the hour records; the engine's
  run_end next to it. NET = the cells' sum - 0.0036 SOL per paper fill - 5,110 lamports per would-send try.
- **BT LIVE** (`bt_live`, only when the run was started with the interlock): each kind's mode, its budgets used / limit (from the
  kind's row of P&L BY ARM KIND), windows armed, why armed states got no live window, and from the comparison records: the catch
  rate against the paper +20 fills of the same states, the LANDING ROW (in the dump's slot? positions behind it p50 / p75 / p90),
  the sell's slot against fill + timer, realized against the paper cell at the row we really landed on, the PRICE CHECK, budget trips.

The money of live BT fills is in the generic places (rows `bt1` / `bt2` of P&L BY ARM KIND, the Trades table, RUN P&L): unchanged code.
No BT record is ever taken for a generic paper kind. Build: `OUT=$PWD/dipmon-go-57 sh build.sh` (the vendor directory as for dip56).

## dip56 (11-20): dipmon-go-56

`internal/core/d56.go` (+ `d56_test.go`, `testdata/dip56/`): the **WF1 LOG** block (the engine's log-only arm kind `wf1`, wallet
follow; PAPER, never part of the run total; absent without its records, `RUN P&L` unchanged): mode and the preload's verdict, armed
token-slots, would-send tries and their bill, listed buys seen, triggers on armed / capped / not-armed tokens and the arm rule's
catch share, the curve at +15 against the band, per row (+5 / +15 / +30 / +60 / next) the paper fills, sums and net at 0.35 and
0.5 SOL (the gate row +15 highlighted), coverage (first 3 / 5 / 10), other-kind overlap and `ata_ok`, the engine's run_end totals.
Sums come from `presend_live_wf1_hour`; the trigger records after the newest hour record are counted on top.
Build: `OUT=ops/tui-go/dipmon-go-56 sh ops/tui-go/build.sh`.

## dip55 (11-20): dipmon-go-55

`internal/core/d55.go` (+ `d55_test.go`, `testdata/dip55/`): two blocks on the Stats tab / in `--snapshot`, absent on runs without
their records (every older screen and the `RUN P&L` line unchanged):

- **MH1 LIVE** (`presend_live_mh1_live_start` / `_arm` / `_budget` / `_cmp`, the dip55 ledger-mode keys): the mode, the values now,
  the budgets used / limit (fills, failed tries' fees, realized vs the loss cap, minutes), every budget trip, windows armed /
  compared / filled, our fills' positions behind the crossing trade, exits, LIVE realized next to the PAPER's nearest row on the same
  windows, the engine's run_end totals. MH1's real money is the `MH1` row of P&L BY ARM KIND and its trades (type MH1), as for any
  arm kind; this block never adds to the run total.
- **SELL ARMS** (`presend_live_sell_tip_start`, `presend_live_sell_stat`, `presend_live_realized` joined on pid): per arm
  (`sell_tip:low` / `base`, `timer_sell:cheap` / `base`): sells, the share landed in the decision slot / +1 / later / not seen,
  ms p50 / p90 from the exit decision to the first landing, retries, realized.

dipmon-go-53 on a dip55 run: the MH1 P&L row and trades are right, but the new records show up as bogus "MH1_LIVE PAPER" /
"SELL_TIP PAPER" blocks. Build: `OUT=ops/tui-go/dipmon-go-55 sh ops/tui-go/build.sh` (never the installed binary).

## v5 (11-11)

The engine's **dip46** (probes, filter A/B) and **dip47** (a85abd28: filter state, hot keys, GRPSIGN, re-arm cap, pause window,
re-arm fleet rule, funder clusters) records, plus three run-wide panels. Code: `internal/core/v5.go` (one `V5Acc`, sections like
v4's dip43 ones), `internal/ui/v5.go`; tests `internal/core/v5_test.go`. Each section is absent when its records are (older runs:
every v4 screen, `--snapshot` and `--json` byte-identical to v4 on r82; only the version string `5.0` differs).

- **Tab 9 Stats** (key `9`; in the tab bar on dip46 / dip47 runs or while open), in order:
  - **PROBES** (dip46): sent / landed / unseen, probe windows, fees, ends by why; per filter: probes, windows probed, would-fill
    windows (each window's FIRST landing where the real try would have filled), win / lose / net / net at 1 SOL priced like
    `sniper-dip46 ops/probe46/probe_check.py` (r82 exit: 2350 ms timer, TP / SL 20%, exact curve, sell cost, the probe's fee +
    tip). The pricing needs the collector's chain tape, which the node does not have: `python3 tests/probe_tape.py RUN.jsonl
    TAPE.jsonl` exports it (read-only, via harness/hlib), `dipmon --probe-tape TAPE.jsonl` prices with it (equal to
    probe_check.py on r83, every row; `TestV5ProbeR83`). Without it: the engine's own `would_fill`, net "–".
  - **FILTER A/B** (dip46): configured / now (`presend_live_dip46`, the `dip46.ab46` control key), per A/B'd filter the live,
    bypass and bypass-would arms: windows, filled, real P&L (realized joined on w), `presend_live_filter_ab` counts.
  - **FILTER STATE** (dip47): fv / fh, the full key table grouped (ledgers, arm gates, re-arm, send, exits, pause / shadows,
    other), the change timeline (time PKT, fv, key old → new, src), control-file errors; each trade carries its fv (Trades column
    `fv` from 110 columns, `*` = fv_fill ≠ fv; the details' `dip46/47` line).
  - **PAUSE**: ACTIVE (red) / INACTIVE banner from the last `pause_window` on / off record, the window with its 12-hour times,
    the next start → end (or the end of the current one), `pause_now`, each pause period with its skipped arms (the off record),
    the total (the status line's / run_end's `pause_window` skips). While active and running: an alert.
  - **RE-ARM CAP**: the cap, blocks (`presend_live_skip` why `rearm_cap`), tokens (time, blocks, fills / cap, GMGN link).
  - **RE-ARM FLEET RULE**: mode / spec; re-arm windows all sent / withheld (live) / would-withhold (log) / fail-open, tries;
    real P&L of re-arm fills with vs without fleet (`rearm_fleet.would_withhold`, fail-open excluded); would have saved = the
    fills sent in log mode without fleet.
  - **GROUP AT SIGNING** (GRPSIGN, `grp_t2`): mode, threshold, whale in / out; windows signed (first_try), T2 would-skips, live
    skips; T2 fills it would have skipped and their real P&L.
  - **FUNDER CLUSTERS**: per fill the largest cluster %, wallets and funder prefix (red at >= 25%), flagged trades and their P&L.
  - **P&L BY HOUR** (PKT, 12-hour): fills, wins, win %, 20%+ wins (count, ◎), 20%+ losses, net = `~/sniper-data/fix8283/hours.py`
    + its hours_winloss columns (20% of `spend`, else `sol_in`; reproduced exactly on all local runs). `--runs-files A,B,glob`
    adds the table across those files; `dipmon --hours FILE...` prints it.
  - **BIG TRADES** (|P&L| >= 14% of the size): time, kind, P&L ◎ and %, exit, the GMGN link, flags (mint_ledger, grp, cascade,
    fam from the Filters LOG rules; grp_sign, funder >= 25%, rearm_fleet from the fill).
  - **LANDING BY LEADER CLIENT**: `presend_attempt_land.ms_send_to_first_rx` p10 / p25 / p50 / p75 / p90 (0.1 ms buckets) and the
    share <= 35 / 50 / 65 / 80 ms, ALL, per client, per path; `--runs-files` adds the multi-run table, `dipmon --landing FILE...`
    prints it (r82 + r83: ALL p50 73.8, <= 50 ms 30%, FireBAM 50.3, JitoLabs 94.0).
  Phones (< 70 columns): compact hours / landing tables.
- **Filters**: LIVE rows `group at signing (T2)` (grp_t2 skips: paper -> **calibrated**), `re-arm cap`, `pause window`, `re-arm
  fleet (live)` (counted, no value: re-arm windows have no shadow; the pause has no record per trigger); LOG rows (registry)
  `group at signing (log)` and `re-arm fleet (log)` (**measured** on the real fills). Shown only once they acted / a fill carries
  the field.
- **dip48 / dip49 (11-12)** (`internal/core/d48.go`): FRESH-HOLDERS SKIP (mode, spec T2:RA, the re-arm f1 / f3 definition; live
  skips by lane with each window's fresh %; fills it would skip and their real P&L; Filters LIVE `fresh holders (dip48)` calibrated
  on T2, LOG `fresh holders (log)` measured), FOLLOWER FLOW (`presend_live_flow`: per fill outside buy / sell SOL through +1 / +2,
  +1 buys by class; trade column `b+1`; the realized fills by +1 buy tercile with avg P&L), RIVAL GATE (mode, spec, T2 windows sent /
  withheld / would, rivals min and dev age per window, verdicts on fills; Filters LIVE `rival gate (T2)` on withheld windows that never
  filled, calibrated, LOG `rival gate (log)` measured; trade column `riv` = rivals / dev age). The keys are in the filter-state
  timeline; the rival gate is per try, never a PAUSED state.
- **The real trading state (11-12, after r85)** (`internal/core/trading.go`): while the run is RUNNING the header (and the RUN
  panel, Health's `trading` line, the snapshot's `trading` line) shows what the engine really does, in colour: `PAUSED: breaker
  until 6:35 AM` (presend_live_breaker: trip at the record's arrival, + pause_min; ends early at the control key's `breaker`
  live -> log: "breaker → log at 6:23 AM"), `PAUSED: pause window` / `PAUSED: manual` (dip47), `PAUSED: fee budget`,
  `STOPPING: profit lock / kill switch / run_stopping` (log lines or presend_live_stop), `IDLE (no arms in N min)` (dip43+ runs,
  nothing armed for >= 15 min). A line under the header lists every blocking state with its time left. Ended runs: as v4.
- **Filters rows follow each filter's mode (fix, r84)**: the run's live / log history per switchable filter (run_start
  `presend_live.dip43` `*_live`, `presend_live_dip43`, `presend_live_ledger_mode` `dip43` / `dip47` keys, the dip47 filter state,
  `presend_live_fpnb_strict.live`). A LIVE mint ledger / fan-out is a LIVE row (`mint ledger [live]`: its T2 skips, calibrated);
  the LOG row of a filter that ran live is `… would [live]` (fills it did not gate) or hidden when it flagged none; the A9 gates'
  LIVE rows get ` [log]` / ` [live→log]` once a control key put them in log mode. Log-only runs keep the v4 names. A ledger-mode
  record without whale / holder keys (dip46 / dip47 / pause records) no longer flips the whale / holder rows to live.
- **Snapshot / JSON**: the dip46 / dip47 sections as `v5 ...` lines and a `"v5": {...}` object whenever the run has them;
  `--v5` adds hours, big trades and landing (and every fill's v5 fields).
- **Test data**: `~/sniper-data/dipmon5/dip47test/make_dip47_log.py` (r83 with every dip47 record type added in the a85abd28
  shapes; synthetic values), `v5_check.py` (recomputes every dip47 panel in Python and compares with `--snapshot --json --v5`).
- `make_screens_v5.sh BIN OUTDIR TAG RUN.jsonl` writes the new panels' text screens and `--snapshot --v5` dumps.


## v4 (11-11)

**Why:** the 11-09 drive loss took the newest dipmon source (dip39-dip42, "dipmon 3.3"); every tag dip38..dip43d had the
dip37-era code. Only the binary survived (`/home/it/sniper-data/tui/oracle/dipmon-go.dip42`). v4 rebuilds that source against
the binary (the oracle) and adds what the engine got on 11-10/11 (dip43 .. dip43d, and dip43e's dump exit).

**Recovered (parity with the dip42 binary, checked on every local run: AMS r9-r80, 65 runs, `--snapshot`, `--snapshot --json
--extra`, all tabs at 200x60 and 5 tabs x 3 pages at 160/120/80/50 columns on r24 r40 r56 r63 r64 r72 r79 r80; dipview `--list`):**

- the engine build from the log's `ENGINE BUILD: snipe_engine_dip43c sha256 ...` line (dip39+); runs before it are inferred from
  their records: `dip27+` (lone-whale), `dip30+` (wide shadow / landing guard), `dip32+` (creator ledger), `dip35+` (fam),
  `dip36+` (FP-NOBOT / blocklist), `dip37+` (ledgers), `dip37c+` (SKIP-2 live);
- Filters: the **bot depth (live)** row (dip39: windows whose sends the gate withheld, scored on the shadow's paper; the ones
  that filled later in the note) and **bot depth (log)** (fills the gate in log mode would have withheld); the **no-bot filter**
  row scored on paper; the **blocklist** per-send windows (`presend_live_blocklist_withheld`) in its row; every LIVE row says
  `paper-scored N/M (no value: A re-arm = no shadow, B T2 shadow never filled)`; the unique LIVE total dedupes by trigger sig
  (`N triggers in 2+ rows`); the Filters tab folds the rows with no blocks into one line (`7 with no blocks yet: ...`);
- **ADDED WINDOWS** (dip41/42, log only; snapshot and the Filters tab): wide dumper and QF2 scored on the wide shadow's row c
  at the logged size, QF2's flag on the real T2 positions, Q1 (paper at its +4 / +9 horizons), the 2NUM family present /
  absent on the real positions;
- the **paper line** / the Engine tab's PAPER vs LIVE: the shadow's net (incl. its tries) split by what live did with each T2
  trigger: armed + sent, skipped, armed with nothing sent (each shadow exit / disarm bound to the latest arm of its window
  id: an engine restart reuses them);
- the lost test fixtures rebuilt (`internal/core/testdata/dip26_r38_slice.jsonl` by `make_slice38.py`, the r40f filters
  fixture cut at the 335th realized record) and **force-added to git** with the goldens (they were gitignored: that is how
  they were lost).

Mismatches left: none on the outputs above. Not recoverable: the r36 / r38 golden screens and `TestDip26R38` were rendered
from frozen partial copies of those runs (lost); they fail on the full run files with the old source too and skip by
default (no `/home/moiz/...` data).

**Added (dip43 .. dip43e; only on runs with a dip43 record or banner, older runs' output unchanged):**

- **Engine tab, on top** (two columns from 120 wide; the same text in `--snapshot` as `dip43 ...` lines and in the JSON as
  `"dip43": {...}`):
  - **GUARD (snipe-guard A/B)**: mode / holders spec / A/B from the `GUARD (dip43 snipe-guard)` banner; per arm (G snipe-guard,
    L Lighthouse; by the try's `guard.arm`): tries, fills, fills per 1k tries, realized (positions, wins), deadline %,
    unseen %, guard_abort %, failed fees; guard aborts by kind (`guard_abort.kind`: floors, curve_deep, deadline, auth, ...)
    with the holders-below count and gap buckets; floors carried per G try (`guard.n_floors`), tries signed without floors by
    reason (no_snapshot / stale / few_holders), snapshot age p50 / p90;
  - **CURVE BAND (dip43d)**: LIVE / LOG now (the banner's start state, then every `curve_deep` hot switch in
    `presend_live_ledger_mode`), D, tries carrying `guard.curve_hi` vs the log-only `curve_would_hi`, curve_deep aborts
    (count, windows, mints, fees), each fill's price just before our buy vs its try's signing price against the band;
  - **TRUE BALANCES (A3)**: `presend_live_tbal_snap` (snapshots, errors, ms p50 / p90, holders), the fam reads (errors, lag,
    read slot - arm slot), the CASCADE G-A verdict over the fills (would abort / pass, their realized P&L);
  - **FEE TIER / SEND (B1 B2 B5 A8)**: the B1 / B2 / B5 banner lines (cap, per lane, re-route, single token, skip clients;
    the tier), tries at the tier price vs their own, per CU-price class: tries, landed, fills, failed fees; re-routed tries;
    the send accounting (`not_sent` on `presend_live_disarm`: due, sent, by reason); the unseen tries' fee estimate
    (`presend_live_unseen_fee`; shown apart: **not** added to the run P&L, which stays the dip42 accounting);
  - **EXIT A/B (B3 B4 B6)**: per A/B (cheap timer sells, two-lot exit, exit timer) and arm: exits, realized, wins; lot 2 exits;
  - **DIP43 SHADOWS**: FEED-STALL episodes, dead-man / blind would-records, mint ledger entries and would-blocks (arm / skip /
    fill), fan-out flags and the fam read's acts, FP strict would-blocks, the fills' FP would-hold / big-holder short / T2
    arm-slot, exit shadow and stop shadow records, react-watch records, dip43e's dump exit (would-fires, those positions' P&L).
- **Filters, CALIBRATED (11-11)**: the LIVE paper-scored rows lead with **calibrated** numbers (`src cal`; phones: a `c`
  after the net): each blocked window's shadow paper P&L goes through the gatecheck calibration (model P&L bucket -> mean
  LIVE P&L per window, by kind; `~/sniper-studies/gatecheck/calib.py`, report2 / gatecheck2 report3: the paper made +157
  where live made +13 on the same windows) and net / prec / W / L are the calibrated ones; the raw paper net stays in a dim
  `paper net` column. A one-line note on top: "paper is ~2x optimistic; decide on cal". LOG rows (real fills, `src real`)
  are unchanged; re-arm rows without a shadow stay "no value". The table is embedded (`internal/core/calib.json`, exported
  from `~/sniper-data/gatecheck/calib.pkl` by `~/sniper-data/dipmon-calib/export_calib.py`); `--calib FILE` reads another,
  `--calib none` shows the raw paper only; `DIPMON_V3=1` leaves it out. `--snapshot` adds a CALIBRATED block and the
  calibrated LIVE / ALL totals; `--json` adds `cal_*` per LIVE row, `cal_sol` per item, `calib`, `live_total_cal`,
  `all_total_cal`. Tests: `TestCalibEmbedded` / `TestCalibApply` / `TestCalibRow` (a synthetic row).
- **Filters**: a LOG rule registry (`internal/core/logrules.go`): **G-A holder floors (log)** (CASCADE G-A abort on the fill),
  **guards top-5 (log)**, **mint ledger (log)**, **fan-out (log)**, **FP strict (log)**: LOG rows scored on the real fills
  (verdict "LOG new"), in each flagged fill's item (the Trades dot, `x`, the details' "blocked by"). One entry adds a rule:
  the dip44 farm floor (`presend_live_farm`) goes in there (the comment at the top shows the shape); the Engine sections are
  `core.D43Sections` (one func per section).
- **Trades**: an `arm` column (G / L, the filling try's arm; from 110 columns, dip43 runs only); the details and the `x`
  panel carry each fill's dip43 line: arm, floors carried, band on / log, landing depth, CASCADE G-A (below / of), mint
  ledger / fan-out / FP-hold flags, the exit A/B arms, its P&L.
- **Config**: a DIP43 panel with the start banners as printed (GUARD, DIP43-B B1-B6, DIP43 A1-A12, DIP43E).
- `DIPMON_V3=1` turns every v4 addition off (the oracle parity check); `dipmon --version` = 4.0.

**Tests (v4):** `go test ./...` (with `DIPMON_DATA=/home/it/sniper-data/runs` for the run-file tests): `TestD43Report` /
`TestD43Registry` (a synthetic dip43d run), `TestD43Golden` (r76-r80 snapshot text + JSON, `internal/core/testdata/golden43`,
`-update43`), `TestGoldenDip43` (r80: Engine, Trades, details, Config, Filters at 200x60 / 120x40 / 80x30), and
`tests/parity_oracle.sh` (every local run against the dip42 binary, in `DIPMON_V3=1`).

**Install (AMS; the orchestrator does it):** every file goes in as `X.new`, then `mv` over `X` (never overwrite a running
binary in place):

```sh
scp -P 1996 /home/it/sniper-data/tui/v4/dipmon-go it@cyberams:/tmp/dipmon-go.new      # check its .sha256 first
ssh -p 1996 it@cyberams 'cd /tmp && sha256sum dipmon-go.new && sudo install -m 755 dipmon-go.new /usr/local/bin/dipmon-go.new && sudo mv /usr/local/bin/dipmon-go.new /usr/local/bin/dipmon-go && dipmon-go --version'
```

The wrapper (`/usr/local/bin/dipmon`) and `dipview` are unchanged. A running dipmon keeps the old binary until it is restarted.


**11-03 (owner):** tab 2 is now **Engine** (short `Eng`; it was "Pre-send"); the pre-send fill kind is shown as **T2**
everywhere it used to say `PS` (Trades / overview tables, the type sort, the split / landing lines, the config short form,
`--snapshot`; re-arm stays `RA`, regular `REG` / `RG`; `tests/parity.py` maps the Python v1 oracle's `PS` to T2); the
overview's LAST TRADES carry the same yellow dot as Trades; the Filters tab shows each filter's **verdict** from the
FILTERS-3 study (11-03), leads with **net saved** and **prec**, sorts by verdict group, and folds the DISMISSED filters into
one line (`d` expands) — see "Filters tab". Later the same day: a LIVE skip whose shadow window never filled shows
**`no dip`** and SOL **`0.000`** (the trade would not have happened: nothing saved or lost; still behind `n`), the LIVE rows
get a **`move`** column (the shadow window's price move from the engine's `presend_disarm` "move": max / min % vs the
trigger's post price, e.g. `+35/-8%`; `–` on runs before it), and the `QUIET3-A (log)` row is hidden when QUIET3-A runs live.

**v3.1 (10-28):** the Trades table sorts by any column (`o` / `O`, or a click on a header with the mouse on) and has a
running-total column (the run P&L after each trade); size and total follow `u` (SOL ↔ USD); the config is grouped in
five blocks (Pre-send / Regular / Routes & sending / Safety & limits / QUIET & paper) on the overview and the Config tab;
mouse capture is **off by default** so the terminal's own selection and link clicks work (`M` toggles, `--mouse` starts
with it on); mints are OSC 8 links to GMGN, signatures / tokens / leader accounts to Solscan (the trade details, the
Trades table, the Engine tab's best / worst), and `c` copies the selected mint (OSC 52); the new **dipview** run
explorer (below).

A read-only terminal UI for one pump.fun dip-bot run (the engine's `<TAG>.jsonl` records + `<TAG>.log`), opened on the
trading node while the run is in progress, from a laptop or a phone SSH client. It replaces the Python dipmon's UI: the
same command line, the same `--snapshot` / `--json` output and the same accounting, **to the lamport** (checked
against the Python dipmon v1 on all 44 local runs). Built on Charm's stack: Bubble Tea v2, Lip Gloss v2, Bubbles v2,
Harmonica and ntcharts. A single static binary (no Python, no libc), about 10 MB.

## Install (on a node)

```sh
sudo install -m 755 dipmon-go /usr/local/bin/dipmon-go     # the binary (from /home/it/sniper-data/tui/, check its .sha256)
sudo install -m 755 dipmon    /usr/local/bin/dipmon        # the wrapper (ops/tui-go/dipmon): nice -n 19 + ionice -c3, TERM fix
sudo install -m 755 dipview   /usr/local/bin/dipview       # the run explorer's wrapper (ops/tui-go/dipview): dipmon-go --view, same priority
```

(On the nodes every installed file goes in as `X.new` and is then `mv`-ed over `X`, so a running copy is never
overwritten in place.)

The wrapper runs `dipmon-go` under `nice -n 19` and `ionice -c3` (idle I/O; skipped if the container refuses it) and sets
`TERM=xterm-256color` when sudo dropped TERM; `DIPMON_BIN=...` points it at another binary. The binary also lowers its
own priority at start (nice 19 and the idle I/O class, every thread), so `sudo install -m 755 dipmon-go
/usr/local/bin/dipmon` without the wrapper is safe too. Verify a copy with `sha256sum -c dipmon-go.sha256`.

## Use

| command | what it opens |
|---|---|
| `sudo dipmon` | the running engine's run (found by the `--dip-log` in its command line), else the newest `dip_*rN.jsonl` in `/root/prod/runs` |
| `sudo dipmon --run 27` | `/root/prod/runs/dip_ams_r27.*` or `dip_r27.*` (add `--region ams\|fra` if both exist) |
| `sudo dipmon --snapshot` | a plain-text summary with the overview's numbers, then exit (for ssh / scripts) |
| `sudo dipmon --snapshot --json` | the same as JSON (lamports): the Python dipmon's fields exactly, plus `ath_sol` / `ath_t` / `low_sol` / `low_t` / `from_ath_sol` (times in ns); `--extra` adds the trading card and the day card (with the day's ATH / low) |
| `dipmon --file X.jsonl` | any run file (finished runs, local copies); the `.log` next to it is read too (`--log` to override) |
| `dipmon --dir DIR` | another runs directory (e.g. `--dir ~/sniper-data/runs/ams/runs --run 27`) |
| `dipmon --screen 200x35` | render the UI once as plain text (`--tab 1-8`, `--page help\|detail\|splash\|today`), then exit |
| `dipmon --calib FILE` | the Filters tab's calibration table (default: the embedded gatecheck 11-11 table; `none` = raw paper only) |
| `dipmon --gcr-seed FILE` | the Filters tab's bad-creator ledger seed (default `/root/dip/gcr_seed.json` if it exists; `none` = this run's fills only, the row says so) |
| `dipmon --screens DIR` | text screenshots of every tab at `--sizes 200x35,160x50,...` into DIR |
| `sudo dipview` | the run explorer: every run in `/root/prod/runs` (`dipmon-go --view`; `--dir DIR` for another) |
| `sudo dipview --list` | the runs and their numbers as plain text, then exit |

From another machine: `ssh -p 1996 it@cyberams sudo dipmon --snapshot` (needs sudo without a password prompt, or `-t`).

Options: `--usd 187.5` (fixed SOL/USD, no network), `--no-usd`, `--ascii` (no Unicode), `--no-color` (bold / faint
only), `--interval 2` (refresh 0.5–5 s, default 1), `--budget FILE` (default `<dir>/../dip_budget_ams.json` or
`dip_budget.json`), `--load-duty X` (the initial load sleeps X × each chunk's work time; default 1 = at most ~50% of one
core), `--sound all|wins|big|off` (default all), `--notify` (desktop notification for big trades), `--no-anim`,
`--version`, `--mouse` (capture the mouse at start), `--no-links` (no OSC 8 hyperlinks). Same as the Python
dipmon's, plus the last six and `--screen`.

## dipview: the run explorer

```
╭─ RUNS ───────────────────────────────────────────────────────────╮ ╭─ AMS r27 · dip20 ──────────────────────────────╮
│    run     engine start → end (PKT)                       result │ │ ○ ENDED  time limit / max trades               │
│ ▸● AMS r27 dip20  Oct 27 3:26 PM → 5:36 PM               +0.5877 │ │ time      Oct 27 3:26 PM → 5:36 PM PKT         │
│  ● AMS r26 dip19  Oct 27 6:58 AM → 2:03 PM               +0.3005 │ │ duration  2h 10m / 2h 10m planned              │
│  ● AMS r24 dip19  Oct 26 9:47 PM → Oct 27 2:57 AM        +1.6953 │ │ result    +0.5877 SOL  +$110.15                │
```

`sudo dipview` (or `dipmon-go --view`): left, every run of the node's runs directory (`dip_rN` / `dip_ams_rN`, a
`.jsonl` and / or `.log`): the run, its engine, start → end (PKT, 12-hour; "→ now" while running) and its result; a
**green dot** = an engine process is writing it (found by its `--dip-log`, like dipmon), a **grey dot** = ended. Running
runs first, then newest first. Right, the selected run: status and how it ended, time, duration / planned, the result
in SOL and USD (at today's SOL price), per hour, pre-send (net, fills, wins, win %) and regular (net, buys → fills,
failed, wins), trades W / L, the wallet start → now, and the key config in the same five blocks. Phones: the list on
top, a short overview under it.

Keys: ↑ ↓ PgUp PgDn Home End select, **Enter** (or →) opens the run in dipmon (the same process; dipmon's `q` comes back
to the list with the selection kept), `u` SOL ↔ USD, `M` mouse on / off (with it on: click selects, a double click
opens, the wheel moves), `r` rescans now (it rescans every 5 s anyway), `q` / Esc quits.

The numbers are dipmon's own (`core.BuildView`, the same accounting to the lamport), computed in the background one
run at a time, the selected run first, with the initial load's duty (≤ ~50% of one core, nice 19 / idle I/O) and kept
as a few numbers per run: a finished run is read once (again only if its files change); a running run is followed
incrementally (every 5 s while selected, else every minute). While dipmon is open the background reads pause.
Read-only like dipmon: the run files and `/proc`, nothing else.

## The screen

```
  ams · run 27 · dip20                                          ● RUNNING  ·  4:51:07 PM PKT  ·  SOL $187.42
╱╱╱ █▀█ █▀▀ █ █ █ █ █▄ █ █▀▄ ╱╱╱╱╱╱╱╱╱╱╱╱╱╱╱╱╱╱╱╱╱╱╱╱╱╱╱╱╱╱╱╱╱╱╱╱╱╱╱╱╱╱╱╱╱╱╱╱╱╱╱╱╱╱╱╱╱╱╱╱╱╱╱╱╱╱╱╱╱╱╱╱╱╱╱╱╱╱╱╱
╱╱╱ █▀▄ ██▄ ▀▄▀▄▀ █ █ ▀█ █▄▀ ╱╱╱╱╱╱╱╱╱╱╱╱╱╱╱╱╱╱╱╱╱╱╱╱╱╱╱╱╱╱╱╱╱╱╱╱╱╱╱╱╱╱╱╱╱╱╱╱╱╱╱╱╱╱╱╱╱╱╱╱╱╱╱╱╱╱╱╱╱╱╱╱╱╱╱╱╱╱╱╱
  1 Overview   2 Engine   3 Regular   4 Trades   5 Health   6 Log   7 Config   8 Filters
```

The header is the REWIND wordmark in the style of Charm's Crush: blocky half-block letters with a pink → violet →
indigo gradient, violet `╱` hatching to the edges and a small pink label (`ams · run 27 · dip20`) above the start of the
word; the run status, the PKT clock and SOL/USD on its right. The full 3-row logo when the terminal has ≥ 40 rows, a
2-row one at the owner's 200x35, one gradient line on phones and short terminals, plain `REWIND` with `--ascii` /
`--no-color`. The splash (while the run loads) shows the large logo with a spinner, "loading run 27 · 43%" and a
gradient progress bar. Every time is PKT in 12-hour form ("3:26 PM", "3:26:51 PM").

1. **Overview**, a grid that fills the screen (wide: 4 panels, P&L → card → run → live; 120–179 columns: 3 + a LIVE
   strip; 70–119: compact blocks; phones: one column):
   - **RUN P&L**: the run P&L in big numerals, SOL and USD at equal size (`u` swaps which comes first); per hour;
     pre-send vs regular. When a trade closes the number rolls to its new value (a Harmonica spring) with a brief
     flash, and a small fading "▲ +0.047" toast appears in the panel's title.
   - **RUN**: status, start → end (12-hour PKT), elapsed / planned with a gradient bar; **WALLET**: est. now, start, the
     kill-switch level and distance with a gauge (green → yellow → red), dip budget left, USD next to SOL.
   - **THIS RUN** card (a trading terminal's day card), next to the hero: Profit (the winning trades' sum, green), Loss
     (red), buy / sell txns, buy / sell volume (SOL + USD; merged into the txns line when rows are short), win rate ·
     average win / loss · profit factor, one muted line `fees −x · rent +y → net z` that adds up exactly to the hero, then
     **ATH** (the highest run P&L reached, green: `ATH +0.606 SOL $113.51 · 5:29 PM`), **Low** (the lowest, red) and
     **from ATH** (now − the ATH: the drawdown at a glance). `s` switches the card, the ATH / low and the chart to
     **TODAY**: every run of the current PKT day in this node's runs directory, summed (the others are read once, gently,
     in the background). At 70–119 columns the ATH and the low sit beside the hero; on phones under the card's rule.
   - **LIVE**: pre-send fills / wins / win %, average per fill, windows armed now (a spinner), tries; QUIET skips / stops /
     the arm rule (warm-up countdown → on); regular buys / fills / fails; landing (the medians of how long after the dump
     the fills / the regular buys landed); paper vs live; the open position.
   - **CONFIG** (v3.1), five blocks side by side, each under its title (the titles row is the section's rule; inside a
     panel on tall terminals), dots green on / yellow warming up or partial / red off, the long forms where they fit:

     ```
     PRE-SEND ──────────────────────  REGULAR ───────────────────────  ROUTES & SENDING ─────────  SAFETY & LIMITS ─────────────  QUIET & PAPER ──────
     ● 0.35 SOL · 4 tries/slot        0.35 SOL · guard +5%             routes v13 · near leaders 120  kill switch 4.432 · planned 2:10  stop ● 6 slots, < 2 trades
     exit TP +10% / SL −20% / 2 slots exit TP off / SL −50% / 5 slots  sell fan-out ● · nonce ● 8  fills 49/1000 · fees 0.02/0.40  skip ●
                                      M2 gate ● · Dev list ● 0.35      skip Rakurai                engine dip20                   paper ●
     ```

     At 120 columns the short forms (`TP off SL −50% 5sl`, `kill 4.432 · plan 2:10`); when even those do not fit, one block
     a line. 70–119 columns: the badges in 1–2 lines, grouped by block with a thin bar between blocks; phones the same.
   - **Run P&L over time (SOL)** (with `s`: **Today's P&L**, from the day's first run), full width: a braille line
     (ntcharts canvas), green above zero and red below, a dotted zero line, y labels max / 0 / min, 3–5 time labels, the
     ATH and the low marked with their values (the same points as the card's), "now" and the drawdown from the ATH in the
     title; the newest point pulses once after a trade closes.
   - **LAST TRADES**, filling the rest: the Trades tab's table (below); zebra rows; a trade whose P&L just became final
     gets a green / red highlight that fades over ~2 s.
2. **Engine** (was "Pre-send"): fills / cap and fee budget gauges (per session: the caps are per engine session), windows armed, the
   result (net, realized, rent back, failed tries = count × fee, the fee check against the engine's counter, wins /
   losses, average, best / worst), exits, QUIET, paper vs live, windows skipped / disarmed / try results, sessions, and
   **LATENCY** (ms): send→seen of every seen try (p10 / p50 / p90) and the share that landed in its send block; dump→land
   of the fills and of the **bounced** tries (failed 6042 after a dump that met the drop rule: the price was back above
   the limit when ours landed), p10 / p50 / p90; the fills' send→seen and how many slots after the trigger they filled;
   a table by leader client (Harmonic / BAM / Jito / Firedancer / Agave / other): tries, same block %, send→seen,
   fills and their dump→land, bounced and theirs (medians). On r28: fills 34 ms after the dump, bounced 307 ms.
3. **Regular**: setup, P&L (fills / failed buys), fired → filled, failed buys by cause (6042 / 6001 / other) with their
   fees, exits, P&L by leader client, landing, the open position, the funnel.
4. **Trades**: every trade, newest first (`o` / `O`: any column, see below), in a scrollable table: time, T2 / RA / REG, mint
   (an OSC 8 link to its GMGN page), size, P&L SOL and USD, %, **total** (v3.1: the run P&L after this trade: the trades'
   P&L + rent back in time order, minus the failed pre-send tries' fees booked up to that trade's minute; the last row
   = the hero unless a try failed after it), exit,
   held, the latency (`d→land` ms from the dump to the landing, `s→seen` ms from the send to seen, `blk` the block:
   slots after the send, 0 = the send block; a regular buy: after the dump), `after` (a fill: slots after the trigger),
   `whale` (the trigger dump), client, path; the latency green under 40 ms, yellow to 120, red above. Size and total
   follow `u` (`size $` / `total $` in USD). 125–149 columns drop after / whale, 110–124 also held / s→seen, 90–109 also
   size and path, 70–89 also % and blk; phones keep time / type / mint / P&L / USD / exit (Enter has it all). Zebra rows, the selection highlighted with `▸`; **sort**: `o` cycles the column (time, type, mint,
   size, P&L, %, total, exit, held, d→land, s→seen, blk, after, whale, client, path; each starts descending), `O` flips
   the order, a click on a header sorts by it (a second click flips; mouse on), the sorted header is marked `▼` / `▲` in
   the accent color and the title says `sort P&L ▲` (missing values always last, ties newest first); `f` cycles all /
   pre-send / regular / wins / losses / open, `/` finds a mint (a text input), `c` copies the selected mint (OSC 52),
   Enter opens the details: the full mint (a GMGN link), a **gmgn** line and a **solscan** token line, the size (USD
   first with `u`), the latency, landed (client, leader: a Solscan account link when it is a full key, path), the window
   (try n of the window's tries, the traders between the dump and us, the dump), the trigger, buy / sell signatures as
   Solscan links (every wrapped piece of a long URL links the whole URL); a regular buy: decision / reaction / exec lag.
5. **Health**: the engine process (pid, CPU, RSS, uptime, threads), log / records freshness, RUNTIME lag, POLL-RPC-ERROR
   counts, keep-alive / connection errors per send path, disk / load / memory, dipmon's own CPU / RSS, SOL/USD, RPC
   latency per name and method.
6. **Log**: the engine log's tail in a viewport, important lines or all (`f`), wrap (`w`), End follows the tail; each
   line with its time (exact when read live, `~` = its minute in the session for lines read in the initial load).
7. **Config**: every setting, grouped under the five block titles (Pre-send / Regular / Routes & sending / Safety &
   limits / QUIET & paper), with its dot, its full text and one plain-English line, e.g. "4 tries/slot = 4 conditional
   buys sent every slot (~0.2 s) while a window is open; each fills only on a sudden ≥ 12% drop"; the wallet; the legend.
8. **Filters**: what each pre-send filter blocked and what that saved or cost us (see "Filters tab" below).

Under the tabs: the alerts strip (engine gone, kill switch near, stalled log, fees near the budget, send-path errors,
END CHECK work, …, and the end banner) and a help bar generated from the key map, with the sound mode (`♪ all` / `- muted`)
and the refresh rate. `?` shows the full help over the screen (a Lip Gloss layer).

### dip24 runs (v3.2, 10-29)

From the engine's dip24 lines (only when the log has them: r27–r35 render exactly as before):

- **No hard limits**: `DIP LIMITS: time no time limit | regular buys unlimited | ... | pre-send fills unlimited` (and
  `--minutes 0`) show as "no time limit" / "no limit": RUN `3:33 AM PKT → no time limit`, the limits block `time no
  limit`, `fills 47/no limit`; the 90%-of-max-fills alert never fires without a cap.
- **PROFIT LOCK**: the setting (`profit lock give back max(0.650 SOL, 30% of the peak profit)`, also `PROFIT LOCK ON`) in
  SAFETY & LIMITS next to the kill switch; the RUN panel's `lock` line under `kill sw.`: the peak, the level the run stops
  below (the engine's `lock: peak, floor, run PnL` status part; before its first status line computed from our P&L line:
  floor = max(−loss cap, peak − max(M, F × peak))) and the distance; an alert under 0.10 SOL; when `PROFIT LOCK: ... ->
  stopping` is logged: STOPPING / "profit lock", a red alert and `stopped by profit lock`.
- **Rolling 24 h pre-send fee budget**: the status part `fees 24 h used/budget SOL [PAUSED] [(pauses n)]` and the
  `PRESEND LIVE PAUSED (fee budget)` / `RESUMED` lines: Pre-send `fees 24 h` gauge + `PAUSED` / "pauses at the budget,
  never stops", the limits block `fee 0.04/1.00 24h [PAUSED]`, LIVE `fees 24 h PAUSED`, an alert while paused; the 80%
  warning uses the 24 h sum.
- **Regular mode** live | paper | off (`DIP REGULAR ...`, the status part `REGULAR PAPER: picks, fills, ... net`): REGULAR
  block `PAPER ·`, LIVE `regular PAPER 6 → 0 fills · net`, Regular tab `mode`, Config `Regular mode`.
- **Observatory** (log only): the `DIP OBSERVATORY ... -> file` line and the status part `OBS: sent .. dropped .. | rearm
  windows N fills N | hold | watch | mig | blink | backrun | select | race | inslot | records MB p99`: an OBSERVATORY
  section on Health (counters, queue, file; an alert on WRITE ERRORS). The .obs.jsonl is not read. The engine logs counts
  only (no re-arm paper P&L): that needs the .obs.jsonl.
- **Feeds**: names from `feeds: a, b` / `FEEDSTATUS feed=x` lines on Health (r36's log names no feeds: no line there).
- Snapshot: `limits`, `lock`, `reg mode`, `observ.` lines; `--json` a `dip24` object (dip24 runs only); build `dip24`.

### dip26 runs (v3.3, 10-30)

From the engine's dip26 records and lines (AMS run 38 on: live re-arm, the helius-ps / astralane-ps A/B); only when the
run has them. r27–r37 render exactly as before (checked on every local run, the baseline binary against the new one:
`--snapshot` text, `--json`, `--json --extra` and every tab / page at 5 sizes, finished and as running).

- **Re-arm and T2 apart.** A re-arm window's records say `"kind":"rearm"` (arm, skip, rearm_defer, disarm, try, try
  landing, fill, exit, sell, close, realized). T2's window counters (armed, armed now, skips, disarms, QUIET skips /
  stops) no longer count them (they did). The money stays the run's pre-send total (`presend` in the JSON, the run P&L
  unchanged) and the re-arm's part is split out, **T2 = all − re-arm**: fills, wins, realized, rent back (the account
  close goes with its position), failed tries (each try's landing says its kind), net.
  - RUN P&L: `split  T2 +x  regular +y` and its own line `re-arm  +z  21 fills 10 W` (medium: T2 / re-arm / regular
    lines; phones: the same two lines). LIVE: `T2` fills / W / avg, T2's windows (now / armed / tries) and a `re-arm`
    line (fills, W %, net, its windows now with the spinner, windows).
  - Engine tab: `RESULT · T2`, `EXITS · T2`, `live T2` in PAPER vs LIVE, `armed now … T2 tries n (+m re-arm)`, and
    a **RE-ARM** section: net, realized / rent back / failed tries, fills W / L avg, windows armed · now · after waiting
    · deferred · tries, `skipped` and `ended` by reason (without the `rearm_` prefix: no_holder, age, untradeable, r5,
    blocked_*; filled, expired, quiet, whale_dump, no_holder, superseded, ...), exits, best / worst (with the fill
    path), the engine's 60 s `rearm:` counters (candidates, checks, pending, sells ≥ 6%) and the observatory's paper
    re-arm (`paper re-arm` on Health too). The fee check stays every try's (the engine counts both kinds).
  - Snapshot: `pre-send` = T2 (`T2: n fills ...`) with a `re-arm` money line under it (they add up with `regular` to
    RUN P&L); `re-arm    config ... windows ... skips ... ends ... exits ... engine ... paper`; `paper ... vs live T2`;
    `RA` trades. JSON: a `dip26` object (`t2`, `rearm` with its cfg / windows / skips / ends / engine counters, `ab`).
  - Config: the **Re-arm** item (size, window dump+3 → dump+3+gap, its QUIET stop, R5, the candidate rule) from run_start
    `presend_live.rearm`, else the start line's `| REARM ON: ...`: in SAFETY & LIMITS (`● re-arm 0.65 SOL · gap 20 ·
    QUIET 6:2 · R5 off`), the Config tab (with its explanation) and the snapshot (`RA 0.65 g20 q6:2`). A re-arm fill's
    details: `RE-ARM FILL`, its dump.
- **The send-path A/B** (two or more pre-send paths in the routes, else seen in the tries): the Engine tab's **SEND
  PATHS A/B** (first on the right; the caps `60/s · 40/s a path` in its title), per path: tries; **refused**, inferred
  from the records: a window's tick missing between sent ticks is that path's refusal (the engine's rule path =
  paths[(n + w) mod len]); a run of ≥ 2 missing ticks is a pause of every path, kept apart; landed (not unseen); same
  slot (`slots_after_send` 0 of the seen); send→land p50 / p90 (`ms_send_to_rx`); acks ≠ 200 (another status, 0 = no
  answer, or none recorded; the codes listed); fills by the filling try's path and their realized P&L. Then the
  engine's `not-sent` (all paths), by leader client (seen, same slot, p50 for each path), the paths' SEND-PATH state.
  Narrower terminals drop columns; phones use HL / AS with a legend. The engine's `per path sent/ok/6042/...` and `acks
  {...}` parts are kept (JSON). On r38's first 38 minutes: astralane-ps refused 296 of its 4,695 ticks (6.3%; the
  engine's `rate_path_config` 381), helius-ps none.
  - Alerts (while running): `<path> refused x% of its tries in 10 min (n of m)` above 1%, `<path> acks failing: n of m
    not 200 in 10 min` above 1%, `<path> UNHEALTHY: ...` while its last SEND-PATH edge is UNHEALTHY.
  - Trades: a **via** column (the fill path: HL helius-ps, AS astralane-ps) before client from 80 columns (sorts as the
    path; `type` sorts T2 / RA / REG apart); the snapshot's last trades end with `via AS`.
  - Health: `A/B paths  helius-ps ok · astralane-ps recovered (1 unhealthy / 1 recovered)`. SEND-PATH UNHEALTHY lines
    count as the path's errors like every path's (astralane-ps's too: the table, the 3-in-10-min alert); RECOVERED
    lines are no error and set the path's state.
  - Config: the **Send-path A/B** item in ROUTES & SENDING (`● A/B helius-ps / astralane-ps`).
- dipview: `T2` and `re-arm` lines; `--list` says `fills 44 (23W; re-arm 21, 10W)`. The help (`?`) has a re-arm and an
  A/B note on dip26 runs.
- CPU: O(1) a record (the tries and their landings still read by substring); the A/B summary (its percentiles) is rebuilt
  at most every 5 s while the Engine tab shows it (0.8 ms on r38's 38 minutes); an old run's load is unchanged within
  noise (r37, 145 MB: 0.53 → 0.55 s CPU).

### Filters tab (key `8`, 10-30)

The owner: "how many winners and losers we skipped live, with their reason and how much each filter +- saved us or cost
us". A port of `ops/strategies/presend/prevent/forward/filters_report.py` (equal to it to 1e-9 SOL on run 40, tested)
and of `loss_brief.py`'s per-fill rules (`internal/core/filters.go`, `internal/ui/filters.go`).

- **Table**, one row per filter, tagged **LIVE** (it changed what the engine did) or **LOG** (log only, would-have):
  filter | **verdict** | **net saved** = minus what the blocked would have made (green = saved us money, red = cost us) |
  **prec** = the losers among the marked items that have a value, % (green >= 60%, yellow >= 50% = a coin flip, red below) |
  blocked | would win n / SOL | would lose n / SOL | why (the verdict's reason; >= 113 columns). 76–99 columns: the
  counts without the SOL sums; phones: 4-cell verdicts (`NEW` = LIVE new, `LV32` = LIVE dip32, `DISM`). **Verdicts (11-03)**
  come from FILTERS-3 (`ops/strategies/presend/filters3/tune/tune.json` "verdicts", `build/DIP32.md`), one table in
  `internal/ui/filters.go` (`fltVerdicts`, key → group + label + a 3–6 word reason, easy to edit): create-slot / QUIET /
  age-1 / 10-sec = KEEP; circuit breaker / creator loss = LIVE new; bad creator = LIVE dip32 (superseded by the live
  creator ledger); creator unfollowed / group risk / QUIET3-A / fresh holders = LOG; safe sell timer / holder clock /
  landing guard / ctx85 = DISMISSED; the deeper limit has none (`–`). The **`QUIET3-A (log)`** row is left out when QUIET3-A runs live (the
  run_start's `presend_live` has `"quiet3a": true`, or the run has a `quiet3_a` skip): the log rule can then never fire
  (it stays only if it marked a fill anyway). Rows sort by verdict group (KEEP / LIVE first, then
  LOG, then DISMISSED) and by net saved within a group; the DISMISSED rows fold into one line (`▸ 3 DISMISSED  d show`:
  their net, W / L summed over the rows) that `d` expands. The LIVE / LOG tag still says how this run used the filter
  (it decides paper vs real fills and which unique total it is in). A two-line legend under the totals: net / prec /
  verdict, then how LIVE and LOG rows are scored (and the bad-creator seed). LIVE rows are a **paper estimate**: QUIET / create-slot / age-1 / 10-sec skips of a T2 trigger
  scored on the main shadow's window on the same trigger (row c `net_cheap`, scaled live size / shadow size); the
  **deeper limit** (only when the run used it) = T2 windows that tried below 0.875x and never filled, scored the same
  way, plus a line with its deep fills' real P&L vs their shadow paper (the gain) and its NET = blocks + gain. LOG rows
  are scored on the **real fills** (`presend_live_realized`): bad creator (with the ledger seed; without one "this run
  only"), safe sell timer, group risk, holder clock (approx), ctx85 (only without the deeper limit) and the **landing
  guard** (`ann.guard.block`, dip30+; older runs show `n/a (dip30+)`).
- **Totals are unique (10-31)**: the rows count a trigger / fill once per rule that has it, so the totals do not add the rows.
  **LIVE total (unique triggers)** = each skipped / refused trigger once (by trigger sig; on r40 / r42 the LIVE rows turn out
  disjoint, the dedupe guarantees it), **LOG total (unique fills)** = each real fill (w, mint) once, whatever number of LOG rules
  flagged it (the rule rows overlap heavily: r42 has 16 flagged fills but the five-six rule rows add up to 34), and
  **ALL total** = LIVE + LOG. The two sets are disjoint (a skipped trigger never became a fill), so ALL is their plain sum;
  LIVE is paper, LOG is real fills, so it is an estimate. The per-row numbers are unchanged. `--snapshot` prints the three
  lines; `--json` has `live_total`, `log_total` (now unique), `all_total`, `live_total_rowsum`, `log_total_rowsum`,
  `live_dup`, `log_dup`. `filters_report.py` prints the same three lines last (`LIVE total (unique triggers)` ...), tested
  against Go on r40 (fixture and full file).
- **Trades: yellow dot and `x`**: a real position that at least one LOG rule would have blocked has a yellow `●` (`*` with
  `--ascii`) in its own 1-cell column after the selection marker (the overview's LAST TRADES too, 11-03: first column) (only when the run has flags; on a table too tight for it the dot
  replaces the last cell of the type column). `x` (Trades) shows a **BLOCKED BY** panel under the table for the selected trade: every
  rule with its numbers, e.g. `safe sell timer (holder 5ThrZRSQ 7.5%, hz3 0.91) · group risk (11.1% = 5ThrZRSQ 7.5% +
  85YwZaQa 3.6%) · holder clock (holder 5ThrZRSQ 7.5%, h3 0.90) · landing guard (guard set 15.5% at landing)`; an unflagged
  trade says `no filter would have blocked this trade`. The trade's details (Enter) show the same under `blocked by`. The dot, `x`,
  the details and the Filters list all read the same `FiltReport.Flag(w, mint)` item (one source of truth). LIVE-blocked triggers
  are not trades: no dot.
- **Shadow rows (`v`)**: the skip list hides the LIVE rows (scored on the shadow window) by default, with `+N shadow (v)` in its
  header; `v` shows them. Picking a LIVE filter / `LIVE` with `f` shows them regardless. The list's W / L / SOL follow what is
  visible; the table above always counts everything.
- **Skip list** (newest first; `o` / `O` sort like Trades): time, LIVE / LOG, the filter, T2 / RA, the mint (GMGN link),
  WIN / LOSE, SOL, and for LIVE rows **move** (11-03). A LIVE skip whose shadow window never filled is **`no dip`** with SOL
  `0.000` (dim: the trade would not have happened, nothing saved or lost; it sorts as 0 between WIN and LOSE); `n` shows /
  hides these rows as before. **move** = the shadow window's price move from the engine's shadow `presend_disarm` record
  (`"move": {"max_pct", "min_pct", "n"}`: the highest / lowest price, % vs the trigger's post price, over the token's
  trades in the window), found like the score (trigger sig -> shadow w), shown rounded `+35/-8%` (`0` unsigned), `0 trades`
  when nothing traded, `–` when the record has no "move" (runs before the engine logged it); blank on LOG rows; the column
  is there only when the list has a LIVE row (`v`, or `f` LIVE / a LIVE filter) and the screen has >= 76 columns. A LOG row is one real fill with **every** rule that would have blocked it, e.g. F36E6Xcs (-0.121):
  `safe sell timer, group risk, holder clock` (phones: `ST+GR+HC`). `f` filters by LIVE / LOG / one filter, `n` adds the
  blocked items that would not have filled (no shadow fill), `enter` opens a LOG item's trade, `c` copies the mint.
- Live: the table follows the .jsonl as it grows (recomputed only when a filter record came).
- `--snapshot`: a `filters` section (the script's table, the deeper-limit gain, the totals, the latest 5 LOG blocks);
  `--snapshot --json`: `filters` with `rows` (a not-logged rule has `na: true` and null numbers), `deep`, the totals and
  `items` (every scored skip / block with its `rules`).
- Tests: `internal/core/filters_test.go` (r40 trimmed to the records the table reads, `testdata/filters`, against the
  script's rows at full precision with and without a seed; `DIPMON_R40=path` also checks a full run file; F36E6Xcs
  appearing live; the landing guard on synthetic dip30 records), `internal/ui/filters_test.go` (golden screens, keys).

## Keys

| key | action |
|---|---|
| `1`–`8`, Tab, Shift-Tab, a click on the tab bar (mouse on) | tabs: Overview, Engine, Regular, Trades, Health, Log, Config, Filters |
| `f` / `n` (Filters) | the skip list: all → LIVE → LOG → each filter; `n` shows / hides the LIVE skips whose shadow window never filled (`no dip`, SOL 0.000); `v` shows / hides the shadow-window (LIVE) rows |
| `d` (Filters) | the table's DISMISSED filters: one summary line (count + their net summed) ↔ their rows |
| ↑ ↓ PgUp PgDn Home End, the mouse wheel (mouse on) | scroll (Trades: move the selection; Log: End = follow the tail again) |
| Enter / Esc, a click on a trade (twice: details; mouse on) | Trades: details of the selected trade / back |
| `f` | Trades: all → pre-send → regular → wins → losses → open; Log: important ↔ all |
| `o` / `O` | Trades: the next sort column / flip the order (the header shows it) |
| `x` (Trades) | which filters would have blocked the selected trade (the yellow dot ●): a BLOCKED BY panel under the table |
| `c` (or `y`) | Trades and the details: copy the selected mint to the clipboard (OSC 52; tmux needs `set -g set-clipboard on`) |
| `M` | mouse capture on / off (default off: the terminal selects text and opens links; on: tab clicks, the wheel, row and header clicks) |
| `/` | Trades: find a mint (Enter keeps the filter, Esc clears it) |
| `w` | Log: wrap long lines |
| `s` | the card's scope, with its ATH / low and the chart: this run ↔ today (all runs of the current PKT day on this node) |
| `S` | session scope: all sessions → session 1 → 2 … (a run restarted into the same log has several) |
| `u` | swap the primary unit (SOL ↔ USD) |
| `p` | pause the screen (data keeps loading; closed trades still ring) |
| `r` | refresh the SOL/USD price now (a spinner until it arrives) |
| `+` / `-` | refresh faster / slower (0.5, 1, 2, 3, 5 s) |
| `a` | animations on / off (`--no-anim` starts with them off) |
| `m` | mute / unmute the bell |
| `?` / `q` | help / quit |

## Selecting, copying and links (v3.1)

Mouse capture is off by default, so the terminal's own selection works (drag to select, the terminal's copy) and so do
its link clicks: in Ghostty (and iTerm2 / kitty / WezTerm) Ctrl-click (Linux) / Cmd-click (macOS) opens an OSC 8 link
(mints → `https://gmgn.ai/sol/token/<MINT>`, signatures → Solscan `tx`, the token → Solscan `token`, a leader's full key
→ Solscan `account`); the details also print the full URLs, which the terminal's plain URL detection finds as well.  With
capture off, terminals that use alternate-scroll mode turn the wheel into ↑ / ↓ (moving the selection). `M` turns capture on (tab / row / header clicks, the wheel); while it is on, Shift-drag (most Linux terminals)
or Option-drag (iTerm2, Terminal.app) still selects. `c` writes the selected mint to the clipboard with OSC 52 (Ghostty,
iTerm2 with "Applications in terminal may access clipboard", kitty, WezTerm, Windows Terminal; through SSH too; tmux:
`set -g set-clipboard on`). Terminals without OSC 8 show the text without the link; `--no-links` leaves the links out
(as do `--ascii` and `--no-color`).

## Sound

One terminal bell (BEL) per closed trade, the only sound that reaches your own terminal over SSH; at most one bell per
2 s (a burst of closed trades is merged into one bell); never for the trades read at start. `--sound all` (default),
`wins` (P&L > 0), `big` (|P&L| ≥ 0.03 SOL) or `off`; `m` mutes; the footer shows `♪ all` or `- muted`. `--notify` also sends
a desktop notification (OSC 9) for big trades.

- **Mac**: System Settings → Sound → Alert sound: pick **Pop** (short and quiet), alert volume to taste.
  **Terminal.app**: Settings → Profiles → Advanced → Bell: tick **Audible bell** (untick "Visual bell" if you only want the
  sound). **iTerm2**: Settings → Profiles → Terminal → untick **Silence bell** (and choose "Show bell icon in tabs" if you
  like); `--notify` notifications appear in Notification Center.
- **Phones**: Blink / Termius / JuiceSSH vibrate or beep on BEL depending on their notification settings.
- tmux passes the bell on with `set -g bell-action any` (and `visual-bell off`).

## Accounting (= the Python dipmon v1 = `ops/dip/report/make_run_report.py`)

All sums in lamports, per engine session, then summed (the definitions are the Python dipmon's, line for line):

- **pre-send net** = Σ `presend_live_realized.pnl` + Σ `presend_live_ata_close.delta` (ok ones: rent back) − failed-attempt
  fees (Σ `presend_attempt_land.fee` where `res != "ok"`; the larger of that and the engine's own counter is used).
- **regular** = the log's `REALIZED mint=… pnl=…` of each filled buy (matched to that mint's buys in order) + every failed
  buy at its tx fee (the landed buys' fee, 505,000 lamports). A fill without its REALIZED line yet shows the feed estimate,
  marked `~`.
- **run P&L** = pre-send net + regular; **per hour** = run P&L / the time since the first session started.
- **wallet now (est.)** = the current session's START BALANCE + its P&L; **kill-switch distance** = that − the kill level.
- **The card** (v3): Profit = Σ of the winning P&Ls (each pre-send realized record, each regular fill), Loss = Σ of the losing
  ones, rent = the pre-send rent back, fees = the failed tries' fees (as above) + the failed buys' fees; so
  `Profit − Loss + rent − fees` = the run P&L exactly. Buy / sell txns and volume are the landed records: `presend_live_fill`
  (`sol_in`) + `buy_land` (`sol`), `presend_live_sell_land` + `sell_land` (`sol`). **Today** books each item in its minute
  (a fill's P&L and rent at its booking minute, a failed try at its try, a failed buy at the buy, the engine's extra fee count
  at the session's end), so its card adds up the same way and equals what the runs booked that day.
- **ATH / Low** (v3) are the highest / lowest points of the cumulative P&L a minute that the chart draws (the first minute at
  that value; the run's series is the Python dipmon's, its `series_hi` / `series_lo`), **from ATH** = the series' last point −
  the ATH. The day's series adds every run's minute bookings (as Today's card) from the first run's start that day (midnight
  at the earliest) and ends at the day card's net.

## Latency (v3, display only: no money figure uses it)

| | pre-send fill (its filling try's `presend_attempt_land`, by sig) | regular buy |
|---|---|---|
| d→land | `ms_after_d_a` (else `ms_after_x_a`) | `buy_land.rx_ms_after_dump`; a failed buy: the timing record's `buy_first_rx − dump_first_rx` (the same clock: within ~1 ms of `rx_ms_after_dump` where both exist) |
| s→seen | `ms_send_to_rx` | the timing record's `fire_to_seen_ms` (t_fire → our buy seen) |
| blk | `slots_after_send` | `buy_land.slots_after_dump`; a failed buy: the timing's `clock2.buy_slot − dump_slot` |
| details | client (the landing leader's), leader (its `presend_attempt`), path, try `n` of the window's sent tries, `n_between`, the dump's drop / price | client, leader, route, path, decision / reaction / exec lag |

The Engine tab's summary reads every `presend_attempt_land` by substring (never decoded; 15,771 in r28): every seen
try's send→seen and `slots_after_send`, and for the fills (`res` ok) and the 6042 tries the dump→land when the dump in
the record met the drop rule (`d.p_rel ≤ 1 − presend_live.drop`, 0.88 for 12%), by the leader client family. Memory
stays bounded: sparse histograms (0.1 ms buckets below 1 s; quantiles interpolate like numpy's default, the median of
an even count = the mean of the middle two).

## Safety

Reads only: the two run files, the budget file, the other runs of the day (Today, on `s`; dipview: every run file of
the directory), `/proc` (the engine's cmdline /
stat / statm, meminfo, loadavg), statfs. Never writes to them, never sends a signal, never calls an RPC, never opens `.env`,
keystores or configs. Only a fixed list of numeric / name flags of the engine's command line is kept (never paths, URLs or
keys); log lines are cleaned (control / wide / emoji characters, `key=` / `token=` / `user:pass@` masked) before display.
Incremental tails (offset kept, a partial last line held until its newline, truncation / replacement → a clean reload);
the high-volume records (tries, try landings, dumps, tapes, shred records) are counted by substring without a JSON
decode; memory is bounded (aggregates, the trade list, 3,000 log lines). The initial load reads 512 KB chunks and
sleeps after each (≤ ~50% of one core). The price: Binance, then CoinGecko, every 60 s, 5 s timeouts, cached in
`/tmp/dipmon-solusd-<uid>.json` (shared with the Python dipmon).

## Charm components, and where

- **Lip Gloss v2** (the backbone): every style and the adaptive light / dark palette (`LightDark`, from Bubble Tea's
  background-color query); rounded borders for the panels (with their titles set into the top border); `JoinHorizontal`
  / `JoinVertical` / `Place` / `PlaceHorizontal` for the grid and the splash; `Blend1D` for the wordmark's gradient, the
  progress bars, the fading row highlight and toast, and the chart's pulse; the **table** renderer for the trades (zebra
  rows, the selection, per-cell green / red) and the small tables (exits, clients, send paths, RPC latency, sessions); the
  **layer compositor** for the help screen over the frame; hyperlinks for solscan.
- **Bubble Tea v2**: the program (alt screen, mouse cell motion, window title as declarative `tea.View` fields), the
  background-color query, `tea.Raw` for the bell and OSC 9, `WithFPS(15)` (the renderer's frame cap; an unchanged
  frame is not redrawn).
- **Bubbles v2**: `help` + `key` (the help bar and the `?` screen are generated from the key map, per tab), `spinner`
  (loading, the price refresh), `progress` (gradient bars: run time, fills / fee budget, kill-switch distance, the splash),
  `viewport` (the Log tab), `textinput` (the `/` mint search).
- **Harmonica**: the hero number's spring when a trade closes.
- **ntcharts v2**: the P&L line (its canvas and braille grids, one per sign), drawn once per change and cached.

## Performance

Measured by `tests/perf.py` on this dev machine (AMD Ryzen 7 9700X), 80x24, 1 s refresh, the default load duty, the
Python dipmon v1 measured the same way (`--python`):

| case (CPU = % of one core) | Go dipmon v3 | Python dipmon v1 |
|---|---|---|
| initial load, AMS r24 (59 MB records + 2.2 MB log) | 0.75 s wall, 0.26 s CPU, peak 48% | 0.75 s wall, 0.27 s CPU, peak 48% |
| after the load, finished run, 60 s at 1 Hz (r24 / r26) | 0.127% / 0.119%, RSS 27 / 25 MB | 0.141% / 0.120%, RSS 41 / 40 MB |
| following r26 live at the engine's rate (1x, fake engine) | 0.159%, RSS 24 MB (`--no-anim`: 0.153%, the same within noise) | 0.118%, RSS 40 MB |
| following at 10x the rate (a stress case: a trade closes every few s) | 0.404%, RSS 25 MB | 0.139%, RSS 40 MB |
| `--snapshot` on r24 | 0.41 s wall, 0.21 s CPU, max RSS 23 MB | 0.80 s wall, 0.30 s CPU, 40 MB |

(With the latency: reading every try's landing by substring adds ~8% to the initial load and ~2 MB of histograms; a
run measured while the machine was busy with other jobs gave up to twice these CPU figures, so compare on a quiet
machine.)

Half the memory and half the snapshot time of the Python dipmon; the steady CPU is the same order (~0.12–0.15% of a
core; Bubble Tea's 15 fps frame ticker is most of Go's idle cost). At 10x the closed trades keep the highlight / toast
/ pulse animating most of the time (the Python dipmon has none); still far under the 2% target.

Animations run at 15 frames a second, only for ~2 s after a trade closes; otherwise one redraw a second, and a redraw
reuses the body (and the chart, the trades table, the config grid and the bars) when nothing it shows has changed. On the AMS node (2 cores, both busy with the engine) each
operation is slower and nice 19 makes dipmon wait for the engine; the steady state stays far below the 2% target.

## Tests

```sh
sh ops/tui-go/run_tests.sh       # everything (QUICK=1: follow at 200x; FOLLOW=0 / PERF=0 skip those; PERF_PY=1 adds Python)
```

- `go test ./...`: the tail (partial lines, truncation, replacement, small chunks) and a concurrent writer under `-race`;
  Python-exact formatting (float repr, rounding, thousands, `json.dumps` escapes, PKT times, wrapping); garbage / broken /
  huge lines never panic; **the card on every local run**: `profit − loss + rent − fees == the run P&L` and the buy / sell
  counts and SOL equal the records (scanned independently with `encoding/json`); **Today** on every AMS day: adds up and
  equals the minutes' bookings; **ATH / low** on every run and session scope: the series' first extremes = the Python
  dipmon's `series_hi` / `series_lo`, the JSON fields equal, from ATH ≤ 0; **the day's series** on every run's day:
  minute by minute equal to an independent sum of every run's bookings, ending at the day card's net; **latency** on r27
  and r28: every figure of the Engine tab's summary (all and per client family: counts, blocks, p10 / p50 / p90) and every
  fill's / regular buy's own latency against an independent `encoding/json` scan of the records, r28's medians against
  the owner's measurement (fills 34 ms, bounced 307 ms after the dump); **golden screens**: 11 pages (7 tabs, help, a
  trade's details, the splash, the today card) × 5 sizes (200x35, 160x50, 120x40, 80x24, 50x30) of r27, and r28's
  Engine / Trades / details, every frame exactly filling the terminal; `--ascii` pure ASCII and `--no-color` without
  colors on every page and size; **resize + keys + mouse** through 18 sizes down to 1x1 (no panic); **a run followed
  live** (r27 split in two): highlights, toast, pulse, hero spring, the bell (rate-limited, never in the load) and the
  final numbers.
- dip24 (v3.2): `TestDip24Lines` / `TestDip24Variants` / `TestNoDip24OnOldLines` (core: real r36 lines + the pause /
  resume / lock-fire lines in the engine's format; capped / lock-none / regular off; a dip20 log gets none of it) and
  `TestGoldenDip24` (ui: r36 frozen copy in `/home/it/sniper-data/tui/runs-dip24`, overview / pre-send / regular /
  health / config × 5 sizes = `testdata/golden/r36_*`, the dip24 figures on them, `--ascii` pure ASCII).
- dip26 (v3.3): `TestDip26Lines` (real r38 start / status lines: the REARM ON setting, the caps, the `rearm:` /
  per-path / not-sent / acks parts; SEND-PATH UNHEALTHY / RECOVERED for astralane-ps and helius-ps in the engine's
  format), `TestDip26Slice` (80 real r38 records in `internal/core/testdata/dip26_r38_slice.jsonl`: every T2 / re-arm /
  A/B figure, the sums, the trades' sizes and paths, items, snapshot, JSON), `TestDip26Gaps` (the refused-tick rule and
  the 10-minute alert), `TestDip26R38` (the frozen copy of r38's first 38 minutes in
  `/home/it/sniper-data/tui/runs-dip26`, md5 de03d4c9 / 8c4a4524, against an independent `encoding/json` scan: T2 /
  re-arm money and counters, every A/B figure per path, fills and P&L by fill path), `TestNoDip26OnOldLines`,
  `TestGoldenDip26` (overview / pre-send / trades / health / config / details × 5 sizes = `testdata/golden/r38_*`,
  content checks, `--ascii`), `TestDip26ResizeKeysSort` (21 sizes, keys, the type / via sort, the help notes).
- `go test -race ./internal/...`: the tail and reader, the price goroutine, the UI.
- `tests/parity.py`: Go `--snapshot --json` == the Python dipmon v1 (pinned in `tests/oracle/`, md5-checked) on every field
  of every local run (AMS r9–r28, FRA r1–r25; r28 from `/home/it/sniper-data/tui/runs`), the text snapshots line by
  line, and running copies (`--assume-running --now`, incl. the dip20 QUIET lines) byte for byte; the v3-only ATH / low fields and text line are checked against the
  oracle's own `series_hi` / `series_lo` and then left out of the comparison.
- `tests/follow.py`: AMS r26 and r27 replayed at 50x into a temp dir with a fake engine process (dipmon finds it by its
  `--dip-log`) and records split before their newline; the UI follows in a pty (`tests/ptygo.py` + `tests/vt.py`, a small
  VT screen) while keys are pressed; snapshots every 15 s (status, counts never go backwards); at the end the UI's own
  numbers (`--exit-json`), a final snapshot, the Go and the Python snapshots of the finished file are equal; every trade
  closed after the load rang (one bell per 2 s at most, bursts merged), none of the loaded ones did, and the BEL bytes on
  the pty match. First a copy whose engine dies before DIP DONE must show ENGINE GONE.
- `tests/perf.py`: the CPU / RSS figures above.

Last full run (2026-10-30 ~02:50–03:15 PKT, v3.3, `sh run_tests.sh`, on a busy machine: load average 5–14 from other jobs):

- build: static, `sha256 bdbe7ab4e6f64ceeacd898eaee03cf6c30903c023918fdd2e7d224f82580e5e8`; `go vet` clean; `gofmt` clean.
- `go test ./...`: core + ui pass: the older goldens unchanged (r27 55, r28 15, r36 25 screens), the new r38 ones (30) and
  the dip26 tests above. `go test -race ./internal/...`: pass.
- parity: 50/52 runs identical; AMS r36 / r37 differ from the Python v1 oracle on dip24 fields only (the build `dip24`
  vs `dip20`, `no limit` vs `?`, the dip24 config items and `dip24` JSON object; every money field equal): the same
  with the previous binary (since the dip24 support, 10-29).
- dipview in a pty: ALL PASS. follow at 50x: r26 / r27 pass.
- perf: PASS (r24 load 0.39 s CPU, after 0.16% of a core; following 1x 0.17%, 10x 0.40%; `--snapshot` 0.24 s CPU; the
  previous binary measured right after: 0.28 s, 0.15%, 0.18%, 0.42%, 0.52 s: machine noise either way).
- before / after on every local run (53: AMS r9–r37, FRA r1–r28, r28 and the r36 frozen copy), the previous binary vs
  this one: `--snapshot` text, `--json`, `--json --extra` and every tab / page at 5 sizes (+ 2 sizes as running):
  identical but for the help's corner (`dipmon 3.1` → `dipmon 3.3`) and, on FRA r25 / r27, the order of two Health
  send paths with equal totals (it comes from a Go map: the previous binary alone flips it between runs).
- AMS (read-only, `/tmp/dipmon-go.new`): `sudo /tmp/dipmon-go.new --run 38 --snapshot` on the live run, 0.38 s CPU, 20 MB.

Previous full run (2026-10-28, v3.1, `DIPVIEW_DATA=<real FRA + AMS run files copied read-only> sh run_tests.sh`):

- build: static, reproducible (`sha256 fb9bf0fbcbb5afacd5efabf0b47a9c8e2d5a729f9591c36a3751b80324335aaf`); `go vet`
  clean; `gofmt` clean.
- `go test ./...`: core + ui pass: the goldens (55 + 15 screens, re-made for v3.1 and reviewed), resize + keys + mouse
  through 18 sizes incl. `o` / `O` / `c` / `M` / `u`, and the v3.1 tests: **sort** (every column × both orders on r27:
  rows ordered by the key's value, missing last; the default = the old newest-first order; `o` ×4 + `O` = P&L
  ascending, shown in the header and the title; a header click), **running total** (on all 39 local runs: the last
  trade's total + the fees booked after it = the run P&L, to the lamport), **unit switch** (size `$65.60`, total
  `+$110.19`, `size $` / `total $` headers, back with `u`; the overview's last trades too), **config blocks** (overview +
  Config tab at 80 / 120 / 200 columns: the five blocks, every field of the old grid, nothing wider than the terminal,
  every config item in a block), **links / copy / mouse** (r28: the mint's GMGN OSC 8 link in the table, GMGN + Solscan
  token + buy tx links in the details, `--no-links` none, mouse off by default and on with `M`, `c` → clipboard),
  **dipview** (real run files of both nodes and a log-only run: every run listed, names / regions / order, each run's
  numbers = dipmon's `BuildView`, the screens fit at 200x35 / 120x40 / 80x24 / 50x30, Enter picks the run).
- `go test -race ./internal/...`: pass.
- parity: identical to the Python dipmon v1 on every local run (money untouched by v3.1).
- `tests/dipview_pty.py` (a real pty): the list, the overview, no mouse capture, Enter → dipmon, OSC 8 GMGN links in
  Trades, OSC 52 on `c`, `M` turns capture on, `q` back to the list, `q` quits (exit 0): ALL PASS.
- follow at 50x: r26 / r27 pass (the pty's VT helper now holds OSC strings longer than 64 bytes across reads: an OSC 8
  link cut by a read had made its terminating BEL count as a bell).
- perf: PASS (load 0.75 s wall / 0.25 s CPU on r24; after the load 0.12% of a core, live 0.15%, 10x 0.40%; RSS 23–26 MB).
- on the nodes (10-28): FRA `sudo dipview --list` read all 27 runs (≈ 350 MB) in 12 s wall / 6 s CPU at nice 19
  (r27 shown RUNNING with the green dot); AMS the same; `sudo dipmon --snapshot` unchanged.

## Build

`sh ops/tui-go/build.sh` → `/home/it/sniper-data/tui/dipmon-go` + `.sha256`: Go 1.27.2 (user-local in
`/home/it/tools/sdk/go`, the official tarball, its sha256 checked against go.dev's), `CGO_ENABLED=0 GOOS=linux GOARCH=amd64`,
`-trimpath -ldflags "-s -w -buildid="`, `-mod=vendor` (`vendor/` holds every module, pinned in `go.mod`), `GOPROXY=off`:
the same sha256 on every build. Modules: `charm.land/bubbletea/v2` v2.1.0, `charm.land/lipgloss/v2` v2.0.6,
`charm.land/bubbles/v2` v2.2.1, `github.com/charmbracelet/harmonica` v0.2.0, `github.com/NimbleMarkets/ntcharts/v2`
v2.8.0 (each the newest stable release at least two weeks old).

Layout: `main.go` (the command line), `internal/core` (tails, the model, the accounting, the view, the snapshot / JSON, the
engine / price / system probes, the card and today; `dip24.go`, `dip26.go`: those engines' lines and records),
`internal/ui` (the app, the theme, the wordmark, the screens, the chart, the trades table and its sort / running total
(`sort.go`), the config blocks (`cfgblocks.go`), dipview (`dipview.go`), the re-arm / A/B sections (`dip26.go`)), `tests/` (parity, follow, perf, the pty and VT helpers, the pinned oracle, `ans2png.py`), `screens/`
(`sh make_screens.sh`: text screenshots of every tab of r27 ended / live / warming up, colored `.ans` copies, and `png/`
images of a few for a phone: DejaVu Sans Mono on a dark background, roughly what a terminal shows).

## Known gaps

- Not yet run on the nodes: the CPU / RSS figures are from this dev machine; the 2-core AMS node is slower and busy, and
  nice 19 / idle I/O keep dipmon behind the engine there.
- Bubble Tea's renderer ticks at its frame rate (15 a second) even when idle (it skips unchanged frames): about 0.07%
  of a core of the idle cost. `DIPMON_FPS=n` overrides it (diagnostics).
- The palette follows the terminal's answer to the background-colour query; a terminal (or an old tmux) that does not
  answer gets the dark palette.
- The mouse is not captured unless `M` / `--mouse` (v3.1): without it tab / row / header clicks and the wheel's
  scrolling are the keyboard's (the terminal may turn the wheel into arrow keys).
- The running total subtracts the failed pre-send tries' fees by minute (they are booked per minute): within a minute the
  first trade carries that minute's fees; a try failed after the last trade shows only in the hero.
- dipview's USD is at today's SOL price (the price of the run's time is not recorded); its first look at a large
  directory reads every run once in the background (FRA's 27 runs, ≈ 350 MB: ~6 s of CPU at nice 19).
- `--notify` (OSC 9) works in iTerm2, WezTerm, kitty, Ghostty and Windows Terminal; Terminal.app ignores it; inside tmux it
  needs `set -g allow-passthrough on`.
- Log lines read in the initial load carry only their minute (`~4:32 PM`); lines that arrive live carry the exact time.
- Today (the `s` scope) covers this node's runs directory only (AMS or FRA, not both).
- Latency needs the engine's newer records (`ms_after_d_a`, `ms_send_to_rx`, `slots_after_send`, the timing record):
  older runs show `–`. A fill whose try's landing record is missing shows its fill record's send→seen only. The tries'
  leaders are kept for the last 1,024 tries (a fill follows its try within a few records).
- The v1 oracle has no card, Today, USD balances or ATH / low: those are checked by identities (profit − loss + rent −
  fees = P&L, the records' counts and SOL, the day's series = an independent sum of the bookings, ATH / low = the
  oracle's `series_hi` / `series_lo`), not against a second implementation.
- A regular trade's minute on the P&L line follows the Python dipmon (the minute its REALIZED line was read, which depends
  on how far the records file had been read): the same as v1, and the day's chart reads the other runs in the same
  512 KB chunks so their minutes match their own runs' charts; live, the minute is the minute it arrived.
- Golden screens freeze the system probes (pid 4242, fixed disk / memory) so they stay stable; the Health tab's live
  values are exercised by the pty tests, not by the goldens.
- The big digits and the wordmark use half / full blocks (▀▄█): phone fonts with poor block glyphs look rough; `--ascii`
  switches to plain digits and a plain "REWIND".

## v5.1 (11-12): skipped tokens in the Trades table

- **Switch `t` on the Trades tab** (off by default): off → **filter skips** → **every skip** (also "busy": another window / position /
  ATA in the way, and "n/a": not a setup, e.g. re-arm with no 6% holder left or the token too old) → off. The skips merge into the
  trades table by time as rows typed `S·T2` / `S·RA`; exit column `skip` (an arm-time skip), `held` (a window that armed but every
  try was withheld: rival gate, bot depth, FP-NOBOT, re-arm fleet, SKIP-2, blocklist per send), `busy`, `n/a`; the path column = the
  filter's name + the shadow window's price move (max / min %). P&L / % = the trigger's shadow window (row c) at the live size,
  calibrated (`~`) when the calibration table is loaded; "–" = no value (re-arm windows have no shadow window; a T2 shadow that never
  filled). The selected skip row always shows a SKIP panel under the table: filter, paper / calibrated value, move, and the record's
  numbers (whale / dump, holders, the ledger / blocklisted wallet, fresh %, mint ledger, creator). Enter does nothing on a skip row.
  The header adds `+ filter skips N  paper W/L sum cal sum`. Trades' own counts / totals stay trades-only.
- **Mint search** (`/`): `%abc%`, `abc%` and `abc` all mean "mint contains abc", on trades and skips alike.
- Code: `internal/core/skips.go` (SkipAcc: every presend_live_skip; Rows joins the Filters accumulator's shadow paper and the
  Filters report's withheld windows), `internal/ui/trades.go` (skipRows, skipCells, skipLines, mintQuery). `--screen WxH --page
  skips | skipsall | find:%MINT%[,skips]` renders it headless. Snapshot / JSON unchanged (r82, r89 identical to v5).
- **Probes on skip rows (11-12, owner: "why don't we get the P&L of the missing ones, didn't we set up probes?")**: each skip row is
  joined to the dip46 probes of its window (same mint, the skip's filter, landed within the window). P&L column: the shadow paper /
  calibrated value when the shadow filled; `no fill` when real probes landed and none would have filled (the trade would not have
  happened: nothing saved or lost); `fill?` when a probe would have filled but there is no priced shadow; `–` only when there is
  neither (re-arm windows, legacy-create tokens, more windows than the probe rate covers). The SKIP panel shows "probes: N landed,
  K would have filled"; the header counts `no fill N`.

## v5.2 (11-12): the Filters table, decluttered (owner: "too much information")

- A **green circle = live** (the filter blocks trades), a **violet circle = log** (it only marks what it would block): no LIVE / LOG
  words, no "(log)" / "[live]" / "(new)" / "(dip48)" suffixes on names (the item list below uses the same circles).
- Gone: the verdict column, "new", the precision column, the raw-paper column, the two legend lines. One legend line on top
  (saved / cal / real / no dip / n/a) and one below (green = saved, red = cost).
- Last column "what" = what the filter does in plain words (`fltWhats`), dropped below ~120 columns.
- A LIVE row with no scored skip says `no dip` (nothing would have filled) or `n/a` (re-arm: cannot be priced) instead of +0.000.
- Dismissed (folded behind `d`): + equal-size group, HYBRID-2.

## v5.3 (11-12): selectable filters, a page per filter

- The Filters table's rows are selectable: the cursor (▸ after the circle) starts on the table; ↑ / ↓ move it, past the last row it
  enters the SKIPPED / BLOCKED list (↑ from the list's first row returns; the list keys f / n / v / o also move it to the list). A
  click selects a row, a second click opens it.
- **Enter opens the filter's page**: its circle, name, mode, what it does, saved (cal / paper / real), blocked, would win / lose, a
  skips line (no dip / paper / cal / probes / n/a) and, for a LOG rule, the real fills it would have blocked; then **everything it
  blocked in the Trades table** (skip rows `S·T2` / `S·RA` for a live filter, the real trades for a log rule), with the SKIP panel
  under it for the selected row. Enter on a real trade opens its details, c copies the mint, esc goes back.
- Code: `scrFilterPage`, `fltPageRows` (internal/ui/filters.go); `--screen WxH --page filterpage | filtersel`; `TestFilterPage`.

## dip52 (11-19): `dipmon-go-52` — P&L by arm kind, PD7 paper, lanes, control state

Additive on v5.3 (the deployed `dipmon-go` 62038759 = this source at 18960aa5). Code: `internal/core/d52.go` (one `D52Acc` + the
per-session `KindRec`), tests `internal/core/d52_test.go` + `testdata/dip52/sample_predl7_records.ndjson` (2 h of real PD7 log
records). The `RUN P&L` line, `--snapshot`, `--file` and every older line are unchanged; on r95 / r96 the text snapshot only
gains the `dip52` lines (and the JSON a `dip52` object).

- **Arm kinds are not hard-coded.** A pre-send window's records carry `"kind"`: absent = T2, `rearm` = RA, `predl7` = PD7
  (dip52), and ANY other string is picked up as it comes (shown upper-cased until `kindNames` in d52.go gives it a name). A
  tagged kind's arm / skip / disarm records are its own (never T2's counters, as in the engine); its fills, wins, realized,
  rent back and failed tries are counted apart, and T2 = the pre-send total minus every tagged kind, so the rows add up to
  the run's pre-send. A try's LANDING record has no kind for anything but the re-arm (engine, dip52): its kind is its
  window's (`w`), learned from the window's tries / fill / end records.
- **Snapshot**: one P&L line per extra kind under `re-arm` (`PD7       +0.0320 SOL ...`; none on older runs), the last-trades
  tag (`PD7`), and four `dip52` sections after the `v5` ones:
  - `P&L BY ARM KIND`: fills / wins / realized / rent back / failed tries (n) / net / tries sent per kind + total; per tagged
    kind its landings by result (`predl7_holder`, `predl7_no_account`, ...) and window ends.
  - `PD7 PAPER` (generic: any `presend_live_<kind>_start / _arm / _result`): would-arms, windows by result, hit rate, price
    limit crossed, armed slots, would-send tries and their cost, PAPER gross per position row (5 / 10 / 20 / 40 / 80 / 150 /
    next) at followers x1.0 / x0.8 / x0.6 for the run's size (and less the tries' cost), the other size in the records, the
    "limit met with the holder above half" class (xcross) and its paper, live windows / why not armed live, the engine's own
    run_end totals. PAPER: never in the run total.
  - `LANES`: per send lane sent / unseen % / non-200 acks % / fills, the whole run and the last 15 min of the file
    (`pathhealth96.py`'s numbers; `ALERT` lines by its rule: >= 50 tries with unseen or bad acks >= 20%).
  - `CONTROL STATE`: the newest filter state's keys grouped LIVE / LOG / OFF (a new key shows up by itself), each paper
    kind's mode (`predl7` off | log | live: the newest of filter state / control file / its records, with the changes and
    refusals), the profit lock's peak / floor / distance, the kill switch's distance, the pause window.
- **TUI**: the Trades table / detail title / event tag use the same kind names; tab 9 Stats shows the four sections on dip52
  runs (a tagged kind, a paper record or a dip52 control key); older runs' screens are unchanged.
- **JSON** (`--snapshot --json`): `dip52: {kinds, paper_<kind>, lanes, control}`.

## dip53 (11-19): `dipmon-go-53` — MH1 PAPER (the Mayhem pre-send, arm kind `mh1`)

Additive on `dipmon-go-52`; on every run without MH1 records the output is byte-identical to it. Code: `internal/core/d53.go`
(fed from `D52Acc.feed`), tests `internal/core/d53_test.go` + `testdata/dip53/sample_mh1_records.ndjson` (the real hour
record of a 3 h engine replay + 155 of its crossed-window records).

- `mh1` → **MH1** in the kind-name map. The engine's MH1 is LOG only (nothing is sent), so MH1 has no row in P&L BY ARM KIND
  unless a later engine tags live records with `"kind":"mh1"` (then the generic kind split picks it up).
- **MH1 PAPER** section (snapshot after the PD7 paper; tab 9; JSON `dip52.paper_mh1`), PAPER and never in the run total:
  windows by end, the qualifying-sell hit rate (crossed / windows), armed slots; the paper net per position row (5 / 10 / 20 /
  40 / 80 / slot end) with BOTH own-impact conventions side by side (`pnl` | `pnl_c`, never one alone) and the fills per row;
  the would-send tries at 3 and 5 per armed slot, their bill at both fee levels, and the paper net of the tries for each
  convention; the send budget (could-have-served share at 3 / 5, free tries/s, armed window-slots); the lead (crossing sells
  seen before execution, average ms); trades fed / dropped (run_end). It sums the `presend_live_mh1_hour` records; without
  one it falls back to the crossed windows' own records and says so (no window total, no hit rate, no send budget).
- **CONTROL STATE**: `MH1 (key "mh1"): LOG | OFF` with the changes and refusals (`presend_live_ledger_mode` `dip53`), and
  `mh1` in the LIVE / LOG / OFF lists from the filter state.
