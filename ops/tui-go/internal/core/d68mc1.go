package core

// dip68 (engine 12-07, dipmon-go-68): the MC1 block = the copy of rival MCMC5fP2's dip arm (study sniper-mcmc1to1-1207). A run without an
// "mc1" key in its control file writes none of these records: no block, the snapshot / JSON exactly as before.
//
//   mc1_status        every minute: mode, held, budget, preload, core {mints, rows, gate_rows, fires, windows, open, papers}, creates, trades,
//                     windows, paper {n, fills, gross, days}, live {...}, keys {...}   (gross: SOL; realized / fee_failed: lamports)
//   mc1_arm           a window opened {mint, cw, lo, hi, fire_slot, score, x, overlap, w (live id | null), not_armed (why | null), mode}
//   mc1_window_end    a window ended;  mc1_preload {ok, path, cutoff_slot, built_unix, creators, payers, ledger} | {ok: false, err}
//   mc1_paper         every dump inside a window {mint, cw, slot, idx, seller, sol, vdrop, vpre, fills, gross, size, gate, offsets}: fills =
//                     the dump's expected fills, gross = the expected PAPER SOL at our measured landing, before costs
//   LIVE: presend_attempt kind "mc1" .mc1 {first_slot, tier, drop, size}; mc1_try_land {w, n, res, tier, ...}; mc1_fill {w, mint, sol_in,
//         mc1 {tier, spend, cw, ...}}; presend_live_realized kind "mc1" (joined by "w"); mc1_exit {w, why}; mc1_live_end {w, cw, why, sent,
//         land {slots, landed, empty, ...}}; mc1_budget {why, what}; run_end.dip68_mc1
//   presend_live_ledger_mode {dip68: {mc1: {mc1: mode, mc1_*: ..}}, was: {dip68: {mc1: {..}}}}: flattened into D.ctl (ctlNested)
// The STAGE 0 pass line of the study's SPEC (section 4: shadow value per fill >= 50% of PAPER over >= 500 would-fills) is a reading aid:
// the monitor shows the PAPER side and the count; the shadow side is the study's.

import (
	"bytes"
	"encoding/json"
	"fmt"
	"sort"
	"strings"
)

type d68mc1Day struct {
	windows, dumps int64
	fills, gross   float64
}

type d68mc1Acc struct {
	t0, t1                   int64
	status                   map[string]any
	pre                      map[string]any
	preOK, preErr            int64
	arms, liveArms, ends     int64
	armMode, overlap, notArm map[string]int64
	days                     map[string]*d68mc1Day
	papers, gate             int64
	pFills, pGross           float64
	paperCW                  map[int64][2]float64 // core window -> (expected fills, gross SOL)
	wCW                      map[int64]int64      // live window -> core window
	tries                    int64
	tryTier, landTier        map[string]int64
	landRes                  map[string]int64
	fills, solIn             int64
	fillTier                 map[string]int64
	fillW                    map[int64]string // live window -> its fill's tier
	real                     map[string]*d68Split
	realAll                  d68Split
	exits, liveEnds          map[string]int64
	lSlots, lLanded, lEmpty  int64
	budget, budgetWhat       string
	end                      map[string]any
}

var d68mc1Kind = []byte(`"kind":"mc1"`)

func (D *D52Acc) d68mc1a() *d68mc1Acc {
	if D.d68mc1 == nil {
		D.d68mc1 = &d68mc1Acc{armMode: map[string]int64{}, overlap: map[string]int64{}, notArm: map[string]int64{}, days: map[string]*d68mc1Day{},
			paperCW: map[int64][2]float64{}, wCW: map[int64]int64{}, tryTier: map[string]int64{}, landTier: map[string]int64{}, landRes: map[string]int64{},
			fillTier: map[string]int64{}, fillW: map[int64]string{}, real: map[string]*d68Split{}, exits: map[string]int64{}, liveEnds: map[string]int64{}}
	}
	return D.d68mc1
}

// pktDay: a ns time's PKT calendar day "MM-DD" ("" without a time).
func pktDay(t int64) string {
	if t <= 0 {
		return ""
	}
	return PyTime(float64(t)).Format("01-02")
}

func (A *d68mc1Acc) day(t int64) *d68mc1Day {
	k := pktDay(t)
	d := A.days[k]
	if d == nil {
		d = &d68mc1Day{}
		A.days[k] = d
	}
	return d
}

func tierOf(v any) string {
	if x, ok := numOf(v); ok {
		return fmt.Sprint(int64(x))
	}
	return "?"
}

