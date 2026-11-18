fixture: 120 mints (60 Mayhem), 63454 tape rows, 29189 queries; largest 100-slot ring 704 rows, most wallets on a token 1018
candidate: not a candidate in Rust 0 | top holder differs 0 | balance differs 0 | holders >= 3% count differs 0
tape features (31), max |Rust - Python| (float64) and NaN mismatches:
  V_pre                   0.000e0   nan-mismatch 0
  bal_pct_s               0.000e0   nan-mismatch 0
  sfirst_age_s            0.000e0   nan-mismatch 0
  shold_s                 0.000e0   nan-mismatch 0
  sn_buys_s               0.000e0   nan-mismatch 0
  sbuysol_s               0.000e0   nan-mismatch 0
  n20_s                   0.000e0   nan-mismatch 0
  sells20_s               0.000e0   nan-mismatch 0
  buysol20_s              0.000e0   nan-mismatch 0
  sellsol20_s             0.000e0   nan-mismatch 0
  n100_s                  0.000e0   nan-mismatch 0
  sells100_s              0.000e0   nan-mismatch 0
  buyers100_s             0.000e0   nan-mismatch 0
  bots100_s               0.000e0   nan-mismatch 0
  fleet100_s              0.000e0   nan-mismatch 0
  ndump_prior_s           0.000e0   nan-mismatch 0
  lastgap_s               0.000e0   nan-mismatch 0
  ppre_vs_hi_s            0.000e0   nan-mismatch 0
  n5_s                    0.000e0   nan-mismatch 0
  buysol5_s               0.000e0   nan-mismatch 0
  fl_buy2_s               0.000e0   nan-mismatch 0
  nonbot_b20_s            0.000e0   nan-mismatch 0
  nd12_s                  0.000e0   nan-mismatch 0
  fol3_prior              0.000e0   nan-mismatch 0
  dump_gap_s              0.000e0   nan-mismatch 0
  fol3_ratio_prior        0.000e0   nan-mismatch 0
  dsell20_s               0.000e0   nan-mismatch 0
  fl_fail2                0.000e0   nan-mismatch 0
  fl_fail8                0.000e0   nan-mismatch 0
  age                     0.000e0   nan-mismatch 0
  is_creator              0.000e0   nan-mismatch 0
model inputs (40, float32), max |Rust - Python|, rows not bit-equal, NaN mismatches:
  V_pre                   0.000e0   neq      0   nan-mismatch 0
  age                     0.000e0   neq      0   nan-mismatch 0
  bal_pct_s               0.000e0   neq      0   nan-mismatch 0
  sfirst_age_s            0.000e0   neq      0   nan-mismatch 0
  shold_s                 0.000e0   neq      0   nan-mismatch 0
  is_creator              0.000e0   neq      0   nan-mismatch 0
  sn_buys_s               0.000e0   neq      0   nan-mismatch 0
  n20_s                   0.000e0   neq      0   nan-mismatch 0
  sells20_s               0.000e0   neq      0   nan-mismatch 0
  n100_s                  0.000e0   neq      0   nan-mismatch 0
  sells100_s              0.000e0   neq      0   nan-mismatch 0
  buyers100_s             0.000e0   neq      0   nan-mismatch 0
  bots100_s               0.000e0   neq      0   nan-mismatch 0
  fleet100_s              0.000e0   neq      0   nan-mismatch 0
  ndump_prior_s           0.000e0   neq      0   nan-mismatch 0
  lastgap_s               0.000e0   neq      0   nan-mismatch 0
  ppre_vs_hi_s            0.000e0   neq      0   nan-mismatch 0
  dsell20_s               0.000e0   neq      0   nan-mismatch 0
  hour                    0.000e0   neq      0   nan-mismatch 0
  sel_ev                  0.000e0   neq      0   nan-mismatch 0
  sel_n                   0.000e0   neq      0   nan-mismatch 0
  tok_ev                  0.000e0   neq      0   nan-mismatch 0
  tok_n                   0.000e0   neq      0   nan-mismatch 0
  fl_fail2                0.000e0   neq      0   nan-mismatch 0
  fl_fail8                0.000e0   neq      0   nan-mismatch 0
  fl_buy2_s               0.000e0   neq      0   nan-mismatch 0
  n5_s                    0.000e0   neq      0   nan-mismatch 0
  buysol5_s               0.000e0   neq      0   nan-mismatch 0
  buysol20_s              0.000e0   neq      0   nan-mismatch 0
  sellsol20_s             0.000e0   neq      0   nan-mismatch 0
  nonbot_b20_s            0.000e0   neq      0   nan-mismatch 0
  nd12_s                  0.000e0   neq      0   nan-mismatch 0
  fol3_prior              0.000e0   neq      0   nan-mismatch 0
  dump_gap_s              0.000e0   neq      0   nan-mismatch 0
  fol3_ratio_prior        0.000e0   neq      0   nan-mismatch 0
  sbuysol_s               0.000e0   neq      0   nan-mismatch 0
  cre_ev                  0.000e0   neq      0   nan-mismatch 0
  cre_n                   0.000e0   neq      0   nan-mismatch 0
  selfol_ev               0.000e0   neq      0   nan-mismatch 0
  crefol_ev             4.657e-10   neq      1   nan-mismatch 0
score: max |Rust - sklearn| 0.000e0 mSOL; gate differs 0; th30 decision agrees 29189/29189 (100.0000%); armed Python 5777 Rust 5777
ledger events (new rows): 8277 checked, 0 not produced, max |y diff| 0.000e0 mSOL, max |follow-up diff| 0.000e0 SOL
time: 4666 ns per decide() (candidate + features + priors + score)
