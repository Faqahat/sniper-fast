package core

// dip66 (engine 12-07, dipmon-go-66): the MH3 block (MH3-O: buys right after ANOTHER wallet's hard single-trade dump of a Mayhem
// token). A run without MH3's lines / records (every dip64 run) has no block and its snapshot / JSON exactly as before.
//
// MH3 (src/mh3.rs the rule and paper, src/bin/snipe_engine/mh3arm.rs the engine side inside the MH2-R arm, mh3ctl.rs the keys):
//   the state         mh3_status (every status tick: the engine's cumulative counters; the newest wins) and run_end.mh3
//   the start         mh3_start {mode, keys, can_send, guard}; mh3_recipe {ok, sp, lanes, cost_fill, cost_nofill} / {ok: false, err}
//   landing           mh3_copy {res, tx_behind (behind the dump), same_slot, slots_after, buys_before}: counted here per copy
//   positions         mh3_position {net (wallet deltas), exit, result}: between two status ticks
//   paper             mh3_paper {rows (30 / 60 / 110 / next), exp {f, curve, net, cal}, act {res, paper_fill, r}}: the status carries the sums
//   budgets / alerts  mh3_budget, mh3_unsold and the "MH3 BUDGET REACHED" / "MH3 GRADUATED/UNSOLD" lines
//   lines consumed    "MH3 status:", "MH3 FILL / EXIT / POSITION / SEND RECIPE", "DIP66 MH3-O"
// MH3's real money is its own wallet ledger (wallet deltas of its own transactions); its paper is never part of the run total.

import (
	"encoding/json"
	"sort"
	"strings"
)

type d66Acc struct {
	seen       bool
	st         map[string]any
	start      map[string]any
	recipe     string
	recipeOK   bool
	trips      []string
	unsold     []string
	events     []string
	statusLine string
	// per copy (the whole run: the records)
	copies, landed, same, fills6042 int64
	behind                          []int64
	buysBefore                      int64
	res                             map[string]int64
	// per position (the whole run)
	positions, wins     int64
	net                 float64
	feesPos             float64 // the settled positions' buy fees + sell fees (landed OK or failed), lamports
	exits               map[string]int64
	sellLate, sellKnown int64
	// the actual landing's paper (the whole run): real fills, the paper at the actual landing
	actN, actFills, actPaperFills int64
	actPnl                        float64
}

func (D *D52Acc) d66a() *d66Acc {
	if D.d66 == nil {
		D.d66 = &d66Acc{res: map[string]int64{}, exits: map[string]int64{}}
	}
	return D.d66
}

func (D *D52Acc) any66() bool { return D != nil && D.d66 != nil && D.d66.seen }

// d66Line: the dip66 lines (true: consumed).
func (D *D52Acc) d66Line(st string, min int) bool {
	if D == nil || len(st) < 4 {
		return false
	}
	switch {
	case strings.HasPrefix(st, "MH3 status: "):
		A := D.d66a()
		A.seen = true
		A.statusLine = strings.TrimPrefix(st, "MH3 status: ")
		return true
	case strings.HasPrefix(st, "MH3 BUDGET REACHED"), strings.HasPrefix(st, "MH3 GRADUATED/UNSOLD"), strings.HasPrefix(st, "MH3 REST LEFT"):
		A := D.d66a()
		A.seen = true
		d63Event(&A.events, min, st)
		return true
	case strings.HasPrefix(st, "MH3 SEND RECIPE"):
		A := D.d66a()
		A.seen = true
		if strings.HasPrefix(st, "MH3 SEND RECIPE: NONE (") {
			d63Event(&A.events, min, st)
		}
		return true
	case strings.HasPrefix(st, "MH3 FILL "), strings.HasPrefix(st, "MH3 EXIT "), strings.HasPrefix(st, "MH3 POSITION "), strings.HasPrefix(st, "DIP66 MH3-O"):
		D.d66a().seen = true
		return true
	}
	return false
}

