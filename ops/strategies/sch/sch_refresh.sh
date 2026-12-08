#!/bin/bash
# SCH ledger (dip69, the SCHEDULED-DUMPER arm): rebuild the ledger from the local collector recordings once a recorder run is closed.
#   sch_refresh.sh once     one pass
#   sch_refresh.sh loop     every 30 minutes (start: setsid nohup bash sch_refresh.sh loop >/dev/null 2>&1 &)
# File:  $CACHE/sch_ledger.json   {wallet: [n, q25, q50, q75, never], "_meta": {...}} (sch_ledger.py; the frozen rule n >= 2, q50 >= 2,
#        iqr <= 20, never < 0.3 over EVERY cached day since 14 Nov). A closed run = status.json has an end_slot and its newest txs chunk
#        and launches.jsonl are >= 15 min old. A pass with nothing new rebuilds the file from the cache in ~1 min (one thread); a new run
#        adds ~2.5 min (extract2 + prep + crossings). sch_ledger.py writes the file atomically (.new + rename) and only after its own
#        acceptance check ("SCH LEDGER OK: ..."; >= 1000 wallets, every row passes the rule, not < 50% of the previous file's wallets);
#        a failed pass leaves the old file untouched ("SCH LEDGER FAILED: ...").
# The engine (snipe_engine_dip69, hot key "sch_ledger", default /root/dip/sch_ledger.json) re-reads the file when its mtime changes (a
# stat every 60 s); a file that does not load keeps the old one in the engine.
# Options through the environment: CACHE (the output folder), WORK (the per-day crossings cache), COLLECT (/data/tapes/collect),
# PUSH=1 (copy a CHANGED file to the server; OFF by default: the lead installs).
set -u
D=$(cd "$(dirname "$0")" && pwd)
C=${CACHE:-$D/cache}; LOG=$D/sch_refresh.log
OUT=$C/sch_ledger.json
WORK=${WORK:-/home/it/sniper-studies/sniper-dip69-build/data/ledger_work}; COLLECT=${COLLECT:-/data/tapes/collect}
RUN="systemd-run --user --scope -q -p MemoryMax=4G -p MemorySwapMax=0 -p CPUQuota=100% nice -n 15 env OPENBLAS_NUM_THREADS=1 NUMBA_NUM_THREADS=1 OMP_NUM_THREADS=1 python3"
mkdir -p "$C"
exec 9>"$C/sch_refresh.lock"; flock -n 9 || { echo "another sch_refresh.sh is running"; exit 3; }

one() {
  local t0=$(date +%s) rc=0 line before after
  before=$(sha256sum "$OUT" 2>/dev/null | awk '{print $1}')
  line=$($RUN "$D/sch_ledger.py" auto --work "$WORK" --collect "$COLLECT" --out "$OUT" 2>>"$LOG" | tail -1)
  case "$line" in
    "SCH LEDGER OK:"*) echo "$(date -u +%FT%TZ) $line" | tee -a "$LOG";;
    *) echo "$(date -u +%FT%TZ) ${line:-SCH LEDGER FAILED: no acceptance line} (old file stays)" | tee -a "$LOG"; rc=1;;
  esac
  after=$(sha256sum "$OUT" 2>/dev/null | awk '{print $1}')

  # ======================= COPY TO SERVER: OFF unless PUSH=1 (dip69). The lead / owner enables it. =======================
  # Same pattern as hm1_refresh.sh (stage in the home dir, install as root, atomic rename there). Before enabling check the target path
  # (the run's control file "sch_ledger", default /root/dip/sch_ledger.json). A failed copy leaves the old file on the server.
  if [ "${PUSH:-0}" = 1 ] && [ $rc -eq 0 ] && [ "$before" != "$after" ]; then
    scp -q -o ConnectTimeout=15 -P 1996 "$OUT" it@cyberams:stage_sch_ledger.json \
      && ssh -o ConnectTimeout=15 -p 1996 it@cyberams 'sudo install -o root -g root -m 644 ~/stage_sch_ledger.json /root/dip/sch_ledger.json.new && sudo mv -f /root/dip/sch_ledger.json.new /root/dip/sch_ledger.json && rm -f ~/stage_sch_ledger.json' \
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
