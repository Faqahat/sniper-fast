package core

// dip55 (dipmon-go-55, 11-20): MH1 LIVE and the SELL arms.
//
// MH1 LIVE (the engine's ps55_mh1.rs; only with --presend-live-mh1-live-allow on). Its real money is already in the generic
// places: the "mh1" row of P&L BY ARM KIND (fills / realized / rent / failed tries, part of the run total) and the Trades table
// (type MH1). This block adds what those cannot show:
//   presend_live_mh1_live_start   the start values (size, tries per slot, caps, budgets, fees)
//   presend_live_ledger_mode      dip55 keys: the mode (off | log | live) and every value now
//   presend_live_mh1_budget       a budget was reached: MH1 went back to LOG by itself
//   presend_live_mh1_arm          a live window armed
//   presend_live_mh1_cmp          a window that crossed or filled: the live story next to the paper record of the same window
// BUDGETS: used = the mh1 kind row (fills, failed tries' fees, realized) against the limits now.
//
// SELL ARMS (ps55_sell.rs; only with --sell-tip-lamports / --sell-land-stats):
//   presend_live_sell_tip_start   the configuration
//   presend_live_sell_stat        one per closed position: its arms (sell_tip low / base, timer_sell cheap / base), slots and ms
//                                 from the exit decision to the first landing, retry
//   presend_live_realized         joined on pid: the arms' realized P&L
// Per arm: sells, the share landed in the decision slot / +1 / later / not seen, ms p50 / p90, retries, realized.

import (
	"encoding/json"
	"sort"
	"strings"
)

type d55Trip struct {
	T            int64
	Budget, What string
}

type d55MH1 struct {
	hasStart       bool
	start          map[string]any // cfg.start: the keys' start values
	cfg            map[string]any
	failFee        float64
	arms           int64
	trips          []d55Trip
	cmpN, cmpFill  int64
	cmpCross       int64
	ends           *OCounter
	results        *OCounter
	pos            []float64 // our fills' positions behind the cross (same slot)
	liveReal       float64   // lamports, the compared windows with a fill and a realized result
	liveN          int64
	paperPnl       float64 // SOL, the nearest paper row of those windows
	paperPnlC      float64
	paperN         int64
	paperNoFill    int64 // our fill where the nearest paper row did not fill
	exits          *OCounter
	lastT          int64
	end            map[string]any
}

func newD55MH1() *d55MH1 {
	return &d55MH1{ends: NewOCounter(), results: NewOCounter(), exits: NewOCounter()}
}

type d55Arm struct {
	N, Same, Plus1, Later, Unseen, Retry int64
	Ms                                   []float64
	Pnl, PnlN                            int64
}

type d55Sell struct {
	hasStart bool
	tip      float64
	mode     string
	arms     map[string]*d55Arm
	order    []string
	pid      map[int64][]string
	pidQ     []int64
	end      map[string]any
}

func newD55Sell() *d55Sell { return &d55Sell{arms: map[string]*d55Arm{}, pid: map[int64][]string{}} }

func (s *d55Sell) arm(k string) *d55Arm {
	a := s.arms[k]
	if a == nil {
		a = &d55Arm{}
		s.arms[k] = a
		s.order = append(s.order, k)
	}
	return a
}

