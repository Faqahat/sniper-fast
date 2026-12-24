// dip95: THE POOL ARM block (the engine's ps95_pp1.rs): paper buys on PumpSwap pools of pump tokens while listed rivals try them.
//
// The arm runs on its own stream and threads and writes pp1_* records: pp1_status each minute (its numbers), pp1_file (its list / model
// loaded or refused), pp1_feed (the stream started / silent / none / the thread died), pp1_pool, pp1_arm, pp1_window_end; run_end's
// "dip95_pool" is the last word. Its paper P&L is the common paper's row "pp1", never part of the run total. A journal without any of
// them = no block, no JSON key: dipmon-go-92's output.
package core

import "strings"

func init() { kindNames["pp1"] = "POOL" }

type d95PoolAcc struct {
	st, end              map[string]any
	nSt, nPool, nArm, nW int64
	nSlots               int64             // slots of the ended windows
	why                  map[string]int64  // window ends by why
	bad                  map[string]string // the list's / the model's last refusal ("" = loaded)
	feed                 string            // the stream's last trouble ("" = none)
	paper                map[string]any    // the common paper's newest row of the arm
}

func (D *D52Acc) d95() *d95PoolAcc {
	if D.d95p == nil {
		D.d95p = &d95PoolAcc{why: map[string]int64{}, bad: map[string]string{}}
	}
	return D.d95p
}

// d95Feed: the arm's own records (consumed: nobody else knows them)
func (D *D52Acc) d95Feed(ev string, line []byte) bool {
	switch ev {
	case "pp1_pool":
		D.d95().nPool++
	case "pp1_arm":
		D.d95().nArm++
	case "pp1_window_end":
		if o := d90Decode(line); o != nil {
			A := D.d95()
			A.nW++
			A.why[d90S(o["why"])]++
			lo, a := d90I(o, "lo")
			hi, b := d90I(o, "hi")
			if a && b && hi >= lo {
				A.nSlots += hi - lo + 1
			}
		}
	case "pp1_status":
		if o := d90Decode(line); o != nil {
			A := D.d95()
			A.st = o
			A.nSt++
			if f := mapOf(o["feed"]); f != nil {
				if silent, _ := f["silent"].(bool); !silent && strings.HasPrefix(A.feed, "SILENT") {
					A.feed = ""
				}
			}
		}
	case "pp1_file":
		if o := d90Decode(line); o != nil {
			why := ""
			if ok, _ := o["ok"].(bool); !ok {
				why = d90S(o["err"])
			}
			D.d95().bad[d90S(o["what"])] = why
		}
	case "pp1_feed":
		if o := d90Decode(line); o != nil {
			A := D.d95()
			ok, _ := o["ok"].(bool)
			switch what := d90S(o["what"]); {
			case ok:
				A.feed = ""
			case what == "silent":
				A.feed = "SILENT at slot " + d90IC(o, "slot")
			case what == "none":
				A.feed = "NONE (" + d90S(o["err"]) + ")"
			default:
				A.feed = what
			}
		}
	default:
		return false
	}
	return true
}

// d95Paper: the common paper's row of the arm (paper_status "arms"; looked at only once the arm has a record of its own)
func (D *D52Acc) d95Paper(line []byte) {
	if D.d95p == nil {
		return
	}
	rows, _ := d90Decode(line)["arms"].([]any)
	for _, r := range rows {
		if m := mapOf(r); m != nil && m["kind"] == "pp1" {
			D.d95p.paper = m
		}
	}
}

// d95End: run_end's "dip95_pool" (at the top level or under "presend_live")
func (D *D52Acc) d95End(o map[string]any, line []byte) {
	if mapOf(o["dip95_pool"]) == nil && mapOf(mapOf(o["presend_live"])["dip95_pool"]) == nil {
		return
	}
	raw := d90Decode(line)
	if raw == nil {
		raw = o
	}
	for _, rs := range []map[string]any{raw, mapOf(raw["presend_live"])} {
		if m := mapOf(rs["dip95_pool"]); m != nil {
			D.d95().end = m
		}
	}
}

func d95Pair(m map[string]any, k string, d int) string {
	a, _ := m[k].([]any)
	if len(a) != 2 {
		return "? / ?"
	}
	x, _ := numOf(a[0])
	y, _ := numOf(a[1])
	return F(x, d) + " / " + F(y, d)
}

