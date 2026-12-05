package core

// dip64 (engine 12-05, dipmon-go-64): the MH2 block (the reactive Mayhem arm MH2-R). A run without MH2's lines / records (every dip63
// run) has no block and its snapshot / JSON exactly as before.
//
// MH2 (src/mh2.rs the rule, src/bin/snipe_engine/mh2arm.rs the engine side, mh2ctl.rs the keys):
//   the state         mh2_status (every status tick: the engine's own cumulative counters; the newest one wins) and run_end.mh2
//   the start         mh2_start {mode, keys, can_send, guard, mh2_only}; mh2_recipe {ok, sp, lanes, cost_fill, cost_nofill} / {ok: false, err}
//   budgets           mh2_budget {budget, what, mode, facts} and the "MH2 BUDGET REACHED" line
//   alerts            mh2_unsold {mint, why, tokens, sol_in, failed_sells} and the "MH2 GRADUATED/UNSOLD" line
//   the lane probe    mh2_lane_probe_start / _end {why, sent, landed, fees, cells: [{lane, cu_price, sent, landed, same_slot_share, ...}]}
//   lines consumed    "MH2 status:", "MH2 FILL / EXIT / POSITION / SEND RECIPE / PRELOAD / LANE PROBE", "DIP64 MH2-R", "=== DIP  MH2 status"
//   the keys          presend_live_ledger_mode dip64 (the generic D.ctl / changes: CONTROL STATE)
// MH2's real money is the wallet ledger's (wallet deltas of its own transactions); its paper rows are never part of the run total.

import (
	"encoding/json"
	"sort"
	"strings"
)

type d64Acc struct {
	seen     bool
	st       map[string]any // the newest mh2_status / run_end.mh2
	stMin    int
	start    map[string]any
	recipe   string
	recipeOK bool
	trips    []string
	unsold   []string
	lpStart  map[string]any
	lpEnd    map[string]any
	events   []string
	// between two status ticks: what the event records say
	fills, positions int64
	net              float64
	statusLine       string
}

func (D *D52Acc) d64a() *d64Acc {
	if D.d64 == nil {
		D.d64 = &d64Acc{}
	}
	return D.d64
}

// any64: the run has an MH2 line / record (an --mh2-only run has nothing else).
func (D *D52Acc) any64() bool { return D != nil && D.d64 != nil && D.d64.seen }

// d64Line: the dip64 lines (true: consumed).
func (D *D52Acc) d64Line(st string, min int) bool {
	if D == nil || len(st) < 4 {
		return false
	}
	switch {
	case strings.HasPrefix(st, "MH2 status: "):
		A := D.d64a()
		A.seen = true
		A.statusLine = strings.TrimPrefix(st, "MH2 status: ")
		return true
	case strings.HasPrefix(st, "MH2 BUDGET REACHED"):
		A := D.d64a()
		A.seen = true
		d63Event(&A.events, min, st)
		return true
	case strings.HasPrefix(st, "MH2 GRADUATED/UNSOLD"):
		A := D.d64a()
		A.seen = true
		d63Event(&A.events, min, st)
		return true
	case strings.HasPrefix(st, "MH2 LANE PROBE"), strings.HasPrefix(st, "MH2 SEND RECIPE"), strings.HasPrefix(st, "MH2 PRELOAD"):
		A := D.d64a()
		A.seen = true
		if strings.Contains(st, "REFUSED") || strings.Contains(st, "NOT loaded") || strings.Contains(st, "NONE (") || strings.Contains(st, "IMPOSSIBLE") {
			d63Event(&A.events, min, st)
		}
		return true
	case strings.HasPrefix(st, "MH2 FILL "), strings.HasPrefix(st, "MH2 EXIT "), strings.HasPrefix(st, "MH2 POSITION "), strings.HasPrefix(st, "MH2 copy refused"),
		strings.HasPrefix(st, "DIP64 MH2-R"), strings.HasPrefix(st, "MH2-ONLY "), strings.HasPrefix(st, "=== MH2-ONLY"), strings.HasPrefix(st, "=== DIP  MH2 status"):
		D.d64a().seen = true
		return true
	}
	return false
}

