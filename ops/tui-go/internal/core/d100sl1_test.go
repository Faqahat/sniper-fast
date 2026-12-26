package core

import (
	"os"
	"regexp"
	"strconv"
	"strings"
	"testing"
)

// dip100 THE SELLER ARM (dipmon-go-101): the engine's sl1_* records (ps100_sl1.rs) in a block of their own. The healthy records are the release
// binary's own (snipe_engine --sl1-replay over an hour of 24 Dec 2026, a few lines of its journal). Files that are not there, drops, holes and a dead
// thread are warnings; run_end is the last word; no record of the arm = no block; its paper never enters the run total.
func d100Recs(t *testing.T) []string {
	raw, err := os.ReadFile("testdata/d100sl1.ndjson")
	if err != nil {
		t.Fatal(err)
	}
	return append([]string{`{"ev":"run_start","t":1798100000000000000}`}, strings.Split(strings.TrimSpace(string(raw)), "\n")...)
}

func TestD100Seller(t *testing.T) {
	recs := d100Recs(t)
	txt, sec, R, v := d90Text(t, recs, "d100seller")
	if !strings.Contains(sec.Title, "PAPER only, never part of the run total") {
		t.Errorf("the title: %s", sec.Title)
	}
	t.Log("\n" + sec.Title + "\n" + strings.Join(sec.Lines, "\n"))
	for _, w := range []string{"LOG", "both models", "wallets", "h old at its start", "coin-slots scored", "his balance unknown", "dropped 0, holes 0", "PAPER: tried", "the last sl1_status of"} {
		if !strings.Contains(txt, w) {
			t.Errorf("the block misses %q:\n%s", w, txt)
		}
	}
	if len(sec.Tones) != 0 {
		t.Errorf("warnings on a healthy arm: %v", sec.Tones)
	}
	if _, ok := sec.JSON.Get("arms"); !ok {
		t.Error("json without the arm's numbers")
	}
	if ctl := strings.Join(d52Sec(R, "control").Lines, "\n"); !strings.Contains(ctl, "sl1") {
		t.Errorf("CONTROL STATE without the arm's mode:\n%s", ctl)
	}
	if v.Total != 0 {
		t.Errorf("its paper is in the RUN P&L: %d", v.Total)
	}
	// what must be seen at once
	bad := append(append([]string{}, recs...), `{"ev":"sl1_file","what":"hole","ok":false,"why":"txs dropped at a full queue","slot":485000400,"t":1}`,
		strings.Replace(strings.Replace(d100Last(recs), `"tap_drop":0`, `"tap_drop":17`, 1), `"holes":0`, `"holes":1`, 1), `{"ev":"sl1_file","ok":false,"what":"saved","path":"/x","err":"disk full","t":1}`)
	txt, sec, _, _ = d90Text(t, bad, "d100seller")
	if !strings.Contains(txt, "dropped 17, holes 1 (last: txs dropped at a full queue at slot 485,000,400)") || !strings.Contains(txt, "NOT WRITTEN: disk full") || len(sec.Tones) != 2 {
		t.Errorf("drops: %v\n%s", sec.Tones, txt)
	}
	txt, _, _, _ = d90Text(t, append(append([]string{}, recs...), `{"ev":"sl1_file","ok":false,"what":"thread died","t":1}`), "d100seller")
	if !strings.Contains(txt, "THREAD DIED: the arm is off for this run") {
		t.Errorf("a dead thread is not said:\n%s", txt)
	}
	// run_end is the last word
	end := strings.Replace(d100Last(recs), `"ev":"sl1_status",`, "", 1)
	txt, _, _, _ = d90Text(t, append(append([]string{}, recs...), `{"ev":"run_end","presend_live":{"dip100_seller":`+end+`},"t":1798100070000000000}`), "d100seller")
	if !strings.Contains(txt, "source: run_end") {
		t.Errorf("run_end:\n%s", txt)
	}
	// no record of the arm: no section
	M := d52Model(t, recs[:1])
	w, _ := d52View(M)
	if d52Sec(M.D52.Report(w, M), "d100seller") != nil {
		t.Error("a section without a record")
	}
}

func d100Last(recs []string) string {
	for i := len(recs) - 1; i >= 0; i-- {
		if strings.Contains(recs[i], `"ev":"sl1_status"`) {
			return recs[i]
		}
	}
	return ""
}