// d55Feed: one dip55 record (true: consumed).
func (D *D52Acc) d55Feed(ev string, line []byte) bool {
	switch ev {
	case "presend_live_mh1_live_start", "presend_live_mh1_arm", "presend_live_mh1_budget", "presend_live_mh1_cmp":
		var o map[string]any
		if json.Unmarshal(line, &o) != nil {
			D.bad++
			return true
		}
		if D.mh1L == nil {
			D.mh1L = newD55MH1()
		}
		m := D.mh1L
		t, _ := numOf(o["t"])
		if int64(t) > m.lastT {
			m.lastT = int64(t)
		}
		switch ev {
		case "presend_live_mh1_live_start":
			m.hasStart = true
			m.cfg = mapOf(o["cfg"])
			m.start = mapOf(m.cfg["start"])
			m.failFee, _ = numOf(o["fail_fee"])
		case "presend_live_mh1_arm":
			m.arms++
		case "presend_live_mh1_budget":
			b, _ := o["budget"].(string)
			w, _ := o["what"].(string)
			m.trips = append(m.trips, d55Trip{T: int64(t), Budget: b, What: w})
			if len(m.trips) > 8 {
				m.trips = append([]d55Trip(nil), m.trips[len(m.trips)-8:]...)
			}
		case "presend_live_mh1_cmp":
			m.cmpN++
			if e, ok := o["end"].(string); ok && e != "" {
				m.ends.Add(e, 1)
			}
			if mapOf(o["cross"]) != nil {
				m.cmpCross++
			}
			for k, v := range mapOf(mapOf(o["tries"])["results"]) {
				if n, ok := numOf(v); ok {
					m.results.Add(k, int64(n))
				}
			}
			f := mapOf(o["fill"])
			if f == nil {
				break
			}
			m.cmpFill++
			if p, ok := numOf(f["pos_after_cross"]); ok {
				m.pos = append(m.pos, p)
			}
			if x := mapOf(o["exit"]); x != nil {
				if w, ok := x["why"].(string); ok {
					m.exits.Add(w, 1)
				}
			}
			rz, okR := numOf(o["realized"])
			if okR {
				m.liveReal += rz
				m.liveN++
			}
			if pn := mapOf(o["paper_near"]); pn != nil && okR {
				if fl, _ := pn["fill"].(bool); fl {
					a, _ := numOf(pn["pnl"])
					c, _ := numOf(pn["pnl_c"])
					m.paperPnl += a
					m.paperPnlC += c
					m.paperN++
				} else {
					m.paperNoFill++
				}
			}
		}
		return true
	case "presend_live_sell_tip_start", "presend_live_sell_stat":
		var o map[string]any
		if json.Unmarshal(line, &o) != nil {
			D.bad++
			return true
		}
		if D.sell == nil {
			D.sell = newD55Sell()
		}
		s := D.sell
		if ev == "presend_live_sell_tip_start" {
			s.hasStart = true
			c := mapOf(o["cfg"])
			s.tip, _ = numOf(c["tip"])
			s.mode, _ = o["mode"].(string)
			return true
		}
		pid, _ := numOf(o["pid"])
		names := []string{}
		if xs, ok := o["arms"].([]any); ok {
			for _, x := range xs {
				if n, ok := x.(string); ok {
					names = append(names, n)
				}
			}
		}
		slots, okS := numOf(o["slots"])
		ms, okM := numOf(o["ms"])
		retry, _ := o["retry"].(bool)
		for _, n := range names {
			a := s.arm(n)
			a.N++
			switch {
			case !okS:
				a.Unseen++
			case slots <= 0:
				a.Same++
			case slots == 1:
				a.Plus1++
			default:
				a.Later++
			}
			if okM && len(a.Ms) < 16384 {
				a.Ms = append(a.Ms, ms)
			}
			if retry {
				a.Retry++
			}
		}
		s.pid[int64(pid)] = names
		s.pidQ = append(s.pidQ, int64(pid))
		if len(s.pidQ) > 8192 {
			delete(s.pid, s.pidQ[0])
			s.pidQ = s.pidQ[1:]
		}
		return true
	case "presend_live_realized":
		if D.sell == nil || len(D.sell.pid) == 0 {
			return false
		}
		var o struct {
			Pid *float64 `json:"pid"`
			Pnl *float64 `json:"pnl"`
		}
		if !decodeLoose(line, &o) || o.Pid == nil || o.Pnl == nil {
			return false
		}
		if names, ok := D.sell.pid[int64(*o.Pid)]; ok {
			for _, n := range names {
				a := D.sell.arm(n)
				a.Pnl += int64(*o.Pnl)
				a.PnlN++
			}
			delete(D.sell.pid, int64(*o.Pid))
		}
		return false // the realized record is everyone's
	}
	return false
}

