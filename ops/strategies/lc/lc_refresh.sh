#!/bin/bash
# LEADCOPY tables (dip71, LC1): rebuild the tables from the local collector recordings once a recorder run is closed.
#   lc_refresh.sh once     one pass
#   lc_refresh.sh loop     every 30 minutes (start: setsid nohup bash lc_refresh.sh loop >/dev/null 2>&1 &)
# File:  $CACHE/lc_tables.json  {"leaders": [...], "precursors": {wallet: {n, hits, prec, value}}, "built", "days", "rule", "leaders_evidence", ...}
#        (lc_tables.py: the study's precursor rule over EVERY cached day since 25 Nov 2026; the leaders from lc_leaders.json = the list read
#        on chain from 3qWX's check (the tape has no account lists), checked every day against 3qWX's own outcomes on the tape: the acceptance
#        line says "LEADER CHECK: ..." when a wallet not in the list shows fills right after its buys, or a listed one shows none).
#        A closed run = status.json has an end_slot and its newest txs chunk and launches.jsonl are >= 15 min old. A pass with nothing new
#        rebuilds from the cache in seconds; a new run adds ~5 min (extract2 + the family's tries + the first buys / leader events).
#        lc_tables.py writes the file atomically (.new + rename) and only after its acceptance check ("LC TABLES OK: ..."; 1..8 leaders,
#        >= 20 precursors, every row valid); a failed pass leaves the old file untouched ("LC TABLES FAILED: ...").
# The engine (snipe_engine_dip71, hot key "lc_tables", default /root/dip/lc_tables.json) re-reads the file when its mtime changes (a stat
# every 60 s); a file that does not load keeps the old one in the engine.
# Options through the environment: CACHE (the output folder), WORK (the per-day cache), COLLECT (/data/tapes/collect), LEADERS (the leaders
# file, default lc_leaders.json beside this script), PUSH=1 (copy a CHANGED file to the server; OFF by default: the lead installs).
set -u
D=$(cd "$(dirname "$0")" && pwd)
C=${CACHE:-$D/cache}; LOG=$D/lc_refresh.log
OUT=$C/lc_tables.json
WORK=${WORK:-/home/it/sniper-studies/sniper-dip71-build/data/lc_work}; COLLECT=${COLLECT:-/data/tapes/collect}; LEADERS=${LEADERS:-$D/lc_leaders.json}
RUN="systemd-run --user --scope -q -p MemoryMax=4G -p MemorySwapMax=0 -p CPUQuota=200% nice -n 15 env OPENBLAS_NUM_THREADS=1 OMP_NUM_THREADS=1 python3"
mkdir -p "$C"
exec 9>"$C/lc_refresh.lock"; flock -n 9 || { echo "another lc_refresh.sh is running"; exit 3; }

one() {
  local t0=$(date +%s) rc=0 line before after
  before=$(sha256sum "$OUT" 2>/dev/null | awk '{print $1}')
  line=$($RUN "$D/lc_tables.py" auto --work "$WORK" --collect "$COLLECT" --leaders "$LEADERS" --out "$OUT" 2>>"$LOG" | tail -1)
  case "$line" in
    "LC TABLES OK:"*) echo "$(date -u +%FT%TZ) $line" | tee -a "$LOG";;
    *) echo "$(date -u +%FT%TZ) ${line:-LC TABLES FAILED: no acceptance line} (old file stays)" | tee -a "$LOG"; rc=1;;
  esac
  after=$(sha256sum "$OUT" 2>/dev/null | awk '{print $1}')

  # ======================= COPY TO SERVER: OFF unless PUSH=1 (dip71). The lead / owner enables it. =======================
  # Same pattern as sch_refresh.sh (stage in the home dir, install as root, atomic rename there). Before enabling check the target path
  # (the run's control file "lc_tables", default /root/dip/lc_tables.json). A failed copy leaves the old file on the server.
  if [ "${PUSH:-0}" = 1 ] && [ $rc -eq 0 ] && [ "$before" != "$after" ]; then
    scp -q -o ConnectTimeout=15 -P 1996 "$OUT" it@cyberams:stage_lc_tables.json \
      && ssh -o ConnectTimeout=15 -p 1996 it@cyberams 'sudo install -o root -g root -m 644 ~/stage_lc_tables.json /root/dip/lc_tables.json.new && sudo mv -f /root/dip/lc_tables.json.new /root/dip/lc_tables.json && rm -f ~/stage_lc_tables.json' \
      || { echo "$(date -u +%FT%TZ) COPY FAILED (old file stays on the server)" | tee -a "$LOG"; rc=1; }
  fi
  # ===========================================================================================================================
  echo "$(date -u +%FT%TZ) done rc=$rc ($(( $(date +%s) - t0 )) s) changed=$([ "$before" != "$after" ] && echo yes || echo no) push=${PUSH:-0}" >> "$LOG"
  return $rc
}
case "${1:-once}" in
  once) one;;
  loop) while true; do one; sleep 1800; done;;
  *) echo "usage: $0 once|loop"; exit 2;;
esac