// d66Feed: the mh3_* records (true: consumed).
func (D *D52Acc) d66Feed(ev, line []byte) bool {
	if len(ev) < 4 || ev[0] != 'm' || string(ev[:4]) != "mh3_" {
		return false
	}
	A := D.d66a()
	A.seen = true
	switch string(ev) {
	case "mh3_status", "mh3_start", "mh3_recipe", "mh3_budget", "mh3_unsold", "mh3_position", "mh3_copy", "mh3_paper":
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
	case "mh3_status":
		A.st = o
	case "mh3_start":
		A.start = o
	case "mh3_recipe":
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
			dl, _ := numOf(o["deadline_slots"])
			cf, _ := numOf(o["cost_fill"])
			cn, _ := numOf(o["cost_nofill"])
			A.recipe = "profile " + s("sp") + ": " + Itoa(int64(len(ls))) + " copy(ies) on " + strings.Join(ls, " + ") + ", CU " + IC(int64(cl)) + " x " + IC(int64(cp)) + ", deadline dump + " + Itoa(int64(dl)) +
				"; paper costs: filled trip " + F(cf/LAM, 6) + ", no fill " + F(cn/LAM, 6) + " SOL"
			A.recipeOK = true
		} else {
			A.recipe = "NONE (" + s("err") + "): nothing can fire until mh3_send names a reactive profile"
			A.recipeOK = false
		}
	case "mh3_budget":
		A.trips = append(A.trips, s("budget")+": "+s("what"))
		if len(A.trips) > 6 {
			A.trips = A.trips[len(A.trips)-6:]
		}
	case "mh3_unsold":
		si, _ := numOf(o["sol_in"])
		A.unsold = append(A.unsold, s("why")+" "+s("mint")+" (bought for "+F(si/LAM, 4)+" SOL): bag left, sell by hand")
		if len(A.unsold) > 8 {
			A.unsold = A.unsold[len(A.unsold)-8:]
		}
	case "mh3_copy":
		A.copies++
		r := s("res")
		A.res[r]++
		if r == "unseen" || r == "dropped" {
			break
		}
		A.landed++
		if r == "6042" {
			A.fills6042++
		}
		if sm, _ := o["same_slot"].(bool); sm {
			A.same++
			if b, ok := numOf(o["tx_behind"]); ok && len(A.behind) < 50000 {
				A.behind = append(A.behind, int64(b))
			}
		}
		if b, ok := numOf(o["buys_before"]); ok && b > 0 {
			A.buysBefore++
		}
	case "mh3_position":
		A.positions++
		if n, ok := numOf(o["net"]); ok {
			A.net += n
			if n > 0 {
				A.wins++
			}
		}
		A.exits[s("exit")]++
		if f, ok := numOf(o["buy_fee"]); ok {
			A.feesPos += f
		}
		if ss, _ := o["sells"].([]any); ss != nil {
			for _, x := range ss {
				if f, ok := numOf(mapOf(x)["fee"]); ok {
					A.feesPos += f
				}
			}
		}
		if d, ok := numOf(o["sell_slots_after_exit"]); ok {
			A.sellKnown++
			if d > 2 {
				A.sellLate++
			}
		}
	case "mh3_paper":
		if a := mapOf(o["act"]); a != nil {
			A.actN++
			if pf, _ := a["paper_fill"].(bool); pf {
				A.actPaperFills++
			}
			r := mapOf(a["r"])
			if f, _ := r["fill"].(bool); f {
				A.actFills++
			}
			p, _ := numOf(r["pnl"])
			A.actPnl += p
		}
	}
	return true
}

// d66End: run_end.mh3 (the engine's last status).
func (D *D52Acc) d66End(o map[string]any) {
	m := mapOf(o["mh3"])
	if m == nil {
		return
	}
	A := D.d66a()
	A.seen = true
	A.st = m
}

func d66Median(v []int64) (int64, bool) {
	if len(v) == 0 {
		return 0, false
	}
	c := append([]int64(nil), v...)
	sort.Slice(c, func(i, j int) bool { return c[i] < c[j] })
	return c[len(c)/2], true
}