// d68mc1Feed: the mc1_* records (consumed) and the MC1 kind's fields of tries / realized (looked at, never consumed).
func (D *D52Acc) d68mc1Feed(ev, line []byte) bool {
	mc1Rec := len(ev) > 4 && string(ev[:4]) == "mc1_"
	switch {
	case mc1Rec:
	case string(ev) == "presend_attempt":
		if !bytes.Contains(line, d68mc1Kind) {
			return false
		}
	case string(ev) == "presend_live_realized":
		if D.d68mc1 == nil || len(D.d68mc1.fillW) == 0 || !bytes.Contains(line, d68mc1Kind) {
			return false
		}
	default:
		return false
	}
	var o map[string]any
	if json.Unmarshal(line, &o) != nil {
		return mc1Rec
	}
	A := D.d68mc1a()
	t := int64(0)
	if x, ok := numOf(o["t"]); ok && x > 0 {
		t = int64(x)
		if A.t0 == 0 || t < A.t0 {
			A.t0 = t
		}
		if t > A.t1 {
			A.t1 = t
		}
	}
	w := int64(-1)
	if x, ok := numOf(o["w"]); ok {
		w = int64(x)
	}
	i64 := func(m map[string]any, k string) int64 { x, _ := numOf(m[k]); return int64(x) }
	switch string(ev) {
	case "mc1_status":
		A.status = o
	case "mc1_preload":
		A.pre = o
		if ok, _ := o["ok"].(bool); ok {
			A.preOK++
		} else {
			A.preErr++
		}
	case "mc1_arm":
		A.arms++
		A.day(t).windows++
		if m, _ := o["mode"].(string); m != "" {
			A.armMode[m]++
		}
		if ov, _ := o["overlap"].(string); ov != "" {
			A.overlap[ov]++
		}
		if na, _ := o["not_armed"].(string); na != "" {
			A.notArm[na]++
		}
		if w >= 0 {
			A.liveArms++
			A.wCW[w] = i64(o, "cw")
		}
	case "mc1_window_end":
		A.ends++
	case "mc1_paper":
		A.papers++
		f, _ := numOf(o["fills"])
		g, _ := numOf(o["gross"])
		A.pFills += f
		A.pGross += g
		d := A.day(t)
		d.dumps++
		d.fills += f
		d.gross += g
		if i64(o, "gate") > 0 {
			A.gate++
		}
		cw := i64(o, "cw")
		p := A.paperCW[cw]
		A.paperCW[cw] = [2]float64{p[0] + f, p[1] + g}
	case "presend_attempt":
		m := mapOf(o["mc1"])
		if m == nil {
			return false
		}
		A.tries++
		A.tryTier[tierOf(m["tier"])]++
		return false
	case "mc1_try_land":
		r, _ := o["res"].(string)
		A.landRes[orQ(r)]++
		if r == "ok" {
			A.landTier[tierOf(o["tier"])]++
		}
	case "mc1_fill":
		m := mapOf(o["mc1"])
		tr := tierOf(m["tier"])
		A.fills++
		A.fillTier[tr]++
		A.solIn += i64(o, "sol_in")
		if w >= 0 {
			A.fillW[w] = tr
			if _, ok := A.wCW[w]; !ok {
				if _, ok := numOf(m["cw"]); ok {
					A.wCW[w] = i64(m, "cw")
				}
			}
		}
	case "presend_live_realized":
		tr, ok := A.fillW[w]
		p, okp := numOf(o["pnl"])
		if !ok || !okp {
			return false
		}
		R := A.real[tr]
		if R == nil {
			R = &d68Split{}
			A.real[tr] = R
		}
		R.add(int64(p))
		A.realAll.add(int64(p))
		return false
	case "mc1_exit":
		if y, _ := o["why"].(string); y != "" {
			A.exits[y]++
		}
	case "mc1_live_end":
		if y, _ := o["why"].(string); y != "" {
			A.liveEnds[y]++
		}
		if w >= 0 {
			if _, ok := A.wCW[w]; !ok {
				A.wCW[w] = i64(o, "cw")
			}
		}
		if l := mapOf(o["land"]); l != nil {
			A.lSlots += i64(l, "slots")
			A.lLanded += i64(l, "landed")
			A.lEmpty += i64(l, "empty")
		}
	case "mc1_budget":
		A.budget, _ = o["why"].(string)
		A.budgetWhat, _ = o["what"].(string)
	}
	return mc1Rec
}

