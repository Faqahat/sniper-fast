package core

// dip82 (engine 12-18, dipmon-go-74): the KESTREL block (KESTREL-Lite, the launch sniper with model selection: every standard SOL create
// scored at its first shred by the frozen launchbest-1217 model; "kestrel": off | log | probe | live). A run without a kestrel key in its
// control file writes none of these records: no block, the snapshot / JSON exactly as before.
//   kestrel_load        the model + warm-start state load {ok, err, gap_min, probe_live_ok, model_sha256}
//   kestrel_score       every scored create {pick, src, decision, legs_known, legs {at_score, ..}, decision_us, guard}
//   kestrel_try         every resolved try {res, revert_reason, fee, lane, land_slot, trades_behind}
//   kestrel_fill / kestrel_exit / kestrel_realized / kestrel_paper / kestrel_window_end / kestrel_create_exec
//   kestrel_state       every 60 s: the engine's own totals (per-hour rates, the legs-known share, budgets left, the load)
//   kestrel_stop        KESTREL went back to log by itself (a budget / the stage stop / the watchdog)
//   presend_live_ledger_mode dip82   the keys go into D.ctl by the generic reader (CONTROL STATE); here: the hold, the refusals
//   run_end.dip82_kestrel            the engine's totals
// dip82b (dipmon-go-74b): KESTREL's size by score ("kestrel_size_table"): kestrel_score / kestrel_fill / kestrel_realized carry
// "size_band" {i, min_score, size, label} only while the table is set -> one "by size" line (buys, fills, wins, realized per band) and
// the JSON's "by_size"; no size_band in any record (dip82, or the table absent) = the block exactly as dipmon-go-74's.
// Every kestrel_* record is consumed here; the ledger-mode records only looked at. KESTREL's tries / fills / realized results are the
// run's own records ("kind":"kestrel"): RUN P&L and the per-arm table count them as every arm's (no special case).

import (
	"bytes"
	"encoding/json"
	"sort"
	"strings"
)

type d82Acc struct {
	scored, picks, legsKnown, pickShred int64
	decisions                           map[string]int64
	notScored                           map[string]int64
	tries, landed, unseen, reverts      int64
	revertFee                           int64
	res, lanes                          map[string]int64
	fills, exits, rz, wins              int64
	behind                              []float64
	realized                            float64
	paper                               map[string]float64
	paperN                              map[string]int64
	stops                               []string
	held                                string
	refused                             int64
	lastRef                             string
	load                                map[string]any
	state, end                          map[string]any
	execN, devInexact                   int64
	bands                               map[string]*d82Band // dip82b: per size band (nil: no size_band seen)
}

// d82Band: one size band's totals (dip82b)
type d82Band struct {
	i                     int64
	min, size             float64
	buys, fills, wins, rz int64
	realized              float64
}

// d82b: the band of a record's "size_band" (nil: none)
func (A *d82Acc) d82b(o map[string]any) *d82Band {
	b := mapOf(o["size_band"])
	if b == nil {
		return nil
	}
	l, _ := b["label"].(string)
	if A.bands == nil {
		A.bands = map[string]*d82Band{}
	}
	x := A.bands[l]
	if x == nil {
		i, _ := numOf(b["i"])
		m, _ := numOf(b["min_score"])
		z, _ := numOf(b["size"])
		x = &d82Band{i: int64(i), min: m, size: z}
		A.bands[l] = x
	}
	return x
}

var d82DipKey = []byte(`"dip82"`)

func (D *D52Acc) d82a() *d82Acc {
	if D.d82 == nil {
		D.d82 = &d82Acc{decisions: map[string]int64{}, notScored: map[string]int64{}, res: map[string]int64{}, lanes: map[string]int64{}, paper: map[string]float64{}, paperN: map[string]int64{}}
	}
	return D.d82
}

