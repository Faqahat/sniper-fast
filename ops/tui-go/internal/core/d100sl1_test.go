package core

import (
	"os"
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
