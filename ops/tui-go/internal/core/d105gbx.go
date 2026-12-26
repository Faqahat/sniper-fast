// dip107: the engine can run GBX LIVE (and a PROBE): the block says the mode that runs, a held "live" / "probe" with the engine's reason, and the
// run's caps (fills through GBX, the priority fees GBX has cost, bundles answered, dropped copies, what is out and still counts against the caps, a
// GBX-priced transaction seen failed on chain).
// dip105 / dip106: GBX block (the engine's ps105_gbx.rs): a try's copy as a one-transaction bundle on connected leaders' slots, at LOG. The engine
// counts by itself; this block shows its newest gbx_status (each minute): the mode (and that "live" is refused by the build), the lanes, the connected
// list (how many validators and slots, how old, the reads that failed), the coin-slots on connected leaders that had a try, the GBX tries built and
// sent, the fee asked, and why tries were not made. gbx_request / gbx_leaders / gbx_token / gbx_answer are counted.
// A journal without these records = no block, no JSON key: dipmon-go-103's output.
package core

import (
	"fmt"
	"sort"
	"strings"
)

type d105Acc struct {
	st                       map[string]any
	nSt, nReq, nLead, nOther int
}

func (D *D52Acc) d105Feed(ev string, line []byte) bool {
	if D.d105g == nil {
		D.d105g = &d105Acc{}
	}
	A := D.d105g
	switch ev {
	case "gbx_status":
		if o := d90Decode(line); o != nil {
			A.st = o
			A.nSt++
		}
	case "gbx_request":
		A.nReq++
	case "gbx_leaders":
		A.nLead++
	default:
		A.nOther++
	}
	return true
}