// d55End: run_end's mh1.live / sell_stats objects (the engine's own totals, shown next to ours).
func (D *D52Acc) d55End(o map[string]any) {
	for _, m := range []map[string]any{o, mapOf(o["presend_live"])} {
		if x := mapOf(mapOf(m["mh1"])["live"]); x != nil {
			if D.mh1L == nil {
				D.mh1L = newD55MH1()
			}
			D.mh1L.end = x
		}
		if x := mapOf(m["sell_stats"]); x != nil {
			if D.sell == nil {
				D.sell = newD55Sell()
			}
			D.sell.end = x
		}
	}
}

func d55Pct(xs []float64, q float64) (float64, bool) {
	if len(xs) == 0 {
		return 0, false
	}
	v := append([]float64(nil), xs...)
	sort.Float64s(v)
	i := int(float64(len(v)-1)*q + 0.5)
	return v[i], true
}

// mh1Val: an MH1 key's value now: the newest ledger-mode value, else the start record's.
func (D *D52Acc) mh1Val(k string) string {
	if c, ok := D.ctl[k]; ok && c.Val != "" {
		return c.Val
	}
	if m := D.mh1L; m != nil && m.start != nil {
		if x, ok := numOf(m.start[k]); ok {
			return G0(x)
		}
	}
	return ""
}

