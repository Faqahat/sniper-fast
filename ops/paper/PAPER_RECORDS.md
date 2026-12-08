# dip70 PAPER — the records (engine `ps70_paper.rs`, the lib `paper*.rs`)

Every record is one JSON line in the run's journal (the engine's writer), `"ev"` first in meaning (keys are sorted in the file).
Amounts: lamports unless the key ends in `_sol` (SOL, float). Paper never changes a decision; these records are its only output.
Nothing below exists unless the control file has `"paper": "on"`.

## paper_model — at the first read, at every reload (mtime), at a refusal
`{"ev":"paper_model","ok":true,"path":"/root/dip/paper_model_v2.json","version":"v2","sha256":"e3b351de..","scheme":["rb","flb"],"offset_mode":"ratio",
  "fit_runs":["r117",..],"kinds":["rearm","t2"],"cells":23,"sell_sets":17,"dead_lanes":true,"sell_by_buy_idx":true,"sell_by_slot_pos":true,"tpsl":{"tp":0.2,"sl":0.2},"t":..}`
A refused file: `{"ev":"paper_model","ok":false,"path":..,"err":"..","in_use":"v2"|null,"t":..}` (the old model stays).

## paper_window — one per window of every arm (live or log), when it settled (its sell horizon passed)
```
{"ev":"paper_window","arm":"t2","name":"T2","mode":"live"|"log"|"dry","w":881,"mint":"..","model":"v2","sha":"e3b351de2cad",
 "paper":"ok",                      // or "unsupported" (then only "why" follows: no number is ever printed for such an arm)
 "crossings":[[478808167,212]],"tries":24,"tries_dead":0,
 "f":0.62,"e_net":1834567.2,"cond_net":3210000.1,"bill":120345.0,"sigma":5123456.0,   // lamports; f = expected fills (0..1)
 "cell":"t2|r2|f1","landing":"own"|"borrowed:*|*|*","sells":"own"|"borrowed","exit":{"kind":"time-ms","ms":125},"tpsl":[0.2,0.2],
 "asserts":["holder_floors","own_balance","slot"],"caps":{"weight":1.0,"why":null},"src":"tries"|"dry_sender","t":..}
```
`weight` < 1: the arm's live caps / one-position rule applied to a log arm's would-window (expected value: the share of the paper's
paths in which the arm was free); `why` = "max_fills" | "max_positions" | "max_windows" | "fee_budget" | "loss_cap".

## paper_pair — live windows only, once the live outcome is final (realized + rent seen, or every try resolved for a no-fill)
`{"ev":"paper_pair","arm":"t2","name":"T2","w":881,"mint":"..","live":{"filled":true,"net":2345678,"tx_behind":31},
  "paper":{"f":0.62,"cond_net":3210000.1,"e_net":1834567.2,"sigma":5123456.0},"t":..}`
live net = dipmon's: realized + rent back − the fees of the failed landed tries.

## paper_status — every 60 s; THE COMMON PER-ARM SHAPE (a monitor lists `arms` as they come: no code per arm)
```
{"ev":"paper_status","model":"v2","sha":"e3b351de2cad","queue":12,"dropped":0,"arms":[
  {"name":"T2","kind":"t2","mode":"live","windows":120,"would_fills":0,"fills":31,"paper_sol":0.210,"sigma_sol":0.180,"live_sol":0.135,
   "paper_fills":29.4,"blocked":0,"saved_sol":null,"trust":"ok","landing":"own",
   "bar":{"n":40,"total_ok":true,"sign_ok":true,"agree_ok":true,"rate_ok":true,"owner_ok":true,"z":0.4,"same_sign":0.86,"sign_ideal":0.89,
          "agree":0.81,"agree_ideal":0.82,"rate_rel":-0.05},"drift":false},
  {"name":"MH1","kind":"mh1","mode":"log","windows":812,"would_fills":40.2,"fills":0,"paper_sol":-0.041,"sigma_sol":0.012,"live_sol":null,
   "trust":"borrowed","landing":"borrowed:*|*|*","bar":null,"drift":false},
  {"name":"LR1","kind":"lr1","mode":"log","windows":0,"trust":"unsupported","why":"reactive arm ..."}
 ],"t":..}
```
- `mode`: "live" (the arm's windows had real tries this run), "log" (its would-windows ran on the dry sender), "dry" (a dry run's tries).
- `would_fills` = Σ f of LOG windows; `fills` = live fills; `paper_fills` = Σ f of the live windows; `paper_sol` ± `sigma_sol` = Σ e_net (live
  arms: of the live windows; log arms: of the would-windows); `live_sol` = Σ live net of the paired windows (null for a log arm).
