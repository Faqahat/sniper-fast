package core

// dip80 (engine 12-16, dipmon-go-72): the TWIN TEST block (the reactive LWR3 twin landing test: per accepted LWR3 pick two real 0.01 SOL buys
// from the test's own wallet; cell L = A vs B-lanes, F = A vs B-fee, P = A vs A). A run without an rtwin key in its control file writes none
// of these records: no block, the snapshot / JSON exactly as before.
//   rtwin_plan        every accepted pick: the cell, the write order, both twins' lanes, would_fire / why_not ("pair": the fired pair's id)
//   rtwin_fire        one per twin written (lanes, variants, writes)
//   rtwin_land        a twin landed (ok / failed, slot, block index, the landed variant's lanes / tip)
//   rtwin_unseen      a twin's land poll found nothing
//   rtwin_exit / rtwin_sell / rtwin_sell_land / rtwin_tape   the sells and the token's tape (looked at: sells; the tape is the paper side's)
//   rtwin_pair        a pair closed: both twins (result, spill, lanes, winning lanes), who landed first, the round trip, the budget
//   rtwin_wallet / rtwin_budget / rtwin_balance   the test wallet's load, the budget file, the balance reads
//   rtwin_stop        the test went back to log by itself (loss_cap / loss_cap_balance / stop_pairs / unsold)
//   presend_live_ledger_mode dip80   the keys go into D.ctl by the generic reader (CONTROL STATE); here: the hold, the refusals
//   run_end.dip80_rtwin               the engine's totals
// Every rtwin_* record is consumed here; the ledger-mode records only looked at.

import (
	"bytes"
	"encoding/json"
	"sort"
	"strings"
)

// d80Cell: one cell's closed pairs.
type d80Cell struct {
	pairs, ordered, bFirst, aFirst, dropped, unordered, sameSlot int64
	res                                                          [2]map[string]int64 // per side: landed / landed_failed / unseen
	spill                                                        [2]int64
	pnl                                                          int64
}

type d80Lane struct{ sent, won, unseen int64 }

type d80Acc struct {
	plans, would, fired     int64
	whyNot                  map[string]int64
	cells                   map[string]*d80Cell
	lanes                   map[string]*d80Lane
	lands, landFail, unseen int64
	sells, unsold           int64
	wallet                  map[string]any // the newest rtwin_wallet
	budget                  map[string]any // the newest budget object (rtwin_budget / rtwin_pair)
	budgetErr               string
	bal                     int64
	hasBal                  bool
	drop                    int64 // the newest balance drop: an rtwin_balance record's, else the budget's start - last balance
	hasDrop                 bool
	stops                   []string
	held                    bool
	refused                 int64
	lastRef                 string
	end                     map[string]any
}

var d80DipKey = []byte(`"dip80"`)

func (D *D52Acc) d80a() *d80Acc {
	if D.d80 == nil {
		D.d80 = &d80Acc{whyNot: map[string]int64{}, cells: map[string]*d80Cell{}, lanes: map[string]*d80Lane{}}
	}
	return D.d80
}

func (A *d80Acc) cell(c string) *d80Cell {
	x := A.cells[c]
	if x == nil {
		x = &d80Cell{res: [2]map[string]int64{{}, {}}}
		A.cells[c] = x
	}
	return x
}

func (A *d80Acc) lane(l string) *d80Lane {
	x := A.lanes[l]
	if x == nil {
		x = &d80Lane{}
		A.lanes[l] = x
	}
	return x
}

func strs(v any) []string {
	a, _ := v.([]any)
	var out []string
	for _, x := range a {
		if s, ok := x.(string); ok {
			out = append(out, s)
		}
	}
	return out
}

