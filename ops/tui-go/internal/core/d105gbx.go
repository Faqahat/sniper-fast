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
	s := &D43Section{Key: "d105gbx", Title: "GBX (dip105: a try's copy as a bundle on connected leaders' slots; LOG only)", JSON: &JObj{}, Tones: map[int]string{}}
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
	head := fmt.Sprintf("%s%s%d lane(s): %s%s%s, at most %d%s%d a window and slot", map[string]string{"log": "LOG", "off": "OFF", "live": "LIVE"}[d90S(S["mode"])], sep, len(ln), strings.Join(ln, ", "), sep, fee, int64(d91F(K, "gbx_fee_cap")), sep, int64(d91F(K, "gbx_tries")))
	refused := d90S(S["asked"]) == "live" && d90S(S["mode"]) != "live"
	if refused {
		warn(head)
		warn("  \"live\" was asked for and is REFUSED by this build: every GBX try is built and recorded, never sent")
	} else {
		s.Lines = append(s.Lines, head)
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
