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
	// no "guard" in the record = no line of it (the first text above); with it: the hash, who can upgrade, a hold
	if strings.Contains(txt, "guard program") {
		t.Errorf("a guard line without a guard part")
	}
	gd := func(g string) string {
		x, _, _, _ := d90Text(t, []string{`{"ev":"run_start","t":1797957800000000000}`, strings.Replace(st, `"loads":1,`, `"loads":1,"guard":`+g+`,`, 1)}, "d104sz1")
		return x
	}
	h6, h5 := "d70fbd2084c4f37657af914cd7841879dd5f5670127db7b28904600a35841533", "b49c36f8d4dd4448585b30170804423f17c8db8264e5d27c960e15fc7f3934ce"
	ok := gd(`{"program":"CYBERjpcrxMLkZyuvP3D3aEKpvuTKHiwwU8cvT5TudiZ","want":"` + h6 + `","sha256":"` + h6 + `","match":true,"authority":"7RbmHNNHMvByKUyzJAy8xSpo4Getk7iUDm4RW7H6Ln9T","upgradeable":true,"slot":485000000,"age_s":7,"poll_s":20,"held":false,"reads":40,"fails":0,"err":null,"live_no":null}`)
	t.Log("\n" + ok)
	if !strings.Contains(ok, "guard program: code d70fbd2084c4… = the expected hash") || !strings.Contains(ok, "upgradeable by 7RbmHNNH…") || !strings.Contains(ok, "read 7 s ago, every 20 s") || strings.Contains(ok, "HELD") {
		t.Errorf("the matching guard is not said:\n%s", ok)
	}
	bad := gd(`{"program":"CYBERjpcrxMLkZyuvP3D3aEKpvuTKHiwwU8cvT5TudiZ","want":"` + h6 + `","sha256":"` + h5 + `","match":false,"authority":null,"upgradeable":false,"slot":485000500,"age_s":3,"poll_s":20,"held":true,"reads":41,"fails":2,"err":null,"live_no":"held since the program changed or could not be read"}`)
	t.Log("\n" + bad)
	for _, w := range []string{"guard program: code b49c36f8d4dd… IS NOT the expected d70fbd2084c4…", "NOT upgradeable (final)", "HELD at log", "guard program reads: 41 good, 2 failed"} {
		if !strings.Contains(bad, w) {
			t.Errorf("the guard block does not say %q:\n%s", w, bad)
		}
	}
	none := gd(`{"program":"CYBERjpcrxMLkZyuvP3D3aEKpvuTKHiwwU8cvT5TudiZ","want":null,"sha256":null,"match":null,"authority":null,"upgradeable":null,"slot":null,"age_s":null,"poll_s":20,"held":false,"reads":0,"fails":3,"err":"connection refused","live_no":"no expected hash: write \"sz1_guard_sha256\""}`)
	if !strings.Contains(none, "guard program: NOT READ YET (connection refused)") || !strings.Contains(none, `"live" REFUSED: no expected hash`) {
		t.Errorf("the unread guard is not said:\n%s", none)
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
