#!/bin/sh
# dipmon v2 text screenshots (no terminal needed: --screen / --screens render off-screen), into screens/v2:
#   r126/      AMS r126 (the 7 Dec dip67 run): every tab (ARMS with T2, GD-R and MH1 selected; REGULAR when the run has it) + a trade's details + the help, at 200x60 200x50 150x45 120x40 80x30 50x30
#              (.txt plain; 200x60 and 150x45 also .ans with the colors: cat it in a terminal or less -R)
#   r120-log/  the LOG tab on AMS r120 (a local copy WITH its .log; r126's copy has no .log)
#   r48-ra/    ARMS with RA and T2 selected on AMS r48 (a local copy WITH its .obs.jsonl: the re-arm paper; r126's copy has none)
#   list/      the run list (dipview2) over the local AMS copies (RUNS, a directory of the journals) and its --list text
#   sch/       dip69 SCH on the repo's SYNTHETIC fixtures (internal/ui2/testdata/sch_log.jsonl / sch_live.jsonl as runs 127 / 128):
#              ARMS with SCH selected (log, live) at 150x45 120x40 80x30 50x30, NOW at 150x45
#   paper/     dip70's NEW paper on the repo's SYNTHETIC fixtures (internal/ui2/testdata/paper_live.jsonl / paper_log.jsonl as runs 130 / 131;
#              paper_switch.jsonl as run 134: MC1 / PF2 switched from log to live, their paper = the live period):
#              ARMS with T2 (new paper; +old: after p, the old paper), RA, ZZ9 (from the common shape), LR1 (unsupported), MH1 at
#              150x45 120x40 80x30 50x30, NOW at 150x45
# OUT=dir (default screens/v2), CACHE=dir|off (the runs' checkpoints; a list cache there gives NOW its "normal"),
# LISTCACHE=dir (the list's summary cache)
set -e
cd "$(dirname "$0")"
BIN=${DIPMON2_BIN:-/home/it/sniper-studies/sniper-dipmon2-build/dipmon-v2}
SRC=${SRC:-/home/it/sniper-data/runs/ams_r126/dip_ams_r126.jsonl}
R120=${R120:-/home/it/sniper-data/runs/ams_r120/dip_ams_r120.jsonl}
R48=${R48:-/home/it/sniper-data/runs/ams/runs/dip_ams_r48.jsonl}
RUNS=${RUNS:-/home/it/sniper-studies/sniper-dipmon2-build/runsdir}
CACHE=${CACHE:-off}
OUT=${OUT:-screens/v2}
LISTCACHE=${LISTCACHE:-}
rm -rf "$OUT"
mkdir -p "$OUT/r126" "$OUT/r120-log" "$OUT/list"
NOW=$(python3 -c "import json,subprocess; print(json.loads(subprocess.run(['$BIN','--file','$SRC','--snapshot','--json','--usd','59.79','--no-usd','--cache','$CACHE','--load-duty','0'],capture_output=True,text=True).stdout)['now_ns']/1e9)")
"$BIN" --file "$SRC" --usd 59.79 --no-usd --cache "$CACHE" --golden --screens "$OUT/r126" --sizes 200x60,200x50,150x45,120x40,80x30,50x30 > /dev/null
"$BIN" --file "$SRC" --usd 59.79 --no-usd --cache "$CACHE" --golden --screens "$OUT/r126" --sizes 200x60,150x45 --screens-ansi > /dev/null
if [ -f "$R120" ]; then
  for sz in 150x45 50x30; do
    "$BIN" --file "$R120" --usd 59.79 --no-usd --cache "$CACHE" --golden --screen "$sz" --tab 6 > "$OUT/r120-log/${sz}_6-log.txt"
  done
fi
if [ -f "$R48" ] && [ -f "${R48%.jsonl}.obs.jsonl" ]; then
  mkdir -p "$OUT/r48-ra"
  for sz in 150x45 80x30; do
    "$BIN" --file "$R48" --usd 59.79 --no-usd --cache off --golden --screen "$sz" --tab 3 --page arm:rearm > "$OUT/r48-ra/${sz}_3-arms-ra.txt"
    "$BIN" --file "$R48" --usd 59.79 --no-usd --cache off --golden --screen "$sz" --tab 3 --page arm:t2 > "$OUT/r48-ra/${sz}_3-arms-t2.txt"
  done
fi
if [ -d "$RUNS" ]; then
  "$BIN" --view --dir "$RUNS" --cache "$LISTCACHE" --usd 59.79 --no-usd --load-duty 0 --now "$NOW" --screen 160x40 > "$OUT/list/160x40_runs.txt"
  "$BIN" --view --dir "$RUNS" --cache "$LISTCACHE" --usd 59.79 --no-usd --load-duty 0 --now "$NOW" --screen 50x30 > "$OUT/list/50x30_runs.txt"
  "$BIN" --view --dir "$RUNS" --cache "$LISTCACHE" --usd 59.79 --no-usd --load-duty 0 --list > "$OUT/list/runs_list.txt"
fi
mkdir -p "$OUT/sch"
for f in log:127:1796710860 live:128:1796714460; do
  name=${f%%:*}; rest=${f#*:}; run=${rest%%:*}; now=${rest#*:}
  j="$OUT/sch/dip_ams_r$run.jsonl"
  cp "internal/ui2/testdata/sch_$name.jsonl" "$j"
  touch -d "@$((now - 7200))" "$j" # an old copy at its --now (no engine)
  for sz in 150x45 120x40 80x30 50x30; do
    "$BIN" --file "$j" --usd 59.79 --no-usd --cache off --golden --now "$now" --screen "$sz" --tab 3 --page arm:sch > "$OUT/sch/${sz}_sch-${name}_3-arms.txt"
  done
  "$BIN" --file "$j" --usd 59.79 --no-usd --cache off --golden --now "$now" --screen 150x45 --tab 1 > "$OUT/sch/150x45_sch-${name}_1-now.txt"
  rm -f "$j"
done
mkdir -p "$OUT/paper"
for f in live:130:1796727660:t2,t2+old,rearm log:131:1796724060:zz9,lr1,mh1,t2 switch:134:1796726460:mc1,pf2,t2; do
  name=${f%%:*}; rest=${f#*:}; run=${rest%%:*}; rest=${rest#*:}; now=${rest%%:*}; arms=${rest#*:}
  j="$OUT/paper/dip_ams_r$run.jsonl"
  cp "internal/ui2/testdata/paper_$name.jsonl" "$j"
  touch -d "@$((now - 7200))" "$j" # an old copy at its --now (no engine)
  for sz in 150x45 120x40 80x30 50x30; do
    for a in $(echo "$arms" | tr , ' '); do
      "$BIN" --file "$j" --usd 59.79 --no-usd --cache off --golden --now "$now" --screen "$sz" --tab 3 --page "arm:$a" > "$OUT/paper/${sz}_paper-${name}_3-arms-$(echo "$a" | tr + -).txt"
    done
  done
  "$BIN" --file "$j" --usd 59.79 --no-usd --cache off --golden --now "$now" --screen 150x45 --tab 1 > "$OUT/paper/150x45_paper-${name}_1-now.txt"
  rm -f "$j"
done
ls -R "$OUT" | grep -c -E '\.(txt|ans)$'
