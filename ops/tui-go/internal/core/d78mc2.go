package core

// dip78 (engine ps78_mc2.rs, dipmon-go-70): the MC2 block = the E5-follow arm (it follows the E5 family's on-chain tries with their decoded
// gate t07). A run without an "mc2" key in its control file writes none of these records: no block, the snapshot / JSON exactly as before.
//
//   mc2_window       one per window {w, mint, mode, start same_slot | next_slot, first {slot, idx, typ}, tries, lo, hi, close, k, ks, size,
//                    wf {slot, idx, drop_pct, next {ret_first, ret_last}} | null (LOG: the would-fill), rival_buy, rival_first, gates, block,
//                    crowdexit, r1, overlap, not_armed, probe {sampled, w, sent, landed} | null, live {w, sent, lands, fill} | null}
//   mc2_probe        each probe landing {w, pw, res, fee, slot, idx, cross, ahead (the mint's trades between the crossing and us), next_slot,
//                    first us | source, gate {pass}, would_fill} | res "unseen"
//   mc2_probe_send   each probe sent (min_out u64::MAX);  mc2_overlap {other, side};  mc2_budget {budget, what};  mc2_fill;  mc2_realized
//                    {pnl, realized};  mc2_live_end {why, land};  mc2_status (every minute: mode, held, budget, counts, hist);  run_end.dip78_mc2
//   LIVE tries: presend_attempt kind "mc2"; presend_live_realized kind "mc2" (looked at, never consumed)
//   presend_live_ledger_mode {dip78: {mc2: {mc2: mode, mc2_*: ..}}}: flattened into D.ctl (ctlNested)

import (
	"bytes"
	"encoding/json"
	"fmt"
	"sort"
	"strings"
)

type d78mc2Acc struct {
	t0, t1                                  int64
	status, end                             map[string]any
	windows, sameSlot, wf, rivalB, rivalF   int64
	wfRet                                   float64
	closes, overlap, notArm, modes, block   map[string]int64
	pSent, pLanded, pUnseen, pFees, pNext   int64
	pBefore, pUs, pSrc, pWould, pImpossible int64
	pRes                                    map[string]int64
	pAhead                                  []int64
	tries, fills, lands                     int64
	solIn                                   int64
	realW                                   map[int64]bool
	real                                    d68Split
	liveEnds                                map[string]int64
	budget, budgetWhat                      string
	budgets                                 map[string]int64
}

var d78mc2Kind = []byte(`"kind":"mc2"`)

func (D *D52Acc) d78mc2a() *d78mc2Acc {
	if D.d78mc2 == nil {
		D.d78mc2 = &d78mc2Acc{closes: map[string]int64{}, overlap: map[string]int64{}, notArm: map[string]int64{}, modes: map[string]int64{}, block: map[string]int64{},
			pRes: map[string]int64{}, realW: map[int64]bool{}, liveEnds: map[string]int64{}, budgets: map[string]int64{}}
	}
	return D.d78mc2
}

