#!/bin/bash
# dip88 (= dip84 test on the dip88 launcher): the launcher's GUARD CONFIG block (run_dip_prod.sh.dip88), run alone on fake files (no root, no engine, nothing sent).
#   bash ops/prod/test_guardconf_dip84.sh   -> PASS / FAIL per case, exit 1 on any FAIL
set -u
L="$(dirname "$0")/run_dip_prod.sh.dip88"
BLOCK=$(sed -n '/^# dip84: THE GUARD CONFIG/,/^fi$/p' "$L")
[ -n "$BLOCK" ] || { echo "block not found"; exit 1; }
D=$(mktemp -d); trap 'rm -rf "$D"' EXIT
W=8dhWiET8JZY57gnUNcpfdQJGHHRxvtKteTP2LJR2VCEA
G=75hbt6uvDqjPZ9WgFtMhBnTeyHw7cinoHiz4FD2vEz2d
X="tpl:4:18368:296:23209d394b41b2c4ba0dcbd46b50cae3140b5c56951003e594004e7483f6f962"
FAILS=0
# run the block in a subshell: $1 = conf file content (or "-" = no file), $2.. = PSV assignments k=v; prints the GUARDARGS or "DIE: ..."
run() {
  local content=$1; shift
  ( die() { echo "DIE: $*"; exit 3; }
    stat() { echo "${STATOUT:-0 600}"; }
    REGION=ams; declare -A PSV=(); for kv in "$@"; do PSV[${kv%%=*}]=${kv#*=}; done
    GUARDCONF="$D/guard_ams.conf"; rm -f "$GUARDCONF"
    [ "$content" = "-" ] || printf '%s\n' "$content" > "$GUARDCONF"
    eval "$BLOCK"
    echo "ARGS:${GUARDARGS[*]:-} WF1:${PSV[--presend-live-wf1-guard-program]:-}" )
}
check() { local name=$1 want=$2 got=$3; if [[ "$got" == *"$want"* ]]; then echo "PASS $name"; else echo "FAIL $name: want '$want' got '$got'"; FAILS=$((FAILS+1)); fi; }
OK=$(printf 'GUARD_PROGRAM=%s\nGUARD_EXPECT=%s\nGUARD_WALLET=%s' "$G" "$X" "$W")
[ "$(run -)" = "ARGS: WF1:" ] && echo "PASS absent file = no args, no line (dip87)" || { echo "FAIL absent: $(run -)"; FAILS=$((FAILS+1)); }
check "good file -> engine flags" "ARGS:--guard-program $G --guard-expect $X" "$(run "$OK")"
check "comments allowed" "ARGS:--guard-program $G" "$(run "# written by sniper-rotate
$OK")"
check "wrong wallet refused" "DIE: " "$(run "$(printf 'GUARD_PROGRAM=%s\nGUARD_EXPECT=%s\nGUARD_WALLET=%s' "$G" "$X" "$G")")"
check "bad expect refused" "DIE: " "$(run "$(printf 'GUARD_PROGRAM=%s\nGUARD_EXPECT=md5:1\nGUARD_WALLET=%s' "$G" "$W")")"
check "bad program refused" "DIE: " "$(run "$(printf 'GUARD_PROGRAM=0OIl\nGUARD_EXPECT=%s\nGUARD_WALLET=%s' "$X" "$W")")"
check "extra line refused" "DIE: " "$(run "$OK
rm -rf /")"
check "kit guard program mismatch refused" "one guard per run" "$(run "$OK" --presend-live-guard-program=CYBERjpcrxMLkZyuvP3D3aEKpvuTKHiwwU8cvT5TudiZ)"
check "kit wf1 guard mismatch refused" "one guard per run" "$(run "$OK" --presend-live-wf1-guard-program=CYBERjpcrxMLkZyuvP3D3aEKpvuTKHiwwU8cvT5TudiZ)"
check "kit same program ok" "ARGS:--guard-program $G" "$(run "$OK" --presend-live-guard-program=$G)"
check "wf1 live takes the guard" "WF1:$G" "$(run "$OK" --presend-live-wf1-live-allow=on)"
G2=$(run "$OK" --presend-live-wf1-live-allow=off); [ "$G2" = "GUARD CONFIG (dip88): $D/guard_ams.conf -> program $G, expect $X, wallet $W
ARGS:--guard-program $G --guard-expect $X WF1:" ] && echo "PASS wf1 not live: untouched" || { echo "FAIL wf1 not live: $G2"; FAILS=$((FAILS+1)); }
check "not root 600 refused" "must be owned by root" "$(STATOUT='1001 644' run "$OK")"
[ "$FAILS" = 0 ] && echo "ALL PASS" || { echo "$FAILS FAILED"; exit 1; }
