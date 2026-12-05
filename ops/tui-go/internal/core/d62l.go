package core

// dip62i..l (dipmon-go-62l, 11-30): the engine builds after dip62c that wrote records of their own (their real money is in the
// generic places already: the PD7 value-list arms "pd7v6" / "pd7v4" are arm kinds of their own = their own BY KIND rows, their
// presend_live_pd7v6_arm / _start / _result records = their own PAPER blocks; the hot keys = CONTROL).
//
//   presend_live_pd7_rival        dip62i PD7 rival gate: one per PD7 window with a try withheld / would-be withheld / open
//   presend_live_pd7v_list        dip62k the PD7 value list (re)loaded or refused
//   presend_live_toolmark         dip62l a token got a rug-tool mark (with the window armed on it then: ends live, would end in log)
//   presend_live_toolmark_would   dip62l an arm the filter would refuse live (log mode), per kind
//   presend_live_fill.toolmark    dip62l a fill on a marked token ({tool, n, mode}); its realized is joined by the window
//   run_end.dip62f..dip62l        the engine's totals (each build's part, shown in one line each)

import (
	"encoding/json"
	"sort"
	"strings"
)

type d62Rival struct{ recs, tries, passed, withheld, would, open float64 }

type d62L struct {
	rival      map[string]*d62Rival // by mode (log / live)
	listOK     int64
	listErr    int64
	listN      float64
	listErrMsg string
	marks      *OCounter // tool -> tokens marked
	markArmed  *OCounter // mode -> marks with a window armed on the token
	would      *OCounter // kind -> arms the filter would refuse (log)
	tmFills    *OCounter // kind -> fills on a marked token
	tmWin      map[int64]bool
	tmReal     int64 // realized of those fills (lamports)
	tmRealN    int64
	end        map[string]map[string]any // run_end dip62f..l
}

func (D *D52Acc) d62l() *d62L {
	if D.dl == nil {
		D.dl = &d62L{rival: map[string]*d62Rival{}, marks: NewOCounter(), markArmed: NewOCounter(), would: NewOCounter(), tmFills: NewOCounter(), tmWin: map[int64]bool{}, end: map[string]map[string]any{}}
	}
	return D.dl
}

var d62lToolmark = []byte(`"toolmark"`)

// d62lFeed: the dip62i..l records (true: consumed). Fills / realized are looked at, never consumed.
func (D *D52Acc) d62lFeed(ev string, line []byte) bool {
	switch ev {
	case "presend_live_pd7_rival", "presend_live_pd7v_list", "presend_live_toolmark", "presend_live_toolmark_would":
	case "presend_live_fill":
		if !containsB(line, d62lToolmark) {
			return false
		}
	case "presend_live_realized":
		if D.dl == nil || len(D.dl.tmWin) == 0 {
			return false
		}
	default:
		return false
	}
	var o map[string]any
	if json.Unmarshal(line, &o) != nil {
		if ev == "presend_live_fill" || ev == "presend_live_realized" {
			return false
		}
		D.bad++
		return true
	}
	L := D.d62l()
	n := func(k string) float64 { x, _ := numOf(o[k]); return x }
	s := func(k string) string { x, _ := o[k].(string); return x }
	switch ev {
	case "presend_live_pd7_rival":
		m := s("mode")
		if m == "" {
			m = "log"
		}
		r := L.rival[m]
		if r == nil {
			r = &d62Rival{}
			L.rival[m] = r
		}
		r.recs++
		r.tries += n("tries")
		r.passed += n("passed")
		r.withheld += n("withheld")
		r.would += n("would")
		r.open += n("open")
	case "presend_live_pd7v_list":
		if ok, _ := o["ok"].(bool); ok {
			L.listOK++
			L.listN = n("n")
		} else {
			L.listErr++
			L.listErrMsg = s("err")
		}
	case "presend_live_toolmark":
		L.marks.Add(orQ(s("tool")), 1)
		if o["armed"] != nil {
			L.markArmed.Add(orQ(s("mode")), 1)
		}
	case "presend_live_toolmark_would":
		L.would.Add(KindName(normKind(s("kind"))), 1)
	case "presend_live_fill":
		if mapOf(o["toolmark"]) == nil {
			return false
		}
		L.tmFills.Add(KindName(normKind(s("kind"))), 1)
		if w, ok := numOf(o["w"]); ok {
			L.tmWin[int64(w)] = true
		}
		return false
	case "presend_live_realized":
		if w, ok := numOf(o["w"]); ok && L.tmWin[int64(w)] {
			if p, ok := numOf(o["pnl"]); ok {
				L.tmReal += int64(p)
				L.tmRealN++
			}
		}
		return false
	}
	return true
}

func containsB(b, sub []byte) bool { return strings.Contains(string(b), string(sub)) }

// d62lEnd: run_end's dip62f..dip62l parts.
func (D *D52Acc) d62lEnd(o map[string]any) {
	for _, src := range []map[string]any{o, mapOf(o["presend_live"])} {
		for k, v := range src {
			if !strings.HasPrefix(k, "dip62") || len(k) != 6 || k[5] < 'd' {
				continue
			}
			if m := mapOf(v); m != nil {
				D.d62l().end[k] = m
			}
		}
	}
}

