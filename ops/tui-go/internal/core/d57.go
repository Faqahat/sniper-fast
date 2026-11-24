package core

// dip57 (dipmon-go-57, 11-20): BT1 / BT2 = "busy token" dip pre-send (the engine's ps57_bt.rs; the rule: src/bt.rs).
//
// BT LOG (always, when a kind's flag is on): PAPER, never part of the run total.
//   presend_live_bt_start    the configuration, the modes, the preload (the BT2 model's age, trees, self-test) and its verdict
//   presend_live_bt_win      one per armed state: which rule armed it, the window's end (dump / traded / expired), its tries and
//                            their bill, the overlap with our other kinds, the paper position (per rule and for either rule)
//   presend_live_bt_paper    one per dump: the cells +10 / +20 / +40 / next slot x 0.35 / 0.5 SOL, standard and crowding stress
//   presend_live_bt_hour     counters per PKT hour (the capacity numbers are taken from here)
//   run_end.presend_live.bt  the engine's totals
// The block sums the window and paper records themselves, per sequence: BT1 alone, BT2 alone, either rule (both together, one
// position per token). NET = the cells' sum - 0.0036 SOL per paper fill - the tries' bill (5,110 lamports each).
//
// BT LIVE (only with --presend-live-bt-live-allow on). Its real money is already in the generic places: the "bt1" / "bt2" rows
// of P&L BY ARM KIND (fills / realized / rent / failed tries, part of the run total) and the Trades table. This block adds:
//   presend_live_ledger_mode dip57 keys: each kind's mode (off | log | live) and every value now
//   presend_live_bt_arm      a live window armed
//   presend_live_bt_budget   a budget was reached: that kind went back to LOG by itself
//   presend_live_bt_cmp      a state that crossed or filled while live: the live story next to the paper cells of the same state
//                            (the landing row: same slot? how many positions behind the dump?)

import (
	"encoding/json"
	"strings"
)

var btRows = []string{"10", "20", "40", "-1"}
var btSeq = []string{"bt1", "bt2", "either"}

type d57Seq struct {
	Windows, ArmedSlots, Tries, Cost, Dumps, Blocked float64
	Fills                                            [4][2]float64
	Pnl, Stress                                      [4][2]float64 // SOL
	Other, OtherFills, OtherPnl                      float64
	Ends                                             *OCounter
	Gap                                              [2]float64
	// dip59: the same windows' paper at the reference limit 0.96 (a window at 0.96: its own cells; else its "alt" cells)
	R96Fills          [4][2]float64
	R96Pnl, R96Stress [4][2]float64
}

type d57Live struct {
	Arms                        int64
	Skips                       *OCounter
	LiveWins                    int64
	CmpN, CmpCross, CmpFill     int64
	Same, Later                 int64
	Pos                         []float64
	LiveReal                    float64 // lamports
	LiveN                       int64
	PaperNear, Paper20          float64 // SOL
	PaperNearN, PaperNoFill     int64
	Paper20N                    int64
	TokRatio, PriceChk          []float64
	SellOn, SellEarly, SellLate int64
	Exits                       *OCounter
	// dip61: fills of tries that carried a deadline after their armed slot; of them, landed after the slot they were signed for
	DlFills, DlLate int64
}

type d57BT struct {
	hasStart       bool
	cfg, loaded    map[string]any
	start          map[string]any
	modeStart      [2]string
	cut            float64
	failFee        float64
	seq            [3]d57Seq
	wins, papers   int64
	lateWins       int64
	dumpOnTime     int64
	dumpAll        int64
	refWait        []float64
	hours          int64
	lastHour       string
	atOnceMax      float64
	overCapSlots   float64
	slots, slotsA  float64
	states         float64
	modelAge       float64
	hasAge         bool
	live           [2]d57Live
	trips          []d55Trip
	tripKind       []string
	reloads, noRel int64
	end            map[string]any
	lastT          int64
	// dip59: a record named the entry limits (one is not 0.96); the newest limit per kind; reference-only paper records
	limSeen bool
	lim     [2]float64
	altOnly int64
	// dip60: a record named the holder skip ("skip_k"); per sequence the skipped windows by key and their paper +20 cells at 0.35
	// SOL (the paper is not filtered); the holders of the live fills (cmp records' fill.hold)
	hSeen    bool
	hWin     [3]*OCounter
	hFills   [3]float64
	hPnl     [3]float64
	hStress  [3]float64
	fTop1    []float64
	fBund    []float64
	fWould   int64
	wouldWin [3]float64
	// dip61: the engine's newest presend_live_bt_dl1 record (the slot+1 shadow's running counts, the dip61 values)
	dl1 map[string]any
}

func newD57BT() *d57BT {
	b := &d57BT{}
	for i := range b.seq {
		b.seq[i].Ends = NewOCounter()
	}
	for i := range b.hWin {
		b.hWin[i] = NewOCounter()
	}
	for i := range b.live {
		b.live[i].Skips = NewOCounter()
		b.live[i].Exits = NewOCounter()
	}
	return b
}

func btKindIdx(k string) int {
	if k == "bt2" {
		return 1
	}
	return 0
}