// d78mc2Feed: the mc2_* records (consumed) and the MC2 kind's live tries / realized (looked at, never consumed).
func (D *D52Acc) d78mc2Feed(ev, line []byte) bool {
	own := len(ev) > 4 && string(ev[:4]) == "mc2_"
	switch {
	case own:
	case string(ev) == "presend_attempt" || string(ev) == "presend_live_realized":
		if !bytes.Contains(line, d78mc2Kind) {
			return false
		}
	default:
		return false
	}
	var o map[string]any
	if json.Unmarshal(line, &o) != nil {
		return own
	}
	A := D.d78mc2a()
	if x, ok := numOf(o["t"]); ok && x > 0 {
		t := int64(x)
		if A.t0 == 0 || t < A.t0 {
			A.t0 = t
		}
		if t > A.t1 {
			A.t1 = t
		}
	}
	i64 := func(m map[string]any, k string) int64 { x, _ := numOf(m[k]); return int64(x) }
	str := func(m map[string]any, k string) string { s, _ := m[k].(string); return s }
	switch string(ev) {
	case "mc2_status":
		A.status = o
	case "mc2_window":
		A.windows++
		if str(o, "start") == "same_slot" {
			A.sameSlot++
		}
		if c := str(o, "close"); c != "" {
			A.closes[c]++
		}
		if m := str(o, "mode"); m != "" {
			A.modes[m]++
		}
		if ov := str(o, "overlap"); ov != "" {
			A.overlap[ov]++
		}
		if na := str(o, "not_armed"); na != "" {
			A.notArm[na]++
		}
		if b, ok := o["block"].([]any); ok {
			for _, x := range b {
				if s, _ := x.(string); s != "" {
					A.block[s]++
				}
			}
		}
		if wf := mapOf(o["wf"]); wf != nil {
			A.wf++
			if r, ok := numOf(mapOf(wf["next"])["ret_last"]); ok {
				A.wfRet += r
			}
			if rf, ok := o["rival_first"].(bool); ok {
				A.rivalB++
				if rf {
					A.rivalF++
				}
			}
		}
	case "mc2_probe_send":
		A.pSent++
	case "mc2_probe":
		r := str(o, "res")
		A.pRes[orQ(r)]++
		if r == "unseen" {
			A.pUnseen++
			break
		}
		A.pLanded++
		A.pFees += i64(o, "fee")
		if a, ok := numOf(o["ahead"]); ok {
			A.pAhead = append(A.pAhead, int64(a))
			if ns, _ := o["next_slot"].(bool); ns {
				A.pNext++
			}
		}
		if b, _ := o["before_cross"].(bool); b {
			A.pBefore++
		}
		switch str(o, "first") {
		case "us":
			A.pUs++
		case "source":
			A.pSrc++
		}
		if w, _ := o["would_fill"].(bool); w {
			A.pWould++
		}
	case "mc2_probe_filled":
		A.pImpossible++
	case "mc2_overlap":
		A.overlap[str(o, "side")+":"+str(o, "other")]++
	case "mc2_fill":
		A.fills++
		A.solIn += i64(o, "sol_in")
		if w, ok := numOf(o["lw"]); ok {
			A.realW[int64(w)] = true
		}
	case "mc2_live_end":
		if y := str(o, "why"); y != "" {
			A.liveEnds[y]++
		}
	case "mc2_budget":
		A.budget, A.budgetWhat = str(o, "budget"), str(o, "what")
		A.budgets[A.budget]++
	case "presend_attempt":
		A.tries++
		return false
	case "presend_live_realized":
		p, ok := numOf(o["pnl"])
		if !ok {
			return false
		}
		A.real.add(int64(p))
		return false
	}
	return own
}

// d78mc2End: run_end.dip78_mc2 (the engine's totals).
func (D *D52Acc) d78mc2End(o map[string]any) {
	for _, src := range []map[string]any{o, mapOf(o["presend_live"])} {
		if m := mapOf(src["dip78_mc2"]); m != nil {
			D.d78mc2a().end = m
		}
	}
}

// d78Pct: the q-quantile of v ("-" when empty).
func d78Pct(v []int64, q float64) string {
	if len(v) == 0 {
		return "-"
	}
	s := append([]int64(nil), v...)
	sort.Slice(s, func(i, j int) bool { return s[i] < s[j] })
	return IC(s[int(float64(len(s)-1)*q+0.5)])
}

