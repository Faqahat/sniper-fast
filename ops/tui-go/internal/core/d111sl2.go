// dip111: THE SELLER2 ARM block (the engine's ps111_sl2.rs): one score over 156 inputs for the three largest holders of every young coin; SELLER's own
// picks stand first in its ranking. It scores, ranks and logs; its sending part (ps112_sl2live.rs) is off by default.
//
// Records (all consumed here): sl2_status each minute (its numbers: files, picks, the paper of both ways, the load), sl2_file (a file loaded / refused /
// written, a hole, a dead part), sl2_load (a minute of what a live arm would have sent), sl2_would_fill (what a try there would have paid), sl2_pick,
// sl2_row, sl2_tries (for studies: only counted). run_end's "dip111_seller2" is the last word. Its paper never enters the run total. A journal without any of
// them = no block, no JSON key. The sending part's records (sl2_live_status, sl2_budget, sl2_caps, sl2_slot, sl2_skip) are read as SELLER's (d100sl1.go).
package core

import "strings"

var d111Spec = d90Spec{Kind: "sl2", Tick: "SL2", Name: "SELLER2"}

func init() {
	d90ByKind["sl2"], kindNames["sl2"], kindTags["sl2"] = &d111Spec, d111Spec.Name, d111Spec.Tick
	for k, n := range map[string]string{"sl2_model": "SELLER2 model", "sl2_table": "SELLER2 table", "sl2_state": "SELLER2 triers", "sl2_state_y": "SELLER2 traders", "sl2_save": "SELLER2 saves to"} {
		ctlNames[k], d90Paths[k] = n, true
	}
}

type d111Acc struct {
	d100Acc                 // the mode's words, the sending part (key "sl2")
	start    map[string]any // the start files as loaded
	files    map[string]map[string]any
	loads    []map[string]any // the last minutes of the load
	nPick    int64
	nWould   int64
	lastFill []map[string]any
}

func (D *D52Acc) d111() *d111Acc {
	if D.d111s == nil {
		D.d111s = &d111Acc{d100Acc: d100Acc{key: "sl2", bad: map[string]string{}}, files: map[string]map[string]any{}}
	}
	return D.d111s
}

func (D *D52Acc) d111Feed(ev string, line []byte) bool {
	A := D.d111()
	switch ev {
	case "sl2_pick":
		A.nPick++
		return true
	case "sl2_row", "sl2_tries":
		return true
	case "sl2_live_status", "sl2_budget", "sl2_caps", "sl2_slot", "sl2_skip":
		A.fed(ev[4:], line)
		return true
	}
	o := d90Decode(line)
	if o == nil {
		return true
	}
	switch ev {
	case "sl2_status":
		A.st = o
		A.nSt++
		A.say(o, d100Said{live: d90S(o["mode"]) == "live", held: d100B(o, "held"), why: d90S(o["why"])})
	case "sl2_load":
		if A.loads = append(A.loads, o); len(A.loads) > 60 {
			A.loads = A.loads[1:]
		}
	case "sl2_would_fill":
		if m := mapOf(o["pays"]); m["s"] != nil || m["s1"] != nil {
			A.nWould++
			if A.lastFill = append(A.lastFill, o); len(A.lastFill) > 5 {
				A.lastFill = A.lastFill[1:]
			}
		}
	case "sl2_file":
		ok := d100B(o, "ok")
		why := d90S(o["err"])
		if o["err"] == nil {
			why = "" // "thread died"
		}
		switch what := d90S(o["what"]); {
		case what == "hole":
			A.nHole++
			A.hole = d90S(o["why"]) + " at slot " + d90IC(o, "slot")
		case what == "saved":
			A.saveBad = ""
			if !ok {
				A.saveBad = why
			}
		case what == "own save": // (the control file's start file was taken instead)
		case ok && what == "start":
			A.start = o
			delete(A.bad, "state")
			delete(A.bad, "state_y")
		case ok:
			A.files[what] = o
			delete(A.bad, what)
		default:
			A.bad[what] = why
		}
	}
	return true
}

// d111End: run_end's "dip111_seller2"
func (D *D52Acc) d111End(o map[string]any, line []byte) {
	if mapOf(o["dip111_seller2"]) == nil && mapOf(mapOf(o["presend_live"])["dip111_seller2"]) == nil {
		return
	}
	raw := d90Decode(line)
	if raw == nil {
		raw = o
	}
	for _, rs := range []map[string]any{raw, mapOf(raw["presend_live"])} {
		if m := mapOf(rs["dip111_seller2"]); m != nil {
			D.d111().end = m
		}
	}
}

