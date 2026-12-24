// dip93: BOTH (the engine's ps93_both.rs): SEER's live window: a try only in slots where the model AND the rivals' record rule agree.
//
// Its own records: sr1_both_arm / _skip / _window_end (a run of used slots), sr1_both_status (each minute: the block's source) and run_end's
// "dip90_seer.both" (the same body); sr1_model_state (live held back: the model's age), sr1_model with "swap" (a new model file in a run).
// Its live tries / fills / results are the "kind": "sr1" records (the SEER block's live lines, the kind tables); its paper row is kind
// "both". A journal without any of them = no block, no JSON key: dipmon-go-92's output.
package core

import "bytes"

type d93Acc struct {
	st, end, state, pa map[string]any
	nSt, stT           int64
	arms, skips, ends  int64
	swaps              int64
	lastSwap           map[string]any
	dayN, dayT         int64 // BOTH slots and time (ns) between status records at most d93Gap apart: the count per day
}

// the count of BOTH slots per 24 h that the daily job's studies saw (its SUMMARY.md, 24 Dec 2026): outside d93DayLo..d93DayHi the feed or
// the files are wrong. Only shown, nothing is switched by it. Said from an hour on; a warning from six hours on (the hours of a day differ)
const (
	d93DayLo, d93DayHi   = 1000, 5000
	d93UsualLo, d93UsuHi = 1500, 3500
	d93Gap               = int64(180e9)
	d93Hour              = int64(3600e9)
)

func d93Slots(st map[string]any) int64 {
	n, _ := d90I(mapOf(mapOf(st["by"])["both"]), "slots")
	return n
}

// d93Day: the count per day and whether it is outside the range ("" = less than an hour seen)
func (A *d93Acc) d93Day() (bool, string) {
	if A.dayT < d93Hour {
		return false, ""
	}
	h := float64(A.dayT) / float64(d93Hour)
	n := float64(A.dayN) * 24 / h
	out := n < d93DayLo || n > d93DayHi
	l := "  BOTH slots per 24 h: " + IC(int64(n+0.5)) + " (over " + F(h, 1) + " h; usual " + IC(d93UsualLo) + " to " + IC(d93UsuHi) + ")"
	switch {
	case out && h >= 6:
		l += ": OUTSIDE " + IC(d93DayLo) + " to " + IC(d93DayHi) + ", check the feed, the model file and the list"
	case out:
		l += ": outside " + IC(d93DayLo) + " to " + IC(d93DayHi) + ", too early to judge (6 h)"
	}
	return out && h >= 6, l
}

var (
	d93Pre  = []byte("sr1_both_")
	d93Mod  = []byte("sr1_model")
	d93ModS = []byte("sr1_model_state")
	d93Row  = []byte(`"kind":"both"`)
)

func (D *D52Acc) d93a() *d93Acc {
	if D.d93 == nil {
		D.d93 = &d93Acc{}
	}
	return D.d93
}

// d93Feed: true = a record of this part alone (consumed). SEER's model record is only looked at, and only when it says a swap.
func (D *D52Acc) d93Feed(ev, line []byte) bool {
	switch {
	case bytes.HasPrefix(ev, d93Pre):
		A := D.d93a()
		switch string(ev[len(d93Pre):]) {
		case "status":
			if o := d90Decode(line); o != nil {
				t, _ := numOf(o["t"])
				if dt, dn := int64(t)-A.stT, d93Slots(o)-d93Slots(A.st); A.st != nil && dt > 0 && dt <= d93Gap && dn >= 0 {
					A.dayN, A.dayT = A.dayN+dn, A.dayT+dt
				}
				A.st, A.nSt, A.stT = o, A.nSt+1, int64(t)
			}
		case "arm":
			A.arms++
		case "skip":
			A.skips++
		case "window_end":
			A.ends++
		}
		return true
	case bytes.Equal(ev, d93ModS):
		if o := d90Decode(line); o != nil {
			D.d93a().state = o
		}
		return true
	case bytes.Equal(ev, d93Mod):
		if o := d90Decode(line); o != nil && o["swap"] == true {
			A := D.d93a()
			A.swaps++
			A.lastSwap = o
		}
	case D.d93 != nil && string(ev) == "paper_status" && bytes.Contains(line, d93Row):
		o := d90Decode(line)
		arms, _ := o["arms"].([]any)
		for _, x := range arms {
			if m := mapOf(x); m != nil && m["kind"] == "both" {
				D.d93.pa = m
			}
		}
	}
	return false
}

// d93End: run_end's dip90_seer.both (nothing unless the part ran)
func (D *D52Acc) d93End() {
	if A := D.d90["sr1"]; A != nil {
		if m := mapOf(A.end["both"]); m != nil {
			D.d93a().end = m
		}
	}
}