// d57Feed: one BT record (true: consumed).
func (D *D52Acc) d57Feed(ev string, line []byte) bool {
	if !strings.HasPrefix(ev, "presend_live_bt_") {
		return false
	}
	var o map[string]any
	if json.Unmarshal(line, &o) != nil {
		D.bad++
		return true
	}
	if D.bt == nil {
		D.bt = newD57BT()
	}
	b := D.bt
	t, _ := numOf(o["t"])
	if int64(t) > b.lastT {
		b.lastT = int64(t)
	}
	n := func(m map[string]any, k string) float64 { x, _ := numOf(m[k]); return x }
	flag := func(m map[string]any, k string) bool { x, _ := m[k].(bool); return x }
	members := func() ([3]bool, [3]bool) {
		arm, ppk := mapOf(o["arm"]), mapOf(o["paper_pos_k"])
		return [3]bool{flag(arm, "bt1"), flag(arm, "bt2"), true}, [3]bool{flag(ppk, "bt1"), flag(ppk, "bt2"), flag(o, "paper_pos")}
	}
	// dip60: the holder skip of sequence q ("" = not skipped / not named): BT1's / BT2's key, either = the record's "skip"
	hskip := func(q int) string {
		var k string
		if q < 2 {
			k, _ = mapOf(o["skip_k"])[btSeq[q]].(string)
		} else {
			k, _ = o["skip"].(string)
		}
		return k
	}
	switch ev {
	case "presend_live_bt_start":
		b.hasStart = true
		b.cfg = mapOf(o["cfg"])
		b.start = mapOf(o["values"])
		b.loaded = mapOf(o["loaded"])
		m := mapOf(o["mode"])
		b.modeStart[0], _ = m["bt1"].(string)
		b.modeStart[1], _ = m["bt2"].(string)
		b.cut = n(o, "cut")
		b.failFee = n(o, "fail_fee")
	case "presend_live_bt_preload":
		if ok, _ := o["ok"].(bool); ok {
			b.reloads++
			b.loaded = mapOf(o["loaded"])
		} else {
			b.noRel++
		}
	case "presend_live_bt_win":
		b.wins++
		mem, blk := members()
		as, tries, cost := n(o, "armed_slots"), n(o, "tries"), n(o, "try_cost")
		end, _ := o["end"].(string)
		_, hasOther := o["armed_other"].(string)
		other := hasOther || flag(o, "other_pos")
		for q := 0; q < 3; q++ {
			if !mem[q] {
				continue
			}
			s := &b.seq[q]
			if blk[q] {
				s.Blocked++
				continue
			}
			s.Windows++
			if k := hskip(q); k != "" {
				b.hWin[q].Add(k, 1)
			}
			if w, _ := o["would_skip"].(string); w != "" {
				b.wouldWin[q]++
			}
			s.ArmedSlots += as
			s.Tries += tries
			s.Cost += cost
			s.Ends.Add(end, 1)
			if other {
				s.Other++
			}
			if end == "dump" {
				s.Dumps++
				if as >= 1 && as <= 2 {
					s.Gap[int(as)-1]++
				}
			}
		}
		if mapOf(o["skip_k"]) != nil {
			b.hSeen = true
		}
		late := n(mapOf(o["late"]), "n")
		if late > 0 {
			b.lateWins++
		}
		if w, ok := numOf(o["ref_wait_ms"]); ok && len(b.refWait) < 50000 {
			b.refWait = append(b.refWait, w)
		}
		if end == "dump" {
			b.dumpAll++
			if late == 0 {
				b.dumpOnTime++
			}
		}
		k, _ := o["kind"].(string)
		lv := &b.live[btKindIdx(k)]
		if sk, ok := o["live_skip"].(string); ok && sk != "" {
			lv.Skips.Add(sk, 1)
		}
		if _, ok := numOf(o["w"]); ok {
			lv.LiveWins++
		}
	case "presend_live_bt_paper", "presend_live_bt_paper_alt":
		mem, blk := members()
		alt := mapOf(o["alt"])
		if lv, ok := numOf(o["limit"]); ok {
			b.limSeen = true
			k, _ := o["kind"].(string)
			b.lim[btKindIdx(k)] = lv
		}
		// dip59: the reference 0.96's cells: the "alt" ones, else the record's own
		r96 := mapOf(o["cells"])
		if alt != nil {
			r96 = mapOf(alt["cells"])
		}
		for q := 0; q < 3; q++ {
			if !mem[q] || blk[q] {
				continue
			}
			s := &b.seq[q]
			for r, row := range btRows {
				for z, sz := range []string{"0.35", "0.50"} {
					if c := mapOf(r96[row+"|"+sz]); c != nil && flag(c, "fill") {
						s.R96Fills[r][z]++
						s.R96Pnl[r][z] += n(c, "pnl")
						s.R96Stress[r][z] += n(c, "pnl_stress")
					}
				}
			}
		}
		if ev == "presend_live_bt_paper_alt" {
			b.altOnly++
			break
		}
		b.papers++
		cells := mapOf(o["cells"])
		_, otherFill := o["other_fill"].(map[string]any)
		for q := 0; q < 3; q++ {
			if !mem[q] || blk[q] {
				continue
			}
			s := &b.seq[q]
			for r, row := range btRows {
				for z, sz := range []string{"0.35", "0.50"} {
					c := mapOf(cells[row+"|"+sz])
					if c == nil || !flag(c, "fill") {
						continue
					}
					s.Fills[r][z]++
					s.Pnl[r][z] += n(c, "pnl")
					s.Stress[r][z] += n(c, "pnl_stress")
					if r == 1 && z == 0 && otherFill {
						s.OtherFills++
						s.OtherPnl += n(c, "pnl")
					}
					if r == 1 && z == 0 && hskip(q) != "" {
						b.hFills[q]++
						b.hPnl[q] += n(c, "pnl")
						b.hStress[q] += n(c, "pnl_stress")
					}
				}
			}
		}
	case "presend_live_bt_hour":
		b.hours++
		b.lastHour, _ = o["hour_pkt"].(string)
		a := mapOf(o["at_once"])
		b.atOnceMax = max(b.atOnceMax, n(a, "max"))
		b.overCapSlots += n(a, "over_cap_slots")
		b.slots += n(o, "slots")
		b.slotsA += n(o, "slots_armed")
		b.states += n(o, "states")
		if x, ok := numOf(o["model_age_h"]); ok {
			b.modelAge, b.hasAge = x, true
		}
	case "presend_live_bt_dl1":
		b.dl1 = o
	case "presend_live_bt_arm":
		k, _ := o["kind"].(string)
		b.live[btKindIdx(k)].Arms++
	case "presend_live_bt_budget":
		k, _ := o["kind"].(string)
		bu, _ := o["budget"].(string)
		w, _ := o["what"].(string)
		b.trips = append(b.trips, d55Trip{T: int64(t), Budget: bu, What: w})
		b.tripKind = append(b.tripKind, k)
		if len(b.trips) > 8 {
			b.trips = append([]d55Trip(nil), b.trips[len(b.trips)-8:]...)
			b.tripKind = append([]string(nil), b.tripKind[len(b.tripKind)-8:]...)
		}
	case "presend_live_bt_cmp":
		k, _ := o["kind"].(string)
		lv := &b.live[btKindIdx(k)]
		lv.CmpN++
		if mapOf(o["cross"]) != nil {
			lv.CmpCross++
		}
		if p20 := mapOf(o["paper_20"]); p20 != nil && flag(p20, "fill") {
			lv.Paper20N++
			lv.Paper20 += n(p20, "pnl")
		}
		f := mapOf(o["fill"])
		if f == nil {
			break
		}
		lv.CmpFill++
		if h := mapOf(f["hold"]); h != nil && len(b.fTop1) < 8192 {
			b.fTop1 = append(b.fTop1, n(h, "top1"))
			b.fBund = append(b.fBund, n(h, "bund"))
			if w, _ := f["would_skip"].(string); w != "" {
				b.fWould++
			}
		}
		if sa, ok := numOf(f["slots_after_cross"]); ok {
			if sa == 0 {
				lv.Same++
				if p, ok := numOf(f["pos_after_cross"]); ok {
					lv.Pos = append(lv.Pos, p)
				}
			} else {
				lv.Later++
			}
		}
		// dip61: a fill of a try that carried a longer deadline ("dl") and landed after the slot it was signed for ("late")
		if dl, ok := numOf(f["dl"]); ok && dl > 0 {
			lv.DlFills++
			if lt, ok := numOf(f["late"]); ok && lt > 0 {
				lv.DlLate++
			}
		}
		if x := mapOf(o["exit"]); x != nil {
			if w, ok := x["why"].(string); ok {
				lv.Exits.Add(w, 1)
			}
		}
		if c := mapOf(o["close"]); c != nil {
			if d, ok := numOf(c["sell_slots_after_fill"]); ok {
				xs := n(o, "exit_slots")
				switch {
				case d == xs:
					lv.SellOn++
				case d < xs:
					lv.SellEarly++
				default:
					lv.SellLate++
				}
			}
		}
		rz, okR := numOf(o["realized"])
		if okR {
			lv.LiveReal += rz
			lv.LiveN++
		}
		if pn := mapOf(o["paper_near"]); pn != nil && okR {
			if flag(pn, "fill") {
				lv.PaperNear += n(pn, "pnl")
				lv.PaperNearN++
			} else {
				lv.PaperNoFill++
			}
		}
		if vs := mapOf(o["vs_paper"]); vs != nil {
			if r, ok := numOf(vs["tokens_ratio"]); ok && len(lv.TokRatio) < 8192 {
				lv.TokRatio = append(lv.TokRatio, r)
			}
			if r, ok := numOf(vs["price_check"]); ok && len(lv.PriceChk) < 8192 {
				lv.PriceChk = append(lv.PriceChk, r)
			}
		}
	}
	return true
}

