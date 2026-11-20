# MH1 LIVE: run sheet (engine dip55, branch `dip55-mh1live`)

MH1 = the Mayhem pre-send rule (frozen Round 4). Code: `src/bin/snipe_engine/ps55_mh1.rs` (its header is the reference),
`src/mh1_ix.rs`, `src/mh1.rs`. Background: `WIRING.md` section 10.

Nothing is sent for MH1 unless BOTH hold: the run was started with `--presend-live-mh1 on --presend-live-mh1-live-allow on`,
AND the hot key `"mh1": "live"` was written to the control file while the run was going. A `"live"` already in the file at
the start is held at LOG (write `"log"`, then `"live"`).

## 1. What is verified, and how

| Item | By test | By read-only simulation (11-20) | Only a live fill can show |
|---|---|---|---|
| Buy / sell instructions on a Mayhem curve | byte for byte against 8 landed buys + 12 landed sells of FMN, 8qt and 4 wallets (`mh1_ix`) | the engine's own try: accepted (no error); the engine's sell: accepted | - |
| Accounts from the mint alone, no RPC before the send or the sell | `dip55_live_window_arm_refs_and_ends`, `dip55_fill_take_profit_and_accounting` (the sell command: exact tokens, no read first) | the simulated try used exactly these accounts | - |
| Price limit 0.70 x the slot-start price | `dip55_limit_and_size_maths` | min-out too high: pump error 6042 at the buy | how often the reference is stale when the slot starts (a late trade of the slot before) |
| Size cap 0.6 x the limit pool, floor 0.01 | same test, `mh1_ix::launch_and_size` | - | - |
| Slot deadline (the armed slot) | the Lighthouse error is read as "deadline" (`dip55_budgets_back_to_log`) | a past deadline: Lighthouse 6001 at instruction 2 | the share of tries that land a slot late |
| Own-account-empty guard | a second try lands at the ATA create (`ata_exists`), no second buy | the ATA create is in the simulated try | - |
| Take-profit on the agent's buy, 1.3 x | `dip55_fill_take_profit_and_accounting` (not in the fill's slot, not under 1.3 x, not on an agent sell / another wallet's buy) | - | what the sell really gets (our sell moves a 0.1 - 5 SOL pool) |
| Timer 23 slots, not cut by the run's own timer / wall clock | `dip55_timer_exit_and_unsold` | - | - |
| ALT exit 1.5 x / 40 | same test | - | - |
| A sell that does not sell | UNSOLD goes to the engine's background retry with the Mayhem accounts; the run's end list has the mint | the sell with an unreachable min: pump error 6003 | the retry on a pool the agent has emptied |
| Stop on the shred | `dip55_stop_on_shred` | - | how early our feeds see the agent's tx |
| Priority, reserve, caps | `dip55_priority_and_rate_reserve`, window / position caps in the window test | - | how often the reserve keeps MH1 out while T2 / re-arm windows are busy |
| The sender thread itself | `dip55_sender_loop_dry`: the real sender loop, dry: silent before the armed slot, first try at once, 3 per slot, each signed for its armed slot on that slot's reference with the lane's tip, stop on shred / cap / mode | - | the same with real sends (lane acks, landing) |
| Budgets back to LOG by themselves | `dip55_budgets_back_to_log` (fills, failed-try fees, loss cap by estimate and by realized, minutes; latch; raise + log + live) | - | - |
| Interlock, hot keys, bad values | `dip55_flags_and_interlock`, `dip55_hot_key_parse`, `dip55_mode_and_interlock_on_the_probe` | - | - |
| Separate accounting | `dip55_fill_take_profit_and_accounting` (T2 fills / fees / 24 h budget / tables / one-position pause untouched), the pause window's counters in `dip55_live_window_arm_refs_and_ends` | - | FP-NOBOT / skip2 / holder-ledger exclusion is by code only (no test runs those with MH1) |
| Without the interlock = dip54 | `dip55_off_is_dip54` + every dip52 / dip53 / dip54 test unchanged | - | - |
| CU: the try used 83,689 .. 95,996 CU, the sell 44,878 .. 55,399 | - | MEASURED on 3 live Mayhem curves | the run's CU limit must stay >= 110,000 for the try (default 120,000; the sell's 120,000) |
| Where we land behind the agent's sell, who is in front, what it pays | records only (`presend_attempt_land.mh1`, `presend_live_mh1_cmp`) | - | everything about the edge itself |

## 2. First controlled run

