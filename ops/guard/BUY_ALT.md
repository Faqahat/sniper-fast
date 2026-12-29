# The buy's address lookup table ("buy_alt", dip79)

PRIVATE. Nothing here was run against mainnet / devnet / testnet: built and tested on this host (unit tests, the engine's dry sender, a
local-only `solana-test-validator`). The lead runs the commands. `$PAYER` = the path of a funded solana-keygen JSON keypair that
becomes the table's authority (never a trading keystore: the tool refuses `.enc` files and anything under `sniper-keys`), `$RPC` = a
mainnet RPC URL (never paste either into chat or logs). `T=target/release/buyalt_ops` (build: `cargo build --release --bin buyalt_ops`).

## Why

A T2 / re-arm try with our guard and 8 holder floors is 1,231 of the 1,232 bytes a transaction may have (MEASURED: r134 / r135; the
engine test `dip79_buy_bytes_table` reproduces 1,231). A v0 transaction can name accounts through an on-chain lookup table: 1 byte
of index instead of 32 bytes of key. The table itself costs 34 bytes in the message (its address + two counts).

## What goes into the table (and what never can)

The runtime's rules: a signer (our wallet) and the program of a top-level instruction (ComputeBudget, our guard / Lighthouse, the
associated-token program, pump, the System program while the try carries a tip transfer) can NOT come from a table. A program that is
only handed to a CPI (Token-2022, the Token program) can. The engine also keeps the TIP account static (block engines read a tip only
from the static keys), and it never takes anything per token (the mint, the curve and its two token accounts, our token account of the
mint, the holder floor accounts) from a table, whatever the table holds.

