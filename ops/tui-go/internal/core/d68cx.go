package core

// dip68 (engine 12-07, dipmon-go-68): the CROWDEXIT block (the study's "B-deep", sniper-coordattack-1207). A run without a "crowdexit"
// key in its control file writes none of these fields / records: no block, the snapshot / JSON exactly as before.
//
//   presend_live_fill .crowdexit          a T2 / re-arm fill's verdict at our buy's position {name, mode, n, below, would_abort, k, set}
//                                         (.small_floor on the same record = HOLDFLOOR, rule B: the comparison)
//   presend_live_realized                 joined by "w" to the fill (as d65.go joins HOLDFLOOR): the SOL of would_abort vs pass fills
//   presend_attempt_land .crowdexit       a later try's verdict at its own landing (res ata_exists; in live a try the guard aborted:
//                                         res guard_abort, guard_abort {kind: "floors", ...})
//   presend_attempt .crowdexit            LIVE: a try that carried our snipe-guard {n_floors, max_viol, set, dropped?, reason?: "size"}
//   crowdexit_live                        going live: the guard check passed {ok, what, program, k, n} / failed {ok: false, err}
//   presend_live_ledger_mode dip68        the keys (crowdexit, crowdexit_k / _n / _floor / _band / _program / _allowlist) into D.ctl;
//                                         {ok: false, key: "crowdexit", err: "held"} = a "live" at the run's first read, HELD at log
//   run_end.dip68_crowdexit               the engine's totals
// Nothing here is consumed: the fills / tries / landings / realized stay the generic blocks' too.

import (
	"bytes"
	"encoding/json"
	"fmt"
	"sort"
	"strconv"
	"strings"
)

// d68Split: realized results of a set of fills (lamports): the sum, the losers' and the winners' parts.
type d68Split struct {
	fills, n, sum, loss, win, nLoss, nWin int64
}

func (s *d68Split) add(p int64) {
	s.n++
	s.sum += p
	switch {
	case p < 0:
		s.loss += p
		s.nLoss++
	case p > 0:
		s.win += p
		s.nWin++
	}
}

func (s *d68Split) json() *JObj {
	return (&JObj{}).Set("fills", s.fills).Set("realized_n", s.n).Set("realized", s.sum).Set("losers", s.nLoss).Set("loss", s.loss).Set("winners", s.nWin).Set("win", s.win)
}

type d68cxAcc struct {
	fill                                     [2]d68Split    // judged fills: [pass, would_abort]
	cell                                     [4]d68Split    // fills with a HOLDFLOOR verdict too: [neither, CROWDEXIT only, HOLDFLOOR only, both]
	w                                        map[int64]int8 // window -> its fill's verdict (0 pass / 1 would_abort)
	wc                                       map[int64]int8 // window -> its HOLDFLOOR cell
	kinds                                    map[string]int64
	modes                                    map[string]int64
	canFail                                  int64 // judged fills whose set had >= k members (a set that can fail; in live: a try with the guard)
	setSum                                   int64
	lands                                    int64
	landAbort                                int64
	landRes                                  map[string]int64
	tries, triesF, floors, dropped, sizeOnly int64
	maxViol                                  map[string]int64
	gAborts                                  map[string]int64 // presend_attempt_land res guard_abort with a crowdexit verdict: by guard_abort.kind
	liveOK, liveErr                          int64
	liveT                                    int64
	liveLast                                 map[string]any
	held                                     bool
	chT                                      int64 // the newest ok ledger-mode record with a crowdexit key
	refused                                  int64
	lastRef                                  string
	end                                      map[string]any
}

var (
	d68cxKey  = []byte(`"crowdexit"`)
	d68cxKeyP = []byte(`"crowdexit`)
)

func (D *D52Acc) d68cxa() *d68cxAcc {
	if D.d68cx == nil {
		D.d68cx = &d68cxAcc{w: map[int64]int8{}, wc: map[int64]int8{}, kinds: map[string]int64{}, modes: map[string]int64{}, landRes: map[string]int64{},
			maxViol: map[string]int64{}, gAborts: map[string]int64{}}
	}
	return D.d68cx
}

