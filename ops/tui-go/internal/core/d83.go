package core

// dip83 (engine 12-19, dipmon-go-75): the PATH0 block (the FpNM-style reactive send path of the twin test and of LWR3; hot keys only):
//   keys         rtwin_deadline_slack / rtwin_ps_deadline_slack / rtwin_slip_mode / rtwin_lane_map / rtwin_parallel_writes / rtwin_cell_x /
//                rtwin_contest and the lwr3_* five (the newest values of the control file's dip83 ledger-mode records)
//   rtwin_contest   one per closed pair while a dip83 rtwin key is set: per twin pos_after_trigger (same slot: block index - the trigger's) and
//                the CONTEST = other wallets' OK txs on the mint between the trigger and its landing; the pair's round trip
//   rtwin_plan / rtwin_fire with "dip83" (cell X), lwr3_decision with "dip83" (applied / not applied): looked at, never consumed
// A journal without any of them shows no block (dipmon-go-74c's report).

import (
	"bytes"
	"encoding/json"
	"sort"
	"strconv"
	"strings"
)

type d83Cell struct {
	pairs, contested int64
	pnlC, pnlU       int64
	pos              [2][]float64 // per side: pos_after_trigger of same-slot landings
	rivals           [2][]float64 // per side: rival txs before its landing
	landed, spill    [2]int64
}

type d83Acc struct {
	cells            map[string]*d83Cell
	xPlans, xDirect  int64
	lwDec, lwApplied int64
	lwNot            map[string]int64
	refused          int64
	lastRef          string
	any              bool
}

var d83Key = []byte(`"dip83"`)

func (D *D52Acc) d83a() *d83Acc {
	if D.d83 == nil {
		D.d83 = &d83Acc{cells: map[string]*d83Cell{}, lwNot: map[string]int64{}}
	}
	return D.d83
}

// d83Feed: true = consumed (rtwin_contest); every other dip83-marked record is only looked at.
func (D *D52Acc) d83Feed(ev, line []byte) bool {
	e := string(ev)
	if e != "rtwin_contest" && !bytes.Contains(line, d83Key) {
		return false
	}
	var o map[string]any
	if json.Unmarshal(line, &o) != nil {
		return e == "rtwin_contest"
	}
	A := D.d83a()
	A.any = true
	switch e {
	case "rtwin_contest":
		c, _ := o["cell"].(string)
		C := A.cells[c]
		if C == nil {
			C = &d83Cell{}
			A.cells[c] = C
		}
		C.pairs++
		p, _ := numOf(o["pnl"])
		if x, _ := o["contested"].(bool); x {
			C.contested++
			C.pnlC += int64(p)
		} else {
			C.pnlU += int64(p)
		}
		sides, _ := o["sides"].([]any)
		for i, sv := range sides {
			if i > 1 {
				break
			}
			s := mapOf(sv)
			if r, _ := s["result"].(string); r == "landed" || r == "landed_failed" {
				C.landed[i]++
				if sa, ok := numOf(s["slots_after"]); ok && sa > 0 {
					C.spill[i]++
				}
			}
			if v, ok := numOf(s["pos_after_trigger"]); ok {
				C.pos[i] = append(C.pos[i], v)
			}
			if v, ok := numOf(mapOf(s["contest"])["rival_txs"]); ok {
				C.rivals[i] = append(C.rivals[i], v)
			}
		}
		return true
	case "presend_live_ledger_mode":
		if ok, _ := o["ok"].(bool); !ok {
			if d, _ := o["dip83"].(bool); d {
				k, _ := o["key"].(string)
				er, _ := o["err"].(string)
				A.refused++
				A.lastRef = k + ": " + er
			}
		}
	case "rtwin_plan":
		A.xPlans++
		if d, _ := mapOf(o["dip83"])["direct_b"].(bool); d {
			A.xDirect++
		}
	case "lwr3_decision":
		A.lwDec++
		m := mapOf(o["dip83"])
		if a, _ := m["applied"].(bool); a {
			A.lwApplied++
		} else if w, ok := m["not_applied"].(string); ok {
			A.lwNot[w]++
		}
	}
	return false
}

func d83Med(v []float64) string {
	if len(v) == 0 {
		return "-"
	}
	x := append([]float64(nil), v...)
	sort.Float64s(x)
	m := x[len(x)/2]
	if len(x)%2 == 0 {
		m = (x[len(x)/2-1] + x[len(x)/2]) / 2
	}
	return strconv.FormatFloat(m, 'f', -1, 64)
}

