# snipe-guard v0.3 → v0.4: the AMS wallet EPykqBmD… compiled in (upgrade of the EXISTING program)

PRIVATE. Nothing here was run against mainnet / devnet / testnet: built and tested on this host (LiteSVM, and a local-only
`solana-test-validator` with no keys). The lead runs the commands; `$AUTH` = the path of the upgrade-authority keypair, `$PAYER` = a
funded fee-payer keypair (can be `$AUTH`; never a trading keystore), `$RPC` = a mainnet RPC URL (never paste any of them into chat or
logs). Run from the worktree root (`/home/it/sniper-dip68`). `G=target/release/sg_ops` (build: `cargo build --release --bin sg_ops`).

## Why

The engine's CROWDEXIT check (up to 8 holder token accounts with floors; abort the pre-sent buy when >= k, default 3, are below) is
exactly the program's existing ASSERT op 0x54 (flags 0x01 deadline + 0x04 floors, `max_viol` = k − 1). ASSERT starts with AUTH:
account 0 must sign and be in `logic::COMPILED` or in the allowlist PDA. Today's AMS trading wallet
**EPykqBmDben82cergeTnyhu78ernNeoJ3nhFFRnQYK4x** is neither (COMPILED = EgxfYgEb… / 2g7rYv7y… / FRZh63L6…; the allowlist PDA
`GCvd3m9sBRXyceWQAC3nJSgViHcYFXCXMwjvsDch2zxp` is not initialized), so every ASSERT it signs fails AUTH on v0.3 (`auth /
not_ours_no_list` 0x7bef168b without floors; with floors the last floor account is read as "the list": `auth / list_owner`).

## What changes

| | on chain today (v0.3) | after the upgrade (v0.4) |
|---|---|---|
| Program | `CYBERjpcrxMLkZyuvP3D3aEKpvuTKHiwwU8cvT5TudiZ` | the same id |
| File | `program/snipe-guard/release/snipe_guard_v03.so` (= `release/snipe_guard.so`) | `program/snipe-guard/release/snipe_guard_v04.so` |
| sha256 | `6837a5fbaf960e01a42d1fd7c8fbef51589520e9bec3eee4329e77c26c40ac57` | **`58767be5acd845bb33f24486add9a7c8529d333ea8f095d00d96d0d7c6f34b52`** |
| Size | 17,520 bytes | **17,616 bytes (+96)** |
| Room in the programdata | 26,016 bytes (the 11-24 extend; `solana program show` "Data Length 26016"; the 11-24 dump `rollback/onchain_post_upgrade.so` is 26,016 bytes) | 17,616 fit: **8,400 bytes spare, no extend** (8,355 if the room were 25,971) |
| Compiled wallets | AMS EgxfYgEb…, FRA 2g7rYv7y…, FRZ FRZh63L6… | the same three, in the same order, + **EPykqBmD…** (4th) |
| Instructions, checks, codes, allowlist, WF1 | – | unchanged |