func (D *D52Acc) secD93Both() *D43Section {
	A := D.d93
	if A == nil {
		return nil
	}
	S, src := A.st, "the last sr1_both_status of "+IC(A.nSt)+" ("+T12(float64(A.stT), true)+" PKT)"
	if A.end != nil {
		S, src = A.end, "run_end"
	}
	s := &D43Section{Key: "d93both", Title: "BOTH (SR1's live window, dip93: a try only where the model AND the rivals' record rule agree)", JSON: &JObj{}, Tones: map[int]string{}}
	add := func(warn bool, l string) {
		if warn {
			s.Tones[len(s.Lines)] = "warn"
		}
		s.Lines = append(s.Lines, l)
	}
	sep := " " + G.Sep + " "
	if S == nil {
		add(false, "no status record yet: windows "+IC(A.arms)+", ended "+IC(A.ends)+", not used "+IC(A.skips))
		s.JSON.Set("source", "records").Set("windows", A.arms)
		return s
	}
	mode, _ := S["mode"].(string)
	l, warn := "BOTH "+upper(mode), false
	if need, _ := S["need"].(string); need != "both" {
		l += " (ONE RULE ALONE: " + need + ")"
		warn = true
	}
	if h, _ := S["held"].(bool); h {
		l += " (live HELD at log: write \"log\", then \"live\")"
		warn = true
	}
	if b, _ := S["budget"].(string); b != "" {
		l += " BUDGET " + b + ": back to LOG"
		warn = true
	}
	hold, _ := S["hold"].(string)
	if hold != "" {
		if mode == "live" {
			l += " HELD BACK (" + hold + "): acts as LOG"
			warn = true
		} else {
			l += " (live would be held back: " + hold + ")"
		}
	}
	add(warn, l+sep+"windows "+d90IC(S, "windows")+" (open "+d90IC(S, "open")+")")
	mo := mapOf(S["model"])
	sha := d90S(mo["sha256"])
	if len(sha) > 12 {
		sha = sha[:12]
	}
	tr := mapOf(mo["trained"])
	l = "  model " + sha + ", data to " + d90S(tr["age_h"]) + " h ago (dated by \"" + d90S(tr["by"]) + "\", at most " + d90S(mo["max_age_h"]) + " h)"
	if tr == nil {
		l = "  model " + sha + ": NO DATE (at most " + d90S(mo["max_age_h"]) + " h for live)"
	}
	if n, _ := d90I(mo, "swaps"); n > 0 {
		l += sep + "changed in the run " + IC(n) + "x"
	}
	bad, _ := d90I(mo, "swap_errs")
	if bad > 0 {
		l += sep + "new files REFUSED " + IC(bad)
	}
	if mo["asked"] != nil {
		l += sep + "another file is asked for, not in yet"
	}
	add(bad > 0 || mo["asked"] != nil, l)
	by := mapOf(S["by"])
	for _, k := range [][2]string{{"both", "BOTH"}, {"seer", "SEER only"}, {"rec", "record only"}} {
		m := mapOf(by[k[0]])
		l = "  " + k[1] + ": slots " + d90IC(m, "slots")
		used, _ := d90I(m, "used")
		if used > 0 || k[0] == "both" {
			fee, _ := d90I(m, "fee_failed")
			rz, _ := d90I(m, "realized")
			l += ", used " + d90IC(m, "used") + sep + "tries " + d90IC(m, "tries") + ", failed " + d90IC(m, "failed") + " (" + F(float64(fee)/LAM, 6) + " " + unitS() + ")" + sep + "fills " + d90IC(m, "fills") + sep + "REALIZED " + lamU(rz, 4) + " (" + d90IC(m, "realized_n") + ")"
		}
		add(false, l)
	}
	if w, l := A.d93Day(); l != "" {
		add(w, l)
	}
	na, en := d90Sorted(mapOf(S["not_armed"])), d90Sorted(mapOf(S["ends"]))
	l = "  not used " + IC(d90Sum(na))
	if len(na) > 0 {
		l += ": " + d90SortedS(na, nil)
	}
	l += sep + "window ends " + IC(d90Sum(en))
	if len(en) > 0 {
		l += ": " + d90SortedS(en, nil)
	}
	add(false, l)
	// where the tries landed against the slot each was sent for; how early the slots were decided
	if d := mapOf(S["slots_decided"]); d != nil {
		lt := mapOf(S["late"])
		add(false, "  slots decided a slot ahead "+d90IC(d, "ahead")+", in the slot itself "+d90IC(d, "in_slot")+sep+"landed 0 / 1 / 2 / 3+ slots behind the wanted slot: failed "+d93List(lt["failed"])+", fills "+d93List(lt["fills"])+sep+
			"a window's first landing behind its first slot "+d93List(lt["first"])+sep+"landed in a slot that was ON "+d90IC(lt, "on"))
	}
	co := mapOf(S["core"])
	closed, _ := d90I(co, "list_open_slots")
	slots, _ := d90I(co, "slots")
	add(closed*20 > slots && closed > 0, "  model decisions "+d90IC(co, "decisions")+" (ON "+d90IC(co, "on")+")"+sep+"slots without a usable list / tap "+IC(closed)+" of "+IC(slots)+" (no try in them)"+sep+
		"tries stopped at the sender: not approved "+d90IC(S, "sender_off")+", window ended "+d90IC(S, "sender_late"))
	if pa := A.pa; pa != nil && pa["trust"] != "unsupported" {
		wf, _ := numOf(pa["would_fills"])
		pf, _ := numOf(pa["paper_fills"])
		ps, _ := numOf(pa["paper_sol"])
		sg, _ := numOf(pa["sigma_sol"])
		add(false, "  PAPER ARM (never part of the run total): windows "+d90IC(pa, "windows")+sep+"EXPECTED FILLS "+F(wf+pf, 1)+sep+"PAPER P&L "+solU(ps, 4)+" ±"+F(sg, 4))
	}
	if w, l := d93Kill(A.pa, mapOf(S["kill"]), sep); l != "" {
		add(w, l)
	}
	if su := mapOf(S["speed_us"]); su != nil {
		add(false, "  added work p50 / p99: "+d90S(su["slot_end_p50"])+" / "+d90S(su["slot_end_p99"])+" us per slot end"+sep+"source: "+src)
	}
	s.JSON.Set("mode", mode).Set("hold", optStr(hold)).Set("model", d90J(mo)).Set("by", d90J(by)).Set("windows", d90Opt(S, "windows")).Set("not_armed", d90J(S["not_armed"])).Set("ends", d90J(S["ends"])).
		Set("core", d90J(co)).Set("live", d90J(S["live"])).Set("paper_arm", d90J(A.pa)).Set("records", (&JObj{}).Set("arms", A.arms).Set("skips", A.skips).Set("ends", A.ends).Set("swaps", A.swaps)).
		Set("last_swap", d90J(A.lastSwap)).Set("model_state", d90J(A.state)).Set("source", src)
	if A.dayT > 0 {
		s.JSON.Set("slots_day", (&JObj{}).Set("slots", A.dayN).Set("hours", float64(A.dayT)/float64(d93Hour)))
	}
	return s
}

