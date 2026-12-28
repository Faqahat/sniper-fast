package core

import (
	"os"
	"regexp"
	"strconv"
	"strings"
	"testing"
)

// dip112 THE SWEEP ARM: the engine's sw1_* records (ps113_sw1.rs, ps114_sw1live.rs) in a block of their own. testdata/d112sw1.ndjson: lines of the engine's own journal of the dry run "d1"
// (26 Dec 2026 in real time: its first minute at log, its live status later). Its paper never enters the run total, its live fills do.
func d112Recs(t *testing.T, live bool) []string {
	raw, err := os.ReadFile("testdata/d112sw1.ndjson")
	if err != nil {
		t.Fatal(err)
	}
	out := []string{`{"ev":"run_start","t":1798100000000000000}`}
	for _, l := range strings.Split(strings.TrimSpace(string(raw)), "\n") {
		if live || !strings.Contains(l, `"ev":"sw1_live_status"`) {
			out = append(out, l)
		}
	}
	return out
}

func TestD112Sweep(t *testing.T) {
	recs := d112Recs(t, false)
	txt, sec, _, v := d90Text(t, recs, "d112sweep")
	t.Log("\n" + sec.Title + "\n" + strings.Join(sec.Lines, "\n"))
	if !strings.Contains(sec.Title, "SWEEP") || !strings.Contains(sec.Title, "PAPER only, never part of the run total") {
		t.Errorf("the title: %s", sec.Title)
	}
	for _, w := range []string{"LOG", "model w5q_1227_all (c83dca83..)", "0.0 h old at its start (control file)", "184,159 sales", "named ", "tried on paper", "PAPER (all landing places)", "one place drawn", "dropped 0, holes 0", "slots judged late 0", "source: the last sw1_status of 1"} {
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
	// no record of the arm: no section
	M := d52Model(t, recs[:1])
	w, _ := d52View(M)
	if d52Sec(M.D52.Report(w, M), "d112sweep") != nil {
		t.Error("a section without a record")
	}
	more := func(x ...string) (string, *D43Section) {
		a, b, _, _ := d90Text(t, append(append([]string{}, recs...), x...), "d112sweep")
		return a, b
	}
	txt, sec = more(`{"ev":"sw1_file","what":"model","ok":false,"err":"another sha256 than the control file says","t":1}`)
	if !strings.Contains(txt, "model REFUSED, the old one stays: another sha256") || len(sec.Tones) != 1 {
		t.Errorf("a refused model: %v\n%s", sec.Tones, txt)
	}
	txt, sec = more(`{"ev":"sw1_file","what":"hole","ok":false,"why":"txs dropped at a full queue","slot":486050000,"t":1}`, strings.Replace(d111Last(recs, "sw1_status"), `"tap_drop":0`, `"tap_drop":17`, 1))
	if !strings.Contains(txt, "dropped 17") || !strings.Contains(txt, "txs dropped at a full queue at slot 486,050,000") || len(sec.Tones) != 1 {
		t.Errorf("drops: %v\n%s", sec.Tones, txt)
	}
	if txt, _ = more(`{"ev":"sw1_file","ok":false,"what":"thread died","t":1}`); !strings.Contains(txt, "THREAD DIED: SWEEP is off for this run") {
		t.Errorf("a dead arm is not said:\n%s", txt)
	}
	end := strings.Replace(d111Last(recs, "sw1_status"), `"ev":"sw1_status",`, "", 1)
	if txt, _ = more(`{"ev":"run_end","presend_live":{"dip112_sweep":` + end + `},"t":1798100070000000000}`); !strings.Contains(txt, "source: run_end") {
		t.Errorf("run_end:\n%s", txt)
	}
}

// THE SENDING PART: LIVE / LOG / a live HELD and why, the money against ITS limits (sw1_buys, sw1_fees, sw1_loss), its results in the RUN P&L under its own name, SELLER's block untouched
func TestD112SweepLive(t *testing.T) {
	recs := d112Recs(t, false)
	st, ls0 := d111Last(recs, "sw1_status"), d111Last(d112Recs(t, true), "sw1_live_status")
	if ls0 == "" {
		t.Fatal("no live status in the test data")
	}
	tm := regexp.MustCompile(`"t":\d+`)
	at := func(sec int64) string { return `"t":` + strconv.FormatInt(1798500000000000000+sec*1000000000, 10) }
	ctl := func(sec int64, was, now, more string) string {
		return `{"ev":"presend_live_ledger_mode","ok":true,"dip112":{"sw1":"` + now + `"},"was":{"dip112":{"sw1":"` + was + `"}}` + more + `,"path":"/x/ctl.json",` + at(sec) + `}`
	}
	status := func(sec int64, mode, more string) string {
		return tm.ReplaceAllString(strings.Replace(st, `"mode":"log"`, `"mode":"`+mode+`"`+more, 1), at(sec))
	}
	set := func(rec, block, key, x string) string {
		i := strings.Index(rec, `"`+block+`":{`)
		j := i + strings.Index(rec[i:], "}")
		return rec[:i] + regexp.MustCompile(`"`+key+`":(-?\d+|"off")`).ReplaceAllString(rec[i:j], `"`+key+`":`+x) + rec[j:]
	}
	ls := func(sec, fills, fees, realized int64, dry bool) string {
		r := tm.ReplaceAllString(ls0, at(sec))
		n := func(x int64) string { return strconv.FormatInt(x, 10) }
		r = set(set(set(r, "caps", "fills", n(fills)), "caps", "fees", n(fees)), "caps", "realized", n(realized))
		r = set(set(set(r, "limits", "buys", "60"), "limits", "fees", "1000000000"), "limits", "loss", "2000000000")
		return strings.Replace(r, `"dry":true`, `"dry":`+strconv.FormatBool(dry), 1)
	}
	see := func(what string, more []string, want, not []string) (*D43Section, *View) {
		t.Helper()
		txt, sec, _, v := d90Text(t, append(append([]string{}, recs...), more...), "d112sweep")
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
	why := "SELLER2 is live: the two are never live together"
	see("it is held", []string{`{"ev":"presend_live_ledger_mode","ok":false,"key":"sw1","err":"` + why + `","kept":"log","dip112":true,` + at(1) + `}`, ctl(1, "off", "log", ""), status(60, "log", `,"held":true,"why":"`+why+`"`)},
		[]string{"LOG", "live HELD: " + why, "PAPER only"}, []string{"LIVE ·"})
	a := []string{ctl(130, "log", "live", ""), `{"ev":"sw1_caps","path":"/x","start":1,"fills":3,"fees":5000000,"realized":-40000000,"orphan":0,` + at(130) + `}`, status(180, "live", ""), ls(190, 4, 7000000, -61000000, false)}
	sec, _ := see("live", a, []string{"LIVE · model w5q_1227_all", "fills 4 of at most 60", "failed-try fees 0.0070 of 1.0000", "realized -0.0610", "lost 0.0610 of 2.0000", "-> coin-slots tried ", "its live fills are"}, []string{"HELD", "CAP IS REACHED", "DRY", "tried ? ", "tried -"})
	if len(sec.Tones) != 0 {
		t.Errorf("a healthy live warns: %v\n%s", sec.Tones, strings.Join(sec.Lines, "\n"))
	}
	see("in a dry run", append(append([]string{}, a[:3]...), ls(190, 4, 7000000, -61000000, true)), []string{"LIVE IN A DRY RUN (nothing is sent)"}, nil)
	see("no limits", append(append([]string{}, a[:3]...), set(set(set(a[3], "limits", "buys", `"off"`), "limits", "fees", `"off"`), "limits", "loss", `"off"`)), []string{"none of its own caps", "fills 4 (no cap)"}, []string{"CAP IS REACHED"})
	b := append(append([]string{}, a...), `{"ev":"sw1_budget","name":"SWEEP","why":"sw1_fees","what":"1.0010 >= 1.0000 SOL","fills":5,`+at(200)+`}`, ctl(200, "live", "log", `,"budget":"sw1_fees"`))
	sec, _ = see("a limit", b, []string{"LOG", "live HELD: 1.0010 >= 1.0000 SOL"}, []string{"LIVE ·"})
	if len(sec.Tones) == 0 {
		t.Error("a reached limit does not warn")
	}
	// its real money is in the RUN P&L, under its own name
	m := "Fn2GtTHQqVDa3isDeGGDGLE6CfANE5WuzS5j3RqAQ7nu"
	res := append(append([]string{}, a...), `{"ev":"presend_live_fill","w":9,"mint":"`+m+`","sig":"S1","slot":486050500,"kind":"sw1","spend":100000000,"sol_in":100000000,`+at(195)+`}`,
		`{"ev":"presend_live_realized","w":9,"pid":1,"mint":"`+m+`","kind":"sw1","pnl":-21000000,`+at(198)+`}`)
	_, v := see("a result", res, nil, nil)
	if row := d90Row(v, "sw1"); row == nil || v.Total != -21000000 {
		t.Errorf("the result is not in the RUN P&L: total %d, row %+v", v.Total, row)
	}
	if row := d90Row(v, "sl1"); row != nil && row.Fills+row.NReal != 0 {
		t.Errorf("SELLER has SWEEP's fill: %+v", row)
	}
	// SELLER's and SELLER2's blocks are not touched by it
	txt, _, _, _ := d90Text(t, append(append(append([]string{}, recs...), a...), d100Recs(t)[1:]...), "d100seller")
	if strings.Contains(txt, "LIVE") || !strings.Contains(txt, "LOG · both models") {
		t.Errorf("SELLER's block took SWEEP's words:\n%s", txt)
	}
	txt, _, _, _ = d90Text(t, append(append(append([]string{}, recs...), a...), d111Recs(t, false)[1:]...), "d111seller2")
	if strings.Contains(txt, "LIVE ·") {
		t.Errorf("SELLER2's block took SWEEP's words:\n%s", txt)
	}
}
