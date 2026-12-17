#!/bin/bash
# ===== KESTREL-Lite WARM START (tape host, NOT FRA): the probe's launch history up to the newest closed tape chunk =====
# The FRA probe has no tape archive: this replays /data/tapes/collect through the probe's own feature code (the study's
# data path: base group + every run) and writes ONE state file the probe loads at start (--kestrel-state) and continues live.
#   bash kestrel_build_state.sh OUT.kst [UNTIL_RUN]
# Steps: (1) row extraction (kestrel_ex.py = the study's ex.py, unchanged logic) of every run newer than run_20261215_0430
# into $KESTREL_EX (only chunks not yet extracted; the live run's newest chunk is skipped); runs up to run_20261215_0430
# and the base runs are read from the study's own extraction (symlinks, read-only); (2) apex_probe --kestrel-build-state.
# Cost (18 Dec): replay ~8 min, peak RSS ~5.4 GB (8 GB cap), state ~230-240 MB; extraction ~1 min per new day (3 workers).
# Ship: scp OUT.kst FRA:/root/apex/kestrel/kestrel_state.kst (the probe prints the state's age at start).
set -eu
OUT=${1:?usage: kestrel_build_state.sh OUT.kst [UNTIL_RUN]}
UNTIL=${2:-}
BIN=${KESTREL_BIN:-/home/it/sniper-handoff/kestrel/apex_probe_ng_kestrel}
D=${KESTREL_DATA:-/home/it/sniper-data/kestrel-1218}
export KESTREL_TAPES=${KESTREL_TAPES:-/data/tapes/collect}
export KESTREL_EX=${KESTREL_EX:-$D/ex}
MW=/home/it/sniper-data/launchbest-1217/mw/cache/ex          # the study's extraction (read-only)
FROZEN_LAST=run_20261215_0430                                   # runs up to here: the study's complete extraction
PY=${KESTREL_PY:-python3}
HERE=$(cd "$(dirname "$0")" && pwd)
RUN="systemd-run --user --scope -q -p MemoryMax=8G -p MemorySwapMax=0 nice -n 10"
[ -x "$BIN" ] || { echo "missing $BIN" >&2; exit 1; }
[ -s "$D/bfb_base_ts.txt" ] || cp /home/it/sniper-data/launchbest-1217/mw/cache/bfb_base_ts.txt "$D/bfb_base_ts.txt"
mkdir -p "$KESTREL_EX"
t0=$(date +%s)
new=()
for r in backfill_20261109 backfill_20261109b $(cd "$KESTREL_TAPES" && ls -d run_2026* | sort); do
  [ -d "$KESTREL_TAPES/$r" ] || continue
  if [[ "$r" < "$FROZEN_LAST" || "$r" == "$FROZEN_LAST" || "$r" == backfill_* ]]; then
    [ -d "$MW/$r" ] && [ ! -e "$KESTREL_EX/$r" ] && ln -s "$MW/$r" "$KESTREL_EX/$r"
  else
    [ -L "$KESTREL_EX/$r" ] && rm "$KESTREL_EX/$r"
    new+=("$r")
  fi
done
echo "$(date -u +%T) extract: ${new[*]}"
[ ${#new[@]} -eq 0 ] || NW=3 $RUN $PY "$HERE/kestrel_ex.py" "${new[@]}"
t1=$(date +%s)
ARGS=(--kestrel-build-state "$OUT" --kestrel-ex "$KESTREL_EX" --kestrel-tapes "$KESTREL_TAPES" --kestrel-bfb "$D/bfb_base_ts.txt")
[ -n "$UNTIL" ] && ARGS+=(--kestrel-until-run "$UNTIL")
echo "$(date -u +%T) replay -> $OUT"
$RUN "$BIN" "${ARGS[@]}" > "$OUT.build.json"
t2=$(date +%s)
python3 - "$OUT.build.json" <<'PY'
import json, sys
d = json.load(open(sys.argv[1])); m = d["meta"]
print(f"state {d['out']}: {d['bytes']/1e6:.0f} MB, replay {d['secs']} s; last launch slot {m['last_launch_slot']} bt {m['last_launch_bt']}; launches {m['replay']['launches_scored']}")
PY
echo "extract $((t1 - t0)) s, replay $((t2 - t1)) s; sha256 $(sha256sum "$OUT" | cut -c1-16)"