// secMH3: the MH3 block (nil: no dip66 line / record).
func (D *D52Acc) secMH3() *D43Section {
	if D == nil || D.d66 == nil || !D.d66.seen {
		return nil
	}
	A := D.d66
	s := &D43Section{Key: "mh3", Title: "MH3 (dip66: MH3-O, buys after ANOTHER wallet's dump; real net = WALLET DELTAS of its own transactions; paper never part of the run total)", JSON: &JObj{}, Tones: map[int]string{}}
	J := s.JSON
	sep := " " + G.Sep + " "
	st := A.st
	if st == nil {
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
	head += sep + "size " + Sol(d64Int(st, "size"), true, 4, false) + " SOL" + sep + "Mayhem books " + IC(d64Int(st, "books"))
	s.Lines = append(s.Lines, head)
	if A.recipe != "" {
		if !A.recipeOK && (mode == "probe" || mode == "live") {
			s.Tones[len(s.Lines)] = "warn"
		}
		s.Lines = append(s.Lines, "send: "+A.recipe)
	}
	trig, pass, would := d64Int(st, "triggers"), d64Int(st, "pass"), d64Int(st, "would_fire")
	lead := G.Dash
	if v, ok := numOf(st["lead_ms_p50"]); ok {
		lead = F(v, 2) + " ms"
	}
	s.Lines = append(s.Lines, "other wallets' sells on Mayhem books "+IC(d64Int(st, "sells_seen"))+sep+"triggers (drop >= mh3_drop) "+IC(trig)+sep+"pass "+IC(pass)+sep+"would-fire "+IC(would)+
		sep+"executed feed behind shred sight p50 "+lead+" (seen first "+IC(d64Int(st, "lead_seen"))+"/"+IC(d64Int(st, "lead_n"))+")")
	fires, copies, landed, fills := d64Int(st, "fires"), d64Int(st, "copies"), d64Int(st, "landed"), d64Int(st, "fills")
	fr := G.Dash
	if fires > 0 {
		fr = F(100*float64(fills)/float64(fires), 0) + "%"
	}
	s.Lines = append(s.Lines, "fires "+IC(fires)+sep+"copies "+IC(copies)+sep+"landed "+IC(landed)+sep+"fills "+IC(fills)+" ("+fr+" of fires)"+sep+"6042 (someone bought first) "+IC(A.fills6042)+
		sep+"not seen "+IC(d64Int(st, "unseen"))+", dropped "+IC(d64Int(st, "dropped")))
	// landing behind the dump
	share := func(n, d int64) string {
		if d == 0 {
			return G.Dash
		}
		return F(100*float64(n)/float64(d), 0) + "%"
	}
	hist := mapOf(st["hist"])
	sameSt := d64Int(st, "same_slot")
	landedSt := d64Int(st, "landed")
	med := G.Dash
	if m, ok := numOf(st["tx_behind_median"]); ok {
		med = IC(int64(m))
	}
	sameWarn := landedSt >= 200 && float64(sameSt) < 0.40*float64(landedSt)
	if sameWarn {
		s.Tones[len(s.Lines)] = "warn"
	}
	s.Lines = append(s.Lines, "landing behind the DUMP (copies landed): same slot "+share(sameSt, landedSt)+sep+"tx behind median "+med+sep+"next slot "+share(d64Int(hist, "next_slot"), landedSt)+
		sep+"a buy by another wallet before ours "+share(A.buysBefore, A.landed)+func() string {
		if sameWarn {
			return sep + "STOP RULE: same slot under 40% after 200 fires"
		}
		return ""
	}())
	hl := "  copies"
	for _, k := range d64Hist {
		hl += "  " + k + " " + IC(d64Int(hist, k))
	}
	s.Lines = append(s.Lines, hl)
	// exits and the sells' landing
	if ex := mapOf(st["exits"]); len(ex) > 0 {
		l := "exits:"
		for _, k := range d64Sorted(ex) {
			l += " " + k + " " + IC(d64Int(ex, k))
		}
		if A.sellKnown > 0 {
			l += sep + "sells landing > 2 slots after the decision " + share(A.sellLate, A.sellKnown) + " of " + IC(A.sellKnown)
			if A.sellKnown >= 20 && float64(A.sellLate) > 0.30*float64(A.sellKnown) {
				s.Tones[len(s.Lines)] = "warn"
				l += " (STOP RULE: > 30%)"
			}
		}
		s.Lines = append(s.Lines, l)
	}
	// the real net: MH3's own wallet ledger (run totals)
	runNet := d64Int(st, "wallet_run_net")
	if runNet < 0 {
		s.Tones[len(s.Lines)] = "neg"
	} else if runNet > 0 {
		s.Tones[len(s.Lines)] = "pos"
	}
	perFill := G.Dash
	if fills > 0 {
		perFill = FS(float64(runNet)/LAM/float64(fills)*1e3, 3) + " mSOL"
	}
	s.Lines = append(s.Lines, "REAL NET (MH3 wallet deltas, run): "+Sol(runNet, true, 6, true)+" SOL"+sep+"per fill "+perFill+sep+"positions "+Sol(d64Int(st, "positions_net"), true, 6, true)+" over "+IC(d64Int(st, "closed"))+
		" ("+IC(d64Int(st, "wins"))+" wins)"+sep+"open cost "+Sol(d64Int(st, "open_cost"), true, 6, false)+" SOL")
	if wr := mapOf(st["wallet_run"]); wr != nil {
		ff := -d64Int(wr, "failed_tries") - d64Int(wr, "failed_sells")
		fpf := G.Dash
		if fills > 0 {
			fpf = F(float64(ff)/LAM/float64(fills)*1e3, 3) + " mSOL per fill"
		}
		s.Lines = append(s.Lines, "  run: buys "+Sol(d64Int(wr, "buys"), true, 6, true)+", sells "+Sol(d64Int(wr, "sells"), true, 6, true)+", closes "+Sol(d64Int(wr, "closes"), true, 6, true)+
			", failed copies "+Sol(d64Int(wr, "failed_tries"), true, 6, true)+", failed sells "+Sol(d64Int(wr, "failed_sells"), true, 6, true)+" (failed fees "+fpf+")")
		// every fee per settled position: its buy's and its sells' (the records), the failed copies' (the ledger) (PASS: <= 0.07 mSOL)
		if A.positions > 0 {
			all := A.feesPos + float64(-d64Int(wr, "failed_tries"))
			l := "  fees per settled position (buy + sells + the failed copies): " + F(all/LAM/float64(A.positions)*1e3, 4) + " mSOL over " + IC(A.positions)
			if A.positions >= 100 && all/LAM/float64(A.positions)*1e3 > 0.07 {
				s.Tones[len(s.Lines)] = "warn"
				l += " (PASS rule: <= 0.07)"
			}
			s.Lines = append(s.Lines, l)
		}
	}
	// paper: rows, the probe-weighted expectation, the actual landing
	pp := mapOf(st["paper"])
	pl := "paper (" + IC(d64Int(pp, "n")) + " windows; SOL per row, costs in):"
	pj := []any{}
	if rows, _ := pp["rows"].([]any); rows != nil {
		for _, x := range rows {
			m := mapOf(x)
			name, _ := m["row"].(string)
			pl += "  " + name + " " + FS(d64Num(m, "pnl"), 4) + " (" + IC(d64Int(m, "fills")) + " fills)"
			pj = append(pj, (&JObj{}).Set("row", name).Set("fills", d64Int(m, "fills")).Set("pnl", d64Num(m, "pnl")))
		}
	}
	s.Lines = append(s.Lines, pl)
	ex := mapOf(pp["exp"])
	calPF, netPF := G.Dash, G.Dash
	if v, ok := numOf(ex["cal_per_fill_msol"]); ok {
		calPF = FS(v, 3) + " mSOL"
	}
	if v, ok := numOf(ex["net_per_fill_msol"]); ok {
		netPF = FS(v, 3) + " mSOL"
	}
	s.Lines = append(s.Lines, "  expected at the probe's landing (CU 1k): fills "+F(d64Num(ex, "fills"), 1)+sep+"PAPER "+FS(d64Num(ex, "net"), 4)+" SOL ("+netPF+" per fill)"+sep+"CAL "+FS(d64Num(ex, "cal"), 4)+
		" SOL ("+calPF+" per CAL fill; the study: about +0.9 at 0.02 SOL)")
	act := mapOf(pp["act"])
	if an := d64Int(act, "n"); an > 0 {
		s.Lines = append(s.Lines, "  at OUR ACTUAL landing ("+IC(an)+" fires): real fills "+IC(d64Int(act, "fills"))+", the paper's fill test there "+IC(d64Int(act, "paper_fills"))+sep+"paper net "+FS(d64Num(act, "pnl"), 4)+
			" SOL (real / paper = REAL NET / this)")
	}
	// budgets
	b := mapOf(st["budgets"])
	s.Lines = append(s.Lines, "budgets (run): fills "+IC(d64Int(b, "fills"))+"/"+IC(d64Int(b, "max_fills"))+sep+"loss "+Sol(d64Int(b, "loss"), true, 4, false)+"/"+Sol(d64Int(b, "loss_cap"), true, 4, false)+" SOL"+
		sep+"failed fees "+Sol(d64Int(b, "failed_fees"), true, 4, false)+"/"+Sol(d64Int(b, "fee_cap"), true, 4, false)+" SOL"+sep+IC(d64Int(b, "sell_fail_max"))+" failed sells per position"+sep+"trips "+IC(d64Int(st, "trips")))
	for _, t := range A.trips {
		s.Tones[len(s.Lines)] = "warn"
		s.Lines = append(s.Lines, "  BUDGET REACHED "+t)
	}
	s.Lines = append(s.Lines, "open positions "+IC(d64Int(st, "open"))+"/"+IC(d64Int(st, "max_pos"))+sep+"paper windows open "+IC(d64Int(st, "open_paper")))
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
	grad, uns := d64Int(st, "graduated"), d64Int(st, "unsold")
	if grad+uns > 0 {
		s.Tones[len(s.Lines)] = "neg"
	}
	s.Lines = append(s.Lines, "reserve guard "+F(d64Num(st, "reserve_min"), 2)+": skips "+IC(d64Int(st, "reserve_skips"))+", exits "+IC(d64Int(st, "reserve_exits"))+sep+"graduated "+IC(grad)+sep+"unsold "+IC(uns))
	for _, u := range A.unsold {
		s.Tones[len(s.Lines)] = "neg"
		s.Lines = append(s.Lines, "  GRADUATED/UNSOLD "+u)
	}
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
	for _, e := range A.events {
		s.Tones[len(s.Lines)] = "warn"
		s.Lines = append(s.Lines, "  "+e)
	}
	bm, _ := d66Median(A.behind)
	J.Set("mode", optStr(mode)).Set("held", st["held"]).Set("latch", st["latch"]).Set("send", st["send"]).Set("size", d64Int(st, "size")).
		Set("triggers", trig).Set("pass", pass).Set("would_fire", would).Set("lead_ms_p50", st["lead_ms_p50"]).
		Set("fires", fires).Set("copies", copies).Set("landed", landed).Set("fills", fills).Set("same_slot", sameSt).Set("tx_behind_median", st["tx_behind_median"]).
		Set("copy_records", A.copies).Set("copy_6042", A.fills6042).Set("copy_behind_median", bm).Set("buys_before_share", func() any {
		if A.landed == 0 {
			return nil
		}
		return float64(A.buysBefore) / float64(A.landed)
	}()).
		Set("exits", st["exits"]).Set("sells_late", A.sellLate).Set("sells_known", A.sellKnown).
		Set("wallet_run_net", runNet).Set("positions_net", st["positions_net"]).Set("closed", st["closed"]).Set("open_cost", st["open_cost"]).
		Set("paper", (&JObj{}).Set("n", d64Int(pp, "n")).Set("rows", pj).Set("exp", pp["exp"]).Set("act", pp["act"])).
		Set("budgets", st["budgets"]).Set("trips", d64StrList(A.trips)).Set("open", d64Int(st, "open")).Set("max_pos", d64Int(st, "max_pos")).
		Set("reserve_skips", d64Int(st, "reserve_skips")).Set("reserve_exits", d64Int(st, "reserve_exits")).Set("graduated", grad).Set("unsold", uns).Set("unsold_list", d64StrList(A.unsold))
	return s
}