// d68cxFeed: the CROWDEXIT fields / records (true: consumed = crowdexit_live only; every other record is looked at, never consumed).
func (D *D52Acc) d68cxFeed(ev, line []byte) bool {
	switch string(ev) {
	case "crowdexit_live":
	case "presend_live_fill", "presend_attempt_land", "presend_attempt":
		if !bytes.Contains(line, d68cxKey) {
			return false
		}
	case "presend_live_ledger_mode":
		if !bytes.Contains(line, d68cxKeyP) {
			return false
		}
	case "presend_live_realized":
		if D.d68cx == nil || len(D.d68cx.w) == 0 {
			return false
		}
	default:
		return false
	}
	var o map[string]any
	if json.Unmarshal(line, &o) != nil {
		return false
	}
	A := D.d68cxa()
	w := int64(-1)
	if x, ok := numOf(o["w"]); ok {
		w = int64(x)
	}
	t := int64(0)
	if x, ok := numOf(o["t"]); ok {
		t = int64(x)
	}
	switch string(ev) {
	case "crowdexit_live":
		if ok, _ := o["ok"].(bool); ok {
			A.liveOK++
		} else {
			A.liveErr++
		}
		A.liveT, A.liveLast = t, o
		return true
	case "presend_live_ledger_mode":
		if ok, _ := o["ok"].(bool); !ok {
			k, _ := o["key"].(string)
			if !strings.HasPrefix(k, "crowdexit") || strings.HasPrefix(k, "crowdexit2") { // dip79: crowdexit2's refusals are its own block's (d79.go)
				return false
			}
			e, _ := o["err"].(string)
			if e == "held" {
				A.held = true
			} else {
				A.refused++
				A.lastRef = k + ": " + e
			}
			return false
		}
		m := mapOf(o["dip68"])
		if m == nil {
			return false
		}
		for k, v := range m {
			if !strings.HasPrefix(k, "crowdexit") {
				continue
			}
			if t > A.chT {
				A.chT = t
			}
			if s, _ := v.(string); k == "crowdexit" && s != "log" {
				A.held = false // "live" (or "off") after the hold
			}
		}
	case "presend_live_fill":
		c := mapOf(o["crowdexit"])
		if c == nil {
			return false
		}
		ab, _ := c["would_abort"].(bool)
		i := int8(0)
		if ab {
			i = 1
		}
		A.fill[i].fills++
		if w >= 0 {
			A.w[w] = i
		}
		kind, _ := o["kind"].(string)
		A.kinds[KindName(normKind(kind))]++
		if m, _ := c["mode"].(string); m != "" {
			A.modes[m]++
		}
		n, _ := numOf(c["n"])
		k, _ := numOf(c["k"])
		A.setSum += int64(n)
		if k > 0 && n >= k {
			A.canFail++
		}
		if s := mapOf(o["small_floor"]); s != nil {
			hf, _ := s["would_abort"].(bool)
			ci := int8(i)
			if hf {
				ci += 2
			}
			A.cell[ci].fills++
			if w >= 0 {
				A.wc[w] = ci
			}
		}
	case "presend_attempt_land":
		c := mapOf(o["crowdexit"])
		if c == nil {
			return false
		}
		A.lands++
		if ab, _ := c["would_abort"].(bool); ab {
			A.landAbort++
		}
		r, _ := o["res"].(string)
		A.landRes[orQ(r)]++
		if r == "guard_abort" {
			g := mapOf(o["guard_abort"])
			k, _ := g["kind"].(string)
			A.gAborts[orQ(k)]++
		}
	case "presend_attempt":
		c := mapOf(o["crowdexit"])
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
		if r, _ := c["reason"].(string); r == "size" {
			A.sizeOnly++
		}
		if mv, ok := numOf(c["max_viol"]); ok {
			A.maxViol[fmt.Sprint(mv)]++
		}
	case "presend_live_realized":
		p, ok := numOf(o["pnl"])
		if !ok || w < 0 {
			return false
		}
		if i, ok := A.w[w]; ok {
			A.fill[i].add(int64(p))
		}
		if ci, ok := A.wc[w]; ok {
			A.cell[ci].add(int64(p))
		}
	}
	return false
}