// d64Feed: the mh2_* records (true: consumed).
func (D *D52Acc) d64Feed(ev, line []byte) bool {
	if len(ev) < 4 || ev[0] != 'm' || string(ev[:4]) != "mh2_" {
		return false
	}
	A := D.d64a()
	A.seen = true
	switch string(ev) {
	case "mh2_status", "mh2_start", "mh2_recipe", "mh2_budget", "mh2_unsold", "mh2_lane_probe_start", "mh2_lane_probe_end", "mh2_position":
	case "mh2_fill":
		A.fills++
		return true
	default:
		return true
	}
	var o map[string]any
	if json.Unmarshal(line, &o) != nil {
		D.bad++
		return true
	}
	s := func(k string) string { x, _ := o[k].(string); return x }
	switch string(ev) {
	case "mh2_status":
		A.st = o
		A.fills, A.positions, A.net = 0, 0, 0
	case "mh2_start":
		A.start = o
	case "mh2_recipe":
		if ok, _ := o["ok"].(bool); ok {
			var ls []string
			if a, _ := o["lanes"].([]any); a != nil {
				for _, x := range a {
					m := mapOf(x)
					l, _ := m["lane"].(string)
					if t, ok := numOf(m["tip"]); ok {
						l += " (tip " + IC(int64(t)) + ")"
					}
					ls = append(ls, l)
				}
			}
			cl, _ := numOf(o["cu_limit"])
			cp, _ := numOf(o["cu_price"])
			cf, _ := numOf(o["cost_fill"])
			cn, _ := numOf(o["cost_nofill"])
			A.recipe = "profile " + s("sp") + ": " + Itoa(int64(len(ls))) + " copies on " + strings.Join(ls, " + ") + ", CU " + IC(int64(cl)) + " x " + IC(int64(cp)) +
				"; paper costs: filled trip " + F(cf/LAM, 6) + ", no fill " + F(cn/LAM, 6) + " SOL"
			A.recipeOK = true
		} else {
			A.recipe = "NONE (" + s("err") + "): nothing can fire until mh2_send names a reactive profile"
			A.recipeOK = false
		}
	case "mh2_budget":
		A.trips = append(A.trips, s("budget")+": "+s("what"))
		if len(A.trips) > 6 {
			A.trips = A.trips[len(A.trips)-6:]
		}
	case "mh2_unsold":
		si, _ := numOf(o["sol_in"])
		A.unsold = append(A.unsold, s("why")+" "+s("mint")+" (bought for "+F(si/LAM, 4)+" SOL): bag left, sell by hand")
		if len(A.unsold) > 8 {
			A.unsold = A.unsold[len(A.unsold)-8:]
		}
	case "mh2_lane_probe_start":
		if ok, _ := o["ok"].(bool); ok {
			A.lpStart, A.lpEnd = o, nil
		}
	case "mh2_lane_probe_end":
		A.lpEnd = o
	case "mh2_position":
		A.positions++
		if n, ok := numOf(o["net"]); ok {
			A.net += n
		}
	}
	return true
}

// d64End: run_end.mh2 (the engine's last status).
func (D *D52Acc) d64End(o map[string]any) {
	m := mapOf(o["mh2"])
	if m == nil {
		return
	}
	A := D.d64a()
	A.seen = true
	A.st = m
	A.fills, A.positions, A.net = 0, 0, 0
}

func d64Num(m map[string]any, k string) float64 {
	x, _ := numOf(m[k])
	return x
}
func d64Int(m map[string]any, k string) int64 { return int64(d64Num(m, k)) }
func d64Sorted(m map[string]any) []string {
	ks := make([]string, 0, len(m))
	for k := range m {
		ks = append(ks, k)
	}
	sort.Strings(ks)
	return ks
}

var d64Hist = []string{"<=5", "<=10", "<=30", "<=60", "<=110", ">110", "next_slot"}

