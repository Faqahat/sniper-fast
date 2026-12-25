// dip100: THE SELLER ARM block (the engine's ps100_sl1.rs): two frozen models name the large holder who sells in slot s; the arm scores and logs only.
//
// Records (all consumed here: nobody else knows them): sl1_status each minute (its numbers), sl1_file (a start file loaded / refused / written, a
// hole in the stream, a dead thread), sl1_arm (a coin-slot a model arms), sl1_would_fill (what a buy there would have paid). run_end's
// "dip100_seller" is the last word. Its paper P&L never enters the run total. A journal without any of them = no block, no JSON key:
// dipmon-go-98's output.
package core

import "strings"

type d100Acc struct {
	st, end    map[string]any
	nSt        int64
	bad        map[string]string // a file's / the thread's last trouble ("" = loaded)
	young, n89 map[string]any    // the last "loaded" records
	nArm       int64             // coin-slots both models armed (whole file)
	nHole      int64
	hole       string
	saveBad    string
	fills      []map[string]any // the last counted paper fills
}

func (D *D52Acc) d100() *d100Acc {
	if D.d100s == nil {
		D.d100s = &d100Acc{bad: map[string]string{}}
	}
	return D.d100s
}

func (D *D52Acc) d100Feed(ev string, line []byte) bool {
	switch ev {
	case "sl1_status":
		if o := d90Decode(line); o != nil {
			A := D.d100()
			A.st = o
			A.nSt++
		}
	case "sl1_arm":
		A := D.d100()
		if strings.Contains(string(line), `"agree":true`) {
			A.nArm++
		}
	case "sl1_would_fill":
		A := D.d100()
		if o := d90Decode(line); o != nil {
			agree, _ := o["agree"].(bool)
			counted, _ := o["counted"].(bool)
			if agree && counted && mapOf(mapOf(o["chain"])["at"]) != nil {
				if A.fills = append(A.fills, o); len(A.fills) > 5 {
					A.fills = A.fills[1:]
				}
			}
		}
	case "sl1_file":
		o := d90Decode(line)
		if o == nil {
			return true
		}
		A := D.d100()
		ok, _ := o["ok"].(bool)
		switch what := d90S(o["what"]); {
		case what == "hole":
			A.nHole++
			A.hole = d90S(o["why"]) + " at slot " + d90IC(o, "slot")
		case what == "saved":
			A.saveBad = ""
			if !ok {
				A.saveBad = d90S(o["err"])
			}
		case ok && what == "young":
			A.young = o
			delete(A.bad, "model")
			delete(A.bad, "state")
		case ok && what == "n89":
			A.n89 = o
			delete(A.bad, "model2")
			delete(A.bad, "state2")
		case !ok:
			why := d90S(o["err"])
			if o["err"] == nil {
				why = "" // "thread died"
			}
			A.bad[what] = why
		}
	default:
		return false
	}
	return true
}

// d100End: run_end's "dip100_seller" (at the top level or under "presend_live")
func (D *D52Acc) d100End(o map[string]any, line []byte) {
	if mapOf(o["dip100_seller"]) == nil && mapOf(mapOf(o["presend_live"])["dip100_seller"]) == nil {
		return
	}
	raw := d90Decode(line)
	if raw == nil {
		raw = o
	}
	for _, rs := range []map[string]any{raw, mapOf(raw["presend_live"])} {
		if m := mapOf(rs["dip100_seller"]); m != nil {
			D.d100().end = m
		}
	}
}

