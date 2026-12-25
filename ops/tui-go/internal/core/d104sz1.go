// dip104: SIZER block (the engine's ps104_sz1.rs): the buy's size decided on chain at the landing, at LOG. The engine counts by itself; this block
// shows its newest count: sz1_status (each minute) or run_end's "dip104_sizer": the mode (and that "live" is refused by the build), who the one name
// is, the three sizes, and per cell (TOP / MIDDLE / LOW / no name): fills, the real money, the paper at the table's size (plain / cautious), landed
// tries; the same cells under the other name; the paid-dumper list in force or why it was refused.
// A journal without these records = no block, no JSON key: dipmon-go-103's output.
package core

import (
	"fmt"
)

type d104Acc struct {
	st, end map[string]any
	nSt     int
}

func (D *D52Acc) d104Feed(ev string, line []byte) bool {
	o := d90Decode(line)
	if o == nil {
		return true
	}
	if D.d104s == nil {
		D.d104s = &d104Acc{}
	}
	if ev == "sz1_status" {
		D.d104s.st = o
		D.d104s.nSt++
	}
	return true
}

func (D *D52Acc) d104End(o map[string]any, line []byte) {
	raw := d90Decode(line)
	if raw == nil {
		raw = o
	}
	for _, rs := range []map[string]any{raw, mapOf(raw["presend_live"])} {
		if m := mapOf(rs["dip104_sizer"]); m != nil {
			if D.d104s == nil {
				D.d104s = &d104Acc{}
			}
			D.d104s.end = m
		}
	}
}

func (D *D52Acc) secD104Sizer() *D43Section {
	A := D.d104s
	if A == nil || (A.st == nil && A.end == nil) {
		return nil
	}
	S, src := A.st, fmt.Sprintf("the last sz1_status of %d", A.nSt)
	if A.end != nil {
		S, src = A.end, "run_end"
	}
	s := &D43Section{Key: "d104sz1", Title: "SIZER (dip104: the size decided on chain at the landing; LOG only)", JSON: &JObj{}, Tones: map[int]string{}}
	warn := func(l string) { s.Tones[len(s.Lines)] = "warn"; s.Lines = append(s.Lines, l) }
	sep := " " + G.Sep + " "
	who := d90S(S["who"])
	name := map[string]string{"top": "the biggest holder", "paid": "the biggest paid dumper (1 ◎ of push or more)"}[who]
	sz, _ := S["sizes"].([]any)
	f := func(i int) float64 {
		if i < len(sz) {
			x, _ := numOf(sz[i])
			return x
		}
		return 0
	}
	head := fmt.Sprintf("%s%sthe one name: %s%ssizes top %.4f / middle %.2f / low %.2f ◎", map[string]string{"log": "LOG", "off": "OFF", "live": "LIVE"}[d90S(S["mode"])], sep, name, sep, f(0), f(1), f(2))
	if S["live_refused"] == true {
		warn(head)
		warn("  \"live\" was asked for and is REFUSED by this build: it has no sending part, it logs only")
	} else {
		s.Lines = append(s.Lines, head)
	}
	row := func(k string, lab string) {
		m := mapOf(S[k])
		if m == nil {
			return
		}
		s.Lines = append(s.Lines, "  by "+lab+sep+"fills, real ◎, paper at the table's size plain / cautious, landed tries")
		for _, c := range []string{"TOP", "MIDDLE", "LOW", "NONE"} {
			x := mapOf(m[c])
			if x == nil || (c == "NONE" && d91F(x, "tries") == 0) {
				continue
			}
			lb := map[string]string{"TOP": "TOP    (sold and 0.75 deep)", "MIDDLE": "MIDDLE (sold, or 1.5 deep)", "LOW": "LOW    (neither)", "NONE": "no name (sent as today)"}[c]
			s.Pre = append(s.Pre, len(s.Lines))
			s.Lines = append(s.Lines, fmt.Sprintf("   %-28s fills %3d  real %+.4f  paper %+.4f / %+.4f  results %3d  landed tries %d", lb, int64(d91F(x, "fills")), d91F(x, "pnl"), d91F(x, "paper"), d91F(x, "paper_cautious"), int64(d91F(x, "results")), int64(d91F(x, "tries"))))
		}
	}
	other := map[string]string{"top": "paid", "paid": "top"}[who]
	row(who, "the name that counts ("+who+")")
	row(other, "the other name ("+other+")")
	pf := mapOf(S["plan_formula"])
	if pf != nil && d91F(pf, "other") > 0 {
		warn(fmt.Sprintf("  the instruction's pick differs from the plan's own formula on %d of %d fills", int64(d91F(pf, "other")), int64(d91F(pf, "other")+d91F(pf, "same"))))
	}
	L := mapOf(S["ledger"])
	if L != nil {
		switch {
		case L["day"] != nil:
			s.Lines = append(s.Lines, fmt.Sprintf("  paid-dumper list of %s: %d wallets, %.1f h old (limit %.0f h)", d90S(L["day"]), int64(d91F(L, "paid")), d91F(L, "age_h"), d91F(L, "max_age_h")))
		case L["err"] != nil:
			warn("  paid-dumper list REFUSED: " + d90S(L["err"]) + " (no paid-dumper name until a good list is there)")
		default:
			s.Lines = append(s.Lines, "  no paid-dumper list (the biggest-holder name does not need one)")
		}
	}
	s.Lines = append(s.Lines, "  source: "+src)
	s.JSON.Set("mode", d90S(S["mode"]))
	s.JSON.Set("who", who)
	s.JSON.Set("live_refused", S["live_refused"] == true)
	for _, k := range []string{"top", "paid"} {
		m := mapOf(S[k])
		j := &JObj{}
		for _, c := range []string{"TOP", "MIDDLE", "LOW", "NONE"} {
			x := mapOf(m[c])
			if x == nil {
				continue
			}
			jc := &JObj{}
			jc.Set("fills", int64(d91F(x, "fills")))
			jc.Set("pnl", d98R(d91F(x, "pnl")))
			jc.Set("paper", d98R(d91F(x, "paper")))
			jc.Set("paper_cautious", d98R(d91F(x, "paper_cautious")))
			jc.Set("tries", int64(d91F(x, "tries")))
			j.Set(c, jc)
		}
		s.JSON.Set(k, j)
	}
	return s
}
