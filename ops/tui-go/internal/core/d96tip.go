// dip96: JITO TIPS on the send plan's tries (the engine's ps96_tip.rs): lines inside the SEND PLAN block (d94sp1.go).
//
// The status record's "tips" {keys, paid, fills, max, tries, floors, floors_dropped, not_carried, stopped, lanes}; the steps' "tip" (the tip the tries
// carried: Harmonic tries / fills / place by step); "sp1_tip_lane" = a lane that gets no tip any more. Without them the block is dip94's, byte for byte.
package core

import (
	"sort"
	"strconv"
)

func fixed6(x float64) string { return strconv.FormatFloat(x, 'f', 6, 64) }

// d96StepW: the width of a step's price: dip94's 13 unless a step carries a tip
func d96StepW(steps []any) int {
	for _, p := range steps {
		if m := mapOf(p); m != nil && d91F(m, "tip") > 0 {
			return 21
		}
	}
	return 13
}

func d96Price(m map[string]any) string {
	if d91F(m, "tip") > 0 {
		return " + tip " + d90IC(m, "tip")
	}
	return ""
}

func d96Side(m map[string]any) string {
	n := d91F(m, "n")
	return d90IC(m, "n") + " (accepted " + d94Pct(d91F(m, "accepted"), n) + ", refused " + d90IC(m, "refused") + ", no answer " + d90IC(m, "no_answer") + ", unseen " + d94Pct(d91F(m, "unseen"), n) + ")"
}

// d96Lines: (text, warn?) for the block
func (A *d94Acc) d96Lines(S map[string]any) (l []string, w []bool) {
	add := func(t string, warn bool) { l = append(l, t); w = append(w, warn) }
	T := mapOf(S["tips"])
	if T == nil {
		return
	}
	k := mapOf(T["keys"])
	t := "  JITO TIPS " + G.Sep + " paid by fills " + fixed6(d91F(T, "paid")) + " in " + d90IC(T, "fills") + " fills " + G.Sep + " tries with one " + d90IC(T, "tries") + " " + G.Sep + " at most " + d90IC(k, "tip_cap") + " lamports a try"
	if d90S(k["tip_ab"]) == "tries" {
		t += " " + G.Sep + " RANK TEST: every second try without"
	}
	add(t, false)
	if f := mapOf(T["floors"]); len(f) > 0 {
		var ks []int
		for x := range f {
			if n, err := strconv.Atoi(x); err == nil {
				ks = append(ks, n)
			}
		}
		sort.Sort(sort.Reverse(sort.IntSlice(ks)))
		t = "    floors on those tries:"
		for i, n := range ks {
			if i > 0 {
				t += ","
			}
			t += " " + strconv.Itoa(n) + " x " + d90IC(f, strconv.Itoa(n))
		}
		add(t+"; floors dropped in all "+d90IC(T, "floors_dropped"), false)
	}
	if f := mapOf(T["not_carried"]); len(f) > 0 {
		t = "    planned tips NOT carried:"
		for i, x := range d68Keys(f) {
			if i > 0 {
				t += ","
			}
			t += " " + x + " " + d90IC(f, x)
		}
		add(t, false)
	}
	ls, _ := T["lanes"].([]any)
	for _, p := range ls {
		m := mapOf(p)
		if m == nil || d91F(mapOf(m["tipped"]), "n") == 0 {
			continue
		}
		add("    "+PadRight(d90S(m["lane"]), 20)+" "+PadRight(d90S(m["lt"]), 9)+" tipped "+d96Side(mapOf(m["tipped"]))+" | without "+d96Side(mapOf(m["untipped"])), false)
	}
	st, _ := T["stopped"].([]any)
	for _, x := range st {
		t = "  NO JITO TIP on " + d90S(x) + " any more"
		if e := A.tipLane[d90S(x)]; e != "" {
			t += ": " + e
		}
		add(t, true)
	}
	return
}

func (D *D52Acc) d96Feed(line []byte) {
	o := d90Decode(line)
	if o == nil {
		return
	}
	A := D.d94()
	if A.tipLane == nil {
		A.tipLane = map[string]string{}
	}
	A.tipLane[d90S(o["lane"])] = fixed1(100*d91F(o, "share_tipped")) + " % of " + d90IC(mapOf(o["tipped"]), "n") + " tipped tries refused or never seen, " + fixed1(100*d91F(o, "share_untipped")) + " % of the others"
}
