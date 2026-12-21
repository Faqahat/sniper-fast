package core

// dip87 (engine 12-21, dipmon-go-87): the MC3 block = the MC1 arm (d68mc1.go) with the retrained scorer (81 trees, sha256 bf60f317..). The
// same records under mc3_* names, its tries / realized "kind": "mc3" (nested .mc3 {first_slot, tier, drop, size}), its ledger-mode records
// {dip87: {mc3: {mc3: mode, mc3_*: ..}}}, run_end.dip87_mc3. A run without an "mc3" key writes none of these: no block, the snapshot / JSON
// exactly as dipmon-go-74b's. Its realized results count in the run's P&L as every arm's (the generic presend_live_realized path); this block
// only looks at them.

import (
	"bytes"
	"encoding/json"
	"fmt"
	"strings"
)

type d87mc3Day struct {
	windows, dumps int64
	fills, gross   float64
}

type d87mc3Acc struct {
	t0, t1                   int64
	status                   map[string]any
	pre                      map[string]any
	preOK, preErr            int64
	arms, liveArms, ends     int64
	armMode, overlap, notArm map[string]int64
	days                     map[string]*d87mc3Day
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

var d87mc3Kind = []byte(`"kind":"mc3"`)

func (D *D52Acc) d87mc3a() *d87mc3Acc {
	if D.d87mc3 == nil {
		D.d87mc3 = &d87mc3Acc{armMode: map[string]int64{}, overlap: map[string]int64{}, notArm: map[string]int64{}, days: map[string]*d87mc3Day{},
			paperCW: map[int64][2]float64{}, wCW: map[int64]int64{}, tryTier: map[string]int64{}, landTier: map[string]int64{}, landRes: map[string]int64{},
			fillTier: map[string]int64{}, fillW: map[int64]string{}, real: map[string]*d68Split{}, exits: map[string]int64{}, liveEnds: map[string]int64{}}
	}
	return D.d87mc3
}

func (A *d87mc3Acc) day(t int64) *d87mc3Day {
	k := pktDay(t)
	d := A.days[k]
	if d == nil {
		d = &d87mc3Day{}
		A.days[k] = d
	}
	return d
}

// d87mc3Feed: the mc3_* records (consumed) and the MC3 kind's fields of tries / realized (looked at, never consumed).
func (D *D52Acc) d87mc3Feed(ev, line []byte) bool {
	mc3Rec := len(ev) > 4 && string(ev[:4]) == "mc3_"
	switch {
	case mc3Rec:
	case string(ev) == "presend_attempt":
		if !bytes.Contains(line, d87mc3Kind) {
			return false
		}
	case string(ev) == "presend_live_realized":
		if D.d87mc3 == nil || len(D.d87mc3.fillW) == 0 || !bytes.Contains(line, d87mc3Kind) {
			return false
		}
	default:
		return false
	}
	var o map[string]any
	if json.Unmarshal(line, &o) != nil {
		return mc3Rec
	}
	A := D.d87mc3a()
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
	case "mc3_status":
		A.status = o
	case "mc3_preload":
		A.pre = o
		if ok, _ := o["ok"].(bool); ok {
			A.preOK++
		} else {
			A.preErr++
		}
	case "mc3_arm":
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
	case "mc3_window_end":
		A.ends++
	case "mc3_paper":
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
		m := mapOf(o["mc3"])
		if m == nil {
			return false
		}
		A.tries++
		A.tryTier[tierOf(m["tier"])]++
		return false
	case "mc3_try_land":
		r, _ := o["res"].(string)
		A.landRes[orQ(r)]++
		if r == "ok" {
			A.landTier[tierOf(o["tier"])]++
		}
	case "mc3_fill":
		m := mapOf(o["mc3"])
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
	case "mc3_exit":
		if y, _ := o["why"].(string); y != "" {
			A.exits[y]++
		}
	case "mc3_live_end":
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
	case "mc3_budget":
		A.budget, _ = o["why"].(string)
		A.budgetWhat, _ = o["what"].(string)
	}
	return mc3Rec
}

// d87mc3End: run_end.dip87_mc3 (the engine's totals).
func (D *D52Acc) d87mc3End(o map[string]any) {
	for _, src := range []map[string]any{o, mapOf(o["presend_live"])} {
		if m := mapOf(src["dip87_mc3"]); m != nil {
			D.d87mc3a().end = m
		}
	}
}

// secD87MC3: the MC3 block (nil: no mc3 record / field / key in the file).
func (D *D52Acc) secD87MC3() *D43Section {
	A := D.d87mc3
	_, keyed := D.ctl["mc3"]
	if A == nil && !keyed {
		return nil
	}
	if A == nil {
		A = (&D52Acc{}).d87mc3a()
	}
	s := &D43Section{Key: "d87mc3", Title: "MC3 (dip87: MC1 with the retrained scorer, 81 trees: young curve tokens scored every slot, a score >= thr arms the next 6 slots; PAPER = expected fills at our measured landing, before costs)",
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
	if c, ok := D.ctl["mc3"]; ok && c.Val != "" {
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
	l := "MC3 " + upper(mode)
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
	l += sep + "thr " + key("mc3_thr", "0.7") + sep + "tiers " + d68Tiers(key("mc3_tiers", "[[0.045,1.0],[0.08,1.5],[0.11,2.0]]"), key("mc3_size_base", "0.5"))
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
		lf := key("mc3_max_fills", "150")
		l = "  budgets: fills " + IC(A.fills) + " / " + lf + sep + "failed-try fees " + F(ff/LAM, 4) + " / " + key("mc3_fee_cap", "0.3") + " SOL" + sep + "realized " + SolS(A.realAll.sum) +
			" vs loss cap " + key("mc3_loss_cap", "0.1") + " SOL" + sep + "k " + key("mc3_k", "12") + " per slot (send " + key("mc3_send", "base") + "), exit " + key("mc3_exit", "1") +
			" slot(s), cooldown " + key("mc3_cooldown", "2") + ", <= " + key("mc3_max_windows", "1") + " window(s), overlap " + key("mc3_overlap", "skip")
		s.Lines = append(s.Lines, l)
	}
	if len(A.end) > 0 {
		s.Lines = append(s.Lines, "engine's run_end dip87_mc3: "+joinS(flatKV(A.end, ""), ", "))
	}
	J.Set("mode", mode).Set("held", held).Set("budget", optStr(budget)).Set("preload_ok", A.preOK).Set("preload_err", A.preErr).Set("windows", A.arms).Set("per_day", perDay).
		Set("ends", A.ends).Set("overlap", A.overlap).Set("days", jd).Set("dumps", A.papers).Set("gate", A.gate).Set("paper_fills", A.pFills).Set("paper_gross", A.pGross).
		Set("paper_per_fill", perFill).Set("live_arms", A.liveArms).Set("not_armed", A.notArm).Set("tries", A.tries).Set("tries_tier", A.tryTier).Set("land_res", A.landRes).
		Set("lands_tier", A.landTier).Set("fills", A.fills).Set("fills_tier", A.fillTier).Set("sol_in", A.solIn).Set("realized", A.realAll.json()).Set("exits", A.exits).
		Set("live_ends", A.liveEnds)
	return s
}

