// dip94: THE SEND PLAN block (the engine's ps94_sp1.rs) and the FIREDANCER SELL block (ps94_fdsell.rs).
//
// SEND PLAN: a file gives, per arm and leader type, the tries per slot, the price steps and the lanes. Plan slots stand beside the slots sent as
// today (the even windows of "odd", or plan B's windows of "ab"). Per price step: tries, tries that landed in a slot with a dump, of those right behind
// it (DENSE's measure: 420k v 50k), fills, fees. Records: sp1_status (each minute) and run_end's "dip94_sp1" (the same body); sp1_slot is counted; sp1_plan / sp1_budget are loud.
// FIREDANCER SELL: "fd_sell" on presend_live_exit, joined with that sell's landing (presend_live_sell_land "dec"."slots", round 1).
// A journal without any of them = no block, no JSON key: dipmon-go-92's output.
package core

import (
	"bytes"
	"strconv"
	"strings"
)

type d94Fd struct {
	n, landed int
	late      [4]int // landed 0 / 1 / 2 / 3+ slots after the decision slot
}
type d94Acc struct {
	st, end map[string]any
	nSt     int
	nSlot   int64
	budget  string
	planErr map[string]string // side -> why it is not usable
	// the Firedancer sells: arm ("one" / "none" = sent so, "log" = would have been, "base" = the A/B's other half) -> its landings
	fd      map[string]*d94Fd
	fdPid   map[int64]string
	fdEnd   map[string]any
	fdAll   int
	tipLane map[string]string // dip96: lane -> why it gets no tip any more
}

func (D *D52Acc) d94() *d94Acc {
	if D.d94s == nil {
		D.d94s = &d94Acc{planErr: map[string]string{}, fd: map[string]*d94Fd{}, fdPid: map[int64]string{}}
	}
	return D.d94s
}

// d94Feed: the plan's own records (consumed: nobody else knows them)
func (D *D52Acc) d94Feed(ev string, line []byte) bool {
	switch ev {
	case "sp1_slot":
		D.d94().nSlot++
	case "sp1_status":
		if o := d90Decode(line); o != nil {
			A := D.d94()
			A.st = o
			A.nSt++
		}
	case "sp1_plan":
		if o := d90Decode(line); o != nil {
			A := D.d94()
			side := d90S(o["side"])
			delete(A.planErr, side)
			if ok, _ := o["ok"].(bool); !ok {
				A.planErr[side] = d90S(o["err"])
			}
		}
	case "sp1_tip_lane": // dip96
		D.d96Feed(line)
	case "sp1_budget":
		if o := d90Decode(line); o != nil {
			D.d94().budget = d90S(o["extra"]) + " >= " + d90S(o["cap"])
		}
	default:
		return false
	}
	return true
}

var d94FdKey = []byte(`"fd_sell":{`)

// d94Look: a position's exit and its first sell's landing (looked at, never consumed)
func (D *D52Acc) d94Look(ev, line []byte) {
	switch string(ev) {
	case "presend_live_exit":
		if !bytes.Contains(line, d94FdKey) {
			return
		}
		var r struct {
			Pid int64 `json:"pid"`
			Fd  struct {
				On, Applies bool
				Mode, Tips  string
				Ab          string
			} `json:"fd_sell"`
		}
		if !decodeLoose(line, &r) {
			return
		}
		A := D.d94()
		A.fdAll++
		if !r.Fd.Applies {
			return
		}
		k := "log"
		switch {
		case r.Fd.On:
			k = r.Fd.Tips
		case r.Fd.Ab == "even":
			k = "base"
		}
		if A.fd[k] == nil {
			A.fd[k] = &d94Fd{}
		}
		A.fd[k].n++
		A.fdPid[r.Pid] = k
	case "presend_live_sell_land":
		if D.d94s == nil || len(D.d94s.fdPid) == 0 {
			return
		}
		var r struct {
			Pid   int64 `json:"pid"`
			Round int64 `json:"round"`
			Dec   *struct {
				Slots int64 `json:"slots"`
			} `json:"dec"`
		}
		if !decodeLoose(line, &r) || r.Round != 1 || r.Dec == nil {
			return
		}
		A := D.d94s
		k, ok := A.fdPid[r.Pid]
		if !ok {
			return
		}
		delete(A.fdPid, r.Pid)
		A.fd[k].landed++
		A.fd[k].late[min(max(r.Dec.Slots, 0), 3)]++
	case "run_start":
		if D.d94s != nil { // position ids start again
			D.d94s.fdPid = map[int64]string{}
		}
	}
}