// d82Feed: the dip82 records (true: consumed = every kestrel_* record; a dip82 ledger-mode record is only looked at).
func (D *D52Acc) d82Feed(ev, line []byte) bool {
	e := string(ev)
	switch {
	case strings.HasPrefix(e, "kestrel_"):
	case e == "presend_live_ledger_mode":
		if !bytes.Contains(line, d82DipKey) {
			return false
		}
	default:
		return false
	}
	var o map[string]any
	if json.Unmarshal(line, &o) != nil {
		return e != "presend_live_ledger_mode"
	}
	A := D.d82a()
	str := func(k string) string { s, _ := o[k].(string); return s }
	num := func(k string) (float64, bool) { return numOf(o[k]) }
	flag := func(k string) bool { b, _ := o[k].(bool); return b }
	switch e {
	case "presend_live_ledger_mode":
		if ok, _ := o["ok"].(bool); !ok {
			k, er := str("key"), str("err")
			if k == "kestrel" && strings.HasPrefix(er, "held (") {
				A.held = strings.TrimSuffix(strings.TrimPrefix(er, "held ("), ")")
			} else {
				A.refused++
				A.lastRef = k + ": " + er
			}
			return false
		}
		if s, ok := mapOf(mapOf(o["dip82"])["kestrel"])["kestrel"].(string); ok && (s != "log" || str("by") == "") {
			A.held = ""
		}
		return false
	case "kestrel_load":
		A.load = o
	case "kestrel_score":
		A.scored++
		if flag("pick") {
			A.picks++
			if str("src") == "shred" {
				A.pickShred++
				if flag("legs_known") {
					A.legsKnown++
				}
			}
		}
		A.decisions[str("decision")]++
		if d := str("decision"); d == "buy" || d == "would_buy" {
			if b := A.d82b(o); b != nil {
				b.buys++
			}
		}
	case "kestrel_try":
		A.tries++
		A.lanes[str("lane")]++
		res := str("res")
		A.res[res]++
		if _, ok := num("land_slot"); !ok {
			A.unseen++
			return true
		}
		A.landed++
		if res != "ok" {
			A.reverts++
			fee, _ := num("fee")
			A.revertFee += int64(fee)
		}
	case "kestrel_fill":
		A.fills++
		if b := A.d82b(o); b != nil {
			b.fills++
		}
		if b, ok := num("trades_behind"); ok {
			A.behind = append(A.behind, b)
		}
	case "kestrel_exit":
		A.exits++
	case "kestrel_realized":
		if r, ok := num("realized"); ok {
			A.rz++
			A.realized += r
			if r > 0 {
				A.wins++
			}
			if b := A.d82b(o); b != nil {
				b.rz++
				b.realized += r
				if r > 0 {
					b.wins++
				}
			}
		}
	case "kestrel_paper":
		if v, ok := num("value"); ok {
			d := str("decision")
			A.paper[d] += v
			A.paperN[d]++
		}
	case "kestrel_create_exec":
		A.execN++
		if flag("ok") && o["dev_exact"] == false {
			A.devInexact++
		}
	case "kestrel_stop":
		A.stops = append(A.stops, str("why")+" ("+str("what")+")")
	case "kestrel_state":
		A.state = o
		if ns := mapOf(o["creates"]); ns != nil {
			for k, v := range mapOf(ns["not_scored"]) {
				if x, ok := numOf(v); ok {
					A.notScored[k] = int64(x)
				}
			}
		}
	}
	return true
}

// d82End: run_end.dip82_kestrel (the engine's totals: the last state).
func (D *D52Acc) d82End(o map[string]any) {
	if m := mapOf(o["dip82_kestrel"]); m != nil {
		D.d82a().end = m
	}
}

func d82Median(v []float64) (float64, bool) {
	if len(v) == 0 {
		return 0, false
	}
	s := append([]float64(nil), v...)
	sort.Float64s(s)
	n := len(s)
	if n%2 == 1 {
		return s[n/2], true
	}
	return (s[n/2-1] + s[n/2]) / 2, true
}

// d82Size: the size part of the tries line: the flat size, or the size-by-score table while it is set (dip82b)
func d82Size(key func(k, def string) string) string {
	if t := key("kestrel_size_table", ""); t != "" && t != "null" {
		return "sizes by score " + t + " ([min_score, SOL])"
	}
	return "size " + key("kestrel_size_sol", "0.25") + " SOL"
}