func (D *D52Acc) secD111Sl2() *D43Section {
	A := D.d111s
	if A == nil {
		return nil
	}
	S, src := A.st, "the last sl2_status"
	if A.end != nil && A.end["closed"] != nil {
		S, src = A.end, "run_end"
	}
	live, held, heldWhy, hot := A.mode(D)
	ttl := "PAPER only, never part of the run total"
	if hot {
		ttl = "its PAPER is never part of the run total, its live fills are"
	}
	s := &D43Section{Key: "d111seller2", Title: "SELLER2 (dip111 sl2: a second score for the sales SELLER's two models do not see; SELLER's own picks first; " + ttl + ")", JSON: &JObj{}, Tones: map[int]string{}}
	add := func(warn bool, l string) {
		if warn {
			s.Tones[len(s.Lines)] = "warn"
		}
		s.Lines = append(s.Lines, l)
	}
	sep := " " + G.Sep + " "
	for _, k := range d68Keys(A.bad) {
		switch why := A.bad[k]; {
		case why == "" || k == "arm died" || k == "thread died":
			add(true, "  "+strings.ToUpper(k)+": SELLER2 is off for this run ("+orQ(why)+")")
		case A.files[k] != nil:
			add(true, "  "+k+" REFUSED, the old one stays: "+why)
		default:
			add(true, "  "+k+" NOT LOADED, nothing is scored: "+why)
		}
	}
	if A.saveBad != "" {
		add(true, "  its records were NOT WRITTEN: "+A.saveBad)
	}
	num := func(m map[string]any, k string) int64 { x, _ := d90I(m, k); return x }
	fl := func(m map[string]any, k string) float64 { x, _ := numOf(m[k]); return x }
	mode := "LOG"
	if live {
		mode = "LIVE"
		if d100B(A.lst, "dry") {
			mode = "LIVE IN A DRY RUN (nothing is sent)"
		}
	} else if S != nil && d90S(S["mode"]) == "off" {
		mode = "OFF"
	}
	name := func(k string) string {
		if o := A.files[k]; o != nil {
			h := d90S(o["sha256"])
			if len(h) > 8 {
				h = h[:8]
			}
			return d90S(o["name"]) + " (" + h + "..)"
		}
		return "none"
	}
	l := mode + sep + "model " + name("model") + sep + "table " + name("table")
	switch {
	case S == nil:
		add(held, l+sep+"no status record yet")
	case !d100B(S, "ready"):
		add(true, l+sep+"NOT READY: nothing is scored")
	case num(S, "slot") < num(S, "warm_from"):
		add(false, l+sep+"warming up, "+IC(num(S, "warm_from")-num(S, "slot"))+" slots left")
	default:
		add(false, l)
	}
	if held {
		add(true, "  live HELD: "+heldWhy)
	}
	if o := A.start; o != nil {
		a, b := fl(o, "gap_h_y"), fl(o, "gap_h")
		if b > a {
			a, b = b, a
		}
		from := ""
		if v, ok := o["from"].([]any); ok && len(v) == 2 {
			from = " (traders: " + d90S(v[0]) + ", triers: " + d90S(v[1]) + ")"
		}
		x := "  start files " + F(a, 1) + " h old at its start" + from + sep + d90IC(o, "wallets") + " traders, " + d90IC(o, "triers") + " triers"
		if a > 2 {
			x += sep + "OVER 2 h: some of its picks differ (about 5 % at 2 h, 12 % at 11 h: REPLAY)"
		}
		add(a > 2, x)
	}
	A.live(D, add, live, hot, s)
	if S == nil {
		return s
	}
	tr, us, pk, pa := mapOf(S["tries"]), mapOf(S["us"]), mapOf(S["picks"]), mapOf(S["paper"])
	cl := num(S, "closed")
	per := func(x int64) string {
		if cl == 0 {
			return "?"
		}
		return F(float64(x)/float64(cl), 2)
	}
	if pk != nil {
		add(false, "  slots "+IC(cl)+sep+"rows scored "+d90IC(pk, "rows")+" ("+per(num(pk, "rows"))+" a slot)"+sep+"offers "+d90IC(pk, "offers")+" (SELLER's own "+d90IC(pk, "own")+") in "+d90IC(pk, "slots_with")+" slots"+sep+"slots with more than one coin "+d90IC(pk, "slots_more"))
	}
	dr, late := num(S, "tap_drop")+num(tr, "feed_dropped"), num(S, "closed_late")
	hole := ""
	if A.nHole > 0 {
		hole = " (last: " + A.hole + ")"
	}
	add(dr > 0 || num(S, "holes") > 0 || late*50 > cl, "  stream: trades "+d90IC(S, "trades")+sep+"tries of others "+d90IC(tr, "counted")+" ("+per(num(tr, "counted"))+" a slot), told without logs "+d90IC(tr, "feed_nologs")+sep+"dropped "+IC(dr)+", holes "+d90IC(S, "holes")+hole+sep+"picks too late "+IC(late))
	if us != nil {
		add(fl(us, "slot_max") > 20000, "  p50 / p99: a slot is over "+d95Pair(S, "ms_after_slot", 0)+" ms after the next one began"+sep+"its work "+d95Pair(us, "slot", 0)+" us a slot (longest "+F(fl(us, "slot_max"), 0)+"), behind SELLER's on the same thread")
	}
	main := orQ(d90S(pa["main"]))
	for _, w := range [][2]string{{"s", "tries good for slot s only"}, {"s1", "good for s and s+1"}} {
		m := mapOf(pa[w[0]])
		q := mapOf(m["all"])
		if q == nil {
			continue
		}
		own := mapOf(m["own"])
		t := "  PAPER, " + w[1]
		if w[0] == main {
			t += " (as set)"
		}
		add(false, t+": tried "+d90IC(q, "slots")+" slots, "+d90IC(q, "fills")+" fills ("+d90IC(q, "wins")+" won, "+d90IC(q, "early")+" early), net "+solU(fl(q, "net"), 4)+" / cautious "+solU(fl(q, "net_cautious"), 4)+", of it failed tries -"+F(fl(q, "fees"), 4)+sep+"SELLER's own picks in it: "+d90IC(own, "fills")+" fills, net "+solU(fl(own, "net"), 4))
	}
	// what a live arm would have sent: of the run / the last minutes
	if ld := mapOf(mapOf(pa[main])["load"]); ld != nil {
		say := func(o map[string]any) string {
			return "wanted " + d90IC(o, "wanted") + " slots, sent " + d90IC(o, "sent") + " (" + d90IC(o, "tries") + " tries, fees " + F(fl(o, "fees"), 4) + "), held back: a position open " + d90IC(o, "open") + ", other coin's tries " + d90IC(o, "other_coin") + ", just sold " + d90IC(o, "just_sold") + ", lane limit " + d90IC(o, "lane_limit") + " (" + d90IC(o, "tries_dropped") + " tries), fee cap " + d90IC(o, "fee_cap") + ", gave way " + d90IC(o, "give_way")
		}
		add(false, "  LOAD if live: "+say(ld))
		if n := len(A.loads); n > 0 {
			sum := map[string]any{}
			for _, o := range A.loads {
				for k, v := range mapOf(o[main]) {
					x, _ := numOf(v)
					y, _ := numOf(sum[k])
					sum[k] = x + y
				}
			}
			for k, v := range sum {
				if k != "fees" {
					sum[k] = int64(v.(float64))
				}
			}
			add(false, "    last "+IC(int64(n))+" minutes: "+say(sum))
		}
	}
	for _, o := range A.lastFill {
		m := d90S(o["mint"])
		if len(m) > 6 {
			m = m[:6]
		}
		p := mapOf(o["pays"])
		v, _ := p[main].([]any)
		if len(v) != 2 {
			continue
		}
		a, _ := numOf(v[0])
		b, _ := numOf(v[1])
		who := ""
		if d100B(o, "own") {
			who = " (SELLER's own pick)"
		}
		add(false, "  paper fill slot "+d90IC(o, "slot")+" "+m+": "+solU(a, 4)+" / "+solU(b, 4)+who)
	}
	lg := mapOf(S["log_mb"])
	if n := num(lg, "left_out"); n > 0 {
		add(false, "  journal: at most "+d90S(lg["a_day"])+" MB of inputs a day: "+IC(n)+" picks / rows without them")
	}
	add(false, "  source: "+src+" of "+IC(A.nSt)+" status records")
	for _, k := range d68Keys(S) {
		if k == "ev" || k == "t" {
			continue
		}
		s.JSON.Set(k, d90J(S[k]))
	}
	if hot || held {
		s.JSON.Set("mode_now", map[bool]string{true: "live", false: "log"}[live]).Set("live_held", held).Set("held_why", heldWhy)
	}
	s.JSON.Set("source", src)
	return s
}