func (D *D52Acc) secD105Gbx() *D43Section {
	A := D.d105g
	if A == nil || A.st == nil {
		return nil
	}
	S := A.st
	s := &D43Section{Key: "d105gbx", Title: "GBX (a try's copy as a bundle on connected leaders' slots)", JSON: &JObj{}, Tones: map[int]string{}}
	warn := func(l string) { s.Tones[len(s.Lines)] = "warn"; s.Lines = append(s.Lines, l) }
	sep := " " + G.Sep + " "
	K := mapOf(S["keys"])
	lanes, _ := S["lanes"].([]any)
	var ln []string
	for _, x := range lanes {
		m := mapOf(x)
		if m == nil {
			continue
		}
		ln = append(ln, fmt.Sprintf("%s [%s, %d/s]", d90S(m["lane"]), d90S(m["region"]), int64(d91F(m, "per_sec"))))
	}
	fee := "no fee by key (the plan's \"gbx_fee\" only)"
	if d91F(K, "gbx_fee") > 0 {
		fee = fmt.Sprintf("fee %d lamports (the plan's \"gbx_fee\" first)", int64(d91F(K, "gbx_fee")))
	}
	head := fmt.Sprintf("%s%s%d lane(s): %s%s%s, at most %d%s%d a window and slot", map[string]string{"log": "LOG", "off": "OFF", "live": "LIVE: copies are SENT", "probe": "PROBE"}[d90S(S["mode"])], sep, len(ln), strings.Join(ln, ", "), sep, fee, int64(d91F(K, "gbx_fee_cap")), sep, int64(d91F(K, "gbx_tries")))
	asked := d90S(S["asked"])
	refused := (asked == "live" || asked == "probe") && d90S(S["mode"]) != asked
	if refused {
		warn(head)
		why, _ := S["why"].(string)
		if why == "" {
			why = "held"
		}
		warn(fmt.Sprintf("  %q was asked for and is NOT in force (%s): every GBX try is built and recorded, never sent", asked, why))
	} else {
		s.Lines = append(s.Lines, head)
	}
	if C := mapOf(S["caps"]); C != nil {
		Lm := mapOf(S["limits"])
		ans, _ := S["answered"].([]any)
		a0, a1 := 0.0, 0.0
		if len(ans) == 2 {
			a0, _ = numOf(ans[0])
			a1, _ = numOf(ans[1])
		}
		s.Lines = append(s.Lines, fmt.Sprintf("  this run (engine start %d): fills through GBX %d of %d%spriority fees %.6f of %.6f ◎%sbundles accepted %d, not %d%scopies dropped %d%sprobes %d", int64(d91F(C, "start")), int64(d91F(C, "fills")), int64(d91F(Lm, "gbx_max_fills")), sep,
			d91F(C, "fees")/1e9, d91F(Lm, "gbx_run_fee_cap")/1e9, sep, int64(a0), int64(a1), sep, int64(d91F(S, "dropped")), sep, int64(d91F(C, "probes"))))
		if O := mapOf(S["out"]); O != nil {
			s.Lines = append(s.Lines, fmt.Sprintf("  out now and counted against the caps: %d copies holding %.6f ◎ of the fee cap%s%d window(s) that could still fill%s%d copies in the book (300 slots)", int64(d91F(O, "copies")), d91F(O, "fees")/1e9, sep, int64(d91F(O, "windows")), sep, int64(d91F(O, "book"))))
			if F := mapOf(S["feed"]); F != nil {
				rd, _ := F["chain_reads"].([]any)
				r0, r1 := 0.0, 0.0
				if len(rd) == 2 {
					r0, _ = numOf(rd[0])
					r1, _ = numOf(rd[1])
				}
				l := fmt.Sprintf("  the chain is asked for every copy before its fee is given back: %d waiting%sreads %d good, %d failed%sgaps of the executed feed %d", int64(d91F(O, "to_ask")), sep, int64(r0), int64(r1), sep, int64(d91F(F, "gaps")))
				if r1 > 0 || d91F(F, "gaps") > 0 {
					warn(l)
				} else {
					s.Lines = append(s.Lines, l)
				}
			}
		}
		if d91F(C, "failed") > 0 {
			warn(fmt.Sprintf("  A GBX-PRICED TRANSACTION WAS SEEN FAILED ON CHAIN (%d): GBX is stopped for this run", int64(d91F(C, "failed"))))
		}
		s.JSON.Set("fills", int64(d91F(C, "fills")))
		s.JSON.Set("fees", int64(d91F(C, "fees")))
		s.JSON.Set("failed", int64(d91F(C, "failed")))
	}
	if len(ln) == 0 && d90S(S["mode"]) != "off" {
		warn("  NO LANE: no enabled [[send]] entry of kind gbx-bundle in this run's config (nothing is made)")
	}
	L := mapOf(S["list"])
	switch {
	case L == nil || L["age_s"] == nil:
		warn(fmt.Sprintf("  connected list: none yet (reads %d good, %d failed)", int64(d91F(L, "reads_ok")), int64(d91F(L, "reads_failed"))))
	case L["fresh"] != true:
		warn(fmt.Sprintf("  connected list TOO OLD (no GBX try): %d validators, %d slots, %d s old (limit %d s); reads %d good, %d failed", int64(d91F(L, "validators")), int64(d91F(L, "slots")), int64(d91F(L, "age_s")), int64(d91F(K, "gbx_max_age_s")), int64(d91F(L, "reads_ok")), int64(d91F(L, "reads_failed"))))
	default:
		s.Lines = append(s.Lines, fmt.Sprintf("  connected list: %d validators, %d slots, %d s old (asked every %d s, limit %d s); reads %d good, %d failed", int64(d91F(L, "validators")), int64(d91F(L, "slots")), int64(d91F(L, "age_s")), int64(d91F(K, "gbx_refresh_s")), int64(d91F(K, "gbx_max_age_s")), int64(d91F(L, "reads_ok")), int64(d91F(L, "reads_failed"))))
	}
	if L != nil && L["last_err"] != nil {
		warn("  the last read of the list failed: " + d90S(L["last_err"]))
	}
	s.Lines = append(s.Lines, fmt.Sprintf("  coin-slots on a connected leader with a try %d%sGBX tries built %d%ssent %d%sfees asked %.6f ◎", int64(d91F(S, "coin_slots")), sep, int64(d91F(S, "built")), sep, int64(d91F(S, "sent")), sep, d91F(S, "fee_asked")/1e9))
	if nm := mapOf(S["not_made"]); len(nm) > 0 {
		var ks []string
		for k := range nm {
			ks = append(ks, k)
		}
		sort.Strings(ks)
		var p []string
		for _, k := range ks {
			p = append(p, fmt.Sprintf("%s %d", k, int64(d91F(nm, k))))
		}
		s.Lines = append(s.Lines, "  not made: "+strings.Join(p, ", "))
	}
	if d91F(S, "ctl_errors") > 0 {
		warn(fmt.Sprintf("  refused key values: %d", int64(d91F(S, "ctl_errors"))))
	}
	s.Lines = append(s.Lines, fmt.Sprintf("  source: the last gbx_status of %d; gbx_request records %d, list reads recorded %d", A.nSt, A.nReq, A.nLead))
	s.JSON.Set("mode", d90S(S["mode"]))
	s.JSON.Set("live_refused", refused)
	s.JSON.Set("lanes", int64(len(ln)))
	s.JSON.Set("list_fresh", L != nil && L["fresh"] == true)
	s.JSON.Set("coin_slots", int64(d91F(S, "coin_slots")))
	s.JSON.Set("built", int64(d91F(S, "built")))
	s.JSON.Set("sent", int64(d91F(S, "sent")))
	s.JSON.Set("requests", int64(A.nReq))
	return s
}