// secD78MC2: the MC2 block (nil: no mc2 record / field / key in the file).
func (D *D52Acc) secD78MC2() *D43Section {
	A := D.d78mc2
	_, keyed := D.ctl["mc2"]
	if A == nil && !keyed {
		return nil
	}
	if A == nil {
		A = (&D52Acc{}).d78mc2a()
	}
	s := &D43Section{Key: "d78mc2", Title: "MC2 (dip78: E5-follow: the E5 family's on-chain tries open a window, our tries copy their decoded gate t07: S - V >= 2.0 SOL and >= 4.08 % of S, V 31.5..90)",
		JSON: &JObj{}, Tones: map[int]string{}}
	J := s.JSON
	sep := " " + G.Sep + " "
	st := A.status
	cnt := mapOf(st["counts"])
	if cnt == nil {
		cnt = mapOf(A.end["counts"])
	}
	keys := mapOf(st["keys"])
	if keys == nil {
		keys = mapOf(A.end["keys"])
	}
	key := func(k, def string) string {
		if v, ok := keys[k]; ok && v != nil {
			b, _ := json.Marshal(v)
			return strings.Trim(string(b), `"`)
		}
		if c, ok := D.ctl[k]; ok && c.Val != "" {
			return c.Val
		}
		return def
	}
	// the mode: the newer of the control file's and the engine's minute status (a budget / a hold is the status's), run_end last
	mode, mt := "off", int64(0)
	if c, ok := D.ctl["mc2"]; ok && c.Val != "" {
		mode, mt = c.Val, c.T
	}
	if m, ok := st["mode"].(string); ok && m != "" {
		if x, _ := numOf(st["t"]); int64(x) >= mt {
			mode = m
		}
	}
	if m, ok := A.end["mode"].(string); ok && m != "" {
		mode = m
	}
	l := "MC2 " + upper(mode)
	held, _ := st["held"].(bool)
	if h, ok := A.end["held"].(bool); ok {
		held = h
	}
	budget := A.budget
	if b, _ := st["budget"].(string); b != "" {
		budget = b
	}
	if held && mode == "log" && budget == "" {
		l += " (probe / live HELD at log: write \"log\", then \"probe\" / \"live\")"
	}
	if budget != "" {
		l += " BUDGET " + budget
		if A.budgetWhat != "" {
			l += " (" + A.budgetWhat + ")"
		}
		l += ": back to LOG"
		s.Tones[len(s.Lines)] = "warn"
	}
	tries := int64(d68Num(cnt["tries"]))
	l += sep + "source tries " + IC(tries)
	if a, ok := numOf(cnt["any_signer"]); ok && a > 0 {
		l += " (unknown signers " + IC(int64(a)) + ")"
	}
	l += fmt.Sprintf(" (late %s, not followed %s, young %s, old %s, vSOL out %s, cooldown %s)", IC(int64(d68Num(cnt["late"]))), IC(int64(d68Num(cnt["not_followed"]))),
		IC(int64(d68Num(cnt["young"]))), IC(int64(d68Num(cnt["old"]))), IC(int64(d68Num(cnt["vsol_out"]))), IC(int64(d68Num(cnt["cooldown"]))))
	if tries == 0 && mode != "off" && A.t1-A.t0 > 600e9 {
		l += " | NO SOURCE TRY SEEN: check the feed delivers their txs"
		s.Tones[len(s.Lines)] = "warn"
	}
	s.Lines = append(s.Lines, l)
	// LOG: the windows
	hours := float64(A.t1-A.t0) / 3.6e12
	perDay := 0.0
	if hours > 0.5 {
		perDay = float64(A.windows) / hours * 24
	}
	l = "  LOG: windows " + IC(A.windows)
	if perDay > 0 {
		l += fmt.Sprintf(" (%.0f / day over %.1f h)", perDay, hours)
	}
	l += ", same-slot start " + IC(A.sameSlot)
	if o, ok := numOf(cnt["open"]); ok {
		l += ", open " + IC(int64(o))
	}
	if len(A.closes) > 0 {
		l += sep + "closes " + flatCounts(A.closes)
	}
	mean := 0.0
	if A.wf > 0 {
		mean = A.wfRet / float64(A.wf) * 100
	}
	l += sep + fmt.Sprintf("would-fills %s (one slot later at %s SOL: mean %+.2f%%)", IC(A.wf), key("mc2_size", "0.25"), mean)
	share := "-"
	if A.rivalB > 0 {
		share = fmt.Sprintf("%.0f%%", 100*float64(A.rivalF)/float64(A.rivalB))
	}
	l += sep + "the source first in " + IC(A.rivalF) + " of " + IC(A.rivalB) + " (" + share + "; us first " + IC(A.rivalB-A.rivalF) + ")"
	if r, ok := numOf(cnt["r1_windows"]); ok {
		l += sep + "R1 (early) before " + IC(int64(r)) + " windows"
	}
	s.Lines = append(s.Lines, l)
	if len(A.overlap) > 0 || len(A.notArm) > 0 || len(A.block) > 0 {
		l = "  overlap / not armed:"
		if len(A.overlap) > 0 {
			l += " overlap " + flatCounts(A.overlap)
		}
		if len(A.notArm) > 0 {
			l += sep + "not armed " + flatCounts(A.notArm)
		}
		if len(A.block) > 0 {
			l += sep + "blocked by mc2_filters_live " + flatCounts(A.block)
		}
		s.Lines = append(s.Lines, l)
	}
	// PROBE
	pc := mapOf(cnt["probe"])
	if A.pSent > 0 || A.pLanded > 0 || mode == "probe" || d68Num(pc["windows"]) > 0 {
		next := "-"
		if len(A.pAhead) > 0 {
			next = fmt.Sprintf("%.0f%%", 100*float64(A.pNext)/float64(len(A.pAhead)))
		}
		l = fmt.Sprintf("  PROBE: windows %s, probes sent %s, landed %s, unseen %s", IC(int64(d68Num(pc["windows"]))), IC(A.pSent), IC(A.pLanded), IC(A.pUnseen))
		l += sep + "trades ahead of us after the crossing p25 / p50 / p75 " + d78Pct(A.pAhead, 0.25) + " / " + d78Pct(A.pAhead, 0.5) + " / " + d78Pct(A.pAhead, 0.75) + " (n " + IC(int64(len(A.pAhead))) + ")"
		l += ", next slot " + next + ", before the crossing " + IC(A.pBefore)
		l += sep + "first us " + IC(A.pUs) + " / source " + IC(A.pSrc) + sep + "would-fill at our landing " + IC(A.pWould)
		l += sep + "probe fees " + F(float64(A.pFees)/LAM, 4) + " / " + key("mc2_probe_fee_cap", "0.3") + " SOL"
		if A.pImpossible > 0 {
			l += " | PROBE FILLED " + IC(A.pImpossible) + " (impossible: check)"
			s.Tones[len(s.Lines)] = "warn"
		}
		s.Lines = append(s.Lines, l)
		if len(A.pRes) > 0 {
			s.Lines = append(s.Lines, "    landings "+flatCounts(A.pRes))
		}
	}
	// LIVE
	lv := mapOf(cnt["live"])
	if A.tries > 0 || A.fills > 0 || mode == "live" || d68Num(lv["windows"]) > 0 {
		ff := int64(d68Num(lv["fee_failed"]))
		net := A.real.sum - ff
		l = fmt.Sprintf("  LIVE: windows %s, tries %s, fills %s, wins %s", IC(int64(d68Num(lv["windows"]))), IC(A.tries), IC(A.fills), IC(A.real.nWin))
		l += sep + "REALIZED " + SolS(A.real.sum) + " (" + IC(A.real.n) + ")" + sep + "try bill " + F(float64(ff)/LAM, 4) + " SOL" + sep + "NET " + SolS(net)
		if len(A.liveEnds) > 0 {
			l += sep + "ends " + flatCounts(A.liveEnds)
		}
		if A.real.n >= 150 && A.real.sum < 0 {
			s.Tones[len(s.Lines)] = "warn"
			l += " | STOP RULE (150 fills, mean < 0)"
		}
		s.Lines = append(s.Lines, l)
		l = "  budgets: fills " + IC(A.fills) + " / " + key("mc2_max_fills", "150") + sep + "failed-try fees (24 h) " + F(d68Num(lv["fee_24h"])/LAM, 4) + " / " + key("mc2_fee_cap", "0.1") + " SOL" +
			sep + "realized " + SolS(A.real.sum) + " vs loss cap " + key("mc2_loss_cap", "0.15") + " SOL" + sep + "size " + key("mc2_size", "0.25") + " SOL, exit " + key("mc2_exit", "1") +
			" slot(s), <= " + key("mc2_max_open", "2") + " open"
		s.Lines = append(s.Lines, l)
	}
	// sending: the plan and the caps (probe / live)
	if A.pSent > 0 || A.tries > 0 || mode == "probe" || mode == "live" {
		l = "  sending: " + key("mc2_tries_jito", "24") + " / " + key("mc2_tries_batched", "8") + " tries per slot (Jito-Agave / batched leaders), x" + key("mc2_tail_rate", "0.5") +
			" from window slot " + key("mc2_tail_from", "6") + ", <= " + key("mc2_max_tps", "30") + " / s, CU limit " + key("mc2_cu_limit", "95000")
		if rc := mapOf(cnt["rate_capped"]); len(rc) > 0 {
			var ps []string
			for _, k := range d68Keys(rc) {
				ps = append(ps, k+" "+IC(int64(d68Num(rc[k]))))
			}
			l += sep + "refused by the rate caps " + strings.Join(ps, ", ")
		}
		s.Lines = append(s.Lines, l)
	}
	// the mode changes (the engine's own history)
	if h, ok := st["hist"].([]any); ok && len(h) > 0 {
		var hs []string
		for _, x := range h[max(0, len(h)-5):] {
			if v, _ := x.(string); v != "" {
				hs = append(hs, v)
			}
		}
		s.Lines = append(s.Lines, "  changes: "+strings.Join(hs, " | "))
	}
	if len(A.budgets) > 0 {
		s.Lines = append(s.Lines, "  budgets hit: "+flatCounts(A.budgets))
	}
	if len(A.end) > 0 {
		s.Lines = append(s.Lines, "engine's run_end dip78_mc2: mode "+fmt.Sprint(A.end["mode"])+", budget "+fmt.Sprint(A.end["budget"])+", trips "+fmt.Sprint(A.end["trips"]))
	}
	J.Set("mode", mode).Set("held", held).Set("budget", optStr(budget)).Set("windows", A.windows).Set("per_day", perDay).Set("same_slot", A.sameSlot).Set("closes", A.closes).
		Set("would_fills", A.wf).Set("wf_ret_mean_pct", mean).Set("rival_bought", A.rivalB).Set("rival_first", A.rivalF).Set("overlap", A.overlap).Set("not_armed", A.notArm).
		Set("probe_sent", A.pSent).Set("probe_landed", A.pLanded).Set("probe_unseen", A.pUnseen).Set("probe_fees", A.pFees).Set("probe_ahead_p50", d78Pct(A.pAhead, 0.5)).
		Set("probe_next_slot", A.pNext).Set("probe_first_us", A.pUs).Set("probe_first_source", A.pSrc).Set("probe_would_fill", A.pWould).Set("live_tries", A.tries).Set("fills", A.fills).
		Set("sol_in", A.solIn).Set("realized", A.real.json()).Set("live_ends", A.liveEnds)
	return s
}