| # | account | flag | role | bytes saved |
|---|---|---|---|---|
| 1 | pump global `4wTV1YmiEkRvAtNtsSGPtUrqRYQMe5SKy2uB4Jjaxnjf` | readonly | REQUIRED | 31 |
| 2 | WSOL mint `So11111111111111111111111111111111111111112` | readonly | REQUIRED | 31 |
| 3 | Token-2022 program `TokenzQdBNbLqP5VEhdkAS6EPFLC1PHnBqCXEpPxuEb` | readonly | REQUIRED | 31 |
| 4 | Token program `TokenkegQfeZyiNwAJbNbGKPFXCWuBvf9Ss623VQ5DA` | readonly | REQUIRED | 31 |
| 5 | pump fee config `8Wf5TiAheLUqBrKXeYg2JtAFFMWtKdG2BSFgqUcPVwTt` | readonly | REQUIRED | 31 |
| 6 | pump event authority `Ce6TQqeHC9p8KetsN6JsjHK7UTZk7nasjjnr7XxXp9F1` | readonly | REQUIRED | 31 |
| 7 | OUR WALLET's WSOL token account (derived from the wallet) | writable | REQUIRED | 31 |
| 8 | OUR WALLET's pump volume accumulator (derived from the wallet) | writable | REQUIRED | 31 |
| 9 | the guard's allowlist account `GCvd3m9sBRXyceWQAC3nJSgViHcYFXCXMwjvsDch2zxp` (a wallet that is not compiled into the guard passes it on every guard try: today's AMS wallet) | readonly | optional | 31 on a guard try |
| 10 | the launch's buyback fee recipient = the buy's account 13 (a member of pump's global pool; the default `A7hAgCzFw14fejgCp387JUJRMNyz4j89JKnhtKU8piqW` and every other one given with `--buyback`) | writable | optional | 31 when the launch's recipient is in the table |
| 11 | the System program | readonly | optional | 31 only on a try WITHOUT a tip transfer |

`buyalt_ops list --wallet <WALLET> --allowlist <PDA> --buyback <PK,PK>` prints the exact list for a wallet.

**Bytes saved on a try** = 31 per account taken − 34: the 8 required **214**; + the allowlist account (a guard try of today's wallet)
**245**; + the launch's buyback recipient **276**. A floor costs 37 bytes (the first one 2 more).

**The table is per WALLET**: entries 7 and 8 belong to one trading wallet. A new wallet needs a new table (or an `extend` of this one
with its two accounts) and the engine checks it: a table that lacks one of the 8 required addresses of the wallet it runs with is refused.

**Which buyback recipients?** NOT MEASURED here. The engine copies a launch's recipient from the launch's own dev buy (else the default).
A launch whose recipient is not in the table still uses the table for everything else (31 bytes less saved: one floor fewer at the
edge). After the table is live the engine's `buy_alt_table` record lists the extras it knows (`other`); which recipients the launches
really carry can be counted from chain data and added later with `extend` (a table that is NOT frozen).

## Sizes (engine test `dip79_buy_bytes_table`: exact serialized bytes, the run's shape = tip + loaded-data limit; limit 1,232)

| buy | no table | table | table + the launch's buyback recipient |
|---|---|---|---|
| plain (Lighthouse deadline) | 901 | 687 | 656 |
| guard via the allowlist (today's wallet), 0 floors | 933 | 688 | 657 |
| … 8 floors | **1,231** | 986 | 955 |
| … 12 floors | 1,379 (no) | 1,134 | 1,103 |
| … 14 floors | 1,453 (no) | **1,208** | 1,177 |
| … 15 floors | 1,490 (no) | 1,245 (no) | **1,214** |
| … 16 floors | 1,527 (no) | 1,282 (no) | 1,251 (no) |
| guard, a compiled-in wallet, 8 / 12 / 14 / 15 / 16 floors | 1,198 / 1,346 / 1,420 / 1,457 / 1,494 | 984 / 1,132 / 1,206 / 1,243 / 1,280 | 953 / 1,101 / 1,175 / 1,212 / 1,249 |

**How many floors fit:** 8 without the table; with it **12 under today's 12-floor program**, and under guard v0.5 **14**, or **15** when
the launch's buyback recipient is in the table. **16 never fit a v0 transaction next to our buy** (best case 1,249: 17 bytes over).

## Steps

```bash
W=<the trading wallet's address>
AL=GCvd3m9sBRXyceWQAC3nJSgViHcYFXCXMwjvsDch2zxp          # the guard allowlist account in use ("crowdexit_allowlist"); leave out for a compiled-in wallet

# 1. the list (nothing is read or sent)
$T list --wallet $W --allowlist $AL

# 2. DRY RUN (simulation only: no key needed, nothing sent). Prints the table's address and the simulation's logs
$T create --cluster $RPC --wallet $W --allowlist $AL --payer <PAYER PUBKEY>

# 3. THE REAL THING (one transaction: create + extend; about 0.004 SOL of rent for 11 addresses + the fee). --send is the explicit flag
$T create --cluster $RPC --wallet $W --allowlist $AL --payer-keypair $PAYER --send
#    -> "TABLE ADDRESS <T>" and "CONFIRMED in slot N". NOT USABLE YET (see "The trap" below): about 30 s.

# 4. WAIT until THE ENGINE'S OWN CHECK passes (read only: a FINALIZED read, the extension 32 slots behind it), then let the cluster
#    resolve it (a simulation: nothing sent)
$T show --wait --cluster $RPC --table <T> --wallet $W --allowlist $AL  # must end "USABLE by the engine ... Write: "buy_alt": "<T>""
$T probe --cluster $RPC --table <T> --payer <PAYER PUBKEY>            # "PROBE PASSED": a v0 transaction that loads every address of the table
#    optional, the only real proof before the engine uses it (ONE real transaction: a 0-lamport transfer from the payer to itself
#    that loads every address of the table; costs its fee): "LANDED ... a block producer resolved the table"
$T probe --cluster $RPC --table <T> --payer-keypair $PAYER --send
#    optional: the guard itself in a transaction that names the table (simulation; the wallet's PUBLIC key is enough)
$T guard-probe --cluster $RPC --table <T> --program-id CYBERjpcrxMLkZyuvP3D3aEKpvuTKHiwwU8cvT5TudiZ --wallet $W --allowlist $AL --floors 12

# 5. optional, IRREVERSIBLE: freeze (nobody can ever extend, deactivate or close it; its rent stays locked)
$T freeze --cluster $RPC --table <T> --payer <PAYER PUBKEY>                               # dry run
$T freeze --cluster $RPC --table <T> --payer-keypair $PAYER --send --freeze-forever

# later: one more address (a table that is not frozen; only its authority can)
$T extend --cluster $RPC --table <T> --payer-keypair $PAYER --add <PK,PK> --send
```

## The trap: "added" is not "usable", and a simulation does not tell

Measured on the local validator (agave 4.3.2; `ops/guard/rehearsal_v05_localnet.txt`, step 6; the same in a second run with sends
every 6 s): the table was extended in slot 54. A simulation that names it PASSED in slot 55, and so did the preflight of a real
transaction, but that transaction was **never put in a block** (the validator counted it under
`num_dropped_on_parsing_and_sanitization`; no fee, no error, nothing to see: for our engine an "unseen" try). The same transaction
landed at once when the extension's slot was final. A block producer resolves a lookup table against its ROOTED bank, not against the
tip. So:

- **the engine reads the table at FINALIZED commitment and takes an extension only 32 finalized slots after it**
  (`arbx::buy_alt::ROOT_MARGIN`: block producers whose own root is a little behind). Before that it refuses the key aloud ("usable
  only from finalized slot N") and switches the table on by itself at its 30 s re-read;
- `buyalt_ops show / probe / guard-probe` apply the same rule (`--early` skips it: the rehearsal's demonstration only);
- extending a table that is IN USE is safe: the engine keeps naming the addresses the table held before and takes the new one 32
  final slots later;
- this was measured on a local validator, NOT on mainnet. The first mainnet evidence is the landing A/B (`buy_alt_ab`): if the tries
  WITH the table show more "unseen" than the ones without, take `buy_alt` out (hot) and look.

The create's `recent_slot` is the cluster's finalized slot (it must be one of the recent slot hashes); the table's address follows
from the authority and that slot, so the address of the dry run and of the real send differ.

## Frozen or not

| | not frozen | frozen |
|---|---|---|
| more addresses later (a new buyback recipient, a new allowlist account) | yes (`extend`) | never: a NEW table and a new `buy_alt` key |
| who can break it | whoever holds `$PAYER`: deactivate (the table stops resolving about 513 slots later and can then be closed) | nobody, ever |
| the engine | re-reads it every 30 s; switches OFF aloud the moment it reads deactivated / missing an address | re-reads it every 10 min |
| rent (about 0.004 SOL: 408 bytes for 11 addresses) | comes back when closed | locked for ever |

A deactivated table does not fail a buy on chain: a transaction that names it is simply not accepted any more once it stops resolving
(no fee, nothing lands). That is why the engine re-reads a table that can still be deactivated, and why a frozen one is the safe end state.

## The engine side (START_dip79.md)

`"buy_alt": "<T>"` in the ledger control file: the engine reads the table through its "alt" RPC role and checks it (exists, owned by
the lookup-table program, not deactivated, every required address of OUR wallet in it and its extension rooted: a FINALIZED read,
32 slots behind it). Refused aloud with the
tries left exactly as they are (no table) otherwise. `"buy_alt_ab": "on"`: windows whose id has bit 1 set (id mod 4 = 2, 3) send with
the table, the others without; every try / landing / fill record says `"alt": true | false`.

**Loaded-accounts data size.** A table adds 8,312 bytes (SIMD-0186: 8,248 + 64) to what a transaction loads. The run's
`--loaded-data-limit` is checked against the buy's fixed accounts (measured on chain at start) + 64 KiB + the table: a run whose limit
is that small is refused the key; a send profile whose own limit is that small sends without the table (counted, one warning). The
largest buy measured loads 12,520,412 bytes; + 8,312 stays 1.1 MB under the smallest limit the engine accepts at all (13 MiB).

## The table of MARKHOR 2's pools (dip115)

A pool buy with the seller check and a tip is 1,268 bytes, 36 too many; through a table of its own 868. Another table than `buy_alt`'s, another key: `mk2p_table`. Only the pools' buys name it.

* The list and the engine's check: `src/markhor_alt.rs`. The engine takes a table only when it holds exactly this list (59 addresses for a wallet on the guard's list, 58 for one compiled into the guard).
* `buyalt_ops pools-list --wallet W --allowlist A` prints addresses, which could change, size, rent, the three transactions. No network.
* `buyalt_ops pools-create ...` simulates the first transaction. With `--send` the words `MAKE THE POOLS TABLE` must be typed on a terminal. It is a paid step: the owner's.
* `buyalt_ops pools-show ...` runs the engine's check on a finalized read.
* If PumpSwap names other fee accounts, the table still works: the new account is written out in full (62 bytes more). To have it in the table a new table is made, with the engine's list changed first.
