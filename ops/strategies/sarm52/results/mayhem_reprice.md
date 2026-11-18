# Mayhem price-model check (tape slots 470684744..471108067, 5,022,692 trade rows; PAPER on the MEASURED tape)

## A. Does the standard curve hold?  (vsol x vtok / K, per trade row)

| tokens | rows | mints | rows with vsol = 0 | rows on the standard K (+-0.5%) | K ratio p10 / p50 / p90 | vsol SOL p10 / p50 / p90 |
|---|---|---|---|---|---|---|
| Mayhem | 1,317,656 | 7,303 | 1.3% | 1.0% | 0.0055 / 0.1092 / 1.0424 | 0.22 / 3.75 / 33.45 |
| normal | 2,781,439 | 12,526 | 52.1% | 47.9% | 0.0000 / 0.0000 / 1.0000 | 0.00 / 0.00 / 71.28 |
| unflagged | 923,597 | 30,111 | 7.7% | 21.7% | 0.0787 / 1.0000 / 2.4612 | 2.44 / 30.00 / 79.46 |

- Mayhem rows by the most active wallet BwWK17cb: 63.5% of Mayhem trade rows, on 7,291 of 7,303 Mayhem mints (the agent).
- Mayhem sells by agent: 419,878; SOL received median 0.030; price drop on the token reserves alone (the shadow's) median 1.65%; REAL price drop (vsol / vtok) median 18.66%; reserve SOL change beyond the trade's own SOL: median -0.712 SOL.
- Mayhem sells by other wallets: 204,272; SOL received median 0.016; price drop on the token reserves alone (the shadow's) median 2.48%; REAL price drop (vsol / vtok) median 2.48%; reserve SOL change beyond the trade's own SOL: median +0.000 SOL.
- the shadow's ">= 3% dumps" on Mayhem (244,296 sells): real price drop median 17.5% (p10 5.1%, p90 37.6%); agent share 61%.
- Mayhem buys by the agent (404,167): REAL price rise median 18.6%; by others (265,105): 1.85%.
- a buy's SOL vs the constant-product cost on the PREVIOUS row's reported reserves: median ratio 1.0000 (1.0 = the reported reserves are the ones trades are priced on).

## B. The frozen th30 Mayhem windows re-priced (8,751 windows, 25.3 h)

- curve at the arm: vsol x vtok / K median 0.0081 (p10 0.0018, p90 0.0439); REAL reserve SOL median 0.36 (p10 0.10, p90 2.01) - the shadow assumed 29..117 SOL. Windows armed on a standard-K curve (+-0.5%): 0.0%.
- check of this script: the shadow's crossing found again on 4,053 of 4,053 crossed windows; T-only net at 25 ms recomputed +168.5 SOL on 3,738 fills vs the shadow's +168.5 on 3,738; per-fill |difference| median 0.000 mSOL.

| what | landing | fills | spend | net SOL | mSOL/fill | median mSOL | win % | net w/o top 5 | net w/o top 1% | real price move landing->exit, median |
|---|---|---|---|---|---|---|---|---|---|---|
| shadow model (token reserves only, standard K), cap +300 | 25 ms | 3,738 | 0.8 | +168.5 | +45.1 | +31.8 | 60 | +167.0 | +157.4 |  |
| shadow model (token reserves only, standard K), cap +300 | 50 ms | 3,354 | 0.8 | +90.9 | +27.1 | +8.2 | 52 | +89.4 | +81.0 |  |
| shadow model (token reserves only, standard K), cap +300 | 90 ms | 3,064 | 0.8 | +30.7 | +10.0 | -21.8 | 46 | +29.2 | +21.7 |  |
| B1 same would-fills, REAL reserves | 25 ms | 3,730 | 0.8 | +929.2 | +249.1 | +32.7 | 53 | +866.1 | +646.4 | +6.6% |
| B1 same would-fills, REAL reserves | 25 ms | 3,730 | 0.2 | +142.0 | +38.1 | +10.4 | 58 | +128.0 | +97.1 | +6.6% |
| B1 same would-fills, REAL reserves | 25 ms | 3,730 | 0.05 | +11.3 | +3.0 | +0.3 | 51 | +8.8 | +6.7 | +6.6% |
| B1 same would-fills, REAL reserves | 50 ms | 3,347 | 0.8 | +677.9 | +202.5 | -21.8 | 47 | +631.1 | +453.4 | +3.1% |
| B1 same would-fills, REAL reserves | 50 ms | 3,347 | 0.2 | +93.7 | +28.0 | +0.8 | 51 | +80.2 | +59.6 | +3.1% |
| B1 same would-fills, REAL reserves | 50 ms | 3,347 | 0.05 | +5.4 | +1.6 | -1.5 | 45 | +2.9 | +1.2 | +3.1% |
| B1 same would-fills, REAL reserves | 90 ms | 3,057 | 0.8 | +422.9 | +138.3 | -21.8 | 41 | +377.0 | +233.9 | +0.0% |
| B1 same would-fills, REAL reserves | 90 ms | 3,057 | 0.2 | +73.6 | +24.1 | -7.0 | 45 | +53.0 | +33.5 | +0.0% |
| B1 same would-fills, REAL reserves | 90 ms | 3,057 | 0.05 | +0.9 | +0.3 | -3.3 | 40 | -1.5 | -2.9 | +0.0% |
| B2 crossing + fill on the REAL price | 25 ms | 4,276 | 0.8 | +845.3 | +197.7 | +0.4 | 50 | +786.4 | +550.6 | +4.6% |
| B2 crossing + fill on the REAL price | 25 ms | 4,276 | 0.2 | +137.9 | +32.3 | +4.6 | 54 | +124.0 | +89.8 | +4.6% |
| B2 crossing + fill on the REAL price | 25 ms | 4,276 | 0.05 | +9.0 | +2.1 | -0.8 | 47 | +6.5 | +4.3 | +4.6% |
| B2 crossing + fill on the REAL price | 50 ms | 4,108 | 0.8 | +694.5 | +169.1 | -21.8 | 43 | +632.7 | +411.2 | +0.0% |
| B2 crossing + fill on the REAL price | 50 ms | 4,108 | 0.2 | +91.5 | +22.3 | -6.8 | 46 | +78.1 | +53.3 | +0.0% |
| B2 crossing + fill on the REAL price | 50 ms | 4,108 | 0.05 | +3.0 | +0.7 | -3.2 | 41 | +0.5 | -1.4 | +0.0% |
| B2 crossing + fill on the REAL price | 90 ms | 3,955 | 0.8 | +435.5 | +110.1 | -21.8 | 40 | +385.4 | +198.6 | +0.0% |
| B2 crossing + fill on the REAL price | 90 ms | 3,955 | 0.2 | +75.0 | +19.0 | -7.0 | 43 | +54.4 | +29.6 | +0.0% |
| B2 crossing + fill on the REAL price | 90 ms | 3,955 | 0.05 | -1.2 | -0.3 | -3.3 | 39 | -3.6 | -5.4 | +0.0% |

- B2: windows with a real-price crossing 4,393 of 8,751; the crossing trade is a sell on 100%, by the agent on 83%.

## C. Arm rules on Mayhem, re-priced on the REAL reserves (B2: crossing and fill on the real price; 5 tries per armed slot)

| rule | landing | spend | windows | armed slots | fills | net SOL | mSOL/fill | median | win % | net w/o top 1% | tries/fill | net after 5,110 | net after 10,500 | w/o top 1% after 5,110 |
|---|---|---|---|---|---|---|---|---|---|---|---|---|---|---|
| frozen th30 | 25 ms | 0.05 | 8,751 | 59,158 | 4,276 | +9.0 | +2.1 | -0.8 | 47 | +4.3 | 69 | +7.5 | +5.9 | +2.8 |
| frozen th30 | 25 ms | 0.2 | 8,751 | 59,158 | 4,276 | +137.9 | +32.3 | +4.6 | 54 | +89.8 | 69 | +136.4 | +134.8 | +88.3 |
| frozen th30 | 50 ms | 0.05 | 8,751 | 59,158 | 4,108 | +3.0 | +0.7 | -3.2 | 41 | -1.4 | 72 | +1.5 | -0.1 | -2.9 |
| frozen th30 | 50 ms | 0.2 | 8,751 | 59,158 | 4,108 | +91.5 | +22.3 | -6.8 | 46 | +53.3 | 72 | +90.0 | +88.4 | +51.8 |
| frozen th30 | 90 ms | 0.05 | 8,751 | 59,158 | 3,955 | -1.2 | -0.3 | -3.3 | 39 | -5.4 | 75 | -2.7 | -4.3 | -6.9 |
| frozen th30 | 90 ms | 0.2 | 8,751 | 59,158 | 3,955 | +75.0 | +19.0 | -7.0 | 43 | +29.6 | 75 | +73.5 | +71.9 | +28.1 |
| th20 | 25 ms | 0.05 | 10,456 | 80,573 | 5,213 | +11.1 | +2.1 | -1.1 | 46 | +3.9 | 77 | +9.0 | +6.9 | +1.9 |
| th20 | 25 ms | 0.2 | 10,456 | 80,573 | 5,213 | +159.1 | +30.5 | +3.0 | 52 | +99.8 | 77 | +157.0 | +154.9 | +97.8 |
| th20 | 50 ms | 0.05 | 10,456 | 80,573 | 4,990 | +3.2 | +0.6 | -3.3 | 41 | -2.3 | 81 | +1.2 | -1.0 | -4.4 |
| th20 | 50 ms | 0.2 | 10,456 | 80,573 | 4,990 | +107.7 | +21.6 | -7.0 | 46 | +62.2 | 81 | +105.6 | +103.5 | +60.2 |
| th20 | 90 ms | 0.05 | 10,456 | 80,573 | 4,797 | -3.2 | -0.7 | -3.3 | 38 | -7.8 | 84 | -5.3 | -7.4 | -9.8 |
| th20 | 90 ms | 0.2 | 10,456 | 80,573 | 4,797 | +75.9 | +15.8 | -7.0 | 43 | +28.9 | 84 | +73.8 | +71.6 | +26.9 |
| th0 | 25 ms | 0.05 | 18,716 | 154,881 | 8,477 | +13.0 | +1.5 | -1.9 | 43 | +3.2 | 91 | +9.0 | +4.9 | -0.8 |
| th0 | 25 ms | 0.2 | 18,716 | 154,881 | 8,477 | +222.8 | +26.3 | -1.3 | 49 | +126.6 | 91 | +218.9 | +214.7 | +122.7 |
| th0 | 50 ms | 0.05 | 18,716 | 154,881 | 8,181 | +2.3 | +0.3 | -3.3 | 38 | -5.3 | 95 | -1.6 | -5.8 | -9.2 |
| th0 | 50 ms | 0.2 | 18,716 | 154,881 | 8,181 | +168.8 | +20.6 | -7.0 | 43 | +75.7 | 95 | +164.8 | +160.6 | +71.8 |
| th0 | 90 ms | 0.05 | 18,716 | 154,881 | 7,904 | -7.8 | -1.0 | -3.3 | 36 | -13.5 | 98 | -11.8 | -16.0 | -17.5 |
| th0 | 90 ms | 0.2 | 18,716 | 154,881 | 7,904 | +102.6 | +13.0 | -7.0 | 40 | +30.9 | 98 | +98.6 | +94.4 | +26.9 |
| always (no model) | 25 ms | 0.05 | 34,564 | 740,083 | 19,946 | -13.3 | -0.7 | -3.3 | 32 | -28.0 | 186 | -32.2 | -52.1 | -47.0 |
| always (no model) | 25 ms | 0.2 | 34,564 | 740,083 | 19,946 | +195.4 | +9.8 | -7.0 | 37 | +52.3 | 186 | +176.5 | +156.6 | +33.4 |
| always (no model) | 50 ms | 0.05 | 34,564 | 740,083 | 19,552 | -28.5 | -1.5 | -3.3 | 30 | -40.3 | 189 | -47.5 | -67.4 | -59.2 |
| always (no model) | 50 ms | 0.2 | 34,564 | 740,083 | 19,552 | +107.7 | +5.5 | -7.0 | 34 | -13.0 | 189 | +88.8 | +68.9 | -31.9 |
| always (no model) | 90 ms | 0.05 | 34,564 | 740,083 | 19,204 | -39.7 | -2.1 | -3.3 | 30 | -49.7 | 193 | -58.6 | -78.6 | -68.6 |
| always (no model) | 90 ms | 0.2 | 34,564 | 740,083 | 19,204 | +46.2 | +2.4 | -7.0 | 33 | -64.0 | 193 | +27.3 | +7.4 | -82.9 |
| no model: holder >= 12%, dump <= 5 slots | 25 ms | 0.05 | 28,634 | 172,706 | 12,632 | +11.3 | +0.9 | -2.8 | 40 | -3.2 | 68 | +6.9 | +2.2 | -7.6 |
| no model: holder >= 12%, dump <= 5 slots | 25 ms | 0.2 | 28,634 | 172,706 | 12,632 | +252.7 | +20.0 | -5.7 | 46 | +132.4 | 68 | +248.3 | +243.6 | +128.0 |
| no model: holder >= 12%, dump <= 5 slots | 50 ms | 0.05 | 28,634 | 172,706 | 12,308 | -2.7 | -0.2 | -3.3 | 36 | -15.8 | 70 | -7.1 | -11.7 | -20.2 |
| no model: holder >= 12%, dump <= 5 slots | 50 ms | 0.2 | 28,634 | 172,706 | 12,308 | +163.7 | +13.3 | -7.0 | 40 | +59.4 | 70 | +159.3 | +154.7 | +55.0 |
| no model: holder >= 12%, dump <= 5 slots | 90 ms | 0.05 | 28,634 | 172,706 | 12,007 | -14.1 | -1.2 | -3.3 | 35 | -25.5 | 72 | -18.5 | -23.2 | -29.9 |
| no model: holder >= 12%, dump <= 5 slots | 90 ms | 0.2 | 28,634 | 172,706 | 12,007 | +84.1 | +7.0 | -7.0 | 38 | +3.6 | 72 | +79.7 | +75.0 | -0.8 |
| no model: dump <= 5 slots | 25 ms | 0.05 | 60,244 | 386,017 | 25,371 | -12.6 | -0.5 | -3.3 | 35 | -32.6 | 76 | -22.4 | -32.8 | -42.5 |
| no model: dump <= 5 slots | 25 ms | 0.2 | 60,244 | 386,017 | 25,371 | +267.8 | +10.6 | -7.0 | 41 | +88.5 | 76 | +258.0 | +247.6 | +78.6 |
| no model: dump <= 5 slots | 50 ms | 0.05 | 60,244 | 386,017 | 24,918 | -32.0 | -1.3 | -3.3 | 33 | -50.3 | 77 | -41.9 | -52.3 | -60.1 |
| no model: dump <= 5 slots | 50 ms | 0.2 | 60,244 | 386,017 | 24,918 | +146.6 | +5.9 | -7.0 | 38 | -8.2 | 77 | +136.8 | +126.4 | -18.0 |
| no model: dump <= 5 slots | 90 ms | 0.05 | 60,244 | 386,017 | 24,493 | -48.3 | -2.0 | -3.3 | 33 | -64.0 | 79 | -58.1 | -68.5 | -73.8 |
| no model: dump <= 5 slots | 90 ms | 0.2 | 60,244 | 386,017 | 24,493 | +32.7 | +1.3 | -7.0 | 37 | -82.1 | 79 | +22.8 | +12.4 | -91.9 |
