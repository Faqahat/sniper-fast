package core

// dip65 (engine 12-07, dipmon-go-65): the RUG GUARD block (dipmon-go-68 names: rule A = FLEETSHIELD, B = HOLDFLOOR, C = FRESHWHALE). A run without a dip65 key in its control file writes none of these fields /
// records: no block, the snapshot / JSON exactly as dipmon-go-63's.
//
//   presend_live_arm (kind rearm) .fleetra   rule A's verdict at the arm {fgn, fgp, key, dumper_launch, known_n, would_skip, mode, a1, a2, cov}
//   presend_live_arm (kind rearm) .nohist    rule C {would_skip} (r5.wh_dumps == 0; log only)
//   presend_live_skip why "rearm_fleet_fp"   rule A's LIVE skip (no window); every other re-arm skip carries .fleetra too (not counted here)
//   presend_live_fill .fleetra               a re-arm fill's window verdict at its arm; .small_floor {n, below, would_abort} rule B
//                                            (T2 / re-arm fills with a cascade verdict; log only)
//   presend_live_realized                    joined by "w" to the fill: the SOL of flagged vs unflagged windows
//   presend_attempt_land .small_floor        rule B on failed tries that carry a cascade verdict
//   rearm_fleetra_tipmap                     the tip map's loads / failures
//   run_end.dip65                            the engine's own totals
// The keys (rearm_fleetra, small_floor, rearm_nohist, rearm_fleetra_*) come through presend_live_ledger_mode {dip65: ...} into D.ctl.

import (
	"bytes"
	"encoding/json"
)

type d65Acc struct {
	arms, uncov, unjudged int64
	would                 [3]int64 // rule A would-skip at the arm: A1 only, A2 only, both
	skipped               [3]int64 // rule A LIVE skips: A1 only, A2 only, both
	flagW                 map[int64]bool
	fills, real, realN    [2]int64 // re-arm fills / their realized (lamports, count): [not flagged, flagged]
	bW                    map[int64]bool
	bFills, bReal, bRealN [2]int64 // rule B: fills / realized: [pass, would_abort]
	bLands, bLandAbort    int64
	cArms, cWould, cNone  int64
	cW                    map[int64]bool
	cFills, cReal, cRealN int64
	tipOK, tipErr         int64
	tipN, tipF            int64
	tipMsg                string
	end                   map[string]any
}

func (D *D52Acc) d65a() *d65Acc {
	if D.d65 == nil {
		D.d65 = &d65Acc{flagW: map[int64]bool{}, bW: map[int64]bool{}, cW: map[int64]bool{}}
	}
	return D.d65
}

var (
	d65Fleetra = []byte(`"fleetra"`)
	d65Floor   = []byte(`"small_floor"`)
	d65NoHist  = []byte(`"nohist"`)
	d65SkipA   = []byte(`"rearm_fleet_fp"`)
)

func d65Leg(m map[string]any) int {
	a1, _ := m["a1"].(bool)
	a2, _ := m["a2"].(bool)
	switch {
	case a1 && a2:
		return 2
	case a2:
		return 1
	}
	return 0
}

