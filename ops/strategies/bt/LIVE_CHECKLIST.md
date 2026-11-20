# BT1 / BT2: run sheet (engine dip57, branch `dip57-bt`)

BT = busy-token dip pre-send. BT1 = four counters, BT2 = the tree-model score. Code: `src/bt.rs` (the rule = the study's
`btref.py`), `src/bin/snipe_engine/ps57_bt.rs` (its header is the reference). Spec: `~/sniper-studies/sniper-w3qvu2/bt/SPEC.md`.
Open points and the readings taken: `QUESTIONS.md`.

Nothing is sent for BT unless ALL hold: the run was started with the kind's flag AND `--presend-live-bt-live-allow on`, AND
the hot key `"bt2": "live"` (or `"bt1"`) was written to the control file WHILE the run was going. A `"live"` already in the
file at the start is held at LOG. Paper says: BT2 is the one for live; BT1 is the log cross-check (BT1 on top of BT2 loses).

Labels: MEASURED = run and seen; INFERRED = from code / spec, not measured.

## 1. What is verified, and how

| Item | By test | By read-only simulation (11-20) | Only a live fill can show |
|---|---|---|---|
| Token state, the 16 inputs, BT1, the BT2 score | all 24 golden tokens: 430 states, 6,880 input values, 300 score rows (1e-9) (`bt::tests`) | - | - |
| Window end, paper cells, the one-position sequence | 158 armed states, 35 dumps x 8 cells x 2 replays, 22 positions (`bt_golden_vectors`, two clock styles) | - | - |
| The engine's own path = the rule | `dip57_engine_path_equals_the_rule_on_golden`: 24 tokens through on_arrival / on_exec, records identical | - | the same on the live feed (gate 1: >= 97% of armed states on both sides) |
| The try's limit (curve <= 0.96 x the close) and min-out | the spec's worked example; `att_plan` against `limit_min_out` in the window, fill and sender tests | a try whose reference is the curve now: pump error 6042 at the buy; one with the curve under the limit: accepted, CU 81,614 | - |
| Slot deadline = the armed slot | every try's `deadline` = its slot (`dip57_sender_loop_dry`) | a past deadline: Lighthouse 6001 at instruction 2 | L1: every fill in the dump's slot |
| STALE-REFERENCE GUARD | `dip57_live_window_arm_move_on_and_ends` (`bt_ref_wait`), `dip57_sender_loop_dry`: no try signed for a slot the executed feed has not entered | - | how many of the 5 tries a slot the guard costs (`ref_wait_ms`, `bt_ref_wait`) |
| A late trade of the state's slot | silenced at once; the same state's new reference moves the window on; a state that fails now cancels | - | how often the feed delivers late (`late.n`) |
| k tries per armed slot, the first at once | `dip57_sender_loop_dry`: 5 in a slot, 80 ms apart, the real sender thread, dry | - | the same with real sends |
| Size 0.35 SOL; the lane's tip; the run's CU values | the try records of the dry sender loop | the simulated try | cost of a landed failed try (gate L6: 5,110 +- 10%) |
| Own-account guard (no second fill) | a try after the fill lands at the ATA create, no second buy | the ATA create is in the simulated try | - |
| 6-slot timer: not the run's 3 slots, no TP / SL / dump exit, no ms timer, no wake-up spin | `dip57_fill_timer_exit_and_accounting` (TP 20% / SL 30% set, price +28% then -40%: no exit; exit at fill + 6) | - | L5: the sell's slot against fill + 6 |
| The sell | the plain sell round, exact tokens, no RPC first | the round trip in one tx: accepted (0.35 SOL in, 0.3298 SOL back for the min-out tokens); an unreachable min: pump 6003 | what the sell really gets |
| One live window per token, moved on in place; cut by a trade in an armed slot; over one slot later | `dip57_live_window_arm_move_on_and_ends` | - | - |
| One position per token across kinds | T2 trigger ends an armed BT window ("superseded") and arms; BT skips a token another kind holds (`blocked_armed`, `blocked_position`, `blocked_ata_open`) and logs it; PD7 / re-arm never blocked by a BT window | - | how often live (the overlap line) |
| Caps: 3 windows, 1 position, own tries per second | window test, sender test, `dip57_priority_and_rate_reserve` | - | - |
| Order and reserve: T2 / re-arm / PD7, then BT, then MH1; half of each bucket left to the others | `dip57_priority_and_rate_reserve` | - | how often the reserve keeps BT out while T2 is busy |
| Pause window respected (default) / `bt_night` | window test and sender test; not one count in the T2 skips | - | - |
| Budgets per kind back to LOG (fills, failed-try fees, loss, minutes, model age); latch | `dip57_budgets_back_to_log_per_kind` | - | - |
| Interlock, start held at LOG, bad values refused | `dip57_flags_and_interlock`, `dip57_hot_key_parse`, `dip57_modes_and_interlock_on_the_probe` | - | - |
| Preload: self-test, refusals, age | `bt_preload_refusals`, `dip57_preload_cases` (the study's sample: 120 trees, 20 rows, 0 difference) | - | - |
| Separate accounting | fill test with the run's ledgers ON: T2 fills / fees / 24 h budget / tables / one-position pause untouched; nothing in the mint ledger, creator / whale / holder ledger keys, fee arm, anti-bait view, shadows, annotations | - | FP-NOBOT / skip2 exclusion is by the record's kind tag (code; no test runs those filters with BT) |
| Flags off = dip56 | `dip57_off_is_dip56`: the recorded passes give the same bytes as the dip56 build (fingerprints MEASURED on fec721c3: 33,656 and 8,005 lines) | - | - |
| CU | - | MEASURED on one live curve: the try 81,614 CU (failed at the buy: 65,051), try + sell 125,371 | r101's CU limit 110,000 is enough for the try |
| Where we land behind the dump, the catch rate, the profit | records only (`presend_attempt_land.bt`, `presend_live_bt_cmp`, dipmon BT LIVE) | - | everything about the edge itself |

## 2. First LOG run (both kinds, with MH1 and WF1 in LOG)

Build the BT preload within 25 min of the start (`bt_preload.py --out /root/dip/bt_preload_rNNN.json ...`, one line
`BT PRELOAD OK`). Launcher `ops/prod/run_dip_prod.sh.dip57`, engine `snipe_engine_dip57`. On top of r101's command:

    --presend-live-wf1 on --presend-live-wf1-preload /root/dip/wf1_preload_rNNN.json
    --presend-live-bt1 on --presend-live-bt2 on --presend-live-bt-preload /root/dip/bt_preload_rNNN.json

(r101 already carries `--presend-live-mh1 on --presend-live-mh1-preload ...`: MH1 stays in LOG without its interlock.)
No `"bt1"` / `"bt2"` key in the control file: absent = log. Nothing is sent for BT, MH1 or WF1.

At the start look for: `DIP57 BT1 / BT2 ... BT1 LOG | BT2 LOG (cut 0.01)` and `BT PRELOAD OK | built ... | 120 trees ...`.
`BT2 OFF (bt2_selftest | bt2_bad_preload | bt2_no_model)` = the model was refused: BT1 still logs, fix the preload.

What the log must show before any live step (SPEC 14; at least 5 days, both rules on). dipmon-go-57, block BT LOG:

| # | Gate | Where |
|---|---|---|
| 1 | State match with the study's replay of the same hours: >= 97% of armed states on both sides, score within 1e-6 | `presend_live_bt_win` (slot, arm, score, x) against the replay |
| 2 | Arm timing: >= 80% of dump windows armed on time | BT LOG "dump windows armed on time"; `ref_wait_ms` p50 / p90 (if the p50 is a large part of a slot, the first tries are lost: see QUESTIONS 6) |
| 3 | Paper match: fills within 15%, P&L within 30% of the replay | row "BT2 alone", fills +20 / sum +20 |
| 4 | BT2: NET +20 at 0.35 SOL >= +3.0 SOL / 24 h without the best 5 fills, positive 4 of 5 days, +40 > 0, stress > 0 | rows NET +20 / stress / NET +40 |
| 4b | BT1: >= +1.5 / 24 h, +40 >= 0 (paper says it will not pass: it stays in log) | row "BT1 alone" |
| 5 | Capacity: at most 3 armed at once in 99.9% of armed slots | "capacity" line |
| 6 | Overlap reported; NET without it >= 80% of NET | "overlap" line |

Also watch: `trades fed / dropped` (dropped must stay 0), `late` (late trades), the model's age (every hour record).

## 3. First LIVE step: BT2 only

Start flags, added to the log run's:

    --presend-live-bt-live-allow on
    --presend-live-bt-size-sol 0.35 --presend-live-bt-k 5 --presend-live-bt-exit-slots 6
    --presend-live-bt-max-windows 3 --presend-live-bt-max-positions 1
    --presend-live-bt-max-fills 100 --presend-live-bt-fee-budget-sol 0.5 --presend-live-bt-loss-cap-sol 0.5

(These values are also the defaults: the interlock flag alone gives the same run. Optional: `--presend-live-bt-minutes N`,
`--presend-live-bt-night on`, `--presend-live-bt-max-per-sec N` (default 25), `--presend-live-bt-cu-limit / -cu-price-micro /
-tip-lamports / -lanes a,b`, `--presend-live-bt-sell-cu-price-micro N`.)

The run starts with both kinds at LOG. To go live, write into the ledger control file (keep `"bt1"` absent or `"log"`):

    "bt2": "live"

The engine answers within about 10 s: `PRESEND LIVE LEDGER MODES dip57: bt2 log -> live ... | LIVE: real BT2 tries are sent now`.
If the key was already in the file at the start it says `HELD`: write `"bt2": "log"`, WAIT for the engine's line, then `"live"`.

Worst case of this step (INFERRED from the budgets): 0.5 SOL of failed-try fees + 0.5 SOL realized loss + one open 0.35 SOL
position, then BT2 is back at LOG by itself with an alert. The run's kill switch, profit lock and breaker count BT's results
too. BT respects the nightly pause window unless `"bt_night": "on"` is written (paper: BT2 makes 10.6 of its 72.5 in those
hours; the owner's call).

What to watch (dipmon-go-57, block BT LIVE; about 28 paper fills an hour, so 100 fills is about 4 hours):

| # | Gate | Line |
|---|---|---|
| L1 | every fill in the dump's slot | LANDING ROW "in the dump's slot N of N" (a LATER one = stop: the deadline guard is broken) |
| L2 | positions behind the dump: p50 <= 20, p75 <= 40 | LANDING ROW p50 / p75 |
| L3 | catch rate >= 60% of the paper +20 fills of the same states | CATCH RATE |
| L4 | price within 1% | PRICE CHECK (our tokens / the paper's formula at the level we landed on) |
| L5 | sells in fill slot + 6: >= 90%, none earlier | SELL line |
| L6 | a failed try 5,110 +- 10% lamports; buy / sell cost <= 0.0018 SOL; no double fill | P&L BY ARM KIND row bt2 (fees / tries), the fills' fee and tip |
| L7 | the stops work | lower `"bt_max_fills"` to the fills so far + 1 once: BT2 must go back to LOG at the next fill |

Other lines to read: `not armed: ...` (why armed states got no live window: `blocked_ata_open` = our account of that token
still open after our sell, see QUESTIONS 13; `pause_window`; `bt_cap_positions`), `due tries NOT sent` in run_end
(`bt_ref_wait` = the stale-reference guard; `bt_reserve_*` = the other kinds had the room; `paused_presend_position` =
another kind held a position).

How to stop: write `"bt2": "log"` (tries stop within 10 s; an open position still exits by its timer). Faster: the run's own
stop. A budget stops it by itself. `"bt2": "off"` also stops its paper.

Profit verdict only after >= 400 live fills (about 14 h): live NET > 0 and live P&L per fill >= 50% of the paper cells of the
same fills (LIVE vs PAPER line). 100 fills prove the mechanics, not the profit (one fill swings +- 57 mSOL).

## 4. Scaling (each a hot key; one change at a time)

| Step | Change | After |
|---|---|---|
| 1 | first step above | L1 .. L7 hold on 100 fills |
| 2 | `"bt_max_fills": 400`, `"bt2": "log"` then `"live"` | the profit verdict (>= 400 fills) |
| 3 | `"bt_max_positions": 3` | no double fill, the cap line quiet |
| 4 | `"bt_size": 0.5` | P&L per fill scales (paper: +114 against +72 over the same days) |
| 5 | `"bt_k"`: only if L2 fails with 5 (paper: 10 tries at +20 beat 5 tries at +40) | L2 again |
| 6 | `"bt_night": "on"` | the owner's call |
| - | BT1 live | only if the log runs pass gate 4b (paper: they will not) |

Budgets grow with the steps: `"bt_fee_budget"`, `"bt_loss_cap"`. A tripped budget needs its key raised, then `"log"`, then `"live"`.

## 5. What a live run costs besides the trades (INFERRED)

- About 104,000 BT2 tries a day at 5 per armed slot; each that lands and fails costs the base fee + CU limit x CU price
  (5,110 lamports with the run's 110,000 / 1,000): at most 0.53 SOL a day, less for every try that does not land.
- One confirmed read of our token account per armed stretch of a token with a try sent (the engine's own check), and the
  read + close after every position.
- BT tries need room above half of the global and the lane bucket: with T2 at 20 tries a slot in a hot minute, BT is the
  one that waits (counted, never an error).
