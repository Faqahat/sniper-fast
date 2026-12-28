// dip112: THE SWEEP ARM block (the engine's ps113_sw1.rs, ps114_sw1live.rs): the study's rule W5Q, its own names, paper, counts, limits and result, beside SELLER and SELLER2.
//
// Records (all consumed here): sw1_status each minute (its numbers: files, names, the paper, the load), sw1_file (a file loaded / refused / written, a hole, a dead thread), sw1_pick (a
// named coin-slot) and sw1_would (what a try there would have paid): for studies, only counted. run_end's "dip112_sweep" is the last word. Its paper never enters the run total, its live
// fills do. A journal without any of them = no block, no JSON key. The sending part's records (sw1_live_status, sw1_budget, sw1_caps, sw1_slot, sw1_skip) are read as SELLER's (d100sl1.go).
package core

import (
	"encoding/json"
	"strings"
)

var d112Spec = d90Spec{Kind: "sw1", Tick: "SW1", Name: "SWEEP"}

func init() {
	d90ByKind["sw1"], kindNames["sw1"], kindTags["sw1"] = &d112Spec, d112Spec.Name, d112Spec.Tick
	for k, n := range map[string]string{"sw1_model": "SWEEP model", "sw1_state": "SWEEP sellers' records", "sw1_save": "SWEEP saves to"} {
		ctlNames[k], d90Paths[k] = n, true
	}
}

type d112Acc struct {
	d100Acc                // the mode's words, the sending part (key "sw1")
	start   map[string]any // the start file as loaded
	model   map[string]any
	nPick   int64
	nWould  int64
}

func (D *D52Acc) d112() *d112Acc {
	if D.d112s == nil {
		D.d112s = &d112Acc{d100Acc: d100Acc{key: "sw1", bad: map[string]string{}}}
	}
	return D.d112s
}

func (D *D52Acc) d112Feed(ev string, line []byte) bool {
	A := D.d112()
	switch ev {
	case "sw1_pick":
		A.nPick++
		return true
	case "sw1_would":
		A.nWould++
		return true
	case "sw1_budget", "sw1_caps", "sw1_slot", "sw1_skip":
		A.fed(ev[4:], line)
		return true
	case "sw1_loss_from":
		return true
	}
	o := d90Decode(line)
	if o == nil {
		return true
	}
	switch ev {
	case "sw1_live_status": // (its names -> the names SELLER's block reads)
		o["slots"] = o["coin_slots"]
		if l := mapOf(o["limits"]); l != nil {
			l["fills"] = l["buys"]
		}
		if b, err := json.Marshal(o); err == nil {
			A.fed("live_status", b)
		}
	case "sw1_status":
		A.st = o
		A.nSt++
		A.say(o, d100Said{live: d90S(o["mode"]) == "live", held: d100B(o, "held"), why: d90S(o["why"])})
	case "sw1_file":
		ok, why := d100B(o, "ok"), d90S(o["err"])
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
		case ok:
			A.model = o
			delete(A.bad, what)
		default:
			A.bad[what] = why
		}
	}
	return true
}

// d112End: run_end's "dip112_sweep"
func (D *D52Acc) d112End(o map[string]any, line []byte) {
	if mapOf(o["dip112_sweep"]) == nil && mapOf(mapOf(o["presend_live"])["dip112_sweep"]) == nil {
		return
	}
	raw := d90Decode(line)
	if raw == nil {
		raw = o
	}
	for _, rs := range []map[string]any{raw, mapOf(raw["presend_live"])} {
		if m := mapOf(rs["dip112_sweep"]); m != nil {
			if l := mapOf(m["live"]); l != nil {
				l["slots"] = l["coin_slots"]
				if q := mapOf(l["limits"]); q != nil {
					q["fills"] = q["buys"]
				}
			}
			D.d112().end = m
		}
	}
}

