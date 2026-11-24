# WF1 LIVE — what is left for the owner (dip62, 11-24)

Built and tested locally only. Nothing was deployed, nothing was sent, AMS and r107 were not touched.
Labels: [M] measured here, [P] paper, [I] inferred.

## What exists

| piece | where | state |
|---|---|---|
| Guard = WF1 instruction of our snipe-guard (v0.3) | `program/snipe-guard` (`release/snipe_guard_v03.so`, 17,520 bytes) | built, 13 host + 14 VM tests pass, NOT upgraded on chain. `~/sniper-wf1guard` = the standalone reference, not deployed |
| Engine dip62 = dip61 + WF1 live | `~/sniper-dip62`, branch `dip62-wf1live` | all new parts OFF by default; test suite green |
| Launcher | `ops/prod/run_dip_prod.sh.dip62` | staged locally, not copied to AMS |
| Monitor | `ops/tui-go` (dipmon-go-62: WF1 LIVE block) | built locally |

## Decisions the owner must take first

1. **Guard: merged into our existing program** (decided 11-24). It stays upgradeable under the authority `7RbmHNNH…`: a leaked authority key could turn every guard off (WF1 tries would become unguarded buys), as it already could for the T2 guard.
2. **Size for the first step.** SPEC 9.7 says 1.0 SOL (break-even catch 22 %, go-on line 32 %). The launcher's per-buy cap follows the largest size, and the wallet must hold the other kinds' size + 1.0 SOL + 0.06. A WF1 buy is the engine's usual buy (it pays in wrapped SOL like every pre-send try): the wallet's wrapped SOL must cover a T2 position and a 1.0 SOL WF1 position at the same time, because a WF1 position does not pause the other kinds.
3. **Fee budget for the gate** (see step 4): reaching 300 in-band triggers costs about 3.2 SOL of failed-try fees [P].
4. **T2 has priority.** A token with a T2 / re-arm / PD7 / MH1 / BT window or position is never armed by WF1 (`blocked_armed`, `blocked_position`). In the tests a 6 % whale buy armed T2 on the same token first. How many WF1 triggers this takes away is unmeasured: the block shows "our window was armed in the slot N of M".

## Step 1 — upgrade our existing guard program (owner 11-24: "we will merge")

No new program. The WF1 check is a new instruction (op 0x57) of our snipe-guard `CYBERjpcrxMLkZyuvP3D3aEKpvuTKHiwwU8cvT5TudiZ`
(v0.3: `program/snipe-guard/release/snipe_guard_v03.so`, 17,520 bytes, sha `6837a5fb`). Commands, pre- and post-checks and the
rollback: **`ops/guard/UPGRADE_WF1.md`**. The file is 1,744 bytes larger than the programdata's room: the upgrade starts with
`solana program extend` (10,240 bytes minimum: **0.052 SOL locked**; a 0.09 SOL buffer comes back). Old instructions: same
behaviour, +4 CU each. The engine flag is then `--presend-live-wf1-guard-program CYBERjpcr…` (dip62 builds the merged layout).
Do not write `"wf1": "live"` before `sg_ops smoke-wf1` passes: on the v0.2 program every WF1 try fails (fees only).

## Step 2 — lane probe (in EVERY run that may go live)

