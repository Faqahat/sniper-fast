package core

// dip79 (engine 12-16, dipmon-go-71): the WIDE GUARD + BUY TABLE block. A run without a dip79 key in its control file writes none of
// these fields / records: no block, the snapshot / JSON exactly as before.
//
// CROWDEXIT2 (the second, wider holder set next to CROWDEXIT; ps79_cx2.rs)
//   presend_live_fill .crowdexit2          a T2 / re-arm fill's WIDE verdict {name, mode, n, below, would_abort, k, set, parts?, n_a?, k_a?,
//                                          below_a?, by?: "a" | "all", carried?: {n_floors, dropped}}
//   presend_live_realized                  joined by "w" to the fill: the SOL of the flagged (would_abort) and the passed fills
//   presend_attempt_land .crowdexit2       a later try's verdict at its own landing (ata_exists; a try our guard aborted: res guard_abort,
//                                          guard_abort.kind "floors" = the threshold over all, "floors_a" = group A's)
//   presend_attempt .crowdexit2            LIVE: a try that carried the wide set's guard {n_floors, max_viol, set, dropped?, cap?, group_a?}
//   crowdexit2_live                        going live: the guard check passed {ok, what, k, n, k_a, n_a, max_floors} / failed {ok: false, err}
//   presend_live_ledger_mode dip79         the keys (crowdexit2*, guard_max_floors, buy_alt, buy_alt_ab) go into D.ctl by the generic
//                                          reader (CONTROL STATE names every one); here: the hold, the refusals
// THE BUY'S LOOKUP TABLE and its landing A/B (ps79_alt.rs)
//   buy_alt_table                          the table read: {ok: true, table, n_addrs, frozen, taken, other, ll_need, ab, reload} / the
//                                          refusal or switch-off {ok: false, table, err, was_on}
//   presend_attempt / presend_attempt_land / presend_live_fill .alt   true = compiled with the table, false = the A/B's other half
//   run_end.dip79_crowdexit2 / dip79_buy_alt   the engine's totals
// Nothing here is consumed but crowdexit2_live and buy_alt_table: every other record stays the generic blocks' too.

import (
	"bytes"
	"encoding/json"
	"fmt"
	"sort"
	"strings"
)

// d79Cell: one arm of the landing A/B.
type d79Cell struct {
	tries, landed, unseen, same, fills int64
	idx                                []int64
	real                               d68Split
}

func (c *d79Cell) median() string {
	if len(c.idx) == 0 {
		return "-"
	}
	s := append([]int64(nil), c.idx...)
	sort.Slice(s, func(i, j int) bool { return s[i] < s[j] })
	return IC(s[len(s)/2])
}

func (c *d79Cell) json() *JObj {
	var med any
	if len(c.idx) > 0 {
		s := append([]int64(nil), c.idx...)
		sort.Slice(s, func(i, j int) bool { return s[i] < s[j] })
		med = s[len(s)/2]
	}
	return (&JObj{}).Set("tries", c.tries).Set("landed", c.landed).Set("unseen", c.unseen).Set("same_slot", c.same).Set("median_idx", med).Set("fills", c.fills).
		Set("realized_n", c.real.n).Set("realized", c.real.sum)
}

type d79Acc struct {
	// CROWDEXIT2
	fill                           [2]d68Split // judged fills: [pass, would_abort]
	w                              map[int64]int8
	kinds                          map[string]int64
	by                             map[string]int64 // the flagged fills by threshold: "a" (group A), "all"
	setSum, carried                int64
	lands, landAbort               int64
	landRes                        map[string]int64
	tries, triesF, floors, dropped int64
	gAborts                        map[string]int64
	liveOK, liveErr, liveT         int64
	liveLast                       map[string]any
	held                           bool
	chT                            int64
	refused                        int64
	lastRef                        string
	end                            map[string]any
	// the buy table
	tblT          int64
	tbl           map[string]any // the newest buy_alt_table record
	tblOK, tblBad int64
	ab            [2]d79Cell // [without the table, with it]
	abW           map[int64]int8
	endAlt        map[string]any
}

var (
	d79CxKey  = []byte(`"crowdexit2"`)
	d79AltKey = []byte(`"alt":`)
	d79DipKey = []byte(`"dip79"`)
)

func (D *D52Acc) d79a() *d79Acc {
	if D.d79 == nil {
		D.d79 = &d79Acc{w: map[int64]int8{}, kinds: map[string]int64{}, by: map[string]int64{}, landRes: map[string]int64{}, gAborts: map[string]int64{}, abW: map[int64]int8{}}
	}
	return D.d79
}