// d65Feed: the dip65 fields / records (true: consumed; arm / skip / fill / realized / landing records are looked at, never consumed).
func (D *D52Acc) d65Feed(ev, line []byte) bool {
	switch string(ev) {
	case "rearm_fleetra_tipmap":
	case "presend_live_arm":
		if !bytes.Contains(line, d65Fleetra) && !bytes.Contains(line, d65NoHist) {
			return false
		}
	case "presend_live_skip":
		if !bytes.Contains(line, d65SkipA) {
			return false
		}
	case "presend_live_fill", "presend_attempt_land":
		if !bytes.Contains(line, d65Fleetra) && !bytes.Contains(line, d65Floor) {
			return false
		}
	case "presend_live_realized":
		if D.d65 == nil {
			return false
		}
	default:
		return false
	}
	var o map[string]any
	if json.Unmarshal(line, &o) != nil {
		return false
	}
	A := D.d65a()
	w := int64(-1)
	if x, ok := numOf(o["w"]); ok {
		w = int64(x)
	}
	switch string(ev) {
	case "rearm_fleetra_tipmap":
		if ok, _ := o["ok"].(bool); ok {
			A.tipOK++
			if x, ok := numOf(o["accounts"]); ok {
				A.tipN = int64(x)
			}
			if x, ok := numOf(o["families"]); ok {
				A.tipF = int64(x)
			}
			A.tipMsg = ""
		} else {
			A.tipErr++
			A.tipMsg, _ = o["err"].(string)
		}
		return true
	case "presend_live_arm":
		if f := mapOf(o["fleetra"]); f != nil {
			A.arms++
			if cov, _ := f["cov"].(bool); !cov {
				A.uncov++
			} else if f["fgn"] == nil {
				A.unjudged++
			}
			if ws, _ := f["would_skip"].(bool); ws {
				A.would[d65Leg(f)]++
			}
		}
		if n := mapOf(o["nohist"]); n != nil {
			A.cArms++
			switch v := n["would_skip"].(type) {
			case bool:
				if v {
					A.cWould++
					if w >= 0 {
						A.cW[w] = true
					}
				}
			default:
				A.cNone++
			}
		}
	case "presend_live_skip":
		if why, _ := o["why"].(string); why == "rearm_fleet_fp" {
			A.skipped[d65Leg(mapOf(o["fleetra"]))]++
		}
	case "presend_live_fill":
		if f := mapOf(o["fleetra"]); f != nil && w >= 0 {
			i := 0
			if ws, _ := f["would_skip"].(bool); ws {
				i = 1
			}
			A.fills[i]++
			A.flagW[w] = i == 1
		}
		if s := mapOf(o["small_floor"]); s != nil && w >= 0 {
			ab, _ := s["would_abort"].(bool)
			i := 0
			if ab {
				i = 1
			}
			A.bFills[i]++
			A.bW[w] = ab
		}
		if A.cW[w] {
			A.cFills++
		}
	case "presend_attempt_land":
		if s := mapOf(o["small_floor"]); s != nil {
			A.bLands++
			if ab, _ := s["would_abort"].(bool); ab {
				A.bLandAbort++
			}
		}
	case "presend_live_realized":
		p, ok := numOf(o["pnl"])
		if !ok || w < 0 {
			return false
		}
		if f, ok := A.flagW[w]; ok {
			i := 0
			if f {
				i = 1
			}
			A.real[i] += int64(p)
			A.realN[i]++
		}
		if ab, ok := A.bW[w]; ok {
			i := 0
			if ab {
				i = 1
			}
			A.bReal[i] += int64(p)
			A.bRealN[i]++
		}
		if A.cW[w] {
			A.cReal += int64(p)
			A.cRealN++
		}
	}
	return false
}

// d65End: run_end.dip65 (the engine's totals).
func (D *D52Acc) d65End(o map[string]any) {
	for _, src := range []map[string]any{o, mapOf(o["presend_live"])} {
		if m := mapOf(src["dip65"]); m != nil {
			D.d65a().end = m
		}
	}
}

