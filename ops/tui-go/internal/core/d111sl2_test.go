package core

import (
	"os"
	"regexp"
	"strconv"
	"strings"
	"testing"
)

// dip111 THE SELLER2 ARM: the engine's sl2_* records (ps111_sl2.rs, ps112_sl2live.rs) in a block of their own. testdata/d111sl2.ndjson: lines of the engine's own
// journals (snipe_engine --sl1-replay over 26 Dec 2026: the log run "e1", the live status of the dry run). Its paper never enters the run total, its live fills do.
func d111Recs(t *testing.T, live bool) []string {
	raw, err := os.ReadFile("testdata/d111sl2.ndjson")
	if err != nil {
		t.Fatal(err)
	}
	out := []string{`{"ev":"run_start","t":1798100000000000000}`}
	for _, l := range strings.Split(strings.TrimSpace(string(raw)), "\n") {
		if live || !strings.Contains(l, `"ev":"sl2_live_status"`) {
			out = append(out, l)
		}
	}
	return out
}

func d111Last(recs []string, ev string) string {
	for i := len(recs) - 1; i >= 0; i-- {
		if strings.Contains(recs[i], `"ev":"`+ev+`"`) {
			return recs[i]
		}
	}
	return ""
}

func TestD111Seller2(t *testing.T) {
	recs := d111Recs(t, false)
	txt, sec, R, v := d90Text(t, recs, "d111seller2")
	t.Log("\n" + sec.Title + "\n" + strings.Join(sec.Lines, "\n"))
	if !strings.Contains(sec.Title, "PAPER only, never part of the run total") {
		t.Errorf("the title: %s", sec.Title)
	}
	for _, w := range []string{"LOG", "model V1_1226 (377a101f..)", "table V3 (15b82248..)", "rows scored", "SELLER's own 0", "dropped 0, holes 0", "tries good for slot s only (as set)", "good for s and s+1", "LOAD if live: wanted", "last 2 minutes", "of 1 status records"} {
		if !strings.Contains(txt, w) {
			t.Errorf("the block misses %q:\n%s", w, txt)
		}
	}
	if strings.Contains(txt, "?") {
		t.Errorf("a number it could not read:\n%s", txt)
	}
	if len(sec.Tones) != 0 {
		t.Errorf("warnings on a healthy arm: %v\n%s", sec.Tones, txt)
	}
	if v.Total != 0 {
		t.Errorf("its paper is in the RUN P&L: %d", v.Total)
	}
	if ctl := strings.Join(d52Sec(R, "control").Lines, "\n"); !strings.Contains(ctl, "sl2") {
		t.Errorf("CONTROL STATE without the arm's mode:\n%s", ctl)
	}
	// no record of the arm: no section
	M := d52Model(t, recs[:1])
	w, _ := d52View(M)
	if d52Sec(M.D52.Report(w, M), "d111seller2") != nil {
		t.Error("a section without a record")
	}
	// what must be seen at once: a refused file (the old one stays), old start files, a hole, a dead thread
	more := func(x ...string) (string, *D43Section) {
		a, b, _, _ := d90Text(t, append(append([]string{}, recs...), x...), "d111seller2")
		return a, b
	}
	txt, sec = more(`{"ev":"sl2_file","what":"table","ok":false,"err":"it asks for the output FULL_100, the model has none","t":1}`)
	if !strings.Contains(txt, "table REFUSED, the old one stays: it asks for the output FULL_100") || len(sec.Tones) != 1 {
		t.Errorf("a refused table: %v\n%s", sec.Tones, txt)
	}
	txt, sec = more(strings.Replace(strings.Replace(d111File(t, recs, "start"), `"gap_h":0.0`, `"gap_h":14.4`, 1), `"gap_h_y":0.0`, `"gap_h_y":0.1`, 1))
	if !strings.Contains(txt, "start files 14.4 h old at its start") || !strings.Contains(txt, "OVER 2 h") || len(sec.Tones) != 1 {
		t.Errorf("old start files: %v\n%s", sec.Tones, txt)
	}
	txt, sec = more(`{"ev":"sl2_file","what":"hole","ok":false,"why":"txs dropped at a full queue","slot":486050000,"t":1}`, strings.Replace(d111Last(recs, "sl2_status"), `"tap_drop":0`, `"tap_drop":17`, 1))
	if !strings.Contains(txt, "dropped 17") || !strings.Contains(txt, "txs dropped at a full queue at slot 486,050,000") || len(sec.Tones) != 1 {
		t.Errorf("drops: %v\n%s", sec.Tones, txt)
	}
	if txt, _ = more(`{"ev":"sl2_file","ok":false,"what":"arm died","t":1}`); !strings.Contains(txt, "ARM DIED: SELLER2 is off for this run") {
		t.Errorf("a dead arm is not said:\n%s", txt)
	}
	// run_end is the last word
	end := strings.Replace(d111Last(recs, "sl2_status"), `"ev":"sl2_status",`, "", 1)
	if txt, _ = more(`{"ev":"run_end","presend_live":{"dip111_seller2":` + end + `},"t":1798100070000000000}`); !strings.Contains(txt, "source: run_end") {
		t.Errorf("run_end:\n%s", txt)
	}
}

func d111File(t *testing.T, recs []string, what string) string {
	for _, r := range recs {
		if strings.Contains(r, `"ev":"sl2_file"`) && strings.Contains(r, `"what":"`+what+`"`) {
			return r
		}
	}
	t.Fatal("no sl2_file " + what)
	return ""
}