// d57End: run_end's bt object.
func (D *D52Acc) d57End(o map[string]any) {
	for _, m := range []map[string]any{o, mapOf(o["presend_live"])} {
		x := mapOf(m["bt"])
		if x == nil {
			continue
		}
		if _, ok := x["totals"]; !ok {
			continue
		}
		if D.bt == nil {
			D.bt = newD57BT()
		}
		D.bt.end = x
	}
}

// btMode: a kind's mode now: the newest ledger-mode value, else run_end's, else the start record's.
func (D *D52Acc) btMode(q int) string {
	k := btSeq[q]
	if c, ok := D.ctl[k]; ok && c.Val != "" {
		return c.Val
	}
	if b := D.bt; b != nil {
		if e, ok := mapOf(b.end["mode"])[k].(string); ok && e != "" {
			return e
		}
		if b.modeStart[q] != "" {
			return b.modeStart[q]
		}
	}
	return "log"
}

// btVal: a BT key's value now: the newest ledger-mode value, else the start record's.
func (D *D52Acc) btVal(k string) string {
	if c, ok := D.ctl[k]; ok && c.Val != "" {
		return c.Val
	}
	if b := D.bt; b != nil && b.start != nil {
		if x, ok := numOf(b.start[k]); ok {
			return G0(x)
		}
	}
	return ""
}

