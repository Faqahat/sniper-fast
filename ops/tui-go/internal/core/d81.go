package core

// dip81 (engine 12-18, dipmon-go-73): the LC1 block (Leader Copy 1: guarded v1 tries pre-sent behind a listed leader's buy on mints armed at
// their create; "lc1": off | log | catch | probe | live). A run without an lc1 key in its control file writes none of these records: no
// block, the snapshot / JSON exactly as before.
//   lc1_arm          every create while on {armed, reason_if_not, no_window}
//   lc1_try          every resolved try {catch, lane, target_slot, send_slot, send_off_ms, land_slot, index, on_target, res, fee}
//   lc1_event        every listed leader's buy {armed, mode, caught, miss_reason, trades_behind (THE SEAT: the mint's trades between the
//                    leader and our first try behind him), tries_before / tries_after, held, paper}
//   lc1_fill / lc1_exit   a real buy and its end {trades_behind, realized, leader_exit}
//   lc1_state        every 60 s: the engine's own totals (armed now, budgets left, lanes seen, not sent, rate drops, the on-target shares)
//   lc1_stop         LC1 went back to log by itself (a budget / a stage stop / the watchdog)
//   lc1_warn         the on-target warning (under 60% of the last 500 landed tries in their target slot)
//   lc1_rate_drop / lc1_leader_exit / lc1_lists / lc1_window_end / lc1_catch_filled
//   presend_live_ledger_mode dip81   the keys go into D.ctl by the generic reader (CONTROL STATE); here: the hold, the refusals
//   run_end.dip81_lc1                the engine's totals
// Every lc1_* record is consumed here; the ledger-mode records only looked at. A CATCH try's fee is ALSO counted into the run's failed-try
// fees (model.go jLC1Try: the RUN P&L line and the "lc1" row of the per-arm table): it is SOL the wallet paid.

import (
	"bytes"
	"encoding/json"
	"sort"
	"strings"
)

// d81Lane: one lane's resolved tries.
type d81Lane struct{ sent, landed, unseen, on, early, late int64 }

type d81Acc struct {
	creates, armed            int64
	notArmed, noWin           map[string]int64
	lanes                     map[string]*d81Lane
	cTries, cLanded, cFee     int64 // catch tries: resolved, landed, their fees
	lTries, lLanded, lFee     int64 // probe / live tries: resolved, landed, the failed ones' fees
	res                       map[string]int64
	events, evArmed, caught   int64
	miss                      map[string]int64
	hist                      [5]int64 // trades behind the leader of the first try after him: 0 / 1 / 2 / 3 / 4+
	seatN                     int64    // events with a first try after the leader (the seat known)
	before, after             int64    // landed tries before / after the leader in his slot (armed events)
	paper                     float64
	paperN                    int64
	fills, exits, wins        int64
	realized                  float64 // SOL
	fillHist                  [5]int64
	lxLog, lxLive             int64
	drops                     int64
	stops                     []string
	warn                      string
	warns                     int64
	held                      string
	refused                   int64
	lastRef                   string
	impossible                int64
	lists                     map[string]string
	state                     map[string]any // the newest lc1_state
	// dipmon-go-87 (dip87 "lc1_catch_keep"): catch windows kept past a take-over (window -> the slot of the keep), their ends, the tries
	// they sent after the keep, the leader events on them after the keep and how many were caught
	kept                      map[int64]int64
	keptEnds, keptSent        int64
	keptEv, keptCaught        int64
	end                       map[string]any
}

var d81DipKey = []byte(`"dip81"`)

func (D *D52Acc) d81a() *d81Acc {
	if D.d81 == nil {
		D.d81 = &d81Acc{notArmed: map[string]int64{}, noWin: map[string]int64{}, lanes: map[string]*d81Lane{}, res: map[string]int64{}, miss: map[string]int64{}, lists: map[string]string{}}
	}
	return D.d81
}

func d81Hist(b float64) int {
	if b >= 4 {
		return 4
	}
	if b < 0 {
		return 0
	}
	return int(b)
}

