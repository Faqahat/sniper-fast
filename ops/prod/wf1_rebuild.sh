#!/bin/bash
# wf1_rebuild.sh: the DAILY WF1 list rebuild for a run that is going (dip62: the engine re-reads its WF1 preload file when it
# changes on disk, accepts it only when it passes the acceptance line and is newer, and keeps the old list otherwise).
# NOT INSTALLED anywhere. Runs on the build host (rewind), where the collector tapes are; it never touches the engine.
#
#   bash wf1_rebuild.sh RUN [--n 120] [--dry-run]
#     RUN        the run number: the list is installed over /root/dip/wf1_preload_rRUN.json on AMS (the path the run was started with)
#     --n N      list size (default 120; the engine takes up to 240; the engine's -k must carry it: k x 40 >= N)
#     --dry-run  build + check only: NOTHING is copied to AMS, the seed history is not touched; prints what the install would do
#
# What it does (the same build as the run's build script, build_rNNN.sh): the builder under the 5 GB memory cap, from the last two
# collector runs + the seed history (/home/it/sniper-data/wf1_seed/wf1_seed_latest.json = the previous build's "hist" block); the
# output goes to a temp name; the acceptance line and the file are checked (>= 60 wallets, >= 120 h of history, last slot <= 30
# min old, newer than the seed); then scp to a staging name and `sudo install` + an atomic rename on AMS; then the new file becomes
# the seed of the next build. Any failed check: nothing is installed, the run keeps its list (exit 1).
#
# SUGGESTED SCHEDULE (the 11-24 size study: a 24 h rebuild costs about 0.16 SOL/day at 0.35 SOL against an hourly one; the cost is
# flat between 6 h and 24 h). The owner installs it, e.g.:
#   cron (build host, user it), 9:30 AM PKT every day:
#     30 4 * * *  /bin/bash /home/it/sniper-dip62/ops/prod/wf1_rebuild.sh 108 >> /home/it/sniper-handoff/wf1_rebuild/rebuild.log 2>&1
#   or a systemd user timer:  systemd-run --user --unit wf1-rebuild --on-calendar '*-*-* 04:30:00 UTC' /bin/bash /home/it/sniper-dip62/ops/prod/wf1_rebuild.sh 108
# The engine stops LIVE WF1 arming on a list older than 30 h: with a daily rebuild one missed build is survived, two are not.
set -eu
die() { echo "WF1 REBUILD REFUSED: $*" >&2; exit 1; }
R=""; N=120; DRY=0
while [ $# -gt 0 ]; do case "$1" in
  --n) [ $# -ge 2 ] || die "--n needs a value"; N=$2; shift 2;;
  --dry-run) DRY=1; shift;;
  -*) die "unknown option $1";;
  *) [ -z "$R" ] || die "one run number"; R=$1; shift;;