// d94End: run_end's "dip94_sp1" / "dip94_fd_sell" (at the top level or under "presend_live")
func (D *D52Acc) d94End(o map[string]any, line []byte) {
	has := func(m map[string]any) bool { return mapOf(m["dip94_sp1"]) != nil || mapOf(m["dip94_fd_sell"]) != nil }
	if !has(o) && !has(mapOf(o["presend_live"])) {
		return
	}
	raw := d90Decode(line)
	if raw == nil {
		raw = o
	}
	for _, rs := range []map[string]any{raw, mapOf(raw["presend_live"])} {
		if m := mapOf(rs["dip94_sp1"]); m != nil {
			D.d94().end = m
		}
		if m := mapOf(rs["dip94_fd_sell"]); m != nil {
			D.d94().fdEnd = m
		}
	}
}

// one group's numbers in a line
func d94Part(x map[string]any) string {
	net := d91F(x, "realized") - d91F(x, "fee")
	return "slots " + d90IC(x, "slots") + ", tries " + d90IC(x, "tries") + ", in a dump's slot " + d90IC(x, "dump_tries") + " (right behind it " + d90IC(x, "near") + "), fills " + d90IC(x, "fills") +
		" " + G.Sep + " realized " + solU(d91F(x, "realized"), 4) + " - try fees " + fixed4(d91F(x, "fee")) + " = " + solU(net, 4)
}

func d94Pct(a, b float64) string {
	if b <= 0 {
		return "-"
	}
	return fixed1(100*a/b) + " %"
}
func fixed1(x float64) string { return strconv.FormatFloat(x, 'f', 1, 64) }