// d68mc1End: run_end.dip68_mc1 (the engine's totals).
func (D *D52Acc) d68mc1End(o map[string]any) {
	for _, src := range []map[string]any{o, mapOf(o["presend_live"])} {
		if m := mapOf(src["dip68_mc1"]); m != nil {
			D.d68mc1a().end = m
		}
	}
}

// ctlNested: a ledger-mode record's nested keys of one module (dip68 MC1 {"mc1": {"mc1": mode, "mc1_thr": ..}}, dip69 SCH {"sch": {"sch":
// mode, "sch_size": ..}}) into D.ctl, taken out of m: the mode (= the module's own key) always, every other key when it differs from the
// record's "was" (the engine writes the whole key set on each change). src: the record's dipNN key.
func (D *D52Acc) ctlNested(t int64, src, mod string, m map[string]json.RawMessage, was map[string]json.RawMessage) {
	raw, ok := m[mod]
	if !ok {
		return
	}
	var in map[string]json.RawMessage
	if json.Unmarshal(raw, &in) != nil {
		return // a plain value: the generic path
	}
	delete(m, mod)
	var w map[string]json.RawMessage
	_ = json.Unmarshal(was[mod], &w)
	ks := make([]string, 0, len(in)) // dipmon-go-72: sorted (a map's order is random; the change list keeps the last 12)
	for k := range in {
		ks = append(ks, k)
	}
	sort.Strings(ks)
	for _, k := range ks {
		v := in[k]
		now := fsVal(v)
		old, had := "", false
		if x, ok := w[k]; ok {
			old, had = fsVal(x), true
		}
		if k != mod && had && old == now {
			continue
		}
		D.ctl[k] = d52Ctl{Val: now, Src: src, T: t}
		if !had || old != now {
			D.change(d52Change{T: t, Key: k, Was: old, Now: now})
		}
	}
}