// secD65: the RUG GUARD block (nil: no dip65 field / record / key in the file).
func (D *D52Acc) secD65() *D43Section {
	A := D.d65
	_, keyed := D.ctl["rearm_fleetra"]
	if _, ok := D.ctl["small_floor"]; ok {
		keyed = true
	}
	if A == nil && !keyed {
		return nil
	}
	if A == nil {
		A = (&D52Acc{}).d65a()
	}
	mode := func(k string) string {
		if c, ok := D.ctl[k]; ok && c.Val != "" {
			return c.Val
		}
		if m, ok := A.end[k].(string); ok && m != "" {
			return m
		}
		return "off"
	}
	s := &D43Section{Key: "d65", Title: "FLEETSHIELD / HOLDFLOOR / FRESHWHALE (dip65 rug guard A / B / C: re-arm fleet skip, small-holder floor LOG, no-history LOG)", JSON: &JObj{}, Tones: map[int]string{}}
	J := s.JSON
	sep := " " + G.Sep + " "
	ma, mb, mc := mode("rearm_fleetra"), mode("small_floor"), mode("rearm_nohist")
	fgn := "10"
	if c, ok := D.ctl["rearm_fleetra_fgn_min"]; ok && c.Val != "" {
		fgn = c.Val
	}
	held := ""
	if r, ok := A.end["held"].(bool); ok && r {
		held = " (live HELD)"
	}
	// A
	l := "FLEETSHIELD " + upper(ma) + held + " (FGN >= " + fgn + " or launch-wallet dumper)" + sep + "re-arm arms judged " + IC(A.arms) +
		", would skip A1 " + IC(A.would[0]) + " / A2 " + IC(A.would[1]) + " / both " + IC(A.would[2]) +
		sep + "SKIPPED LIVE A1 " + IC(A.skipped[0]) + " / A2 " + IC(A.skipped[1]) + " / both " + IC(A.skipped[2])
	if A.uncov+A.unjudged > 0 {
		l += sep + "not covered " + IC(A.uncov) + ", A1 unjudged (no tip map) " + IC(A.unjudged)
	}
	if ma == "live" {
		s.Tones[len(s.Lines)] = "warn"
	}
	s.Lines = append(s.Lines, l)
	l = "  re-arm fills: flagged " + IC(A.fills[1]) + " realized " + SolS(A.real[1]) + " (" + IC(A.realN[1]) + ")" + sep + "not flagged " + IC(A.fills[0]) +
		" realized " + SolS(A.real[0]) + " (" + IC(A.realN[0]) + ")"
	if A.tipErr > 0 || A.tipOK > 0 {
		l += sep + "tip map " + IC(A.tipN) + " accounts / " + IC(A.tipF) + " families"
		if A.tipMsg != "" {
			l += " (last load FAILED: " + A.tipMsg + ")"
			s.Tones[len(s.Lines)] = "warn"
		}
	}
	s.Lines = append(s.Lines, l)
	J.Set("a", (&JObj{}).Set("mode", ma).Set("arms", A.arms).Set("would", (&JObj{}).Set("a1", A.would[0]).Set("a2", A.would[1]).Set("both", A.would[2])).
		Set("skipped", (&JObj{}).Set("a1", A.skipped[0]).Set("a2", A.skipped[1]).Set("both", A.skipped[2])).Set("uncovered", A.uncov).Set("a1_unjudged", A.unjudged).
		Set("fills", (&JObj{}).Set("flagged", A.fills[1]).Set("unflagged", A.fills[0])).Set("realized", (&JObj{}).Set("flagged", A.real[1]).Set("unflagged", A.real[0])).
		Set("tipmap", (&JObj{}).Set("accounts", A.tipN).Set("families", A.tipF).Set("loads", A.tipOK).Set("errors", A.tipErr)))
	// B
	s.Lines = append(s.Lines, "HOLDFLOOR "+upper(mb)+" (2+ small holders under their floor; LOG ONLY, no tx changes)"+sep+"fills would_abort "+IC(A.bFills[1])+" realized "+SolS(A.bReal[1])+
		" ("+IC(A.bRealN[1])+")"+sep+"pass "+IC(A.bFills[0])+" realized "+SolS(A.bReal[0])+" ("+IC(A.bRealN[0])+")"+sep+"failed tries with a verdict "+IC(A.bLands)+", would_abort "+IC(A.bLandAbort))
	J.Set("b", (&JObj{}).Set("mode", mb).Set("fills", (&JObj{}).Set("would_abort", A.bFills[1]).Set("pass", A.bFills[0])).
		Set("realized", (&JObj{}).Set("would_abort", A.bReal[1]).Set("pass", A.bReal[0])).Set("lands", A.bLands).Set("lands_would_abort", A.bLandAbort))
	// C
	s.Lines = append(s.Lines, "FRESHWHALE "+upper(mc)+" (re-arm, the largest holder has no dump history; LOG ONLY)"+sep+"arms "+IC(A.cArms)+", would skip "+IC(A.cWould)+
		" (no r5: "+IC(A.cNone)+")"+sep+"fills on them "+IC(A.cFills)+" realized "+SolS(A.cReal)+" ("+IC(A.cRealN)+")")
	J.Set("c", (&JObj{}).Set("mode", mc).Set("arms", A.cArms).Set("would_skip", A.cWould).Set("no_r5", A.cNone).Set("fills", A.cFills).Set("realized", A.cReal))
	if len(A.end) > 0 {
		kv := flatKV(A.end, "")
		s.Lines = append(s.Lines, "engine's run_end dip65: "+joinS(kv, ", "))
	}
	return s
}

func upper(s string) string { return string(bytes.ToUpper([]byte(s))) }

func joinS(v []string, sep string) string {
	var b bytes.Buffer
	for i, x := range v {
		if i > 0 {
			b.WriteString(sep)
		}
		b.WriteString(x)
	}
	return b.String()
}
