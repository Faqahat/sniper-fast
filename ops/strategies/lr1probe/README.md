# dip72 LR1 landing probe on the strategy's (LWR3's) triggers: ops files

- `send_profiles_recipes.json`: the probe recipes ra / rs / rq / rsol / rn / ras (merge into /root/dip/send_profiles.json after the run started)
- `send_profiles_r129_plus_recipes.json`: r129's profile file + the recipes (the dip72 test parses it on the AMS lanes)
- `check_live_lanes.py`: the owner's lane rules (no route names solami / bolt / bolt-ps; solami only in probe_only profiles)
- `lw/`: the offline pieces (copies; the working folder is ~/sniper-studies/sniper-dip72-probe/lw, data ~/sniper-data/dip72-probe):
  `lr1_mid_wallets.py` (OFFLINE A, the daily wallet table), `probe_report.py` + `ext.py` (OFFLINE B, the probe report with the frozen LWR3
  score and the token-tx measure), `build_new.py` / `lwx.py` / `lw_kern.py` (the study's pipeline on new tapes; lw_kern.py = the study's,
  sha256 c6f04688...), `keymap.py` + `xa_keys.cpp` (the study's decoder + the full key table), `a2`..`a5` (the table rule's measurement),
  `validate_vs_study.py` (the rebuilt 12-08 equals the study's: every input / record / score identical)