// d93List: [a,b,c,d] -> "a / b / c / d"
func d93List(v any) string {
	a, _ := v.([]any)
	if len(a) == 0 {
		return "-"
	}
	out := ""
	for i, x := range a {
		if i > 0 {
			out += " / "
		}
		n, _ := numOf(x)
		out += IC(int64(n))
	}
	return out
}

// d93Kill: REDTEAM's kill mark: the paper row's own count (`pa`: "kill"), else the keys of the status record (`k`). true: the arm is dead by it
func d93Kill(pa, k map[string]any, sep string) (bool, string) {
	m := func(v any) string { x, _ := numOf(v); return FS(x*1e3, 1) }
	if x := mapOf(pa["kill"]); x != nil {
		n, _ := numOf(x["n"])
		fills, _ := numOf(x["fills"])
		l := "  KILL MARK (value per paper fill, our SOL in place of the first buys behind us; thousandths of a " + unitS() + "): "
		at := mapOf(x["at"])
		switch x["verdict"] {
		case "dead":
			l += "DEAD: " + m(at["caut"]) + " over the first " + F(n, 0) + " fills, needed more than " + m(x["mark"])
		case "passed":
			l += "passed: " + m(at["caut"]) + " over the first " + F(n, 0) + " fills, needed more than " + m(x["mark"])
		default:
			l += "waiting, " + F(fills, 1) + " of " + F(n, 0) + " fills (dead at " + m(x["mark"]) + " or less)"
		}
		if fills > 0 {
			sd, _ := numOf(x["sd"])
			l += sep + "now " + F(fills, 1) + " fills: cautious " + m(x["caut"]) + ", plain " + m(x["plain"]) + " (spread " + F(sd*1e3, 0) + ")" + sep + d90S(x["per_1000"]) + " fills per 1,000 slots"
		}
		return x["verdict"] == "dead", l
	}
	if k == nil {
		return false, ""
	}
	n, _ := numOf(k["n"])
	return false, "  KILL MARK: no paper window of the arm yet (over the first " + F(n, 0) + " paper fills, dead at " + m(k["mark"]) + " thousandths of a " + unitS() + " or less; needs \"paper\": \"on\")"
}