**Source change**: one data line (the 4th 32-byte key in `logic::COMPILED`, now `[[u8; 32]; 4]`) and comments
(`program/snipe-guard/src/lib.rs`); the host test `compiled_allowlist_is_ours` pins the four keys in order.
**ELF change** (normalized `llvm-objdump` diff of the two files): 8 instructions more = the 4th key compare (4 × `lddw` + `jne`
over the key's four 8-byte words, 96 bytes); the jump / call offsets behind it shift; in one function three stack spill slots are
permuted (register allocation; same semantics; covered by the differential test below). Nothing else.

**Reproducible.** Toolchain as `build_sbf.sh` (agave release v4.4.0 tarball, whose `cargo-build-sbf` reports 4.5.0;
platform-tools v1.57 / Rust 1.95.0; `--arch v3`; `--locked`; no download needed). Built three times in three target dirs (two fresh
ones + a clean rebuild with `build_local.sh`): the same `58767be5…`. The unchanged v0.3 source rebuilt on the same toolchain gives
`6837a5fb…` (= the chain), so v0.4 = v0.3 + exactly this change. Strings scan: PASS (only `.text .shstrtab .rodata` and the same
three 4-byte runs as v0.3). Syscalls: the same 7, all registered on mainnet.

```bash
SG_RELEASE_AS=snipe_guard_v04.so SG_TARGET=/home/it/sniper-studies/sniper-dip68-build/guard/target-v04a \
  systemd-run --user --scope -q -p MemoryMax=5G nice -n 10 bash program/snipe-guard/build_sbf.sh   # -> release/snipe_guard_v04.so + .sha256
```
(`build_sbf.sh` now takes `SG_RELEASE_AS` / `SG_TARGET`; without them it behaves as before and overwrites `release/snipe_guard.so`.
`release/*.sha256` is git-ignored; the sha is in this file.)

## Tests (LiteSVM 0.17, mainnet features, on the BUILT `snipe_guard_v04.so`)

`SNIPE_GUARD_SO=$PWD/program/snipe-guard/release/snipe_guard_v04.so bash program/snipe-guard/test_local.sh` → **31 / 31 pass**:
13 host (`compiled_allowlist_is_ours` now pins 4) + 6 `svm.rs` + 8 `wf1.rs` (all v0.3 tests, unchanged, on the v0.4 file) +
**4 new in `tests/v04.rs`** (it loads v0.4 AND v0.3 side by side; `$SNIPE_GUARD_SO_V04` / `$SNIPE_GUARD_SO_V03`, defaults the
release files):

| new test | what it shows |
|---|---|
| `new_wallet_crowdexit_k_of_n_without_the_list` | EPykqB… signs, NO allowlist account: deadline only passes (late → deadline code); deadline + 8 floors, max_viol 2: 0 / 1 / 2 below pass (echo reports 1 / 2 below), 3 below aborts `floors idx 6 cnt 3 gap 1` (decoded with `client::decode`: kind `floors`, cnt 3), 8 below `cnt 8`; deadline checked before the floors; a never-created floor account = 0 (it is the worst: gap 0); closed (system, no data), foreign-owned and uninitialized token accounts = 0, classic Token counts; n = 3, max_viol 2: 2 of 3 below pass, 3 of 3 abort; max_viol 3 of 3 → `data / max_viol`; the client drops the list for a compiled wallet. The same instructions on v0.3: `auth / not_ours_no_list` and `auth / list_owner` |
| `auth_four_compiled_wallets_near_misses_and_strangers` | all 4 pass on v0.4 (v0.3: the first 3, EPykqB… refused); a near miss of each compiled key (one byte changed in each of its four 8-byte words: 16 keys) is refused; stranger, stranger + fake list, EPykqB… not signing (`not_signer`), no accounts; a compiled wallet that also passes a list → `accounts / count`; the allowlist path unchanged (listed passes, unlisted `not_listed`) |
| `v03_v04_same_answers_and_cu_except_the_new_wallet` | 700 random instructions (ASSERT shapes incl. malformed, WF1 with > 20 accounts, old ops with > 20 accounts, admin ops, unknown ops; wallets AMS / FRA / FRZ / a stranger / EPykqB…, 10% not signing) sent to both programs: **same answer and same CU on every one** except (a) EPykqB…'s ASSERTs (102): v0.3 AUTH-refuses, v0.4 answers, and (b) a stranger's AUTH: +2 CU (76 cases). All 356 compiled-wallet ASSERTs on v0.4 = the host reference (`logic::auth` + `assert_checks`), echo bytes included. 80 WF1 cases: identical |
| `compute_units_and_bytes_table` | the tables below |

**WF1 (0x57, > 20 accounts) unchanged**: the 8 `wf1.rs` tests pass on v0.4 with the same numbers as v0.3 (fail 925 / 1,025, pass
1,107, legacy 685 CU; legacy try 9 watched in 1,215 bytes), and the differential's WF1 cases give the same answer and CU on both.

**Local validator (agave 4.4.0, local only, no keys)**: `solana-test-validator` with v0.4 loaded at the CYBER id
(`--upgradeable-program … 7RbmHNNH…`, `--mint EPykqB…`; the old AMS wallet funded via `--account`), then the dip62 `sg_ops`
binary: `verify --so snipe_guard_v04.so` PASS (v0.3 file: FAIL as it must), `solana program dump` → first 17,616 bytes = `58767be5…`;
`smoke --wallet EPykqB…` **SMOKE PASS** (pass 858 CU, deadline / floors / another signer / not signing abort with their codes);
`smoke` as FRZ PASS; a stranger as `--wallet` refused (3 FAIL lines, as it must); `smoke-wf1` PASS (1,073 / 651 / 1,011 CU).
Transcript: `ops/guard/rehearsal_v04_localnet.txt` (`solana program show` there failed: no default signer, by design).
NOT rehearsed: the upgrade transaction itself and the allowlist init/add (both need keypairs; `ops/guard/rehearse_localnet.sh` uses
throwaway keypair files and an `sg_ops` built at the repo root, so it was skipped).

## Compute units (LiteSVM, the guard instruction only)

| shape | v0.3 EgxfYgEb (1st) | v0.4 EgxfYgEb (1st) | v0.4 **EPykqB (4th)** | v0.3 EPykqB via the PDA (no upgrade) |
|---|---|---|---|---|
| deadline only | 334 | 334 | **340** (+6) | 1,981 (+1,647) |
| deadline + 3 floors (max_viol 2), pass | 915 | 915 | **921** (+6) | 2,562 (+1,647) |
| deadline + 4 floors (max_viol 2), pass | 1,087 | 1,087 | **1,093** (+6) | 2,734 (+1,647) |
| deadline + 6 floors (max_viol 2), pass | 1,431 | 1,431 | **1,437** (+6) | 3,078 (+1,647) |
| deadline + 8 floors (max_viol 2), pass | 1,775 | 1,775 | **1,781** (+6) | 3,422 (+1,647) |
| deadline + 8 floors, 3 below (abort) | 1,795 | 1,795 | **1,801** (+6) | 3,442 (+1,647) |
| deadline + 8 floors, 8 below (abort) | 1,798 | 1,798 | **1,804** (+6) | 3,445 (+1,647) |
| deadline late (abort) | 337 | 337 | 343 (+6) | 1,984 (+1,647) |
| stranger, AUTH refusal | 144 | 146 (+2) | | |

- AUTH loop cost: the 4th entry pays +6 CU (three failed first-word compares) over the 1st; a stranger pays +2 (one more compare).
- The old wallets do not move: the `svm.rs` table on v0.4 = UPGRADE_WF1.md's v0.3 column exactly (deadline 334 · +echo 438 ·
  +curve 458 · 4 floors 1,101 · 6 floors 1,449 · 8 floors 1,797 · curve + 12 floors 2,617 · late 337 · 6 floors all below 1,476),
  except the AUTH refusal 144 → 146.