// flatKV: a run_end part's scalar fields (and one level of objects as a.b) "k v" sorted.
func flatKV(m map[string]any, pre string) []string {
	ks := make([]string, 0, len(m))
	for k := range m {
		ks = append(ks, k)
	}
	sort.Strings(ks)
	var out []string
	for _, k := range ks {
		switch x := m[k].(type) {
		case map[string]any:
			if pre == "" {
				out = append(out, flatKV(x, k+".")...)
			}
		case []any:
			out = append(out, pre+k+" ["+IC(int64(len(x)))+"]")
		case nil:
		default:
			b, _ := json.Marshal(x)
			out = append(out, pre+k+" "+strings.Trim(string(b), `"`))
		}
	}
	return out
}

// secD62L: the dip62i..l block (nil: none of their records).
func (D *D52Acc) secD62L() *D43Section {
	L := D.dl
	ex, keyed := D.d63PD7Exits() // dip63: the PD7 variants' live exits (hot keys pd7v6_exit_slots / pd7v4_exit_slots)
	if L == nil {
		if !keyed {
			return nil
		}
		L = (&D52Acc{}).d62l() // the exit keys alone: an empty block around their line
	}
	exits := "live exits pd7v6 " + Itoa(ex[0]) + " / pd7v4 " + Itoa(ex[1]) + " slots after the fill (dip63 keys; absent = 1 / 2; the paper keeps 1 / 2)"
	s := &D43Section{Key: "d62l", Title: "dip62i..l (PD7 rival gate, value list, TOOLMARK filter; engine totals)", JSON: &JObj{}, Tones: map[int]string{}}
	J := s.JSON
	sep := " " + G.Sep + " "
	mode := func(k, def string) string {
		if c, ok := D.ctl[k]; ok && c.Val != "" {
			return c.Val
		}
		return def
	}
	if len(L.rival) > 0 || L.end["dip62i"] != nil {
		l := "PD7 RIVAL GATE (pd7_rival " + strings.ToUpper(mode("pd7_rival", "log")) + ")"
		rj := &JObj{}
		for _, m := range []string{"log", "live"} {
			r := L.rival[m]
			if r == nil {
				continue
			}
			l += sep + m + ": " + icf(r.recs) + " windows, tries " + icf(r.tries) + " (passed " + icf(r.passed) + ", WITHHELD " + icf(r.withheld) + ", would withhold " + icf(r.would) + ", open " + icf(r.open) + ")"
			rj.Set(m, (&JObj{}).Set("windows", int64(r.recs)).Set("tries", int64(r.tries)).Set("passed", int64(r.passed)).Set("withheld", int64(r.withheld)).Set("would", int64(r.would)).Set("open", int64(r.open)))
		}
		s.Lines = append(s.Lines, l)
		J.Set("pd7_rival", rj)
	}
	if L.listOK+L.listErr > 0 {
		l := "PD7 VALUE LIST: " + icf(L.listN) + " wallets" + sep + "loads " + IC(L.listOK) + sep + "refused " + IC(L.listErr)
		if L.listErr > 0 {
			l += " (last: " + L.listErrMsg + ")"
			s.Tones[len(s.Lines)] = "warn"
		}
		l += sep + "pd7v6 " + strings.ToUpper(mode("pd7v6", "log")) + ", pd7v4 " + strings.ToUpper(mode("pd7v4", "log")) + " (their P&L: the PD7V6 / PD7V4 rows)"
		if keyed {
			l += sep + exits
		}
		s.Lines = append(s.Lines, l)
		J.Set("pd7v_list", (&JObj{}).Set("n", int64(L.listN)).Set("loads", L.listOK).Set("refused", L.listErr))
	} else if keyed {
		s.Lines = append(s.Lines, "PD7 VARIANTS: "+exits)
	}
	if keyed {
		J.Set("pd7v_exit_slots", (&JObj{}).Set("pd7v6", ex[0]).Set("pd7v4", ex[1]))
	}
	if L.marks.Len()+L.would.Len()+L.tmFills.Len() > 0 || L.end["dip62l"] != nil {
		tm := mode("toolmark", "log")
		if m, ok := mapOf(L.end["dip62l"])["toolmark"].(string); ok && m != "" {
			tm = m
		}
		l := "TOOLMARK " + strings.ToUpper(tm) + sep + "tokens marked " + counterKV(L.marks) + sep + "marked with a window armed: " + counterKV(L.markArmed) + " (live = the window ended)"
		if tm == "live" {
			s.Tones[len(s.Lines)] = "warn"
		}
		s.Lines = append(s.Lines, l)
		s.Lines = append(s.Lines, "  would skip (log) by kind: "+counterKV(L.would)+sep+"fills on marked tokens: "+counterKV(L.tmFills)+", realized "+SolS(L.tmReal)+" over "+IC(L.tmRealN))
		J.Set("toolmark", (&JObj{}).Set("mode", tm).Set("marks", L.marks.JSON()).Set("armed", L.markArmed.JSON()).Set("would", L.would.JSON()).Set("fills", L.tmFills.JSON()).Set("fills_realized", L.tmReal))
	}
	if len(L.end) > 0 {
		ks := make([]string, 0, len(L.end))
		for k := range L.end {
			ks = append(ks, k)
		}
		sort.Strings(ks)
		ej := &JObj{}
		for _, k := range ks {
			kv := flatKV(L.end[k], "")
			s.Lines = append(s.Lines, "engine's run_end "+k+": "+strings.Join(kv, ", "))
			ej.Set(k, strings.Join(kv, ", "))
		}
		J.Set("run_end", ej)
	}
	return s
}