// the four start files missing or refused (the engine's own words)
func TestD100SellerFiles(t *testing.T) {
	st := `{"ev":"sl1_status","mode":"log","slot":485000300,"clock":485000301,"seen":485000301,"err":{"state":"30.1 h old (sl1_max_age_h 24)"},"tx":3000,"trades":3300,"creates":10,"closed":270,"closed_late":0,"forced":0,"holes":0,"bad_slot":0,"tap_drop":0,"tries":{"counted":0,"feed_dropped":0},"us":{"tx":[1,2],"try":[0,0],"slot":[0,0],"slot_max":0},"ms_after_slot":[10,12],"t":1798100060000000000}`
	txt, sec, _, _ := d90Text(t, []string{`{"ev":"run_start","t":1798100000000000000}`, `{"ev":"sl1_file","what":"state","ok":false,"path":"/root/dip/sl1_young.sl1s","err":"30.1 h old (sl1_max_age_h 24)","t":1}`, st}, "d100seller")
	for _, w := range []string{"state NOT LOADED, nothing is scored: 30.1 h old (sl1_max_age_h 24)", "NO START FILES: nothing is scored"} {
		if !strings.Contains(txt, w) {
			t.Errorf("lacks %q:\n%s", w, txt)
		}
	}
	if len(sec.Tones) != 2 {
		t.Errorf("tones %v", sec.Tones)
	}
	// loaded later: the trouble is over
	txt, sec, _, _ = d90Text(t, []string{`{"ev":"run_start","t":1798100000000000000}`, `{"ev":"sl1_file","what":"state","ok":false,"err":"no such file","t":1}`, `{"ev":"sl1_file","what":"young","ok":true,"wallets":5,"gap_h":1.5,"t":2}`}, "d100seller")
	if strings.Contains(txt, "NOT LOADED") || len(sec.Tones) != 0 {
		t.Errorf("a loaded file is still a warning: %v\n%s", sec.Tones, txt)
	}
	// only the second half missing
	txt, _, _, _ = d90Text(t, []string{`{"ev":"run_start","t":1798100000000000000}`, `{"ev":"sl1_file","what":"model2","ok":false,"err":"another sha256","t":1}`, strings.Replace(st, `"tx":3000`, `"young":{"wallets":5},"arms":{"coin_slots":1,"young":0,"n89":0,"agree":0,"same":0,"no_balance":0,"late":0},"tx":3000`, 1)}, "d100seller")
	if !strings.Contains(txt, "model2 NOT LOADED, nothing agrees: another sha256") || !strings.Contains(txt, "N89 NOT LOADED: nothing agrees") {
		t.Errorf("the second half:\n%s", txt)
	}
}

