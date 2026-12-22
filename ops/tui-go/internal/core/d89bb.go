package core

// dip89 (engine 12-22, dipmon-go-89): the BUNDLEBAIT block (the bait-dump filters of the re-arm arm: rule A the launch run, key
// "bundlebait"; rule B the create-slot seller, keys "bundlebait_b" / "bundlebait_b_pct"). A run without a BUNDLEBAIT key at log / live
// writes none of these fields / records: no block, no row, the snapshot / JSON exactly as dipmon-go-87's.
//
//   presend_live_arm (kind rearm) .bundlebait   {a: {would_skip, cov, run_n, same, seller_in, holder_in, mode}, b: {would_skip, cov,
//                                               seller_cs, seller_own, holder_pct, thr, mode}} (only the part whose key is on)
//   presend_live_skip why "rearm_bundlebait" / "rearm_bundlebait_b"   the LIVE skips (no window)
//   presend_live_skip (fresh_holders / rearm_fleet_fp / rearm_nohist) .bundlebait   the verdicts on the windows the other arm-time
//                                               filters skipped (fresh holders and FLEETSHIELD are decided before BUNDLEBAIT, FRESHWHALE
//                                               after it: it skips many of the windows BUNDLEBAIT only logs)
//   presend_live_fill .bundlebait               a re-arm fill's window verdicts at its arm
//   presend_live_realized                       joined by "w" to the arm: the SOL the flagged windows' real fills made
//   run_end.dip89_bundlebait                    the engine's own totals
// The keys come through presend_live_ledger_mode {dip89: ...} into D.ctl (the generic reader).

import (
	"bytes"
	"encoding/json"
)

// d89Rule: one rule's counts.
type d89Rule struct {
	arms, would, uncov int64 // arm records judged, their would-skips, not covered
	skipped            int64 // LIVE skips
	flagW              map[int64]bool
	fills, real, realN [2]int64            // re-arm fills / their realized (lamports, count): [not flagged, flagged]
	onSkips            map[string][2]int64 // on the other filters' skip records, by reason: (records, would skip)
}

type d89Acc struct {
	a, b d89Rule
	seen bool
	end  map[string]any
}

func (D *D52Acc) d89a() *d89Acc {
	if D.d89 == nil {
		D.d89 = &d89Acc{a: d89Rule{flagW: map[int64]bool{}, onSkips: map[string][2]int64{}}, b: d89Rule{flagW: map[int64]bool{}, onSkips: map[string][2]int64{}}}
	}
	return D.d89
}

var (
	d89Field = []byte(`"bundlebait":`)
	d89SkipA = []byte(`"rearm_bundlebait"`)
	d89SkipB = []byte(`"rearm_bundlebait_b"`)
)

// d89Others: the other filters decided at the re-arm arm (their skip records carry BUNDLEBAIT's verdicts), in the block's order.
var d89Others = []struct{ why, name string }{{"rearm_nohist", "FRESHWHALE"}, {"fresh_holders", "fresh holders"}, {"rearm_fleet_fp", "FLEETSHIELD"}}

// d89Feed: the dip89 fields / records (arm / skip / fill / realized records are looked at, never consumed).
func (D *D52Acc) d89Feed(ev, line []byte) bool {
	switch string(ev) {
	case "presend_live_arm", "presend_live_fill":
		if !bytes.Contains(line, d89Field) {
			return false
		}
	case "presend_live_skip":
		if !bytes.Contains(line, d89Field) && !bytes.Contains(line, d89SkipA) && !bytes.Contains(line, d89SkipB) {
			return false
		}
	case "presend_live_realized":
		if D.d89 == nil {
			return false
		}
	default:
		return false
	}
	var o map[string]any
	if json.Unmarshal(line, &o) != nil {
		return false
	}
	w := int64(-1)
	if x, ok := numOf(o["w"]); ok {
		w = int64(x)
	}
	bbv := mapOf(o["bundlebait"])
	rules := func(A *d89Acc) []struct {
		r *d89Rule
		v map[string]any
	} {
		return []struct {
			r *d89Rule
			v map[string]any
		}{{&A.a, mapOf(bbv["a"])}, {&A.b, mapOf(bbv["b"])}}
	}
	switch string(ev) {
	case "presend_live_arm":
		if k, _ := o["kind"].(string); k != "rearm" || bbv == nil {
			return false
		}
		A := D.d89a()
		A.seen = true
		for _, x := range rules(A) {
			if x.v == nil {
				continue
			}
			x.r.arms++
			if cov, _ := x.v["cov"].(bool); !cov {
				x.r.uncov++
			}
			ws, _ := x.v["would_skip"].(bool)
			if ws {
				x.r.would++
			}
			if w >= 0 {
				x.r.flagW[w] = ws
			}
		}
	case "presend_live_skip":
		why, _ := o["why"].(string)
		if k, _ := o["kind"].(string); k != "rearm" {
			return false
		}
		switch why {
		case "rearm_bundlebait":
			A := D.d89a()
			A.seen = true
			A.a.skipped++
		case "rearm_bundlebait_b":
			A := D.d89a()
			A.seen = true
			A.b.skipped++
		default:
			if bbv == nil {
				return false
			}
			A := D.d89a()
			A.seen = true
			for _, x := range rules(A) {
				if x.v == nil {
					continue
				}
				c := x.r.onSkips[why]
				c[0]++
				if ws, _ := x.v["would_skip"].(bool); ws {
					c[1]++
				}
				x.r.onSkips[why] = c
			}
		}
	case "presend_live_fill":
		if bbv == nil || w < 0 {
			return false
		}
		A := D.d89a()
		for _, x := range rules(A) {
			if x.v == nil {
				continue
			}
			i := 0
			if ws, _ := x.v["would_skip"].(bool); ws {
				i = 1
			}
			x.r.fills[i]++
		}
	case "presend_live_realized":
		p, ok := numOf(o["pnl"])
		if k, _ := o["kind"].(string); !ok || w < 0 || k != "rearm" {
			return false
		}
		A := D.d89a()
		for _, r := range []*d89Rule{&A.a, &A.b} {
			if f, ok := r.flagW[w]; ok {
				i := 0
				if f {
					i = 1
				}
				r.real[i] += int64(p)
				r.realN[i]++
			}
		}
	}
	return false
}