// secMH2: the MH2 block (nil: no dip64 line / record).
func (D *D52Acc) secMH2() *D43Section {
	if D == nil || D.d64 == nil || !D.d64.seen {
		return nil
	}
	A := D.d64
	s := &D43Section{Key: "mh2", Title: "MH2 (dip64: reactive Mayhem arm MH2-R; real net = WALLET DELTAS of its own transactions; paper rows never part of the run total)", JSON: &JObj{}, Tones: map[int]string{}}
	J := s.JSON
	sep := " " + G.Sep + " "
	st := A.st
	if st == nil {
		// before the first status tick: the start record, then the engine's own line
		mode := "?"
		if A.start != nil {
			mode, _ = A.start["mode"].(string)
		}
		s.Lines = append(s.Lines, "mode "+strings.ToUpper(orQ(mode))+sep+"no status yet")
		if A.recipe != "" {
			s.Lines = append(s.Lines, "send: "+A.recipe)
		}
		if A.statusLine != "" {
			s.Lines = append(s.Lines, A.statusLine)
		}
		for _, e := range A.events {
			s.Tones[len(s.Lines)] = "warn"
			s.Lines = append(s.Lines, "  "+e)
		}
		J.Set("mode", optStr(mode)).Set("status", nil)
		return s
	}
	mode, _ := st["mode"].(string)
	head := "mode " + strings.ToUpper(orQ(mode))
	if h, _ := st["held"].(bool); h && mode != "probe" && mode != "live" {
		head += " (probe/live HELD: write \"log\", then \"probe\" / \"live\")"
		s.Tones[len(s.Lines)] = "warn"
	}
	if l, _ := st["latch"].(string); l != "" {
		head += sep + "BUDGET REACHED: " + l
		s.Tones[len(s.Lines)] = "warn"
	}
	if sp, _ := st["send"].(string); sp != "" {
		head += sep + "send profile " + sp
	} else {
		head += sep + "send profile none"
	}
	if o, _ := st["mh2_only"].(bool); o {
		head += sep + "MH2-ONLY run (every other arm's sending off in code)"
	}
	head += sep + "Mayhem books " + IC(d64Int(st, "books"))
	s.Lines = append(s.Lines, head)
	if A.recipe != "" {
		if !A.recipeOK && (mode == "probe" || mode == "live") {
			s.Tones[len(s.Lines)] = "warn"
		}
		s.Lines = append(s.Lines, "send: "+A.recipe)
	}
	trig, pass, would := d64Int(st, "triggers"), d64Int(st, "pass"), d64Int(st, "would_fire")
	s.Lines = append(s.Lines, "agent sells seen before execution "+IC(d64Int(st, "sells_seen"))+sep+"triggers "+IC(trig)+sep+"pass "+IC(pass)+sep+"would-fire "+IC(would)+
		sep+"triggers NOT seen before execution "+IC(d64Int(st, "exec_only")))
	fires, copies, landed, fills := d64Int(st, "fires"), d64Int(st, "copies"), d64Int(st, "landed"), d64Int(st, "fills")+A.fills
	s.Lines = append(s.Lines, "fires "+IC(fires)+sep+"copies "+IC(copies)+sep+"landed "+IC(landed)+sep+"fills "+IC(fills)+sep+"not seen "+IC(d64Int(st, "unseen"))+", dropped "+IC(d64Int(st, "dropped")))
	// landing
	hist := mapOf(st["hist"])
	fh := mapOf(st["fill_hist"])
	cum := func(h map[string]any, upto int) int64 {
		var n int64
		for i := 0; i <= upto; i++ {
			n += d64Int(h, d64Hist[i])
		}
		return n
	}
	share := func(n, d int64) string {
		if d == 0 {
			return G.Dash
		}
		return F(100*float64(n)/float64(d), 0) + "%"
	}
	same := d64Int(st, "same_slot")
	med := G.Dash
	if m, ok := numOf(st["tx_behind_median"]); ok {
		med = IC(int64(m))
	}
	s.Lines = append(s.Lines, "landing (copies landed): same slot "+share(same, landed)+sep+"tx behind median "+med+sep+"<=30 "+share(cum(hist, 2), landed)+", <=60 "+share(cum(hist, 3), landed)+
		", <=110 "+share(cum(hist, 4), landed)+sep+"next slot "+share(d64Int(hist, "next_slot"), landed))
	hl, fl := "  copies", "  fills "
	for _, k := range d64Hist {
		hl += "  " + k + " " + IC(d64Int(hist, k))
		fl += "  " + k + " " + IC(d64Int(fh, k))
	}
	s.Lines = append(s.Lines, hl, fl)
	// per lane
	if pl := mapOf(st["per_lane"]); len(pl) > 0 {
		for _, k := range d64Sorted(pl) {
			m := mapOf(pl[k])
			s.Lines = append(s.Lines, "  lane "+k+": landed "+IC(d64Int(m, "landed"))+", fills "+IC(d64Int(m, "fills"))+", failed "+IC(d64Int(m, "failed"))+", not seen "+IC(d64Int(m, "not_seen")))
		}
	}
	// paper
	pp := mapOf(st["paper"])
	pl := "paper (" + IC(d64Int(pp, "n")) + " windows; SOL per row, costs in):"
	pj := []any{}
	if rows, _ := pp["rows"].([]any); rows != nil {
		for _, x := range rows {
			m := mapOf(x)
			r := d64Int(m, "row")
			name := Itoa(r)
			if r < 0 {
				name = "next"
			}
			pl += "  " + name + " " + FS(d64Num(m, "pnl"), 4) + " (" + IC(d64Int(m, "fills")) + " fills)"
			pj = append(pj, (&JObj{}).Set("row", r).Set("fills", d64Int(m, "fills")).Set("pnl", d64Num(m, "pnl")))
		}
	}
	s.Lines = append(s.Lines, pl)
	// the real net: wallet deltas
	dayNet, runNet := d64Int(st, "wallet_day_net"), d64Int(st, "wallet_run_net")
	posNet := d64Int(st, "positions_net") + int64(A.net)
	closed := d64Int(st, "closed") + A.positions
	if runNet < 0 {
		s.Tones[len(s.Lines)] = "neg"
	} else if runNet > 0 {
		s.Tones[len(s.Lines)] = "pos"
	}
	s.Lines = append(s.Lines, "REAL NET (wallet deltas): day "+Sol(dayNet, true, 6, true)+" SOL"+sep+"run "+Sol(runNet, true, 6, true)+" SOL"+sep+"positions "+Sol(posNet, true, 6, true)+" over "+IC(closed)+
		" ("+IC(d64Int(st, "wins"))+" wins)"+sep+"open cost "+Sol(d64Int(st, "open_cost"), true, 6, false)+" SOL")
	if wd := mapOf(st["wallet_day"]); wd != nil {
		s.Lines = append(s.Lines, "  day: buys "+Sol(d64Int(wd, "buys"), true, 6, true)+", sells "+Sol(d64Int(wd, "sells"), true, 6, true)+", closes "+Sol(d64Int(wd, "closes"), true, 6, true)+
			", failed copies "+Sol(d64Int(wd, "failed_tries"), true, 6, true)+", failed sells "+Sol(d64Int(wd, "failed_sells"), true, 6, true)+", lane probes "+Sol(d64Int(wd, "lane_probes"), true, 6, true))
	}
	// budgets
	b := mapOf(st["budgets"])
	bl := "budgets: fills " + IC(d64Int(b, "fills")) + "/" + IC(d64Int(b, "max_fills")) + sep + "loss today " + Sol(d64Int(b, "loss_day"), true, 4, false) + "/" + Sol(d64Int(b, "loss_cap_day"), true, 4, false) + " SOL" +
		sep + "failed fees today " + Sol(d64Int(b, "failed_fees_day"), true, 4, false) + "/" + Sol(d64Int(b, "fee_cap_day"), true, 4, false) + " SOL"
	if mode == "probe" {
		bl += sep + "probe fees " + Sol(d64Int(b, "probe_fees"), true, 4, false) + "/" + Sol(d64Int(b, "probe_fee_cap"), true, 4, false) + " SOL"
	}
	bl += sep + IC(d64Int(b, "sell_fail_max")) + " failed sells per position" + sep + "trips " + IC(d64Int(st, "trips"))
	s.Lines = append(s.Lines, bl)
	for _, t := range A.trips {
		s.Tones[len(s.Lines)] = "warn"
		s.Lines = append(s.Lines, "  BUDGET REACHED "+t)
	}
	// positions
	ol := "open positions " + IC(d64Int(st, "open")) + "/" + IC(d64Int(st, "max_pos")) + sep + "fires in flight " + IC(d64Int(st, "in_flight")) + sep + "paper windows open " + IC(d64Int(st, "open_paper"))
	s.Lines = append(s.Lines, ol)
	if lst, _ := st["open_list"].([]any); len(lst) > 0 {
		for i, x := range lst {
			if i >= 12 {
				break
			}
			m := mapOf(x)
			mint, _ := m["mint"].(string)
			l := "  " + mint + " " + Sol(d64Int(m, "sol_in"), true, 4, false) + " SOL, filled slot " + Itoa(d64Int(m, "fill_slot"))
			if e, _ := m["exit"].(string); e != "" {
				l += ", exit " + e
			}
			if bg, _ := m["bg"].(bool); bg {
				l += ", SELL NOT CONFIRMED: background retry"
				s.Tones[len(s.Lines)] = "warn"
			}
			s.Lines = append(s.Lines, l)
		}
	}
	// the reserve guard, graduated / unsold
	grad, uns := d64Int(st, "graduated"), d64Int(st, "unsold")
	if grad+uns > 0 {
		s.Tones[len(s.Lines)] = "neg"
	}
	s.Lines = append(s.Lines, "reserve guard "+F(d64Num(st, "reserve_min"), 2)+": skips "+IC(d64Int(st, "reserve_skips"))+", exits "+IC(d64Int(st, "reserve_exits"))+sep+"graduated "+IC(grad)+sep+"unsold "+IC(uns))
	for _, u := range A.unsold {
		s.Tones[len(s.Lines)] = "neg"
		s.Lines = append(s.Lines, "  GRADUATED/UNSOLD "+u)
	}
	// why not
	if sk := mapOf(st["skips"]); len(sk) > 0 {
		l := "not fired:"
		for _, k := range d64Sorted(sk) {
			l += " " + k + " " + IC(d64Int(sk, k))
		}
		s.Lines = append(s.Lines, l)
	}
	if ns := mapOf(st["not_sent"]); len(ns) > 0 {
		l := "NOT SENT:"
		for _, k := range d64Sorted(ns) {
			l += " " + k + " " + IC(d64Int(ns, k))
		}
		s.Tones[len(s.Lines)] = "warn"
		s.Lines = append(s.Lines, l)
	}
	if ex := mapOf(st["exits"]); len(ex) > 0 {
		l := "exits:"
		for _, k := range d64Sorted(ex) {
			l += " " + k + " " + IC(d64Int(ex, k))
		}
		s.Lines = append(s.Lines, l)
	}
	// the lane probe
	lp := mapOf(st["lane_probe"])
	var cells []any
	if run, _ := lp["running"].(bool); run {
		s.Lines = append(s.Lines, "LANE PROBE running: sent "+IC(d64Int(lp, "sent"))+"/"+IC(d64Int(lp, "of"))+sep+"landed "+IC(d64Int(lp, "landed"))+sep+"fees "+Sol(d64Int(lp, "fees"), true, 4, false)+"/"+
			Sol(d64Int(lp, "fee_cap"), true, 4, false)+" SOL")
		cells, _ = lp["cells"].([]any)
	} else if A.lpEnd != nil {
		why, _ := A.lpEnd["why"].(string)
		s.Lines = append(s.Lines, "LANE PROBE ended ("+why+"): sent "+IC(d64Int(A.lpEnd, "sent"))+sep+"landed "+IC(d64Int(A.lpEnd, "landed"))+sep+"fees "+Sol(d64Int(A.lpEnd, "fees"), true, 6, false)+" SOL")
		cells, _ = A.lpEnd["cells"].([]any)
	}
	for _, x := range cells {
		m := mapOf(x)
		lane, _ := m["lane"].(string)
		l := "  " + lane + " @ " + IC(d64Int(m, "cu_price")) + ": sent " + IC(d64Int(m, "sent")) + ", landed " + IC(d64Int(m, "landed"))
		if v, ok := numOf(m["same_slot_share"]); ok {
			l += ", same slot " + F(100*v, 0) + "%"
		}
		if v, ok := numOf(m["tx_behind_p50"]); ok {
			l += ", tx behind p50 " + IC(int64(v))
		}
		if v, ok := numOf(m["ms_p50"]); ok {
			l += ", send-to-seen p50 " + F(v, 0) + " ms"
		}
		s.Pre = append(s.Pre, len(s.Lines))
		s.Lines = append(s.Lines, l)
	}
	for _, e := range A.events {
		s.Tones[len(s.Lines)] = "warn"
		s.Lines = append(s.Lines, "  "+e)
	}
	J.Set("mode", optStr(mode)).Set("held", st["held"]).Set("latch", st["latch"]).Set("send", st["send"]).Set("mh2_only", st["mh2_only"]).
		Set("triggers", trig).Set("pass", pass).Set("would_fire", would).Set("exec_only", d64Int(st, "exec_only")).
		Set("fires", fires).Set("copies", copies).Set("landed", landed).Set("fills", fills).Set("same_slot", same).Set("tx_behind_median", st["tx_behind_median"]).
		Set("hist", st["hist"]).Set("fill_hist", st["fill_hist"]).Set("paper", (&JObj{}).Set("n", d64Int(pp, "n")).Set("rows", pj)).
		Set("wallet_day_net", dayNet).Set("wallet_run_net", runNet).Set("positions_net", posNet).Set("closed", closed).Set("open_cost", d64Int(st, "open_cost")).
		Set("budgets", st["budgets"]).Set("trips", d64StrList(A.trips)).Set("open", d64Int(st, "open")).Set("max_pos", d64Int(st, "max_pos")).
		Set("reserve_skips", d64Int(st, "reserve_skips")).Set("reserve_exits", d64Int(st, "reserve_exits")).Set("graduated", grad).Set("unsold", uns).Set("unsold_list", d64StrList(A.unsold)).
		Set("lane_probe", st["lane_probe"])
	return s
}

func d64StrList(v []string) []any {
	out := make([]any, 0, len(v))
	for _, x := range v {
		out = append(out, x)
	}
	return out
}