// d68cxEnd: run_end.dip68_crowdexit (the engine's totals).
func (D *D52Acc) d68cxEnd(o map[string]any) {
	for _, src := range []map[string]any{o, mapOf(o["presend_live"])} {
		if m := mapOf(src["dip68_crowdexit"]); m != nil {
			D.d68cxa().end = m
		}
	}
}

// d68Key: a dip68 key's value as the control file set it (the ledger-mode records), else the engine's run_end keys, else the default.
func (D *D52Acc) d68Key(k string, end map[string]any, def string) string {
	if c, ok := D.ctl[k]; ok && c.Val != "" {
		return c.Val
	}
	if v, ok := mapOf(end["keys"])[k]; ok && v != nil {
		b, _ := json.Marshal(v)
		return strings.Trim(string(b), `"`)
	}
	return def
}

func d68Pct(a, b int64) string {
	if b == 0 {
		return "-"
	}
	return fmt.Sprintf("%.0f%%", 100*float64(a)/float64(b))
}

func shortKey(s string) string {
	if len(s) > 12 {
		return s[:8] + ".."
	}
	return s
}

// secD68CX: the CROWDEXIT block (nil: no crowdexit field / record / key in the file).
func (D *D52Acc) secD68CX() *D43Section {
	A := D.d68cx
	_, keyed := D.ctl["crowdexit"]
	if A == nil && !keyed {
		return nil
	}
	if A == nil {
		A = (&D52Acc{}).d68cxa()
	}
	s := &D43Section{Key: "d68cx", Title: "CROWDEXIT (dip68, the study's B-deep: abort a T2 / re-arm buy when k of the top n small holders are below their floor at our landing)",
		JSON: &JObj{}, Tones: map[int]string{}}
	J := s.JSON
	sep := " " + G.Sep + " "
	end := A.end
	mode := D.d68Key("crowdexit", nil, "off")
	k, n := D.d68Key("crowdexit_k", end, "3"), D.d68Key("crowdexit_n", end, "8")
	fl, band := D.d68Key("crowdexit_floor", end, "0.9"), D.d68Key("crowdexit_band", end, "[0.5,3.0]")
	prog, al := D.d68Key("crowdexit_program", end, "CYBERjpcrxMLkZyuvP3D3aEKpvuTKHiwwU8cvT5TudiZ"), D.d68Key("crowdexit_allowlist", end, G.Dash)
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
			live = "verifying the guard (tries stay Lighthouse)"
		}
	}
	held := A.held
	if l, ok := end["live"].(string); ok && l != "" {
		switch {
		case l == "live":
			live = "ON CHAIN"
		case l == "verifying":
			live = "verifying the guard (tries stay Lighthouse)"
		case strings.HasPrefix(l, "refused"):
			live = "REFUSED (" + strings.TrimSpace(strings.TrimPrefix(strings.TrimPrefix(l, "refused"), ":")) + "): stays LOG"
		}
	}
	if h, ok := end["held"].(bool); ok {
		held = h
	}
	l := "CROWDEXIT " + upper(mode)
	if live != "" {
		l += " " + live
		if strings.HasPrefix(live, "REFUSED") {
			s.Tones[len(s.Lines)] = "warn"
		}
	}
	if held {
		l += " (live HELD at log: write \"log\", then \"live\")"
	}
	l += sep + "k " + k + " of the top " + n + " holders with " + d68Band(band) + "% (ours and the trigger out), floor " + fl +
		" x the signing bag" + sep + "guard " + shortKey(prog)
	if al != G.Dash && al != "null" {
		l += " allowlist " + shortKey(al)
	}
	if A.refused > 0 {
		l += sep + "refused " + IC(A.refused) + " (last " + A.lastRef + ")"
	}
	s.Lines = append(s.Lines, l)
	// the fills: the study's question (losers saved vs winners given up)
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
	l += ": would_abort " + IC(F1.fills) + " = " + d68Pct(F1.fills, judged) + " realized " + SolS(F1.sum) + " (" + IC(F1.n) + ")" + sep + "pass " + IC(F0.fills) +
		" realized " + SolS(F0.sum) + " (" + IC(F0.n) + ")" + sep + "set members avg " + avg + ", sets that can fail (>= k) " + IC(A.canFail)
	if ns, ok := numOf(end["no_set"]); ok && ns > 0 {
		l += ", fills without a set " + IC(int64(ns))
	}
	s.Lines = append(s.Lines, l)
	if F1.fills > 0 {
		l = "  if aborted: losers saved " + IC(F1.nLoss) + " " + SolS(-F1.loss) + sep + "winners given up " + IC(F1.nWin) + " " + SolS(F1.win) + sep + "NET of the aborts " + SolS(-F1.sum) +
			" (a later try may still fill: an upper bound)"
		if F1.n > 0 && F1.sum > 0 {
			s.Tones[len(s.Lines)] = "warn"
		}
		s.Lines = append(s.Lines, l)
	}
	cells := A.cell[0].fills + A.cell[1].fills + A.cell[2].fills + A.cell[3].fills
	if cells > 0 {
		c := func(i int) string {
			return IC(A.cell[i].fills) + " " + SolS(A.cell[i].sum) + " (" + IC(A.cell[i].n) + ")"
		}
		s.Lines = append(s.Lines, "  vs HOLDFLOOR (rule B small_floor) on the same "+IC(cells)+" fills: both abort "+c(3)+sep+"CROWDEXIT only "+c(1)+sep+"HOLDFLOOR only "+c(2)+sep+"neither "+c(0))
	}
	if A.lands > 0 || mode != "off" {
		l = "  landings judged " + IC(A.lands)
		if len(A.landRes) > 0 {
			l += " (" + flatCounts(A.landRes) + ")"
		}
		l += ": would_abort " + IC(A.landAbort) + " = " + d68Pct(A.landAbort, A.lands) + " (later tries at their own position: ata_exists = we had filled; in live the guard's aborts)"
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
		l = "  LIVE: tries with our guard " + IC(A.tries) + ", with floors " + IC(A.triesF) + " = " + d68Pct(A.triesF, A.tries) + ", floors per try " + fa +
			", floors dropped for size " + IC(A.dropped) + ", deadline only (size) " + IC(A.sizeOnly)
		if len(A.maxViol) > 0 {
			l += " (max_viol " + strings.Join(d68Keys(A.maxViol), " / ") + ")"
		}
		l += sep + "guard aborts " + IC(ga)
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
	if len(end) > 0 {
		s.Lines = append(s.Lines, "engine's run_end dip68_crowdexit: "+joinS(flatKV(end, ""), ", "))
	}
	J.Set("mode", mode).Set("live", optStr(live)).Set("held", held).Set("k", k).Set("n", n).Set("floor", fl).Set("band", band).Set("program", prog).
		Set("would_abort", F1.json()).Set("pass", F0.json()).Set("kinds", A.kinds).Set("modes", A.modes).Set("can_fail", A.canFail).Set("set_members", A.setSum).
		Set("holdfloor", (&JObj{}).Set("neither", A.cell[0].json()).Set("crowdexit_only", A.cell[1].json()).Set("holdfloor_only", A.cell[2].json()).Set("both", A.cell[3].json())).
		Set("lands", A.lands).Set("lands_would_abort", A.landAbort).Set("land_res", A.landRes).
		Set("tries", A.tries).Set("tries_with_floors", A.triesF).Set("floors", A.floors).Set("dropped", A.dropped).Set("size_only", A.sizeOnly).Set("guard_aborts", A.gAborts).
		Set("checks_ok", A.liveOK).Set("checks_failed", A.liveErr).Set("refused", A.refused)
	return s
}

// d68Band: "[0.5,3]" / "[0.5,3.0]" -> "0.5..3.0" (the band in % of the supply).
func d68Band(b string) string {
	var x []float64
	if json.Unmarshal([]byte(b), &x) != nil || len(x) != 2 {
		return b
	}
	f := func(v float64) string {
		s := strconv.FormatFloat(v, 'f', -1, 64)
		if !strings.Contains(s, ".") {
			s += ".0"
		}
		return s
	}
	return f(x[0]) + ".." + f(x[1])
}

// d68Keys: a map's keys in order.
func d68Keys[V any](m map[string]V) []string {
	ks := make([]string, 0, len(m))
	for k := range m {
		ks = append(ks, k)
	}
	sort.Strings(ks)
	return ks
}
