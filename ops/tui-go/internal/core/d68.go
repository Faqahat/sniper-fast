package core

// dip68 (engine 12-07, PF2 stage 1): the PF2 block = the HONEST LANDING of the live PF1 windows (PF2 = PF1 on the 2BcZwC-copy recipe:
// profile pf1e20 / pf1e40). Read from pf1_window_end's NEW fields only; a journal without them (every engine before dip68) has no
// block, the snapshot / JSON exactly as before.
//
//   land       {armed: [lo, hi], judged_to, slots, empty, landed, per_slot, sent, sent_slots, unsent, first: {slot, idx, tx_behind,
//              slots_after, filled} | null, first_judged}: the window's own tries as the executed feed saw them land, over its armed slots
//              that the feed had completed at the end (judged); "first" = the first landed try after the creator's first sell
//   rate_skip  the window's copies not sent for rate, by reason;  not_sent  its other not-sent intents (lean_only waiting for the setup)
//   sp         the window's send profile (absent: base tries)
// The STAGE 1 / 2 pass lines (DESIGN.md of sniper-2bczland-1207) are reading aids, not the engine's.

import (
	"bytes"
	"encoding/json"
	"fmt"
	"sort"
)

type d68Acc struct {
	wins, judged                                  int64 // windows with "land"; with a judged creator's sell
	slots, empty, landed, sent, sentSlots, unsent int64
	first                                         []int64 // per judged window with a sell: the first landing's tx behind (same slot), -1 = a later slot / none
	later, none, notJudged, noSell, filledFirst   int64
	rate, notSent, ends, sp                       map[string]int64
	worstSlot                                     float64 // the lowest landed-per-slot of a window with >= 3 judged slots
	worstSet                                      bool
}

var d68Land = []byte(`"land":`)

func (D *D52Acc) d68a() *d68Acc {
	if D.d68 == nil {
		D.d68 = &d68Acc{rate: map[string]int64{}, notSent: map[string]int64{}, ends: map[string]int64{}, sp: map[string]int64{}}
	}
	return D.d68
}

// d68Window: one pf1_window_end with the dip68 fields (d63Feed hands it over; a record without "land" never comes here).
func (D *D52Acc) d68Window(line []byte) {
	if !bytes.Contains(line, d68Land) {
		return
	}
	var o map[string]any
	if json.Unmarshal(line, &o) != nil {
		return
	}
	l := mapOf(o["land"])
	if l == nil {
		return
	}
	A := D.d68a()
	A.wins++
	n := func(k string) int64 { x, _ := numOf(l[k]); return int64(x) }
	A.slots += n("slots")
	A.empty += n("empty")
	A.landed += n("landed")
	A.sent += n("sent")
	A.sentSlots += n("sent_slots")
	A.unsent += n("unsent")
	if s := n("slots"); s >= 3 {
		ps := float64(n("landed")) / float64(s)
		if !A.worstSet || ps < A.worstSlot {
			A.worstSlot, A.worstSet = ps, true
		}
	}
	for k, v := range mapOf(o["rate_skip"]) {
		x, _ := numOf(v)
		A.rate[k] += int64(x)
	}
	for k, v := range mapOf(o["not_sent"]) {
		x, _ := numOf(v)
		A.notSent[k] += int64(x)
	}
	if w, _ := o["why"].(string); w != "" {
		A.ends[w]++
	}
	sp, _ := o["sp"].(string)
	if sp == "" {
		sp = "base"
	}
	A.sp[sp]++
	fj, hasFj := l["first_judged"].(bool)
	switch {
	case !hasFj:
		A.noSell++
	case !fj:
		A.notJudged++
	default:
		A.judged++
		f := mapOf(l["first"])
		switch {
		case f == nil:
			A.none++
			A.first = append(A.first, -1)
		default:
			if tb, ok := numOf(f["tx_behind"]); ok {
				A.first = append(A.first, int64(tb))
			} else {
				A.later++
				A.first = append(A.first, -1)
			}
			if b, _ := f["filled"].(bool); b {
				A.filledFirst++
			}
		}
	}
}

