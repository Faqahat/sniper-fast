package core

// dip62 (dipmon-go-62, 11-24): WF1 LIVE = the wallet-follow rule with a real trade path behind an interlock (ps62_wf1.rs). REAL
// MONEY: its tries, fills and results are in the run's own records (kind "wf1") as any kind's; this block adds what only WF1 has.
//
//   presend_live_wf1_live_start       the interlock's configuration (guard program, format, size, the failed try's fee, the paper's
//                                     break-even catch rate for them)
//   presend_live_wf1_arm              one per live window
//   presend_live_wf1_catch            ONE PER TRIGGER on an armed token seen while live: inside the band at +15 / +30, was our window
//                                     armed in that slot, was the wallet in a try we sent, the tries' results, did we fill, the paper
//   presend_live_wf1_cmp              one per filled window: our realized result next to the paper's on the same trigger
//   presend_live_wf1_budget           a budget took WF1 back to LOG
//   presend_live_wf1_lane_probe(_done) the lane probe (guard-only tries that can only fail): per try, per lane
//   run_end.presend_live.wf1_live     the engine's totals
//
// THE CATCH RATE (SPEC 9.7) = fills on in-band +30 triggers / in-band +30 triggers; the go-on line = the paper's break-even + 10
// points, over at least 300 such triggers.

import (
	"encoding/json"
	"sort"
	"strings"
)

type d62Lane struct{ sent, ackOK, refused, landed, other, unseen, fees, chainUnseen float64 }

type d62WF1 struct {
	hasStart                         bool
	format, guard                    string
	size, k, failFee, breakEven      float64
	perTry                           float64
	tries, list, notCarried          float64 // the split in use at the start
	activeTry                        bool
	arms                             int64
	trig, in15, in30                 float64
	cov30, carried30, fill30, fill15 float64
	fillOut                          float64
	res                              *OCounter // the tries' results in the triggers' slots
	cmpN                             int64
	cmpLive, cmpPaper                float64
	budgets                          *OCounter
	probe                            map[string]*d62Lane
	probeDone                        bool
	probeFmt                         string
	probeSeen                        []string
	probeStop                        bool
	probeLoaded                      float64
	end                              map[string]any
}

func newD62WF1() *d62WF1 {
	return &d62WF1{res: NewOCounter(), budgets: NewOCounter(), probe: map[string]*d62Lane{}}
}