- On the local validator (agave 4.4.0, incl. the CU-limit instruction): EPykqB… 858 vs EgxfYgEb… 852 for sg_ops' pass case (+6).
- Budget: the worst CROWDEXIT shape (8 floors) is < 1,810 CU; it replaces Lighthouse's ~400. The try's CU limit has the room the
  dip43 tests assert (buy max 102.2k incl. Lighthouse + guard < 120k).

## Transaction bytes (measured: serialized legacy tx with − without the instruction; v0 adds the same)

Instruction data: `[0x54, flags 0x05, deadline u64, n u8, max_viol u8, n × floor u32]` = **12 + 4n bytes** (deadline only: 10).
Accounts: the wallet = the fee payer, already in the message: 1 index byte; each floor account a NEW key: 32 + 1 index byte; the
program key once: 32. Plus 1 program-index byte, 1 account-count byte, 1 data-length byte (compact-u16, < 128).

**guard bytes in the tx = 32 + 3 + (1 + n) + (12 + 4n) + 32n = 48 + 37n** (n ≥ 1; deadline only: 46). Via the allowlist PDA: + 33
(its key + 1 index byte). The Lighthouse AssertSysvarClock it replaces: 12 data bytes + its program key = **47 bytes** (`acct false`)
or **48** (`acct true`, the program passed as its own account; the engine picks the encoding at start-up by simulation; the dip43
tests use disc 15 / op 4 / acct true).

