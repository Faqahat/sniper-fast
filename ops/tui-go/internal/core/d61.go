package core

import "strings"

// dip61: the BT try timing / per-kind tries and CU price in force, and the slot+1 shadow (log only). The values: the newest
// "dip61" ledger-mode value of a key, else the "values" of the engine's last presend_live_bt_dl1 record. The shadow: that
// record's running counts per kind (landed tries: in their slot / one slot late / later; of the one-slot-late ones at a
// one-slot deadline, how many would have passed their limit at their position).
var d61Keys = []string{"bt_gap_ms", "bt_lead_ms", "bt_deadline_slots", "bt1_k", "bt2_k", "bt_cu_price", "rearm_k", "rearm_cu_price"}

// d61Val: a dip61 key's value now ("" = not set / not known).
func (D *D52Acc) d61Val(k string) string {
	if c, ok := D.ctl[k]; ok && c.Src == "dip61" {
		if c.Val == G.Dash {
			return ""
		}
		return c.Val
	}
	if b := D.bt; b != nil && b.dl1 != nil {
		if x, ok := numOf(mapOf(b.dl1["values"])[k]); ok {
			return G0(x)
		}
	}
	return ""
}

// d61Lines: the BT LIVE section's dip61 lines (none while nothing of dip61 was written) and their JSON.
func (D *D52Acc) d61Lines() ([]string, *JObj) {
	b := D.bt
	if b == nil {
		return nil, nil
	}
	seen := b.dl1 != nil
	for _, k := range d61Keys {
		if c, ok := D.ctl[k]; ok && c.Src == "dip61" {
			seen = true
		}
	}
	if !seen {
		return nil, nil
	}
	sep := " " + G.Sep + " "
	dash := func(s string) string {
		if s == "" {
			return G.Dash
		}
		return s
	}
	zero := func(s string) string {
		if s == "" {
			return "0"
		}
		return s
	}
	var lines []string
	J := &JObj{}
	vj := &JObj{}
	set := false
	for _, k := range d61Keys {
		v := D.d61Val(k)
		vj.Set(k, optStr(v))
		if v != "" && v != "0" {
			set = true
		}
	}
	J.Set("values", vj)
	if set {
		gap := "slot / k from the arm (dip60)"
		if g := D.d61Val("bt_gap_ms"); g != "" && g != "0" {
			gap = "a burst per armed slot, " + g + " ms apart"
		}
		lines = append(lines, "dip61 TRY TIMING: BT tries "+gap+sep+"lead "+zero(D.d61Val("bt_lead_ms"))+" ms"+sep+"deadline = armed slot + "+zero(D.d61Val("bt_deadline_slots"))+sep+
			"k BT1 "+dash(D.d61Val("bt1_k"))+" / BT2 "+dash(D.d61Val("bt2_k"))+" ("+G.Dash+" = bt_k)"+sep+"BT CU price "+dash(D.d61Val("bt_cu_price"))+sep+"re-arm k "+dash(D.d61Val("rearm_k"))+
			", CU price "+dash(D.d61Val("rearm_cu_price"))+" ("+G.Dash+" = the run's)")
	}
	if b.dl1 != nil {
		sj := []any{}
		l := "dip61 SLOT+1 SHADOW (log only; landed BT tries):"
		any1 := false
		for q := 0; q < 2; q++ {
			m := mapOf(b.dl1[btSeq[q]])
			g := func(k string) float64 { x, _ := numOf(m[k]); return x }
			n := g("landed")
			sj = append(sj, (&JObj{}).Set("kind", btSeq[q]).Set("landed", int64(n)).Set("on_time", int64(g("on_time"))).Set("late1", int64(g("late1"))).Set("later", int64(g("later"))).
				Set("would_fill", int64(g("would_fill"))).Set("would_fill_windows", int64(g("would_fill_windows"))).Set("would_no", int64(g("would_no"))).Set("unknown", int64(g("unknown"))))
			if n <= 0 {
				continue
			}
			if any1 {
				l += sep
			}
			any1 = true
			l += " " + strings.ToUpper(btSeq[q]) + " " + icf(n) + ": in their slot " + icf(g("on_time")) + " (" + share1(g("on_time"), n) + "), one slot late " + icf(g("late1")) + " (" + share1(g("late1"), n) + "), later " + icf(g("later")) +
				"; one slot late at a one-slot deadline that WOULD FILL at slot+1: " + icf(g("would_fill")) + " tries in " + icf(g("would_fill_windows")) + " windows (would not " + icf(g("would_no")) + ")"
		}
		if lt, ok := numOf(b.dl1["lead_tries"]); ok && lt > 0 {
			l += sep + "tries signed inside the lead " + icf(lt)
		}
		if any1 {
			lines = append(lines, l)
		}
		J.Set("dl1_shadow", sj)
	}
	return lines, J
}