// d80Feed: the dip80 records (true: consumed = every rtwin_* record; a dip80 ledger-mode record is only looked at).
func (D *D52Acc) d80Feed(ev, line []byte) bool {
	e := string(ev)
	switch {
	case strings.HasPrefix(e, "rtwin_"):
	case e == "presend_live_ledger_mode":
		if !bytes.Contains(line, d80DipKey) {
			return false
		}
	default:
		return false
	}
	var o map[string]any
	if json.Unmarshal(line, &o) != nil {
		return e != "presend_live_ledger_mode"
	}
	A := D.d80a()
	switch e {
	case "presend_live_ledger_mode":
		if ok, _ := o["ok"].(bool); !ok {
			k, _ := o["key"].(string)
			er, _ := o["err"].(string)
			if k == "rtwin" && er == "held" {
				A.held = true
			} else {
				A.refused++
				A.lastRef = k + ": " + er
			}
			return false
		}
		if s, ok := mapOf(o["dip80"])["rtwin"].(string); ok && s != "log" {
			A.held = false
		}
		return false
	case "rtwin_plan":
		A.plans++
		if w, _ := o["would_fire"].(bool); w {
			A.would++
		}
		if _, ok := numOf(o["pair"]); ok {
			A.fired++
		} else if y, _ := o["why_not"].(string); y != "" {
			A.whyNot[y]++
		} else if m, _ := o["mode"].(string); m == "log" {
			A.whyNot["log (plan only)"]++
		}
	case "rtwin_land":
		if ok, _ := o["ok"].(bool); ok {
			A.lands++
		} else {
			A.landFail++
		}
	case "rtwin_unseen":
		A.unseen++
	case "rtwin_sell":
		A.sells++
		if s, _ := o["sold"].(bool); !s {
			A.unsold++
		}
	case "rtwin_wallet":
		A.wallet = o
		if b, ok := numOf(o["bal"]); ok {
			A.bal, A.hasBal = int64(b), true
		}
	case "rtwin_budget":
		if ok, _ := o["ok"].(bool); ok {
			A.budget, A.budgetErr = mapOf(o["budget"]), ""
		} else {
			A.budgetErr, _ = o["err"].(string)
		}
	case "rtwin_balance":
		if b, ok := numOf(o["bal"]); ok {
			A.bal, A.hasBal = int64(b), true
		}
		if d, ok := numOf(o["drop"]); ok {
			A.drop, A.hasDrop = int64(d), true
		}
	case "rtwin_stop":
		s, _ := o["stop"].(string)
		w, _ := o["what"].(string)
		A.stops = append(A.stops, s+" ("+w+")")
	case "rtwin_pair":
		c, _ := o["cell"].(string)
		C := A.cell(c)
		C.pairs++
		sides, _ := o["sides"].([]any)
		inBlock := 0
		for i, sx := range sides {
			if i > 1 {
				break
			}
			sd := mapOf(sx)
			r, _ := sd["result"].(string)
			C.res[i][r]++
			if r != "unseen" {
				inBlock++
			}
			if sp, _ := sd["spill"].(bool); sp {
				C.spill[i]++
			}
			for _, l := range strs(sd["lanes"]) {
				A.lane(l).sent++
				if r == "unseen" {
					A.lane(l).unseen++
				}
			}
			for _, l := range strs(sd["winning_lanes"]) {
				A.lane(l).won++
			}
		}
		switch f, _ := o["landed_first"].(string); f {
		case "A":
			C.aFirst++
			C.ordered++
		case "B":
			C.bFirst++
			C.ordered++
		default:
			if inBlock == 0 {
				C.dropped++
			} else {
				C.unordered++
			}
		}
		if inBlock == 2 {
			a, b := mapOf(mapOf(sides[0])["landed"]), mapOf(mapOf(sides[1])["landed"])
			sa, _ := numOf(a["slot"])
			sb, _ := numOf(b["slot"])
			if sa == sb {
				C.sameSlot++
			}
		}
		if p, ok := numOf(mapOf(o["round_trip"])["pnl"]); ok {
			C.pnl += int64(p)
		}
		if b := mapOf(o["budget"]); b != nil {
			A.budget = b
		}
	}
	return true
}

// d80End: run_end.dip80_rtwin (the engine's totals).
func (D *D52Acc) d80End(o map[string]any) {
	if m := mapOf(o["dip80_rtwin"]); m != nil {
		D.d80a().end = m
	}
}