var d83Keys = []string{"rtwin_deadline_slack", "rtwin_ps_deadline_slack", "rtwin_slip_mode", "rtwin_lane_map", "rtwin_parallel_writes", "rtwin_cell_x", "rtwin_contest",
	"lwr3_deadline_slack", "lwr3_ps_deadline_slack", "lwr3_slip_mode", "lwr3_lane_map", "lwr3_parallel_writes"}

// secD83: the PATH0 block (nil: no dip83 key and no dip83 record).
func (D *D52Acc) secD83() *D43Section {
	A := D.d83
	var kv []string
	kj := &JObj{}
	for _, k := range d83Keys {
		if c, ok := D.ctl[k]; ok && c.Src == "dip83" && c.Val != "" && c.Val != "null" {
			kv = append(kv, k+" "+c.Val)
			kj.Set(k, c.Val)
		}
	}
	if A == nil && len(kv) == 0 {
		return nil
	}
	if A == nil {
		A = (&D52Acc{}).d83a()
	}
	s := &D43Section{Key: "d83", Title: "PATH0 (dip83: the FpNM-style send path of the twin test (cell X = A vs B-path0) and LWR3: deadline slack, slip none, lanes by leader client, parallel writes)",
		JSON: &JObj{}, Tones: map[int]string{}}
	sep := " " + G.Sep + " "
	if len(kv) == 0 {
		s.Lines = append(s.Lines, "keys: none set (today's path)")
	} else {
		s.Lines = append(s.Lines, "keys: "+strings.Join(kv, sep))
	}
	cj := &JObj{}
	if len(A.cells) > 0 {
		s.Pre = append(s.Pre, len(s.Lines))
		s.Lines = append(s.Lines, PadRight("  cell", 8)+PadLeft("pairs", 7)+PadLeft("contested", 11)+PadLeft("P&L contested", 15)+PadLeft("P&L uncontested", 17)+
			PadLeft("pos A/B (med)", 15)+PadLeft("rivals A/B (med)", 18)+PadLeft("spill A/B", 11))
		names := make([]string, 0, len(A.cells))
		for c := range A.cells {
			names = append(names, c)
		}
		sort.Strings(names)
		for _, c := range names {
			C := A.cells[c]
			s.Pre = append(s.Pre, len(s.Lines))
			s.Lines = append(s.Lines, PadRight("  "+c, 8)+PadLeft(IC(C.pairs), 7)+PadLeft(IC(C.contested)+" "+d68Pct(C.contested, C.pairs), 11)+PadLeft(SolS(C.pnlC), 15)+PadLeft(SolS(C.pnlU), 17)+
				PadLeft(d83Med(C.pos[0])+"/"+d83Med(C.pos[1]), 15)+PadLeft(d83Med(C.rivals[0])+"/"+d83Med(C.rivals[1]), 18)+PadLeft(IC(C.spill[0])+"/"+IC(C.spill[1]), 11))
			cj.Set(c, (&JObj{}).Set("pairs", C.pairs).Set("contested", C.contested).Set("pnl_contested", C.pnlC).Set("pnl_uncontested", C.pnlU).
				Set("pos_a_med", d83Med(C.pos[0])).Set("pos_b_med", d83Med(C.pos[1])).Set("rivals_a_med", d83Med(C.rivals[0])).Set("rivals_b_med", d83Med(C.rivals[1])).
				Set("spill_a", C.spill[0]).Set("spill_b", C.spill[1]))
		}
		s.Lines = append(s.Lines, "  contested = >= 3 rival OK txs on the mint between the trigger and a twin's landing (failed rival txs are not on the engine's feed)"+sep+
			"pos = block index - the trigger's, same-slot landings")
	}
	if A.xPlans > 0 {
		s.Lines = append(s.Lines, "cell X plans "+IC(A.xPlans)+sep+"with the direct copy "+IC(A.xDirect))
	}
	if A.lwDec > 0 {
		l := "LWR3 decisions under PATH0 keys " + IC(A.lwDec) + sep + "applied " + IC(A.lwApplied)
		if len(A.lwNot) > 0 {
			l += sep + "today's path instead: " + flatCounts(A.lwNot)
		}
		s.Lines = append(s.Lines, l)
	}
	if A.refused > 0 {
		s.Tones[len(s.Lines)] = "warn"
		s.Lines = append(s.Lines, "refused dip83 keys "+IC(A.refused)+" (last "+A.lastRef+")")
	}
	s.JSON.Set("keys", kj).Set("cells", cj).Set("x_plans", A.xPlans).Set("x_direct", A.xDirect).Set("lwr3_decisions", A.lwDec).Set("lwr3_applied", A.lwApplied).
		Set("lwr3_not_applied", d69J(A.lwNot)).Set("refused", A.refused)
	return s
}