- `blocked` / `saved_sol`: windows a filter skipped and the paper of those windows (null when not measured).
- `trust`: "ok" (live arm inside the owner's bar), "drift" (live arm outside it: the alarm), "rough" (log arm, own landing in the model),
  "borrowed" (the model has no landing of its own for the arm: the pooled library), "unsupported".
- `bar` (live arms with ≥ 10 windows with a crossing): the owner's bar over the run: TOTAL within max(0.15 ◎, 20 %) or 2σ; same sign and
  fill agreement ≥ the model's ideal − 5 points; fill rate ±15 %.
- Line: `PAPER status: v2 (e3b351de2cad) | T2 LIVE live +0.135 paper +0.210 ±0.180 z +0.4 fills 31/29.4 [bar ok] | RA ... | MH1 LOG paper -0.041 ±0.012 would-fills 40.2 [borrowed] | LR1 unsupported`

## paper_drift — a live arm left the bar (rolling last 200 windows with a crossing, or the run), and when it comes back
`{"ev":"paper_drift","arm":"t2","name":"T2","scope":"last_200"|"run","alarm":true,"n":200,"fills":61,"live_sol":0.41,"paper_sol":1.12,"diff_sol":0.71,
  "sigma_sol":0.22,"z":3.2,"bar":{..},"t":..}` + line `PAPER DRIFT: T2 left the bar over its last 200 crossings: live +0.410 paper +1.120 (z +3.2): the landing model is stale, propose a refresh (paper_fit + paper_check + owner OK)`

## run_end
`"dip70_paper": {"model":"v2","sha":"..","arms":[<the paper_status shape>],"windows":..,"settled":..,"dropped":..,"cpu_ms":..}`

## dip70a — the readers for MC1, PF1 / PF2 and GD-P (paper only; nothing new when "paper" is off)
New inputs the paper thread reads (the writer's tee, `ps70_paper::wanted`): `mc1_arm`, `mc1_window_end`, `mc1_paper`, `pf1_decision`,
`pf1_window_end`, `presend_live_ledger_mode` (the run's MC1 / PF1 / GD keys), `send_profiles` (the lean_only profiles), `gd_grad`,
`gd_paper`; and GD's own PumpSwap stream's trades on its followed pools (`ps70_paper::pool_trades`, rows on the pool's virtual curve
vs = real quote + V, vt = base: `paper_tape::pool_row`).

New fields of `paper_window` (log windows on the dry sender):
- MC1: `"cw"` (MC1's window id), `"tiers": [[spend, price drop], ..]` (try n takes tier n mod 3), `"cut": "superseded"` (a T2 / re-arm arm
  took the token), `"caps": {"weight": 0, "why": "overlap" | "max_windows" | "blocked_position" | "superseded"}` (the live arm would not
  have armed it), `"arm_paper": {"dumps", "fills", "gross_sol"}` (MC1's own mc1_paper rows of that window: a cross-check, never summed),
  `"e_gross"`.
- PF1: `"pf1": {"create_slot", "first_sell": [slot, idx] | null, "after_sell"}`, `"e_gross"`.
- GD-P: `"limit"` (the pool-open price x 0.97), `"cut": "his_sell"`, `"arm_paper": {"triggers", "pre_fills", "pre_x100_sol"}` (GD's own
  "pre" row), `"e_gross"`; `"paper": "no_market"` when no pool trade of the mint reached the paper.
- A live PF1 window on a lean_only profile counts as arm `"pf2"` (name PF2); its `paper_pair.live.land_first` = pf1_window_end's land.first.

`paper_status.arms`: new rows MC1 (`mc1`), PF1 (`pf1`), PF2 (`pf2`, trust "unverified"), GD-P (`gdp`, trust "borrowed"), GD-R (`gd`,
"unsupported": reactive); an arm with its own log paper carries `"arm_paper"` (MC1: dumps / fills / gross_sol; GD-P: triggers /
pre_fills / pre_x100_sol).