Start flags (added to the usual command; launcher `ops/prod/run_dip_prod.sh.dip55`, engine `snipe_engine_dip55`):

    --presend-live-mh1 on --presend-live-mh1-preload /root/dip/mh1_preload_rNN.json
    --presend-live-mh1-live-allow on
    --presend-live-mh1-size-sol 0.057 --presend-live-mh1-k 3
    --presend-live-mh1-max-fills 100 --presend-live-mh1-fee-budget-sol 0.3 --presend-live-mh1-loss-cap-sol 0.5
    --presend-live-mh1-max-windows 2 --presend-live-mh1-max-positions 1 --presend-live-mh1-max-per-sec 8

(Those values are also the defaults: the interlock flag alone gives the same run. Optional: `--presend-live-mh1-minutes N`,
`--presend-live-mh1-cu-limit / -cu-price-micro / -tip-lamports / -lanes a,b`, `--presend-live-mh1-sell-cu-price-micro N`,
`--presend-live-mh1-params alt`.)

What a round trip costs with the run's CURRENT recipe (r97's flags; INFERRED from the flags, to be MEASURED on the first fills):
buy 5,120 lamports + the lane's tip when it fills (flashblock-ps / astralane-ps / speedlanding-ps / bolt-ps: 0.0001 .. 0.001 SOL) +
sell 5,000 + 120,000 CU x 5,000,000 micro = 605,000 + the sell fan-out tip 200,000 + the account's close ~5,100: about 0.9 .. 1.8 mSOL
= 1.6 .. 3.2% of a 0.057 SOL position. The paper rows charge 0.65 mSOL per trip. MEASURED on the bots' landed sells: 8qt 25,000 fee +
100,000 tip, FMN ~70,000 fee, no tip. The three flags that bring ours down without touching the other kinds:
`--presend-live-mh1-sell-cu-price-micro` (the sell's priority fee: 350,000 = 8qt's level = 47,000 lamports), `--presend-live-mh1-lanes`
(only the cheap-tip lanes) and the sell tip A/B (`--sell-tip-lamports 10000`, below). None is set by default (the brief: do not
switch recipes); the first run's realized next to the paper will show whether they are needed.

The run starts with MH1 at LOG (paper records as in r97+). To go live, write to the ledger control file:

    "mh1": "live"

To stop MH1 without stopping the run: `"mh1": "log"` (armed windows end at once; an open position finishes its exit).
Each budget does the same by itself: 100 fills, 0.3 SOL of failed-try fees, 0.5 SOL of realized loss (or the minutes, if set).
The run's kill switch, profit lock and breaker act on MH1 as on everything else (MH1's P&L is in the wallet and in the
realized total they read).

Worst case of this first run, by construction: 0.3 SOL of failed-try fees + 0.5 SOL realized loss + one open position
(0.057 SOL) + the positions closed between the loss cap being crossed and the realized result arriving (the fast estimate at
the close makes that normally zero).

## 3. Scaling with hot keys only (no restart)

| Want | Write |
|---|---|
| more fills after the 100 | `"mh1_max_fills": 300`, then `"mh1": "log"`, then `"mh1": "live"` (a reached budget holds MH1 at LOG until the key goes log -> live; an exhausted budget trips again at once) |
| more fee / loss room | `"mh1_fee_budget": 0.6`, `"mh1_loss_cap": 1.0` (same log -> live step if it had tripped) |
| bigger / smaller size | `"mh1_size": 0.1` (0.01 .. 1.0 SOL, never above --max-sol; new windows; the pool cap 0.6 x still applies) |
| more / fewer tries per slot | `"mh1_k": 5` (1 .. 10; new windows) |
| more windows at once | `"mh1_max_windows": 4` (1 .. 64), with `"mh1_tps": 16` (never above --presend-live-max-per-sec) |
| more positions at once | `"mh1_max_positions": 2` (1 .. 16) |
| a time box | `"mh1_minutes": 30` (0 = none; counted from each switch to live) |
| down / off | `"mh1": "log"` (paper only) or `"mh1": "off"` (nothing of the rule runs) |

A key removed from the file goes back to its start flag's value. A bad value is refused with a record and a line; the old
value stays. Every change is a `presend_live_ledger_mode` record and a "PRESEND LIVE LEDGER MODES dip55" line.
NOT hot (start flags only): the fee values (try and sell), the lanes, the exit set (v1 / alt), the interlock itself.

## 4. What MH1 shares with the other kinds

- The sender thread: MH1's due tries are handled after every other kind's in each pass (they add build + send time, ~0.1 ms each,
  to the END of a pass only).
- The global tries-per-second cap and each lane's cap: MH1 takes a token only while more than half of the burst is left in both
  buckets, and at most `mh1_tps` per second. The lane's own [[send]] max_per_sec budget has no reserve notion: MH1 could take a
  lane's last config token of an instant (set the lanes' budgets with that in mind, or keep MH1 on its own lanes with `-lanes`).
