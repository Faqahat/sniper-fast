package core

import (
	"strings"
	"testing"
)

// dip89 BUNDLEBAIT (dipmon-go-89): synthetic records in the engine's own formats (ps89_bb.rs, dip89_bb_tests.rs): the keys in log, four
// re-arm arms (flagged by rule A: fills and loses; flagged by rule B: fills and wins; not flagged: wins; not covered), the verdicts on
// FRESHWHALE's and the fresh-holders skip records, then live: two rule A skips and one rule B skip, run_end.dip89_bundlebait.
const (
	bbA   = `"a":{"would_skip":true,"cov":true,"run_n":4,"same":4,"seller_in":true,"holder_in":true,"mode":"log"}`
	bbA0  = `"a":{"would_skip":false,"cov":true,"run_n":1,"same":1,"seller_in":true,"holder_in":false,"mode":"log"}`
	bbB   = `"b":{"would_skip":true,"cov":true,"seller_cs":true,"seller_own":false,"holder_pct":6.5,"thr":8.0,"mode":"log"}`
	bbB0  = `"b":{"would_skip":false,"cov":true,"seller_cs":true,"seller_own":false,"holder_pct":9.25,"thr":8.0,"mode":"log"}`
	bbUnc = `"a":{"would_skip":false,"cov":false,"run_n":null,"same":null,"seller_in":null,"holder_in":null,"mode":"log","unc":"no_create"},"b":{"would_skip":false,"cov":false,"seller_cs":null,"seller_own":null,"holder_pct":7.5,"thr":8.0,"mode":"log","unc":"no_create"}`
)

var d89Recs = []string{
	`{"ev":"run_start","t":1795012346000000000}`,
	`{"ev":"presend_live_ledger_mode","ok":true,"dip89":{"bundlebait":"log","bundlebait_b":"log"},"was":{"dip89":{"bundlebait":"off","bundlebait_b":"off"}},"path":"/x/ctl.json","t":1795012346100000000}`,
	// flagged by rule A: fills, loses
	`{"ev":"presend_live_arm","kind":"rearm","w":11,"mint":"MintBB89A","bundlebait":{` + bbA + `,` + bbB0 + `},"nohist":{"would_skip":false},"t":1795012350000000000}`,
	`{"ev":"presend_live_fill","w":11,"kind":"rearm","mint":"MintBB89A","bundlebait":{` + bbA + `,` + bbB0 + `},"sol_in":490000000,"spend":490000000,"t":1795012350400000000}`,
	`{"ev":"presend_live_realized","w":11,"kind":"rearm","mint":"MintBB89A","pnl":-200000000}`,
	// flagged by rule B only: fills, wins
	`{"ev":"presend_live_arm","kind":"rearm","w":12,"mint":"MintBB89B","bundlebait":{` + bbA0 + `,` + bbB + `},"t":1795012351000000000}`,
	`{"ev":"presend_live_fill","w":12,"kind":"rearm","mint":"MintBB89B","bundlebait":{` + bbA0 + `,` + bbB + `},"sol_in":490000000,"spend":490000000,"t":1795012351400000000}`,
	`{"ev":"presend_live_realized","w":12,"kind":"rearm","mint":"MintBB89B","pnl":30000000}`,
	// not flagged: fills, wins
	`{"ev":"presend_live_arm","kind":"rearm","w":13,"mint":"MintBB89C","bundlebait":{` + bbA0 + `,` + bbB0 + `},"t":1795012352000000000}`,
	`{"ev":"presend_live_fill","w":13,"kind":"rearm","mint":"MintBB89C","bundlebait":{` + bbA0 + `,` + bbB0 + `},"sol_in":490000000,"spend":490000000,"t":1795012352400000000}`,
	`{"ev":"presend_live_realized","w":13,"kind":"rearm","mint":"MintBB89C","pnl":50000000}`,
	// not covered (a mint created before the keys were on): armed, never filled
	`{"ev":"presend_live_arm","kind":"rearm","w":14,"mint":"MintBB89D","bundlebait":{` + bbUnc + `},"t":1795012353000000000}`,
	// a T2 window / realized with the same w numbers elsewhere is never BUNDLEBAIT's
	`{"ev":"presend_live_realized","w":13,"kind":"mc1","mint":"MintOther","pnl":999000000}`,
	// the other arm-time filters' skip records carry the verdicts: FRESHWHALE (rule A would skip one of its two), fresh holders
	`{"ev":"presend_live_skip","kind":"rearm","why":"rearm_nohist","mint":"MintBB89E","dump":{"slot":3000,"t":1795012354000000000},"nohist":{"would_skip":true,"mode":"live"},"bundlebait":{` + bbA + `,` + bbB0 + `}}`,
	`{"ev":"presend_live_skip","kind":"rearm","why":"rearm_nohist","mint":"MintBB89F","dump":{"slot":3100,"t":1795012354100000000},"nohist":{"would_skip":true,"mode":"live"},"bundlebait":{` + bbA0 + `,` + bbB0 + `}}`,
	`{"ev":"presend_live_skip","kind":"rearm","why":"fresh_holders","mint":"MintBB89G","dump":{"slot":3200,"t":1795012354200000000},"fresh":22,"bundlebait":{` + bbA0 + `,` + bbB + `}}`,
	// a re-arm skip without the field (the holders check's): not counted
	`{"ev":"presend_live_skip","kind":"rearm","why":"rearm_no_holder","mint":"MintBB89H","dump":{"slot":3300,"t":1795012354300000000}}`,
	// live
	`{"ev":"presend_live_ledger_mode","ok":true,"dip89":{"bundlebait":"live","bundlebait_b":"live"},"was":{"dip89":{"bundlebait":"log","bundlebait_b":"log"}},"path":"/x/ctl.json","t":1795012355000000000}`,
	`{"ev":"presend_live_skip","kind":"rearm","why":"rearm_bundlebait","mint":"MintBB89L","dump":{"slot":5000,"t":1795012356000000000},"bundlebait":{` + bbA + `,` + bbB0 + `},"nohist":{"would_skip":true,"name":"FRESHWHALE","mode":"live"}}`,
	`{"ev":"presend_live_skip","kind":"rearm","why":"rearm_bundlebait_b","mint":"MintBB89M","dump":{"slot":6000,"t":1795012357000000000},"bundlebait":{` + bbA0 + `,` + bbB + `},"nohist":{"would_skip":false,"name":"FRESHWHALE","mode":"live"}}`,
	`{"ev":"presend_live_skip","kind":"rearm","why":"rearm_bundlebait","mint":"MintBB89N","dump":{"slot":7000,"t":1795012358000000000},"bundlebait":{` + bbA + `,` + bbB + `},"nohist":{"would_skip":null,"name":"FRESHWHALE","mode":"off"}}`,
	`{"ev":"run_end","presend_live":{"dip89_bundlebait":{"bundlebait":"live","bundlebait_b":"live","bundlebait_b_pct":8.0,"held_a":false,"held_b":false,"a":{"judged":9,"would_skip":4,"skipped":2,"uncovered":1},"b":{"judged":9,"would_skip":3,"skipped":1,"uncovered":1}}}}`,
}