const btTrip = 0.0036 // SOL: a landed buy + a landed sell

func (s *d57Seq) net(r, z int) float64 { return s.Pnl[r][z] - btTrip*s.Fills[r][z] - s.Cost }
func (s *d57Seq) netStress(r, z int) float64 {
	return s.Stress[r][z] - btTrip*s.Fills[r][z] - s.Cost
}
func (s *d57Seq) net96(r, z int) float64 { return s.R96Pnl[r][z] - btTrip*s.R96Fills[r][z] - s.Cost }
func (s *d57Seq) netStress96(r, z int) float64 {
	return s.R96Stress[r][z] - btTrip*s.R96Fills[r][z] - s.Cost
}

// secBT: the BT LOG block (nil: the run has no BT record).
func (D *D52Acc) secBT() *D43Section {
	b := D.bt
	if b == nil {
		return nil
	}
	s := &D43Section{Key: "paper_bt", Title: "BT LOG (busy-token dip pre-send, kinds \"bt1\" / \"bt2\": PAPER from the window and paper records, never part of the run total)", JSON: &JObj{}, Tones: map[int]string{}}
	J := s.JSON
	sep := " " + G.Sep + " "
	head := "PAPER" + sep + "BT1 " + strings.ToUpper(D.btMode(0)) + sep + "BT2 " + strings.ToUpper(D.btMode(1))
	if cv := D.btVal("bt_cut"); cv != "" {
		head += " (cut " + cv + ")"
	} else if b.cut != 0 {
		head += " (cut " + G0(b.cut) + ")"
	}
	head += sep + "size " + orQ(D.btVal("bt_size")) + " SOL" + sep + orQ(D.btVal("bt_k")) + " tries per armed slot" + sep + "exit " + orQ(D.btVal("bt_exit_slots")) + " slots"
	s.Lines = append(s.Lines, head)
	pre := "preload not named: BT2 off, BT1 on the built-in numbers"
	if l := b.loaded; l != nil {
		ok, _ := l["ok"].(bool)
		switch {
		case ok:
			pre = "preload OK: " + icf(numF(l["trees"])) + " trees, fit days " + IC(int64(len(listOf(l["fit_days"]))))
			if bp, isS := l["built_pkt"].(string); isS && bp != "" {
				pre += ", built " + bp
			}
		default:
			why, _ := l["err"].(string)
			code, _ := l["bt2"].(string)
			pre = "preload: THE BT2 MODEL IS NOT IN USE (" + code + ": " + why + ")"
			s.Tones[len(s.Lines)] = "warn"
		}
		age, hasAge := b.modelAge, b.hasAge
		if !hasAge {
			age, hasAge = numOf(l["age_h"])
		}
		if hasAge {
			pre += sep + "model " + F(age, 1) + " h old"
			if age > 72 {
				pre += " (> 72 h: BT2 live is refused)"
				s.Tones[len(s.Lines)] = "warn"
			}
		}
		J.Set("preload_ok", ok)
	}
	if b.reloads+b.noRel > 0 {
		pre += sep + "reloaded " + IC(b.reloads) + " time(s)"
		if b.noRel > 0 {
			pre += ", " + IC(b.noRel) + " refused (the model in use stayed)"
		}
	}
	s.Lines = append(s.Lines, pre)
	J.Set("kind", "bt").Set("paper", true).Set("bt1", D.btMode(0)).Set("bt2", D.btMode(1)).Set("windows", b.wins).Set("papers", b.papers)
	// per sequence at 0.35 SOL: windows, armed slots, tries and bill, dumps, +20 fills / sum / net / stress net, +40 net, next-slot net
	s.Pre = append(s.Pre, len(s.Lines))
	s.Lines = append(s.Lines, PadRight("0.35 SOL", 16)+PadLeft("windows", 9)+PadLeft("armed slots", 13)+PadLeft("tries", 9)+PadLeft("bill SOL", 10)+PadLeft("dumps", 7)+PadLeft("fills +20", 11)+PadLeft("sum +20", 10)+
		PadLeft("NET +20", 10)+PadLeft("stress", 10)+PadLeft("NET +10", 10)+PadLeft("NET +40", 10)+PadLeft("NET next", 10))
	names := []string{"BT1 alone", "BT2 alone", "both together"}
	rows := []any{}
	for q := 0; q < 3; q++ {
		x := &b.seq[q]
		s.Pre = append(s.Pre, len(s.Lines))
		if q == 1 {
			s.Tones[len(s.Lines)] = "acc"
		}
		s.Lines = append(s.Lines, PadRight(names[q], 16)+PadLeft(icf(x.Windows), 9)+PadLeft(icf(x.ArmedSlots), 13)+PadLeft(icf(x.Tries), 9)+PadLeft(F(x.Cost, 4), 10)+PadLeft(icf(x.Dumps), 7)+PadLeft(icf(x.Fills[1][0]), 11)+
			PadLeft(FS(x.Pnl[1][0], 4), 10)+PadLeft(FS(x.net(1, 0), 4), 10)+PadLeft(FS(x.netStress(1, 0), 4), 10)+PadLeft(FS(x.net(0, 0), 4), 10)+PadLeft(FS(x.net(2, 0), 4), 10)+PadLeft(FS(x.net(3, 0), 4), 10))
		rows = append(rows, (&JObj{}).Set("seq", btSeq[q]).Set("windows", int64(x.Windows)).Set("armed_slots", int64(x.ArmedSlots)).Set("tries", int64(x.Tries)).Set("bill", PyFloat(round6(x.Cost))).Set("dumps", int64(x.Dumps)).
			Set("blocked_pos", int64(x.Blocked)).Set("fills_20_035", int64(x.Fills[1][0])).Set("sum_20_035", PyFloat(round6(x.Pnl[1][0]))).Set("net_20_035", PyFloat(round6(x.net(1, 0)))).
			Set("stress_net_20_035", PyFloat(round6(x.netStress(1, 0)))).Set("net_10_035", PyFloat(round6(x.net(0, 0)))).Set("net_40_035", PyFloat(round6(x.net(2, 0)))).Set("net_next_035", PyFloat(round6(x.net(3, 0)))).
			Set("fills_20_05", int64(x.Fills[1][1])).Set("net_20_05", PyFloat(round6(x.net(1, 1)))).Set("other", int64(x.Other)).Set("other_fills", int64(x.OtherFills)).Set("other_pnl", PyFloat(round6(x.OtherPnl))))
	}
	J.Set("rows", rows)
	e := &b.seq[2]
	s.Lines = append(s.Lines, "NET = the cells' sum - 0.0036 SOL per paper fill - the tries' bill (every dump caught at that landing row; says nothing about the catch rate)"+sep+"0.5 SOL at +20: BT1 "+FS(b.seq[0].net(1, 1), 4)+
		", BT2 "+FS(b.seq[1].net(1, 1), 4)+", both "+FS(e.net(1, 1), 4))
	// dip59: the entry limit per kind against the reference 0.96 (only once a record names a limit)
	if b.limSeen {
		l := "dip59 ENTRY LIMIT (0.35 SOL, +20 NET / stress NET; +40 NET):"
		lj := []any{}
		for q := 0; q < 3; q++ {
			x := &b.seq[q]
			name := names[q]
			if q < 2 && b.lim[q] != 0 {
				name += " " + G0(b.lim[q])
			}
			l += " " + name + " " + FS(x.net(1, 0), 4) + " / " + FS(x.netStress(1, 0), 4) + "; " + FS(x.net(2, 0), 4) + " (" + icf(x.Fills[1][0]) + " fills) vs 0.96 " + FS(x.net96(1, 0), 4) + " / " + FS(x.netStress96(1, 0), 4) + "; " + FS(x.net96(2, 0), 4) + " (" + icf(x.R96Fills[1][0]) + ")"
			if q < 2 {
				l += sep
			}
			lj = append(lj, (&JObj{}).Set("seq", btSeq[q]).Set("net_20_035", PyFloat(round6(x.net(1, 0)))).Set("net_20_035_096", PyFloat(round6(x.net96(1, 0)))).Set("stress_net_20_035_096", PyFloat(round6(x.netStress96(1, 0)))).
				Set("net_40_035_096", PyFloat(round6(x.net96(2, 0)))).Set("fills_20_035_096", int64(x.R96Fills[1][0])))
		}
		if b.altOnly > 0 {
			l += sep + IC(b.altOnly) + " dump(s) reached 0.96 only"
		}
		s.Lines = append(s.Lines, l)
		J.Set("limits", (&JObj{}).Set("bt1", PyFloat(b.lim[0])).Set("bt2", PyFloat(b.lim[1]))).Set("at_096", lj)
	}
	// dip60: the holder skip per sequence (only once a record names it): the skipped windows by key, their +20 cells (0.35 SOL)
	if b.hSeen {
		l := "dip60 HOLDER SKIP (the paper keeps every window; skipped ones at 0.35 SOL +20):"
		hj := []any{}
		for q := 0; q < 3; q++ {
			nt := b.hPnl[q] - btTrip*b.hFills[q]
			l += " " + names[q] + " " + counterKV(b.hWin[q]) + ", +20 " + icf(b.hFills[q]) + " fills NET " + FS(nt, 4) + " (stress " + FS(b.hStress[q], 4) + "); without them " + FS(b.seq[q].net(1, 0)-nt, 4)
			if q < 2 {
				l += sep
			}
			hj = append(hj, (&JObj{}).Set("seq", btSeq[q]).Set("fills_20_035", int64(b.hFills[q])).Set("net_20_035", PyFloat(round6(nt))).Set("stress_20_035", PyFloat(round6(b.hStress[q]))).
				Set("net_20_035_kept", PyFloat(round6(b.seq[q].net(1, 0)-nt))))
		}
		s.Lines = append(s.Lines, l)
		J.Set("hold_skip", hj)
	}
	if len(b.fTop1) > 0 || b.wouldWin[2] > 0 {
		l := "dip60 holders: windows the study's rule (BT1 top1 >= 20 % or bundle >= 30 %) would skip: BT1 " + icf(b.wouldWin[0]) + ", both " + icf(b.wouldWin[2])
		if len(b.fTop1) > 0 {
			l += sep + "live fills " + IC(int64(len(b.fTop1))) + ": top1 p50 " + F(quant(b.fTop1, 0.5), 1) + " % max " + F(quant(b.fTop1, 1), 1) + " %, bundle p50 " + F(quant(b.fBund, 0.5), 1) + " % max " + F(quant(b.fBund, 1), 1) + " %, would skip " + IC(b.fWould)
		}
		s.Lines = append(s.Lines, l)
	}
	// the overlap with our other kinds
	if e.Windows > 0 {
		l := "overlap: another kind of ours on the token at the arm " + icf(e.Other) + " of " + icf(e.Windows) + " windows (" + share1(e.Other, e.Windows) + ")" + sep + "paper +20 fills with a REAL fill of another kind within 10 slots: " +
			icf(e.OtherFills) + " of " + icf(e.Fills[1][0])
		if e.OtherFills > 0 {
			l += " (" + FS(e.OtherPnl, 4) + " SOL of the sum; NET without them " + FS(e.net(1, 0)-e.OtherPnl+btTrip*e.OtherFills, 4) + ")"
		}
		s.Lines = append(s.Lines, l)
		s.Lines = append(s.Lines, "window ends (both together): "+counterKV(e.Ends)+sep+"dump in the 1st / 2nd armed slot "+icf(e.Gap[0])+" / "+icf(e.Gap[1])+sep+"states the paper position blocked: BT1 "+icf(b.seq[0].Blocked)+
			", BT2 "+icf(b.seq[1].Blocked)+", both "+icf(e.Blocked))
	}
	// timing: late states, how long the engine waited for the previous slot's end
	if b.wins > 0 {
		l := "arm timing: windows with a late trade " + IC(b.lateWins) + " of " + IC(b.wins)
		if b.dumpAll > 0 {
			l += sep + "dump windows armed on time (no late trade) " + share1(float64(b.dumpOnTime), float64(b.dumpAll)) + " (gate: >= 80%)"
		}
		if p50, ok := d55Pct(b.refWait, 0.5); ok {
			p90, _ := d55Pct(b.refWait, 0.9)
			l += sep + "the executed feed entered the armed slot after our clock by p50 " + F(p50, 0) + " ms, p90 " + F(p90, 0) + " ms (no try is signed before)"
			J.Set("ref_wait_p50", PyFloat(round6(p50))).Set("ref_wait_p90", PyFloat(round6(p90)))
		}
		s.Lines = append(s.Lines, l)
	}
	if b.hours > 0 {
		l := "capacity (hour records): BT tokens armed at once max " + icf(b.atOnceMax) + sep + "slots over the cap " + icf(b.overCapSlots)
		if b.slots > 0 {
			l += sep + "slots with a token armed " + share1(b.slotsA, b.slots) + sep + "states judged " + icf(b.states)
		}
		s.Lines = append(s.Lines, l)
	}
	src := IC(b.wins) + " window record(s), " + IC(b.papers) + " paper record(s), " + IC(b.hours) + " hour record(s)"
	if b.lastHour != "" {
		src += ", newest " + b.lastHour + " PKT"
	}
	s.Lines = append(s.Lines, src)
	J.Set("late_windows", b.lateWins).Set("hour_records", b.hours).Set("at_once_max", int64(b.atOnceMax)).Set("over_cap_slots", int64(b.overCapSlots))
	if t := mapOf(b.end["totals"]); t != nil {
		l := "engine's run_end:"
		for q, k := range btSeq {
			m := mapOf(t[k])
			if m == nil {
				continue
			}
			w, _ := numOf(m["windows"])
			l += " " + names[q] + " " + icf(w) + " windows"
			if rs, ok := m["rows"].([]any); ok && len(rs) > 1 {
				r := mapOf(rs[1])
				f, _ := numOf(r["fills_035"])
				nt, _ := numOf(r["net_035"])
				l += ", +20 " + icf(f) + " fills NET " + FS(nt, 4)
			}
			l += ";"
		}
		fed, _ := numOf(b.end["fed"])
		dr, _ := numOf(b.end["dropped"])
		l += " trades fed " + icf(fed) + ", dropped " + icf(dr)
		s.Lines = append(s.Lines, l)
	}
	return s
}