**r108 finding (11-24).** The first probe showed LANDED 0 / unseen 5 on all four lanes, but all 20 tries were on chain (guard error 1 = `0x59c1c183`). Cause [M on the real transactions, in `wf1_live` tests]: the probe transaction named no account our feeds subscribe to (no pump program), so the feeds never delivered it. The v1 decoders are correct (3 real probe txs, 1 real v1 fill, 1 real v1 fail pass through `parse_wire`, `scan`, the gRPC converter and the trade-event reader). A real WF1 try names the pump program and is delivered. Limit: the gRPC message is re-encoded from the wire bytes (the provider's own bytes cannot be had from public RPC); the AMS feed filter was not read, it is inferred from the repo configs.

Fix (engine after 653fb673): the probe now names the pump program as an ignored read-only account, so it travels the same feed path as a real try. A probe try not seen within 45 s is looked up on chain by RPC and reported as **on chain but not seen**.

**r109 finding (11-24).** The fixed probe was seen, but all 19 landed tries failed `MaxLoadedAccountsDataSizeExceeded` (engine `tx32`). Cause [M, simulation]: the probe carried a 1 MiB loaded-data limit, and SIMD-0186 counts the programdata of every upgradeable program a transaction NAMES, so naming pump adds ~10.5 MB. Real tries were not affected (they carry the run's `--loaded-data-limit` or 16 MiB). Fix: the probe carries the SAME limit as a try (`--presend-live-wf1-loaded-data-limit` / hot key `wf1_loaded_data_limit`; default the run's, else 16 MiB; 13–64 MiB allowed; printed at start as `DIP62 WF1 LOADED-DATA LIMIT`). `tx32` is now its own class `loaded_data_exceeded`; any probe result other than guard error 1 prints a `[STOP]` line and makes that lane unusable.

Mainnet simulation (`sg_ops sim-wf1`, nothing sent, 11-24) [M]:

| case | result | CU | loaded data |
|---|---|---|---|
| probe at 1 MiB (as r109) | MaxLoadedAccountsDataSizeExceeded | 0 | over 1,048,576 |
| probe at 16 MiB | guard error 1 (0x59c1c183) | 1,091 | 10,512,370 |
| full try, 40 watched nobody holds | guard error 1 | 937 | 12,115,235 |
| full try, watched #1 holds (T 1, B 0), min out max | past the guard, buy 6042 | 76,681 | 12,115,469 |
| same, min out 1 | the try FILLS | 93,012 | 12,115,469 |

So: 16 MiB leaves 4.6 MB headroom; a filling try needs ~93K CU (with both account creations), so `--presend-live-wf1-cu-limit` is now 95,000..400,000 and **110000 is suggested** (the run's 100,000 leaves 7 %).

**Hard rule in the engine:** `"wf1": "live"` is REFUSED (stays LOG, one line + record `live held (...)`) unless a lane probe of THIS run ended with at least one try the ENGINE saw land. WF1 then uses only the lanes it saw landing (and of those only the ones in `--presend-live-wf1-lanes`, if given). So the two probe flags stay in every run that may go live.

Add to the usual run command (dip62 launcher), with WF1 log flags as in r107:
```
--presend-live-wf1-live-allow on --presend-live-wf1-guard-program CYBERjpcrxMLkZyuvP3D3aEKpvuTKHiwwU8cvT5TudiZ \
--presend-live-wf1-lane-probe 5 --presend-live-wf1-lane-probe-confirm fees-only
```
- Sends 5 transactions per pre-send lane, 1.5 s apart: our guard with 40 ignored accounts (the first is the pump program's address, never invoked), T = max, last valid slot 0, plus the lane's tip. No buy instruction: nothing can fill. Each landed one fails with guard error 1 (on chain: `0x59c1c183`).
- Cost: **≈ 5,005 lamports per landed try** (tips revert). 5 tries × 4 lanes ≈ 0.0001 SOL.
- The probe ends about 80 s after its last send at the latest. Read the two engine lines `DIP62 WF1 LANE PROBE DONE` and the one after, the record `presend_live_wf1_lane_probe_done` (`lanes_seen`, `live_possible`, per lane `landed_guard`, `unseen`, `on_chain_unseen`), or the dipmon WF1 LIVE block.
  - `lanes the engine SAW landing: a, b`: good. Live may be switched on; only a, b are used.
  - `THE ENGINE SAW NO PROBE TRY LAND`: live stays refused for the whole run. If "on chain but not seen" > 0 the engine is blind again: stop and report. If nothing is on chain either, the lanes do not carry v1 (fallback `--presend-live-wf1-format legacy`, 9 wallets per try — decide before going on).
  - "other result" > 0: stop and report (the guard answered with something else than error 1).

**Watchdogs while live** (each takes WF1 back to LOG with a `presend_live_wf1_budget` record; `"log"` then `"live"` starts it again):
- `tries_unseen`: 12 acked WF1 tries in a row that the engine never saw land or fail.
- `window_unverified`: after a WF1 window with a try sent, our token account for that mint was not confirmed by RPC within 120 s (the engine reads it after every window; unreadable is retried, never taken as empty).
- `unseen_fill`: that read found tokens no seen fill explains. The engine's orphan path sells them; WF1 stops.

## Step 3 — first live step

Same flags WITH the two probe flags (live needs this run's probe), plus (suggested):
```
--presend-live-wf1-size-sol 1.0 --presend-live-wf1-k 3 --presend-live-wf1-active-try off --presend-live-wf1-exit-slots 2 --presend-live-wf1-cu-limit 110000 \
--presend-live-wf1-max-positions 1 --presend-live-wf1-max-fills 20 \
--presend-live-wf1-fee-budget-sol 0.3 --presend-live-wf1-loss-cap-sol 0.5 --presend-live-wf1-lanes <lanes that passed>
```
Then, during the run and after the probe's DONE line, write `"wf1": "live"` into the ledger control file (a "live" already in the file at the start is held at LOG).

What it does: on every armed token-slot (rule A1, unchanged) `wf1_k` tries, each with our guard first and one rank block of the list (ranks 1–40, 41–80, 81–120, …); buy limit = curve at B × 1.135; sell 2 slots after the fill (the paper's exit; paper row closest to it: +15 / +30, `hold = 2`).

**The split is a setting** (11-24 size study): the list may hold up to 240 wallets (the preload decides). `-k N` carries the first N × 40; the start line `DIP62 WF1 LIVE SPLIT` says how many tries a slot gets and how many wallets are NOT carried. The extra "40 most active" try is `--presend-live-wf1-active-try on` / hot key `wf1_active_try`, **default OFF** (it added nothing on paper and costs its fee). With an 80-wallet list the default sends **2 tries per armed slot**, not 3 (bill 2/3, break-even 14 % at 1.0 SOL); with the 120-wallet list chosen on 11-24 and `-k 3` it is 3 tries. The engine prints the break-even for the split in use; every arm, try and catch record names the split.

Costs [P unless marked], for 3 tries per armed slot:
- Failed try: 5,000 + CU limit × CU price ≈ **5,065–5,120 lamports** [M in the VM: 5,000 + the header's priority fee].
- About 109,000 armed token-slots a day → 328,000 tries → **≈ 1.66 SOL a day** if nothing is blocked. The 0.3 SOL budget above stops WF1 after roughly 4 hours; raise `wf1_fee_budget` in steps.
- Per fill: fee + tip + 0.002 SOL account rent, as any pre-send fill.
- Paper at 1.0 SOL, +30 row: +8.05 SOL gross a day with every in-band fill caught; +6.04 net.

Budgets (each takes WF1 back to LOG by itself; to continue raise the key, write "log", then "live"): `wf1_max_fills`, `wf1_fee_budget`, `wf1_loss_cap`, `wf1_max_tries`, `wf1_minutes`. The run's kill switch, profit lock, breaker and pause window apply as always.

**The list: 120 wallets, rebuilt once a day** (owner 11-24).
- Build the run's WF1 preload with `--n 120` (builder: `ops/strategies/wf1/wf1_preload.py`, copy for run folders in `/home/it/sniper-handoff/wf1_builder_dip62/`; default stays 80). With `-k 3` the three tries carry ranks 1–40, 41–80, 81–120: the start line must say `list 120 wallets | 3 rank block(s) ... = 3 tries ... carried 120` with no NOT CARRIED part. Costs and break-even are the 3-try numbers (1.66 SOL a day [P], break-even 22 %, go-on line 32 % at 1.0 SOL).
- The engine re-reads the preload file when it changes (every ~10 s check): accepted only if it passes the acceptance line (≥ 60 wallets, ≥ 120 h of history, last slot ≤ 30 min old, built ≤ 30 h ago) and is newer than the list in use; otherwise the old list stays. One line either way: `WF1 LIST RELOADED | wallets on N | new M | dropped D | built ...` or `WF1 LIST RELOAD REFUSED (...)`. Token state, papers under way and open positions are kept. A wallet that is new on the list counts only on tokens created after the reload (its holding on older tokens is unknown; a token lives ~3 minutes).
- **Live arming stops when the list in use is older than 30 h** (`wf1_list_old` in the not-armed counts); a reload renews it. The paper keeps running. So one missed daily rebuild is survived, two are not.
- Daily rebuild: `ops/prod/wf1_rebuild.sh RUN [--n 120] [--dry-run]` (NOT installed; a cron / systemd-timer line is in its header). It builds under the memory cap, checks the acceptance line, then replaces `/root/dip/wf1_preload_rRUN.json` on AMS with an atomic rename and makes the new file the seed of the next build. A failed check installs nothing. The study puts a 24 h rebuild at about 0.16 SOL a day behind an hourly one at 0.35 SOL [P].

## Step 4 — the gate (SPEC 9.7)

- Measure: **catch rate** = our fills on in-band +30 triggers ÷ in-band +30 triggers on armed tokens while live. In the status line, run_end (`wf1_live.catch`) and the dipmon block.
- **Go on only if ≥ break-even + 10 points** (1.0 SOL: 24 % with 2 tries, 32 % with 3; the status line shows the line for the split in use) **over ≥ 300 such triggers**. About 158 a day on paper → about 2 days → **≈ 3.2 SOL of failed-try fees** in total.
- Early stop that saves money: after 100 triggers a catch rate under 5 % is unlikely to reach the line at 300. Stop there and report.
- Apz's own catch rate is 20 % [M]. This step tests whether we beat it.

## What to watch (every hour)

| sign | meaning | action |
|---|---|---|
| results `g1_no_holder` ≈ all failed tries | normal: nobody had bought yet | none |
| `g2_slot` high | tries land after armed slot + 1 | lane too slow; try `wf1_deadline_slots` 2 or other lanes |
| `6042` high | we land with the curve above B × 1.135 | too late in the slot |
| `g6_floor` | the listed buy was sold into before us | none (the guard did its job) |
| `g3_own`, `ata_exists` | a second fill was stopped | none |
| `g4_data`, `g5_accounts`, `g_other`, `other` > 0 | a bug | **stop WF1 (`"wf1": "log"`) and report** |
| not-sent `wf1_reserve_lane` / `wf1_reserve_global` high | the rate caps starve WF1 (it never takes the other kinds' share) | raise the per-lane / global cap or accept |
| not-armed `blocked_armed` high | T2 holds the tokens | decision 4 above |
| "our window was armed" far under the trigger count | same | same |
| a fill on a trigger outside the band, UNSOLD > 0 | unexpected | stop and report |
| `catch` records with `ata_ok: 0` for one wallet again and again | that wallet does not use the derived account | drop it from the list (preload) |

## What is NOT done, and why

- **Not deployed, not sent, not run on any server** (the brief). dip62 is not on AMS.
- **Lane support for v1: unknown** until step 2.
- **`ata_ok` for our 80 wallets** (SPEC 9.3): not checked; no automatic drop. The trigger and catch records carry `ata_ok`.
- **The real pump buy's compute units** inside a v1 try: not measured (no local copy of the pump program). The try uses the run's CU limit unless `--presend-live-wf1-cu-limit` is given (Apz: 52–55K used, limit 65,000; ours adds the WSOL account creation).
- **No start-time check that the guard program is on chain.** The launcher only checks the id's form. `sg_ops verify` / `smoke-wf1` (ops/guard/UPGRADE_WF1.md) and the lane probe are the checks.
- **Try timing inside the slot is not tuned**: 3 tries evenly from the moment the executed feed enters the armed slot. Each wallet is in 1 or 2 of them. Tuning needs live data.
- **Paper at 1.0 SOL** in the catch records is the 0.5 SOL paper × 2 (the engine's paper has 0.35 and 0.5 only). Our own fills are kept out of the paper tape.
- **dipmon**: the WF1 LIVE block is new and tested on the engine's sample records only, not on a real run.

## Files

- Rule and limits: `src/wf1.rs`, `src/wf1_live.rs`; engine: `src/bin/snipe_engine/ps62_wf1.rs` (header = flags, keys, records); tests: `dip62_tests.rs`.
- v1 message: `src/build.rs` (`compile_v1`, `sign_v1`); pinned bytes `testdata/wf1/engine_v1_try.hex` (decoded and signature-checked by the agave crates in `~/sniper-wf1guard/svm`).