func (D *D52Acc) secD100Seller() *D43Section {
	A := D.d100s
	if A == nil {
		return nil
	}
	S, src := A.st, "the last sl1_status"
	if A.end != nil && A.end["closed"] != nil {
		S, src = A.end, "run_end"
	}
	s := &D43Section{Key: "d100seller", Title: "SELLER (dip100 sl1: buys right behind a large holder's sale that two models see coming; PAPER only, never part of the run total)", JSON: &JObj{}, Tones: map[int]string{}}
	add := func(warn bool, l string) {
		if warn {
			s.Tones[len(s.Lines)] = "warn"
		}
		s.Lines = append(s.Lines, l)
	}
	sep := " " + G.Sep + " "
	for _, k := range d68Keys(func() map[string]any {
		m := map[string]any{}
		for k := range A.bad {
			m[k] = nil
		}
		return m
	}()) {
		switch why := A.bad[k]; {
		case why == "":
			add(true, "  "+strings.ToUpper(k)+": the arm is off for this run")
		case k == "model" || k == "state":
			add(true, "  "+k+" NOT LOADED, nothing is scored: "+why)
		case k == "model2" || k == "state2":
			add(true, "  "+k+" NOT LOADED, nothing agrees: "+why)
		default:
			add(true, "  "+k+": "+why)
		}
	}
	if A.saveBad != "" {
		add(true, "  its records were NOT WRITTEN: "+A.saveBad)
	}
	if S == nil {
		add(false, "no status record yet")
		return s
	}
	y, n, ar, tr, pa := mapOf(S["young"]), mapOf(S["n89"]), mapOf(S["arms"]), mapOf(S["tries"]), mapOf(S["paper"])
	num := func(m map[string]any, k string) int64 { x, _ := d90I(m, k); return x }
	mode := strings.ToUpper(d90S(S["mode"]))
	age := func(o map[string]any) string {
		if o == nil {
			return ""
		}
		return ", " + d90S(o["gap_h"]) + " h old at its start"
	}
	switch {
	case y == nil:
		add(true, mode+sep+"NO START FILES: nothing is scored")
	case n == nil:
		add(true, mode+sep+"YOUNG "+d90IC(y, "wallets")+" wallets"+age(A.young)+sep+"N89 NOT LOADED: nothing agrees")
	default:
		add(false, mode+sep+"both models"+sep+"YOUNG "+d90IC(y, "wallets")+" wallets"+age(A.young)+", N89 "+d90IC(n, "wallets")+age(A.n89))
	}
	cl := num(S, "closed")
	per := func(x int64) string {
		if cl == 0 {
			return "?"
		}
		return F(float64(x)/float64(cl), 2)
	}
	pct := func(a, b int64) string {
		if b == 0 {
			return "-"
		}
		return F(100*float64(a)/float64(b), 1) + " %"
	}
	if ar != nil {
		ag, nb := num(ar, "agree"), num(ar, "no_balance_both")
		add(ag >= 50 && nb*5 > ag, "  slots "+IC(cl)+sep+"coin-slots scored "+d90IC(ar, "coin_slots")+" ("+per(num(ar, "coin_slots"))+" a slot)"+sep+"armed YOUNG "+d90IC(ar, "young")+", N89 "+d90IC(ar, "n89")+", BOTH "+IC(ag)+" (same holder "+d90IC(ar, "same")+")"+sep+"his balance unknown for "+IC(nb)+" of them ("+pct(nb, ag)+")")
	}
	dr := num(S, "tap_drop") + num(tr, "feed_dropped")
	fo := num(S, "forced")
	add(dr > 0 || num(S, "holes") > 0 || fo*50 > cl, "  stream: trades "+d90IC(S, "trades")+sep+"tries of others "+d90IC(tr, "counted")+" ("+per(num(tr, "counted"))+" a slot)"+sep+"dropped "+IC(dr)+", holes "+d90IC(S, "holes")+func() string {
		if A.nHole > 0 {
			return " (last: " + A.hole + ")"
		}
		return ""
	}()+sep+"slots closed by our clock "+IC(fo)+", picks too late "+d90IC(ar, "late"))
	if us := mapOf(S["us"]); us != nil {
		add(false, "  p50 / p99: a slot is over "+d95Pair(S, "ms_after_slot", 0)+" ms after the next one began"+sep+"both models "+d95Pair(us, "slot", 0)+" us a slot (longest "+func() string { x, _ := numOf(us["slot_max"]); return F(x, 0) }()+")"+sep+"own thread")
	}
	if pa != nil {
		a, _ := numOf(pa["net"])
		b, _ := numOf(pa["net_cautious"])
		fe, _ := numOf(pa["fees"])
		add(false, "  PAPER: tried "+d90IC(pa, "slots")+" slots, "+d90IC(pa, "fills")+" fills ("+d90IC(pa, "wins")+" won, "+d90IC(pa, "early")+" early), net "+solU(a, 4)+" / cautious "+solU(b, 4)+", of it failed tries -"+F(fe, 4))
	}
	for _, o := range A.fills {
		m := d90S(o["mint"])
		if len(m) > 6 {
			m = m[:6]
		}
		p, _ := numOf(o["plain"])
		c, _ := numOf(o["cautious"])
		add(false, "  paper fill slot "+d90IC(o, "slot")+" "+m+": "+solU(p, 4)+" / "+solU(c, 4))
	}
	add(false, "  source: "+src+" of "+IC(A.nSt)+" status records")
	for _, k := range d68Keys(S) {
		if k == "ev" || k == "t" {
			continue
		}
		s.JSON.Set(k, d90J(S[k]))
	}
	s.JSON.Set("agree_whole_file", A.nArm)
	s.JSON.Set("source", src)
	return s
}