esac; done
[[ "$R" =~ ^[0-9]{2,4}$ ]] || die "usage: wf1_rebuild.sh RUN [--n 120] [--dry-run]"
[[ "$N" =~ ^[0-9]+$ ]] && [ "$N" -ge 60 ] && [ "$N" -le 240 ] || die "--n must be 60..240"
HERE="$(cd "$(dirname "$0")" && pwd)"
B="${WF1_BUILDER:-$HERE/../strategies/wf1}"                 # wf1_preload.py + wf1lib.py (the copy for run folders: /home/it/sniper-handoff/wf1_builder_dip62)
C="${WF1_TAPES:-/data/tapes/collect}"
SEED="${WF1_SEED:-/home/it/sniper-data/wf1_seed/wf1_seed_latest.json}"
WORK="${WF1_WORK:-/home/it/sniper-handoff/wf1_rebuild}"
AMS="${WF1_AMS:-it@cyberams}"; PORT="${WF1_AMS_PORT:-1996}"
DEST=/root/dip/wf1_preload_r$R.json
[ -f "$B/wf1_preload.py" ] && [ -f "$B/wf1lib.py" ] || die "no builder in $B"
[ -s "$SEED" ] || die "no seed history $SEED"
mkdir -p "$WORK"
exec 9>"$WORK/.lock"; flock -n 9 || die "another rebuild is running"
now() { TZ=Asia/Karachi date '+%m-%d %I:%M:%S %p PKT'; }
W() { systemd-run --user --scope -q -p MemoryMax=5G -p MemorySwapMax=0 bash -c 'ulimit -v 3600000; export OPENBLAS_NUM_THREADS=1 OMP_NUM_THREADS=1 MKL_NUM_THREADS=1 NUMBA_NUM_THREADS=1 MALLOC_ARENA_MAX=2; exec nice -n 15 python3 "$@"' run "$@"; }
RUNS2=$(ls -d "$C"/run_2026*/ 2>/dev/null | sed 's#/$##' | tail -2 | tr '\n' ' ')
[ -n "$RUNS2" ] || die "no collector runs under $C"
TMP="$WORK/wf1_preload_r$R.json.new.$$"; LOG="$WORK/build_r$R.last.log"
trap 'rm -f "$TMP" "$TMP.tmp"' EXIT
echo "== $(now) WF1 rebuild for r$R: $N wallets | runs: $RUNS2| seed $(basename "$SEED") | $([ $DRY = 1 ] && echo DRY RUN || echo INSTALL on $AMS:$DEST)"
# shellcheck disable=SC2086
( cd "$B" && W "$B/wf1_preload.py" --out "$TMP" --runs $RUNS2 --seed "$SEED" --n "$N" ) > "$LOG" 2>&1 || { tail -5 "$LOG"; die "the builder failed (log $LOG)"; }
LINE=$(grep -E "^WF1 PRELOAD OK" "$LOG" | tail -1) || true
[ -n "$LINE" ] || { tail -5 "$LOG"; die "no acceptance line (log $LOG)"; }
echo "   $LINE"
grep -E "WARN" "$LOG" && die "the builder warned"
# THE ACCEPTANCE CHECK on the line and on the file itself (what the engine will check again when it re-reads the file)
python3 - "$TMP" "$SEED" "$N" <<'PY' || die "the new list does not pass the acceptance check: nothing installed, the run keeps its list"
import json, sys, time
f, seed, n = sys.argv[1], sys.argv[2], int(sys.argv[3])
j = json.load(open(f)); s = json.load(open(seed)); now = time.time(); bad = []
on = j.get("on") or []
if j.get("wf1_list") != 1: bad.append("no wf1_list tag")
if len(on) < 60: bad.append("%d wallets on (accept >= 60)" % len(on))
if len(on) > n: bad.append("%d wallets on, more than --n %d" % (len(on), n))
if [x.get("rank") for x in on] != list(range(1, len(on) + 1)): bad.append("ranks out of order")
if len({x["wallet"] for x in on}) != len(on): bad.append("a wallet twice")
if float(j.get("hist_hours") or 0) < 120: bad.append("history %.0f h (accept >= 120)" % float(j.get("hist_hours") or 0))
age = now - float(j.get("slot_unix") or 0)
if age > 30 * 60: bad.append("last slot %.0f min old (accept <= 30): is the collector running?" % (age / 60))
if int(j.get("built_unix") or 0) <= int(s.get("built_unix") or 0): bad.append("not newer than the seed")
prev = {x["wallet"] for x in s.get("on", [])}; cur = {x["wallet"] for x in on}
print("   check: wallets on %d | new %d | dropped %d (against the seed's %d) | history %.0f h | last slot %.0f min old | %s" % (
    len(on), len(cur - prev), len(prev - cur), len(prev), float(j.get("hist_hours") or 0), age / 60, "REFUSED: " + "; ".join(bad) if bad else "ACCEPTED"))
sys.exit(1 if bad else 0)
PY
STAGE="stage_wf1_preload_r$R.json"
INSTALL_CMD="sudo test -f $DEST && sudo install -o root -g root -m 644 ~/$STAGE $DEST.new && sudo mv -f $DEST.new $DEST && rm ~/$STAGE && sudo ls -la --time-style=+%H:%M $DEST"
if [ $DRY = 1 ]; then
  cp "$TMP" "$WORK/wf1_preload_r$R.dryrun.json"
  echo "== $(now) DRY RUN: nothing copied to AMS, the seed is untouched. The list is in $WORK/wf1_preload_r$R.dryrun.json. The install would run:"
  echo "   scp -q -P $PORT $TMP $AMS:$STAGE"
  echo "   ssh -p $PORT $AMS \"$INSTALL_CMD\""
  echo "   cp <new list> $SEED"
  exit 0
fi
# INSTALL: a staging name in the home folder, then root's install to a temp name beside the target and an ATOMIC rename (the engine
# never sees half a file). The target must exist already: this script only replaces a running run's list
scp -q -P "$PORT" "$TMP" "$AMS:$STAGE"
# shellcheck disable=SC2029
ssh -p "$PORT" "$AMS" "$INSTALL_CMD" || die "the install on AMS failed (is r$R the run that is going? the staged copy may still be in ~/$STAGE)"
cp "$TMP" "$WORK/wf1_preload_r$R.json" && cp "$TMP" "$SEED.new" && mv -f "$SEED.new" "$SEED"          # the next build starts from this history
echo "== DONE $(now): the engine re-reads $DEST within ~10 s (its line: WF1 LIST RELOADED | wallets on ... | new ... | dropped ...). A refusal there keeps the old list."