// d81Feed: the dip81 records (true: consumed = every lc1_* record; a dip81 ledger-mode record is only looked at).
func (D *D52Acc) d81Feed(ev, line []byte) bool {
	e := string(ev)
	switch {
	case strings.HasPrefix(e, "lc1_"):
	case e == "presend_live_ledger_mode":
		if !bytes.Contains(line, d81DipKey) {
			return false
		}
	default:
		return false
	}
	var o map[string]any
	if json.Unmarshal(line, &o) != nil {
		return e != "presend_live_ledger_mode"
	}
	A := D.d81a()
	str := func(k string) string { s, _ := o[k].(string); return s }
	num := func(k string) (float64, bool) { return numOf(o[k]) }
	flag := func(k string) bool { b, _ := o[k].(bool); return b }
	switch e {
	case "presend_live_ledger_mode":
		if ok, _ := o["ok"].(bool); !ok {
			k, er := str("key"), str("err")
			if k == "lc1" && strings.HasPrefix(er, "held (") {
				A.held = strings.TrimSuffix(strings.TrimPrefix(er, "held ("), ")")
			} else {
				A.refused++
				A.lastRef = k + ": " + er
			}
			return false
		}
		if s, ok := mapOf(mapOf(o["dip81"])["lc1"])["lc1"].(string); ok && (s != "log" || str("by") == "") {
			A.held = "" // the key read log / off (or a sending mode was taken): the hold is lifted
		}
		return false
	case "lc1_arm":
		A.creates++
		if flag("armed") {
			A.armed++
			if w := str("no_window"); w != "" {
				A.noWin[w]++
			}
		} else {
			A.notArmed[str("reason_if_not")]++
		}
	case "lc1_try":
		if flag("dry") {
			return true
		}
		L := A.lanes[str("lane")]
		if L == nil {
			L = &d81Lane{}
			A.lanes[str("lane")] = L
		}
		L.sent++
		res := str("res")
		A.res[res]++
		fee, _ := num("fee")
		land, landed := num("land_slot")
		catch := flag("catch")
		if catch {
			A.cTries++
			A.cFee += int64(fee)
		} else {
			A.lTries++
			if res != "ok" {
				A.lFee += int64(fee)
			}
		}
		if !landed {
			L.unseen++
			return true
		}
		L.landed++
		if catch {
			A.cLanded++
		} else {
			A.lLanded++
		}
		if tgt, ok := num("target_slot"); ok {
			switch {
			case land == tgt:
				L.on++
			case land < tgt:
				L.early++
			default:
				L.late++
			}
		}
	case "lc1_event":
		A.events++
		if w, ok := num("w"); ok && A.kept != nil {
			if ks, isK := A.kept[int64(w)]; isK {
				if sl, _ := num("slot"); int64(sl) >= ks {
					A.keptEv++
					if flag("caught") {
						A.keptCaught++
					}
				}
			}
		}
		mode := str("mode")
		sending := mode == "catch" || mode == "probe" || mode == "live"
		if m := str("miss_reason"); m != "" {
			A.miss[m]++
		}
		if p, ok := numOf(mapOf(o["paper"])["value"]); ok {
			A.paper += p
			A.paperN++
		}
		if !flag("armed") || flag("held") || !sending || o["w"] == nil {
			return true
		}
		A.evArmed++
		b, _ := num("tries_before")
		a, _ := num("tries_after")
		A.before += int64(b)
		A.after += int64(a)
		// THE SEAT: in every sending mode, for the first try landed after the leader (caught or not: a 6042 behind him has a seat too)
		if tb, ok := num("trades_behind"); ok {
			A.seatN++
			A.hist[d81Hist(tb)]++
		}
		if flag("caught") {
			A.caught++
		}
	case "lc1_fill":
		A.fills++
		if tb, ok := num("trades_behind"); ok {
			A.fillHist[d81Hist(tb)]++
		}
	case "lc1_exit":
		A.exits++
		if r, ok := num("realized"); ok {
			A.realized += r
			if r > 0 {
				A.wins++
			}
		}
	case "lc1_leader_exit":
		if str("mode") == "live" {
			A.lxLive++
		} else {
			A.lxLog++
		}
	case "lc1_rate_drop":
		n, _ := num("n")
		A.drops += int64(n)
	case "lc1_stop":
		A.stops = append(A.stops, str("why")+" ("+str("what")+")")
	case "lc1_warn":
		A.warns++
		if s, ok := num("share"); ok {
			n, _ := num("n")
			A.warn = "only " + F(s*100, 0) + "% of the last " + IC(int64(n)) + " landed tries landed in their TARGET slot"
		}
	case "lc1_catch_kept": // dip87
		if A.kept == nil {
			A.kept = map[int64]int64{}
		}
		w, _ := num("w")
		sl, _ := num("slot")
		A.kept[int64(w)] = int64(sl)
	case "lc1_window_end":
		if flag("kept_after_supersede") {
			A.keptEnds++
			x, _ := num("sent_after_keep")
			A.keptSent += int64(x)
		}
	case "lc1_catch_filled":
		A.impossible++
	case "lc1_lists":
		if flag("ok") {
			n, _ := num("n")
			A.lists[str("what")] = IC(int64(n))
		} else {
			k, _ := num("kept")
			A.lists[str("what")] = IC(int64(k)) + " (new file REFUSED: " + str("err") + ")"
		}
	case "lc1_state":
		A.state = o
	}
	return true
}