// secD80: the TWIN TEST block (nil: no rtwin record / key in the file).
func (D *D52Acc) secD80() *D43Section {
	A := D.d80
	_, keyed := D.ctl["rtwin"]
	if A == nil && !keyed {
		return nil
	}
	if A == nil {
		A = (&D52Acc{}).d80a()
	}
	s := &D43Section{Key: "d80", Title: "TWIN TEST (dip80: the reactive LWR3 twin landing test: two real buys per accepted LWR3 pick from the test's own wallet; L = A vs B-lanes, F = A vs B-fee, P = A vs A)",
		JSON: &JObj{}, Tones: map[int]string{}}
	J := s.JSON
	sep := " " + G.Sep + " "
	end := A.end
	mode := D.d68Key("rtwin", end, "off")
	if m, ok := end["mode"].(string); ok && m != "" {
		if c, set := D.ctl["rtwin"]; !set || c.Val == "" {
			mode = m
		}
	}
	held := A.held
	if h, ok := end["held"].(bool); ok {
		held = h
	}
	l := "TWIN TEST " + upper(mode)
	if held && mode != "live" {
		l += " (live HELD at log: write \"log\", then \"live\")"
	}
	if len(A.stops) > 0 {
		l += sep + "STOPPED: " + A.stops[len(A.stops)-1]
		s.Tones[len(s.Lines)] = "warn"
	}
	if A.wallet != nil {
		if ok, _ := A.wallet["ok"].(bool); ok {
			w, _ := A.wallet["wallet"].(string)
			n, _ := numOf(A.wallet["nonces"])
			l += sep + "wallet " + shortKey(w) + ", " + IC(int64(n)) + " nonce accounts"
		} else {
			er, _ := A.wallet["err"].(string)
			l += sep + "wallet NOT loaded (" + er + ")"
			s.Tones[len(s.Lines)] = "warn"
		}
	}
	if A.hasBal {
		l += sep + "balance " + SolS(A.bal)
	}
	s.Lines = append(s.Lines, l)
	// the spend vs its caps
	capS := D.d68Key("rtwin_loss_cap", end, "0.4")
	stopP := D.d68Key("rtwin_stop_pairs", end, "60")
	spent, pairs, drop := int64(0), int64(0), int64(0)
	if A.budget != nil {
		x, _ := numOf(A.budget["spent"])
		y, _ := numOf(A.budget["pairs"])
		spent, pairs = int64(x), int64(y)
		sb, ok1 := numOf(A.budget["start_bal"])
		lb, ok2 := numOf(A.budget["last_bal"])
		if ok1 && ok2 {
			drop = int64(sb) - int64(lb)
		}
	}
	if A.hasDrop && A.drop > drop {
		drop = A.drop // a balance read newer than the last pair's budget
	}
	l = "spend (fees + tips + buys - sells, the budget file's: across runs) " + SolS(spent) + " of the hard stop -" + capS + " SOL" + sep + "wallet balance drop " + SolS(drop) +
		sep + "pairs " + IC(pairs) + " of the stop-and-read " + stopP + sep + "cells L/F/P " + D.d68Key("rtwin_cells", end, `{"L":70,"F":15,"P":15}`) + sep + "twin size " + D.d68Key("rtwin_size", end, "0.01") + " SOL"
	// dipmon-go-87 (dip85's TIP cell T): its tips, only when a tip key is set (else the line is 74b's)
	if ta, tb := D.d68Key("rtwin_tip_a", end, ""), D.d68Key("rtwin_tip_b", end, ""); (ta != "" && ta != "null") || (tb != "" && tb != "null") {
		l += sep + "cell T tips A " + d87Dash(ta) + " / B " + d87Dash(tb) + " lamports"
	}
	if A.budgetErr != "" {
		l += sep + "budget file REFUSED (" + A.budgetErr + ")"
		s.Tones[len(s.Lines)] = "warn"
	}
	s.Lines = append(s.Lines, l)
	l = "picks planned " + IC(A.plans) + sep + "would fire " + IC(A.would) + sep + "fired " + IC(A.fired)
	if len(A.whyNot) > 0 {
		l += sep + "not fired: " + flatCounts(A.whyNot)
	}
	l += sep + "twins landed " + IC(A.lands) + ", landed failed " + IC(A.landFail) + ", unseen " + IC(A.unseen) + sep + "sells " + IC(A.sells)
	if A.unsold > 0 {
		l += ", UNSOLD " + IC(A.unsold)
		s.Tones[len(s.Lines)] = "warn"
	}
	s.Lines = append(s.Lines, l)
	// the cells
	cj := &JObj{}
	if len(A.cells) > 0 {
		s.Pre = append(s.Pre, len(s.Lines))
		s.Lines = append(s.Lines, PadRight("  cell", 18)+PadLeft("pairs", 7)+PadLeft("A in/unseen", 13)+PadLeft("B in/unseen", 13)+PadLeft("B first", 13)+PadLeft("same slot", 11)+PadLeft("dropped", 9)+
			PadLeft("spill A/B", 11)+PadLeft("round trip", 12))
		for _, c := range []string{"L", "F", "P", "T"} { // dipmon-go-87: dip85's cell T (none: the table is 74b's)
			C := A.cells[c]
			if C == nil {
				continue
			}
			name := map[string]string{"L": "  L (B-lanes)", "F": "  F (B-fee)", "P": "  P (placebo)", "T": "  T (B-tip)"}[c]
			in := func(i int) string {
				return IC(C.res[i]["landed"]+C.res[i]["landed_failed"]) + "/" + IC(C.res[i]["unseen"])
			}
			s.Pre = append(s.Pre, len(s.Lines))
			s.Lines = append(s.Lines, PadRight(name, 18)+PadLeft(IC(C.pairs), 7)+PadLeft(in(0), 13)+PadLeft(in(1), 13)+PadLeft(IC(C.bFirst)+"/"+IC(C.ordered)+" "+d68Pct(C.bFirst, C.ordered), 13)+
				PadLeft(IC(C.sameSlot), 11)+PadLeft(IC(C.dropped), 9)+PadLeft(IC(C.spill[0])+"/"+IC(C.spill[1]), 11)+PadLeft(SolS(C.pnl), 12))
			if c == "P" && C.ordered >= 20 && (C.bFirst*100 < C.ordered*35 || C.bFirst*100 > C.ordered*65) {
				s.Tones[len(s.Lines)-1] = "warn" // the placebo is off its 0.35..0.65 band: the measurement is biased
			}
			cj.Set(c, (&JObj{}).Set("pairs", C.pairs).Set("b_first", C.bFirst).Set("ordered", C.ordered).Set("unordered", C.unordered).Set("dropped", C.dropped).Set("same_slot", C.sameSlot).
				Set("a", d69J(C.res[0])).Set("b", d69J(C.res[1])).Set("spill_a", C.spill[0]).Set("spill_b", C.spill[1]).Set("round_trip", C.pnl))
		}
		s.Lines = append(s.Lines, "  in = in a block (landed or landed failed) / unseen"+sep+"B first: earlier slot, then lower block index (both unseen: dropped)"+sep+
			"trades ahead per twin: ops/rtwin/rtwin_ahead.py (the paper side)")
	}
	// the lanes
	lj := &JObj{}
	if len(A.lanes) > 0 {
		names := make([]string, 0, len(A.lanes))
		for n := range A.lanes {
			names = append(names, n)
		}
		sort.Strings(names)
		var parts []string
		for _, n := range names {
			x := A.lanes[n]
			p := n + " " + IC(x.sent) + "/" + IC(x.won) + "/" + IC(x.unseen)
			if x.sent >= 20 && x.unseen*100 > x.sent*30 {
				p += " (!)"
				s.Tones[len(s.Lines)] = "warn" // a lane over 30% unseen after 20 sends (the plan's read check)
			}
			parts = append(parts, p)
			lj.Set(n, (&JObj{}).Set("sent", x.sent).Set("won", x.won).Set("unseen", x.unseen))
		}
		s.Lines = append(s.Lines, "lanes (twin copies sent / in the landed variant / in an unseen twin): "+strings.Join(parts, ", "))
	}
	if A.refused > 0 {
		s.Tones[len(s.Lines)] = "warn"
		s.Lines = append(s.Lines, "refused dip80 keys "+IC(A.refused)+" (last "+A.lastRef+")")
	}
	if len(end) > 0 {
		s.Lines = append(s.Lines, "engine's run_end dip80_rtwin: "+joinS(flatKV(end, ""), ", "))
	}
	var stop any
	if len(A.stops) > 0 {
		stop = A.stops[len(A.stops)-1]
	}
	J.Set("mode", mode).Set("held", held).Set("stop", stop).Set("spent", spent).Set("pairs", pairs).Set("balance_drop", drop).Set("plans", A.plans).Set("would_fire", A.would).
		Set("fired", A.fired).Set("not_fired", d69J(A.whyNot)).Set("landed", A.lands).Set("landed_failed", A.landFail).Set("unseen", A.unseen).Set("sells", A.sells).
		Set("unsold", A.unsold).Set("cells", cj).Set("lanes", lj).Set("refused", A.refused)
	return s
}


// d87Dash: "" / "null" -> "-" (dipmon-go-87)
func d87Dash(s string) string {
	if s == "" || s == "null" {
		return "-"
	}
	return s
}