| n floors | data bytes | accounts | tx bytes, compiled (v0.4) | tx bytes via the PDA (v0.3) | net vs Lighthouse (acct true / false) |
|---|---|---|---|---|---|
| 0 (deadline only) | 10 | 1 | 46 | 79 | −2 / −1 |
| 3 | 24 | 4 | 159 | 192 | +111 / +112 |
| 4 | 28 | 5 | 196 | 229 | +148 / +149 |
| 5 | 32 | 6 | 233 | 266 | +185 / +186 |
| 6 | 36 | 7 | 270 | 303 | +222 / +223 |
| 7 | 40 | 8 | 307 | 340 | +259 / +260 |
| 8 | 44 | 9 | 344 | 377 | +296 / +297 |

Net change of a try that swaps Lighthouse for the guard: **+37n bytes** (acct-true Lighthouse) or **+37n + 1** (acct false); the PDA
path adds 33 more. In a v1 (SIMD-0385) transaction every instruction has a fixed 4-byte header instead of 3 compact bytes: guard
49 + 37n, Lighthouse 48 / 49, the same net. A full try with floors: the engine test `dip43_guard_holders_floors_size_and_semantics`
(`src/bin/snipe_engine/dip43_guard_tests.rs`, `sender_try`) asserts only `<= 1232`; its printed numbers from an OLDER engine build
(`/home/it/sniper-studies/sniper-predl7/engine_port/test_release_52b.log`, not re-run here): N 10 with the largest tip and the
loaded-data limit → **8 floors fit, 1,198 bytes (compiled wallet)** / 8 floors, 1,231 bytes (listed wallet via the PDA), 2 dropped.
The dip68 try body may differ: re-run that test on the engine.

## Upgrade checklist

