// dip91: THE RECORD RULES block (the engine's ps91_rec.rs): trade only where a rival with a good recent record is trying.
//
// REC(s-6..s-2) / REC(s-2..s-1) = the records of the listed rivals that sent a failed / do-nothing try on the token in those slots. The
// engine judges every send slot of a T2 / RE-ARM window: a new whale (t2_min_wh_n), no listed rival (ra_rec_gate), no bounce
// (ra_nobounce), and the RELEASE of slots held by bot depth / create_slot / the fresh-holders skip (rec_release); "rec_size_mult" is the
// owner's size switch. Its records: rec_status (each minute) and run_end's "dip91_rec" (the same body); rec_list_state / rec_budget are
// loud lines. This block shows the newest status. A journal without any of them = no block, no JSON key: dipmon-go-90's output.
package core

import (
	"strconv"
	"strings"
)

type d91RecAcc struct {
	st, end   map[string]any
	nSt       int
	nSlot     int64 // rec_slot records
	nHeld     int64 // rec_held records (held windows with at least one slot the release would send in)
	budget    string
	listState string // the last rec_list_state's "why" ("" = usable)
}

func (D *D52Acc) d91() *d91RecAcc {
	if D.d91r == nil {
		D.d91r = &d91RecAcc{}
	}
	return D.d91r
}

// d91Feed: the part's own records (consumed: nobody else knows them)
func (D *D52Acc) d91Feed(ev string, line []byte) bool {
	switch ev {
	case "rec_slot":
		D.d91().nSlot++
	case "rec_held":
		D.d91().nHeld++
	case "rec_status":
		if o := d90Decode(line); o != nil {
			A := D.d91()
			A.st = o
			A.nSt++
		}
	case "rec_list_state":
		if o := d90Decode(line); o != nil {
			A := D.d91()
			A.listState = ""
			if ok, _ := o["ok"].(bool); !ok {
				A.listState = d90S(o["why"])
			}
		}
	case "rec_budget":
		if o := d90Decode(line); o != nil {
			D.d91().budget = d90S(o["why"]) + ": " + d90S(o["what"])
		}
	case "rec_list":
		D.d91()
	default:
		return false
	}
	return true
}

// d91End: run_end's "dip91_rec" (at the top level or under "presend_live")
func (D *D52Acc) d91End(o map[string]any, line []byte) {
	if mapOf(o["dip91_rec"]) == nil && mapOf(mapOf(o["presend_live"])["dip91_rec"]) == nil {
		return
	}
	raw := d90Decode(line)
	if raw == nil {
		raw = o
	}
	for _, rs := range []map[string]any{raw, mapOf(raw["presend_live"])} {
		if m := mapOf(rs["dip91_rec"]); m != nil {
			D.d91().end = m
		}
	}
}

// the engine's verdict classes in its order, with what a reader calls them
var d91Cls = [][2]string{
	{"pass", "passes every rule"}, {"new_whale", "T2 new whale"}, {"no_rival", "no listed rival"}, {"no_bounce", "no bounce"}, {"no_rival+no_bounce", "no rival + no bounce"},
	{"unknown", "list not usable (open)"}, {"rel_bot_depth", "RELEASED from bot depth"}, {"rel_create_slot", "RELEASED from create_slot"}, {"rel_fresh_holders", "RELEASED from fresh holders"},
}

func fixed4(x float64) string { return strconv.FormatFloat(x, 'f', 4, 64) }

func d91F(m map[string]any, k string) float64 { x, _ := numOf(m[k]); return x }