// d79Feed: the dip79 fields / records (true: consumed = crowdexit2_live, buy_alt_table; every other record is looked at, never consumed).
func (D *D52Acc) d79Feed(ev, line []byte) bool {
	switch string(ev) {
	case "crowdexit2_live", "buy_alt_table":
	case "presend_live_fill", "presend_attempt_land", "presend_attempt":
		if !bytes.Contains(line, d79CxKey) && !bytes.Contains(line, d79AltKey) {
			return false
		}
	case "presend_live_ledger_mode":
		if !bytes.Contains(line, d79DipKey) {
			return false
		}
	case "presend_live_realized":
		if D.d79 == nil || (len(D.d79.w) == 0 && len(D.d79.abW) == 0) {
			return false
		}
	default:
		return false
	}
	var o map[string]any
	if json.Unmarshal(line, &o) != nil {
		return false
	}
	A := D.d79a()
	w := int64(-1)
	if x, ok := numOf(o["w"]); ok {
		w = int64(x)
	}
	t := int64(0)
	if x, ok := numOf(o["t"]); ok {
		t = int64(x)
	}
	alt, hasAlt := o["alt"].(bool)
	arm := 0
	if alt {
		arm = 1
	}
	switch string(ev) {
	case "crowdexit2_live":
		if ok, _ := o["ok"].(bool); ok {
			A.liveOK++
		} else {
			A.liveErr++
		}
		A.liveT, A.liveLast = t, o
		return true
	case "buy_alt_table":
		if ok, _ := o["ok"].(bool); ok {
			A.tblOK++
		} else {
			A.tblBad++
		}
		A.tblT, A.tbl = t, o
		return true
	case "presend_live_ledger_mode":
		if ok, _ := o["ok"].(bool); !ok {
			k, _ := o["key"].(string)
			e, _ := o["err"].(string)
			if k == "crowdexit2" && e == "held" {
				A.held = true
			} else {
				A.refused++
				A.lastRef = k + ": " + e
			}
			return false
		}
		for k, v := range mapOf(o["dip79"]) {
			if !strings.HasPrefix(k, "crowdexit2") && k != "guard_max_floors" {
				continue
			}
			if t > A.chT {
				A.chT = t
			}
			if s, _ := v.(string); k == "crowdexit2" && s != "log" {
				A.held = false // "live" (or "off") after the hold
			}
		}
	case "presend_live_fill":
		if hasAlt {
			A.ab[arm].fills++
			if w >= 0 {
				A.abW[w] = int8(arm)
			}
		}
		c := mapOf(o["crowdexit2"])
		if c == nil {
			return false
		}
		ab, _ := c["would_abort"].(bool)
		i := int8(0)
		if ab {
			i = 1
			if b, _ := c["by"].(string); b != "" {
				A.by[b]++
			}
		}
		A.fill[i].fills++
		if w >= 0 {
			A.w[w] = i
		}
		kind, _ := o["kind"].(string)
		A.kinds[KindName(normKind(kind))]++
		n, _ := numOf(c["n"])
		A.setSum += int64(n)
		if mapOf(c["carried"]) != nil {
			A.carried++
		}
	case "presend_attempt_land":
		if hasAlt {
			if r, _ := o["res"].(string); r == "unseen" {
				A.ab[arm].unseen++
			} else {
				A.ab[arm].landed++
				s, ok1 := numOf(o["slot"])
				ss, ok2 := numOf(o["send_slot"])
				if ok1 && ok2 && s == ss {
					A.ab[arm].same++
				}
				if x, ok := numOf(o["idx"]); ok {
					A.ab[arm].idx = append(A.ab[arm].idx, int64(x))
				}
			}
		}
		c := mapOf(o["crowdexit2"])
		if c == nil {
			return false
		}
		A.lands++
		if ab, _ := c["would_abort"].(bool); ab {
			A.landAbort++
		}
		r, _ := o["res"].(string)
		A.landRes[orQ(r)]++
		if r == "guard_abort" && mapOf(c["carried"]) != nil {
			g := mapOf(o["guard_abort"])
			k, _ := g["kind"].(string)
			A.gAborts[orQ(k)]++
		}
	case "presend_attempt":
		if hasAlt {
			A.ab[arm].tries++
		}
		c := mapOf(o["crowdexit2"])
		if c == nil {
			return false
		}
		A.tries++
		nf, _ := numOf(c["n_floors"])
		if nf > 0 {
			A.triesF++
			A.floors += int64(nf)
		}
		if d, _ := numOf(c["dropped"]); d > 0 {
			A.dropped++
		}
	case "presend_live_realized":
		p, ok := numOf(o["pnl"])
		if !ok || w < 0 {
			return false
		}
		if i, ok := A.w[w]; ok {
			A.fill[i].add(int64(p))
		}
		if i, ok := A.abW[w]; ok {
			A.ab[i].real.add(int64(p))
		}
	}
	return false
}