// dip103 THE SENDING PART: the first line says the mode that really runs (LIVE / LOG / a live HELD and why), the money line its caps. The records are
// the engine's own (its tests dip102_* / dip100_sl1_modes_and_changes write the same).
func TestD100SellerLive(t *testing.T) {
	recs := d100Recs(t)
	stat := d100Last(recs)
	at := func(sec int64) string { return strconv.FormatInt(1798300000000000000+sec*1000000000, 10) }
	var tm = regexp.MustCompile(`"t":\d+`)
	status := func(sec int64, mode, more string) string {
		x := strings.Replace(stat, `"mode":"log"`, `"mode":"`+mode+`"`+more, 1)
		return tm.ReplaceAllString(x, `"t":`+at(sec))
	}
	ctl := func(sec int64, was, now, more string) string {
		return `{"ev":"presend_live_ledger_mode","ok":true,"dip100":{"sl1":"` + now + `"},"was":{"dip100":{"sl1":"` + was + `"}}` + more + `,"path":"/x/ctl.json","t":` + at(sec) + `}`
	}
	refuse := func(sec int64, why string) string {
		return `{"ev":"presend_live_ledger_mode","ok":false,"key":"sl1","err":"` + why + `","kept":"log","dip100":true,"path":"/x/ctl.json","t":` + at(sec) + `}`
	}
	ls := func(sec int64, on, held bool, why, budget string, fills, fees, realized, orphan int64) string {
		q := func(s string) string {
			if s == "" {
				return "null"
			}
			return `"` + s + `"`
		}
		n := func(x int64) string { return strconv.FormatInt(x, 10) }
		return `{"ev":"sl1_live_status","on":` + strconv.FormatBool(on) + `,"held":` + strconv.FormatBool(held) + `,"why":` + q(why) + `,"budget":` + q(budget) +
			`,"limits":{"size":100000000,"fills":60,"fees":100000000,"loss":200000000},"dry":false,"picks":40,"slots":33,"skips":{"sale_seen":5,"ra_looks":2},"sales_seen":6,"yields":2,"built_dry":0,"sent":240,"not_sent":{"sl1_reserve_lane":3},` +
			`"arm":{"arms":7,"fills":` + n(fills) + `,"closed":` + n(fills) + `,"open":0,"failed":130,"realized":` + n(realized) + `,"realized_n":` + n(fills) + `,"unsold":0,"ends":{"lapsed":6,"filled":1},"exits":{"sl1-quiet":1}},"caps":{"fills":` + n(fills) + `,"fees":` + n(fees) + `,"realized":` + n(realized) + `,"orphan":` + n(orphan) + `,"open":0,"starts":2},"t":` + at(sec) + `}`
	}
	see := func(what string, more []string, want, not []string) (string, *D43Section, *View) {
		t.Helper()
		txt, sec, _, v := d90Text(t, append(append([]string{}, recs...), more...), "d100seller")
		for _, w := range want {
			if !strings.Contains(txt+sec.Title, w) {
				t.Errorf("%s: misses %q\n%s", what, w, txt)
			}
		}
		for _, w := range not {
			if strings.Contains(txt+sec.Title, w) {
				t.Errorf("%s: says %q\n%s", what, w, txt)
			}
		}
		return txt, sec, v
	}
	first := "a live at the first read, or after a cap, is HELD: write \\\"log\\\", then \\\"live\\\""
	// refused or held: LOG, and why, at once and from the minute status; "log" written later ends it with the next status
	a := []string{refuse(1, first), ctl(1, "off", "log", "")}
	see("held at the first read", a, []string{"LOG · both models", "live HELD: a live at the first read", "PAPER only"}, []string{"LIVE", "money"})
	a = append(a, status(60, "log", `,"held":true,"why":"`+first+`"`))
	see("held, the status", a, []string{"LOG · both models", "live HELD: a live at the first read"}, []string{"money"})
	a = append(a, status(120, "log", ""))
	if _, sec, _ := see("the file says log", a, []string{"LOG · both models"}, []string{"HELD", "money"}); len(sec.Tones) != 0 {
		t.Errorf("a plain log warns: %v", sec.Tones)
	}
	see("a build that is not released", []string{refuse(1, "this build makes SELLER tries in a dry run only: its live is not released"), ctl(1, "off", "log", "")}, []string{"live HELD: this build makes SELLER tries in a dry run only"}, nil)
	// live
	a = append(a, ctl(130, "log", "live", ""), `{"ev":"sl1_caps","path":"/x","start":2,"fills":3,"fees":5000000,"realized":-40000000,"orphan":0,"t":`+at(130)+`}`)
	see("live, before its first status", a, []string{"LIVE · both models", "fills 3 of at most 60", "realized -0.0400", "lost 0.0400 of 0.5000", "its live fills are"}, []string{"HELD", "DRY"})
	a = append(a, status(180, "live", ""), ls(190, true, false, "", "", 4, 7000000, -61000000, 0))
	txt, sec, _ := see("live", a, []string{"LIVE · both models", "fills 4 of at most 60 · failed-try fees 0.0070 of 0.1000 · realized -0.0610", "lost 0.0610 of 0.2000 (one buy: 0.1000)", "tries sent 240, failed on chain 130",
		"left out: sale_seen 5, ra_looks 2", "tries not sent: sl1_reserve_lane 3", "sold: sl1-quiet 1"}, []string{"HELD", "CAP IS REACHED", "DRY"})
	if len(sec.Tones) != 0 {
		t.Errorf("a healthy live warns: %v\n%s", sec.Tones, txt)
	}
	if x, _ := sec.JSON.Get("mode_now"); x != "live" {
		t.Errorf("json: %v", x)
	}
	// a cap: back to log, held, at once (its two records) and from the next status
	b := append(append([]string{}, a...), `{"ev":"sl1_budget","name":"SELLER","why":"sl1_loss_cap","what":"lost 0.1200 of 0.2000 SOL: a further buy of 0.1000 does not fit under it","fills":5,"t":`+at(200)+`}`,
		ctl(200, "live", "log", `,"budget":"sl1_loss_cap"`))
	see("a cap", b, []string{"LOG · both models", "live HELD: lost 0.1200 of 0.2000 SOL: a further buy"}, []string{"LIVE ·"})
	b = append(b, status(240, "log", `,"held":true,"why":"sl1_loss_cap"`), ls(250, false, true, "", "sl1_loss_cap", 5, 8000000, -120000000, 0))
	_, sec, _ = see("a cap, the next status", b, []string{"LOG · both models", "live HELD: sl1_loss_cap", "lost 0.1200 of 0.2000", "A CAP IS REACHED"}, []string{"LIVE ·"})
	if len(sec.Tones) < 2 {
		t.Errorf("a reached cap does not warn: %v", sec.Tones)
	}
	// dip109: the loss cap from the run's best point (the engine's status says so): +0.30 won, +0.11 left: 0.19 given back, a further 0.10 does not fit under 0.20
	pk := func(rec, best string) string {
		return strings.Replace(strings.Replace(rec, `"loss":200000000}`, `"loss":200000000,"loss_from":"peak"}`, 1), `"starts":2}`, `"starts":2,"best":`+best+`}`, 1)
	}
	_, sec, _ = see("from the peak", append(append([]string{}, a...), pk(ls(255, true, false, "", "", 9, 7000000, 110000000, 0), "300000000")), []string{"realized +0.1100", "lost 0.1900 of 0.2000 (one buy: 0.1000)", "counted from the best point +0.3000", "A CAP IS REACHED"}, nil)
	if x, _ := sec.JSON.Get("live_money"); x == nil {
		t.Error("no live_money")
	} else if from, _ := x.(*JObj).Get("loss_from"); from != "peak" {
		t.Errorf("json: %v", x)
	}
	see("from the peak, room left", append(append([]string{}, a...), pk(ls(255, true, false, "", "", 9, 7000000, 200000000, 0), "300000000")), []string{"lost 0.1000 of 0.2000", "counted from the best point +0.3000"}, []string{"CAP IS REACHED"})
	see("the same numbers without the key", append(append([]string{}, a...), ls(255, true, false, "", "", 9, 7000000, 110000000, 0)), []string{"lost 0.0000 of 0.2000"}, []string{"CAP IS REACHED", "best point"})
	see("positions of an earlier start", append(append([]string{}, a...), ls(260, true, false, "", "", 4, 7000000, 0, 50000000)), []string{"0.0500 in positions an earlier start left open", "lost 0.0500 of 0.2000"}, nil)
	// its real money is in the RUN P&L, under its own name
	_, _, v := see("a result", append(append([]string{}, a...), `{"ev":"presend_live_fill","w":9,"mint":"Fn2GtTHQqVDa3isDeGGDGLE6CfANE5WuzS5j3RqAQ7nu","sig":"S1","slot":485000500,"kind":"sl1","spend":100000000,"sol_in":100000000,"tokens":5,"t":`+at(195)+`}`,
		`{"ev":"presend_live_realized","w":9,"pid":1,"mint":"Fn2GtTHQqVDa3isDeGGDGLE6CfANE5WuzS5j3RqAQ7nu","kind":"sl1","pnl":-21000000,"t":`+at(198)+`}`), nil, nil)
	row := d90Row(v, "sl1")
	if row == nil || v.Total != -21000000 {
		t.Errorf("the result is not in the RUN P&L: total %d, row %+v", v.Total, row)
	}
	// run_end is the last word
	end := strings.Replace(ls(300, false, true, "", "sl1_fee_cap", 6, 100000000, -50000000, 0), `"ev":"sl1_live_status",`, "", 1)
	see("run_end", append(append([]string{}, a...), `{"ev":"run_end","presend_live":{"dip100_seller":`+strings.Replace(strings.Replace(stat, `"ev":"sl1_status",`, "", 1), "{", `{"live":`+end+`,`, 1)+`},"t":`+at(301)+`}`),
		[]string{"live HELD: sl1_fee_cap", "failed-try fees 0.1000 of 0.1000", "A CAP IS REACHED"}, []string{"LIVE ·"})
}