// d89End: run_end.dip89_bundlebait (the engine's totals).
func (D *D52Acc) d89End(o map[string]any) {
	for _, src := range []map[string]any{o, mapOf(o["presend_live"])} {
		if m := mapOf(src["dip89_bundlebait"]); m != nil {
			D.d89a().end = m
		}
	}
}

// secD89BB: the BUNDLEBAIT block (nil: no dip89 field / record / key in the file).
func (D *D52Acc) secD89BB() *D43Section {
	A := D.d89
	_, keyed := D.ctl["bundlebait"]
	if _, ok := D.ctl["bundlebait_b"]; ok {
		keyed = true
	}
	if A == nil && !keyed {
		return nil
	}
	if A == nil {
		A = (&D52Acc{}).d89a()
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
	held := func(k string) string {
		if r, ok := A.end[k].(bool); ok && r {
			return " (live HELD)"
		}
		return ""
	}
	pct := "8.0"
	if c, ok := D.ctl["bundlebait_b_pct"]; ok && c.Val != "" {
		pct = c.Val
	}
	s := &D43Section{Key: "d89bb", Title: "BUNDLEBAIT (dip89 bait-dump filters of the re-arm arm: A the launch run, B the create-slot seller)", JSON: &JObj{}, Tones: map[int]string{}}
	sep := " " + G.Sep + " "
	one := func(tag, key, heldKey, what string, r *d89Rule) *JObj {
		m := mode(key)
		l := "BUNDLEBAIT " + tag + " " + upper(m) + held(heldKey) + " (" + what + ")" + sep + "re-arm arms judged " + IC(r.arms) + ", would skip " + IC(r.would) +
			" (not covered " + IC(r.uncov) + ")" + sep + "SKIPPED LIVE " + IC(r.skipped)
		if m == "live" {
			s.Tones[len(s.Lines)] = "warn"
		}
		s.Lines = append(s.Lines, l)
		s.Lines = append(s.Lines, "  re-arm fills: flagged "+IC(r.fills[1])+" realized "+SolS(r.real[1])+" ("+IC(r.realN[1])+")"+sep+"not flagged "+IC(r.fills[0])+
			" realized "+SolS(r.real[0])+" ("+IC(r.realN[0])+")")
		os := &JObj{}
		l = ""
		for _, e := range d89Others {
			c, ok := r.onSkips[e.why]
			if !ok {
				continue
			}
			if l != "" {
				l += sep
			}
			l += e.name + " " + IC(c[0]) + ", would skip " + IC(c[1])
			os.Set(e.why, (&JObj{}).Set("records", c[0]).Set("would_skip", c[1]))
		}
		if l != "" {
			s.Lines = append(s.Lines, "  on the windows another filter skipped (no fill to score): "+l)
		}
		return (&JObj{}).Set("mode", m).Set("arms", r.arms).Set("would_skip", r.would).Set("uncovered", r.uncov).Set("skipped", r.skipped).
			Set("fills", (&JObj{}).Set("flagged", r.fills[1]).Set("unflagged", r.fills[0])).Set("realized", (&JObj{}).Set("flagged", r.real[1]).Set("unflagged", r.real[0])).
			Set("realized_n", (&JObj{}).Set("flagged", r.realN[1]).Set("unflagged", r.realN[0])).Set("on_skips", os)
	}
	s.JSON.Set("a", one("A", "bundlebait", "held_a", ">= 3 wallets bought back-to-back right after the create, >= 3 on one fee setting, the dump's seller and the largest holder among them", &A.a))
	s.JSON.Set("b", one("B", "bundlebait_b", "held_b", "the dump's seller first bought in the create slot, not the creator / payer, the largest holder <= "+pct+"%", &A.b))
	if len(A.end) > 0 {
		kv := flatKV(A.end, "")
		s.Lines = append(s.Lines, "engine's run_end dip89_bundlebait: "+joinS(kv, ", "))
	}
	return s
}
