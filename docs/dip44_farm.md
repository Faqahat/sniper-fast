# dip44 FARM FLOOR shadow (log only)

The owner's decision (11-11 ~02:30 PKT): "Build, shadow first". This shadow runs the playbook's farm floor play inside the snipe engine as a
**virtual** order. It never sends, arms, skips or changes anything. With `--presend-live-farm-log` off (the default) nothing of it runs and the
engine writes dip43d's records byte for byte (golden test `dip44_golden_no_flags_equals_dip43d`).

Spec: `/home/it/sniper-studies/sniper-plan1110/playbook/REPORT.md` section C (paper: +3.14 SOL/day TEST net at 1.0 SOL) and its model
`floorsim.py` / `gen_floor.py` / `floor_an.py`. Operator map: `/home/it/sniper-studies/sniper-plan1110/trap5ak/REPORT.md`. Code:
`src/bin/snipe_engine/ps44_farm.rs`. Tests: `src/bin/snipe_engine/dip44_tests.rs`.

## Flags

All need `--presend-live`. The others need `--presend-live-farm-log on`.

| Flag | Values | Default | What it does |
|---|---|---|---|
| `--presend-live-farm-log` | `on` \| `off` | `off` | Turns the shadow on. Its own thread `farm-log`. A start banner line `DIP FARM FLOOR SHADOW (dip44, LOG ONLY ...)`. |
| `--presend-live-farm-hubs` | FILE | built-in 3 hubs | The hub list, re-read on change every ~10 s. `["HUB", ...]` or `{"hubs": [...], "harvesters": [...]}`. A bad file keeps the old lists (a `hubs` record with `ok: false`). A missing file at the start: the built-in hubs (5aK4, 5DqG, 9sQ9) and a note in the banner. |
| `--presend-live-farm-fund` | `core` \| `cne` \| `off` | `core` with `--presend-live-insider-log on`, else `off` | Which creates' payers are asked for their funding chain. **core**: creator != user and (create CU price 250,000 or the create's buy is exactly 0.98765432 SOL). **cne**: every create with creator != user (~1,800/day; more resolver load). `core` / `cne` need `--presend-live-insider-log on`: dip38's resolver (`psfund.rs`, its own thread, `--presend-live-fund-rpc`, `--presend-live-fund-rps`, `--presend-live-fund-state`) answers. |

Note: `--presend-live-insider-log on` also turns on dip38's own log (log only). The farm's asks share its queue (512) and its rate.

## What it does

1. **Tag at create.**
   - **FP** (fingerprint): create tx CU price 250,000; the create's own buy exactly 987,654,320 lamports; creator != user (fees to holders);
     in the create slot after the create, at least 2 buys by other wallets at CU price 5,000,000, one of them paying exactly 0.007 SOL to a
     known tip account (`send::tip_owner_names`, top-level System transfers). Tagged as soon as all parts are seen. If only the core parts
     matched (CU, buy, creator), a `near` record at the end of the create slot, no tag.
   - **FUND**: the create payer's chain from the resolver holds a hub of the hub file (any hop; the payer itself a hub counts too). The answer
     can come late. The token is followed from its create while its chain is asked. The tag says when it became available (`tag_slot`,
     `dt_ms`, `after_exit`).
2. **Virtual order**: from the tag until the exit or 1,500 slots. Limit = curve vSOL <= 33 SOL (absolute: the CURVE band). It triggers only
   on a SELL that takes the curve from above 33 SOL to 33 SOL or below. A buy never triggers it (BujUx's 14.642469135 SOL buys). The first leg
   of a two-stage exit that stays above 33 never triggers it.
3. **Exit**: that sell. Recorded: slot, block index, seller, fee payer, signers (up to 4), % of supply, vSOL before / after, hub-paid, volume
   before it, BujUx buys seen. **Hub rotation watch**: on an FP-tagged token, the fee payer of a multi-signer sell of 15%+ of the supply that
   is not a hub is written as a `hub_cand` record. It is never added: add it to the hub file by hand.
4. **Would-fill and paper P&L**, the playbook's own model (`floorsim.py`), number for number:
   - Landing models: `k1 k5 k20 k50 k100` = our tx at block index exit + k in the exit slot (our fill sits after every trade before it);
     `eos` = end of the exit slot; `ns` = end of the next slot; `paper` = mean over the playbook's 20 measured landing draws (19 in the
     exit slot at index +2..+214, one in the next slot at index 68). This is what `floor_x*.parquet` mode `pre` holds.
   - A model fills when the curve at our landing is <= 33 SOL. Our tokens = the constant product at that curve, for 0.25 / 0.5 / 1.0 SOL.
   - Exits on the real later trades with our buy kept in the curve: **tp** = +20% net (checked trade by trade, sold at the end of the next
     slot) else a 60-slot timer; **h6**, **h20** = hold 6 / 20 slots.
   - Costs: pump fee 1.25% each way; pre-sent buy tx 0.000111; sell tx 0.0018; a missed fill pays its try (0.000111); arm cost 0.0000957 per
     armed slot (tag to exit, cap 1,500; `arm_*_create` = from the create, the paper's).
   - Followers: the first buy after the exit by any wallet but the exit's seller, and the first buy by a listed harvester (the hub file's
     `harvesters`). `ahead_first` / `ahead_harv` per model: is our landing before it.