func (D *D52Acc) secD112Sweep() *D43Section {
	A := D.d112s
	if A == nil {
		return nil
	}
	S, src := A.st, "the last sw1_status"
	if A.end != nil && A.end["closed"] != nil {
		S, src = A.end, "run_end"
	}
	live, held, heldWhy, hot := A.mode(D)
	ttl := "PAPER only, never part of the run total"
	if hot {
		ttl = "its PAPER is never part of the run total, its live fills are"
	}
	s := &D43Section{Key: "d112sweep", Title: "SWEEP (dip112 sw1: an arm of its own: the best holder of every coin by a chance and a worth; " + ttl + ")", JSON: &JObj{}, Tones: map[int]string{}}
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
			add(true, "  "+strings.ToUpper(k)+": SWEEP is off for this run ("+orQ(why)+")")
		case k == "model" && A.model != nil:
			add(true, "  model REFUSED, the old one stays: "+why)
		default:
			add(true, "  "+k+" NOT LOADED, nothing is named: "+why)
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
	name := "none"
	if v, ok := S["model"].([]any); ok && len(v) == 2 {
		h := d90S(v[1])
		if len(h) > 8 {
			h = h[:8]
		}
		name = d90S(v[0]) + " (" + h + "..)"
	}
	l := mode + sep + "model " + name
	switch {
	case S == nil:
		add(held, l+sep+"no status record yet")
	case !d100B(S, "ready"):
		add(true, l+sep+"NOT READY: nothing is named")
	case num(S, "slot") < num(S, "warm_from"):
		add(false, l+sep+"warming up, "+IC(num(S, "warm_from")-num(S, "slot"))+" slots left")
	default:
		add(false, l)
	}
	if held {
		add(true, "  live HELD: "+heldWhy)
	}
	if o := A.start; o != nil {
		a := fl(o, "gap_h")
		x := "  sellers' records " + F(a, 1) + " h old at its start (" + d90S(o["from"]) + ")" + sep + d90IC(o, "sales") + " sales of " + d90IC(o, "wallets") + " wallets"
		if a > 2 {
			x += sep + "OVER 2 h"
		}
		add(a > 2, x)
	}
	A.live(D, add, live, hot, s)
	if S == nil {
		return s
	}
	nm, us, pa, dr := mapOf(S["names"]), mapOf(S["us"]), mapOf(S["paper"]), mapOf(mapOf(S["paper"])["drawn"])
	cl := num(S, "closed")
	if nm != nil {
		add(false, "  slots "+IC(cl)+sep+"named "+d90IC(nm, "named")+" coin-slots in "+d90IC(nm, "slots")+" slots, tried on paper "+d90IC(nm, "tried")+", also SELLER's "+d90IC(nm, "sellers_too")+", his balance not known "+d90IC(nm, "no_balance"))
		if t := d90SortedS(d90Sorted(mapOf(nm["not_tried"])), nil); t != "" {
			add(false, "    not tried on paper: "+t)
		}
	}
	if pa != nil {
		add(false, "  PAPER (all landing places): "+F(fl(pa, "buys"), 1)+" buys, net "+solU(fl(pa, "net"), 4)+" / cautious "+solU(fl(pa, "net_cautious"), 4)+", of it fees "+F(fl(pa, "fees"), 4)+sep+"one place drawn: "+d90IC(dr, "buys")+" buys ("+d90IC(dr, "wins")+" won), net "+solU(fl(dr, "net"), 4)+" / "+solU(fl(dr, "net_cautious"), 4))
	}
	hole := ""
	if A.nHole > 0 {
		hole = " (last: " + A.hole + ")"
	}
	late := num(S, "closed_late")
	add(num(S, "tap_drop") > 0 || num(S, "holes") > 0 || late*50 > cl, "  stream: trades "+d90IC(S, "trades")+sep+"dropped "+d90IC(S, "tap_drop")+", holes "+d90IC(S, "holes")+hole+sep+"slots judged late "+IC(late))
	if us != nil {
		add(fl(us, "slot_max") > 20000, "  p50 / p99: a slot is over "+d95Pair(S, "ms_after_slot", 0)+" ms after the next one began"+sep+"its work "+d95Pair(us, "slot", 0)+" us a slot (longest "+F(fl(us, "slot_max"), 0)+")")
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