// secMH1Live: the MH1 LIVE block (nil: the run was not started with the interlock).
func (D *D52Acc) secMH1Live(v *View) *D43Section {
	m := D.mh1L
	if m == nil {
		return nil
	}
	s := &D43Section{Key: "mh1_live", Title: "MH1 LIVE (real Mayhem tries; its money is the MH1 row of P&L BY ARM KIND and part of the run total)", JSON: &JObj{}, Tones: map[int]string{}}
	J := s.JSON
	sep := " " + G.Sep + " "
	mode := "log"
	if c, ok := D.ctl["mh1"]; ok && c.Val != "" {
		mode = c.Val
	} else if e, ok := m.end["mode"].(string); ok && e != "" {
		mode = e
	}
	val := func(k string) string { return orQ(D.mh1Val(k)) }
	head := "mode " + strings.ToUpper(mode) + sep + "size " + val("mh1_size") + " SOL" + sep + val("mh1_k") + " tries per armed slot" + sep + "windows <= " + val("mh1_max_windows") +
		sep + "positions <= " + val("mh1_max_positions") + sep + "tries <= " + val("mh1_tps") + "/s"
	if m.failFee > 0 {
		head += sep + "a failed try ~" + IC(int64(m.failFee)) + " lamports"
	}
	if p, ok := m.cfg["params"].(string); ok && p != "" {
		head += sep + "exit " + p
	}
	s.Lines = append(s.Lines, head)
	if mode == "live" {
		s.Tones[0] = "acc"
	}
	J.Set("kind", "mh1").Set("mode", mode).Set("size", optStr(D.mh1Val("mh1_size"))).Set("k", optStr(D.mh1Val("mh1_k")))
	// the budgets: used (the mh1 kind row) / the limit now
	var row *ArmKindAgg
	for i := range v.Kinds {
		if v.Kinds[i].Kind == "mh1" {
			row = &v.Kinds[i]
		}
	}
	var fills, fees, real int64
	if row != nil {
		fills, fees, real = row.Fills, row.Fees, row.Real
	}
	bl := "budgets (back to LOG by itself when one is reached): fills " + IC(fills) + " / " + val("mh1_max_fills") + sep + "failed tries' fees " + feeS(fees)[1:] + " / " + val("mh1_fee_budget") + " SOL" +
		sep + "realized " + SolS(real) + " vs loss cap " + val("mh1_loss_cap") + " SOL"
	if mv := D.mh1Val("mh1_minutes"); mv != "" && mv != "0" {
		bl += sep + "time limit " + mv + " min"
	} else {
		bl += sep + "no time limit"
	}
	s.Lines = append(s.Lines, bl)
	J.Set("fills", fills).Set("fees", fees).Set("realized", real).Set("max_fills", optStr(D.mh1Val("mh1_max_fills"))).Set("fee_budget", optStr(D.mh1Val("mh1_fee_budget"))).
		Set("loss_cap", optStr(D.mh1Val("mh1_loss_cap"))).Set("minutes", optStr(D.mh1Val("mh1_minutes")))
	tj := []any{}
	for _, t := range m.trips {
		s.Tones[len(s.Lines)] = "warn"
		s.Lines = append(s.Lines, "BUDGET REACHED "+T12(float64(t.T), true)+": "+t.Budget+" ("+t.What+") -> back to LOG")
		tj = append(tj, (&JObj{}).Set("t", t.T).Set("budget", t.Budget).Set("what", t.What))
	}
	J.Set("trips", tj)
	l := "live windows armed " + IC(m.arms)
	if m.cmpN > 0 {
		l += sep + "compared (crossed or filled) " + IC(m.cmpN) + ": crossed on our feed " + IC(m.cmpCross) + ", filled " + IC(m.cmpFill)
		if m.ends.Len() > 0 {
			l += sep + "ends: " + counterKV(m.ends)
		}
	}
	s.Lines = append(s.Lines, l)
	if m.results.Len() > 0 {
		s.Lines = append(s.Lines, "tries of the compared windows: "+counterKV(m.results))
	}
	J.Set("armed", m.arms).Set("compared", m.cmpN).Set("crossed", m.cmpCross).Set("filled", m.cmpFill).Set("ends", m.ends.JSON()).Set("tries", m.results.JSON())
	if m.cmpFill > 0 {
		fl := "our fills: " + IC(m.cmpFill)
		if p50, ok := d55Pct(m.pos, 0.5); ok {
			p90, _ := d55Pct(m.pos, 0.9)
			fl += sep + "positions behind the crossing trade (same slot) p50 " + G0(p50) + ", p90 " + G0(p90) + " (" + IC(int64(len(m.pos))) + ")"
			J.Set("pos_p50", PyFloat(p50)).Set("pos_p90", PyFloat(p90))
		}
		if m.exits.Len() > 0 {
			fl += sep + "exits: " + counterKV(m.exits)
		}
		s.Lines = append(s.Lines, fl)
		if m.liveN > 0 {
			pl := "LIVE vs PAPER on the same windows: realized " + SolS(int64(m.liveReal)) + " over " + IC(m.liveN) + " fills"
			if m.paperN > 0 {
				pl += sep + "the paper's nearest row on " + IC(m.paperN) + " of them: " + FS(m.paperPnl, 4) + " (tokens out of the pool) / " + FS(m.paperPnlC, 4) + " (cautious) SOL"
			}
			if m.paperNoFill > 0 {
				pl += sep + IC(m.paperNoFill) + " of our fills where that paper row did not fill"
			}
			s.Lines = append(s.Lines, pl)
		}
		J.Set("live_realized", int64(m.liveReal)).Set("live_n", m.liveN).Set("paper_pnl", PyFloat(round6(m.paperPnl))).Set("paper_pnl_c", PyFloat(round6(m.paperPnlC))).Set("paper_n", m.paperN).
			Set("paper_no_fill", m.paperNoFill).Set("exits", m.exits.JSON())
	}
	if e := m.end; e != nil {
		get := func(k string) string {
			if x, ok := numOf(e[k]); ok {
				return icf(x)
			}
			return G.Dash
		}
		rz, _ := numOf(e["realized"])
		ff, _ := numOf(e["fee_failed"])
		s.Lines = append(s.Lines, "engine's run_end: plans "+get("plans")+sep+"armed "+get("armed")+sep+"crossed "+get("crossed")+sep+"fills "+get("fills")+sep+"closed "+get("closed")+sep+"unsold "+get("unsold")+
			sep+"failed tries' fees "+feeS(int64(ff))[1:]+sep+"realized "+SolS(int64(rz))+sep+"budget trips "+get("budget_trips"))
	}
	return s
}