- The wallet and its SOL (the balance pause protects the others' size + 0.03 SOL as today).
- The send gate's pauses: MH1 tries pause while ANOTHER kind's position is open (one position per server), on the run's fee-budget
  pause, the breaker, a blind feed, a stop. The reverse does not hold: an MH1 position never pauses T2 / re-arm / PD7.
- The breaker counts MH1's realized losses (a run of MH1 losses of the breaker's size pauses every kind's buys).
- The sell path (staked-rpc + the sell fan-out lanes, their tips and rate budgets), the UNSOLD retry, the token-account reads:
  one confirmed read per MH1 window that sent a try (the orphan check every window gets), so about one RPC read per window:
  <= ~1.3 / s at 2 windows. Raise `mh1_max_windows` with that in mind.
- The run log: every try is a `presend_attempt` + a `presend_attempt_land` record (at 8 tries / s: ~1.4 M records a day).
- The blockhash cache, the executed feed, the main loop (per executed tx: one channel poll; per Mayhem trade: two map lookups).
- The blind-feed dead-man (when it is live): it sells every open position, MH1's too.
- NOT shared: `--presend-live-max-fills`, the run's 24 h failed-try fee budget, the T2 trigger / skip / disarm / per-path /
  per-client counts, the pause window's skipped-arms count (MH1 honours the pause without being counted in it), the fee A/B, the fee
  tier, the lots / cheap-timer exits, the run's take-profit / stop-loss / ms timer, the filters (FP-NOBOT, blocklist per send, bot
  depth, rival gate, holder floors, curve band) and their inputs: MH1's fills, closes and window ends never enter FP-NOBOT's /
  skip2's own-result history or the holder ledger. The one-position rule (the sender's pause, the reactive bot's block) does not
  count MH1 positions; the engine loop's exact-exit wake-up ignores them.

## 5. Known limits (read before the first run)

1. The sender loop's MH1 branch is tested dry (`dip55_sender_loop_dry`), never yet with a real send. A `--presend-live-dry` run on
   the server first is cheap: it builds, signs and counts the tries without sending (`tries ... dry N` in the MH1 LIVE status part)
   and shows the real windows-per-second and tries-per-second load.
2. Our tries are blind pre-sends at the run's low priority fee; FMN / 8qt react to the sell with one try at 150k - 190k lamports
   of priority and a 260k - 930k tip. Expect to stand behind them. The paper rows say what that is worth; the comparison record
   says whether the paper is right.
3. After a sell our token account stays open until the engine's read + close (seconds): no new MH1 window on that token
   until then (the paper has no such gap).
4. The rule's reference is the pool after the last trade before the armed slot AS OUR EXECUTED FEED HAS IT when the slot starts on
   our clock; a trade of the slot before that arrives later corrects the following tries, not the ones already signed.
5. `"mh1_size"` above ~0.1 SOL is outside what the rule was measured at (0.057).
6. Realized results arrive a few seconds after a close; the loss cap also acts on the feed's curve P&L at the close.
7. A sold token's account is closed seconds later; until then its rent (0.00207 SOL) is out of the wallet, so the balance the kill
   switch and the profit lock read is low by that much per account waiting (a few accounts at most at the first run's caps).
8. dipmon: use `ops/tui-go/dipmon-go-55` (MH1 LIVE and SELL ARMS blocks). dipmon-go-53 shows the real MH1 P&L row and the MH1 trades
   correctly but turns the new dip55 records into bogus "paper" blocks.

## 6. The sell tip A/B (separate from MH1; off by default)

`--sell-tip-lamports 10000` (+ `--sell-tip-mode off|ab|on`, hot key `"sell_tip"`): the FIRST send of a pre-send sell round carries a
10,000-lamport tip instead of the sell lanes' own (helius-swqos 200,000); retries of that round, and every other sell, are as today.
`ab` = positions with bit 2 of their id set (crosses the cheap timer-sell A/B on bit 1 evenly). The engine refuses the start when a
Helius Sender lane whose tip would get lower has no `?swqos_only=true` in its URL (Helius docs, read 11-20: the SWQoS-only route's
minimum is 0.000005 SOL; every other Sender route wants 0.001 SOL) or when no lane's tip would get lower. MEASURED on landed sells of
ordinary wallets on Mayhem tokens (fixture): 5,000 and 10,000 lamports to Helius Sender tip accounts.
Judge it on LANDING: `presend_live_sell_stat` per closed position, and per arm in the status line / run_end `sell_stats` / dipmon's
SELL ARMS: the share landed in the decision slot / +1 / later, ms p50 / p90, retries, realized. `--sell-land-stats on` gives the same
figures for the cheap timer-sell arms (dip43 B4) without any tip change. Which LANE landed a sell cannot be known (one signature goes
to every sell lane).