## Records

All `"ev": "presend_live_farm"` with a `"stage"`. A token's exit / fill / close records wait until it is tagged. If the tag comes after the
exit, they are written then with `"late": true`, `tag_lag_slots`, `tag_lag_ms`. They are dropped if it is never tagged.

| stage | when | main fields |
|---|---|---|
| `config` | start | the hubs, the constants, the cfg |
| `hubs` | hub file changed | `ok`, the new lists or `err` |
| `tag` | first tag | `kind` fp \| fund, `slot` (create), `tag_slot`, `dt_slots`, `dt_ms`, `fp` (all parts: `create_cu`, `dev_sol`, `cne`, `bundle_buys`, `bundle_cu5m`, `tip_max`, `tip7`, `core`, `full`), `hub`, `hop`, `after_exit` |
| `near` | end of create slot | core parts matched, the bundle part did not (measurement) |
| `fund` | a chain arrived for an asked payer | `wallet`, `st`, `hub` (null = none), `hop`, `dt_ms`, `before_exit` |
| `arm` | the tag, before any exit | `vsol` now, `below` (already <= 33: a live order would fill at once), `until_slot` |
| `exit` | the trigger sell | `slot idx age seller payer signers nsig hub_paid sol tok pct x15 vpre vpost vol_pre n_pre bujux in_time arm_slots` |
| `hub_cand` | the rotation watch | `payer nsig signers seller pct vsol` |
| `fill` | exit slot + 3 | `models.{k1..ns}`: `fill`, entry `slot idx vsol`, `q` (tokens) and `px` (SOL per token) per size, `ahead_first`, `ahead_harv`; `paper.fill`, `first_buy`, `first_harv` |
| `close` | exit slot + 64 | `pnl.{model}.{size}`: `fill tp h6 h20 tp_hold`; `paper.{size}`: `fill tp h6 h20`; `in_time`, `kind`, `arm_slots`, `arm_cost`, `arm_*_create` |
| `expire` | 1,500 slots after the tag, no exit | `arm_slots`, `arm_cost` |

Status line part: `| FARM LOG: tags N (fp, fund, late; near) armed | exits (in time, hub-paid) fills k20 | paper 1.0 SOL +20%: k20 eos draws arm |
fund asked (dropped) resolved hub | hub cands | expired`. The P&L sums count in-time tags only. run_end: `"farm"`.

## What to look at

- **Position vs the harvest bots**: `fill.models.k*.ahead_first` and `first_buy.didx` / `dslot`. The pilot rule in trap5ak REPORT §4: at least
  30 logged exits, at least 60% of would-fills ahead of the first follower, shadow >= +0.03 SOL/token.
- **In-time share** of FUND tags (`exit.in_time`, `tag.dt_ms`): the resolver on public RPC may answer after the exit on fast tokens
  (simple variant exit age p50 8 slots).
- **FP coverage**: `tag.fp` parts and `near` records. On the 10 tape tokens of the offline check 8 of 10 tag on FP at create; the other two
  need the FUND path (one has creator == user, one the newer 11.85 SOL dev-buy template). The study: the fingerprint alone resolves to the
  hubs on 81%; the funding root on 23 of 23.
- `hub_cand` records: a new hub. Add it to the hub file by hand.
- `close.pnl.k20.1.0.tp` vs `close.paper.1.0.tp`: our landing position decides the result (one slot late ≈ 0 or negative).

## Offline check

`dip44_replay_matches_paper` replays 10 real farm tokens from the tape (`testdata/dip44_farm_tape.jsonl`, built by
`ops/farm44/mk_fixture.py`) through the shadow and compares every close number with `testdata/dip44_farm_expect.json`, built by
`ops/farm44/paper_check.py`: the playbook's `floorsim.py` run on the same tokens from `cand.pkl`. The paper numbers there equal the study's
`floor_x*.parquet` rows.

## Run command additions

```
--presend-live-farm-log on --presend-live-farm-hubs /root/dip/farm_hubs.json
# FUND path (dip38's resolver; also turns on dip38's insider log, log only):
--presend-live-insider-log on --presend-live-fund-state /root/dip/fund_state.json [--presend-live-fund-rpc '${FUND_RPC}'] --presend-live-farm-fund core
```

`/root/dip/farm_hubs.json`:

```json
{"hubs": ["5aK4YKjsfpAKtQUawVWCQorARqYjHNT5dNDCuuxiMuwQ", "5DqGiPZRnRNKRgy3zhCY12KC14nNRdiUmwCEr23tDDh3", "9sQ93Ysush6mXCi6DEuVbPCnoBmEoBYGQDQet8SXyYxx"],
 "harvesters": []}
```

The study's harvester list is in `/home/it/sniper-data/plan1110/trap5ak/operator_map.json` (`fee_harvesters`).
