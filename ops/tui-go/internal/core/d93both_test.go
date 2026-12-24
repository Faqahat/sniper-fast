package core

import (
	"fmt"
	"strings"
	"testing"
)

// dip93 BOTH: the block of the engine's own records; the live records count under SEER's kind; no record of the part = no block
func TestD93Both(t *testing.T) {
	txt, sec, _, _ := d90Text(t, d93Recs, "d93both")
	t.Log(sec.Title + "\n" + txt)
	for _, w := range []string{"BOTH LIVE", "windows 1 (open 0)", "BOTH: slots 5, used 3", "tries 2, failed 1 (0.000090", "fills 1", "REALIZED -0.0600", "SEER only: slots 1", "record only: slots 0",
		"blocked_position 1", "cooldown 1", "filled 1", "data to 0.0 h ago (dated by \"made\", at most 36.0 h)", "not approved 4, window ended 0", "us per slot end",
		"slots decided a slot ahead 3, in the slot itself 0", "failed 0 / 1 / 0 / 0, fills 1 / 0 / 0 / 0", "behind its first slot 0 / 1 / 0 / 0", "in a slot that was ON 2", "KILL MARK: no paper window of the arm yet (over the first 60 paper fills, dead at +10.0"} {
		if !strings.Contains(txt, w) {
			t.Errorf("the block misses %q", w)
		}
	}
	if len(sec.Tones) != 0 {
		t.Errorf("a warning without a reason: %v", sec.Tones)
	}
	if s2, _, _, _ := d90Text(t, d93Recs, "d90sr1"); !strings.Contains(s2, "\"kind\": \"sr1\" records (whole file, to the newest record): arms 1") {
		t.Errorf("SEER's live lines:\n%s", s2)
	}
	// run_end over it; the paper row of kind "both"
	txt, _, _, _ = d90Text(t, append(append([]string{}, d93Recs...),
		`{"ev":"paper_status","t":1798100065000000000,"arms":[{"kind":"both","name":"BOTH","mode":"log","windows":9,"would_fills":2.5,"fills":0,"paper_fills":0.0,"paper_sol":0.125,"sigma_sol":0.02,"live_sol":null}]}`, d93End), "d93both")
	for _, w := range []string{"source: run_end", "EXPECTED FILLS 2.5", "0.1250"} {
		if !strings.Contains(txt, w) {
			t.Errorf("run_end's block misses %q:\n%s", w, txt)
		}
	}
	// the paper's own kill mark: waiting, dead (a warning)
	row := `{"ev":"paper_status","t":1798100065000000000,"arms":[{"kind":"both","name":"BOTH","mode":"log","windows":90,"would_fills":23.4,"fills":0,"paper_fills":0.0,"paper_sol":0.6,"sigma_sol":0.2,"live_sol":null,"kill":{"n":60.0,"mark":0.01,"fills":23.4,"caut":0.0261,"plain":0.033,"sd":0.0501,"slots":920.0,"per_1000":25.4,"verdict":"wait","at":null,"carry":[23.4,0.61,0.77,0.07,920.0]}}]}`
	txt, sec, _, _ = d90Text(t, append(append([]string{}, d93Recs...), row), "d93both")
	for _, w := range []string{"waiting, 23.4 of 60 fills (dead at +10.0 or less)", "now 23.4 fills: cautious +26.1, plain +33.0 (spread 50)", "25.4 fills per 1,000 slots"} {
		if !strings.Contains(txt, w) {
			t.Errorf("the kill mark misses %q:\n%s", w, txt)
		}
	}
	if len(sec.Tones) != 0 {
		t.Errorf("waiting is no warning: %v", sec.Tones)
	}
	dead := strings.Replace(strings.Replace(row, `"verdict":"wait","at":null`, `"verdict":"dead","at":{"fills":60.3,"caut":0.0042,"plain":0.011}`, 1), `"fills":23.4`, `"fills":71.2`, 1)
	txt, sec, _, _ = d90Text(t, append(append([]string{}, d93Recs...), dead), "d93both")
	if !strings.Contains(txt, "DEAD: +4.2 over the first 60 fills, needed more than +10.0") || len(sec.Tones) != 1 {
		t.Errorf("dead: %v\n%s", sec.Tones, txt)
	}
	// held back by an old model, one rule alone, a refused new file: said as warnings
	r := strings.NewReplacer(`"hold":null`, `"hold":"model_old"`, `"need":"both"`, `"need":"seer"`, `"swap_errs":0`, `"swap_errs":2`)
	old := append([]string{}, d93Recs...)
	old[len(old)-1] = r.Replace(old[len(old)-1])
	txt, sec, _, _ = d90Text(t, old, "d93both")
	for _, w := range []string{"HELD BACK (model_old): acts as LOG", "ONE RULE ALONE: seer", "new files REFUSED 2"} {
		if !strings.Contains(txt, w) {
			t.Errorf("the block misses %q:\n%s", w, txt)
		}
	}
	if sec.Tones[0] != "warn" || sec.Tones[1] != "warn" {
		t.Errorf("tones %v", sec.Tones)
	}
	// a journal without the part: no block
	M := d52Model(t, d92Recs)
	v, _ := d52View(M)
	if d52Sec(M.D52.Report(v, M), "d93both") != nil {
		t.Error("a block without a record of the part")
	}
}

// the count of BOTH slots per day: from minute records only, silent below an hour, the range said, a warning only from six hours on
func TestD93Day(t *testing.T) {
	rec := func(min int64, slots int) string {
		return fmt.Sprintf(`{"ev":"sr1_both_status","t":%d,"mode":"log","need":"both","by":{"both":{"slots":%d}}}`, 1798100000000000000+min*60000000000, slots)
	}
	run := func(from int64, n, start int, per float64) (o []string) {
		for i := 0; i <= n; i++ {
			o = append(o, rec(from+int64(i), start+int(per*float64(i))))
		}
		return
	}
	line := func(recs []string) (string, int) {
		txt, sec, _, _ := d90Text(t, recs, "d93both")
		for _, l := range strings.Split(txt, "\n") {
			if strings.Contains(l, "BOTH slots per 24 h") {
				return l, len(sec.Tones)
			}
		}
		return "", len(sec.Tones)
	}
	if l, n := line(run(0, 59, 0, 2)); l != "" || n != 0 {
		t.Errorf("under an hour: %q %d", l, n)
	}
	if l, n := line(run(0, 420, 0, 2)); !strings.Contains(l, "24 h: 2,880 (over 7.0 h; usual 1,500 to 3,500)") || strings.Contains(l, "side") || n != 0 {
		t.Errorf("in the range: %q %d", l, n)
	}
	if l, n := line(run(0, 120, 0, 5)); !strings.Contains(l, "24 h: 7,200 (over 2.0 h") || !strings.Contains(l, "too early to judge") || n != 0 {
		t.Errorf("high but early: %q %d", l, n)
	}
	for _, per := range []float64{0, 0.5, 4} {
		if l, n := line(run(0, 420, 0, per)); !strings.Contains(l, "OUTSIDE 1,000 to 5,000, check the feed") || n != 1 {
			t.Errorf("%v a minute: %q %d", per, l, n)
		}
	}
	// off for ten hours in between, and a restarted count: neither is counted
	if l, n := line(append(run(0, 240, 0, 2), run(840, 240, 480, 2)...)); !strings.Contains(l, "24 h: 2,880 (over 8.0 h") || n != 0 {
		t.Errorf("with a gap: %q %d", l, n)
	}
}