// d62Feed: one WF1 LIVE record (true: consumed).
func (D *D52Acc) d62Feed(ev string, line []byte) bool {
	switch ev {
	case "presend_live_wf1_live_start", "presend_live_wf1_arm", "presend_live_wf1_catch", "presend_live_wf1_cmp", "presend_live_wf1_budget", "presend_live_wf1_lane_probe", "presend_live_wf1_lane_probe_done":
	case "presend_live_wf1_reload":
		return D.d62Reload(line)
	default:
		return false
	}
	var o map[string]any
	if json.Unmarshal(line, &o) != nil {
		D.bad++
		return true
	}
	if D.wf1l == nil {
		D.wf1l = newD62WF1()
	}
	w := D.wf1l
	n := func(m map[string]any, k string) float64 { x, _ := numOf(m[k]); return x }
	b := func(m map[string]any, k string) bool { x, _ := m[k].(bool); return x }
	switch ev {
	case "presend_live_wf1_live_start":
		w.hasStart = true
		c := mapOf(o["cfg"])
		w.format, _ = c["format"].(string)
		w.guard, _ = c["guard_program"].(string)
		w.perTry = n(c, "per_try")
		st := mapOf(c["start"])
		w.size, w.k = n(st, "wf1_size")*1e9, n(st, "wf1_k") // the size key is in SOL
		w.failFee, w.breakEven = n(o, "fail_fee"), n(o, "break_even_30")
		sp := mapOf(o["split"])
		w.tries, w.list, w.notCarried = n(sp, "tries"), n(sp, "list"), n(sp, "not_carried")
		w.activeTry = b(sp, "active_try")
	case "presend_live_wf1_arm":
		w.arms++
	case "presend_live_wf1_catch":
		if b(o, "open_pos") {
			return true
		}
		w.trig++
		filled := b(o, "filled")
		if b(o, "in15") {
			w.in15++
			if filled {
				w.fill15++
			}
		}
		if b(o, "in30") {
			w.in30++
			if o["window"] != nil {
				w.cov30++
			}
			if b(o, "carried") {
				w.carried30++
			}
			if filled {
				w.fill30++
			}
		} else if filled {
			w.fillOut++
		}
		if r := mapOf(o["results"]); r != nil {
			ks := make([]string, 0, len(r))
			for k := range r {
				ks = append(ks, k)
			}
			sort.Strings(ks)
			for _, k := range ks {
				w.res.Add(k, int64(n(r, k)))
			}
		}
	case "presend_live_wf1_cmp":
		if t := mapOf(o["trigger"]); t != nil {
			if rz, ok := numOf(o["realized"]); ok {
				w.cmpN++
				w.cmpLive += rz
				w.cmpPaper += n(t, "paper_scaled")
			}
		}
	case "presend_live_wf1_budget":
		if s, ok := o["budget"].(string); ok {
			w.budgets.Add(s, 1)
		}
	case "presend_live_wf1_lane_probe":
		name, _ := o["lane"].(string)
		l := w.probe[name]
		if l == nil {
			l = &d62Lane{}
			w.probe[name] = l
		}
		w.probeFmt, _ = o["format"].(string)
		switch what, _ := o["what"].(string); what {
		case "sent":
			l.sent++
		case "not_sent":
			l.refused++
		case "landed":
			if r, _ := o["res"].(string); r == "g1_no_holder" {
				l.landed++
			} else {
				l.other++
			}
			l.fees += n(o, "fee")
		case "unseen":
			l.unseen++
		case "unseen_but_on_chain":
			// the chain (RPC) has it, the engine's feeds never showed it: the engine is blind to its own transaction there
			l.unseen++
			l.chainUnseen++
		}
	case "presend_live_wf1_lane_probe_done":
		w.probeDone = true
		for name, v := range mapOf(o["lanes"]) {
			m := mapOf(v)
			w.probe[name] = &d62Lane{sent: n(m, "sent"), ackOK: n(m, "ack_ok"), refused: n(m, "refused"), landed: n(m, "landed_guard"), other: n(m, "landed_other"), unseen: n(m, "unseen"), fees: n(m, "fees"), chainUnseen: n(m, "on_chain_unseen")}
		}
		w.probeSeen = nil
		w.probeStop, _ = o["stop"].(bool)
		w.probeLoaded = n(o, "loaded_data_limit")
		if a, ok := o["lanes_seen"].([]any); ok {
			for _, x := range a {
				if z, ok := x.(string); ok {
					w.probeSeen = append(w.probeSeen, z)
				}
			}
		}
	}
	return true
}

// d62Reload: a list reload (LOG and LIVE): its line sits in the WF1 LOG block.
func (D *D52Acc) d62Reload(line []byte) bool {
	var o map[string]any
	if json.Unmarshal(line, &o) != nil {
		D.bad++
		return true
	}
	if D.wf1 == nil {
		D.wf1 = newD56WF1()
	}
	w := D.wf1
	n := func(k string) float64 { x, _ := numOf(o[k]); return x }
	if ok, _ := o["ok"].(bool); ok {
		w.reloads++
		w.listed = n("wallets")
		pkt, _ := o["built_pkt"].(string)
		w.reloadLast = "wallets on " + icf(n("wallets")) + ", new " + icf(n("new")) + ", dropped " + icf(n("dropped")) + ", built " + orQ(pkt)
		if D.wf1l != nil {
			sp := mapOf(o["split"])
			if sp != nil {
				x := func(k string) float64 { v, _ := numOf(sp[k]); return v }
				D.wf1l.tries, D.wf1l.list, D.wf1l.notCarried = x("tries"), x("list"), x("not_carried")
			}
		}
	} else {
		w.reloadsRefused++
		w.reloadErr, _ = o["err"].(string)
	}
	return true
}

// d62ReloadLine: the reload line of the WF1 LOG block ("" without a reload record).
func (w *d56WF1) d62ReloadLine() string {
	if w.reloads == 0 && w.reloadsRefused == 0 {
		return ""
	}
	l := "list reloads during the run: " + IC(w.reloads)
	if w.reloadLast != "" {
		l += " (newest: " + w.reloadLast + ")"
	}
	if w.reloadsRefused > 0 {
		l += " " + G.Sep + " REFUSED " + IC(w.reloadsRefused) + " (newest: " + w.reloadErr + "; the old list stayed)"
	}
	return l
}