// d68Med: the median of the first landings (-1 = a later slot / none: counted as the largest); "-" without any
func d68Med(v []int64) string {
	if len(v) == 0 {
		return "-"
	}
	s := make([]int64, len(v))
	for i, x := range v {
		if x < 0 {
			x = 1 << 40
		}
		s[i] = x
	}
	sort.Slice(s, func(i, j int) bool { return s[i] < s[j] })
	m := s[len(s)/2]
	if m >= 1<<40 {
		return "next slot+"
	}
	return IC(m)
}

// secD68: the PF2 block (nil: no pf1_window_end with the dip68 fields).
func (D *D52Acc) secD68() *D43Section {
	A := D.d68
	if A == nil || A.wins == 0 {
		return nil
	}
	s := &D43Section{Key: "d68", Title: "PF2 (dip68: PF1 on the 2BcZwC-copy recipe; honest landing of the live PF1 windows)", JSON: &JObj{}, Tones: map[int]string{}}
	sep := " " + G.Sep + " "
	pct := func(a, b int64) string {
		if b == 0 {
			return "-"
		}
		return fmt.Sprintf("%.0f%%", 100*float64(a)/float64(b))
	}
	per := 0.0
	if A.slots > 0 {
		per = float64(A.landed) / float64(A.slots)
	}
	rs := int64(0)
	for _, v := range A.rate {
		rs += v
	}
	armed := A.sentSlots + A.unsent
	l := "PF2 windows " + IC(A.wins) + " (" + flatCounts(A.sp) + "; ends " + flatCounts(A.ends) + ")" + sep + "armed slots judged " + IC(A.slots) + ": landed " + IC(A.landed) +
		fmt.Sprintf(" = %.1f/slot", per) + " (stage 1 pass >= 18, stage 2 >= 35), empty " + IC(A.empty) + " = " + pct(A.empty, A.slots) + " (pass <= 10% / <= 5%)"
	if A.worstSet {
		l += fmt.Sprintf(", worst window %.1f/slot", A.worstSlot)
	}
	if A.slots >= 10 && (per < 18 || A.empty*10 > A.slots) {
		s.Tones[len(s.Lines)] = "warn"
	}
	s.Lines = append(s.Lines, l)
	l = "  sender: tries " + IC(A.sent) + " in " + IC(A.sentSlots) + " of " + IC(armed) + " armed slots (holes " + IC(A.unsent) + " = " + pct(A.unsent, armed) + ")" + sep +
		"rate_skip " + IC(rs) + " = " + pct(rs, rs+A.sent) + " of planned (pass <= 10%, stop > 20%)"
	if len(A.rate) > 0 {
		l += " (" + flatCounts(A.rate) + ")"
	}
	if len(A.notSent) > 0 {
		l += sep + "not sent " + flatCounts(A.notSent)
	}
	if rs+A.sent >= 50 && rs*5 > rs+A.sent {
		s.Tones[len(s.Lines)] = "warn"
	}
	s.Lines = append(s.Lines, l)
	w10 := int64(0)
	for _, x := range A.first {
		if x >= 0 && x <= 10 {
			w10++
		}
	}
	l = "  first landed try after the creator's first sell (" + IC(A.judged) + " windows with a judged sell): within 10 tx " + IC(w10) + " = " + pct(w10, A.judged) +
		" (stage 1 pass >= 25%, stage 2 >= 45%), median " + d68Med(A.first) + " (pass <= 30 / <= 12)" + sep + "in a later slot " + IC(A.later) + ", none landed " + IC(A.none) +
		", the first one filled " + IC(A.filledFirst)
	if A.notJudged > 0 || A.noSell > 0 {
		l += sep + "not judged at the end " + IC(A.notJudged) + ", no sell " + IC(A.noSell)
	}
	s.Lines = append(s.Lines, l)
	s.JSON.Set("windows", A.wins).Set("profiles", A.sp).Set("ends", A.ends).Set("slots", A.slots).Set("landed", A.landed).Set("per_slot", per).Set("empty", A.empty).
		Set("sent", A.sent).Set("sent_slots", A.sentSlots).Set("unsent", A.unsent).Set("rate_skip", A.rate).Set("not_sent", A.notSent).Set("judged", A.judged).
		Set("within10", w10).Set("median", d68Med(A.first)).Set("later", A.later).Set("none", A.none).Set("not_judged", A.notJudged).Set("no_sell", A.noSell)
	return s
}