// THE SENDING PART: the mode that really runs (LIVE / LOG / a live HELD and why), the money against its caps, its own results in the RUN P&L under its own name
func TestD111Seller2Live(t *testing.T) {
	recs := d111Recs(t, false)
	st, ls0 := d111Last(recs, "sl2_status"), d111Last(d111Recs(t, true), "sl2_live_status")
	if ls0 == "" {
		t.Fatal("no live status in the test data")
	}
	tm := regexp.MustCompile(`"t":\d+`)
	at := func(sec int64) string { return `"t":` + strconv.FormatInt(1798500000000000000+sec*1000000000, 10) }
	ctl := func(sec int64, was, now, more string) string {
		return `{"ev":"presend_live_ledger_mode","ok":true,"dip111":{"sl2":"` + now + `"},"was":{"dip111":{"sl2":"` + was + `"}}` + more + `,"path":"/x/ctl.json",` + at(sec) + `}`
	}
	status := func(sec int64, mode, more string) string {
		return tm.ReplaceAllString(strings.Replace(st, `"mode":"log"`, `"mode":"`+mode+`"`+more, 1), at(sec))
	}
	num := func(rec, key string, x int64) string {
		return regexp.MustCompile(`"`+key+`":(-?\d+|"off")`).ReplaceAllString(rec, `"`+key+`":`+strconv.FormatInt(x, 10))
	}
	// the caps' numbers stand in "caps" (fills, fees, realized), the limits in "limits": both in lamports
	ls := func(sec, fills, fees, realized int64, dry bool) string {
		r := tm.ReplaceAllString(ls0, at(sec))
		i := strings.Index(r, `"caps":{`)
		j := i + strings.Index(r[i:], "}")
		c := num(num(num(r[i:j], "fills", fills), "fees", fees), "realized", realized)
		r = r[:i] + c + r[j:]
		i = strings.Index(r, `"limits":{`)
		j = i + strings.Index(r[i:], "}")
		r = r[:i] + num(num(num(r[i:j], "fills", 60), "fees", 1000000000), "loss", 2000000000) + r[j:]
		return strings.Replace(r, `"dry":true`, `"dry":`+strconv.FormatBool(dry), 1)
	}
	see := func(what string, more []string, want, not []string) (*D43Section, *View) {
		t.Helper()
		txt, sec, _, v := d90Text(t, append(append([]string{}, recs...), more...), "d111seller2")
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
		return sec, v
	}
	why := "warming up: the coins of the last 300 slots are not all seen yet, 25 slots left (about 6 s)"
	see("it waits", []string{`{"ev":"presend_live_ledger_mode","ok":false,"key":"sl2","err":"` + why + `","kept":"log","waits":true,"dip111":true,` + at(1) + `}`, ctl(1, "off", "log", ""), status(60, "log", `,"held":true,"why":"`+why+`"`)},
		[]string{"LOG", "live HELD: " + why, "PAPER only"}, []string{"LIVE ·"})
	a := []string{ctl(130, "log", "live", ""), `{"ev":"sl2_caps","path":"/x","start":1,"fills":3,"fees":5000000,"realized":-40000000,"orphan":0,` + at(130) + `}`, status(180, "live", ""), ls(190, 4, 7000000, -61000000, false)}
	sec, _ := see("live", a, []string{"LIVE · model V1_1226", "fills 4 of at most 60", "failed-try fees 0.0070 of 1.0000", "realized -0.0610", "lost 0.0610 of 2.0000", "its live fills are"}, []string{"HELD", "CAP IS REACHED", "DRY"})
	if len(sec.Tones) != 0 {
		t.Errorf("a healthy live warns: %v\n%s", sec.Tones, strings.Join(sec.Lines, "\n"))
	}
	if x, _ := sec.JSON.Get("mode_now"); x != "live" {
		t.Errorf("json: %v", x)
	}
	see("in a dry run", append(append([]string{}, a[:3]...), ls(190, 4, 7000000, -61000000, true)), []string{"LIVE IN A DRY RUN (nothing is sent)"}, nil)
	b := append(append([]string{}, a...), `{"ev":"sl2_budget","name":"SELLER2","why":"sl2_fee_cap","what":"1.0010 >= 1.0000 SOL","fills":5,`+at(200)+`}`, ctl(200, "live", "log", `,"budget":"sl2_fee_cap"`))
	sec, _ = see("a cap", b, []string{"LOG", "live HELD: 1.0010 >= 1.0000 SOL"}, []string{"LIVE ·"})
	if len(sec.Tones) == 0 {
		t.Error("a reached cap does not warn")
	}
	// its real money is in the RUN P&L, under its own name
	m := "Fn2GtTHQqVDa3isDeGGDGLE6CfANE5WuzS5j3RqAQ7nu"
	_, v := see("a result", append(append([]string{}, a...), `{"ev":"presend_live_fill","w":9,"mint":"`+m+`","sig":"S1","slot":486050500,"kind":"sl2","spend":100000000,"sol_in":100000000,`+at(195)+`}`,
		`{"ev":"presend_live_realized","w":9,"pid":1,"mint":"`+m+`","kind":"sl2","pnl":-21000000,`+at(198)+`}`), nil, nil)
	if row := d90Row(v, "sl2"); row == nil || v.Total != -21000000 {
		t.Errorf("the result is not in the RUN P&L: total %d, row %+v", v.Total, row)
	}
	// SELLER's block is not touched by it
	txt, _, _, _ := d90Text(t, append(append(append([]string{}, recs...), a...), d100Recs(t)[1:]...), "d100seller")
	if strings.Contains(txt, "LIVE") || !strings.Contains(txt, "LOG · both models") {
		t.Errorf("SELLER's block took SELLER2's words:\n%s", txt)
	}
}
