# BT golden test vectors

Real tokens of 2026-11-20 from the local tape, replayed with the plain-Python reference `../btref.py`. Every expected value was cross-checked against the fast study kernels when the files were written (`index.json` → `cross_check`). PAPER: nothing here was sent.

Written by `../bt_golden.py <preload>`. The model used is in `model.json` (the same trees as the preload named in `index.json`).

## Files

| File | What |
|---|---|
| `NN_<scenario>_<mint8>.json` | one token: its trades in block order and the expected values per active slot |
| `score_vectors.json` | 300 × (14 inputs → score) for the exported model |
| `model.json` | the model: `features`, `base`, `trees`, `cut` |
| `index.json` | list of the token files with counts, and the cross-check result |

## Scenarios

| Scenario | What it shows |
|---|---|
| `filled_bt1_bt2` | both rules arm the state, a dump comes in the window, the paper fills at +20 |
| `filled_bt2_only` | only BT2 arms, filled |
| `filled_bt1_only` | only BT1 arms, filled |
| `armed_no_dump_quiet` | armed, no trade in the 2 slots: the window expires |
| `armed_trade_no_dump` | armed, the token trades in the window but the curve never reaches the limit: the window ends, the new close is judged afresh |
| `dump_recovered_before_landing` | armed, a trade crosses the limit, but 20 positions later the curve is back above it: landed and failed, no position |
| `rearm_then_filled` | armed in consecutive slots (re-armed after each trade), then filled |
| `overlap_with_our_real_fill` | a BT-armed state within ±12 slots of a real fill of our engine on the same token (`our_real_fill_slots`) |
| `not_armed_dump` | a ≥ 4% dump on a token that neither rule armed: nothing happens |
| `second_fill_after_our_exit` | a token that fills, is blocked while the paper position is open, and fills again after the sell |

Every file also contains all the other things that happened to that token before the scenario slot, so most files show several cases.

## Token file

```
{
 "scenario", "mint", "create_slot", "scenario_slot", "model_built", "cut", "bt1": {the four thresholds},
 "our_real_fill_slots": [slots where our engine really filled on this mint, r76..r100],
 "events": [ {"slot", "idx", "k", "bt", "is_buy", "sol", "tok", "user", "vsol", "vtok"}, ... ],
 "slots":  [ {expected values for one active slot}, ... ]
}
```

**`events`**: every landed standard-curve trade of the token from its create to 10 slots after the scenario slot, in block order.
`slot`, `idx` = slot and tx index in the block; `k` = event order inside the tx; `bt` = block time (unix s); `sol` = lamports; `tok` = raw token units; `vsol`, `vtok` = virtual reserves AFTER the trade; `user` = the trader, renamed `w1`, `w2`, … (the same wallet keeps its name).

**`slots`**: one entry per active slot up to the scenario slot = the state right after that slot's last trade.

| Field | Meaning |
|---|---|
| `slot`, `last_event` | the slot; index in `events` of its last trade |
| `state` | the 16 inputs of SPEC.md section 4 as 64-bit values (before the 32-bit rounding) |
| `bt1_arm` | BT1 passes (and age ≤ 7,200) |
| `bt2_score`, `bt2_arm` | the score (inputs rounded to 32-bit first); score ≥ cut (and age ≤ 7,200) |
| `close_vsol`, `close_vtok` | the reference for the window of this state |
| `limit` | `drop_price` 0.0784, `level_vsol` (lamports), `min_out_035`, `min_out_050` (raw tokens for a 0.35 / 0.5 SOL try, fee rate 0.0125), `first_slot`, `last_slot` of the window |
| `next_active_gap` | slots to the token's next active slot (absent at the end of the file) |
| `dump` | only when armed: the first trade of the next active slot (gap ≤ 2) that left `vsol ≤ level_vsol`: `{event, slot, idx, vsol_after}`; `null` = armed but no such trade |
| `window_end` | text, when armed and no dump: no trade in the 2 slots / traded without reaching the limit |
| `fills` | only with a dump: paper cells, keys `"<row>\|<size>"` and `"<row>\|<size>\|stress"`; rows `10`, `20`, `40`, `-1` (next slot); sizes `0.35`, `0.50` |
| `opens_position` | the paper sequence (either rule, row 20, 0.35 SOL): this state's fill opens the position: `{fill_slot, sell_slot}` |
| `blocked_by_our_position` | the state is armed by the rule but our paper position is open (slot < sell_slot): no window |

A paper cell: `{"fill": true, "fill_slot", "vsol_at_fill" (SOL), "tokens" (raw), "exit_slot", "pnl_sol"}` or `{"fill": false, "fill_slot", "vsol_at_fill"}`. `pnl_sol` is after both pump fees (1.25% each), before tx costs. The curve constant in the paper is 3.219e25.

## What a port must reproduce

| Value | Tolerance |
|---|---|
| counts (`nhold`, `nb*`, `age`, `hour`) | exact |
| SOL sums, `vsol`, `pmn150`, `tr_bal` | equal after rounding to a 32-bit float |
| `bt1_arm`, `bt2_arm`, window, `dump` | exact |
| `bt2_score` | ± 1e-9 |
| `level_vsol`, `min_out_*` | exact (integers) |
| paper cells | `fill` exact, `tokens` exact, `pnl_sol` ± 1e-9 SOL |
| `opens_position`, `blocked_by_our_position` | exact |

## `score_vectors.json`

`{"features": [14 names], "cut", "vectors": [{"x": [14 numbers], "score"}, ...]}`. `x` is already 32-bit-representable. score = base + the leaf reached in each tree; at a node go left when `x[f] <= t`.

## Run the reference yourself

```
python3 - <<'E'
import json, sys; sys.path.insert(0, '..'); import btref as R
g = json.load(open(sorted(__import__('glob').glob('01_*.json'))[0])); m = json.load(open('model.json')); S = R.Scorer(m); t = R.Tok(g['create_slot']); ev = g['events']; want = {x['slot']: x for x in g['slots']}
for j, e in enumerate(ev):
    t.on_trade(e['slot'], e['is_buy'], e['sol'], e['tok'], e['user'], e['vsol'], e['vtok'], e['bt'])
    if (j + 1 == len(ev) or ev[j + 1]['slot'] != e['slot']) and e['slot'] in want:
        f = t.features(); w = want[e['slot']]; assert R.bt1_arm(f) == w['bt1_arm'] and abs(S.score(f) - w['bt2_score']) < 1e-9
print('ok')
E
```