```bash
P=CYBERjpcrxMLkZyuvP3D3aEKpvuTKHiwwU8cvT5TudiZ
NEW=program/snipe-guard/release/snipe_guard_v04.so
OLD=program/snipe-guard/release/snipe_guard_v03.so
G=target/release/sg_ops

# ---- 1. PRE-CHECKS (nothing is sent) ----
sha256sum $NEW $OLD                              # 58767be5…6f34b52 / 6837a5fb…6c40ac57
stat -c %s $NEW                                  # 17616
solana program show $P -u $RPC -k $PAYER         # Authority 7RbmHNNH…Ln9T, Data Length 26016, ProgramData ABmSK92c…78D9
solana-keygen pubkey $AUTH                       # must print 7RbmHNNHMvByKUyzJAy8xSpo4Getk7iUDm4RW7H6Ln9T
solana balance -k $PAYER -u $RPC                 # >= 0.13 SOL (buffer, comes back; see below)
solana program dump $P ops/guard/rollback/onchain_pre_v04.so -u $RPC
head -c 17520 ops/guard/rollback/onchain_pre_v04.so | sha256sum           # 6837a5fb…6c40ac57 (= v0.3 = $OLD)
tail -c +17521 ops/guard/rollback/onchain_pre_v04.so | tr -d '\0' | wc -c  # 0
$G verify --cluster $RPC --program-id $P --so $OLD --expect-authority 7RbmHNNHMvByKUyzJAy8xSpo4Getk7iUDm4RW7H6Ln9T   # VERIFY PASS
$G smoke  --cluster $RPC --program-id $P --wallet EPykqBmDben82cergeTnyhu78ernNeoJ3nhFFRnQYK4x
#   BEFORE: SMOKE FAIL, its PASS case answers "auth list_owner" / deadline + floors "auth …" = v0.3, not upgraded yet (expected)

# ---- 2. UPGRADE (no extend: 17,616 <= 26,016) ----
solana program deploy $NEW --program-id $P --upgrade-authority $AUTH -k $PAYER -u $RPC \
  --with-compute-unit-price 10000 --max-sign-attempts 20
# stopped half way? `solana program show --buffers -k $PAYER -u $RPC`, then resume with `--buffer <BUFFER_KEYPAIR>` or
# `solana program close <BUFFER> -k $PAYER -u $RPC` (the buffer's SOL comes back) and run step 2 again. The program keeps v0.3
# until the final transaction of the deploy.

# ---- 3. POST-CHECKS ----
solana program dump $P ops/guard/rollback/onchain_post_v04.so -u $RPC
head -c 17616 ops/guard/rollback/onchain_post_v04.so | sha256sum           # 58767be5…6f34b52
tail -c +17617 ops/guard/rollback/onchain_post_v04.so | tr -d '\0' | wc -c  # 0
$G verify --cluster $RPC --program-id $P --so $NEW --expect-authority 7RbmHNNHMvByKUyzJAy8xSpo4Getk7iUDm4RW7H6Ln9T   # VERIFY PASS
$G smoke  --cluster $RPC --program-id $P --wallet EPykqBmDben82cergeTnyhu78ernNeoJ3nhFFRnQYK4x --payer 7RbmHNNHMvByKUyzJAy8xSpo4Getk7iUDm4RW7H6Ln9T
#   SMOKE PASS: EPykqB… passes (deadline + 2 empty floors, echo [5, 2, 0]); deadline -50, 2 of 2 floors gone, another signer, not signing abort
$G smoke  --cluster $RPC --program-id $P --payer 7RbmHNNHMvByKUyzJAy8xSpo4Getk7iUDm4RW7H6Ln9T     # the old AMS wallet: SMOKE PASS as before
$G smoke-wf1 --cluster $RPC --program-id $P --payer EPykqBmDben82cergeTnyhu78ernNeoJ3nhFFRnQYK4x   # SMOKE-WF1 PASS (0x59c1c183 …)
$G allow-list --cluster $RPC --program-id $P     # the PDA GCvd3m9s… still "not initialized"
# then: cp $NEW program/snipe-guard/release/snipe_guard.so and commit (sg_ops verify's default --so and test_svm.sh follow the chain)
```

`--payer` on the smokes: simulations only (no key, nothing signed); the payer just has to exist with lamports. Without it the "not
signing" case is paid by the first OTHER compiled wallet (EgxfYgEb… for `--wallet EPykqB…`, 2g7rYv7y… for the default AMS); if that
wallet is empty the case fails `AccountNotFound` (seen on the local validator for the default smoke: not a program fault). The
authority 7RbmHNNH… or EPykqB… itself (both funded) avoid it.