func (D *D52Acc) secD94Sp1() *D43Section {
	A := D.d94s
	if A == nil || (A.st == nil && A.end == nil && A.nSlot == 0 && len(A.planErr) == 0 && A.budget == "") {
		return nil
	}
	S, src := A.st, "the last sp1_status"
	if A.end != nil {
		S, src = A.end, "run_end"
	}
	s := &D43Section{Key: "d94sp1", Title: "SEND PLAN (dip94: prices, tries and lanes per leader type)", JSON: &JObj{}, Tones: map[int]string{}}
	warn := func(l string) { s.Tones[len(s.Lines)] = "warn"; s.Lines = append(s.Lines, l) }
	if S == nil {
		s.Lines = append(s.Lines, "no status record yet")
		for _, k := range []string{"A", "B"} {
			if e := A.planErr[k]; e != "" {
				warn("  PLAN " + k + " NOT USABLE: " + e)
			}
		}
		return s
	}
	sep := " " + G.Sep + " "
	ab := map[string]string{"off": "every window", "odd": "odd windows the plan, even as today", "ab": "odd windows plan A, even plan B"}[d90S(S["ab"])]
	s.Lines = append(s.Lines, strings.ToUpper(d90S(S["mode"]))+sep+ab+sep+"extra try fees "+fixed4(d91F(S, "extra"))+" of "+d90S(S["fee_cap"])+", saved "+fixed4(d91F(S, "saved")))
	if h, _ := S["held"].(bool); h {
		warn("  HELD at log since the first read")
	}
	if b, _ := S["budget"].(bool); b || A.budget != "" {
		w := A.budget
		if w == "" {
			w = "fee cap"
		}
		warn("  FEE CAP REACHED (" + w + "): the plan is back at log")
	}
	ps, _ := S["plans"].([]any)
	for _, p := range ps {
		m := mapOf(p)
		if m == nil {
			continue
		}
		if e := d90S(m["err"]); m["err"] != nil && e != "" {
			warn("  PLAN " + d90S(m["side"]) + " NOT USABLE: " + e)
		} else if m["tag"] != nil {
			s.Lines = append(s.Lines, "  plan "+d90S(m["side"])+": "+d90S(m["tag"]))
		}
	}
	name := func(x map[string]any) string {
		if d90S(x["grp"]) == "today" {
			return "as TODAY"
		}
		return "PLAN " + d90S(x["plan"])
	}
	bp, _ := S["by_plan"].([]any)
	for _, p := range bp {
		if m := mapOf(p); m != nil {
			s.Lines = append(s.Lines, "  "+PadRight(name(m), 26)+" "+d94Part(m))
		}
	}
	if o := mapOf(mapOf(S["groups"])["out"]); o != nil {
		s.Lines = append(s.Lines, "  "+PadRight("not covered by the plan", 26)+" "+d94Part(o))
	}
	st, _ := S["steps"].([]any)
	if len(st) > 0 {
		s.Lines = append(s.Lines, "  by leader and price step"+sep+"a dump = a sell of "+d90S(S["dump_pct"])+" % or more; right behind = within "+d90S(S["near_slots"])+" slot of it, % of the tries in its slot")
	}
	sw := d96StepW(st) // dip96
	for _, p := range st {
		m := mapOf(p)
		if m == nil {
			continue
		}
		if d90S(m["grp"]) == "out" {
			continue
		}
		price := d90IC(m, "price") + d96Price(m)
		if l, _ := m["late"].(bool); l {
			price += " late"
		}
		s.Lines = append(s.Lines, "   "+PadRight(d90S(m["lt"]), 10)+" "+PadRight(price, sw)+" "+PadRight(name(m), 26)+" tries "+d90IC(m, "tries")+", in a dump's slot "+d90IC(m, "dump_tries")+", right behind it "+d90IC(m, "near")+
			" ("+d94Pct(d91F(m, "near"), d91F(m, "dump_tries"))+"), fills "+d90IC(m, "fills")+", fees "+fixed4(d91F(m, "fee"))+", realized "+solU(d91F(m, "realized"), 4))
	}
	tl, tw := A.d96Lines(S) // dip96
	for i, l := range tl {
		if tw[i] {
			warn(l)
		} else {
			s.Lines = append(s.Lines, l)
		}
	}
	if e := mapOf(S["slot_extra_if_all_fail"]); e != nil && d90S(S["mode"]) == "log" {
		s.Lines = append(s.Lines, "  the covered slots' try fees if every try failed: plan "+fixed4(d91F(e, "plan"))+", today "+fixed4(d91F(e, "today")))
	}
	s.Lines = append(s.Lines, "  source: "+src+" of "+IC(int64(A.nSt))+" status records")
	for _, k := range d68Keys(S) {
		if k == "ev" || k == "t" {
			continue
		}
		s.JSON.Set(k, d90J(S[k]))
	}
	s.JSON.Set("slot_records", A.nSlot)
	s.JSON.Set("source", src)
	return s
}

func (D *D52Acc) secD94Fd() *D43Section {
	A := D.d94s
	if A == nil || (A.fdAll == 0 && A.fdEnd == nil) {
		return nil
	}
	s := &D43Section{Key: "d94fd", Title: "FIREDANCER SELL (dip94: the first sell with one tip or none)", JSON: &JObj{}, Tones: map[int]string{}}
	aimed := 0
	for _, k := range [][2]string{{"one", "sent with ONE tip"}, {"none", "sent with NO tip"}, {"base", "as before (A/B)"}, {"log", "as before (log)"}} {
		x := A.fd[k[0]]
		if x == nil {
			continue
		}
		aimed += x.n
		s.Lines = append(s.Lines, "  "+PadRight(k[1], 18)+" sells "+IC(int64(x.n))+", landed "+IC(int64(x.landed))+": same slot "+IC(int64(x.late[0]))+", 1 later "+IC(int64(x.late[1]))+", 2 later "+IC(int64(x.late[2]))+", 3+ later "+IC(int64(x.late[3])))
		j := &JObj{}
		j.Set("sells", x.n)
		j.Set("landed", x.landed)
		j.Set("late", x.late[:])
		s.JSON.Set(k[0], j)
	}
	s.Lines = append([]string{"exits " + IC(int64(A.fdAll)) + ", aimed at a plain Firedancer leader " + IC(int64(aimed))}, s.Lines...)
	if m := mapOf(mapOf(A.fdEnd)["state"]); m != nil {
		s.Lines = append(s.Lines, "  at the end: "+d90S(m["mode"])+", tips "+d90S(m["tips"])+", aim "+d90S(m["aim"])+", A/B "+d90S(m["ab"]))
	}
	s.JSON.Set("exits", A.fdAll)
	return s
}