// secSell: the SELL ARMS block (nil: no sell stat record).
func (D *D52Acc) secSell() *D43Section {
	x := D.sell
	if x == nil {
		return nil
	}
	s := &D43Section{Key: "sell_arms", Title: "SELL ARMS (from the exit decision to the sell's first landing; sell_tip = the low sell tip A/B, timer_sell = the cheap timer-sell A/B)", JSON: &JObj{}}
	sep := " " + G.Sep + " "
	head := "landing stats on"
	if x.tip > 0 {
		mode := x.mode
		if c, ok := D.ctl["sell_tip"]; ok && c.Val != "" {
			mode = c.Val
		}
		head = "low sell tip " + IC(int64(x.tip)) + " lamports (first send of a sell round)" + sep + "mode " + strings.ToUpper(orQ(mode)) + sep + "ab = positions with bit 2 of their id set"
		s.JSON.Set("tip", int64(x.tip)).Set("mode", optStr(mode))
	}
	s.Lines = append(s.Lines, head)
	if len(x.order) == 0 {
		s.Lines = append(s.Lines, "no closed position yet")
		return s
	}
	hdr := PadRight("arm", 18) + PadLeft("sells", 7) + PadLeft("same slot", 11) + PadLeft("+1", 7) + PadLeft("later", 7) + PadLeft("not seen", 10) + PadLeft("ms p50", 8) + PadLeft("p90", 7) +
		PadLeft("retries", 9) + PadLeft("realized", 11) + PadLeft("(n)", 7)
	s.Pre = append(s.Pre, len(s.Lines))
	s.Lines = append(s.Lines, hdr)
	names := append([]string(nil), x.order...)
	sort.Strings(names)
	rows := []any{}
	for _, n := range names {
		a := x.arms[n]
		sh := func(k int64) string {
			if a.N == 0 {
				return G.Dash
			}
			return F(float64(k)/float64(a.N)*100, 0) + "%"
		}
		p50, ok5 := d55Pct(a.Ms, 0.5)
		p90, _ := d55Pct(a.Ms, 0.9)
		m5, m9 := G.Dash, G.Dash
		if ok5 {
			m5, m9 = F(p50, 0), F(p90, 0)
		}
		s.Pre = append(s.Pre, len(s.Lines))
		s.Lines = append(s.Lines, PadRight(n, 18)+PadLeft(IC(a.N), 7)+PadLeft(sh(a.Same), 11)+PadLeft(sh(a.Plus1), 7)+PadLeft(sh(a.Later), 7)+PadLeft(IC(a.Unseen), 10)+" "+PadLeft(m5, 7)+" "+PadLeft(m9, 6)+
			PadLeft(IC(a.Retry), 9)+PadLeft(SolS(a.Pnl), 11)+PadLeft("("+IC(a.PnlN)+")", 7))
		o := (&JObj{}).Set("arm", n).Set("n", a.N).Set("same_slot", a.Same).Set("plus1", a.Plus1).Set("later", a.Later).Set("not_seen", a.Unseen).Set("retry", a.Retry).Set("realized", a.Pnl).Set("realized_n", a.PnlN)
		if ok5 {
			o.Set("ms_p50", PyFloat(round6(p50))).Set("ms_p90", PyFloat(round6(p90)))
		}
		rows = append(rows, o)
	}
	s.JSON.Set("arms", rows)
	s.Lines = append(s.Lines, "which lane landed a sell cannot be known: one signature goes to every sell lane and carries every lane's tip")
	return s
}
