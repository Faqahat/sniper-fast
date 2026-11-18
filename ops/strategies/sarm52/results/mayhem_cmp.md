# S-ARM arm rules on Mayhem tokens only (PAPER, 0.8 SOL, 25.4 h of the cont shadow window, slots 470684744..471108067)
Tries: K = 5 per armed slot (the shadow's assumption). Fee per failed try: 5,110 lamports (engine, measured) and 10,500. Mayhem = bonding-curve byte 81 == 1.

## MAYHEM tokens

| rule | landing | windows | armed slots | fills | net SOL | mSOL/fill | win % | net w/o top 5 | tries/fill | net after 5,110 | net after 10,500 | per day after 5,110 |
|---|---|---|---|---|---|---|---|---|---|---|---|---|
| frozen th30 | 25 ms | 8,751 | 59,158 | 3,738 | +168.5 | +45.1 | 60 | +167.0 | 79 | +167.0 | +165.4 | +158.1 |
| frozen th30 | 50 ms | 8,751 | 59,158 | 3,354 | +90.9 | +27.1 | 52 | +89.4 | 88 | +89.4 | +87.8 | +84.6 |
| frozen th30 | 90 ms | 8,751 | 59,158 | 3,064 | +30.7 | +10.0 | 46 | +29.2 | 97 | +29.2 | +27.6 | +27.6 |
| th20 | 25 ms | 10,456 | 80,573 | 4,534 | +193.7 | +42.7 | 59 | +192.2 | 89 | +191.6 | +189.4 | +181.3 |
| th20 | 50 ms | 10,456 | 80,573 | 4,058 | +101.8 | +25.1 | 51 | +100.3 | 99 | +99.7 | +97.5 | +94.4 |
| th20 | 90 ms | 10,456 | 80,573 | 3,671 | +31.1 | +8.5 | 44 | +29.6 | 110 | +29.0 | +26.8 | +27.4 |
| th10 | 25 ms | 13,070 | 107,978 | 5,579 | +238.5 | +42.8 | 58 | +237.0 | 97 | +235.8 | +232.9 | +223.2 |
| th10 | 50 ms | 13,070 | 107,978 | 4,997 | +123.2 | +24.7 | 50 | +121.7 | 108 | +120.4 | +117.5 | +114.0 |
| th10 | 90 ms | 13,070 | 107,978 | 4,546 | +38.3 | +8.4 | 43 | +36.8 | 119 | +35.5 | +32.6 | +33.6 |
| th0 | 25 ms | 18,716 | 154,881 | 6,924 | +263.1 | +38.0 | 56 | +261.6 | 112 | +259.2 | +255.0 | +245.3 |
| th0 | 50 ms | 18,716 | 154,881 | 6,227 | +138.0 | +22.2 | 48 | +136.5 | 124 | +134.0 | +129.8 | +126.8 |
| th0 | 90 ms | 18,716 | 154,881 | 5,655 | +44.0 | +7.8 | 42 | +42.5 | 137 | +40.1 | +35.9 | +37.9 |
| th40 | 25 ms | 7,358 | 42,735 | 2,964 | +126.6 | +42.7 | 59 | +125.1 | 72 | +125.6 | +124.4 | +118.8 |
| th40 | 50 ms | 7,358 | 42,735 | 2,638 | +69.8 | +26.5 | 52 | +68.3 | 81 | +68.7 | +67.5 | +65.0 |
| th40 | 90 ms | 7,358 | 42,735 | 2,398 | +14.3 | +6.0 | 44 | +12.8 | 89 | +13.2 | +12.1 | +12.5 |
| always (top holder >= 3% + dump <= 20 slots, no model) | 25 ms | 34,564 | 740,083 | 11,964 | +290.0 | +24.2 | 45 | +288.5 | 309 | +271.1 | +251.1 | +256.5 |
| always (top holder >= 3% + dump <= 20 slots, no model) | 50 ms | 34,564 | 740,083 | 10,762 | +122.2 | +11.4 | 38 | +120.7 | 344 | +103.2 | +83.3 | +97.7 |
| always (top holder >= 3% + dump <= 20 slots, no model) | 90 ms | 34,564 | 740,083 | 9,830 | -1.5 | -0.2 | 31 | -3.0 | 376 | -20.4 | -40.3 | -19.3 |
| no model: top holder >= 12% | 25 ms | 17,202 | 317,391 | 9,186 | +279.6 | +30.4 | 50 | +278.1 | 173 | +271.5 | +262.9 | +256.9 |
| no model: top holder >= 12% | 50 ms | 17,202 | 317,391 | 8,327 | +132.7 | +15.9 | 42 | +131.2 | 191 | +124.5 | +116.0 | +117.9 |
| no model: top holder >= 12% | 90 ms | 17,202 | 317,391 | 7,630 | +21.3 | +2.8 | 35 | +19.8 | 208 | +13.2 | +4.6 | +12.5 |
| no model: dump <= 5 slots ago | 25 ms | 60,244 | 386,017 | 12,468 | +368.3 | +29.5 | 51 | +366.8 | 155 | +358.4 | +348.0 | +339.2 |
| no model: dump <= 5 slots ago | 50 ms | 60,244 | 386,017 | 11,083 | +172.2 | +15.5 | 44 | +170.7 | 174 | +162.4 | +152.0 | +153.7 |
| no model: dump <= 5 slots ago | 90 ms | 60,244 | 386,017 | 9,985 | +27.4 | +2.7 | 38 | +25.9 | 193 | +17.5 | +7.1 | +16.6 |
| no model: holder >= 12% and dump <= 5 slots | 25 ms | 28,634 | 172,706 | 9,486 | +316.7 | +33.4 | 53 | +315.2 | 91 | +312.3 | +307.7 | +295.6 |
| no model: holder >= 12% and dump <= 5 slots | 50 ms | 28,634 | 172,706 | 8,500 | +158.3 | +18.6 | 46 | +156.8 | 102 | +153.9 | +149.2 | +145.6 |
| no model: holder >= 12% and dump <= 5 slots | 90 ms | 28,634 | 172,706 | 7,727 | +41.9 | +5.4 | 41 | +40.4 | 112 | +37.5 | +32.9 | +35.5 |
| no model: dump <= 2 slots ago | 25 ms | 96,961 | 227,098 | 7,980 | +228.4 | +28.6 | 53 | +226.9 | 142 | +222.6 | +216.5 | +210.7 |
| no model: dump <= 2 slots ago | 50 ms | 96,961 | 227,098 | 7,075 | +102.3 | +14.5 | 46 | +100.8 | 160 | +96.5 | +90.4 | +91.3 |
| no model: dump <= 2 slots ago | 90 ms | 96,961 | 227,098 | 6,429 | +8.8 | +1.4 | 40 | +7.3 | 177 | +3.0 | -3.1 | +2.9 |
| th30 with a mid-slot clock (engine-like) | 25 ms | 8,330 | 59,336 | 3,725 | +167.1 | +44.9 | 60 | +165.6 | 80 | +165.6 | +164.0 | +156.7 |
| th30 with a mid-slot clock (engine-like) | 50 ms | 8,330 | 59,336 | 3,345 | +89.9 | +26.9 | 52 | +88.4 | 89 | +88.4 | +86.8 | +83.7 |
| th30 with a mid-slot clock (engine-like) | 90 ms | 8,330 | 59,336 | 3,049 | +28.9 | +9.5 | 46 | +27.4 | 97 | +27.4 | +25.8 | +25.9 |
| th30 with an empty ledger (cold start) | 25 ms | 48 | 98 | 8 | +0.9 | +107.0 | 50 | -0.3 | 61 | +0.9 | +0.9 | +0.8 |
| th30 with an empty ledger (cold start) | 50 ms | 48 | 98 | 8 | +0.9 | +107.0 | 50 | -0.3 | 61 | +0.9 | +0.9 | +0.8 |
| th30 with an empty ledger (cold start) | 90 ms | 48 | 98 | 7 | +0.2 | +26.3 | 43 | -0.2 | 70 | +0.2 | +0.2 | +0.2 |

## NORMAL tokens

| rule | landing | windows | armed slots | fills | net SOL | mSOL/fill | win % | net w/o top 5 | tries/fill | net after 5,110 | net after 10,500 | per day after 5,110 |
|---|---|---|---|---|---|---|---|---|---|---|---|---|
| frozen th30 | 25 ms | 17,984 | 87,485 | 1,457 | +2.4 | +1.7 | 40 | +0.9 | 300 | +0.2 | -2.2 | +0.2 |
| frozen th30 | 50 ms | 17,984 | 87,485 | 1,311 | -7.2 | -5.5 | 34 | -8.7 | 334 | -9.4 | -11.8 | -8.9 |
| frozen th30 | 90 ms | 17,984 | 87,485 | 1,189 | -13.5 | -11.4 | 29 | -15.0 | 368 | -15.8 | -18.1 | -14.9 |
| th20 | 25 ms | 26,277 | 145,396 | 2,393 | -5.3 | -2.2 | 38 | -6.8 | 304 | -9.0 | -12.9 | -8.5 |
| th20 | 50 ms | 26,277 | 145,396 | 2,168 | -17.9 | -8.2 | 32 | -19.4 | 335 | -21.6 | -25.5 | -20.4 |
| th20 | 90 ms | 26,277 | 145,396 | 1,992 | -27.0 | -13.6 | 27 | -28.5 | 365 | -30.7 | -34.6 | -29.1 |
| th10 | 25 ms | 37,043 | 239,546 | 3,743 | -29.1 | -7.8 | 33 | -30.6 | 320 | -35.2 | -41.7 | -33.3 |
| th10 | 50 ms | 37,043 | 239,546 | 3,454 | -45.2 | -13.1 | 28 | -46.7 | 347 | -51.3 | -57.8 | -48.6 |
| th10 | 90 ms | 37,043 | 239,546 | 3,236 | -55.7 | -17.2 | 24 | -57.2 | 370 | -61.9 | -68.3 | -58.5 |
| th0 | 25 ms | 51,285 | 402,491 | 5,574 | -63.7 | -11.4 | 29 | -65.2 | 361 | -74.0 | -84.8 | -70.0 |
| th0 | 50 ms | 51,285 | 402,491 | 5,233 | -83.8 | -16.0 | 24 | -85.3 | 385 | -94.1 | -105.0 | -89.1 |
| th0 | 90 ms | 51,285 | 402,491 | 4,946 | -95.7 | -19.3 | 20 | -97.2 | 407 | -105.9 | -116.8 | -100.3 |
| th40 | 25 ms | 11,855 | 52,220 | 911 | +3.2 | +3.6 | 42 | +1.7 | 287 | +1.9 | +0.5 | +1.8 |
| th40 | 50 ms | 11,855 | 52,220 | 807 | -3.2 | -4.0 | 36 | -4.7 | 324 | -4.5 | -6.0 | -4.3 |
| th40 | 90 ms | 11,855 | 52,220 | 743 | -8.5 | -11.4 | 30 | -10.0 | 351 | -9.8 | -11.2 | -9.3 |
| always (top holder >= 3% + dump <= 20 slots, no model) | 25 ms | 85,531 | 1,699,990 | 12,217 | -270.2 | -22.1 | 21 | -271.7 | 696 | -313.6 | -359.4 | -296.8 |
| always (top holder >= 3% + dump <= 20 slots, no model) | 50 ms | 85,531 | 1,699,990 | 11,727 | -274.8 | -23.4 | 18 | -276.3 | 725 | -318.2 | -364.0 | -301.2 |
| always (top holder >= 3% + dump <= 20 slots, no model) | 90 ms | 85,531 | 1,699,990 | 11,259 | -275.9 | -24.5 | 14 | -277.4 | 755 | -319.3 | -365.2 | -302.2 |
| no model: top holder >= 12% | 25 ms | 6,738 | 121,898 | 1,351 | -26.0 | -19.2 | 26 | -27.5 | 451 | -29.1 | -32.4 | -27.5 |
| no model: top holder >= 12% | 50 ms | 6,738 | 121,898 | 1,312 | -31.2 | -23.8 | 21 | -32.7 | 465 | -34.3 | -37.6 | -32.5 |
| no model: top holder >= 12% | 90 ms | 6,738 | 121,898 | 1,270 | -34.6 | -27.2 | 17 | -36.1 | 480 | -37.7 | -41.0 | -35.7 |
| no model: dump <= 5 slots ago | 25 ms | 106,435 | 571,697 | 6,427 | -137.7 | -21.4 | 25 | -139.2 | 445 | -152.3 | -167.7 | -144.1 |
| no model: dump <= 5 slots ago | 50 ms | 106,435 | 571,697 | 6,082 | -145.9 | -24.0 | 21 | -147.4 | 470 | -160.6 | -176.0 | -151.9 |
| no model: dump <= 5 slots ago | 90 ms | 106,435 | 571,697 | 5,778 | -151.0 | -26.1 | 18 | -152.5 | 495 | -165.6 | -181.0 | -156.7 |
| no model: holder >= 12% and dump <= 5 slots | 25 ms | 8,521 | 45,089 | 843 | -20.3 | -24.1 | 30 | -21.8 | 267 | -21.5 | -22.7 | -20.3 |
| no model: holder >= 12% and dump <= 5 slots | 50 ms | 8,521 | 45,089 | 810 | -23.6 | -29.2 | 25 | -25.1 | 278 | -24.8 | -26.0 | -23.5 |
| no model: holder >= 12% and dump <= 5 slots | 90 ms | 8,521 | 45,089 | 777 | -25.7 | -33.1 | 21 | -27.2 | 290 | -26.8 | -28.1 | -25.4 |
| no model: dump <= 2 slots ago | 25 ms | 122,774 | 262,965 | 3,375 | -77.1 | -22.9 | 27 | -78.6 | 390 | -83.9 | -91.0 | -79.4 |
| no model: dump <= 2 slots ago | 50 ms | 122,774 | 262,965 | 3,163 | -78.4 | -24.8 | 23 | -79.9 | 416 | -85.2 | -92.2 | -80.6 |
| no model: dump <= 2 slots ago | 90 ms | 122,774 | 262,965 | 2,983 | -80.3 | -26.9 | 20 | -81.8 | 441 | -87.0 | -94.1 | -82.4 |
| th30 with a mid-slot clock (engine-like) | 25 ms | 16,065 | 84,862 | 1,447 | +1.8 | +1.2 | 39 | +0.3 | 293 | -0.4 | -2.7 | -0.4 |
| th30 with a mid-slot clock (engine-like) | 50 ms | 16,065 | 84,862 | 1,310 | -7.7 | -5.9 | 33 | -9.2 | 324 | -9.9 | -12.1 | -9.3 |
| th30 with a mid-slot clock (engine-like) | 90 ms | 16,065 | 84,862 | 1,189 | -14.1 | -11.8 | 28 | -15.6 | 357 | -16.2 | -18.5 | -15.4 |
| th30 with an empty ledger (cold start) | 25 ms | 1,103 | 2,889 | 54 | +0.3 | +6.4 | 44 | -0.8 | 268 | +0.3 | +0.2 | +0.3 |
| th30 with an empty ledger (cold start) | 50 ms | 1,103 | 2,889 | 49 | -0.3 | -6.1 | 39 | -1.3 | 295 | -0.4 | -0.5 | -0.4 |
| th30 with an empty ledger (cold start) | 90 ms | 1,103 | 2,889 | 40 | -1.1 | -28.6 | 28 | -1.7 | 361 | -1.2 | -1.3 | -1.2 |

## Hour-by-hour (Mayhem, net after 5,110-lamport tries): positive hours / hours

| rule | 25 ms | 50 ms | 90 ms |
|---|---|---|---|
| frozen th30 | 26/26 | 26/26 | 23/26 |
| th20 | 26/26 | 26/26 | 21/26 |
| th10 | 26/26 | 26/26 | 23/26 |
| th0 | 26/26 | 26/26 | 19/26 |
| th40 | 26/26 | 26/26 | 18/26 |
| always (top holder >= 3% + dump <= 20 slots, no model) | 26/26 | 23/26 | 9/26 |
| no model: top holder >= 12% | 26/26 | 25/26 | 15/26 |
| no model: dump <= 5 slots ago | 26/26 | 26/26 | 16/26 |
| no model: holder >= 12% and dump <= 5 slots | 26/26 | 26/26 | 18/26 |
| no model: dump <= 2 slots ago | 26/26 | 23/26 | 15/26 |

## Who the crossing sellers are on Mayhem would-fills (frozen th30, 25 ms fills)

- Mayhem th30 windows 8,751 on 1,592 mints; crossed 4,053; would-fills at 25 ms 3,738.
- scored top holder: 453 distinct wallets; median holding 30.2% of 1e15 (p10 18.6, p90 70.1); holders >= 3% per token median 3.
- top holders are spread: the 5 most frequent scored holders are top on 71, 58, 54, 49, 45 mints each; 224 of 453 holders are top on one mint only.
- the crossing seller IS the scored top holder on 9.7% of fills (362/3738).
- distinct crossing sellers 220; sellers that never bought on the curve before the sell (tokens not from a curve buy): 44 fills (1.2%); seller's on-curve balance before the sell: median -4.9% (p10 -47.7, p90 22.9); crossing sell size median 0.04 SOL; single-trade drop median 20.3%.

| crossing seller (top 12 by fills) | fills | mints | net SOL at 25 ms | median sell SOL | share of fills |
|---|---|---|---|---|---|
| BwWK17cb | 2808 | 1130 | +122.15 | 0.04 | 75.1% |
| FMN9nz2f | 133 | 127 | +2.89 | 0.03 | 3.6% |
| ED955oi2 | 55 | 53 | -1.20 | 0.01 | 1.5% |
| 8qtTJ6UP | 45 | 44 | -1.26 | 0.03 | 1.2% |
| FAuZXUTf | 39 | 38 | -0.48 | 0.01 | 1.0% |
| 7b6NTgkZ | 38 | 36 | -0.22 | 0.01 | 1.0% |
| 5vBiZRxL | 22 | 22 | +2.08 | 0.04 | 0.6% |
| B9YciSsE | 22 | 10 | +0.39 | 0.04 | 0.6% |
| GRDBKj4z | 18 | 18 | -0.22 | 0.01 | 0.5% |
| oztoR5Q9 | 18 | 13 | +2.48 | 0.15 | 0.5% |
| Eb1SBvVC | 17 | 17 | +0.39 | 0.01 | 0.5% |
| QEmw91cH | 14 | 14 | -0.19 | 0.01 | 0.4% |

- sellers crossing on >= 20 different Mayhem mints (agent-like, one wallet over many tokens): 7 wallets, 3140 fills (84.0%), net +124.0 SOL of +168.5.
- all other sellers: 213 wallets, 598 fills, net +44.6 SOL.
- later buyers (3 slots after the crossing sell, tape): buy SOL median 0.019, mean 0.04, share with any buy 87%, share >= 0.5 SOL 0%; distinct buyers median 1.
- for comparison, NORMAL th30 fills (1457): later buy SOL median 0.000, mean 1.21; seller is the scored holder 35.5%.
- fills where the seller is any other wallet: 598, mSOL/fill +74.5, win 66%, later buy SOL median 0.025.
- fills where the seller is agent-like (>= 20 mints): 3140, mSOL/fill +39.5, win 59%, later buy SOL median 0.018.