// d62End: run_end's wf1_live object.
func (D *D52Acc) d62End(o map[string]any) {
	e := mapOf(o["wf1_live"])
	if e == nil {
		if pl := mapOf(o["presend_live"]); pl != nil {
			e = mapOf(pl["wf1_live"])
		}
	}
	if e == nil {
		return
	}
	if D.wf1l == nil {
		D.wf1l = newD62WF1()
	}
	D.wf1l.end = e
}

// secWF1Live: the WF1 LIVE block (nil: the run was not started with the interlock).
func (D *D52Acc) secWF1Live() *D43Section {
	w := D.wf1l
	if w == nil {
		return nil
	}
	s := &D43Section{Key: "wf1_live", Title: "WF1 LIVE (wallet follow behind the interlock: REAL tries, fills and results; kind \"wf1\" in the run's records)", JSON: &JObj{}, Tones: map[int]string{}}
	J := s.JSON
	sep := " " + G.Sep + " "
	mode := "log"
	if c, ok := D.ctl["wf1"]; ok && c.Val != "" {
		mode = c.Val
	}
	if m, ok := w.end["mode"].(string); ok && m != "" {
		mode = m
	}
	g := w.guard
	if len(g) > 8 {
		g = g[:8]
	}
	head := "REAL MONEY" + sep + "mode " + strings.ToUpper(mode) + sep + "format " + orQ(w.format) + " (" + icf(w.perTry) + " watched wallets per try)" + sep + "guard program " + orQ(g) + sep + "size " + Sol(int64(w.size), true, 3, false) +
		" SOL" + sep + icf(w.tries) + " tries per armed token-slot (" + icf(w.k) + " rank blocks, active-first try " + map[bool]string{true: "ON", false: "off"}[w.activeTry] + "; list " + icf(w.list) +
		", not carried " + icf(w.notCarried) + ")" + sep + "a failed try ~" + icf(w.failFee) + " lamports"
	if mode == "live" {
		s.Tones[0] = "warn"
	}
	s.Lines = append(s.Lines, head)
	l := "live windows armed " + IC(w.arms)
	if w.budgets.Len() > 0 {
		l += sep + "BACK TO LOG by a budget: " + counterKV(w.budgets)
		s.Tones[len(s.Lines)] = "warn"
	}
	s.Lines = append(s.Lines, l)
	// THE CATCH RATE
	be := w.breakEven * 100
	c30 := "n/a"
	if w.in30 > 0 {
		c30 = share1(w.fill30, w.in30)
	}
	verdict := IC(int64(w.in30)) + " of 300 triggers for the verdict"
	if w.in30 >= 300 {
		if w.fill30/w.in30*100 >= be+10 {
			verdict = "GATE PASS (>= break-even + 10 points over 300 triggers)"
		} else {
			verdict = "GATE FAIL (under break-even + 10 points over 300 triggers)"
		}
	}
	s.Tones[len(s.Lines)] = "acc"
	s.Lines = append(s.Lines, "CATCH RATE at +30: filled "+icf(w.fill30)+" of "+icf(w.in30)+" in-band triggers = "+c30+sep+"break-even "+pct0(be)+" [PAPER]"+sep+"go-on line "+pct0(be+10)+sep+verdict)
	s.Lines = append(s.Lines, "of those "+icf(w.in30)+": our window was armed in the slot "+icf(w.cov30)+sep+"the wallet was in a try we sent "+icf(w.carried30)+sep+"at +15: filled "+icf(w.fill15)+" of "+icf(w.in15)+
		sep+"triggers seen while live "+icf(w.trig)+sep+"fills on triggers outside the +30 band "+icf(w.fillOut))
	if w.res.Len() > 0 {
		s.Lines = append(s.Lines, "our tries in the triggers' slots, by result: "+counterKV(w.res)+"  (g1 = no watched wallet held T yet, g2 = after the last valid slot, g3 = we hold, g6 = curve under B, 6042 = curve above B x 1.135)")
	}
	s.Lines = append(s.Lines, "LIVE vs PAPER on the same triggers ("+IC(w.cmpN)+" filled, realized known): live "+SolS(int64(w.cmpLive))+sep+"paper "+SolS(int64(w.cmpPaper))+" (the nearest paper row's 0.5 SOL result scaled to our size)")
	J.Set("mode", mode).Set("format", w.format).Set("k", int64(w.k)).Set("tries", int64(w.tries)).Set("active_try", w.activeTry).Set("not_carried", int64(w.notCarried)).Set("arms", w.arms).Set("triggers", int64(w.trig)).Set("in15", int64(w.in15)).Set("in30", int64(w.in30)).Set("covered30", int64(w.cov30)).Set("carried30", int64(w.carried30)).
		Set("filled30", int64(w.fill30)).Set("filled15", int64(w.fill15)).Set("break_even_30", PyFloat(round6(w.breakEven))).Set("cmp_n", w.cmpN).Set("cmp_live", int64(w.cmpLive)).Set("cmp_paper", int64(w.cmpPaper))
	if e := w.end; e != nil {
		num := func(m map[string]any, k string) string {
			if x, ok := numOf(m[k]); ok {
				return icf(x)
			}
			return G.Dash
		}
		tr := mapOf(e["tries"])
		l := "engine's run_end: tries sent " + num(tr, "sent")
		if r := mapOf(tr["results"]); len(r) > 0 {
			ks := make([]string, 0, len(r))
			for k := range r {
				ks = append(ks, k)
			}
			sort.Strings(ks)
			ps := []string{}
			for _, k := range ks {
				ps = append(ps, k+" "+num(r, k))
			}
			l += " (" + strings.Join(ps, ", ") + ")"
		}
		ff, _ := numOf(e["fee_failed"])
		rz, _ := numOf(e["realized"])
		l += sep + "fills " + num(e, "fills") + sep + "failed-try fees " + SolS(-int64(ff)) + sep + "realized " + SolS(int64(rz)) + " over " + num(e, "realized_n")
		c := mapOf(e["catch"])
		if gt, ok := c["gate"].(string); ok {
			l += sep + "gate: " + gt
		}
		s.Lines = append(s.Lines, l)
	}
	if len(w.probe) > 0 {
		names := make([]string, 0, len(w.probe))
		for k := range w.probe {
			names = append(names, k)
		}
		sort.Strings(names)
		st := "running"
		if w.probeDone {
			st = "DONE"
		}
		s.Lines = append(s.Lines, "LANE PROBE "+st+" (format "+orQ(w.probeFmt)+"; guard-only tries that can only fail; LANDED = the ENGINE saw it land; live needs LANDED >= 1 in this run and uses only those lanes):")
		pj := &JObj{}
		for _, k := range names {
			p := w.probe[k]
			s.Pre = append(s.Pre, len(s.Lines))
			if p.landed == 0 && w.probeDone {
				s.Tones[len(s.Lines)] = "neg"
			}
			s.Lines = append(s.Lines, "  "+PadRight(k, 16)+"sent "+icf(p.sent)+sep+"ack ok "+icf(p.ackOK)+sep+"refused "+icf(p.refused)+sep+"LANDED "+icf(p.landed)+sep+"other result "+icf(p.other)+sep+"unseen "+icf(p.unseen)+" (ON CHAIN but not seen "+icf(p.chainUnseen)+")"+sep+"fees "+icf(p.fees)+" lamports")
			pj.Set(k, (&JObj{}).Set("sent", int64(p.sent)).Set("landed", int64(p.landed)).Set("unseen", int64(p.unseen)).Set("on_chain_unseen", int64(p.chainUnseen)).Set("refused", int64(p.refused)))
		}
		if w.probeDone {
			s.Pre = append(s.Pre, len(s.Lines))
			if w.probeStop {
				s.Tones[len(s.Lines)] = "neg"
				s.Lines = append(s.Lines, "  STOP: probe tries landed with ANOTHER result than guard error 1 (see other result; loaded-data limit "+icf(w.probeLoaded)+" B): do not go live")
				s.Pre = append(s.Pre, len(s.Lines))
			}
			if len(w.probeSeen) == 0 {
				s.Tones[len(s.Lines)] = "neg"
				s.Lines = append(s.Lines, "  THE ENGINE SAW NO PROBE TRY LAND: WF1 live is REFUSED in this run")
			} else {
				s.Lines = append(s.Lines, "  lanes the engine saw landing (WF1 live may use only these): "+strings.Join(w.probeSeen, ", "))
			}
			pj.Set("lanes_seen", strings.Join(w.probeSeen, ","))
		}
		J.Set("lane_probe", pj)
	}
	return s
}

func pct0(x float64) string { return icf(x) + "%" }
