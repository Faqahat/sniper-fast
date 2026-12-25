# snipe-guard error codes (PRIVATE: never publish; the chain shows only the numbers)

A failed guard returns `ProgramError::Custom(code)`. `code = ((raw ^ K1) * M + K2) mod 2^32` with the private constants in
`program/snipe-guard/src/lib.rs` (`logic::K1 / M / K2`, M odd = invertible), where `raw` packs 16 bits:

| bits | field | meaning |
|---|---|---|
| 0-3 | kind | 1 auth, 2 data, 3 accounts, 4 deadline, 5 curve_high, 6 curve_deep, 7 floors, 8 admin, 9 wf1 (v0.3), 10 floors_a (v0.5), 11 size (v0.6) |
| 4-7 | idx | auth/data/accounts/admin: the sub-reason below; floors: the index (in the try's `guard.floors`) of the holder furthest below its floor |
| 8-11 | cnt | floors: how many holders were below (capped 15) |
| 12-15 | gap | how far: deadline = slots late (1: 1, 2: 2, 3: 3-4, 4: 5-8, 5: 9-16, 6: 17-64, 7: >64); curve = beyond the band edge (1: <0.5%, 2: 0.5-1%, 3: 1-2%, 4: 2-5%, 5: 5-10%, 6: 10-20%, 7: >=20%); floors = what the worst holder still holds of its floor (0: nothing, sold out / closed, 1: <25%, 2: 25-50%, 3: 50-75%, 4: 75-90%, 5: 90-100%) |

Decoders: `snipe_guard::client::decode` (engine: `guard_abort {kind, idx, cnt, gap_bucket, gap, sub, code}` on presend_attempt_land),
`ops/guard/sg-ops.sh decode 0x…` (one code), `ops/guard/sg-ops.sh codes` (this table). Codes that do not decode (e.g. pump's 6042 =
0x179a, Lighthouse's 0x1771) are not ours: logged raw. Check order in the program: auth (before anything), then data parsing / deadline /
curve / floors in that order, then the account count; the first failure is returned.

On success with the echo flag (0x80; smoke test only) the program sets 3 bytes of return data: [flags & 0x07, n_floors | violators << 4,
tightest margin bucket of the holders at or above their floor (1: <110%, 2: <125%, 3: <150%, 4: <200%, 5: more; 0: none)]. In a real try
the later Token-2022 ATA create overwrites the return data, so the engine does not request it.

## Instruction layout (private)

`[op 0x54, flags, (deadline u64 LE)?, (lo u64, hi u64)?, (n u8, max_viol u8, n x floor u32 whole tokens)?]`; flags 0x01 deadline,
0x02 curve, 0x04 floors, 0x80 echo. Accounts: wallet (signer), curve token account?, n floor token accounts (holders' Token-2022 ATAs),
allowlist PDA (last, only for a wallet not compiled in). Admin ops: 0x6a INIT `[op, bump, admin 32, lamports u64]` (payer s/w, list w,
upgrade authority s, programdata, system program); 0x37 ADD / 0x60 REMOVE / 0x3a ADMIN `[op, key 32]` (admin s, list w). Allowlist PDA
= create_program_address([seed ce b5 c3 bb 6e 5a 49 90, [bump]], program); data = admin 32 | bump | n | 16 x key 32.

## v0.3 (dip62): the WF1 instruction

`[op 0x57, last valid slot u64, T u64, B u64, n u8 1..40, flags u8 0..3]`; accounts (read-only): n watched token accounts, our own
token account (flags bit 0), the bonding curve (bit 1). No AUTH. Served only with more than 20 accounts (fewer: repeat the last
one). Failures are kind 9 (`wf1`), idx = SPEC 9.2's error number, cnt = gap = 0:

| kind | idx | meaning | code |
|---|---|---|---|
| wf1 (9) | 1 | no_watched_holder | 0x59c1c183 |
| wf1 (9) | 2 | slot_late | 0x9aa0b053 |
| wf1 (9) | 3 | own_holding | 0xdb7f9f23 |
| wf1 (9) | 4 | bad_data | 0x15671773 |
| wf1 (9) | 5 | accounts_short | 0x56460643 |
| wf1 (9) | 6 | curve_below_floor | 0x9724f513 |

The engine maps them to the try results g1_no_holder .. g6_floor (`arbx::wf1_live::classify`). ops/guard/UPGRADE_WF1.md.

## v0.5 (dip79): 16 floors and the group-A threshold

`[op 0x54, flags, (deadline u64)?, (lo u64, hi u64)?, (n u8, max_viol u8, (ga u8)?, n x floor u32)?]`: n up to 16 (v0.4: 12); the
new flag 0x08 (only with the floors flag 0x04) puts ONE byte `ga` behind `max_viol`: low nibble n_a (the FIRST n_a floors are group A;
1..15, n_a <= n; 0 = no group A, then the byte must be 0x00), high nibble max_viol_a (< n_a). More than max_viol_a of group A below ->
kind 10 `floors_a` (idx = the worst holder OF GROUP A, cnt = how many of group A are below, gap as floors); else more than max_viol of
all n below -> kind 7 `floors` as before. A v0.4 program answers the new flag with `data / flags` and 13..16 floors with `data / n`.
The echo's n nibble is n & 15 (16 floors: 0).

| kind | idx | meaning | example code |
|---|---|---|---|
| data (2) | 8 | group (the group byte: n_a > n, max_viol_a >= n_a, n_a 0 with a threshold, or the flag without floors) | 0x1e4ce4ae |
| floors_a (10) | holder # | gap 0: 0% held (sold out / closed) | 0xa0b2bdc6 (cnt 2) |
| floors_a (10) | holder # | gap 1: <25% of floor | 0xc1c3edc6 (cnt 2) |
| floors_a (10) | holder # | gap 2: 25-50% | 0xe2d51dc6 (cnt 2) |
| floors_a (10) | holder # | gap 3: 50-75% | 0x03e64dc6 (cnt 2); idx 0 cnt 3: 0xf5f760c6 |
| floors_a (10) | holder # | gap 4: 75-90% | 0x24f77dc6 (cnt 2) |
| floors_a (10) | holder # | gap 5: 90-100% | 0x4608adc6 (cnt 2) |

The engine logs both as `guard_abort {kind: "floors" | "floors_a", idx, cnt, ...}` (result `guard_abort`). ops/guard/UPGRADE_V05.md.

## Table (generated: `sg-ops.sh codes`)

| kind | idx | meaning | example code (cnt 0, gap 0) |
|---|---|---|---|
| auth (1) | 1 | no_accounts | 0xfa3138eb |
| auth (1) | 2 | not_signer | 0x3b1027bb |
| auth (1) | 3 | not_ours_no_list | 0x7bef168b |
| auth (1) | 4 | list_owner | 0xb5d68edb |
| auth (1) | 5 | list_len | 0xf6b57dab |
| auth (1) | 6 | list_addr | 0x37946c7b |
| auth (1) | 7 | not_listed | 0x78735b4b |
| data (2) | 1 | op | 0x662349fe |
| data (2) | 2 | flags | 0xa70238ce |
| data (2) | 3 | short | 0xe7e1279e |
| data (2) | 4 | n | 0x21c89fee |
| data (2) | 5 | band | 0x62a78ebe |
| data (2) | 6 | trailing | 0xa3867d8e |
| data (2) | 7 | max_viol | 0xe4656c5e |
| accounts (3) | 1 | count | 0xd2155b11 |
| accounts (3) | 2 | too_many | 0x12f449e1 |
| accounts (3) | 3 | clock | 0x53d338b1 |
| accounts (3) | 4 | dup | 0x8dbab101 |
| deadline (4) | 0 | gap 1: 1 slot | 0x1e39ad54 |
| deadline (4) | 0 | gap 2: 2 slots | 0x3f4add54 |
| deadline (4) | 0 | gap 3: 3-4 slots | 0x605c0d54 |
| deadline (4) | 0 | gap 4: 5-8 slots | 0x816d3d54 |
| deadline (4) | 0 | gap 5: 9-16 slots | 0xa27e6d54 |
| deadline (4) | 0 | gap 6: 17-64 slots | 0xc38f9d54 |
| deadline (4) | 0 | gap 7: >64 slots | 0xe4a0cd54 |
| curve_high (5) | 0 | gap 1: <0.5% | 0x8a2bbe67 |
| curve_high (5) | 0 | gap 2: 0.5-1% | 0xab3cee67 |
| curve_high (5) | 0 | gap 3: 1-2% | 0xcc4e1e67 |
| curve_high (5) | 0 | gap 4: 2-5% | 0xed5f4e67 |
| curve_high (5) | 0 | gap 5: 5-10% | 0x0e707e67 |
| curve_high (5) | 0 | gap 6: 10-20% | 0x2f81ae67 |
| curve_high (5) | 0 | gap 7: >=20% | 0x5092de67 |
| curve_deep (6) | 0 | gap 1: <0.5% | 0xf61dcf7a |
| curve_deep (6) | 0 | gap 2: 0.5-1% | 0x172eff7a |
| curve_deep (6) | 0 | gap 3: 1-2% | 0x38402f7a |
| curve_deep (6) | 0 | gap 4: 2-5% | 0x59515f7a |
| curve_deep (6) | 0 | gap 5: 5-10% | 0x7a628f7a |
| curve_deep (6) | 0 | gap 6: 10-20% | 0x9b73bf7a |
| curve_deep (6) | 0 | gap 7: >=20% | 0xbc84ef7a |
| floors (7) | holder # | gap 0: 0% held (sold out / closed) | 0x5cdc8a8d |
| floors (7) | holder # | gap 1: <25% of floor | 0x7dedba8d |
| floors (7) | holder # | gap 2: 25-50% | 0x9efeea8d |
| floors (7) | holder # | gap 3: 50-75% | 0xc0101a8d |
| floors (7) | holder # | gap 4: 75-90% | 0xe1214a8d |
| floors (7) | holder # | gap 5: 90-100% | 0x02327a8d |
| admin (8) | 1 | count | 0xedcfb070 |
| admin (8) | 2 | signer | 0x2eae9f40 |
| admin (8) | 3 | programdata | 0x6f8d8e10 |
| admin (8) | 4 | not_authority | 0xa9750660 |
| admin (8) | 5 | list_addr | 0xea53f530 |
| admin (8) | 6 | list_state | 0x2b32e400 |
| admin (8) | 7 | not_admin | 0x6c11d2d0 |
| admin (8) | 8 | full | 0xa5f94b20 |
| admin (8) | 9 | present | 0xe6d839f0 |
| admin (8) | 10 | absent | 0x27b728c0 |
| admin (8) | 11 | zero_key | 0x68961790 |
| admin (8) | 12 | cpi | 0xa27d8fe0 |
| admin (8) | 13 | data | 0xe35c7eb0 |
| admin (8) | 14 | system | 0x243b6d80 |

## v0.6 (dip104): kind 11 `size`, the SIZE instruction (op 0x5b; sniper-handoff/dip104/DESIGN.md)

A failure of pump's own buy inside SIZE is NOT one of these: it comes out as pump's own code (6042 = the price above the limit) at SIZE's place in the transaction.

| kind | idx | meaning | code (decimal) |
|---|---|---|---|
| size (11) | 1 | bad_data (not 30 bytes, or the map's four high bits) | 0x31a5e3a9 (832955305) |
| size (11) | 2 | accounts (not 18, or a repeat that cannot be) | 0x7284d279 (1921307257) |
| size (11) | 3 | not_pump (account 16 is not the pump program) | 0xb363c149 (3009659209) |
| size (11) | 4 | not_his_account (the 18th is not a Token / Token-2022 account of this mint, and not "no account") | 0xed4b3999 (3981130137) |
| size (11) | 5 | curve_short (the curve account holds fewer than 24 bytes) | 0x2e2a2869 (774514793) |
| size (11) | 6 | no_buy: the map or a size of 0 says no buy in cell 0 (cnt = the cell = 3 x sold + depth class) | 0x6f091739 (1862866745) |
| size (11) | 6 | no_buy: the map or a size of 0 says no buy in cell 1 (cnt = the cell = 3 x sold + depth class) | 0x611a2a39 (1629104697) |
| size (11) | 6 | no_buy: the map or a size of 0 says no buy in cell 2 (cnt = the cell = 3 x sold + depth class) | 0x8ae6f139 (2330390841) |
| size (11) | 6 | no_buy: the map or a size of 0 says no buy in cell 3 (cnt = the cell = 3 x sold + depth class) | 0x7cf80439 (2096628793) |
| size (11) | 6 | no_buy: the map or a size of 0 says no buy in cell 4 (cnt = the cell = 3 x sold + depth class) | 0x374d6339 (927818553) |
| size (11) | 6 | no_buy: the map or a size of 0 says no buy in cell 5 (cnt = the cell = 3 x sold + depth class) | 0x295e7639 (694056505) |
