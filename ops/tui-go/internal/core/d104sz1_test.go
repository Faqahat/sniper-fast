package core

import (
	"os"
	"strings"
	"testing"
)

// dip104: SIZER's block from the engine's own status record; a journal without it has no block
func TestD104SizerBlock(t *testing.T) {
	st := `{"ev":"sz1_status","t":1797957900000000000,"name":"SIZER","mode":"log","asked":"live","live_refused":true,"who":"top","sizes":[0.75,0.49,0.25],"rule":{"left":0.75,"d1":0.75,"d2":1.5,"push":1.0,"holders":16},` +
		`"ledger":{"path":"/root/dip/l.json","max_age_h":36.0,"day":"run_20261226_0340","paid":2021,"age_h":3.5,"err":null},` +
		`"top":{"TOP":{"tries":40,"fills":3,"results":3,"pnl":0.061,"paper":0.093,"paper_cautious":0.07},"MIDDLE":{"tries":90,"fills":5,"results":5,"pnl":0.02,"paper":0.02,"paper_cautious":0.02},"LOW":{"tries":120,"fills":4,"results":4,"pnl":-0.03,"paper":-0.015,"paper_cautious":-0.015},"NONE":{"tries":0,"fills":0,"results":0,"pnl":0.0,"paper":0.0,"paper_cautious":0.0}},` +
		`"paid":{"TOP":{"tries":20,"fills":2,"results":2,"pnl":0.04,"paper":0.06,"paper_cautious":0.05},"MIDDLE":{"tries":30,"fills":2,"results":2,"pnl":0.01,"paper":0.01,"paper_cautious":0.01},"LOW":{"tries":50,"fills":2,"results":2,"pnl":-0.01,"paper":-0.005,"paper_cautious":-0.005},"NONE":{"tries":150,"fills":6,"results":6,"pnl":0.011,"paper":0.011,"paper_cautious":0.011}},` +
		`"plan_formula":{"same":12,"other":0},"window_slots":{"named":80,"no_name":2},"loads":1,"ctl_errors":1}`
	txt, sec, _, _ := d90Text(t, []string{`{"ev":"run_start","t":1797957800000000000}`, st}, "d104sz1")
	t.Log("\n" + txt)
	for _, w := range []string{"LOG", "the one name: the biggest holder", "sizes top 0.7500 / middle 0.49 / low 0.25", "REFUSED by this build", "TOP    (sold and 0.75 deep)  fills   3  real +0.0610  paper +0.0930 / +0.0700", "LOW    (neither)", "the other name (paid)", "no name (sent as today)      fills   6", "paid-dumper list of run_20261226_0340: 2021 wallets, 3.5 h old"} {
		if !strings.Contains(txt, w) {
			t.Errorf("the block does not say %q", w)
		}
	}
	if sec.Tones[0] != "warn" {
		t.Errorf("a refused live is a warning")
	}
	// a refused list is a warning; no record of this part = no block
	txt2, _, _, _ := d90Text(t, []string{`{"ev":"run_start","t":1797957800000000000}`, strings.Replace(strings.Replace(st, `"day":"run_20261226_0340"`, `"day":null`, 1), `"err":null`, `"err":"the list of run_20261220_0405 is 140.2 h old: older than 36"`, 1)}, "d104sz1")
	if !strings.Contains(txt2, "paid-dumper list REFUSED: the list of run_20261220_0405 is 140.2 h old") {
		t.Errorf("the refused list is not said:\n%s", txt2)
	}
	M := d52Model(t, []string{`{"ev":"run_start","t":1797957800000000000}`})
	v, _ := d52View(M)
	if d52Sec(M.D52.Report(v, M), "d104sz1") != nil {
		t.Errorf("a block without a record")
	}
	// the engine's own records (dip104_sz1_log_end_to_end writes them to $DIP104_SZ1_STATUS)
	if f := os.Getenv("DIP104_SZ1_STATUS"); f != "" {
		b, err := os.ReadFile(f)
		if err != nil {
			t.Fatal(err)
		}
		txt, _, _, _ := d90Text(t, append([]string{`{"ev":"run_start","t":1797957800000000000}`}, strings.Split(strings.TrimSpace(string(b)), "\n")...), "d104sz1")
		t.Log("\nthe engine's own record:\n" + txt)
		if !strings.Contains(txt, "TOP    (sold and 0.75 deep)  fills   1") || !strings.Contains(txt, "MIDDLE (sold, or 1.5 deep)   fills   3") {
			t.Errorf("the engine's record is not read")
		}
	}
}
