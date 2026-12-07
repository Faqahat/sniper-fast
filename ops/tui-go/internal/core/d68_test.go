package core

import (
	"strings"
	"testing"
)

// dip68: pf1_window_end records in the engine's own format (ps63_pf1.rs pf1_end / land68): three PF2 windows (one with the first landing
// 6 tx behind the sell, one a slot later, one with none landed), a base window, a window ended before the sell's slot was complete, one
// without a sell.
var d68Recs = []string{
	`{"ev":"run_start","t":1795012346000000000}`,
	`{"ev":"pf1_window_end","kind":"pf1","w":11,"mint":"M1","why":"after_sell","create_slot":100,"last_slot":106,"slot":107,"first_sell":[104,30],"sent":120,"t":1795012350000000000,` +
		`"land":{"armed":[101,106],"judged_to":105,"slots":5,"empty":0,"landed":95,"per_slot":19.0,"sent":120,"sent_slots":6,"unsent":0,"first":{"slot":104,"idx":37,"tx_behind":6,"slots_after":0,"filled":true},"first_judged":true},` +
		`"rate_skip":{"sp_reserve_budget":4},"not_sent":{"sp_lean_wait":20},"sp":"pf1e20"}`,
	`{"ev":"pf1_window_end","kind":"pf1","w":12,"mint":"M2","why":"after_sell","create_slot":200,"last_slot":205,"slot":206,"first_sell":[203,80],"sent":100,"t":1795012351000000000,` +
		`"land":{"armed":[201,205],"judged_to":204,"slots":4,"empty":1,"landed":60,"per_slot":15.0,"sent":100,"sent_slots":5,"unsent":0,"first":{"slot":204,"idx":3,"tx_behind":null,"slots_after":1,"filled":false},"first_judged":true},` +
		`"rate_skip":{"rate_path":6},"not_sent":{},"sp":"pf1e20"}`,
	`{"ev":"pf1_window_end","kind":"pf1","w":13,"mint":"M3","why":"after_sell","create_slot":300,"last_slot":304,"slot":305,"first_sell":[302,10],"sent":80,"t":1795012352000000000,` +
		`"land":{"armed":[301,304],"judged_to":303,"slots":3,"empty":3,"landed":0,"per_slot":0.0,"sent":80,"sent_slots":4,"unsent":0,"first":null,"first_judged":true},"rate_skip":{},"not_sent":{},"sp":"pf1e20"}`,
	`{"ev":"pf1_window_end","kind":"pf1","w":14,"mint":"M4","why":"fill","create_slot":400,"last_slot":460,"slot":405,"first_sell":[404,5],"sent":12,"t":1795012353000000000,` +
		`"land":{"armed":[401,405],"judged_to":403,"slots":3,"empty":1,"landed":4,"per_slot":1.33,"sent":12,"sent_slots":3,"unsent":2,"first":null,"first_judged":false},"rate_skip":{},"not_sent":{}}`,
	`{"ev":"pf1_window_end","kind":"pf1","w":15,"mint":"M5","why":"max_slots","create_slot":500,"last_slot":560,"slot":561,"first_sell":null,"sent":30,"t":1795012354000000000,` +
		`"land":{"armed":[501,560],"judged_to":560,"slots":60,"empty":50,"landed":10,"per_slot":0.17,"sent":30,"sent_slots":10,"unsent":50,"first":null,"first_judged":null},"rate_skip":{},"not_sent":{}}`,
}

func TestD68Records(t *testing.T) {
	M := d52Model(t, d68Recs)
	v, _ := d52View(M)
	sec := d52Sec(M.D52.Report(v, M), "d68")
	if sec == nil {
		t.Fatalf("no d68 section")
	}
	txt := strings.Join(sec.Lines, "\n")
	for _, w := range []string{"PF2 windows 5 (base 2 pf1e20 3; ends after_sell 3 fill 1 max_slots 1)", "armed slots judged 75: landed 169 = 2.3/slot", "empty 55 = 73%",
		"worst window 0.0/slot", "tries 342 in 28 of 80 armed slots (holes 52 = 65%)", "rate_skip 10 = 3% of planned (pass <= 10%, stop > 20%) (rate_path 6 sp_reserve_budget 4)",
		"not sent sp_lean_wait 20", "(3 windows with a judged sell): within 10 tx 1 = 33%", "median next slot+", "in a later slot 1, none landed 1, the first one filled 1",
		"not judged at the end 1, no sell 1"} {
		if !strings.Contains(txt, w) {
			t.Errorf("lacks %q:\n%s", w, txt)
		}
	}
	if sec.Tones[0] != "warn" {
		t.Errorf("landed per slot under 18: warn")
	}
	// the median over judged windows: two of three within the slot -> a number
	M2 := d52Model(t, append(append([]string{}, d68Recs[:2]...), strings.Replace(d68Recs[2], `"tx_behind":null`, `"tx_behind":40`, 1)))
	v2, _ := d52View(M2)
	txt2 := strings.Join(d52Sec(M2.D52.Report(v2, M2), "d68").Lines, "\n")
	if !strings.Contains(txt2, "within 10 tx 1 = 50% (") || !strings.Contains(txt2, "median 40 ") {
		t.Errorf("median of 6 / 40:\n%s", txt2)
	}
}

// a journal without the dip68 fields (every PF1 run before dip68, a pf1_window_end without "land"): no block
func TestD68Absent(t *testing.T) {
	old := []string{
		`{"ev":"run_start","t":1795012346000000000}`,
		`{"ev":"pf1_window_end","kind":"pf1","w":11,"mint":"M1","why":"after_sell","create_slot":100,"last_slot":106,"slot":107,"first_sell":[104,30],"sent":120,"t":1795012350000000000}`,
	}
	for _, recs := range [][]string{old, d62lRecs, d67Recs} {
		M := d52Model(t, recs)
		v, _ := d52View(M)
		if d52Sec(M.D52.Report(v, M), "d68") != nil {
			t.Fatalf("a d68 section without the dip68 fields")
		}
	}
}