// secD82: the KESTREL block (nil: no kestrel record / key in the file).
func (D *D52Acc) secD82() *D43Section {
	A := D.d82
	_, keyed := D.ctl["kestrel"]
	if A == nil && !keyed {
		return nil
	}
	if A == nil {
		A = (&D52Acc{}).d82a()
	}
	s := &D43Section{Key: "d82", Title: "KESTREL (dip82 KESTREL-Lite: every standard SOL create scored at its first shred by the frozen launchbest-1217 model; picks bought at the create slot / +1 behind a first-or-revert guard, sold 3 slots after the fill)",
		JSON: &JObj{}, Tones: map[int]string{}}
	J := s.JSON
	sep := " " + G.Sep + " "
	st := A.state
	if A.end != nil {
		st = A.end
	}
	key := func(k, def string) string { return D.d68Key(k, st, def) }
	mode := key("kestrel", "off")
	if m, ok := st["mode"].(string); ok && m != "" {
		if c, set := D.ctl["kestrel"]; !set || c.Val == "" {
			mode = m
		}
	}
	n := func(m map[string]any, k string) int64 { x, _ := numOf(m[k]); return int64(x) }
	f := func(m map[string]any, k string) float64 { x, _ := numOf(m[k]); return x }
	// 1: the mode, the stop banner, the load
	l := "KESTREL " + upper(mode)
	if A.held != "" && mode != "probe" && mode != "live" {
		l += " (HELD at log: " + A.held + "; write \"log\", then the mode)"
	}
	if len(A.stops) > 0 && (mode == "log" || mode == "off") {
		l += sep + "STOPPED ITSELF: " + A.stops[len(A.stops)-1]
		s.Tones[len(s.Lines)] = "warn"
	}
	loadOK := false
	if A.load != nil {
		if ok, _ := A.load["ok"].(bool); ok {
			loadOK = true
			gap, _ := numOf(A.load["gap_min"])
			l += sep + "state loaded, gap " + F(gap, 1) + " min (max " + key("kestrel_state_max_age_min", "30") + ")"
			if pl, _ := A.load["probe_live_ok"].(bool); !pl {
				l += ": probe / live REFUSED (rebuild the state)"
				s.Tones[len(s.Lines)] = "warn"
			}
			if sha, _ := A.load["model_sha256"].(string); len(sha) >= 8 {
				l += sep + "model " + sha[:8]
			}
		} else {
			e, _ := A.load["err"].(string)
			l += sep + "LOAD FAILED: " + e
			s.Tones[len(s.Lines)] = "warn"
		}
	} else if mode != "off" {
		l += sep + "state loading"
	}
	s.Lines = append(s.Lines, l)
	// 2: the scoring
	cr := mapOf(st["creates"])
	du := mapOf(st["decision_us"])
	l = "creates scored " + IC(A.scored) + " (" + F(f(cr, "scored_per_h"), 0) + "/h)" + sep + "picks " + IC(A.picks) + " (" + F(f(cr, "picks_per_h"), 1) + "/h, thr " + key("kestrel_thr", "0") + ")" +
		sep + "LEGS KNOWN " + IC(A.legsKnown) + " of " + IC(A.pickShred) + " = " + d68Pct(A.legsKnown, A.pickShred) + " (rule " + key("kestrel_legs_unknown", "skip") + ", wait " + key("kestrel_bundle_wait_us", "2000") + " us)"
	if du != nil {
		l += sep + "decision us p50 " + F(f(du, "p50"), 0) + " p99 " + F(f(du, "p99"), 0)
	}
	if len(A.notScored) > 0 {
		l += sep + "not scored: " + flatCounts(A.notScored)
	}
	s.Lines = append(s.Lines, l)
	if len(A.decisions) > 0 {
		s.Lines = append(s.Lines, "decisions: "+flatCounts(A.decisions))
	}
	// 3: the tries
	l = "tries resolved " + IC(A.tries) + sep + "landed " + IC(A.landed) + " " + d68Pct(A.landed, A.tries) + sep + "unseen " + IC(A.unseen) + sep + "REVERTS " + IC(A.reverts) + " (fees " + F(float64(A.revertFee)/LAM, 6) + " SOL)" +
		sep + key("kestrel_tries", "2") + " tries / pick, " + d82Size(key) + ", tol " + key("kestrel_first_tol", "0.01") + ", create-slot fee " + key("kestrel_create_fee_bps", "225") + " bps, CU price " + key("kestrel_cu_price", "0")
	s.Lines = append(s.Lines, l)
	if len(A.res) > 0 {
		s.Lines = append(s.Lines, "results: "+flatCounts(A.res)+sep+"lanes: "+flatCounts(A.lanes))
	}
	// 4: the money
	l = "fills " + IC(A.fills)
	if m, ok := d82Median(A.behind); ok {
		l += " (trades behind the create: median " + F(m, 1) + ")"
	}
	l += sep + "closed " + IC(A.exits) + sep + "realized " + F(A.realized, 4) + " SOL over " + IC(A.rz) + ", wins " + IC(A.wins) + sep + "exit +" + key("kestrel_exit_slots", "3") + " slots"
	if len(A.paperN) > 0 {
		ks := make([]string, 0, len(A.paperN))
		for k := range A.paperN {
			ks = append(ks, k)
		}
		sort.Strings(ks)
		p := make([]string, 0, len(ks))
		for _, k := range ks {
			p = append(p, k+" "+F(A.paper[k], 4)+" ("+IC(A.paperN[k])+")")
		}
		l += sep + "paper SOL by decision: " + strings.Join(p, ", ")
	}
	s.Lines = append(s.Lines, l)
	// dip82b: per size band
	var byJ *JObj
	if len(A.bands) > 0 {
		ls := make([]string, 0, len(A.bands))
		for k := range A.bands {
			ls = append(ls, k)
		}
		sort.Slice(ls, func(a, b int) bool {
			return A.bands[ls[a]].i < A.bands[ls[b]].i || (A.bands[ls[a]].i == A.bands[ls[b]].i && ls[a] < ls[b])
		})
		p := make([]string, 0, len(ls))
		byJ = &JObj{}
		for _, k := range ls {
			b := A.bands[k]
			p = append(p, k+": buys "+IC(b.buys)+", fills "+IC(b.fills)+", wins "+IC(b.wins)+", realized "+F(b.realized, 4)+" SOL over "+IC(b.rz))
			byJ.Set(k, (&JObj{}).Set("buys", b.buys).Set("fills", b.fills).Set("wins", b.wins).Set("realized_sol", b.realized).Set("realized_n", b.rz))
		}
		s.Lines = append(s.Lines, "by size: "+strings.Join(p, sep))
	}
	if bl := mapOf(st["budgets_left"]); bl != nil {
		s.Lines = append(s.Lines, "budgets left: fills "+IC(n(bl, "fills"))+" of "+key("kestrel_max_fills", "100")+sep+"loss "+F(f(bl, "loss"), 4)+" of "+key("kestrel_loss_cap_sol", "0.5")+" SOL"+sep+
			"revert fees "+F(f(bl, "revert_fee"), 4)+" of "+key("kestrel_revert_fee_budget_sol", "0.3")+" SOL"+sep+F(f(bl, "hours"), 2)+" of "+key("kestrel_max_hours", "12")+" h"+sep+
			"P&L stop after "+IC(n(bl, "pnl_stop_after"))+" more closed fills"+sep+"open <= "+key("kestrel_max_open", "2"))
	}
	if A.execN > 0 {
		l := "first-shred check at the executed create: " + IC(A.execN) + " creates, dev buy inexact " + IC(A.devInexact)
		if A.devInexact*100 > A.execN*2 && A.execN >= 50 {
			s.Tones[len(s.Lines)] = "warn"
		}
		s.Lines = append(s.Lines, l)
	}
	if A.refused > 0 {
		s.Tones[len(s.Lines)] = "warn"
		s.Lines = append(s.Lines, "refused dip82 keys "+IC(A.refused)+" (last "+A.lastRef+")")
	}
	var stop any
	if len(A.stops) > 0 {
		stop = A.stops[len(A.stops)-1]
	}
	J.Set("mode", mode).Set("held", A.held).Set("stop", stop).Set("loaded", loadOK).Set("scored", A.scored).Set("picks", A.picks).Set("legs_known", A.legsKnown).Set("picks_shred", A.pickShred).
		Set("decisions", d69J(A.decisions)).Set("tries", A.tries).Set("landed", A.landed).Set("unseen", A.unseen).Set("reverts", A.reverts).Set("revert_fees", A.revertFee).Set("results", d69J(A.res)).
		Set("fills", A.fills).Set("closed", A.exits).Set("realized_sol", A.realized).Set("realized_n", A.rz).Set("wins", A.wins).Set("refused", A.refused)
	if byJ != nil {
		J.Set("by_size", byJ)
	}
	return s
}