// d81End: run_end.dip81_lc1 (the engine's totals: the last state).
func (D *D52Acc) d81End(o map[string]any) {
	if m := mapOf(o["dip81_lc1"]); m != nil {
		D.d81a().end = m
	}
}

// secD81: the LC1 block (nil: no lc1 record / key in the file).
func (D *D52Acc) secD81() *D43Section {
	A := D.d81
	_, keyed := D.ctl["lc1"]
	if A == nil && !keyed {
		return nil
	}
	if A == nil {
		A = (&D52Acc{}).d81a()
	}
	s := &D43Section{Key: "d81", Title: "LC1 (dip81 Leader Copy 1: guarded v1 tries pre-sent behind a listed leader's buy on mints armed at their create; catch = tries that can never buy; the seat = the mint's trades between the leader and our first try behind him)",
		JSON: &JObj{}, Tones: map[int]string{}}
	J := s.JSON
	sep := " " + G.Sep + " "
	st := A.state
	if A.end != nil {
		st = A.end
	}
	key := func(k, def string) string { return D.d68Key(k, st, def) }
	mode := key("lc1", "off")
	if m, ok := st["mode"].(string); ok && m != "" {
		if c, set := D.ctl["lc1"]; !set || c.Val == "" {
			mode = m
		}
	}
	n := func(m map[string]any, k string) int64 { x, _ := numOf(m[k]); return int64(x) }
	f := func(m map[string]any, k string) float64 { x, _ := numOf(m[k]); return x }
	// 1: the mode, the stop banner, the warning
	l := "LC1 " + upper(mode)
	if A.held != "" && mode != "catch" && mode != "probe" && mode != "live" {
		l += " (HELD at log: " + A.held + "; write \"log\", then the mode)"
	}
	if len(A.stops) > 0 && (mode == "log" || mode == "off") {
		l += sep + "STOPPED ITSELF: " + A.stops[len(A.stops)-1]
		s.Tones[len(s.Lines)] = "warn"
	}
	l += sep + "armed now " + IC(n(st, "armed")) + " (windows catch " + IC(n(mapOf(st["windows"]), "catch")) + ", live " + IC(n(mapOf(st["windows"]), "live")) + ")" + sep + "armed " + IC(A.armed) + " of " + IC(A.creates) + " creates"
	if len(A.notArmed) > 0 {
		l += " (not armed: " + flatCounts(A.notArmed) + ")"
	}
	if len(A.noWin) > 0 {
		l += sep + "armed without a window: " + flatCounts(A.noWin)
	}
	l += sep + "lists: hosts " + d81Or(A.lists["hosts"], IC(n(st, "hosts"))) + ", leaders " + d81Or(A.lists["leaders"], IC(n(st, "leaders")))
	s.Lines = append(s.Lines, l)
	if A.warn != "" || A.impossible > 0 {
		w := "WARNING: "
		if A.impossible > 0 {
			w += IC(A.impossible) + " CATCH TRY FILLED (impossible; sold as an orphan)"
			if A.warn != "" {
				w += sep
			}
		}
		if A.warn != "" {
			w += A.warn + " (< 60%; said " + IC(A.warns) + "x): the lead lc1_lead_ms " + key("lc1_lead_ms", "80") + " does not fit the lanes now"
		}
		s.Tones[len(s.Lines)] = "warn"
		s.Lines = append(s.Lines, w)
	}
	// 2: the tries and their timing
	tries, landed := A.cTries+A.lTries, A.cLanded+A.lLanded
	var on, early, late int64
	for _, L := range A.lanes {
		on, early, late = on+L.on, early+L.early, late+L.late
	}
	l = "tries resolved " + IC(tries) + " (catch " + IC(A.cTries) + ", buying " + IC(A.lTries) + ")" + sep + "landed " + IC(landed) + " " + d68Pct(landed, tries) + sep + "unseen " + IC(tries-landed) +
		sep + "ON TARGET " + IC(on) + " " + d68Pct(on, landed) + ", early " + IC(early) + " " + d68Pct(early, landed) + ", late " + IC(late) + " " + d68Pct(late, landed) +
		sep + "rate drops " + IC(A.drops) + sep + key("lc1_k", "3") + " tries / target slot, lead " + key("lc1_lead_ms", "80") + " ms, stagger " + key("lc1_stagger", "even") + ", <= " + key("lc1_max_tries_per_s", "20") + "/s, CU price " + key("lc1_cu_price", "0")
	if landed >= 500 && on*100 < landed*60 {
		s.Tones[len(s.Lines)] = "warn"
	}
	s.Lines = append(s.Lines, l)
	if lv := key("lc1_last_valid_next", ""); lv == "true" { // dipmon-go-87 (dip87): only when set (else 74b's lines)
		s.Lines = append(s.Lines, "  last valid = target slot + 1 (lc1_last_valid_next)")
	}
	if ck := key("lc1_catch_keep", ""); ck == "true" || A.kept != nil {
		s.Lines = append(s.Lines, "  CATCH KEEP (lc1_catch_keep "+d87Dash(ck)+"): windows kept past a take-over "+IC(int64(len(A.kept)))+", ended "+IC(A.keptEnds)+", tries sent after the keep "+IC(A.keptSent)+
			sep+"leader buys on them after the keep "+IC(A.keptEv)+", caught "+IC(A.keptCaught))
		J.Set("catch_keep", (&JObj{}).Set("kept", int64(len(A.kept))).Set("ended", A.keptEnds).Set("tries_after", A.keptSent).Set("events_after", A.keptEv).Set("caught_after", A.keptCaught))
	}
	if len(A.res) > 0 {
		s.Lines = append(s.Lines, "results: "+flatCounts(A.res))
	}
	// the lanes
	lj := &JObj{}
	if len(A.lanes) > 0 {
		names := make([]string, 0, len(A.lanes))
		for x := range A.lanes {
			names = append(names, x)
		}
		sort.Strings(names)
		s.Pre = append(s.Pre, len(s.Lines))
		s.Lines = append(s.Lines, PadRight("  lane", 22)+PadLeft("tries", 9)+PadLeft("landed", 9)+PadLeft("unseen", 9)+PadLeft("on target", 15)+PadLeft("early", 13)+PadLeft("late", 13))
		for _, x := range names {
			L := A.lanes[x]
			s.Pre = append(s.Pre, len(s.Lines))
			s.Lines = append(s.Lines, PadRight("  "+x, 22)+PadLeft(IC(L.sent), 9)+PadLeft(IC(L.landed), 9)+PadLeft(IC(L.unseen), 9)+PadLeft(IC(L.on)+" "+d68Pct(L.on, L.landed), 15)+
				PadLeft(IC(L.early)+" "+d68Pct(L.early, L.landed), 13)+PadLeft(IC(L.late)+" "+d68Pct(L.late, L.landed), 13))
			if L.sent >= 20 && L.unseen*100 > L.sent*30 {
				s.Tones[len(s.Lines)-1] = "warn" // a lane over 30% unseen after 20 tries
			}
			lj.Set(x, (&JObj{}).Set("tries", L.sent).Set("landed", L.landed).Set("unseen", L.unseen).Set("on_target", L.on).Set("early", L.early).Set("late", L.late))
		}
		if seen, ok := st["lanes_seen"].([]any); ok {
			s.Lines = append(s.Lines, "  lanes the engine SAW a catch try land on (probe / live use only these): "+joinS(strs(seen), ", "))
		}
	}
	// 3: the events, the catch rate, THE SEAT
	seat01 := A.hist[0] + A.hist[1]
	l = "leader events " + IC(A.events) + sep + "armed + sending " + IC(A.evArmed) + sep + "CAUGHT " + IC(A.caught) + " = " + d68Pct(A.caught, A.evArmed) + " (stop under " + key("lc1_stop_catch", "0.6") + " after 50 in probe / live)" +
		sep + "tries landed before / after the leader in his slot " + IC(A.before) + " / " + IC(A.after)
	if len(A.miss) > 0 {
		l += sep + "missed: " + flatCounts(A.miss)
	}
	s.Lines = append(s.Lines, l)
	l = "SEAT (trades behind the leader of our first try after him) 0: " + IC(A.hist[0]) + sep + "1: " + IC(A.hist[1]) + sep + "2: " + IC(A.hist[2]) + sep + "3: " + IC(A.hist[3]) + sep + "4+: " + IC(A.hist[4]) +
		sep + "seat 0-1 " + IC(seat01) + " of " + IC(A.seatN) + " = " + d68Pct(seat01, A.seatN) + " (go / no-go: >= 35% with catch >= 80%)"
	if A.paperN > 0 {
		l += sep + "paper at seat 0 " + F(A.paper, 4) + " SOL over " + IC(A.paperN) + " events"
	}
	s.Lines = append(s.Lines, l)
	// 4: the money
	bl := mapOf(st["budgets_left"])
	l = "fills " + IC(A.fills) + " (seat 0/1/2/3/4+ " + IC(A.fillHist[0]) + "/" + IC(A.fillHist[1]) + "/" + IC(A.fillHist[2]) + "/" + IC(A.fillHist[3]) + "/" + IC(A.fillHist[4]) + ")" + sep + "closed " + IC(A.exits) + ", wins " + IC(A.wins) +
		sep + "realized " + F(A.realized, 4) + " SOL" + sep + "failed-try fees " + F(float64(A.lFee)/LAM, 6) + " SOL" + sep + "catch fees " + F(float64(A.cFee)/LAM, 6) + " SOL" + sep + "size " + key("lc1_size_sol", "0.49") + " SOL, exit +" + key("lc1_exit_slots", "2") +
		" slots" + sep + "leader exit " + key("lc1_leader_exit", "log") + " (would " + IC(A.lxLog) + ", sold " + IC(A.lxLive) + ")"
	s.Lines = append(s.Lines, l)
	if bl != nil {
		s.Lines = append(s.Lines, "budgets left: catch fees "+F(f(bl, "catch_fee"), 4)+" of "+key("lc1_catch_fee_budget_sol", "0.85")+" SOL, "+F(f(bl, "catch_hours"), 2)+" of "+key("lc1_catch_max_hours", "6")+" h"+sep+
			"fills "+IC(n(bl, "fills"))+" of "+key("lc1_max_fills", "60")+sep+"loss "+F(f(bl, "loss"), 4)+" of "+key("lc1_loss_cap_sol", "1")+" SOL"+sep+"failed-try fees "+F(f(bl, "fail_fee"), 4)+" of "+
			key("lc1_fail_fee_budget_sol", "2.6")+" SOL"+sep+F(f(bl, "hours"), 2)+" of "+key("lc1_max_hours", "12")+" h")
	}
	if ns := mapOf(st["not_sent"]); len(ns) > 0 {
		s.Lines = append(s.Lines, "due tries not sent (the engine's counts): "+joinS(flatKV(ns, ""), ", "))
	}
	if A.refused > 0 {
		s.Tones[len(s.Lines)] = "warn"
		s.Lines = append(s.Lines, "refused dip81 keys "+IC(A.refused)+" (last "+A.lastRef+")")
	}
	var stop, warn any
	if len(A.stops) > 0 {
		stop = A.stops[len(A.stops)-1]
	}
	if A.warn != "" {
		warn = A.warn
	}
	hj := func(h [5]int64) []any { return []any{h[0], h[1], h[2], h[3], h[4]} }
	J.Set("mode", mode).Set("held", A.held).Set("stop", stop).Set("warn", warn).Set("armed_now", n(st, "armed")).Set("creates", A.creates).Set("armed", A.armed).Set("not_armed", d69J(A.notArmed)).
		Set("tries", tries).Set("landed", landed).Set("unseen", tries-landed).Set("on_target", on).Set("early", early).Set("late", late).Set("catch_tries", A.cTries).Set("live_tries", A.lTries).
		Set("results", d69J(A.res)).Set("lanes", lj).Set("rate_drops", A.drops).Set("events", A.events).Set("events_armed", A.evArmed).Set("caught", A.caught).Set("miss", d69J(A.miss)).
		Set("seat_hist", hj(A.hist)).Set("seat_known", A.seatN).Set("tries_before", A.before).Set("tries_after", A.after).Set("fills", A.fills).Set("fill_seat_hist", hj(A.fillHist)).
		Set("closed", A.exits).Set("wins", A.wins).Set("realized_sol", A.realized).Set("fees_failed", A.lFee).Set("fees_catch", A.cFee).Set("refused", A.refused).Set("impossible_fills", A.impossible)
	return s
}

func d81Or(a, b string) string {
	if a != "" {
		return a
	}
	return b
}

// jLC1Try (model.go's switch): a landed CATCH try's fee is SOL the wallet paid: into the run's failed-try fees (the RUN P&L line) and the
// "lc1" row of the per-arm table. A probe / live try's failed fee is NOT counted here: it is a presend_attempt_land record like every arm's.
func (M *Model) jLC1Try(line []byte) {
	if !bytes.Contains(line, []byte(`"catch":true`)) || bytes.Contains(line, []byte(`"dry":true`)) || bytes.Contains(line, []byte(`"land_slot":null`)) {
		return
	}
	fee, ok := numAfter(line, `"fee":`)
	if !ok || fee <= 0 {
		return
	}
	S := M.jcur()
	S.PSRec = true
	S.PSFeeCnt += fee
	S.PSFeeN++
	r := S.kindRec("lc1")
	r.Fees += fee
	r.FeeN++
}
