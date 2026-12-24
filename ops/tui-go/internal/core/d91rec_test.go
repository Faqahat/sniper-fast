package core

import (
	"strconv"
	"strings"
	"testing"
)

// dip91: the RECORD RULES block (the newest rec_status, run_end's "dip91_rec" over it); no record of the part = no section
func TestD91RecBlock(t *testing.T) {
	st := func(gate string, slots int, open, listOK string) string {
		return `{"ev":"rec_status","name":"REC","rec_max_age_h":36,"t2_min_wh_n":2,"t2_min_wh_n_mode":"log","ra_rec_gate":"` + gate + `","ra_rec_slots":2,"ra_nobounce":"log","ra_nobounce_x":1.005,"rec_release":"log","rec_release_min":0.008,` +
			`"rec_release_fee_cap":0.3,"rec_release_loss_cap":0.3,"rec_size_mult":1,"rec_size_min":0.008,"on_s":600,"held_keys":[],"budget":null,"open":` + open + `,"idle_s":0.02,"list":{"ok":` + listOK + `,"why":"the list is 40.1 h old (max 36 h)","wallets":1114,"age_h":7.5},` +
			`"feed":{"seen":250000,"listed":90000,"sent":80000,"dropped":0,"no_logs":0,"queue":0,"taken":80000,"drain_cut":0,"lag_max_us":900},"book":{"tokens":140,"newest":485000000,"new":51000},` +
			`"by":{"t2":{"pass":{"slots":120,"withheld":0,"tries":900,"failed":800,"fee_failed":0.004,"fills":3,"realized_n":3,"realized":0.05},"new_whale":{"slots":80,"withheld":0,"tries":600,"failed":590,"fee_failed":0.003,"fills":1,"realized_n":1,"realized":-0.02}},` +
			`"ra":{"no_rival":{"slots":` + strconv.Itoa(slots) + `,"withheld":7,"tries":350,"failed":340,"fee_failed":0.0021,"fills":1,"realized_n":1,"realized":-0.0312}}},` +
			`"bot_depth":{"held":[900,400],"would_release":[31,12],"released":[0,0]},"held":{"now":2,"kept":40,"with_pass":5,"slots":17,"armed":0,"refused":0,"ended":38,"overflow":0},"wh_new":{"would":9,"skipped":0,"ledger":2},` +
			`"release_budget":{"fees":0,"realized":0},"sized_tries":0,"speed_us":{"drain_p50":1.1,"drain_p99":9.5,"slot_p50":0.4,"slot_p99":6.1,"try_p50":0.3,"try_p99":1.2},"t":1797957803331262022}`
	}
	recs := []string{`{"ev":"run_start","t":1797957800000000000}`, `{"ev":"rec_slot","w":1,"slot":5,"cls":"pass","t":1}`, `{"ev":"rec_held","hid":1,"held":"create_slot","pass":[],"t":1}`, st("log", 55, "false", "true"), st("live", 61, "false", "true")}
	txt, sec, _, _ := d90Text(t, recs, "d91rec")
	for _, w := range []string{
		"new whale log (< 2)", "RA rival gate live (last 2 slots)", "release log (REC5 > 0.008)", "size x 1",
		"rival list: 1,114 wallets, 7.5 h old (max 36 h)", "tap: tries of listed rivals 80,000, dropped 0",
		"T2     passes every rule", "slots 120, tries 900, fills 3", "RE-ARM no listed rival", "slots 61 (held 7), tries 350, fills 1", "slots bot depth held: T2 900 RA 400", "the release would send T2 31 RA 12, sent T2 0 RA 0",
		"refused windows kept (create_slot, fresh holders): 40, with a slot to send in 5 (17 slots), armed 0", "new whales: would skip 9, skipped 0, paper positions into the whale ledger 2",
		"source: the last rec_status of 2 status records",
	} {
		if !strings.Contains(txt, w) {
			t.Errorf("lacks %q:\n%s", w, txt)
		}
	}
	if len(sec.Tones) != 0 {
		t.Errorf("tones %v", sec.Tones)
	}
	if v, ok := sec.JSON.Get("by"); !ok || v == nil {
		t.Errorf("no by in the JSON")
	}
	// a list that is too old, a silent tap and a budget are warnings; run_end's part is the last word
	txt, sec, _, _ = d90Text(t, append(recs, st("live", 61, "true", "false"), `{"ev":"rec_budget","why":"rec_release_fee_cap","what":"failed-try fees 0.3 >= 0.3","t":1}`), "d91rec")
	if !strings.Contains(txt, "RIVAL LIST NOT USABLE (the list is 40.1 h old (max 36 h)): the record rules only log") || !strings.Contains(txt, "RELEASE BUDGET REACHED (rec_release_fee_cap: failed-try fees 0.3 >= 0.3)") || len(sec.Tones) != 2 {
		t.Errorf("warnings:\n%s (tones %v)", txt, sec.Tones)
	}
	txt, _, _, _ = d90Text(t, append(recs, `{"ev":"run_end","presend_live":{"dip91_rec":{"ra_rec_gate":"live","ra_rec_slots":2,"list":{"ok":true,"wallets":1200,"age_h":9},"by":{"ra":{"pass":{"slots":3,"tries":9,"fills":0}}}}},"t":2}`), "d91rec")
	if !strings.Contains(txt, "1,200 wallets") || !strings.Contains(txt, "RE-ARM passes every rule") {
		t.Errorf("run_end:\n%s", txt)
	}
	// only a list record: no numbers yet
	txt, _, _, _ = d90Text(t, []string{recs[0], `{"ev":"rec_list_state","ok":false,"why":"no list","t":1}`}, "d91rec")
	if !strings.Contains(txt, "no status record yet (the rival list is not usable: no list)") {
		t.Errorf("no status:\n%s", txt)
	}
	// no record of the part: no section
	M := d52Model(t, []string{recs[0]})
	v, _ := d52View(M)
	if d52Sec(M.D52.Report(v, M), "d91rec") != nil {
		t.Errorf("a section without a record")
	}
}