**SOL needed (estimate)**: the deploy writes a buffer of 17,616 + 37 header bytes (the lead's rule of thumb len + 45 gives the same
to 0.0001), rent-exempt = (bytes + 128) × lamports per byte:
- at 6,960 lamports per byte (3,480 × 2, the default genesis; the local validator charged it): **0.1238 SOL**;
- at 5,080 lamports per byte (what mainnet charged in the 11-10 / 11-24 deploy notes, DEPLOY.md / UPGRADE_WF1.md): **0.0903 SOL**;
- **the buffer SOL comes back** to the payer when the upgrade completes (or on `solana program close <BUFFER>`); nothing new stays
  locked (the programdata keeps its 26,016-byte room and rent); fees for ~18–20 write transactions + the upgrade < 0.001 SOL at
  `--with-compute-unit-price 10000`. **Have >= 0.13 SOL on `$PAYER`** (confirm the buffer's rent with `solana rent 17653 -u $RPC`: data length 17,616 + 37).

**Live runs**: the upgrade swaps the code in one transaction; a try that lands in that slot fails once (the new code is usable from
the next slot). The old wallets behave identically (same answers, same CU: differential test). Do it in a pause window if that
one slot matters.

## Rollback

```bash
solana program deploy $OLD --program-id $P --upgrade-authority $AUTH -k $PAYER -u $RPC \
  --with-compute-unit-price 10000 --max-sign-attempts 20                    # v0.3 back (17,520 bytes, the same room)
$G verify --cluster $RPC --program-id $P --so $OLD --expect-authority 7RbmHNNHMvByKUyzJAy8xSpo4Getk7iUDm4RW7H6Ln9T   # VERIFY PASS
$G smoke  --cluster $RPC --program-id $P --payer 7RbmHNNHMvByKUyzJAy8xSpo4Getk7iUDm4RW7H6Ln9T                         # SMOKE PASS
```
Needs the same temporary buffer SOL (~0.09–0.12, refunded). Instant engine-side rollback: run EPykqB… without the guard (Lighthouse
deadline, `--presend-live-guard off`): nothing on chain needs to change.

## The NO-UPGRADE alternative: the allowlist PDA on v0.3

```bash
$G allow-init --cluster $RPC --program-id $P --payer $PAYER --authority $AUTH --admin <ADMIN_PUBKEY> --yes   # once; the upgrade authority signs
$G allow-add  --cluster $RPC --program-id $P --admin <ADMIN_KEYPAIR> --wallet EPykqBmDben82cergeTnyhu78ernNeoJ3nhFFRnQYK4x --yes
$G allow-list --cluster $RPC --program-id $P     # PDA GCvd3m9sBRXyceWQAC3nJSgViHcYFXCXMwjvsDch2zxp, admin, the wallet
$G smoke --cluster $RPC --program-id $P --wallet EPykqBmDben82cergeTnyhu78ernNeoJ3nhFFRnQYK4x --allowlist GCvd3m9sBRXyceWQAC3nJSgViHcYFXCXMwjvsDch2zxp
```
- One-time: the PDA's rent (546 bytes: 0.0047 SOL at 6,960/byte, ~0.0034 at 5,080), locked; two admin transactions; the upgrade
  authority must still sign `allow-init` (the same key the upgrade needs), so it saves no key handling.
- **Per try: +33 bytes (the PDA key + 1 index byte) and +1,647 CU** (measured on v0.3 above: deadline 1,981 vs 334; 8 floors 3,422
  vs 1,775), on every try. In the 8-floor full try of the old engine log that was 1,231 of 1,232 bytes: one byte from not fitting.
- The engine (`--presend-live-guard-allowlist <PDA>`) must carry the PDA LAST. NOTE: the snipe-guard crate on this branch is v0.4:
  its `Guard::accounts` never appends the list for EPykqB… (compiled in its host copy), so an engine built from this branch cannot
  use the PDA path for EPykqB… against v0.3 (its tries would fail AUTH `list_owner`; the dip43 start-up check, ps43_guard.rs, then
  refuses to start: fail closed). The PDA path is for an engine built against the v0.3 crate.
- Verdict: the upgrade costs one ~0.1 SOL buffer that comes back and gives the cheapest path (+6 CU, 0 bytes); the PDA path costs
  1,647 CU and 33 bytes on every try forever.

## Notes for the engine / tools (not changed here: `src/` belongs to the engine build)

- `src/bin/sg_ops.rs:294, 302` (`allow-list`) print only "AMS/FRA/FRZ" and `COMPILED[0..3]`: cosmetic, the 4th entry is not listed.
  `sg_ops`'s keystore guard (`is_compiled` on a program keystore) covers EPykqB… automatically once rebuilt.
- `bash program/snipe-guard/test_svm.sh` defaults to `release/snipe_guard.so` (v0.3 until the upgrade): `svm.rs`
  `auth_first_compiled_wallets_only` (all compiled wallets must pass) fails on that file until the post-upgrade `cp`. Test v0.4 with
  `SNIPE_GUARD_SO=…/snipe_guard_v04.so`.