// secD68MC1: the MC1 block (nil: no mc1 record / field / key in the file).
func (D *D52Acc) secD68MC1() *D43Section {
	A := D.d68mc1
	_, keyed := D.ctl["mc1"]
	if A == nil && !keyed {
		return nil
	}
	if A == nil {
		A = (&D52Acc{}).d68mc1a()
	}
	s := &D43Section{Key: "d68mc1", Title: "MC1 (dip68: the MCMC5fP2 copy: young curve tokens scored every slot, a score >= thr arms the next 6 slots; PAPER = expected fills at our measured landing, before costs)",
		JSON: &JObj{}, Tones: map[int]string{}}
	J := s.JSON
	sep := " " + G.Sep + " "
	st := A.status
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
	if c, ok := D.ctl["mc1"]; ok && c.Val != "" {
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
	l := "MC1 " + upper(mode)
	held, _ := st["held"].(bool)
	if h, ok := A.end["held"].(bool); ok {
		held = h
	}
	if held {
		l += " (live HELD at log: write \"log\", then \"live\")"
	}
	budget := A.budget
	if b, _ := st["budget"].(string); b != "" {
		budget = b
	}
	if b, _ := A.end["budget"].(string); b != "" {
		budget = b
	}
	if budget != "" {
		l += " BUDGET " + budget
		if A.budgetWhat != "" {
			l += " (" + A.budgetWhat + ")"
		}
		l += ": back to LOG"
		s.Tones[len(s.Lines)] = "warn"
	}
	// the preload: the newest record (or the status's copy)
	pre := A.pre
	if pre == nil {
		pre = mapOf(st["preload"])
	}
	switch {
	case pre == nil:
		l += sep + "preload NOT loaded (nothing scored)"
		if mode != "off" {
			s.Tones[len(s.Lines)] = "warn"
		}
	case pre["ok"] == false:
		e, _ := pre["err"].(string)
		l += sep + "preload FAILED (" + e + ")"
		if iu, _ := pre["in_use"].(bool); iu {
			l += ", the old one stays"
		} else {
			s.Tones[len(s.Lines)] = "warn"
		}
	default:
		l += sep + "preload OK: creators " + IC(int64(d68Num(pre["creators"]))) + ", payers " + IC(int64(d68Num(pre["payers"]))) + ", ledger " + IC(int64(d68Num(pre["ledger"]))) +
			", cutoff slot " + IC(int64(d68Num(pre["cutoff_slot"])))
		if b, ok := numOf(pre["built_unix"]); ok && b > 0 {
			l += ", built " + T12Date(b*1e9, false)
		}
	}
	l += sep + "thr " + key("mc1_thr", "0.7") + sep + "tiers " + d68Tiers(key("mc1_tiers", "[[0.045,1.0],[0.08,1.5],[0.11,2.0]]"), key("mc1_size_base", "0.5"))
	if c := mapOf(st["core"]); c != nil {
		l += sep + "scorer: tokens " + IC(int64(d68Num(c["mints"]))) + ", rows " + IC(int64(d68Num(c["rows"]))) + ", gate rows " + IC(int64(d68Num(c["gate_rows"]))) +
			", fires " + IC(int64(d68Num(c["fires"])))
	}
	s.Lines = append(s.Lines, l)
	// the windows
	hours := float64(A.t1-A.t0) / 3.6e12
	perDay := 0.0
	if hours > 0.5 {
		perDay = float64(A.arms) / hours * 24
	}
	l = "  windows " + IC(A.arms)
	if perDay > 0 {
		l += fmt.Sprintf(" (%.0f / day over %.1f h)", perDay, hours)
	}
	l += ", ended " + IC(A.ends)
	if c := mapOf(st["core"]); c != nil {
		l += ", open " + IC(int64(d68Num(c["open"])))
	}
	if len(A.overlap) > 0 {
		l += sep + "on a token with another window of ours " + flatCounts(A.overlap)
	}
	if len(A.armMode) > 1 {
		l += sep + "by mode " + flatCounts(A.armMode)
	}
	s.Lines = append(s.Lines, l)
	// the paper per PKT day
	var dl []string
	jd := &JObj{}
	for _, d := range d68Keys(A.days) {
		x := A.days[d]
		name := d
		if name == "" {
			name = "?"
		}
		dl = append(dl, fmt.Sprintf("%s windows %s dumps %s, exp. fills %.1f, gross %+.4f", name, IC(x.windows), IC(x.dumps), x.fills, x.gross))
		jd.Set(name, (&JObj{}).Set("windows", x.windows).Set("dumps", x.dumps).Set("fills", x.fills).Set("gross", x.gross))
	}
	if len(dl) > 0 {
		s.Lines = append(s.Lines, "  PAPER by PKT day: "+strings.Join(dl, " | "))
	}
	perFill := 0.0
	if A.pFills > 0 {
		perFill = A.pGross / A.pFills
	}
	l = fmt.Sprintf("  STAGE 0 (log): dumps in windows %s (gate passed at an offset %s), expected fills %.1f of >= 500 (%s), PAPER gross %+.4f SOL = %+.4f per expected fill",
		IC(A.papers), IC(A.gate), A.pFills, d68PctF(A.pFills, 500), A.pGross, perFill)
	l += sep + "pass: the shadow value per fill >= 50% of it (" + fmt.Sprintf("%+.4f", perFill/2) + ") over >= 500, window precision vs his live tries >= 0.45 (study side)"
	s.Lines = append(s.Lines, l)
	// live
	lv := mapOf(st["live"])
	if A.liveArms > 0 || A.tries > 0 || A.fills > 0 || mode == "live" || len(A.notArm) > 0 || d68Num(lv["arms"]) > 0 {
		l = "  LIVE: arms " + IC(A.liveArms)
		if len(A.notArm) > 0 {
			l += " (not armed " + flatCounts(A.notArm) + ")"
		}
		if sp, ok := numOf(lv["superseded"]); ok && sp > 0 {
			l += ", taken over by T2 / re-arm " + IC(int64(sp))
		}
		if len(A.liveEnds) > 0 {
			l += sep + "ends " + flatCounts(A.liveEnds)
		}
		l += sep + "tries " + IC(A.tries)
		if len(A.tryTier) > 0 {
			l += " (" + d68TierCounts(A.tryTier) + ")"
		}
		if A.lSlots > 0 {
			l += fmt.Sprintf(", landed %.1f per armed slot (empty %s of %s)", float64(A.lLanded)/float64(A.lSlots), IC(A.lEmpty), IC(A.lSlots))
		}
		l += sep + "landings " + flatCounts(A.landRes)
		if len(A.landTier) > 0 {
			l += " (ok " + d68TierCounts(A.landTier) + ")"
		}
		s.Lines = append(s.Lines, l)
		// realized vs the paper of the same windows
		var pf, pg, pfAll float64
		for w, cw := range A.wCW {
			p := A.paperCW[cw]
			pfAll += p[0]
			if _, ok := A.fillW[w]; ok {
				pf += p[0]
				pg += p[1]
			}
		}
		l = "  fills " + IC(A.fills)
		if len(A.fillTier) > 0 {
			l += " (" + d68TierCounts(A.fillTier) + ")"
		}
		l += fmt.Sprintf(" vs the paper's expected fills of the live windows %.1f", pfAll) + sep + "REALIZED " + SolS(A.realAll.sum) + " (" + IC(A.realAll.n) + ", " + IC(A.realAll.nWin) + " W)"
		if len(A.real) > 1 {
			var ps []string
			for _, k := range d68Keys(A.real) {
				ps = append(ps, "t"+k+" "+SolS(A.real[k].sum)+" ("+IC(A.real[k].n)+")")
			}
			l += " [" + strings.Join(ps, ", ") + "]"
		}
		l += fmt.Sprintf(" vs PAPER of the same windows %+.4f (exp. fills %.1f)", pg, pf)
		if len(A.exits) > 0 {
			l += sep + "exits " + flatCounts(A.exits)
		}
		if A.realAll.n >= 150 && A.realAll.sum < 0 {
			s.Tones[len(s.Lines)] = "warn"
			l += " | STAGE 2 STOP RULE (150 fills, mean < 0)"
		}
		s.Lines = append(s.Lines, l)
		ff, _ := numOf(lv["fee_failed"])
		lf := key("mc1_max_fills", "150")
		l = "  budgets: fills " + IC(A.fills) + " / " + lf + sep + "failed-try fees " + F(ff/LAM, 4) + " / " + key("mc1_fee_cap", "0.3") + " SOL" + sep + "realized " + SolS(A.realAll.sum) +
			" vs loss cap " + key("mc1_loss_cap", "0.1") + " SOL" + sep + "k " + key("mc1_k", "12") + " per slot (send " + key("mc1_send", "base") + "), exit " + key("mc1_exit", "1") +
			" slot(s), cooldown " + key("mc1_cooldown", "2") + ", <= " + key("mc1_max_windows", "1") + " window(s), overlap " + key("mc1_overlap", "skip")
		s.Lines = append(s.Lines, l)
	}
	if len(A.end) > 0 {
		s.Lines = append(s.Lines, "engine's run_end dip68_mc1: "+joinS(flatKV(A.end, ""), ", "))
	}
	J.Set("mode", mode).Set("held", held).Set("budget", optStr(budget)).Set("preload_ok", A.preOK).Set("preload_err", A.preErr).Set("windows", A.arms).Set("per_day", perDay).
		Set("ends", A.ends).Set("overlap", A.overlap).Set("days", jd).Set("dumps", A.papers).Set("gate", A.gate).Set("paper_fills", A.pFills).Set("paper_gross", A.pGross).
		Set("paper_per_fill", perFill).Set("live_arms", A.liveArms).Set("not_armed", A.notArm).Set("tries", A.tries).Set("tries_tier", A.tryTier).Set("land_res", A.landRes).
		Set("lands_tier", A.landTier).Set("fills", A.fills).Set("fills_tier", A.fillTier).Set("sol_in", A.solIn).Set("realized", A.realAll.json()).Set("exits", A.exits).
		Set("live_ends", A.liveEnds)
	return s
}

// d68TierCounts: counts by tier "0" / "1" / "2" -> "t0 3 / t1 2 / t2 1".
func d68TierCounts(m map[string]int64) string {
	var out []string
	for _, k := range d68Keys(m) {
		out = append(out, "t"+k+" "+IC(m[k]))
	}
	return strings.Join(out, " / ")
}

func d68Num(v any) float64 { x, _ := numOf(v); return x }

func d68PctF(a, b float64) string {
	if b == 0 {
		return "-"
	}
	return fmt.Sprintf("%.0f%%", 100*a/b)
}

// d68Tiers: "[[0.045,1.0],[0.08,1.5]]" at base 0.5 -> "0.500 SOL at 4.5% / 0.750 SOL at 8.0%" (the vSOL drop each tier waits for).
func d68Tiers(tiers, base string) string {
	var ts [][]float64
	var b float64
	if json.Unmarshal([]byte(tiers), &ts) != nil || json.Unmarshal([]byte(base), &b) != nil {
		return tiers
	}
	var out []string
	for _, x := range ts {
		if len(x) == 2 {
			out = append(out, fmt.Sprintf("%.3f SOL at %.1f%%", b*x[1], 100*x[0]))
		}
	}
	return strings.Join(out, " / ")
}