func TestD89Records(t *testing.T) {
	M := d52Model(t, d89Recs)
	v, _ := d52View(M)
	R := M.D52.Report(v, M)
	sec := d52Sec(R, "d89bb")
	if sec == nil {
		t.Fatalf("no d89bb section")
	}
	txt := strings.Join(sec.Lines, "\n")
	for _, w := range []string{
		"BUNDLEBAIT A LIVE (>= 3 wallets bought back-to-back right after the create, >= 3 on one fee setting, the dump's seller and the largest holder among them)",
		"re-arm arms judged 4, would skip 1 (not covered 1)", "SKIPPED LIVE 2",
		"re-arm fills: flagged 1 realized -0.2000 (1)", "not flagged 2 realized +0.0800 (2)",
		"on the windows another filter skipped (no fill to score): FRESHWHALE 2, would skip 1", "fresh holders 1, would skip 0",
		"BUNDLEBAIT B LIVE (the dump's seller first bought in the create slot, not the creator / payer, the largest holder <= 8.0%)",
		"SKIPPED LIVE 1", "re-arm fills: flagged 1 realized +0.0300 (1)", "not flagged 2 realized -0.1500 (2)", "FRESHWHALE 2, would skip 0", "fresh holders 1, would skip 1",
		"engine's run_end dip89_bundlebait:"} {
		if !strings.Contains(txt, w) {
			t.Errorf("lacks %q:\n%s", w, txt)
		}
	}
	// the arms / fills / realized are still the generic ones (nothing consumed): the re-arm row
	rows, _ := v.KindRows()
	var ra *ArmKindAgg
	for i := range rows {
		if rows[i].Kind == "rearm" {
			ra = &rows[i]
		}
	}
	if ra == nil || ra.Fills != 3 || ra.Real != -200000000+30000000+50000000 {
		t.Fatalf("rearm row %+v", ra)
	}
	ctl := strings.Join(d52Sec(R, "control").Lines, "\n")
	for _, w := range []string{`BUNDLEBAIT A (key "bundlebait")`, `BUNDLEBAIT B (key "bundlebait_b")`} {
		if !strings.Contains(ctl, w) {
			t.Errorf("CONTROL lacks %q:\n%s", w, ctl)
		}
	}
	// THE FILTERS TABLE: the LOG rows on the real fills (each rule's flagged windows), the LIVE rows (the windows not armed: counted,
	// this run has no RA skip shadow)
	F := M.Filt.Report("", nil)
	for k, w := range map[string][4]int{"bundlebait_a": {1, 0, 1, 0}, "bundlebait_b": {1, 1, 0, 0}, "rearm_bundlebait": {2, 0, 0, 1}, "rearm_bundlebait_b": {1, 0, 0, 1}} {
		r, ok := F.Row(k)
		typ := map[int]string{0: "LOG", 1: "LIVE"}[w[3]]
		if !ok || r.Type != typ || r.Blocked != w[0] || r.WinN != w[1] || r.LoseN != w[2] {
			t.Errorf("row %s %+v (ok %v), want %s blocked/W/L %v", k, r, ok, typ, w)
		}
	}
	if r, _ := F.Row("bundlebait_a"); r.Name != "BUNDLEBAIT A (log)" || r.LoseSol > -0.1999 || r.LoseSol < -0.2001 {
		t.Errorf("rule A's LOG row %+v", r)
	}
	if r, _ := F.Row("rearm_bundlebait"); r.Name != "BUNDLEBAIT A (re-arm)" || !strings.Contains(r.Note, "counted") {
		t.Errorf("rule A's LIVE row %+v", r)
	}
	if it, ok := F.Flag(11, "MintBB89A"); !ok || !it.Has("bundlebait_a") || it.Has("bundlebait_b") || !strings.Contains(it.Info(), "launch run of 4 wallets, 4 on one fee setting") {
		t.Errorf("the flagged fill's item %+v", it)
	}
	// the JSON
	js, _ := sec.JSON.Get("a")
	if a, ok := js.(*JObj); !ok || a == nil {
		t.Fatalf("json a %v", js)
	}
}