func (D *D52Acc) secD95Pool() *D43Section {
	A := D.d95p
	if A == nil {
		return nil
	}
	S, src := A.st, "the last pp1_status"
	if A.end != nil && mapOf(A.end["feed"]) != nil {
		S, src = A.end, "run_end"
	}
	s := &D43Section{Key: "d95pool", Title: "POOL (dip95: PumpSwap pools of pump tokens while listed rivals try them; PAPER only, never part of the run total)", JSON: &JObj{}, Tones: map[int]string{}}
	add := func(warn bool, l string) {
		if warn {
			s.Tones[len(s.Lines)] = "warn"
		}
		s.Lines = append(s.Lines, l)
	}
	sep := " " + G.Sep + " "
	for _, w := range []string{"list", "model"} {
		if A.bad[w] != "" {
			add(true, "  its "+strings.ToUpper(w)+" WAS REFUSED: "+A.bad[w])
		}
	}
	if A.feed != "" {
		add(true, "  its stream: "+A.feed)
	}
	if S == nil {
		add(false, "no status record yet")
		return s
	}
	li, mo, fe, la := mapOf(S["list"]), mapOf(S["model"]), mapOf(S["feed"]), mapOf(S["late"])
	lok, _ := li["ok"].(bool)
	mok, _ := mo["ok"].(bool)
	state := func(ok bool) string {
		if ok {
			return "ok"
		}
		return "NOT USABLE"
	}
	mode := strings.ToUpper(d90S(S["mode"]))
	add(!lok || !mok, mode+sep+"list "+state(lok)+" ("+d90IC(li, "wallets")+" wallets, "+d90S(li["age_h"])+" h old)"+sep+"model "+state(mok)+func() string {
		if lok && mok {
			return ""
		}
		return ": NO DECISIONS"
	}())
	add(false, "  pools "+d90IC(S, "pools")+sep+"listed tries "+d90IC(S, "listed")+" of "+d90IC(S, "tries")+sep+"candidates "+d90IC(S, "cands")+", ON slots "+d90IC(S, "on")+" in "+d90IC(S, "windows")+" windows (open "+d90IC(S, "open")+")")
	if nu := mapOf(S["not_used"]); len(nu) > 0 {
		add(false, "  ON slots not used: "+d90SortedS(d90Sorted(nu), nil))
	}
	if A.nW > 0 {
		add(false, "  windows ended (whole file): "+IC(A.nW)+", "+IC(A.nSlots)+" slots: "+flatCounts(A.why))
	}
	dr, _ := d90I(fe, "drop")
	td, _ := d90I(fe, "tap_drop")
	add(dr > 0 || td > 0, "  stream: "+d90IC(fe, "rx")+" txs, dropped "+IC(dr)+", connections "+d90IC(fe, "conns")+", errors "+d90IC(fe, "errs")+sep+"silences "+d90IC(fe, "silences")+sep+"curve notes dropped "+IC(td))
	if ms := mapOf(S["ms"]); ms != nil {
		add(false, "  ms p50 / p99: decided "+d95Pair(ms, "before_decided_slot", 0)+" before its slot"+sep+"txs came "+d95Pair(ms, "after_slot_end", 0)+" after their slot's end"+sep+"late: listed tries "+d90IC(la, "listed")+
			", trades "+d90IC(la, "trades")+", slots closed by the clock "+d90IC(la, "forced_slots"))
	}
	if sp := mapOf(S["speed_us"]); sp != nil {
		add(false, "  own thread's work us p50 / p99: per tx "+d95Pair(sp, "tx", 1)+", per slot "+d95Pair(sp, "slot", 0)+sep+"pool state breaks "+d90IC(S, "chain_breaks"))
	}
	if p := A.paper; p != nil {
		n, _ := numOf(p["paper_sol"])
		g, _ := numOf(p["sigma_sol"])
		add(false, "  common paper: "+solU(n, 4)+" (+/- "+F(g, 4)+") on "+d90S(p["windows"])+" windows, would fill "+d90S(p["would_fills"])+sep+"a landing on pools was never measured: the curve's landing is borrowed")
	}
	add(false, "  source: "+src+" of "+IC(A.nSt)+" status records")
	for _, k := range d68Keys(S) {
		if k == "ev" || k == "t" {
			continue
		}
		s.JSON.Set(k, d90J(S[k]))
	}
	s.JSON.Set("windows_ended", A.nW)
	s.JSON.Set("window_slots", A.nSlots)
	s.JSON.Set("source", src)
	return s
}