// secBTLive: the BT LIVE block (nil: the run was not started with the interlock).
func (D *D52Acc) secBTLive(v *View) *D43Section {
	b := D.bt
	if b == nil {
		return nil
	}
	allow, _ := b.cfg["allow"].(bool)
	show := allow || mapOf(b.end["live"]) != nil
	for q := 0; q < 2; q++ {
		if b.live[q].Arms > 0 || b.live[q].CmpN > 0 || D.btMode(q) == "live" {
			show = true
		}
	}
	if !show {
		return nil
	}
	s := &D43Section{Key: "bt_live", Title: "BT LIVE (real busy-token tries; its money is the BT1 / BT2 rows of P&L BY ARM KIND and part of the run total)", JSON: &JObj{}, Tones: map[int]string{}}
	J := s.JSON
	sep := " " + G.Sep + " "
	val := func(k string) string { return orQ(D.btVal(k)) }
	night := "respected"
	if c, ok := D.ctl["bt_night"]; ok && c.Val == "on" {
		night = "NOT respected (bt_night on)"
	} else if !ok {
		if nv, _ := b.cfg["night"].(bool); nv {
			night = "NOT respected (bt_night on)"
		}
	}
	head := "BT1 " + strings.ToUpper(D.btMode(0)) + sep + "BT2 " + strings.ToUpper(D.btMode(1)) + sep + "size " + val("bt_size") + " SOL" + sep + val("bt_k") + " tries per armed slot" + sep + "exit " + val("bt_exit_slots") + " slots" +
		sep + "windows <= " + val("bt_max_windows") + sep + "positions <= " + val("bt_max_positions") + sep + "tries <= " + val("bt_tps") + "/s" + sep + "pause window " + night
	if b.failFee > 0 {
		head += sep + "a failed try ~" + IC(int64(b.failFee)) + " lamports"
	}
	s.Lines = append(s.Lines, head)
	if D.btMode(0) == "live" || D.btMode(1) == "live" {
		s.Tones[0] = "acc"
	}
	J.Set("kind", "bt").Set("bt1", D.btMode(0)).Set("bt2", D.btMode(1)).Set("size", optStr(D.btVal("bt_size"))).Set("k", optStr(D.btVal("bt_k")))
	kj := []any{}
	for q := 0; q < 2; q++ {
		name := strings.ToUpper(btSeq[q])
		lv := &b.live[q]
		var fills, fees, real int64
		for i := range v.Kinds {
			if v.Kinds[i].Kind == btSeq[q] {
				fills, fees, real = v.Kinds[i].Fills, v.Kinds[i].Fees, v.Kinds[i].Real
			}
		}
		bl := name + " " + strings.ToUpper(D.btMode(q)) + ": budgets used / limit: fills " + IC(fills) + " / " + val("bt_max_fills") + sep + "failed tries' fees " + feeS(fees)[1:] + " / " + val("bt_fee_budget") + " SOL" +
			sep + "realized " + SolS(real) + " vs loss cap " + val("bt_loss_cap") + " SOL"
		if mv := D.btVal("bt_minutes"); mv != "" && mv != "0" {
			bl += sep + "time limit " + mv + " min"
		}
		s.Lines = append(s.Lines, bl)
		l := "  windows armed " + IC(lv.Arms) + sep + "armed states with a live window " + IC(lv.LiveWins)
		if lv.Skips.Len() > 0 {
			l += sep + "not armed: " + counterKV(lv.Skips)
		}
		s.Lines = append(s.Lines, l)
		o := (&JObj{}).Set("kind", btSeq[q]).Set("mode", D.btMode(q)).Set("fills", fills).Set("fees", fees).Set("realized", real).Set("armed", lv.Arms).Set("live_states", lv.LiveWins).Set("not_armed", lv.Skips.JSON()).
			Set("compared", lv.CmpN).Set("crossed", lv.CmpCross).Set("filled", lv.CmpFill)
		if lv.CmpN > 0 {
			l := "  crossed while live " + IC(lv.CmpCross) + sep + "filled " + IC(lv.CmpFill)
			if lv.Paper20N > 0 {
				l += sep + "CATCH RATE " + share1(float64(lv.CmpFill), float64(lv.Paper20N)) + " of the " + IC(lv.Paper20N) + " paper +20 fills of the same states (gate: >= 60%)"
				o.Set("paper_20_fills", lv.Paper20N).Set("paper_20_pnl", PyFloat(round6(lv.Paper20)))
			}
			s.Lines = append(s.Lines, l)
		}
		if lv.CmpFill > 0 {
			l := "  LANDING ROW: in the dump's slot " + IC(lv.Same) + " of " + IC(lv.Same+lv.Later)
			if lv.Later > 0 {
				if lv.DlFills > 0 {
					l += " (" + IC(lv.Later) + " LATER: possible with dip61's bt_deadline_slots 1)"
				} else {
					l += " (" + IC(lv.Later) + " LATER: the slot deadline must make this impossible)"
					s.Tones[len(s.Lines)] = "warn"
				}
			}
			if p50, ok := d55Pct(lv.Pos, 0.5); ok {
				p75, _ := d55Pct(lv.Pos, 0.75)
				p90, _ := d55Pct(lv.Pos, 0.9)
				l += sep + "positions behind the dump p50 " + G0(p50) + ", p75 " + G0(p75) + ", p90 " + G0(p90) + " (gate: p50 <= 20, p75 <= 40; the paper assumes +20)"
				o.Set("pos_p50", PyFloat(p50)).Set("pos_p75", PyFloat(p75)).Set("pos_p90", PyFloat(p90))
			}
			if lv.DlFills > 0 {
				l += sep + "dip61 deadline + 1: " + IC(lv.DlFills) + " fills carried it, " + IC(lv.DlLate) + " landed a slot after the one they were signed for"
				o.Set("dl_fills", lv.DlFills).Set("dl_late", lv.DlLate)
			}
			s.Lines = append(s.Lines, l)
			if lv.SellOn+lv.SellEarly+lv.SellLate > 0 {
				l := "  SELL: landed in the fill's slot + the timer " + IC(lv.SellOn) + sep + "earlier " + IC(lv.SellEarly) + sep + "later " + IC(lv.SellLate) + " (gate: >= 90% on it, none earlier)"
				if lv.Exits.Len() > 0 {
					l += sep + "exits: " + counterKV(lv.Exits)
				}
				s.Lines = append(s.Lines, l)
			}
			if lv.LiveN > 0 {
				pl := "  LIVE vs PAPER on the same states: realized " + SolS(int64(lv.LiveReal)) + " over " + IC(lv.LiveN) + " fills"
				if lv.PaperNearN > 0 {
					pl += sep + "the paper cell at the row we really landed on " + IC(lv.PaperNearN) + " of them: " + FS(lv.PaperNear, 4) + " SOL before tx costs (" + FS(lv.PaperNear-btTrip*float64(lv.PaperNearN), 4) + " after 0.0036 a fill)"
				}
				if lv.PaperNoFill > 0 {
					pl += sep + IC(lv.PaperNoFill) + " of our fills where that paper cell did not fill"
				}
				if c50, ok := d55Pct(lv.PriceChk, 0.5); ok {
					lo, _ := d55Pct(lv.PriceChk, 0)
					hi, _ := d55Pct(lv.PriceChk, 1)
					pl += sep + "PRICE CHECK tokens bought / the paper's formula at the level we landed on: p50 " + F(c50, 4) + ", min " + F(lo, 4) + ", max " + F(hi, 4) + " (gate: within 1%)"
				}
				if r50, ok := d55Pct(lv.TokRatio, 0.5); ok {
					pl += sep + "against the paper cell's own landing level p50 " + F(r50, 4)
				}
				s.Lines = append(s.Lines, pl)
			}
			o.Set("same_slot", lv.Same).Set("later_slot", lv.Later).Set("sell_on", lv.SellOn).Set("sell_early", lv.SellEarly).Set("sell_late", lv.SellLate).Set("live_realized", int64(lv.LiveReal)).Set("live_n", lv.LiveN).
				Set("paper_near", PyFloat(round6(lv.PaperNear))).Set("paper_near_n", lv.PaperNearN).Set("paper_no_fill", lv.PaperNoFill)
		}
		kj = append(kj, o)
	}
	J.Set("kinds", kj)
	tj := []any{}
	for i, t := range b.trips {
		s.Tones[len(s.Lines)] = "warn"
		s.Lines = append(s.Lines, "BUDGET REACHED "+T12(float64(t.T), true)+": "+strings.ToUpper(b.tripKind[i])+" "+t.Budget+" ("+t.What+") -> back to LOG")
		tj = append(tj, (&JObj{}).Set("t", t.T).Set("kind", b.tripKind[i]).Set("budget", t.Budget).Set("what", t.What))
	}
	J.Set("trips", tj)
	// dip61: the try timing in force and the slot+1 shadow (nothing while the engine wrote nothing of dip61)
	if dl, dj := D.d61Lines(); dj != nil {
		s.Lines = append(s.Lines, dl...)
		J.Set("dip61", dj)
	}
	if lv := mapOf(b.end["live"]); lv != nil {
		for q := 0; q < 2; q++ {
			e := mapOf(lv[btSeq[q]])
			if e == nil {
				continue
			}
			get := func(k string) string {
				if x, ok := numOf(e[k]); ok {
					return icf(x)
				}
				return G.Dash
			}
			rz, _ := numOf(e["realized"])
			ff, _ := numOf(e["fee_failed"])
			s.Lines = append(s.Lines, "engine's run_end "+strings.ToUpper(btSeq[q])+": plans "+get("plans")+sep+"armed "+get("armed")+" (+"+get("updates")+" moved on)"+sep+"crossed "+get("crossed")+sep+"fills "+get("fills")+
				sep+"closed "+get("closed")+sep+"unsold "+get("unsold")+sep+"failed tries' fees "+feeS(int64(ff))[1:]+sep+"realized "+SolS(int64(rz))+sep+"budget trips "+get("budget_trips"))
		}
		if ns := mapOf(lv["not_sent"]); len(ns) > 0 {
			c := NewOCounter()
			for k, x := range ns {
				if f, ok := numOf(x); ok {
					c.Add(k, int64(f))
				}
			}
			s.Lines = append(s.Lines, "due tries NOT sent (both kinds): "+counterKV(c)+sep+"bt_ref_wait = the stale-reference guard (the executed feed had not entered the slot)")
		}
	}
	return s
}

func numF(v any) float64 { x, _ := numOf(v); return x }
func listOf(v any) []any { x, _ := v.([]any); return x }