func (D *D52Acc) secD91Rec() *D43Section {
	A := D.d91r
	if A == nil {
		return nil
	}
	S, src := A.st, "the last rec_status"
	if A.end != nil {
		S, src = A.end, "run_end"
	}
	s := &D43Section{Key: "d91rec", Title: "RECORD RULES (dip91: trade only where a rival with a good recent record is trying)", JSON: &JObj{}, Tones: map[int]string{}}
	if S == nil {
		s.Lines = append(s.Lines, "no status record yet"+func() string {
			if A.listState != "" {
				return " (the rival list is not usable: " + A.listState + ")"
			}
			return ""
		}())
		return s
	}
	sep := " " + G.Sep + " "
	wh := "off"
	if n, ok := d90I(S, "t2_min_wh_n"); ok && n > 0 {
		wh = d90S(S["t2_min_wh_n_mode"]) + " (< " + IC(n) + ")"
	}
	s.Lines = append(s.Lines, "new whale "+wh+sep+"RA rival gate "+d90S(S["ra_rec_gate"])+" (last "+d90S(S["ra_rec_slots"])+" slots)"+sep+"RA no bounce "+d90S(S["ra_nobounce"])+" (<= "+d90S(S["ra_nobounce_x"])+
		")"+sep+"release "+d90S(S["rec_release"])+" (REC5 > "+d90S(S["rec_release_min"])+")"+sep+"size x "+d90S(S["rec_size_mult"]))
	if hk, _ := S["held_keys"].([]any); len(hk) > 0 {
		var v []string
		for _, k := range hk {
			v = append(v, d90S(k))
		}
		s.Tones[len(s.Lines)] = "warn"
		s.Lines = append(s.Lines, "  HELD at log since the first read: "+strings.Join(v, ", "))
	}
	if A.budget != "" {
		s.Tones[len(s.Lines)] = "warn"
		s.Lines = append(s.Lines, "  RELEASE BUDGET REACHED ("+A.budget+"): the release is back at log")
	}
	li := mapOf(S["list"])
	l := "  rival list: " + d90IC(li, "wallets") + " wallets, " + d90S(li["age_h"]) + " h old (max " + d90S(S["rec_max_age_h"]) + " h)"
	if ok, _ := li["ok"].(bool); !ok {
		l = "  RIVAL LIST NOT USABLE (" + d90S(li["why"]) + "): the record rules only log"
		s.Tones[len(s.Lines)] = "warn"
	} else if op, _ := S["open"].(bool); op {
		l += sep + "THE TAP IS SILENT for " + d90S(S["idle_s"]) + " s: the record rules are open"
		s.Tones[len(s.Lines)] = "warn"
	}
	s.Lines = append(s.Lines, l)
	if f, b := mapOf(S["feed"]), mapOf(S["book"]); f != nil {
		l := "  tap: tries of listed rivals " + d90IC(f, "taken") + ", dropped " + d90IC(f, "dropped") + ", without logs " + d90IC(f, "no_logs") + ", tokens with one now " + d90IC(b, "tokens")
		if n, ok := d90I(f, "dropped"); ok && n > 0 {
			s.Tones[len(s.Lines)] = "warn"
		}
		s.Lines = append(s.Lines, l)
	}
	by := mapOf(S["by"])
	for _, k := range [][2]string{{"t2", "T2"}, {"ra", "RE-ARM"}} {
		m := mapOf(by[k[0]])
		for _, c := range d91Cls {
			x := mapOf(m[c[0]])
			if x == nil {
				continue
			}
			net := d91F(x, "realized") - d91F(x, "fee_failed")
			l := "  " + PadRight(k[1], 6) + " " + PadRight(c[1], 28) + " slots " + d90IC(x, "slots")
			if n, _ := d90I(x, "withheld"); n > 0 {
				l += " (held " + IC(n) + ")"
			}
			l += ", tries " + d90IC(x, "tries") + ", fills " + d90IC(x, "fills") + sep + "realized " + solU(d91F(x, "realized"), 4) + " - try fees " + fixed4(d91F(x, "fee_failed")) + " = " + solU(net, 4)
			s.Lines = append(s.Lines, l)
		}
	}
	if b := mapOf(S["bot_depth"]); b != nil {
		p := func(k string) string {
			a, _ := b[k].([]any)
			if len(a) != 2 {
				return "?"
			}
			return "T2 " + d90S(a[0]) + " RA " + d90S(a[1])
		}
		h := mapOf(S["held"])
		s.Lines = append(s.Lines, "  slots bot depth held: "+p("held")+sep+"the release would send "+p("would_release")+", sent "+p("released"))
		s.Lines = append(s.Lines, "  refused windows kept (create_slot, fresh holders): "+d90IC(h, "kept")+", with a slot to send in "+d90IC(h, "with_pass")+" ("+d90IC(h, "slots")+" slots), armed "+d90IC(h, "armed")+", refused by another gate "+d90IC(h, "refused"))
	}
	if w := mapOf(S["wh_new"]); w != nil {
		rb := mapOf(S["release_budget"])
		s.Lines = append(s.Lines, "  new whales: would skip "+d90IC(w, "would")+", skipped "+d90IC(w, "skipped")+", paper positions into the whale ledger "+d90IC(w, "ledger")+sep+"release spent: fees "+fixed4(d91F(rb, "fees"))+
			" of "+d90S(S["rec_release_fee_cap"])+", realized "+solU(d91F(rb, "realized"), 4)+" (cap -"+d90S(S["rec_release_loss_cap"])+")"+sep+"tries at the bigger size "+d90IC(S, "sized_tries"))
	}
	if sp := mapOf(S["speed_us"]); sp != nil {
		s.Lines = append(s.Lines, "  added work p50 / p99 us: per drain "+d90S(sp["drain_p50"])+" / "+d90S(sp["drain_p99"])+", per slot end "+d90S(sp["slot_p50"])+" / "+d90S(sp["slot_p99"])+", per try "+d90S(sp["try_p50"])+" / "+d90S(sp["try_p99"])+
			sep+"source: "+src+" of "+IC(int64(A.nSt))+" status records")
	}
	for _, k := range d68Keys(S) {
		if k == "ev" || k == "t" {
			continue
		}
		s.JSON.Set(k, d90J(S[k]))
	}
	s.JSON.Set("slot_records", A.nSlot)
	s.JSON.Set("held_records", A.nHeld)
	s.JSON.Set("source", src)
	return s
}
