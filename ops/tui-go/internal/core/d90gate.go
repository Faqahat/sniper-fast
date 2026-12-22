// dip90 part 3: THE GATE TAP block (the engine's ps90_gate.rs, LOG ONLY in dip90: nothing is withheld, no size changes).
//
// The engine counts, per token, the "gate tries" of the executed feed (failed / do-nothing txs of one signer that have a gate
// program's shape) and, with "ra_gate": log, says for every re-arm try whether a live filter would have withheld it. Its records:
// gate_tap_status (each minute) and run_end's "dip90_gate" (the same body). This block shows the newest of the two. A journal
// without either = no block, no JSON key: dipmon-go-89's output.
package core

import (
	"encoding/json"
	"strings"
)

type d90GateAcc struct {
	st, end map[string]any
	nSt     int
}

// d90GateFeed: a gate_tap_status record (consumed)
func (D *D52Acc) d90GateFeed(line []byte) {
	o := d90Decode(line)
	if o == nil {
		return
	}
	if D.d90g == nil {
		D.d90g = &d90GateAcc{}
	}
	D.d90g.st = o
	D.d90g.nSt++
}

// d90GateEnd: run_end's "dip90_gate" (at the top level or under "presend_live")
func (D *D52Acc) d90GateEnd(o map[string]any, line []byte) {
	if mapOf(o["dip90_gate"]) == nil && mapOf(mapOf(o["presend_live"])["dip90_gate"]) == nil {
		return
	}
	raw := d90Decode(line)
	if raw == nil {
		raw = o
	}
	for _, rs := range []map[string]any{raw, mapOf(raw["presend_live"])} {
		if m := mapOf(rs["dip90_gate"]); m != nil {
			if D.d90g == nil {
				D.d90g = &d90GateAcc{}
			}
			D.d90g.end = m
		}
	}
}

// d90Pair: a [count, SOL] pair of the engine's realized bands -> "n (+x.xxxx ◎)"
func d90Pair(v any) string {
	a, _ := v.([]any)
	if len(a) != 2 {
		return "?"
	}
	n, _ := a[0].(json.Number)
	f, _ := a[1].(json.Number)
	x, _ := f.Float64()
	return n.String() + " (" + solU(x, 4) + ")"
}

func (D *D52Acc) secD90Gate() *D43Section {
	A := D.d90g
	if A == nil {
		return nil
	}
	S, src := A.st, "the last gate_tap_status"
	if A.end != nil {
		S, src = A.end, "run_end"
	}
	if S == nil {
		return nil
	}
	s := &D43Section{Key: "d90gate", Title: "GATE TAP (dip90 part 3; gate tries by tx shape; LOG ONLY: nothing withheld, no size change)", JSON: &JObj{}, Tones: map[int]string{}}
	sep := " " + G.Sep + " "
	book, feed, ra, att, fills, arms, rz, sp := mapOf(S["book"]), mapOf(S["feed"]), mapOf(S["ra"]), mapOf(S["att"]), mapOf(S["fills"]), mapOf(S["arms"]), mapOf(S["ra_realized"]), mapOf(S["speed_us"])
	l := "GATE TAP " + strings.ToUpper(d90S(S["gate_tap"])) + sep + "ra_gate " + d90S(S["ra_gate"]) + " (min " + d90S(S["ra_gate_min"]) + " tries in " + d90S(S["ra_gate_slots"]) + " slots; big >= " + d90S(S["ra_gate_big"]) + ")"
	if b, _ := S["stale"].(bool); b {
		l += sep + "STALE: no gate try counted for " + d90S(S["idle_s"]) + " s (the filter's verdict is open)"
		s.Tones[0] = "warn"
	}
	s.Lines = append(s.Lines, l)
	if book != nil {
		s.Lines = append(s.Lines, "  tries counted: do-nothing "+d90IC(book, "noop")+", failed "+d90IC(book, "fail")+sep+"tokens with tries "+d90IC(book, "tokens")+", signers "+d90IC(book, "wallets")+
			sep+"token-slots with tries "+d90IC(S, "tok_slots")+" (>= 3 tries "+d90IC(S, "tok_slots_ge3")+")"+sep+"not counted: own "+d90IC(book, "own")+", no followed token "+d90IC(book, "no_tok")+", several tokens "+d90IC(book, "multi")+", late "+d90IC(book, "late"))
	}
	if feed != nil {
		l := "  feed: txs looked at " + d90IC(feed, "seen") + ", gate tries " + d90IC(feed, "sent") + ", DROPPED on a full queue " + d90IC(feed, "dropped") + ", taken " + d90IC(feed, "taken") + " (same tx again " + d90IC(feed, "dup") + ")"
		if n, ok := d90I(feed, "dropped"); ok && n > 0 {
			s.Tones[len(s.Lines)] = "warn"
		}
		s.Lines = append(s.Lines, l)
	}
	if ra != nil {
		s.Lines = append(s.Lines, "  RE-ARM tries judged "+d90IC(ra, "judged")+": WOULD WITHHOLD "+d90IC(ra, "would_withhold")+", big "+d90IC(ra, "big")+", stale (open) "+d90IC(ra, "stale")+
			sep+"records annotated: tries T2 "+d90IC(att, "t2")+" RA "+d90IC(att, "ra")+" (copy busy "+d90IC(att, "busy")+"), arms T2 "+d90IC(arms, "t2")+" RA "+d90IC(arms, "ra"))
	}
	if fills != nil {
		l := "  fills: T2 " + d90IC(fills, "t2") + ", RA " + d90IC(fills, "ra") + " (the filling try would have been withheld " + d90IC(fills, "ra_would_withhold") + ", big " + d90IC(fills, "ra_big") + ")"
		if rz != nil {
			l += sep + "RA realized by gate tries in the 20 slots before the landing: none " + d90Pair(rz["none"]) + ", 1+ " + d90Pair(rz["some"]) + ", big " + d90Pair(rz["big"])
		}
		s.Lines = append(s.Lines, l)
	}
	if sp != nil {
		s.Lines = append(s.Lines, "  added work p50 / p99: "+d90S(sp["drain_p50"])+" / "+d90S(sp["drain_p99"])+" us per drain"+sep+"source: "+src+" of "+IC(int64(A.nSt))+" status records")
	}
	for _, k := range d68Keys(S) {
		if k == "ev" || k == "t" {
			continue
		}
		s.JSON.Set(k, d90J(S[k]))
	}
	s.JSON.Set("source", src)
	return s
}