// with the run's RA skip shadows the LIVE rows are scored (the paper of the windows BUNDLEBAIT did not arm)
func TestD89LiveRowsScoredByShadows(t *testing.T) {
	recs := append(append([]string{}, d89Recs[:len(d89Recs)-1]...),
		`{"arm":"rearm_skip","e_net":-40000000.0,"ev":"paper_window","f":0.7,"mint":"MintBB89L","mode":"log","name":"RA-SKIP","paper":"ok","sample":1.0,"skip":"rearm_bundlebait","src":"rearm_skip_shadow","window":[5003,5023]}`,
		`{"arm":"rearm_skip","e_net":20000000.0,"ev":"paper_window","f":0.5,"mint":"MintBB89M","mode":"log","name":"RA-SKIP","paper":"ok","sample":1.0,"skip":"rearm_bundlebait_b","src":"rearm_skip_shadow","window":[6003,6023]}`,
		`{"arm":"rearm_skip","e_net":-1000.0,"ev":"paper_window","f":0.0,"mint":"MintBB89N","mode":"log","name":"RA-SKIP","paper":"ok","sample":1.0,"skip":"rearm_bundlebait","src":"rearm_skip_shadow","window":[7003,7023]}`)
	M := d52Model(t, recs)
	F := M.Filt.Report("", nil)
	a, _ := F.Row("rearm_bundlebait")
	b, _ := F.Row("rearm_bundlebait_b")
	if a.Blocked != 2 || a.LoseN != 1 || a.WinN != 0 || a.LoseSol > -0.0399 || a.LoseSol < -0.0401 || !strings.Contains(a.Note, "RA skip shadow paper") {
		t.Fatalf("rule A's LIVE row %+v", a)
	}
	if b.Blocked != 1 || b.WinN != 1 || b.WinSol < 0.0199 || b.WinSol > 0.0201 {
		t.Fatalf("rule B's LIVE row %+v", b)
	}
	sh := M.Filt.RaShadows()
	if sh["rearm_bundlebait"][0] != 2 || sh["rearm_bundlebait"][1] != 1 || sh["rearm_bundlebait_b"][0] != 1 {
		t.Fatalf("shadows by reason %v", sh)
	}
}

// no dip89 field / record / key: no block, no row
func TestD89Absent(t *testing.T) {
	for _, recs := range [][]string{d62lRecs, d65Recs} {
		M := d52Model(t, recs)
		v, _ := d52View(M)
		if d52Sec(M.D52.Report(v, M), "d89bb") != nil {
			t.Fatalf("a d89bb section without dip89 records")
		}
		F := M.Filt.Report("", nil)
		for _, k := range []string{"bundlebait_a", "bundlebait_b", "rearm_bundlebait", "rearm_bundlebait_b"} {
			if _, ok := F.Row(k); ok {
				t.Fatalf("row %s without dip89 records", k)
			}
		}
	}
}