// d79End: run_end.dip79_crowdexit2 / dip79_buy_alt (the engine's totals).
func (D *D52Acc) d79End(o map[string]any) {
	for _, src := range []map[string]any{o, mapOf(o["presend_live"])} {
		if m := mapOf(src["dip79_crowdexit2"]); m != nil {
			D.d79a().end = m
		}
		if m := mapOf(src["dip79_buy_alt"]); m != nil {
			D.d79a().endAlt = m
		}
	}
}

// secD79: the WIDE GUARD + BUY TABLE block (nil: no dip79 field / record / key in the file).
func (D *D52Acc) secD79() *D43Section {
	A := D.d79
	keyed := false
	for _, k := range []string{"crowdexit2", "guard_max_floors", "buy_alt", "buy_alt_ab"} {
		if _, ok := D.ctl[k]; ok {
			keyed = true
		}
	}
	if A == nil && !keyed {
		return nil
	}
	if A == nil {
		A = (&D52Acc{}).d79a()
	}
	s := &D43Section{Key: "d79", Title: "WIDE GUARD + BUY TABLE (dip79: CROWDEXIT2 = a second, wider holder set next to CROWDEXIT; buy_alt = the buy's lookup table and its landing A/B)",
		JSON: &JObj{}, Tones: map[int]string{}}
	J := s.JSON
	sep := " " + G.Sep + " "
	end := A.end
	mode := D.d68Key("crowdexit2", nil, "off")
	k, n := D.d68Key("crowdexit2_k", end, "4"), D.d68Key("crowdexit2_n", end, "16")
	fl, band := D.d68Key("crowdexit2_floor", end, "0.9"), D.d68Key("crowdexit2_band", end, "[0.3,3.0]")
	base, recent, rband := D.d68Key("crowdexit2_base", end, "band"), D.d68Key("crowdexit2_recent", end, "0"), D.d68Key("crowdexit2_recent_band", end, "[0.2,3.0]")
	ka, na := D.d68Key("crowdexit2_k_a", end, "0"), D.d68Key("crowdexit2_n_a", end, "8")
	maxf := D.d68Key("guard_max_floors", nil, "12")
	if v, ok := numOf(end["guard_max_floors"]); ok {
		if _, set := D.ctl["guard_max_floors"]; !set {
			maxf = Itoa(int64(v))
		}
	}
	// the live state: the newest guard check after the newest key change; the engine's run_end has the last word
	live := ""
	if mode == "live" {
		switch {
		case A.liveT > A.chT && A.liveLast != nil:
			if ok, _ := A.liveLast["ok"].(bool); ok {
				live = "ON CHAIN"
			} else {
				e, _ := A.liveLast["err"].(string)
				live = "REFUSED (" + e + "): stays LOG"
			}
		default:
			live = "verifying the guard (the tries stay as they are)"
		}
	}
	held := A.held
	if l, ok := end["live"].(string); ok && l != "" {
		switch {
		case l == "live":
			live = "ON CHAIN"
		case l == "verifying":
			live = "verifying the guard (the tries stay as they are)"
		case strings.HasPrefix(l, "refused"):
			live = "REFUSED (" + strings.TrimSpace(strings.TrimPrefix(strings.TrimPrefix(l, "refused"), ":")) + "): stays LOG"
		}
	}
	if h, ok := end["held"].(bool); ok {
		held = h
	}
	_, cxKeyed := D.ctl["crowdexit2"]
	cxAny := cxKeyed || A.fill[0].fills+A.fill[1].fills+A.lands+A.tries+A.liveOK+A.liveErr > 0 || len(end) > 0
	if cxAny {
		l := "CROWDEXIT2 " + upper(mode)
		if live != "" {
			l += " " + live
			if strings.HasPrefix(live, "REFUSED") {
				s.Tones[len(s.Lines)] = "warn"
			}
		}
		if held {
			l += " (live HELD at log: write \"log\", then \"live\")"
		}
		set := ""
		if base == "cx" {
			set = "CROWDEXIT's own set, then "
		}
		set += "the biggest holders of " + d68Band(band) + "% up to " + n + " members"
		if recent != "0" {
			set += ", then the " + recent + " most recent buyers of " + d68Band(rband) + "%"
		}
		rule := "abort at " + k + " below"
		if ka != "0" {
			rule += " OR " + ka + " of the first " + na + " (group A: needs guard v0.5)"
		}
		l += sep + set + sep + rule + ", floor " + fl + " x the signing bag" + sep + "floors a try carries at most (guard_max_floors) " + maxf
		s.Lines = append(s.Lines, l)
		F0, F1 := &A.fill[0], &A.fill[1]
		judged := F0.fills + F1.fills
		avg := "-"
		if judged > 0 {
			avg = fmt.Sprintf("%.1f", float64(A.setSum)/float64(judged))
		}
		l = "  fills judged " + IC(judged)
		if len(A.kinds) > 0 {
			l += " (" + flatCounts(A.kinds) + ")"
		}
		l += ": flagged (would_abort) " + IC(F1.fills) + " = " + d68Pct(F1.fills, judged) + sep + "of them wins " + IC(F1.nWin) + " " + SolS(F1.win) + ", losses " + IC(F1.nLoss) + " " + SolS(F1.loss) +
			sep + "NET of the flagged " + SolS(F1.sum) + " (" + IC(F1.n) + " closed)" + sep + "passed " + IC(F0.fills) + " realized " + SolS(F0.sum) + " (" + IC(F0.n) + ")" + sep + "set members avg " + avg
		if len(A.by) > 0 {
			l += sep + "flagged by: " + flatCounts(A.by)
		}
		if F1.n > 0 && F1.sum > 0 {
			s.Tones[len(s.Lines)] = "warn" // the flagged fills made money: aborting them would have cost it
		}
		s.Lines = append(s.Lines, l)
		if A.lands > 0 {
			l = "  landings judged " + IC(A.lands)
			if len(A.landRes) > 0 {
				l += " (" + flatCounts(A.landRes) + ")"
			}
			l += ": would_abort " + IC(A.landAbort) + " = " + d68Pct(A.landAbort, A.lands)
			s.Lines = append(s.Lines, l)
		}
		if A.tries > 0 || mode == "live" || A.liveOK+A.liveErr > 0 {
			fa := "-"
			if A.triesF > 0 {
				fa = fmt.Sprintf("%.1f", float64(A.floors)/float64(A.triesF))
			}
			ga := int64(0)
			for _, v := range A.gAborts {
				ga += v
			}
			l = "  LIVE: tries with the wide guard " + IC(A.tries) + ", with floors " + IC(A.triesF) + ", floors per try " + fa + ", tries with floors dropped (program cap / size) " + IC(A.dropped) +
				sep + "fills whose try carried it " + IC(A.carried) + sep + "guard aborts " + IC(ga)
			if len(A.gAborts) > 0 {
				l += " (" + flatCounts(A.gAborts) + ")"
			}
			l += sep + "guard checks passed " + IC(A.liveOK) + ", failed " + IC(A.liveErr)
			if A.liveLast != nil {
				if ok, _ := A.liveLast["ok"].(bool); !ok {
					e, _ := A.liveLast["err"].(string)
					l += " (last: " + e + ")"
					s.Tones[len(s.Lines)] = "warn"
				}
			}
			s.Lines = append(s.Lines, l)
		}
	}
	// THE BUY TABLE
	_, tKeyed := D.ctl["buy_alt"]
	_, abKeyed := D.ctl["buy_alt_ab"]
	abN := A.ab[0].tries + A.ab[1].tries + A.ab[0].landed + A.ab[1].landed
	tblState := "off"
	if tKeyed || abKeyed || A.tbl != nil || abN > 0 || len(A.endAlt) > 0 {
		tbl := D.d68Key("buy_alt", A.endAlt, "null")
		abOn := D.d68Key("buy_alt_ab", A.endAlt, "off")
		l := "BUY TABLE (key \"buy_alt\"): "
		switch {
		case tbl == "null" || tbl == "":
			l += "OFF (every try without a table)"
		case A.tbl == nil:
			tblState = "reading"
			l += shortKey(tbl) + " reading the table (the tries stay without it)"
		default:
			if ok, _ := A.tbl["ok"].(bool); ok {
				tblState = "on"
				na, _ := numOf(A.tbl["n_addrs"])
				taken, _ := A.tbl["taken"].([]any)
				other, _ := A.tbl["other"].([]any)
				fr := "NOT frozen (re-read every 30 s)"
				if f, _ := A.tbl["frozen"].(bool); f {
					fr = "FROZEN"
				}
				l += shortKey(tbl) + " ON" + sep + IC(int64(na)) + " addresses, " + Itoa(int64(len(taken))) + " taken by index (" + Itoa(int64(len(taken)*31-34)) + " bytes saved a try), " +
					Itoa(int64(len(other))) + " extra (a launch's buyback fee recipient)" + sep + fr
			} else {
				tblState = "refused"
				e, _ := A.tbl["err"].(string)
				l += shortKey(tbl) + " REFUSED (" + e + ")"
				if was, _ := A.tbl["was_on"].(bool); was {
					l += ": SWITCHED OFF"
				}
				l += sep + "the tries go without a table"
				s.Tones[len(s.Lines)] = "warn"
			}
		}
		if st, _ := A.endAlt["state"].(string); st != "" {
			l += sep + "engine's last state: " + st
		}
		l += sep + "A/B (key \"buy_alt_ab\") " + upper(abOn)
		if abOn == "on" {
			l += ": windows with id mod 4 = 2, 3 WITH the table, the others without"
		}
		s.Lines = append(s.Lines, l)
		if abN > 0 {
			s.Pre = append(s.Pre, len(s.Lines))
			s.Lines = append(s.Lines, PadRight("  landing A/B", 22)+PadLeft("tries", 9)+PadLeft("landed", 9)+PadLeft("unseen", 8)+PadLeft("same-slot", 11)+PadLeft("median idx", 12)+PadLeft("fills", 7)+PadLeft("realized", 11))
			for _, i := range []int{1, 0} {
				c := &A.ab[i]
				name := "  without the table"
				if i == 1 {
					name = "  WITH the table"
				}
				s.Pre = append(s.Pre, len(s.Lines))
				s.Lines = append(s.Lines, PadRight(name, 22)+PadLeft(IC(c.tries), 9)+PadLeft(IC(c.landed), 9)+PadLeft(IC(c.unseen), 8)+PadLeft(pct1(float64(c.same), float64(c.landed)), 11)+
					PadLeft(c.median(), 12)+PadLeft(IC(c.fills), 7)+PadLeft(SolS(c.real.sum), 11))
			}
			s.Lines = append(s.Lines, "  same-slot = landed in the slot the try was sent into"+sep+"median idx = the landed tries' place in their block (smaller = earlier)"+sep+
				"they are our normal tries: the measurement costs nothing")
		}
	}
	if A.refused > 0 {
		s.Tones[len(s.Lines)] = "warn"
		s.Lines = append(s.Lines, "refused dip79 keys "+IC(A.refused)+" (last "+A.lastRef+")")
	}
	if len(end) > 0 {
		s.Lines = append(s.Lines, "engine's run_end dip79_crowdexit2: "+joinS(flatKV(end, ""), ", "))
	}
	if len(A.endAlt) > 0 {
		s.Lines = append(s.Lines, "engine's run_end dip79_buy_alt: "+joinS(flatKV(A.endAlt, ""), ", "))
	}
	J.Set("crowdexit2", (&JObj{}).Set("mode", mode).Set("live", optStr(live)).Set("held", held).Set("k", k).Set("n", n).Set("floor", fl).Set("band", band).Set("base", base).
		Set("recent", recent).Set("recent_band", rband).Set("k_a", ka).Set("n_a", na).Set("guard_max_floors", maxf).
		Set("flagged", A.fill[1].json()).Set("passed", A.fill[0].json()).Set("flagged_by", d69J(A.by)).Set("kinds", d69J(A.kinds)).Set("set_members", A.setSum).
		Set("lands", A.lands).Set("lands_would_abort", A.landAbort).Set("land_res", d69J(A.landRes)).
		Set("tries", A.tries).Set("tries_with_floors", A.triesF).Set("floors", A.floors).Set("dropped", A.dropped).Set("fills_carried", A.carried).Set("guard_aborts", d69J(A.gAborts)).
		Set("checks_ok", A.liveOK).Set("checks_failed", A.liveErr)).
		Set("buy_alt", (&JObj{}).Set("table", optStr(d79Tbl(D.d68Key("buy_alt", A.endAlt, "")))).Set("state", tblState).Set("ab", D.d68Key("buy_alt_ab", A.endAlt, "off")).
			Set("loads", A.tblOK).Set("refusals", A.tblBad).Set("with", A.ab[1].json()).Set("without", A.ab[0].json())).
		Set("refused", A.refused)
	return s
}

// d79Tbl: the "buy_alt" key's value as a table address ("" for null / off).
func d79Tbl(v string) string {
	if v == "null" {
		return ""
	}
	return v
}
