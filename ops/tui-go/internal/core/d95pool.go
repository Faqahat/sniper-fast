// dip95: THE POOL ARM block (the engine's ps95_pp1.rs): paper buys on PumpSwap pools of pump tokens while listed rivals try them.
//
// The arm runs on its own stream and threads and writes pp1_* records: pp1_status each minute (its numbers), pp1_file (its list / model
// loaded or refused), pp1_feed (the stream started / silent / none / the thread died), pp1_pool, pp1_arm, pp1_window_end; run_end's
// "dip95_pool" is the last word. Its paper P&L is the common paper's row "pp1", never part of the run total. A journal without any of
// them = no block, no JSON key: dipmon-go-92's output.
//
// STAGE 2, live (ps95_live.rs): pp1_try, pp1_land (each tx of ours seen), pp1_fill, pp1_exit, pp1_position, pp1_budget. "run_net" in
// pp1_land / pp1_position = the arm's own result so far (closed positions and every fee): its change goes into the RUN P&L (jPP1).
package core

import (
	"bytes"
	"strings"
)

func init() { kindNames["pp1"] = "POOL" }

type d95PoolAcc struct {
	st, end              map[string]any
	nSt, nPool, nArm, nW int64
	nSlots               int64             // slots of the ended windows
	why                  map[string]int64  // window ends by why
	bad                  map[string]string // the list's / the model's last refusal ("" = loaded)
	feed                 string            // the stream's last trouble ("" = none)
	paper                map[string]any    // the common paper's newest row of the arm
	live                 bool              // a record of the live path was seen
	nTry, nFill          int64
	cap                  string           // the cap that sent it back to log
	pos                  []map[string]any // its last positions
	stuck                []string         // tokens left in the wallet
}

// jPP1 (model.go's switch): the POOL arm's own result into the run's
func (M *Model) jPP1(line, ev []byte) {
	S := M.jcur()
	if string(ev) == "pp1_position" {
		r := S.kindRec("pp1")
		r.Fills++
		r.NReal++
		if n, ok := numAfter(line, `"net":`); ok && n > 0 {
			r.Wins++
		}
	}
	net, ok := numAfter(line, `"run_net":`)
	if !ok || net == S.PP1Net {
		return
	}
	d := net - S.PP1Net
	S.PP1Net = net
	S.PSRec = true
	S.PSRealized += d
	S.kindRec("pp1").Realized += d
	t := tOf(line)
	if !TimeOKi(t) {
		if t = S.CurT; t == 0 {
			t = M.CurT
		}
	}
	S.Buckets[floorDiv(t, minuteNS)] += d
}

// d95Live: the live path's records in the block
func (A *d95PoolAcc) d95Live(ev string, line []byte) {
	A.live = true
	switch ev {
	case "pp1_try":
		A.nTry++
	case "pp1_fill":
		A.nFill++
	case "pp1_budget":
		if o := d90Decode(line); o != nil {
			A.cap = d90S(o["why"])
		}
	case "pp1_position":
		if o := d90Decode(line); o != nil {
			if A.pos = append(A.pos, o); len(A.pos) > 5 {
				A.pos = A.pos[1:]
			}
			if d90S(o["exit"]) == "UNSOLD" {
				A.stuck = append(A.stuck, d90S(o["mint"])+" ("+d90IC(o, "tokens")+" tokens)")
			}
		}
	case "pp1_exit":
		if bytes.Contains(line, []byte(`"what":"not_ours"`)) {
			if o := d90Decode(line); o != nil {
				A.stuck = append(A.stuck, d90S(o["mint"])+" ("+d90IC(o, "tokens")+" tokens, not the arm's)")
			}
		}
	}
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
	case "pp1_try", "pp1_land", "pp1_fill", "pp1_exit", "pp1_position", "pp1_budget":
		D.d95().d95Live(ev, line)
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
	title := "PAPER only, never part of the run total"
	if A.live {
		title = "its LIVE result is in the run total, its paper is not"
	}
	s := &D43Section{Key: "d95pool", Title: "POOL (dip95: PumpSwap pools of pump tokens while listed rivals try them; " + title + ")", JSON: &JObj{}, Tones: map[int]string{}}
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
	if A.cap != "" {
		add(true, "  CAP REACHED ("+A.cap+"): back to LOG and held")
	}
	for _, x := range A.stuck {
		add(true, "  TOKENS IN THE WALLET, SELL BY HAND: "+x)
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
	if l := mapOf(S["live"]); l != nil && A.live {
		n, _ := d90I(l, "realized")
		f, _ := d90I(l, "fees_failed")
		add(false, "  LIVE: "+d90IC(l, "tries")+" tries, "+d90IC(l, "fills")+" fills ("+d90IC(l, "wins")+" won, "+d90IC(l, "open")+" open), net "+SolS(n)+" SOL, of it failed txs -"+Sol(f, true, 4, false)+sep+"landed: "+d90SortedS(d90Sorted(mapOf(l["res"])), nil))
		if sk := mapOf(l["skips"]); len(sk) > 0 {
			add(false, "  tries not sent: "+d90SortedS(d90Sorted(sk), nil))
		}
		sf, _ := d90I(l, "sell_fail")
		uf, _ := d90I(l, "unseen_fills")
		md, _ := d90I(l, "msg_drop")
		add(sf > 0 || md > 0, "  sales sent "+d90IC(l, "sells")+", repeated "+IC(sf)+", fills the stream did not show "+IC(uf)+sep+"a try is signed and handed over in "+d95Pair(l, "try_us", 0)+" us, "+d95Pair(l, "try_late_ms", 1)+" ms after its turn (p50 / p99)"+sep+"messages dropped "+IC(md))
	}
	for _, o := range A.pos {
		n, _ := d90I(o, "net")
		add(false, "  #"+d90IC(o, "n")+" "+d90S(o["mint"])+" "+d90S(o["exit"])+", held "+d90IC(o, "held")+" slots, net "+SolS(n)+" SOL")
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
